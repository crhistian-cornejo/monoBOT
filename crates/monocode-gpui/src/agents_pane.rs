//! The Agents tab: what the Claude chat in view has running beside it, live.
//! Each workflow run as a card with a progress bar and its phases, then the
//! subagents it started on its own, working ones first and finished ones
//! folded. Every agent shows its state (the dots wave while it works), its
//! clock, what it does now or what it reported, its model and tool count,
//! and opens to its latest steps. Claude
//! streams none of this, so the pane polls `monocode_core::claude_runs` on a
//! background thread: every 1.5 s while on screen, every 6 s otherwise (only
//! to know whether the tab should be there).
use crate::{
    conversation::Conversation,
    right_panel::stroke,
    session_mark::{self, SessionMark},
    swarm::live_color,
    theme::*,
};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Role,
    SharedString, Task, WeakEntity, Window, div, prelude::*, px,
};
use monocode_core::claude_runs::{Agent, Phase, Run, Scanner, Snapshot, State, Step};
use monocode_core::orchestration::delegate::{ChildAgentItem, ChildSource, ChildStatus};
use monocode_core::provider::Kind;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

const SHOWN_POLL: Duration = Duration::from_millis(1_500);
const HIDDEN_POLL: Duration = Duration::from_secs(6);

/// The tab came or went: the chat in view started or lost its agents.
pub(crate) struct AgentsChanged;
/// User clicked a delegated coding subagent row in the Agents tab.
pub(crate) struct InspectDelegated {
    pub(crate) parent: i64,
    pub(crate) child: i64,
}

pub(crate) struct AgentsPane {
    chat: Option<(i64, WeakEntity<Conversation>)>,
    snapshot: Snapshot,
    delegated: Vec<ChildAgentItem>,
    shown: bool,
    scanner: Arc<Mutex<Scanner>>,
    /// The session folder found for `(home, provider id)`.
    dir: Option<(PathBuf, String, PathBuf)>,
    /// Runs whose open/closed state the user flipped from the default
    /// (running runs open, finished ones closed).
    toggled: HashSet<String>,
    /// The dots of each mark that works, keyed like `toggled`: each its own
    /// small view, so the clock repaints the dots and not the pane.
    dots: HashMap<String, Entity<SessionMark>>,
    poll: Option<Task<()>>,
    focus: FocusHandle,
}

