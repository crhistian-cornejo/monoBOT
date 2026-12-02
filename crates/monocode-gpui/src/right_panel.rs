//! The right sidebar: reorderable Explorer, History, Browser and Video tabs,
//! plus a Terminal tab when the terminal lives in the panel. iOS and Android
//! simulators are their own columns beside this panel, not tabs. Swarm,
//! Agents and In flight stay out of the strip: focused and classic are the
//! IDE.
//!
//! With focus in the panel, Ctrl+Tab / Ctrl+Shift+Tab (or ⌘⇧] / ⌘⇧[) move
//! between its tabs; the tab strip is a Tab stop whose arrows, Home and End
//! pick a tab and Enter or Down moves into it.
use crate::{
    agents_pane::AgentsPane,
    android_pane::AndroidPane,
    browser_pane::BrowserPane,
    changes::Changes,
    explorer::Explorer,
    git_status::{GitChanged, ProjectGit},
    history::History,
    monos::in_flight::{InFlightChanged, InFlightPane},
    project_tabs::{TabLabel, TabReveal, tab_button},
    simulator_pane::SimulatorPane,
    swarm::SwarmPanel,
    theme::*,
    video_pane::VideoPane,
};
use gpui::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable, FontFeatures,
    FontWeight, Hsla, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Role,
    SharedString, Stateful, StyleRefinement, Subscription, Task, WeakEntity, Window, actions, div,
    prelude::*, px,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

actions!(
    right_panel,
    [
        NextRightTab,
        PreviousRightTab,
        FirstRightTab,
        LastRightTab,
        FocusRightPane
    ]
);

/// The panel's keys. Its context sits inside the workspace's, so Ctrl+Tab
/// and ⌘⇧] / ⌘⇧[ move between its tabs while focus is in it and between
/// the session tabs everywhere else. main.rs calls it beside
/// `explorer::bind`, before the keymap settings snapshot the defaults.
pub(crate) fn bind(cx: &mut App) {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    let panel = Some("RightPanel");
    let strip = Some("RightPanelTabs");
    cx.bind_keys([
        KeyBinding::new("ctrl-tab", NextRightTab, panel),
        KeyBinding::new("ctrl-shift-tab", PreviousRightTab, panel),
        KeyBinding::new(&format!("{modifier}-shift-]"), NextRightTab, panel),
        KeyBinding::new(&format!("{modifier}-}}"), NextRightTab, panel),
        KeyBinding::new(&format!("{modifier}-shift-["), PreviousRightTab, panel),
        KeyBinding::new(&format!("{modifier}-{{"), PreviousRightTab, panel),
        KeyBinding::new("ctrl-tab", NextRightTab, strip),
        KeyBinding::new("ctrl-shift-tab", PreviousRightTab, strip),
        KeyBinding::new("right", NextRightTab, strip),
        KeyBinding::new("left", PreviousRightTab, strip),
        KeyBinding::new("home", FirstRightTab, strip),
        KeyBinding::new("end", LastRightTab, strip),
        KeyBinding::new("enter", FocusRightPane, strip),
        KeyBinding::new("space", FocusRightPane, strip),
        KeyBinding::new("down", FocusRightPane, strip),
    ]);
}

pub(crate) const WIDTH_MIN: f32 = 220.;
/// Files, History and the rest read as a column beside the chat; wider,
/// they took room the chat needs, so it stops here.
pub(crate) const WIDTH_MAX: f32 = 420.;
pub(crate) const WIDTH_DEFAULT: f32 = 288.;
/// `count` 26px icon tabs, one unfolded label with 4px extra padding, and the gaps.
pub(crate) fn tabs_width(count: usize) -> f32 {
    tab_icons_width(count) + 64. + 4.
}
pub(crate) fn tab_icons_width(count: usize) -> f32 {
    count as f32 * 26. + count.saturating_sub(1) as f32 * 2.
}

pub(crate) fn tab_label_width(width: f32, count: usize) -> f32 {
    // The selected tab adds 2px of padding per side. Below 30px there is
    // insufficient room for a useful abbreviated label and its 6px gap.
    let available = (width - tab_icons_width(count) - 4.).max(0.);
    if available < 30. { 0. } else { available }
}

// Separators inside the inset card use its 4% hairline; dark selection is 10%.
pub(crate) fn stroke() -> Hsla {
    content(0.04)
}
pub(crate) fn selection() -> Hsla {
    content(0.1)
}
pub(crate) const DIFF_ADD: u32 = 0x6ee7b7;
/// `--color-background-base` in the default dark theme, hsl(240 0% 9%).
pub(crate) const BACKGROUND_BASE: u32 = 0x171717;

