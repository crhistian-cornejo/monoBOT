//! "In flight": what the Captains track right now, in one list. The right
//! panel shows it as a tab while anything is in flight (unless the user
//! unpinned it), and the Captains overview shows it as a section and, from
//! its header, as a popover. The list is built from state already in memory
//! (`monocode_core::mono::in_flight`); the dock choice is read and written
//! off the interface thread.
use super::*;
use gpui::{Global, Stateful, Task};
use monocode_core::{
    desktop_preferences::InFlightDock,
    mono::in_flight::{self, InFlightItem, Kind as ItemKind, State, Target},
};
use serde_json::json;

/// The app's Captains and where their In flight list lives. Set once the
/// Captains exist; the right panel's pane follows it.
pub(crate) struct InFlightHub {
    pub(crate) monos: WeakEntity<Monos>,
    pub(crate) dock: InFlightDock,
    /// The overview header's popover is open.
    pub(crate) popover: bool,
    pub(crate) anchor: AnchorSlot,
}
impl Global for InFlightHub {}

/// Registers `monos` and reads the saved dock off the interface thread.
/// Called while the Captains are made.
pub(super) fn register(monos: WeakEntity<Monos>, store: Database, cx: &mut App) {
    cx.set_global(InFlightHub {
        monos,
        dock: InFlightDock::default(),
        popover: false,
        anchor: AnchorSlot::default(),
    });
    let load = cx
        .background_executor()
        .spawn(async move { locked(&store).map(|db| InFlightDock::load(&db)).ok() });
    cx.spawn(async move |cx| {
        if let Some(dock) = load.await {
            cx.update(|cx| {
                if cx.global::<InFlightHub>().dock != dock {
                    cx.global_mut::<InFlightHub>().dock = dock;
                }
            });
        }
    })
    .detach();
}

/// The dock now in effect; the panel when nothing registered yet.
pub(crate) fn dock(cx: &App) -> InFlightDock {
    cx.try_global::<InFlightHub>()
        .map_or(InFlightDock::default(), |hub| hub.dock)
}

/// Pins the list into the right panel or back to the popover, and saves it.
pub(crate) fn set_dock(dock: InFlightDock, cx: &mut App) {
    let Some(hub) = cx.try_global::<InFlightHub>() else {
        return;
    };
    if hub.dock == dock {
        return;
    }
    let monos = hub.monos.clone();
    cx.global_mut::<InFlightHub>().dock = dock;
    cx.global_mut::<InFlightHub>().popover = false;
    if let Some(monos) = monos.upgrade() {
        let store = monos.read(cx).store.clone();
        cx.background_executor()
            .spawn(async move {
                if let Ok(db) = locked(&store) {
                    let _ = dock.save(&db);
                }
            })
            .detach();
        monos.update(cx, |_, cx| cx.notify());
    }
}