impl EventEmitter<AgentsChanged> for AgentsPane {}
impl EventEmitter<InspectDelegated> for AgentsPane {}
impl Focusable for AgentsPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AgentsPane {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            chat: None,
            snapshot: Snapshot::default(),
            delegated: Vec::new(),
            shown: false,
            scanner: Arc::default(),
            dir: None,
            toggled: HashSet::new(),
            dots: HashMap::new(),
            poll: None,
            focus: cx.focus_handle(),
        }
    }

    /// Whether the chat in view has any subagents or workflows to show.
    pub(crate) fn has_agents(&self) -> bool {
        !self.snapshot.is_empty() || !self.delegated.is_empty()
    }

    /// Update the delegated coding subagents (`delegate_task`) belonging to `parent`.
    pub(crate) fn set_delegated(
        &mut self,
        parent: i64,
        items: Vec<ChildAgentItem>,
        cx: &mut Context<Self>,
    ) {
        if self.chat.as_ref().map(|(id, _)| *id) != Some(parent) {
            return;
        }
        let had = self.has_agents();
        if self.delegated != items {
            self.delegated = items;
            cx.notify();
        }
        if had != self.has_agents() {
            cx.emit(AgentsChanged);
        }
        self.sync_dots(cx);
    }

    /// Follow chat `id`, or nothing.
    pub(crate) fn set_chat(
        &mut self,
        chat: Option<(i64, WeakEntity<Conversation>)>,
        cx: &mut Context<Self>,
    ) {
        if self.chat.as_ref().map(|(id, _)| *id) == chat.as_ref().map(|(id, _)| *id) {
            return;
        }
        self.chat = chat;
        self.scanner = Arc::default();
        self.dir = None;
        self.delegated.clear();
        self.toggled.clear();
        self.apply(Snapshot::default(), cx);
        self.restart(cx);
    }

    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        // Coming on screen reads at once rather than at the slow pace.
        self.restart(cx);
        cx.notify();
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        if self.chat.is_none() {
            self.poll = None;
            return;
        }
        self.poll = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok((source, scanner, dir)) = this.update(cx, |this, cx| {
                    (this.source(cx), this.scanner.clone(), this.dir.clone())
                }) else {
                    return;
                };
                let (snapshot, found) = match source {
                    Some((home, id)) => {
                        cx.background_executor()
                            .spawn(async move {
                                let dir = dir
                                    .filter(|(h, i, _)| *h == home && *i == id)
                                    .map(|(_, _, dir)| dir)
                                    .or_else(|| {
                                        monocode_core::claude_runs::session_dir(&home, &id)
                                    });
                                let snapshot = match &dir {
                                    Some(dir) => scanner
                                        .lock()
                                        .map(|mut s| s.scan(dir, monocode_core::time::now_ms()))
                                        .unwrap_or_default(),
                                    None => Snapshot::default(),
                                };
                                (snapshot, dir.map(|dir| (home, id, dir)))
                            })
                            .await
                    }
                    None => (Snapshot::default(), None),
                };
                let Ok(shown) = this.update(cx, |this, cx| {
                    if found.is_some() {
                        this.dir = found;
                    }
                    this.apply(snapshot, cx);
                    this.shown
                }) else {
                    return;
                };
                cx.background_executor()
                    .timer(if shown { SHOWN_POLL } else { HIDDEN_POLL })
                    .await;
            }
        }));
    }

    /// Claude's config folder and session id for the chat in view, read from
    /// memory only.
    fn source(&self, cx: &App) -> Option<(PathBuf, String)> {
        let chat = self.chat.as_ref()?.1.upgrade()?;
        let chat = chat.read(cx);
        if Kind::from_id(&chat.summary.provider) != Kind::Claude {
            return None;
        }
        let id = chat.summary.provider_id.clone()?;
        let home = chat.settings.account.home(Kind::Claude).ok()?;
        Some((home, id))
    }

    fn apply(&mut self, snapshot: Snapshot, cx: &mut Context<Self>) {
        let had = self.has_agents();
        if snapshot != self.snapshot {
            self.snapshot = snapshot;
            cx.notify();
        } else if self.shown && self.snapshot.running() > 0 {
            // Running clocks tick.
            cx.notify();
        }
        if had != self.has_agents() {
            cx.emit(AgentsChanged);
        }
        self.sync_dots(cx);
    }

    /// One dots view for each mark that works now, and none for the rest.
    fn sync_dots(&mut self, cx: &mut Context<Self>) {
        let mut live: Vec<String> = Vec::new();
        let delegated_running = self
            .delegated
            .iter()
            .filter(|d| d.status == ChildStatus::Working)
            .count();
        if self.snapshot.running() + delegated_running > 0 {
            live.push(LIVE.into());
        }
        for run in &self.snapshot.runs {
            if run.state().active() {
                live.push(format!("run:{}", run.id));
            }
            for phase in &run.phases {
                if phase.state() == Some(State::Running) {
                    live.push(format!("phase:{}/{}", run.id, phase.title));
                }
            }
        }
        live.extend(
            self.all_agents()
                .filter(|a| a.state.active())
                .map(|a| format!("agent:{}", a.id)),
        );
        live.extend(
            self.delegated
                .iter()
                .filter(|d| d.status == ChildStatus::Working)
                .map(|d| format!("del:{}", d.id)),
        );
        self.dots.retain(|key, _| live.contains(key));
        for key in live {
            self.dots.entry(key).or_insert_with(|| {
                cx.new(|cx| {
                    let mut mark = SessionMark::new("claude".into());
                    mark.set("claude", session_mark::State::Working, cx);
                    mark.set_size(MARK, cx);
                    mark
                })
            });
        }
    }

    /// The dots wave while it works, then a check, a cross or a still ring.
    fn mark(&self, key: &str, state: State) -> gpui::Div {
        mark_slot(match state {
            State::Running => match self.dots.get(key) {
                Some(dots) => dots.clone().into_any_element(),
                None => session_mark::spinner(SharedString::from(format!("agents-dots-{key}")))
                    .into_any_element(),
            },
            State::Done => session_mark::done_check(13.).into_any_element(),
            State::Failed => icon("circle-x", 13.)
                .text_color(crate::theme::danger())
                .into_any_element(),
            State::Stopped => div()
                .size(px(7.))
                .rounded_full()
                .border_1()
                .border_color(content(0.35))
                .into_any_element(),
        })
    }

    /// Whether fold `key` is open: `default` unless the user flipped it.
    fn open(&self, key: &str, default: bool) -> bool {
        default != self.toggled.contains(key)
    }

    fn flip(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.toggled.remove(key) {
            self.toggled.insert(key.to_owned());
        }
        cx.notify();
    }

    /// `Agents`, then how many work and how many finished, the dots turning
    /// while any works.
    fn header(&self) -> AnyElement {
        let running = self.snapshot.running()
            + self.delegated.iter().filter(|d| d.status.active()).count();
        let settled = self.all_agents().filter(|a| !a.state.active()).count()
            + self.delegated.iter().filter(|d| !d.status.active()).count();
        div()
            .id("agents-header")
            .flex_shrink_0()
            .h(px(PANE_HEADER_HEIGHT))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(stroke())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(content(0.95))
                    .child("Agents"),
            )
            .child(
                div()
                    .id("agents-live")
                    .debug_selector(|| "agents-live".into())
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .font_features(crate::right_panel::tabular())
                    .text_color(content(0.6))
                    .when(running > 0, |d| {
                        d.child(self.mark(LIVE, State::Running))
                            .child(format!("{running} running"))
                    })
                    .when(running > 0 && settled > 0, |d| {
                        d.child(div().text_color(content(0.3)).child("·"))
                    })
                    .when(settled > 0, |d| {
                        d.child(
                            div()
                                .text_color(content(if running > 0 { 0.4 } else { 0.6 }))
                                .child(format!("{settled} finished")),
                        )
                    })
                    .when(running == 0 && settled == 0, |d| d.child("Idle")),
            )
            .into_any_element()
    }

    fn all_agents(&self) -> impl Iterator<Item = &Agent> {
        self.snapshot
            .runs
            .iter()
            .flat_map(Run::agents)
            .chain(&self.snapshot.agents)
    }

    /// A workflow run: its mark, name and clock, a bar of how its agents
    /// stand, then its phases, each folding its agents.
    fn run_card(&self, run: &Run, now: u64, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("run:{}", run.id);
        let state = run.state();
        let open = self.open(&key, state.active());
        let agents: Vec<&Agent> = run.agents().collect();
        let settled = agents.iter().filter(|a| !a.state.active()).count();
        let clock = span(agents.iter().copied(), state.active(), now);
        let current = run
            .phases
            .iter()
            .position(|p| p.state() == Some(State::Running))
            .or_else(|| run.phases.iter().rposition(|p| p.state().is_some()));
        let header = div()
            .id(SharedString::from(format!("agents-run-{}", run.id)))
            .debug_selector({
                let id = run.id.clone();
                move || format!("agents-run-{id}")
            })
            .role(Role::Button)
            .aria_label(format!("Workflow {}", run.name))
            .aria_expanded(open)
            .cursor_pointer()
            .px_3()
            .pt_2p5()
            .pb_2()
            .flex()
            .flex_col()
            .gap(px(6.))
            .hover(|s| s.bg(content(0.025)))
            .on_click({
                let key = key.clone();
                cx.listener(move |this, _, _, cx| this.flip(&key, cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.mark(&key, state))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(content(0.94))
                            .child(run.name.clone()),
                    )
                    .when_some(clock, |d, clock| d.child(clock_label(clock)))
                    .child(chevron(open)),
            )
            .when_some(run.description.clone(), |d, description| {
                d.child(
                    div()
                        .pl(px(MARK + 8.))
                        .text_size(px(11.5))
                        .text_color(content(0.5))
                        .line_clamp(2)
                        .child(description),
                )
            })
            .child(
                div()
                    .pl(px(MARK + 8.))
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(progress(&agents))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(11.))
                            .font_features(crate::right_panel::tabular())
                            .text_color(content(0.42))
                            .child(format!("{settled}/{} agents", agents.len()))
                            .when_some(current, |d, at| {
                                d.child("·").child(div().min_w_0().truncate().child(format!(
                                    "Phase {} of {}: {}",
                                    at + 1,
                                    run.phases.len(),
                                    run.phases[at].title
                                )))
                            }),
                    ),
            );
        div()
            .flex_shrink_0()
            .rounded(px(10.))
            .border_1()
            .border_color(content(0.07))
            .bg(content(0.02))
            .overflow_hidden()
            .child(header)
            .when(open, |d| {
                d.child(
                    div()
                        .border_t_1()
                        .border_color(content(0.05))
                        .py_1()
                        .flex()
                        .flex_col()
                        .children(
                            run.phases
                                .iter()
                                .map(|phase| self.phase_block(run, phase, now, cx)),
                        ),
                )
            })
            .into_any_element()
    }

    fn phase_block(
        &self,
        run: &Run,
        phase: &Phase,
        now: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = phase.state();
        let key = format!("phase:{}/{}", run.id, phase.title);
        let open = !phase.agents.is_empty() && self.open(&key, state == Some(State::Running));
        let settled = phase.agents.iter().filter(|a| !a.state.active()).count();
        let clock = span(phase.agents.iter(), state == Some(State::Running), now);
        let id = SharedString::from(format!("agents-phase-{}-{}", run.id, phase.title));
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(id.clone())
                    .debug_selector({
                        let id = id.clone();
                        move || id.to_string()
                    })
                    .role(Role::Button)
                    .aria_label(format!("Phase {}", phase.title))
                    .aria_expanded(open)
                    .when(!phase.agents.is_empty(), |d| {
                        let key = key.clone();
                        d.cursor_pointer()
                            .hover(|s| s.bg(content(0.025)))
                            .on_click(cx.listener(move |this, _, _, cx| this.flip(&key, cx)))
                    })
                    .px_3()
                    .py(px(5.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(match state {
                        Some(state) => self.mark(&key, state),
                        None => mark_slot(
                            icon("circle-dashed-hi", 12.)
                                .text_color(content(0.28))
                                .into_any_element(),
                        ),
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(content(match state {
                                Some(State::Running) => 0.9,
                                Some(_) => 0.7,
                                None => 0.38,
                            }))
                            .child(phase.title.clone()),
                    )
                    .when(!phase.agents.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.))
                                .font_features(crate::right_panel::tabular())
                                .text_color(content(0.4))
                                .child(format!("{settled}/{}", phase.agents.len())),
                        )
                    })
                    .when_some(clock, |d, clock| d.child(clock_label(clock)))
                    .when(!phase.agents.is_empty(), |d| d.child(chevron(open)))
                    .when(phase.agents.is_empty(), |d| d.child(div().w(px(12.)))),
            )
            .when(open, |d| {
                d.child(
                    div()
                        .ml(px(12. + MARK / 2.))
                        .pl(px(4.))
                        .border_l_1()
                        .border_color(content(0.07))
                        .flex()
                        .flex_col()
                        .children(
                            phase
                                .agents
                                .iter()
                                .map(|agent| self.agent_row(agent, now, cx)),
                        ),
                )
            })
            .into_any_element()
    }

    /// One agent, like a line of the transcript's work: its mark (the dots
    /// while it works), its name and clock, what it does now or what it
    /// reported, and its model and tool count. A click opens its latest
    /// steps.
    fn agent_row(&self, agent: &Agent, now: u64, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("agent:{}", agent.id);
        let open = self.open(&key, false);
        let can_open = !agent.recent.is_empty();
        let end = if agent.state.active() {
            now
        } else {
            agent.updated_at
        };
        let detail = detail_line(agent);
        let mut meta: Vec<String> = Vec::new();
        if let Some(model) = &agent.model {
            meta.push(crate::pickers::model_name(Kind::Claude, Some(model)).to_string());
        }
        if agent.tools > 0 {
            meta.push(format!(
                "{} tool{}",
                agent.tools,
                if agent.tools == 1 { "" } else { "s" }
            ));
        }
        if !agent.state.active() {
            meta.push(state_label(agent.state).into());
        }
        div()
            .id(SharedString::from(format!("agents-agent-{}", agent.id)))
            .debug_selector({
                let id = agent.id.clone();
                move || format!("agents-agent-{id}")
            })
            .role(Role::Button)
            .aria_label(format!("{}: {}", agent.label, state_label(agent.state)))
            .aria_expanded(open)
            .mx_1()
            .px_2()
            .py(px(7.))
            .rounded(px(7.))
            .flex()
            .flex_col()
            .gap(px(3.))
            .when(can_open, |d| {
                let key = key.clone();
                d.cursor_pointer()
                    .hover(|s| s.bg(content(0.035)))
                    .on_click(cx.listener(move |this, _, _, cx| this.flip(&key, cx)))
            })
            .when(open, |d| d.bg(content(0.025)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.mark(&key, agent.state))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(content(if agent.state.active() { 0.94 } else { 0.72 }))
                            .child(agent.label.clone()),
                    )
                    .when_some(agent.started_at, |d, at| {
                        d.child(clock_label(end.saturating_sub(at)))
                    })
                    .when(can_open, |d| d.child(chevron(open))),
            )
            .when_some(detail, |d, detail| d.child(indented(detail)))
            .when(!meta.is_empty(), |d| {
                d.child(indented(
                    div()
                        .truncate()
                        .text_size(px(10.5))
                        .font_features(crate::right_panel::tabular())
                        .text_color(content(0.34))
                        .child(meta.join(" · "))
                        .into_any_element(),
                ))
            })
            .when(open, |d| d.child(indented(work_log(agent))))
            .into_any_element()
    }

    /// A section's label and count; `fold` makes it a toggle.
    fn section(
        &self,
        label: &'static str,
        count: usize,
        fold: Option<(&'static str, bool)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        section_label(label)
            .id(SharedString::from(format!("agents-section-{label}")))
            .debug_selector(move || format!("agents-section-{label}"))
            .px_2()
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(11.))
                    .font_features(crate::right_panel::tabular())
                    .text_color(content(0.35))
                    .child(count.to_string()),
            )
            .when_some(fold, |d, (key, open)| {
                d.role(Role::Button)
                    .aria_expanded(open)
                    .cursor_pointer()
                    .rounded(px(6.))
                    .hover(|s| s.bg(content(0.025)))
                    .on_click(cx.listener(move |this, _, _, cx| this.flip(key, cx)))
                    .child(chevron(open))
            })
            .into_any_element()
    }
}