pub(crate) fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RightTab {
    #[default]
    Files,
    Changes,
    Graph,
    /// The in-app browser. Part of the saved order.
    Browser,
    /// The video player. Part of the saved order.
    Video,
    /// The project's terminal, when it opens in the panel. Never part of
    /// the saved order.
    Terminal,
    /// The board of the chat in view's swarm, while it has one. Always last
    /// and never part of the saved order.
    Swarm,
    /// The booted iOS simulator, live, while its connector is on and the
    /// project is an iOS one (macOS). Never part of the saved order.
    Simulator,
    /// The Claude chat in view's subagents and workflows, live, while it has
    /// any. Never part of the saved order.
    Agents,
    /// What the Captains track: launched sessions, open pull requests and
    /// ship cards, awaited delegations and running habits, while there is
    /// any and the list is pinned here. Never part of the saved order.
    InFlight,
}
impl RightTab {
    fn label(self) -> &'static str {
        match self {
            Self::Files => "Explorer",
            Self::Changes => "Changes",
            Self::Graph => "History",
            Self::Browser => "Browser",
            Self::Video => "Video",
            Self::Terminal => "Terminal",
            Self::Swarm => "Swarm",
            Self::Simulator => "Simulator",
            Self::Agents => "Agents",
            Self::InFlight => "In flight",
        }
    }
    /// What the tab shows, for its tip and for assistive technology.
    fn description(self) -> &'static str {
        match self {
            Self::Files => "The project's files",
            Self::Changes => "Uncommitted changes",
            Self::Graph => "Commits and branches",
            Self::Browser => "Browse the web",
            Self::Video => "Play a video",
            Self::Terminal => "The project's terminal",
            Self::Swarm => "The board of this chat's swarm",
            Self::Simulator => "The booted iOS Simulator",
            Self::Agents => "This chat's subagents and workflows",
            Self::InFlight => "What your Captains are tracking",
        }
    }
    /// Tabs that come and go, outside the saved and reorderable order.
    fn transient(self) -> bool {
        matches!(
            self,
            Self::Terminal
                | Self::Changes
                | Self::Swarm
                | Self::Simulator
                | Self::Agents
                | Self::InFlight
        )
    }
    /// loadRightPanelTabOrder: unique known tabs, the missing ones appended.
    /// Changes has no tab; the title bar's diff stat opens it.
    pub(crate) fn normalize(order: &[RightTab]) -> Vec<RightTab> {
        let mut out = Vec::new();
        for tab in order
            .iter()
            .chain(&[Self::Files, Self::Graph, Self::Browser, Self::Video])
        {
            if !tab.transient() && !out.contains(tab) {
                out.push(*tab);
            }
        }
        out
    }
}

pub(crate) enum PanelEvent {
    Tab(RightTab),
    Reordered(Vec<RightTab>),
    /// The Agents tab came or went.
    AgentsTab,
    /// An iOS or Android project came or went, so the simulator columns move.
    MobileTargets,
    /// The Simulator inspector's "Add to chat": text for the active chat's
    /// draft and an image to attach.
    AddToChat {
        text: String,
        image: std::path::PathBuf,
    },
}

/// Whether the iOS Simulator connector is on: on a Mac, switched on in
/// Settings › MCP. Reads the session defaults the app keeps in memory, no
/// disk. The tab also needs an iOS project ([`RightPanel::check_ios_project`]).
fn simulator_connector() -> bool {
    cfg!(target_os = "macos")
        && monocode_core::connectors::connector(monocode_core::simulator::mcp::SERVER).is_some_and(
            |connector| {
                monocode_core::connectors::session_state()
                    .0
                    .is_enabled(connector)
            },
        )
}

/// Tool headers share the open-file tab bar's height and bottom rule.
pub(crate) fn pane_header(id: &'static str, label: &'static str) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Toolbar)
        .aria_label(label)
        .h(px(PANE_HEADER_HEIGHT))
        .flex_shrink_0()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .border_b_1()
        .border_color(stroke())
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(content(0.85))
}