impl Monos {
    /// What the Captains track now, from what is loaded: launched sessions
    /// and their live state, `pr` and `ship` cards in the chats that are
    /// open, awaited delegations and running habits.
    pub(crate) fn in_flight_items(&mut self, cx: &mut Context<Self>) -> Vec<InFlightItem> {
        let owner = self.owner.upgrade();
        let summaries = owner
            .as_ref()
            .map(|owner| owner.read(cx).mono_session_views(cx))
            .unwrap_or_default();
        let mut launches = Vec::new();
        if let Some(owner) = &owner {
            for mono in &self.roster.monos {
                let live: Vec<_> = mono
                    .launches
                    .iter()
                    .filter(|l| !l.dismissed && !l.completed)
                    .collect();
                if live.is_empty() {
                    continue;
                }
                let views = cards::launch_views(mono, owner.read(cx), cx);
                for launch in live {
                    let Some(view) = views.get(&launch.session_id) else {
                        continue;
                    };
                    let since = summaries
                        .iter()
                        .find(|s| s.id == launch.session_id)
                        .map_or(0, |s| s.updated_at);
                    launches.push((
                        mono.id.clone(),
                        launch.session_id,
                        view.title.clone(),
                        view.state,
                        since,
                    ));
                }
            }
        }
        // Only `pr` and `ship` cards are parsed; the rest of the chat is not.
        let mut cards = Vec::new();
        for (id, chat) in &self.chats {
            for row in chat.read(cx).mono_rows(cx) {
                if row.role != "mono-card"
                    || !(row.text.contains("\"pr\"") || row.text.contains("\"ship\""))
                {
                    continue;
                }
                if let Ok(value) = serde_json::from_str::<serde_json::Value>(&row.text) {
                    cards.push((id.clone(), value, row.sent_at.unwrap_or(0)));
                }
            }
        }
        let habits: Vec<_> = self
            .running
            .values()
            .map(|run| {
                let name = self
                    .habits
                    .iter()
                    .find(|h| h.id == run.habit)
                    .map(|h| h.name.clone())
                    .unwrap_or_else(|| run.view.read(cx).summary.title.clone());
                (run.mono.clone(), run.habit.clone(), name, run.started)
            })
            .collect();
        // Only awaited delegations show, and those are in memory already:
        // painting never reads the store.
        let delegations = self.loaded_delegations();
        let pending: HashSet<&str> = delegations
            .iter()
            .filter(|d| d.reply.is_none() && self.agent_calls.pending_delegation(&d.id))
            .map(|d| d.id.as_str())
            .collect();
        let sources = in_flight::Sources {
            names: self
                .roster
                .monos
                .iter()
                .map(|m| (m.id.as_str(), m.name.as_str()))
                .collect(),
            launches: launches
                .iter()
                .map(
                    |(captain, id, title, state, since)| in_flight::LaunchInput {
                        captain,
                        session_id: *id,
                        title,
                        state,
                        since_ms: *since,
                    },
                )
                .collect(),
            cards: cards
                .iter()
                .map(|(captain, card, sent_at)| in_flight::CardInput {
                    captain,
                    card,
                    sent_at: *sent_at,
                })
                .collect(),
            delegations,
            pending,
            habits: habits
                .iter()
                .map(|(captain, id, name, since)| in_flight::HabitInput {
                    captain,
                    habit_id: id,
                    name,
                    since_ms: *since,
                })
                .collect(),
        };
        in_flight::build(&sources)
    }

    /// Opens what the item tracks, through the chat cards' own routes.
    pub(crate) fn open_in_flight(&mut self, item: &InFlightItem, cx: &mut Context<Self>) {
        if let Some(hub) = cx.try_global::<InFlightHub>()
            && hub.popover
        {
            cx.global_mut::<InFlightHub>().popover = false;
        }
        match &item.target {
            Target::Session(id) => {
                self.card_action(&item.captain, &json!({"type":"session","sessionId":id}), cx)
            }
            Target::Card(card) => {
                // A ship card opens its pull request, as a `pr` card does.
                let mut pr = json!({"type":"pr"});
                for key in ["url", "repo", "number"] {
                    if !card[key].is_null() {
                        pr[key] = card[key].clone();
                    }
                }
                self.card_action(&item.captain, &pr, cx)
            }
            // The Captain that was asked: its chat shows the request.
            Target::Agent(id) => self.card_action(id, &json!({"type":"open"}), cx),
            Target::Habit(id) => {
                if let Some(card) = id.strip_prefix("card-") {
                    self.card_action(
                        &item.captain,
                        &json!({"type":"habit","started":true,"id":card}),
                        cx,
                    );
                } else {
                    self.card_action(&item.captain, &json!({"type":"open"}), cx);
                    self.show_overview(cx);
                    self.overview_tab = OverviewTab::Habits;
                    self.route = Some(Route::Habit(id.clone()));
                    cx.notify();
                }
            }
        }
    }

    /// The Overview's section: the first few items, or nothing.
    pub(super) fn in_flight_section(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        const SHOWN: usize = 5;
        let items = self.in_flight_items(cx);
        if items.is_empty() {
            return None;
        }
        let now = monocode_core::time::now_ms();
        let more = items.len().saturating_sub(SHOWN);
        Some(
            div()
                .id("mono-in-flight-section")
                .debug_selector(|| "mono-in-flight-section".into())
                .role(Role::Group)
                .aria_label("In flight")
                .flex_shrink_0()
                .w_full()
                .px_4()
                .pt_3()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(section_label("In flight"))
                .children(items.into_iter().take(SHOWN).map(|item| {
                    row(&item, now, "section")
                        .on_click(cx.listener(move |this, _, _, cx| this.open_in_flight(&item, cx)))
                }))
                .when(more > 0, |d| {
                    d.child(
                        div()
                            .px_2()
                            .text_size(px(12.))
                            .text_color(content(0.5))
                            .child(format!("{more} more")),
                    )
                })
                .into_any_element(),
        )
    }