/// The side of the slot a row's state mark sits in.
const MARK: f32 = 14.;

fn mark_slot(child: AnyElement) -> gpui::Div {
    div()
        .flex_shrink_0()
        .size(px(MARK))
        .flex()
        .items_center()
        .justify_center()
        .child(child)
}

fn chevron(open: bool) -> AnyElement {
    icon(
        if open {
            "chevron-down-2"
        } else {
            "chevron-right"
        },
        11.,
    )
    .text_color(content(0.3))
    .into_any_element()
}

fn clock_label(ms: u64) -> AnyElement {
    div()
        .flex_shrink_0()
        .text_size(px(11.))
        .font_features(crate::right_panel::tabular())
        .text_color(content(0.42))
        .child(elapsed(ms))
        .into_any_element()
}

/// Under the name, past the mark.
fn indented(child: AnyElement) -> AnyElement {
    div()
        .pl(px(MARK + 8.))
        .min_w_0()
        .child(child)
        .into_any_element()
}

/// From the first agent's start to now while `live`, else to the last
/// change.
fn span<'a>(agents: impl Iterator<Item = &'a Agent> + Clone, live: bool, now: u64) -> Option<u64> {
    let start = agents.clone().filter_map(|a| a.started_at).min()?;
    let end = if live {
        now
    } else {
        agents.map(|a| a.updated_at).max().unwrap_or(start)
    };
    Some(end.saturating_sub(start))
}