/// A tab's empty state: an icon over a note that says what will show up.
pub(crate) fn pane_empty(
    id: &'static str,
    glyph: &'static str,
    message: &'static str,
) -> AnyElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .role(Role::Status)
        .aria_label(message)
        .w_full()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .px_4()
        .py_8()
        .text_center()
        .child(icon(glyph, 16.).text_color(content(0.45)))
        .child(
            div()
                .max_w(px(240.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(content(0.5))
                .child(message),
        )
        .into_any_element()
}

/// GitChangesPanel's `IconAction`: a 20px square, ink at 55%.
pub(crate) fn icon_action(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    path: &'static str,
    enabled: bool,
) -> Stateful<gpui::Div> {
    let id = id.into();
    let label = label.into();
    let group: SharedString = format!("icon-action-{id:?}").into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tooltip(chrome_tip(label, None))
        .group(group.clone())
        .size(px(20.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .when(!enabled, |d| d.opacity(0.4))
        .when(enabled, |d| d.hover(|s| s.bg(content(0.1))))
        .child(
            icon(path, 14.)
                .text_color(content(0.55))
                .when(enabled, |i| {
                    i.group_hover(group, |s| s.text_color(content(1.)))
                }),
        )
}

/// The `animate-spin` Loader.
pub(crate) fn spinner(id: impl Into<gpui::ElementId>, path: &'static str, side: f32) -> AnyElement {
    use gpui::{Transformation, percentage};
    crate::pulse::looping(
        id,
        std::time::Duration::from_secs(1),
        crate::pulse::Rate::Smooth,
        move |delta| {
            icon(path, side).with_transformation(Transformation::rotate(percentage(delta)))
        },
    )
    .into_any_element()
}

pub(crate) fn format_integer(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if value < 0 { format!("-{out}") } else { out }
}

pub(crate) fn diff_stat_width(stats: Option<&monocode_core::scm::DiffStats>) -> f32 {
    let added = format_integer(stats.map_or(0, |s| s.additions.max(0)));
    let deleted = format_integer(stats.map_or(0, |s| s.deletions.max(0)));
    // Tabular digits at 10px, the signs, a 6px gap and 6px padding per side.
    (added.len() + deleted.len() + 2) as f32 * 6.5 + 18.
}

/// Fit the complete diff label together so one number cannot push the other
/// outside its slot. Callers include any gap that scales with their text.
pub(crate) fn diff_stat_scale(available: f32, natural: f32) -> f32 {
    (available.max(0.) / natural.max(f32::EPSILON)).clamp(0.1, 1.)
}

pub(crate) fn diff_stat(
    stats: Option<&monocode_core::scm::DiffStats>,
    width: f32,
) -> Stateful<gpui::Div> {
    let (additions, deletions) = stats.map_or((0, 0), |s| (s.additions.max(0), s.deletions.max(0)));
    let (added, deleted) = (format_integer(additions), format_integer(deletions));
    let scale = diff_stat_scale(width - 18., diff_stat_width(stats) - 18.);
    // A clean tree prints its zeros in grey: colour says something changed.
    let ink = |count: i64, add: bool| {
        if count == 0 {
            crate::theme::content(0.4)
        } else {
            crate::theme::diff_foreground(add)
        }
    };
    div()
        .id("project-diff-stat")
        .debug_selector(|| "project-diff-stat".into())
        .role(Role::Button)
        .aria_label(format!(
            "Open Changes: {added} lines added, {deleted} lines deleted"
        ))
        .w(px(width))
        .h(px(24.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(6.))
        .px_1p5()
        .rounded_md()
        .whitespace_nowrap()
        .text_size(px(10. * scale))
        .font_weight(FontWeight::MEDIUM)
        .font_features(tabular())
        .child(
            div()
                .text_color(ink(additions, true))
                .child(format!("+{added}")),
        )
        .child(
            div()
                .text_color(ink(deletions, false))
                .child(format!("-{deleted}")),
        )
}

struct TabDrag {
    tab: RightTab,
    origin: Pixels,
    offset: Pixels,
    active: bool,
}

/// The title-bar strip observes the panel so selection and drag motion
/// repaint independently of the cached pane and session tabs.
pub(crate) struct ProjectTabs {
    panel: WeakEntity<RightPanel>,
    _subscription: Subscription,
}

impl Render for ProjectTabs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.panel
            .update(cx, |panel, cx| panel.tab_strip(window, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}

pub(crate) struct RightPanel {
    pub tabs: Entity<ProjectTabs>,
    pub explorer: Entity<Explorer>,
    pub changes: Entity<Changes>,
    pub history: Entity<History>,
    focus: FocusHandle,
    /// The tab strip, a Tab stop of its own in the title bar.
    tabs_focus: FocusHandle,
    tab: RightTab,
    /// A Swarm, Agents or In flight tab that was selected when it went away
    /// (or when the app closed): it is selected again when it comes back,
    /// unless the user picked another tab in between.
    restore: Option<RightTab>,
    order: Vec<RightTab>,
    shown: bool,
    sidebar_tab: Option<RightTab>,
    /// Whether the Terminal tab follows the others; the shell draws its pane.
    terminal_tab: bool,
    pub(crate) swarm: Entity<SwarmPanel>,
    pub(crate) browser: Entity<BrowserPane>,
    pub(crate) video: Entity<VideoPane>,
    /// Made the first time its column is opened: elsewhere nothing of the
    /// simulator exists.
    simulator: Option<Entity<SimulatorPane>>,
    android: Option<Entity<AndroidPane>>,
    git: Entity<ProjectGit>,
    pub(crate) agents: Entity<AgentsPane>,
    pub(crate) in_flight: Entity<InFlightPane>,
    /// Whether the In flight tab is offered: pinned, with work in flight.
    in_flight_tab: bool,
    /// Whether the Swarm tab ends the strip.
    swarm_tab: bool,
    /// Whether the Agents tab follows it: the chat in view has agents.
    agents_tab: bool,
    /// Whether the Simulator tab is offered: the connector is on and the
    /// project is an iOS project.
    simulator_tab: bool,
    simulator_connector: bool,
    /// The project the Simulator answer is for, and the answers so far, by
    /// project folder.
    project: String,
    ios_projects: HashMap<String, bool>,
    /// The check under way, and whether the files changed while it ran.
    ios_check: Option<(String, Task<()>)>,
    ios_check_again: bool,
    /// The saved tab was the Simulator: kept so an old workspace does not
    /// treat that tab as the current one. The simulator is a column now.
    restore_simulator: bool,
    /// Whether the iOS or Android column is on screen.
    ios_dock_shown: bool,
    android_dock_shown: bool,
    android_tab: bool,
    android_projects: HashMap<String, bool>,
    android_check: Option<(String, Task<()>)>,
    android_check_again: bool,
    /// Classic reserves the title bar's height; rounded content starts at
    /// the card's top edge, below the window-wide title bar.
    top_inset: f32,
    tab_width: f32,
    drag: Option<TabDrag>,
    reveal: Option<TabReveal>,
    skip_click: bool,
    tab_bounds: Vec<crate::popover::AnchorSlot>,
    _subscriptions: Vec<Subscription>,
}
impl EventEmitter<PanelEvent> for RightPanel {}
impl Focusable for RightPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl RightPanel {
    pub(crate) fn new(
        git: Entity<ProjectGit>,
        tab: RightTab,
        order: Vec<RightTab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let explorer = cx.new(|cx| Explorer::new(git.clone(), window, cx));
        let changes = cx.new(|cx| Changes::new(git.clone(), window, cx));
        let history = cx.new(|cx| History::new(git.clone(), window, cx));
        let swarm = cx.new(SwarmPanel::new);
        let browser = cx.new(BrowserPane::new);
        let video = cx.new(VideoPane::new);
        let agents = cx.new(AgentsPane::new);
        let in_flight = cx.new(InFlightPane::new);
        let subscriptions = vec![
            cx.subscribe(&in_flight, |this, pane, _: &InFlightChanged, cx| {
                let offered = pane.read(cx).offered();
                this.set_in_flight_tab(offered, cx);
            }),
            cx.observe(&git, |_, _, cx| cx.notify()),
            cx.subscribe(&git, |this, _, _: &GitChanged, cx| {
                this.project_changed(cx);
                cx.notify();
            }),
            cx.subscribe(
                &agents,
                |this, agents, _: &crate::agents_pane::AgentsChanged, cx| {
                    let has = agents.read(cx).has_agents();
                    this.set_agents_tab(has, cx);
                },
            ),
        ];
        let panel = cx.entity();
        let tabs = cx.new(|cx| ProjectTabs {
            panel: panel.downgrade(),
            _subscription: cx.observe(&panel, |_, _, cx| cx.notify()),
        });
        let simulator_connector = simulator_connector();
        let project = git.read(cx).project().to_owned();
        let mut panel = Self {
            tabs,
            focus: cx.focus_handle(),
            tabs_focus: cx.focus_handle().tab_stop(true),
            restore: matches!(tab, RightTab::Swarm | RightTab::Agents | RightTab::InFlight)
                .then_some(tab),
            explorer,
            changes,
            history,
            swarm,
            browser,
            video,
            simulator: None,
            android: None,
            git,
            agents,
            in_flight,
            in_flight_tab: false,
            swarm_tab: false,
            agents_tab: false,
            simulator_tab: false,
            simulator_connector,
            project,
            ios_projects: HashMap::new(),
            ios_check: None,
            ios_check_again: false,
            restore_simulator: tab == RightTab::Simulator && simulator_connector,
            ios_dock_shown: false,
            android_dock_shown: false,
            android_tab: false,
            android_projects: HashMap::new(),
            android_check: None,
            android_check_again: false,
            // The board or agents that were in view may be gone, and whether
            // the project is an iOS one is not known yet; Explorer stands in.
            tab: if matches!(
                tab,
                RightTab::Swarm | RightTab::Agents | RightTab::Simulator | RightTab::InFlight
            ) {
                RightTab::Files
            } else {
                tab
            },
            order: RightTab::normalize(&order),
            shown: false,
            sidebar_tab: None,
            terminal_tab: false,
            top_inset: 0.,
            tab_width: tabs_width(3),
            drag: None,
            reveal: None,
            skip_click: false,
            tab_bounds: (0..8).map(|_| Default::default()).collect(),
            _subscriptions: subscriptions,
        };
        panel.check_ios_project(cx);
        panel.check_android_project(cx);
        panel
    }
    pub(crate) fn tab(&self) -> RightTab {
        self.tab
    }
    /// The tabs in strip order: the saved tools, with Terminal between the
    /// first and the rest when it lives here. Swarm, Agents, In flight and
    /// the simulators are not tabs.
    pub(crate) fn tabs(&self) -> Vec<RightTab> {
        let mut tabs = self.order.clone();
        if self.terminal_tab {
            tabs.insert(1.min(tabs.len()), RightTab::Terminal);
        }
        tabs
    }
    pub(crate) fn tab_button_parts(
        &self,
        tab: RightTab,
        cx: &App,
    ) -> (&'static str, &'static str, &'static str) {
        let (id, path) = match tab {
            RightTab::Files => ("right-panel-tab-Explorer", "file-script"),
            RightTab::Changes => ("right-panel-tab-Changes", "git-branch"),
            RightTab::Graph => ("right-panel-tab-History", "clock"),
            RightTab::Browser => ("right-panel-tab-Browser", "globe"),
            RightTab::Video => ("right-panel-tab-Video", "play"),
            RightTab::Terminal => ("right-panel-tab-Terminal", "terminal"),
            RightTab::Swarm => ("right-panel-tab-Swarm", "users"),
            RightTab::Simulator => ("right-panel-tab-Simulator", "smart-phone"),
            RightTab::Agents => ("right-panel-tab-Agents", "bot"),
            RightTab::InFlight => ("right-panel-tab-InFlight", "rocket"),
        };
        let label = match tab {
            // A Chief run's members are the user's monos.
            RightTab::Swarm if self.swarm.read(cx).is_crew() => "Crew",
            _ => tab.label(),
        };
        (id, label, path)
    }
    /// The iOS Simulator connector was switched on or off in Settings.
    pub(crate) fn set_simulator_connector(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.simulator_connector == on {
            return;
        }
        self.simulator_connector = on;
        if !on {
            self.restore_simulator = false;
        }
        self.sync_simulator_tab(cx);
        self.check_ios_project(cx);
    }
    #[cfg(test)]
    pub(crate) fn simulator_tab(&self) -> bool {
        self.simulator_tab
    }
    /// The SimulatorPane, if its tab has ever been shown.
    #[cfg(test)]
    pub(crate) fn simulator_pane(&self) -> Option<&Entity<SimulatorPane>> {
        self.simulator.as_ref()
    }
    /// The checkout in view changed, or its files did.
    fn project_changed(&mut self, cx: &mut Context<Self>) {
        let project = self.git.read(cx).project().to_owned();
        if project != self.project {
            self.project = project;
            // Another project's answer, or none until its check returns.
            self.restore_simulator = false;
            self.sync_simulator_tab(cx);
            self.sync_android_tab(cx);
        }
        // A cheap, shallow look again: a project may have gained (or lost)
        // its Xcode or Android project since the last one.
        self.check_ios_project(cx);
        self.check_android_project(cx);
    }
    /// Looks, off the interface thread, whether the project in view is an
    /// iOS or Swift project. Only while the connector is on: otherwise the
    /// tab is not offered whatever the answer.
    fn check_ios_project(&mut self, cx: &mut Context<Self>) {
        if !cfg!(target_os = "macos") || !self.simulator_connector {
            return;
        }
        let project = self.project.clone();
        if project.is_empty() || project == "~" {
            return;
        }
        if let Some((checking, _)) = &self.ios_check
            && *checking == project
        {
            self.ios_check_again = true;
            return;
        }
        self.ios_check_again = false;
        let work = cx.background_executor().spawn({
            let project = project.clone();
            async move {
                monocode_core::simulator::mcp::project::is_ios_project(std::path::Path::new(
                    &project,
                ))
            }
        });
        let checking = project.clone();
        let task = cx.spawn(async move |this, cx| {
            let ios = work.await;
            let _ = this.update(cx, |this, cx| {
                this.ios_check = None;
                this.ios_projects.insert(project.clone(), ios);
                if this.project == project {
                    this.sync_simulator_tab(cx);
                    this.restore_simulator = false;
                }
                if std::mem::take(&mut this.ios_check_again) {
                    this.check_ios_project(cx);
                }
            });
        });
        self.ios_check = Some((checking, task));
    }
    /// Offers the iOS column, or takes it away, from the connector and the
    /// project's last answer.
    fn sync_simulator_tab(&mut self, cx: &mut Context<Self>) {
        let enabled = cfg!(target_os = "macos")
            && self.simulator_connector
            && self.ios_projects.get(&self.project) == Some(&true);
        if self.simulator_tab == enabled {
            return;
        }
        self.simulator_tab = enabled;
        self.restore_simulator = false;
        if !enabled && self.tab == RightTab::Simulator {
            self.show(RightTab::Files, cx);
        }
        cx.emit(PanelEvent::MobileTargets);
        cx.notify();
    }
    fn check_android_project(&mut self, cx: &mut Context<Self>) {
        let project = self.project.clone();
        if project.is_empty() || project == "~" {
            return;
        }
        if let Some((checking, _)) = &self.android_check
            && *checking == project
        {
            self.android_check_again = true;
            return;
        }
        self.android_check_again = false;
        let work = cx.background_executor().spawn({
            let project = project.clone();
            async move {
                monocode_core::simulator::mcp::project::is_android_project(std::path::Path::new(
                    &project,
                ))
            }
        });
        let checking = project.clone();
        let task = cx.spawn(async move |this, cx| {
            let android = work.await;
            let _ = this.update(cx, |this, cx| {
                this.android_check = None;
                this.android_projects.insert(project.clone(), android);
                if this.project == project {
                    this.sync_android_tab(cx);
                }
                if std::mem::take(&mut this.android_check_again) {
                    this.check_android_project(cx);
                }
            });
        });
        self.android_check = Some((checking, task));
    }
    fn sync_android_tab(&mut self, cx: &mut Context<Self>) {
        let enabled = self.android_projects.get(&self.project) == Some(&true);
        if self.android_tab == enabled {
            return;
        }
        self.android_tab = enabled;
        cx.emit(PanelEvent::MobileTargets);
        cx.notify();
    }
    /// Whether the project in view builds for iOS and for Android.
    pub(crate) fn mobile_offers(&self) -> (bool, bool) {
        (self.simulator_tab, self.android_tab)
    }
    /// Shows or hides the simulator columns. A column that has never been
    /// opened does not start its device.
    pub(crate) fn set_docks(&mut self, ios: bool, android: bool, cx: &mut Context<Self>) {
        let ios = ios && self.simulator_tab;
        let android = android && self.android_tab;
        if self.ios_dock_shown == ios
            && self.android_dock_shown == android
            && !(ios && self.simulator.is_none())
            && !(android && self.android.is_none())
        {
            return;
        }
        self.ios_dock_shown = ios;
        self.android_dock_shown = android;
        if ios {
            self.simulator(cx)
                .update(cx, |pane, cx| pane.set_shown(true, cx));
        } else if let Some(pane) = &self.simulator {
            pane.update(cx, |pane, cx| pane.set_shown(false, cx));
        }
        if android {
            self.android_pane(cx)
                .update(cx, |pane, cx| pane.set_shown(true, cx));
        } else if let Some(pane) = &self.android {
            pane.update(cx, |pane, cx| pane.set_shown(false, cx));
        }
        cx.notify();
    }
    pub(crate) fn ios_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.simulator(cx).into_any_element()
    }
    pub(crate) fn android_body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.android_pane(cx).into_any_element()
    }
    /// The pane, made the first time it is shown.
    fn simulator(&mut self, cx: &mut Context<Self>) -> Entity<SimulatorPane> {
        if let Some(simulator) = &self.simulator {
            return simulator.clone();
        }
        let simulator = cx.new(SimulatorPane::new);
        self._subscriptions.push(cx.subscribe(
            &simulator,
            |_, _, event: &crate::simulator_pane::SimulatorEvent, cx| {
                let crate::simulator_pane::SimulatorEvent::AddToChat { text, image } = event;
                cx.emit(PanelEvent::AddToChat {
                    text: text.clone(),
                    image: image.clone(),
                });
            },
        ));
        self.simulator = Some(simulator.clone());
        simulator
    }
    fn android_pane(&mut self, cx: &mut Context<Self>) -> Entity<AndroidPane> {
        if let Some(pane) = &self.android {
            return pane.clone();
        }
        let pane = cx.new(AndroidPane::new);
        self.android = Some(pane.clone());
        pane
    }
    pub(crate) fn swarm_tab(&self) -> bool {
        self.swarm_tab
    }
    pub(crate) fn agents_tab(&self) -> bool {
        self.agents_tab
    }
    /// Adds or removes the Agents tab; Explorer takes over when it goes.
    fn set_agents_tab(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.agents_tab == enabled {
            return;
        }
        self.agents_tab = enabled;
        if !enabled && self.tab == RightTab::Agents {
            self.show(RightTab::Files, cx);
        }
        cx.emit(PanelEvent::AgentsTab);
        cx.notify();
    }
    /// Adds or removes the In flight tab; Explorer takes over when it goes.
    fn set_in_flight_tab(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.in_flight_tab == enabled {
            return;
        }
        self.in_flight_tab = enabled;
        if !enabled && self.tab == RightTab::InFlight {
            self.show(RightTab::Files, cx);
        }
        cx.notify();
    }
    /// Adds or removes the Swarm tab; Explorer takes over when it goes.
    pub(crate) fn set_swarm_tab(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.swarm_tab == enabled {
            return;
        }
        self.swarm_tab = enabled;
        if !enabled && self.tab == RightTab::Swarm {
            self.show(RightTab::Files, cx);
        }
        cx.notify();
    }
    /// A transient tab came or went. The IDE no longer puts these back on
    /// the strip, so nothing calls this.
    #[allow(dead_code)]
    fn transient_changed(&mut self, tab: RightTab, enabled: bool, cx: &mut Context<Self>) {
        if !enabled && self.tab == tab {
            self.show(RightTab::Files, cx);
            self.restore = Some(tab);
        } else if enabled && self.restore == Some(tab) && self.tab == RightTab::Files {
            self.restore = None;
            self.show(tab, cx);
        }
    }
    /// Adds or removes the Terminal tab; Explorer takes over when it goes.
    pub(crate) fn set_terminal_tab(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.terminal_tab == enabled {
            return;
        }
        self.terminal_tab = enabled;
        if !enabled && self.tab == RightTab::Terminal {
            self.show(RightTab::Files, cx);
        }
        cx.notify();
    }
    pub(crate) fn set_show_excluded(&mut self, show: bool, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.set_show_excluded(show, cx));
    }
    pub(crate) fn top_inset(&self) -> f32 {
        self.top_inset
    }
    pub(crate) fn set_top_inset(&mut self, height: f32, cx: &mut Context<Self>) {
        if self.top_inset != height {
            self.top_inset = height;
            cx.notify();
        }
    }
    pub(crate) fn set_tab_width(&mut self, width: f32, cx: &mut Context<Self>) {
        if self.tab_width != width {
            self.tab_width = width;
            cx.notify();
        }
    }
    /// The panes read and poll only while their tab is on screen.
    pub(crate) fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown == shown {
            return;
        }
        self.shown = shown;
        self.sync_panes(cx);
    }
    /// The user's pick: a remembered tab no longer comes back.
    pub(crate) fn select(&mut self, tab: RightTab, cx: &mut Context<Self>) {
        self.restore = None;
        self.show(tab, cx);
    }
    fn show(&mut self, tab: RightTab, cx: &mut Context<Self>) {
        self.restore_simulator = false;
        if self.tab != tab {
            self.reveal = Some(TabReveal::new(tab, self.tab));
        }
        self.tab = tab;
        self.sync_panes(cx);
        cx.emit(PanelEvent::Tab(tab));
        cx.notify();
    }
    pub(crate) fn set_sidebar_tab(&mut self, tab: Option<RightTab>, cx: &mut Context<Self>) {
        if self.sidebar_tab != tab {
            self.sidebar_tab = tab;
            self.sync_panes(cx);
        }
    }
    fn sync_panes(&mut self, cx: &mut Context<Self>) {
        let (shown, tab) = match self.sidebar_tab {
            Some(tab) => (true, tab),
            None => (self.shown, self.tab),
        };
        self.explorer.update(cx, |e, cx| {
            e.set_enabled(shown && tab == RightTab::Files, cx)
        });
        self.changes.update(cx, |c, cx| {
            c.set_enabled(shown && tab == RightTab::Changes, cx)
        });
        self.history.update(cx, |h, cx| {
            h.set_enabled(shown && tab == RightTab::Graph, cx)
        });
        self.swarm
            .update(cx, |s, cx| s.set_shown(shown && tab == RightTab::Swarm, cx));
        self.browser.update(cx, |pane, cx| {
            pane.set_shown(shown && tab == RightTab::Browser, cx)
        });
        self.video.update(cx, |pane, cx| {
            pane.set_shown(shown && tab == RightTab::Video, cx)
        });
        // The simulator columns own their panes. A leftover Simulator tab
        // from an older workspace still shows the iOS pane here.
        let simulator = shown && tab == RightTab::Simulator && self.simulator_tab;
        if simulator {
            self.simulator(cx).update(cx, |s, cx| s.set_shown(true, cx));
        }
        self.agents.update(cx, |a, cx| {
            a.set_shown(shown && tab == RightTab::Agents, cx)
        });
    }
    fn has_project(&self, cx: &App) -> bool {
        let project = self.git.read(cx).project();
        !project.is_empty() && project != "~"
    }
    pub(crate) fn focus_pane(&self, window: &mut Window, cx: &mut App) {
        let focus = match (self.shown, self.tab) {
            // Without a project folder Explorer draws no focus target: the
            // panel keeps focus so its keys keep working.
            (true, RightTab::Files) if self.has_project(cx) => self.explorer.focus_handle(cx),
            (true, RightTab::Graph) => self.history.focus_handle(cx),
            (true, RightTab::Browser) => self.browser.focus_handle(cx),
            (true, RightTab::Video) => self.video.focus_handle(cx),
            (true, RightTab::Simulator) if self.simulator_tab => self
                .simulator
                .as_ref()
                .map_or_else(|| self.focus.clone(), |s| s.focus_handle(cx)),
            (true, RightTab::Agents) => self.agents.focus_handle(cx),
            (true, RightTab::InFlight) => self.in_flight.focus_handle(cx),
            _ => self.focus.clone(),
        };
        window.focus(&focus, cx);
    }
    /// Moves `delta` tabs along the strip, wrapping, or to an end with
    /// `delta` of `isize::MIN` / `isize::MAX`.
    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let tabs = self.tabs();
        if tabs.is_empty() {
            return;
        }
        let len = tabs.len() as isize;
        let at = tabs.iter().position(|t| *t == self.tab).unwrap_or(0) as isize;
        let next = match delta {
            isize::MIN => 0,
            isize::MAX => len - 1,
            _ => (at + delta).rem_euclid(len),
        };
        self.select(tabs[next as usize], cx);
    }
    /// Ctrl+Tab and the like with focus in the panel: the next tab, and
    /// focus moves into it.
    fn cycle(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        self.step(delta, cx);
        self.focus_pane(window, cx);
    }
    #[cfg(test)]
    pub(crate) fn tabs_focus(&self) -> &FocusHandle {
        &self.tabs_focus
    }
    pub(crate) fn finish_opening(&self, window: &mut Window, cx: &mut App) {
        if self.focus.is_focused(window) {
            self.focus_pane(window, cx);
        }
    }

    fn start_drag(&mut self, tab: RightTab, event: &MouseDownEvent) {
        self.drag = Some(TabDrag {
            tab,
            origin: event.position.x,
            offset: px(0.),
            active: false,
        });
    }
    fn move_drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let tabs = self.tabs();
        let Some(drag) = &mut self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.finish_drag(cx);
            return;
        }
        drag.offset = event.position.x - drag.origin;
        if !drag.active && drag.offset.abs() < px(4.) {
            return;
        }
        drag.active = true;
        // Swap with a neighbour once the dragged tab's centre crosses its centre.
        // Terminal holds its slot, outside the reorderable tabs.
        let Some(from) = tabs.iter().position(|t| *t == drag.tab) else {
            return;
        };
        let bounds: Vec<Option<Bounds<Pixels>>> = tabs
            .iter()
            .zip(&self.tab_bounds)
            .map(|(tab, slot)| slot.get().filter(|_| !tab.transient()))
            .collect();
        if let Some(Some(own)) = bounds.get(from) {
            let centre = own.center().x + drag.offset;
            let target = bounds
                .iter()
                .enumerate()
                .filter(|(ix, _)| *ix != from)
                .find(|(ix, b)| {
                    b.is_some_and(|b| {
                        if *ix > from {
                            centre > b.center().x
                        } else {
                            centre < b.center().x
                        }
                    })
                })
                .map(|(ix, _)| ix);
            if let Some(to) = target
                && let Some(Some(other)) = bounds.get(to)
            {
                // A selected tab includes its label, so moving right crosses
                // the other tabs' widths rather than the selected tab's width.
                let shift = if to > from {
                    other.right() - own.right()
                } else {
                    other.left() - own.left()
                };
                let (a, b) = (
                    self.order.iter().position(|t| *t == tabs[from]),
                    self.order.iter().position(|t| *t == tabs[to]),
                );
                if let (Some(a), Some(b)) = (a, b) {
                    self.order.swap(a, b);
                }
                drag.origin += shift;
                drag.offset -= shift;
            }
        }
        cx.notify();
    }
    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take()
            && drag.active
        {
            self.skip_click = true;
            cx.emit(PanelEvent::Reordered(self.order.clone()));
            cx.notify();
        }
    }

    fn tab_strip(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let progress = self
            .reveal
            .as_ref()
            .and_then(|reveal| reveal.progress(self.tab, window, cx));
        let dragging = self
            .drag
            .as_ref()
            .filter(|d| d.active)
            .map(|d| (d.tab, d.offset));
        let tabs = self.tabs();
        let count = tabs.len();
        // The ring marks the selected tab while the strip has keyboard focus.
        let ring = self.tabs_focus.is_focused(window) && window.last_input_was_keyboard();
        let tabs: Vec<AnyElement> = tabs
            .into_iter()
            .enumerate()
            .map(|(ix, tab)| {
                let active = self.tab == tab;
                let (id, label, path) = self.tab_button_parts(tab, cx);
                let unfolded = match progress {
                    Some((_, p)) if active => p,
                    Some((closing, p)) if tab == closing => 1. - p,
                    _ if active => 1.,
                    _ => 0.,
                };
                let shift = dragging.filter(|(t, _)| *t == tab).map(|(_, o)| o);
                div()
                    .relative()
                    .flex_shrink_0()
                    .flex()
                    .items_stretch()
                    // Keep the measured slot still while its button follows
                    // the pointer; drag offsets are relative to the slot.
                    .child(self.tab_bounds[ix].probe())
                    .child(
                        tab_button(
                            id,
                            TabLabel::from(label).max_width(tab_label_width(self.tab_width, count)),
                            path,
                            active,
                            false,
                            unfolded,
                            window,
                        )
                        .relative()
                        .when_some(shift, |d, o| d.left(o))
                        .when(!active && shift.is_some(), |d| {
                            d.opacity(1.).text_color(content(1.))
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, _| {
                                this.start_drag(tab, event)
                            }),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if std::mem::take(&mut this.skip_click) {
                                    return;
                                }
                                this.select(tab, cx);
                                this.focus_pane(window, cx);
                            },
                        )),
                    )
                    .when(ring && active, |d| {
                        d.child(
                            div()
                                .debug_selector(|| "right-panel-tab-focus-ring".into())
                                .absolute()
                                .inset_0()
                                .rounded_md()
                                .border_2()
                                .border_color(content(0.8)),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .id("right-panel-tabs")
            .debug_selector(|| "right-panel-tabs".into())
            .role(Role::TabList)
            .aria_label(format!(
                "Project tools: {}, {}",
                self.tab.label(),
                self.tab.description()
            ))
            .track_focus(&self.tabs_focus)
            .key_context("RightPanelTabs")
            .on_action(cx.listener(|this, _: &NextRightTab, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousRightTab, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &FirstRightTab, _, cx| this.step(isize::MIN, cx)))
            .on_action(cx.listener(|this, _: &LastRightTab, _, cx| this.step(isize::MAX, cx)))
            .on_action(cx.listener(|this, _: &FocusRightPane, window, cx| {
                if this.shown {
                    this.focus_pane(window, cx);
                }
            }))
            .h(px(TITLE_BAR_HEIGHT))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .on_mouse_move(
                cx.listener(|this, event: &MouseMoveEvent, _, cx| this.move_drag(event, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.finish_drag(cx)),
            )
            .children(tabs)
            .into_any_element()
    }
}

impl Render for RightPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane: AnyElement = match self.tab {
            RightTab::Files => self
                .explorer
                .clone()
                .cached(StyleRefinement::default().flex_1().min_h_0().w_full())
                .into_any_element(),
            RightTab::Changes => self
                .changes
                .clone()
                .cached(StyleRefinement::default().flex_1().min_h_0().w_full())
                .into_any_element(),
            RightTab::Graph => self
                .history
                .clone()
                .cached(StyleRefinement::default().flex_1().min_h_0().w_full())
                .into_any_element(),
            RightTab::Browser => self.browser.clone().into_any_element(),
            RightTab::Video => self.video.clone().into_any_element(),
            RightTab::Swarm => self
                .swarm
                .clone()
                .cached(StyleRefinement::default().flex_1().min_h_0().w_full())
                .into_any_element(),
            RightTab::Agents => self.agents.clone().into_any_element(),
            RightTab::InFlight => self.in_flight.clone().into_any_element(),
            RightTab::Simulator if self.simulator_tab => self.simulator(cx).into_any_element(),
            // The connector was switched off, or the project is not an iOS
            // one, while its tab was open.
            RightTab::Simulator => self
                .explorer
                .clone()
                .cached(StyleRefinement::default().flex_1().min_h_0().w_full())
                .into_any_element(),
            // The shell paints the terminal over this pane.
            RightTab::Terminal => div().into_any_element(),
        };
        div()
            .id("right-panel")
            .track_focus(&self.focus)
            .key_context("RightPanel")
            .on_action(cx.listener(|this, _: &NextRightTab, window, cx| this.cycle(1, window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousRightTab, window, cx| this.cycle(-1, window, cx)),
            )
            .role(Role::Group)
            .aria_label(format!("Project tools: {}", self.tab.label()))
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .when(self.top_inset > 0., |d| {
                d.child(
                    div()
                        .h(px(self.top_inset))
                        .flex_shrink_0()
                        .border_b_1()
                        .border_color(stroke()),
                )
            })
            .child(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_order_keeps_known_tabs_once() {
        assert_eq!(
            RightTab::normalize(&[RightTab::Graph, RightTab::Graph]),
            [
                RightTab::Graph,
                RightTab::Files,
                RightTab::Browser,
                RightTab::Video
            ]
        );
        assert_eq!(
            RightTab::normalize(&[RightTab::Changes, RightTab::Graph]),
            [
                RightTab::Graph,
                RightTab::Files,
                RightTab::Browser,
                RightTab::Video
            ]
        );
        assert_eq!(format_integer(1234567), "1,234,567");
        assert_eq!(format_integer(12), "12");
    }
}

#[cfg(test)]
mod keyboard_tests {
    use super::*;
    use gpui::{TestAppContext, VisualTestContext};

    /// The title bar's strip and the panel, as the shell lays them out.
    struct Frame(Entity<RightPanel>);
    impl Render for Frame {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let panel = self.0.read(cx);
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(panel.tabs.clone())
                .child(self.0.clone())
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<RightPanel>, VisualTestContext) {
        cx.update(|cx| {
            cx.set_reduce_motion(true);
            bind(cx);
        });
        let window = cx.update(|cx| {
            cx.open_window(Default::default(), |window, cx| {
                let git = cx.new(|cx| ProjectGit::new("~".into(), cx));
                let panel = cx.new(|cx| {
                    RightPanel::new(
                        git,
                        RightTab::Files,
                        vec![RightTab::Files, RightTab::Graph],
                        window,
                        cx,
                    )
                });
                cx.new(|_| Frame(panel))
            })
            .unwrap()
        });
        let panel = window.root(cx).unwrap().read_with(cx, |f, _| f.0.clone());
        let visual = VisualTestContext::from_window(window.into(), cx);
        visual.run_until_parked();
        (panel, visual)
    }

    #[gpui::test]
    fn ctrl_tab_in_the_panel_moves_between_its_tabs(cx: &mut TestAppContext) {
        let (panel, mut visual) = open(cx);
        panel.update(&mut visual, |panel, cx| {
            panel.set_shown(true, cx);
            panel.set_terminal_tab(true, cx);
        });
        visual.update(|window, cx| {
            let focus = panel.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        visual.run_until_parked();
        // Files, Terminal, History, Browser, Video.
        visual.simulate_keystrokes("ctrl-tab");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Terminal);
        visual.simulate_keystrokes("ctrl-tab");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Graph);
        visual.simulate_keystrokes("ctrl-tab");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Browser);
        visual.simulate_keystrokes("ctrl-tab");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Video);
        visual.simulate_keystrokes("ctrl-tab");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Files);
        visual.simulate_keystrokes("ctrl-shift-tab");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Video);
    }

    #[gpui::test]
    fn the_tab_strip_takes_arrows_and_shows_its_focus(cx: &mut TestAppContext) {
        let (panel, mut visual) = open(cx);
        panel.update(&mut visual, |panel, cx| panel.set_shown(true, cx));
        visual.update(|window, cx| {
            let focus = panel.read(cx).tabs_focus().clone();
            window.focus(&focus, cx);
        });
        visual.simulate_keystrokes("right");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Graph);
        visual.run_until_parked();
        assert!(
            visual.debug_bounds("right-panel-tab-focus-ring").is_some(),
            "the keyboard shows where focus is"
        );
        visual.simulate_keystrokes("home");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Files);
        visual.simulate_keystrokes("end");
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Video);
        // A click on a tab is a pointer: no ring.
        let files = visual
            .debug_bounds("right-panel-tab-Explorer")
            .expect("Explorer tab");
        visual.simulate_click(files.center(), Default::default());
        visual.run_until_parked();
        assert_eq!(panel.read_with(&visual, |p, _| p.tab()), RightTab::Files);
        assert!(visual.debug_bounds("right-panel-tab-focus-ring").is_none());
    }

    #[gpui::test]
    fn a_transient_tab_that_comes_back_is_selected_again(cx: &mut TestAppContext) {
        let (panel, mut visual) = open(cx);
        panel.update(&mut visual, |panel, cx| {
            panel.set_swarm_tab(true, cx);
            panel.select(RightTab::Swarm, cx);
            // The chat with the board leaves the view, then comes back.
            panel.set_swarm_tab(false, cx);
            assert_eq!(panel.tab(), RightTab::Files);
            // The IDE does not put the board back on the strip.
            panel.set_swarm_tab(true, cx);
            assert_eq!(panel.tab(), RightTab::Files);
            // Picked away from in between, it stays put.
            panel.set_swarm_tab(false, cx);
            panel.select(RightTab::Graph, cx);
            panel.set_swarm_tab(true, cx);
            assert_eq!(panel.tab(), RightTab::Graph);
        });
    }
}