    /// The overview header's button and, while open, its popover.
    pub(super) fn in_flight_button(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (open, anchor) = cx
            .try_global::<InFlightHub>()
            .map(|hub| (hub.popover, hub.anchor.clone()))
            .unwrap_or_default();
        let items = if open {
            self.in_flight_items(cx)
        } else {
            Vec::new()
        };
        let now = monocode_core::time::now_ms();
        let pinned = dock(cx) == InFlightDock::Panel;
        let card = open.then(|| {
            let this = cx.entity().downgrade();
            popover("mono-in-flight-popover", Anchor::Slot(anchor.clone()))
                .align(crate::popover::Align::End)
                .width(320.)
                .max_height(420.)
                .on_dismiss(move |_, cx| {
                    if cx.has_global::<InFlightHub>() {
                        cx.global_mut::<InFlightHub>().popover = false;
                    }
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .child(
                    div()
                        .id("mono-in-flight-popover-body")
                        .debug_selector(|| "mono-in-flight-popover".into())
                        .p_1()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(section_label("In flight"))
                                .child(div().flex_1())
                                .child(if pinned {
                                    icon_button(
                                        "mono-in-flight-pin",
                                        "Unpin from the panel",
                                        "pin-off",
                                    )
                                    .debug_selector(|| "mono-in-flight-pin".into())
                                    .on_click(|_, _, cx| set_dock(InFlightDock::Popover, cx))
                                } else {
                                    icon_button("mono-in-flight-pin", "Pin to the panel", "pin")
                                        .debug_selector(|| "mono-in-flight-pin".into())
                                        .on_click(|_, _, cx| set_dock(InFlightDock::Panel, cx))
                                }),
                        )
                        .when(items.is_empty(), |d| d.child(empty()))
                        .children(items.into_iter().map(|item| {
                            row(&item, now, "popover").on_click(
                                cx.listener(move |this, _, _, cx| this.open_in_flight(&item, cx)),
                            )
                        })),
                )
        });
        div()
            .child(
                icon_button("mono-in-flight", "In flight", "rocket")
                    .debug_selector(|| "mono-in-flight".into())
                    .when(open, |d| d.bg(content(0.1)))
                    .child(anchor.probe())
                    .on_click(cx.listener(|_, _, _, cx| {
                        if cx.has_global::<InFlightHub>() {
                            let hub = cx.global_mut::<InFlightHub>();
                            hub.popover = !hub.popover;
                        }
                        cx.notify();
                    })),
            )
            .children(card)
            .into_any_element()
    }
}

fn kind_icon(kind: ItemKind) -> &'static str {
    match kind {
        ItemKind::Session => "message-multiple",
        ItemKind::PullRequest => "git-pull-request",
        ItemKind::Ship => "rocket",
        ItemKind::Delegation => "share",
        ItemKind::Habit => "clock",
    }
}

fn state_color(state: State) -> gpui::Hsla {
    match state {
        State::NeedsYou => crate::theme::warning(),
        State::Failing => crate::theme::danger(),
        State::Working => crate::theme::accent_color(),
        State::Waiting | State::Open => content(0.5),
    }
}

fn empty() -> AnyElement {
    crate::right_panel::pane_empty(
        "in-flight-empty",
        "rocket",
        "Nothing in flight. Sessions, pull requests and delegations your Captains start show up here while they run.",
    )
}

/// One item: what it is, its title, the Captain, how it stands and since when.
pub(crate) fn row(item: &InFlightItem, now: u64, place: &'static str) -> Stateful<gpui::Div> {
    let selector = format!("in-flight-{place}-{}", item.key());
    let color = state_color(item.state);
    let age = in_flight::age(item.since_ms, now);
    div()
        .id(SharedString::from(selector.clone()))
        .debug_selector(move || selector.clone())
        .role(Role::Button)
        .aria_label(format!(
            "Open {} {}, {}",
            item.kind.label().to_lowercase(),
            item.title,
            item.state.label().to_lowercase()
        ))
        .cursor_pointer()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2p5()
        .rounded_md()
        .px_2()
        .py(px(6.))
        .hover(|s| s.bg(content(0.06)))
        .child(icon(kind_icon(item.kind), 16.).text_color(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.))
                        .text_color(content(0.95))
                        .child(item.title.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(content(0.5))
                        .child(format!("{} · {}", item.captain_name, item.state.label())),
                ),
        )
        .when(!age.is_empty(), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_size(px(12.))
                    .text_color(content(0.45))
                    .font_features(crate::right_panel::tabular())
                    .child(age),
            )
        })
}