/// How a run's agents stand, as one bar: finished, failed, working and
/// still to come.
fn progress(agents: &[&Agent]) -> AnyElement {
    let total = agents.len().max(1) as f32;
    let count = |state: State| agents.iter().filter(|a| a.state == state).count() as f32;
    let segment =
        |share: f32, color: gpui::Hsla| div().h_full().w(gpui::relative(share / total)).bg(color);
    div()
        .h(px(3.))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .bg(content(0.07))
        .flex()
        .child(segment(
            count(State::Done),
            crate::theme::success().opacity(0.75),
        ))
        .child(segment(count(State::Failed), crate::theme::danger()))
        .child(segment(count(State::Stopped), content(0.25)))
        .child(segment(count(State::Running), live_color().opacity(0.45)))
        .into_any_element()
}

/// What it does now (`Bash` and its command), or what it reported.
fn detail_line(agent: &Agent) -> Option<AnyElement> {
    let failed = agent.state == State::Failed;
    if !agent.state.active()
        && let Some(summary) = agent.summary.clone()
    {
        return Some(
            div()
                .text_size(px(11.5))
                .line_clamp(2)
                .text_color(if failed {
                    crate::theme::danger()
                } else {
                    content(0.55)
                })
                .child(summary)
                .into_any_element(),
        );
    }
    let step = agent.last()?;
    Some(step_line(
        step,
        if agent.state.active() { 0.62 } else { 0.42 },
    ))
}

/// One step: the tool's mark and name, then its command or file in mono;
/// narration as plain text.
fn step_line(step: &Step, alpha: f32) -> AnyElement {
    let row = div()
        .flex()
        .items_center()
        .gap(px(5.))
        .min_w_0()
        .text_size(px(11.))
        .child(icon(tool_glyph(step.tool.as_deref()), 11.).text_color(content(alpha * 0.75)));
    match &step.tool {
        Some(tool) => row
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(content(alpha))
                    .child(tool.clone()),
            )
            .when(!step.text.is_empty(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(crate::fonts::mono())
                        .text_size(px(10.5))
                        .text_color(content(alpha * 0.75))
                        .child(step.text.clone()),
                )
            }),
        None => row.child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(content(alpha * 0.85))
                .child(step.text.clone()),
        ),
    }
    .into_any_element()
}

/// Its latest steps, oldest first, on a rail; the newest reads brightest.
fn work_log(agent: &Agent) -> AnyElement {
    let last = agent.recent.len().saturating_sub(1);
    div()
        .mt_1()
        .pl_2()
        .border_l_1()
        .border_color(content(0.08))
        .flex()
        .flex_col()
        .gap(px(4.))
        .when(agent.tools > agent.recent.len(), |d| {
            d.child(
                div()
                    .text_size(px(10.5))
                    .text_color(content(0.3))
                    .child(format!(
                        "{} earlier step{}",
                        agent.tools - agent.recent.len(),
                        if agent.tools - agent.recent.len() == 1 {
                            ""
                        } else {
                            "s"
                        }
                    )),
            )
        })
        .children(agent.recent.iter().enumerate().map(|(ix, step)| {
            step_line(
                step,
                if ix == last && agent.state.active() {
                    0.7
                } else {
                    0.45
                },
            )
        }))
        .into_any_element()
}