/// Emitted when the list or the dock changed, so the panel can offer or
/// drop its tab.
pub(crate) struct InFlightChanged;

/// The right panel's In flight tab.
pub(crate) struct InFlightPane {
    items: Vec<InFlightItem>,
    dock: InFlightDock,
    monos: Option<WeakEntity<Monos>>,
    focus: gpui::FocusHandle,
    refresh: Option<Task<()>>,
    watching: Vec<Subscription>,
    _hub: Subscription,
}
impl EventEmitter<InFlightChanged> for InFlightPane {}
impl Focusable for InFlightPane {
    fn focus_handle(&self, _: &App) -> gpui::FocusHandle {
        self.focus.clone()
    }
}

impl InFlightPane {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let mut pane = Self {
            items: Vec::new(),
            dock: dock(cx),
            monos: None,
            focus: cx.focus_handle(),
            refresh: None,
            watching: Vec::new(),
            _hub: cx.observe_global::<InFlightHub>(|this, cx| this.attach(cx)),
        };
        pane.attach(cx);
        pane
    }

    /// Whether the panel offers the tab: pinned, with something in flight.
    pub(crate) fn offered(&self) -> bool {
        self.dock == InFlightDock::Panel && !self.items.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn items(&self) -> &[InFlightItem] {
        &self.items
    }

    /// Follows the registered Captains and the shell they launch sessions in.
    fn attach(&mut self, cx: &mut Context<Self>) {
        let Some(hub) = cx.try_global::<InFlightHub>() else {
            return;
        };
        let (monos, dock) = (hub.monos.clone(), hub.dock);
        if dock != self.dock {
            self.dock = dock;
            cx.emit(InFlightChanged);
            cx.notify();
        }
        if self.monos.as_ref().is_some_and(|m| *m == monos) {
            return;
        }
        self.monos = Some(monos.clone());
        self.watching.clear();
        if let Some(monos) = monos.upgrade() {
            self.watching
                .push(cx.observe(&monos, |this, _, cx| this.schedule(cx)));
            if let Some(owner) = monos.read(cx).owner.upgrade() {
                self.watching
                    .push(cx.observe(&owner, |this, _, cx| this.schedule(cx)));
            }
        }
        self.schedule(cx);
    }

    /// Rebuilds once on the next turn, however many changes came in this one.
    fn schedule(&mut self, cx: &mut Context<Self>) {
        if self.refresh.is_some() {
            return;
        }
        self.refresh = Some(cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |this, cx| {
                this.refresh = None;
                this.rebuild(cx);
            });
        }));
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let Some(monos) = self.monos.as_ref().and_then(WeakEntity::upgrade) else {
            return;
        };
        let items = monos.update(cx, |m, cx| m.in_flight_items(cx));
        if items != self.items {
            let offered = self.offered();
            self.items = items;
            if offered != self.offered() {
                cx.emit(InFlightChanged);
            }
            cx.notify();
        }
    }

    fn open(&mut self, item: &InFlightItem, cx: &mut Context<Self>) {
        if let Some(monos) = self.monos.as_ref().and_then(WeakEntity::upgrade) {
            monos.update(cx, |m, cx| m.open_in_flight(item, cx));
        }
    }
}