fn tool_glyph(tool: Option<&str>) -> &'static str {
    match tool {
        None => "message-square",
        Some("Bash" | "BashOutput" | "KillShell" | "PowerShell" | "Monitor") => "terminal",
        Some("Read" | "Grep" | "Glob" | "LS" | "ToolSearch") => "search",
        Some("WebFetch" | "WebSearch") => "globe",
        Some("Edit" | "Write" | "MultiEdit" | "NotebookEdit") => "pencil-line",
        Some("Task" | "Agent") => "bot",
        Some(_) => "sparkles",
    }
}

fn state_label(state: State) -> &'static str {
    match state {
        State::Running => "Running",
        State::Done => "Done",
        State::Failed => "Failed",
        State::Stopped => "Stopped",
    }
}

fn elapsed(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let (minutes, rest) = (seconds / 60, seconds % 60);
    if minutes < 60 {
        return format!("{minutes}m {rest:02}s");
    }
    format!("{}h {:02}m", minutes / 60, minutes % 60)
}

impl AgentsPane {
    fn delegated_row(&self, item: &ChildAgentItem, now: u64, cx: &mut Context<Self>) -> AnyElement {
        let key = format!("del:{}", item.id);
        let mark = match item.status {
            ChildStatus::Working => self.mark(&key, State::Running),
            ChildStatus::NeedsInput => mark_slot(
                icon("circle-alert", 13.)
                    .text_color(crate::theme::warning())
                    .into_any_element(),
            ),
            ChildStatus::Done => self.mark(&key, State::Done),
            ChildStatus::Failed => self.mark(&key, State::Failed),
            ChildStatus::Cancelled => self.mark(&key, State::Stopped),
        };
        let provider_label = Kind::from_id(&item.provider).label();
        let meta = match item.model.as_deref().filter(|m| !m.is_empty()) {
            Some(model) => format!("{provider_label} · {model}"),
            None => provider_label.to_owned(),
        };
        let clock = if item.started_at > 0 {
            let end = item.finished_at.unwrap_or(now);
            Some(elapsed(end.saturating_sub(item.started_at)))
        } else {
            None
        };
        let parent = self.chat.as_ref().map(|(id, _)| *id);
        let child_session = match &item.source {
            ChildSource::Delegated { session_id, .. } => *session_id,
            _ => None,
        };
        let worktree_badge = match &item.source {
            ChildSource::Delegated {
                worktree_branch: Some(_),
                changed_files,
                ..
            } if !changed_files.is_empty() => Some(format!("wt · +{}", changed_files.len())),
            ChildSource::Delegated {
                worktree_branch: Some(_),
                ..
            } => Some("wt".to_owned()),
            ChildSource::Delegated {
                worktree_applied: true,
                ..
            } => Some("applied".to_owned()),
            _ => None,
        };
        div()
            .id(SharedString::from(format!("agents-del-{}", item.id)))
            .role(Role::Button)
            .px_2()
            .py_1p5()
            .rounded_md()
            .border_1()
            .border_color(if item.status == ChildStatus::NeedsInput {
                crate::theme::warning().opacity(0.4)
            } else {
                content(0.06)
            })
            .bg(if item.status == ChildStatus::NeedsInput {
                crate::theme::warning().opacity(0.06)
            } else {
                content(0.025)
            })
            .hover(|s| s.bg(content(0.06)).border_color(content(0.12)))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap_0p5()
            .on_click(cx.listener(move |_, _, _, cx| {
                if let (Some(parent), Some(child)) = (parent, child_session) {
                    cx.emit(InspectDelegated { parent, child });
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(mark)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(content(0.9))
                            .child(item.title.clone()),
                    )
                    .when_some(worktree_badge, |d, badge| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .px_1()
                                .rounded_sm()
                                .bg(content(0.06))
                                .text_size(px(10.))
                                .text_color(content(0.55))
                                .child(badge),
                        )
                    })
                    .when_some(clock, |d, clock| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(10.5))
                                .font_features(crate::right_panel::tabular())
                                .text_color(content(0.45))
                                .child(clock),
                        )
                    }),
            )
            .child(
                div()
                    .pl(px(20.))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(px(11.))
                    .text_color(if item.status == ChildStatus::NeedsInput {
                        crate::theme::warning()
                    } else {
                        content(0.45)
                    })
                    .child(div().flex_shrink_0().child(meta))
                    .when(!item.detail.is_empty(), |d| {
                        d.child(div().text_color(content(0.25)).child("·"))
                            .child(div().flex_1().min_w_0().truncate().child(item.detail.clone()))
                    }),
            )
            .into_any_element()
    }

    /// The Finished section's fold.
    fn render_body(&self, now: u64, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let runs: Vec<AnyElement> = self
            .snapshot
            .runs
            .iter()
            .map(|run| self.run_card(run, now, cx))
            .collect();
        let (active, finished): (Vec<&Agent>, Vec<&Agent>) =
            self.snapshot.agents.iter().partition(|a| a.state.active());
        let (del_active, del_finished): (Vec<&ChildAgentItem>, Vec<&ChildAgentItem>) =
            self.delegated.iter().partition(|d| d.status.active());
        let working_count = active.len() + del_active.len();
        let finished_count = finished.len() + del_finished.len();
        // Finished subagents fold away while others work, and stay open
        // when they are all there is.
        let finished_open = self.open(FINISHED, working_count == 0 && runs.is_empty());
        let mut body: Vec<AnyElement> = runs;
        if working_count > 0 {
            body.push(self.section("Working", working_count, None, cx));
            body.extend(del_active.iter().map(|d| self.delegated_row(d, now, cx)));
            body.extend(active.iter().map(|agent| self.agent_row(agent, now, cx)));
        }
        if finished_count > 0 {
            body.push(self.section(
                "Finished",
                finished_count,
                Some((FINISHED, finished_open)),
                cx,
            ));
            if finished_open {
                body.extend(del_finished.iter().map(|d| self.delegated_row(d, now, cx)));
                body.extend(finished.iter().map(|agent| self.agent_row(agent, now, cx)));
            }
        }
        body
    }
}

/// The Finished section's fold.
const FINISHED: &str = "section:finished";
/// The header's dots.
const LIVE: &str = "live";

impl Render for AgentsPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = monocode_core::time::now_ms();
        let body = self.render_body(now, cx);
        let empty = !self.has_agents();
        div()
            .id("agents-panel")
            .debug_selector(|| "agents-panel".into())
            .track_focus(&self.focus)
            .role(Role::Group)
            .aria_label("Agents")
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.header())
            .child(
                div()
                    .id("agents-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(body)
                    .when(empty, |d| {
                        d.child(
                            div()
                                .p_3()
                                .text_size(px(12.))
                                .text_color(content(0.45))
                                .child("Subagents and workflows started in this chat show up here as they work."),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    fn agent(id: &str, state: State) -> Agent {
        Agent {
            id: id.into(),
            label: format!("agent {id}"),
            phase: None,
            state,
            model: None,
            started_at: Some(1_000),
            updated_at: 61_000,
            recent: vec![
                Step {
                    tool: Some("Read".into()),
                    text: "lib.rs".into(),
                },
                Step {
                    tool: Some("Bash".into()),
                    text: "cargo test".into(),
                },
            ],
            tools: 9,
            summary: (state == State::Done).then(|| "All green".into()),
        }
    }

    fn run(id: &str, states: &[State]) -> Run {
        Run {
            id: id.into(),
            name: format!("run {id}"),
            description: Some("Implement it".into()),
            phases: vec![
                Phase {
                    title: "Build".into(),
                    agents: states
                        .iter()
                        .enumerate()
                        .map(|(ix, s)| agent(&format!("{id}{ix}"), *s))
                        .collect(),
                },
                Phase {
                    title: "Review".into(),
                    agents: Vec::new(),
                },
            ],
            updated_at: 61_000,
        }
    }

    fn open_pane(
        cx: &mut TestAppContext,
        snapshot: Snapshot,
    ) -> (gpui::WindowHandle<AgentsPane>, VisualTestContext) {
        let window = cx.update(|cx| {
            cx.set_reduce_motion(true);
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| {
                    let mut pane = AgentsPane::new(cx);
                    pane.shown = true;
                    pane.apply(snapshot, cx);
                    pane
                })
            })
            .unwrap()
        });
        let visual = VisualTestContext::from_window(window.into(), cx);
        (window, visual)
    }

    #[gpui::test]
    fn running_runs_open_finished_ones_fold_and_a_click_flips_them(cx: &mut TestAppContext) {
        let (window, mut visual) = open_pane(
            cx,
            Snapshot {
                runs: vec![
                    run("live", &[State::Done, State::Running]),
                    run("old", &[State::Done]),
                ],
                agents: vec![agent("solo", State::Running)],
            },
        );
        let visual = &mut visual;
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("agents-agent-live1").is_some());
        assert!(visual.debug_bounds("agents-agent-old0").is_none());
        assert!(visual.debug_bounds("agents-agent-solo").is_some());
        window
            .update(visual, |pane, _, _| {
                assert!(pane.has_agents());
                assert_eq!(pane.snapshot.running(), 2);
                // The header, the live run, its working phase and two agents.
                let mut dots: Vec<&str> = pane.dots.keys().map(String::as_str).collect();
                dots.sort();
                assert_eq!(
                    dots,
                    [
                        "agent:live1",
                        "agent:solo",
                        "live",
                        "phase:live/Build",
                        "run:live"
                    ]
                );
            })
            .unwrap();

        let old = visual.debug_bounds("agents-run-old").unwrap();
        visual.simulate_click(old.center(), Default::default());
        visual.refresh().unwrap();
        // The run opens on its phases; the finished phase stays folded.
        assert!(visual.debug_bounds("agents-phase-old-Build").is_some());
        assert!(visual.debug_bounds("agents-agent-old0").is_none());
        let phase = visual.debug_bounds("agents-phase-old-Build").unwrap();
        visual.simulate_click(phase.center(), Default::default());
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("agents-agent-old0").is_some());

        let live = visual.debug_bounds("agents-run-live").unwrap();
        visual.simulate_click(live.center(), Default::default());
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("agents-agent-live1").is_none());

        // Once nothing works, the dots go.
        window
            .update(visual, |pane, _, cx| {
                pane.apply(
                    Snapshot {
                        runs: Vec::new(),
                        agents: vec![agent("solo", State::Done)],
                    },
                    cx,
                );
                assert!(pane.dots.is_empty());
            })
            .unwrap();
    }

    #[gpui::test]
    fn finished_subagents_fold_while_others_work_and_rows_open_their_steps(
        cx: &mut TestAppContext,
    ) {
        let (window, mut visual) = open_pane(
            cx,
            Snapshot {
                runs: Vec::new(),
                agents: vec![agent("busy", State::Running), agent("done", State::Done)],
            },
        );
        let visual = &mut visual;
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("agents-agent-busy").is_some());
        assert!(visual.debug_bounds("agents-agent-done").is_none());

        let finished = visual.debug_bounds("agents-section-Finished").unwrap();
        visual.simulate_click(finished.center(), Default::default());
        visual.refresh().unwrap();
        assert!(visual.debug_bounds("agents-agent-done").is_some());

        let closed = visual.debug_bounds("agents-agent-busy").unwrap();
        visual.simulate_click(closed.center(), Default::default());
        visual.refresh().unwrap();
        let open = visual.debug_bounds("agents-agent-busy").unwrap();
        assert!(open.size.height > closed.size.height);
        window
            .update(visual, |pane, _, _| {
                assert!(pane.toggled.contains("agent:busy"));
            })
            .unwrap();
    }

    #[test]
    fn clocks_and_tools_read_short() {
        assert_eq!(elapsed(59_000), "59s");
        assert_eq!(elapsed(60_000), "1m 00s");
        assert_eq!(elapsed(3_660_000), "1h 01m");
        assert_eq!(tool_glyph(Some("Bash")), "terminal");
        assert_eq!(tool_glyph(Some("Edit")), "pencil-line");
        assert_eq!(tool_glyph(None), "message-square");
        let a = agent("a", State::Running);
        let b = Agent {
            started_at: Some(5_000),
            updated_at: 90_000,
            ..agent("b", State::Done)
        };
        assert_eq!(span([&a, &b].into_iter(), true, 100_000), Some(99_000));
        assert_eq!(span([&a, &b].into_iter(), false, 100_000), Some(89_000));
    }
}