impl Render for InFlightPane {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = monocode_core::time::now_ms();
        div()
            .id("in-flight-pane")
            .track_focus(&self.focus)
            .role(gpui::Role::Group)
            .aria_label("In flight")
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                crate::right_panel::pane_header("in-flight-header", "In flight")
                    .child(div().flex_1().child("In flight"))
                    .child(
                        crate::right_panel::icon_action(
                            "in-flight-unpin",
                            "Show as a popover",
                            "pin-off",
                            true,
                        )
                        .debug_selector(|| "in-flight-unpin".into())
                        .on_click(|_, _, cx| set_dock(InFlightDock::Popover, cx)),
                    ),
            )
            .child(
                div()
                    .id("in-flight-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_1()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .when(self.items.is_empty(), |d| d.child(empty()))
                    .children(self.items.iter().map(|item| {
                        let target = item.clone();
                        row(item, now, "panel")
                            .on_click(cx.listener(move |this, _, _, cx| this.open(&target, cx)))
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::right_panel::RightTab;
    use crate::workspace::Workspace;
    use gpui::TestAppContext;
    use monocode_core::store::Store;
    use std::sync::{Arc, Mutex};

    #[gpui::test]
    fn in_flight_tab_appears_while_a_captain_works_and_opens_the_session(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_reduce_motion(true));
        let store = Store::open(std::path::Path::new(":memory:")).unwrap();
        let code = store.create("codex", "/work/monocode").unwrap();
        let other = store.create("codex", "/work/monocode").unwrap();
        let launched = other.id;
        let mut state = Workspace::default();
        state.add_project("/work/monocode");
        state.open(code.id);
        state.right_panel_open = true;
        let saved = serde_json::to_string(&state).unwrap();
        let store = Arc::new(Mutex::new(store));
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| {
                    Shell::new(
                        store,
                        vec![code.clone(), other],
                        "/work/monocode".into(),
                        Some(saved),
                        cx,
                    )
                })
            })
            .unwrap()
        });
        cx.run_until_parked();
        let (manager, panel, captain) = window
            .update(cx, |shell, w, cx| {
                let manager = shell.mono_manager();
                manager.update(cx, |m, cx| {
                    m.create(Vec::new(), w, cx);
                    m.dismiss_settings(w, cx);
                });
                let captain = manager.read(cx).active.clone().unwrap();
                shell.open(code.id, w, cx);
                cx.notify();
                (manager, shell.right_panel.clone(), captain)
            })
            .unwrap();
        cx.run_until_parked();
        let panel = panel
            .or_else(|| {
                window
                    .update(cx, |shell, _, _| shell.right_panel.clone())
                    .unwrap()
            })
            .expect("the right panel is open");
        // Nothing in flight yet: no tab.
        window
            .update(cx, |_, _, cx| {
                assert!(!panel.read(cx).tabs().contains(&RightTab::InFlight))
            })
            .unwrap();

        // The Captain launches a session, which starts working.
        window
            .update(cx, |shell, _, cx| {
                let session = shell.mono_ensure_session(launched, cx).unwrap();
                session.update(cx, |s, cx| {
                    s.busy = true;
                    s.summary.title = "Fix the login".into();
                    cx.notify();
                });
                manager.update(cx, |m, cx| {
                    m.roster
                        .get_mut(&captain)
                        .unwrap()
                        .launches
                        .push(mono::Launch {
                            session_id: launched,
                            cwd: "/work/monocode".into(),
                            title: "Fix the login".into(),
                            harness: "codex".into(),
                            model: None,
                            origin_turn: 0,
                            notify_on_complete: false,
                            completed: false,
                            dismissed: false,
                        });
                    cx.notify();
                });
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(cx, |_, _, cx| {
                let panel = panel.read(cx);
                assert!(panel.tabs().contains(&RightTab::InFlight));
                let items = panel.in_flight.read(cx).items();
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].title, "Fix the login");
                assert_eq!(items[0].state, State::Working);
            })
            .unwrap();

        // Its tab, then the item, with real clicks.
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        visual.refresh().unwrap();
        let tab = visual
            .debug_bounds("right-panel-tab-InFlight")
            .expect("the In flight tab is in the strip");
        visual.simulate_click(tab.center(), Default::default());
        visual.run_until_parked();
        visual.refresh().unwrap();
        let selector: &'static str =
            Box::leak(format!("in-flight-panel-session-{launched}").into_boxed_str());
        let item = visual
            .debug_bounds(selector)
            .expect("the session is listed");
        visual.simulate_click(item.center(), Default::default());
        visual.run_until_parked();
        manager.read_with(visual, |m, _| {
            assert_eq!(m.active.as_deref(), Some(captain.as_str()));
            assert!(matches!(m.route, Some(Route::Session(id)) if id == launched));
        });

        // Unpinned, the tab goes; the list stays a popover in the overview.
        visual.update(|_, cx| set_dock(InFlightDock::Popover, cx));
        visual.run_until_parked();
        visual.update(|_, cx| {
            assert!(!panel.read(cx).tabs().contains(&RightTab::InFlight));
            assert_eq!(dock(cx), InFlightDock::Popover);
        });
    }
}
