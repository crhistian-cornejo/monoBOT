use super::*;
use crate::{
    pickers::{ModelList, ModelPicked},
    popover::{MenuAction, MenuItem, MenuStyle, Side},
    project_settings::{BackgroundDialog, Event as BackgroundEvent},
};
use gpui::{AnyView, Div, FontWeight, Stateful};
use monocode_core::mono::{heartbeat, workstreams::AgentGroup};
use monocode_core::project_appearance::{MASCOTS, ProjectAppearance};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum OverviewTab {
    Overview,
    Sessions,
    Habits,
    Documents,
    Changes,
    Activity,
    /// The Principal's News: what the bots posted on their own.
    News,
    /// The Principal's bots: who it handed work to.
    Bots,
    /// A bot's subagents: what it ran in parallel.
    Subagents,
    /// A group's members, with adding and removing.
    Members,
    /// The group's chat as a board: who asked whom, who answered.
    Board,
    /// The group's local voice call.
    Call,
    /// A workstream's pull requests, from its `ws/<slug>/` branches.
    Prs,
    /// A workstream's shared folder: plan, notes and findings.
    Files,
    /// An image bot's pictures, newest first.
    Gallery,
    /// An image bot's preset looks and formats.
    Styles,
}
/// MonoOverview's tab sets, in the order they show. A personal bot works in
/// no project: no sessions to list and no code changes, but the subagents it
/// runs in parallel, led by what its role makes (documents for the ones that
/// write, habits for the ones that run on a schedule); the Principal also
/// reads every bot's news and leads the bots. Activity sits apart, beside them, since it follows the chat.
pub(super) fn overview_tabs(mono: &Mono) -> &'static [OverviewTab] {
    use OverviewTab::*;
    if mono.is_group() {
        &[Members, Board, Call, Documents, Habits]
    } else if mono.is_workstream() {
        // Its agents, their pull requests, and the shared folder.
        &[Sessions, Prs, Files]
    } else if mono.is_principal() {
        &[News, Habits, Documents, Bots]
    } else if makes_images(mono) {
        // Its pictures first; Habits stays last for images made on a schedule.
        &[Gallery, Styles, Subagents, Documents, Habits]
    } else if mono.is_bot() {
        match mono.bot_role.as_deref() {
            // It reads in parallel and leaves papers and notes.
            Some("research") => &[Documents, Subagents, Habits],
            // Their work is the documents they leave.
            Some("documents" | "writer" | "analyst") => &[Documents, Habits, Subagents],
            _ => &[Habits, Documents, Subagents],
        }
    } else {
        &[Overview, Sessions, Documents, Habits, Changes]
    }
}
/// The Images bot, whose panel is its gallery and styles.
pub(super) fn makes_images(mono: &Mono) -> bool {
    mono.is_bot() && mono.bot_role.as_deref() == Some("images")
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    General,
    Soul,
    Memory,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Route {
    Review,
    Session(i64),
    Document(String),
    /// A cached paper's PDF, by file path.
    Paper(String),
    /// A cited paper without a PDF, by the citation's link.
    PaperRecord(String),
    Habit(String),
    NewHabit,
}
impl Route {
    pub(super) fn key(&self) -> String {
        match self {
            Self::Review => "review".into(),
            Self::Session(id) => format!("session:{id}"),
            Self::Document(id) => format!("document:{id}"),
            Self::Paper(path) => format!("paper:{path}"),
            Self::PaperRecord(url) => format!("paper-record:{url}"),
            Self::Habit(id) => format!("habit:{id}"),
            Self::NewHabit => "new-habit".into(),
        }
    }
}
pub(super) struct OpenPicker {
    pub(super) menu: Entity<Menu>,
    pub(super) anchor: Anchor,
    pub(super) width: f32,
    pub(super) align: crate::popover::Align,
    pub(super) _events: Vec<Subscription>,
}
pub(super) fn button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .cursor_pointer()
        .flex()
        .items_center()
        .gap_1p5()
        .px_2p5()
        .py_1p5()
        .rounded_md()
        .text_size(px(12.))
        .text_color(content(0.8))
        .hover(|s| s.bg(content(0.08)).text_color(content(1.)))
        .child(label)
}
pub(super) fn setting(label: &str, description: Option<&str>, control: AnyElement) -> Div {
    div()
        .min_h(px(48.))
        .flex()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(content(0.9))
                        .child(label.to_string()),
                )
                .when_some(description, |d, text| {
                    d.child(
                        div()
                            .text_size(px(12.))
                            .line_height(px(20.))
                            .text_color(content(0.4))
                            .child(text.to_string()),
                    )
                }),
        )
        .child(
            div()
                .w(px(224.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_end()
                .pr_1p5()
                .text_size(px(12.))
                .text_color(content(0.85))
                .child(control),
        )
}
pub(super) fn switch_setting(
    label: &str,
    description: &str,
    disabled: bool,
    control: AnyElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .when(disabled, |d| d.opacity(0.4))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(content(0.9))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(20.))
                        .text_color(content(0.4))
                        .truncate()
                        .child(description.to_string()),
                ),
        )
        .child(control)
}
pub(super) fn heading(title: &str, description: Option<&str>) -> Div {
    div()
        .pt_7()
        .pb_2()
        .px_1()
        .text_size(px(12.))
        .text_color(content(0.7))
        .font_weight(FontWeight::MEDIUM)
        .child(title.to_string())
        .when_some(description, |d, text| {
            d.child(
                div()
                    .line_height(px(20.))
                    .text_color(content(0.4))
                    .font_weight(FontWeight::NORMAL)
                    .child(text.to_string()),
            )
        })
}
/// The outlined, rounded card each Sub-agents, Documents and Habits row sits in.
pub(super) fn outlined<E: Styled + InteractiveElement>(element: E) -> E {
    element
        .rounded_xl()
        .border_1()
        .border_color(content(0.07))
        .bg(content(0.025))
        .hover(|s| s.bg(content(0.05)).border_color(content(0.14)))
}
enum AgentState {
    Working,
    NeedsInput,
    Idle(u64),
    Unavailable,
}
struct SubAgent<'a> {
    id: i64,
    title: String,
    harness: &'a str,
    /// The live session's model label, when it is loaded.
    model: Option<SharedString>,
    model_id: Option<&'a str>,
    place: String,
    branch: bool,
    state: AgentState,
}
/// A sub-agent the Mono started: who it is (model and provider) first, then
/// what it was asked to do and where.
fn sub_agent_card(agent: SubAgent) -> Stateful<Div> {
    let kind = Kind::from_id(agent.harness);
    let model = agent
        .model
        .unwrap_or_else(|| crate::pickers::cached_model_name(kind, agent.model_id));
    // Claude models already say who made them.
    let model: SharedString = model
        .strip_prefix("Claude ")
        .map_or(model.clone(), |short| short.to_owned().into());
    let amber: gpui::Hsla = crate::theme::warning();
    let (label, color, live): (String, gpui::Hsla, bool) = match agent.state {
        AgentState::Working => ("Working".into(), accent_color(), true),
        AgentState::NeedsInput => ("Needs approval".into(), amber, true),
        AgentState::Idle(at) => (
            monocode_core::time::relative(at, monocode_core::time::now_ms()),
            content(0.45),
            false,
        ),
        AgentState::Unavailable => ("Unavailable".into(), content(0.45), false),
    };
    let needs_input = matches!(agent.state, AgentState::NeedsInput);
    let id = agent.id;
    outlined(
        div()
            .id(("mono-launch", id as usize))
            .debug_selector(move || format!("mono-launch-{id}"))
            .role(Role::Button)
            .aria_label(format!("{}, {model}", agent.title)),
    )
    .when(needs_input, |d| {
        let mut c = amber;
        c.a = 0.45;
        d.border_color(c)
    })
    .when(matches!(agent.state, AgentState::Unavailable), |d| {
        d.opacity(0.5)
    })
    .flex_shrink_0()
    .px(px(10.))
    .py_2()
    .flex()
    .items_center()
    .gap_2p5()
    .child(
        div()
            .size(px(28.))
            .flex_shrink_0()
            .rounded_md()
            .bg(content(0.06))
            .flex()
            .items_center()
            .justify_center()
            .child(provider_icon(agent.harness, 16.)),
    )
    .child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            // What it was asked to do, and how it is doing.
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(content(1.))
                            .child(agent.title),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_size(px(11.))
                            .text_color(color)
                            .when(live, |d| {
                                d.child(div().size(px(6.)).rounded_full().bg(color))
                            })
                            .child(label),
                    ),
            )
            // Which model runs it, and where.
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .text_size(px(11.))
                    .line_height(px(16.))
                    .text_color(content(0.5))
                    .child(div().min_w_0().truncate().child(model))
                    .child(
                        div()
                            .ml_auto()
                            .min_w_0()
                            .max_w(px(160.))
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_color(content(0.4))
                            .child(
                                icon(
                                    if agent.branch {
                                        "git-branch"
                                    } else {
                                        "folder-01"
                                    },
                                    11.,
                                )
                                .text_color(content(0.4)),
                            )
                            .child(div().min_w_0().truncate().child(agent.place)),
                    ),
            ),
    )
}
pub(super) fn card() -> Div {
    div()
        .rounded_xl()
        .border_1()
        .border_color(content(0.04))
        .overflow_hidden()
        .bg(content(0.02))
        .flex()
        .flex_col()
}
/// MonoOverview's search row above the Sessions, Habits and Documents lists.
/// A labelled section inside an overview list, such as the Agents and PRs
/// tabs' groups: its name and how many it holds.
pub(super) fn list_heading(selector: String, text: String) -> AnyElement {
    div()
        .debug_selector(move || selector.clone())
        .flex_shrink_0()
        .px_1()
        .pt_2()
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(content(0.5))
        .child(text)
        .into_any_element()
}
pub(super) fn search_bar(field: Entity<Input>) -> Div {
    div()
        .h(px(36.))
        .flex_shrink_0()
        .px_2()
        .border_b_1()
        .border_color(crate::right_panel::stroke())
        .flex()
        .items_center()
        .gap_2()
        .child(icon("search", 12.))
        .child(div().flex_1().min_w_0().child(field))
}
/// Whether `haystack` contains `query`, ignoring case and surrounding spaces.
fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

pub(super) fn matches_query(query: &str, haystack: &str) -> bool {
    haystack
        .to_lowercase()
        .contains(&query.trim().to_lowercase())
}
/// monoPanelParts' EmptyState: an icon over a short, centred note.
pub(super) fn empty_state(glyph: &'static str, message: &str) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .px_6()
        .py_10()
        .text_center()
        .child(icon(glyph, 18.).text_color(content(0.55)))
        .child(
            div()
                .max_w(px(288.))
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(content(0.55))
                .child(message.to_string()),
        )
        .into_any_element()
}
pub(super) fn empty(message: &str) -> AnyElement {
    div()
        .px_5()
        .py_8()
        .text_size(px(12.))
        .line_height(px(20.))
        .text_color(content(0.45))
        .child(message.to_string())
        .into_any_element()
}
struct LookChanged {
    mono: Mono,
}
/// Enter in the name field: MonoMenu commits the name and closes.
struct LookSubmitted;
struct LookEditor {
    mono: Mono,
    /// A group's members, lead first: shown in place of the mascot and
    /// color pickers, since a group wears its members' looks.
    members: Vec<crate::composer_completion::MentionPerson>,
    name: Entity<Input>,
    color: Entity<Input>,
    settings: bool,
    custom_open: bool,
    custom: Entity<super::color_picker::ColorPicker>,
    focus: gpui::FocusHandle,
    _events: Vec<Subscription>,
}
impl EventEmitter<LookChanged> for LookEditor {}
impl EventEmitter<LookSubmitted> for LookEditor {}
impl LookEditor {
    fn new(
        mono: Mono,
        members: Vec<crate::composer_completion::MentionPerson>,
        cx: &mut Context<Self>,
    ) -> Self {
        let label = if mono.is_group() {
            "Group name"
        } else if super::agents::is_captain(&mono) {
            "Captain name"
        } else {
            "Mono name"
        };
        let name = cx.new(|cx| {
            let mut f = Input::field(label, mono.label(), content(0.45), cx);
            f.set_text(mono.name.clone(), cx);
            f
        });
        let color = cx.new(|cx| {
            let mut f = Input::field("Custom color", "#rrggbb", content(0.4), cx);
            f.set_text(format!("#{:06x}", mono.color), cx);
            f
        });
        let custom = cx.new(|cx| super::color_picker::ColorPicker::new(mono.color, cx));
        let events = vec![
            cx.subscribe(
                &custom,
                |this, _, event: &super::color_picker::Picked, cx| {
                    this.mono.color = event.0;
                    this.color.update(cx, |field, cx| {
                        field.set_text(format!("#{:06x}", event.0), cx)
                    });
                    cx.emit(LookChanged {
                        mono: this.mono.clone(),
                    });
                    cx.notify();
                },
            ),
            cx.subscribe(&name, |this, input, _: &input::Changed, cx| {
                this.mono.name = input.read(cx).content.chars().take(40).collect();
                cx.emit(LookChanged {
                    mono: this.mono.clone(),
                });
            }),
            cx.subscribe(&name, |_, _, _: &input::Submitted, cx| {
                cx.emit(LookSubmitted)
            }),
            cx.subscribe(&color, |this, input, _: &input::Changed, cx| {
                let text = input.read(cx).content.trim();
                if text.len() == 7
                    && let Ok(color) = u32::from_str_radix(text.trim_start_matches('#'), 16)
                {
                    this.mono.color = color;
                    this.custom
                        .update(cx, |picker, cx| picker.set_color(color, cx));
                    cx.emit(LookChanged {
                        mono: this.mono.clone(),
                    });
                    cx.notify();
                }
            }),
        ];
        Self {
            mono,
            members,
            name,
            color,
            settings: false,
            custom_open: false,
            custom,
            focus: cx.focus_handle(),
            _events: events,
        }
    }
}
impl gpui::Render for LookEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.settings {
            return self.settings_controls(cx);
        }
        // MonoMenu: the name, MascotPicker and the inline ColorPicker, each
        // ten columns wide.
        const COLOR_NAMES: [&str; 9] = [
            "Blue", "Coral", "Yellow", "Green", "Pink", "Purple", "Teal", "Orange", "Indigo",
        ];
        let preset = mono::COLORS_MONO.contains(&self.mono.color);
        let swatch = |id: gpui::ElementId, label: SharedString, ring: bool, dot: AnyElement| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .aria_selected(ring)
                .flex_1()
                .min_w_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .size(px(20.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(ring, |d| d.border_2().border_color(content(0.8)))
                        .child(dot),
                )
        };
        let name = div()
            .debug_selector(|| "mono-options-name".into())
            .mb_2()
            .px_2p5()
            .py_1p5()
            .rounded_lg()
            .border_1()
            .border_color(content(0.1))
            .bg(content(0.05))
            .text_size(px(13.))
            .child(self.name.clone());
        // A group wears its members' looks: its menu lists them instead.
        if self.mono.is_group() {
            return div()
                .w_full()
                .child(name)
                .child(self.group_members())
                .into_any_element();
        }
        div()
            .w_full()
            .child(name)
            .child(
                div()
                    .mb_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .id("mono-mascot-options")
                            .role(Role::RadioGroup)
                            .aria_label("Mascot")
                            .px_1()
                            .flex()
                            .gap(px(2.))
                            .children(MASCOTS.iter().enumerate().map(|(ix, name)| {
                                let selected = self.mono.mascot == *name;
                                div()
                                    .id(("mono-mascot", ix))
                                    .debug_selector(move || format!("mono-mascot-{ix}"))
                                    .role(Role::RadioButton)
                                    .aria_label(*name)
                                    .aria_selected(selected)
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(32.))
                                    .rounded_md()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(selected, |d| {
                                        d.bg(content(0.1)).border_1().border_color(content(0.2))
                                    })
                                    .when(!selected, |d| d.hover(|s| s.bg(content(0.06))))
                                    .child(avatar::avatar(
                                        &self.mono.face_as(name),
                                        self.mono.color,
                                        "idle",
                                        20.,
                                        !selected,
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.mono.mascot = (*name).into();
                                        cx.emit(LookChanged {
                                            mono: this.mono.clone(),
                                        });
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .id("mono-color-options")
                            .role(Role::Group)
                            .aria_label("Color")
                            .child(
                                div()
                                    .px_1()
                                    .flex()
                                    .gap(px(2.))
                                    .children(mono::COLORS_MONO.into_iter().enumerate().map(
                                        |(ix, color)| {
                                            swatch(
                                                ("mono-color", ix).into(),
                                                COLOR_NAMES[ix].into(),
                                                self.mono.color == color,
                                                div()
                                                    .size(px(14.))
                                                    .rounded_full()
                                                    .bg(rgb(color))
                                                    .into_any_element(),
                                            )
                                            .debug_selector(move || format!("mono-color-{ix}"))
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.mono.color = color;
                                                    this.custom_open = false;
                                                    this.custom.update(cx, |picker, cx| {
                                                        picker.set_color(color, cx)
                                                    });
                                                    cx.emit(LookChanged {
                                                        mono: this.mono.clone(),
                                                    });
                                                    cx.notify();
                                                }),
                                            )
                                        },
                                    ))
                                    .child(
                                        swatch(
                                            "mono-custom-color".into(),
                                            "Custom color".into(),
                                            !preset || self.custom_open,
                                            div()
                                                .relative()
                                                .size(px(14.))
                                                .rounded_full()
                                                .overflow_hidden()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .map(|d| {
                                                    if preset {
                                                        d.child(
                                                            div().absolute().inset_0().child(
                                                                super::color_picker::spectrum(),
                                                            ),
                                                        )
                                                        .child(
                                                            icon("pipette", 8.)
                                                                .relative()
                                                                .text_color(gpui::white()),
                                                        )
                                                    } else {
                                                        d.bg(rgb(self.mono.color))
                                                    }
                                                })
                                                .into_any_element(),
                                        )
                                        .debug_selector(|| "mono-custom-color".into())
                                        .aria_expanded(self.custom_open)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.custom_open = !this.custom_open;
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                            .when(self.custom_open, |d| {
                                d.child(div().px_1().pt_2().child(self.custom.clone()))
                            }),
                    ),
            )
            .into_any_element()
    }
}
impl LookEditor {
    /// A group's members in its menu, lead first, each in its own mascot
    /// and color: who the group is, where a Mono shows its look.
    fn group_members(&self) -> AnyElement {
        div()
            .id("mono-options-members")
            .debug_selector(|| "mono-options-members".into())
            .role(Role::List)
            .aria_label("Members")
            .mb_2()
            .px_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .px_1()
                    .text_size(px(11.))
                    .text_color(content(0.45))
                    .child(format!("Members · {}", self.members.len())),
            )
            .child(if self.members.is_empty() {
                div()
                    .px_1()
                    .text_size(px(12.))
                    .text_color(content(0.55))
                    .child("No members yet")
                    .into_any_element()
            } else {
                div()
                    .id("mono-options-members-list")
                    .max_h(px(120.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(self.members.iter().map(|member| {
                        let id = member.id.clone();
                        let tip = match &member.note {
                            Some(note) => format!("{} · {note}", member.name),
                            None => member.name.clone(),
                        };
                        div()
                            .id(SharedString::from(format!("mono-options-member-{id}")))
                            .debug_selector(move || format!("mono-options-member-{id}"))
                            .role(Role::ListItem)
                            .aria_label(SharedString::from(tip.clone()))
                            .tooltip(text_tip(tip))
                            .max_w(px(124.))
                            .h(px(24.))
                            .pl_1()
                            .pr_2()
                            .rounded_md()
                            .bg(content(0.05))
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(avatar::avatar(
                                &member.mascot,
                                member.color,
                                "idle",
                                16.,
                                true,
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(content(0.85))
                                    .child(member.name.clone()),
                            )
                    }))
                    .into_any_element()
            })
            .into_any_element()
    }
    fn settings_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        const COLOR_NAMES: [&str; 9] = [
            "Blue", "Coral", "Yellow", "Green", "Pink", "Purple", "Teal", "Orange", "Indigo",
        ];
        div()
            .id("mono-settings-look-picker")
            .debug_selector(|| "mono-settings-look-picker".into())
            .role(Role::Dialog)
            .aria_label("Mascot and color")
            .track_focus(&self.focus)
            .p_3()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("mono-mascot-options")
                    .role(Role::RadioGroup)
                    .aria_label("Mascot")
                    .px_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(MASCOTS.chunks(5).enumerate().map(|(row, names)| {
                        div().flex().gap_1().children(names.iter().enumerate().map(
                            |(col, name)| {
                                let selected = self.mono.mascot == *name;
                                div()
                                    .id(("settings-mascot", row * 5 + col))
                                    .role(Role::RadioButton)
                                    .aria_label(*name)
                                    .aria_selected(selected)
                                    .h(px(48.))
                                    .flex_1()
                                    .min_w_0()
                                    .rounded_lg()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(selected, |d| {
                                        d.bg(content(0.1)).border_1().border_color(content(0.2))
                                    })
                                    .hover(|d| d.bg(content(0.06)))
                                    .child(avatar::avatar(
                                        &self.mono.face_as(name),
                                        self.mono.color,
                                        "idle",
                                        32.,
                                        !selected,
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.mono.mascot = (*name).into();
                                        cx.emit(LookChanged {
                                            mono: this.mono.clone(),
                                        });
                                        cx.notify();
                                    }))
                            },
                        ))
                    })),
            )
            .child(div().h(px(1.)).bg(content(0.1)))
            .child(
                div()
                    .id("mono-color-options")
                    .role(Role::Group)
                    .aria_label("Color")
                    .px_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children((0..2).map(|row| {
                        div().flex().justify_between().children((0..5).map(|col| {
                            let index = row * 5 + col;
                            if index < 9 {
                                let color = mono::COLORS_MONO[index];
                                let selected = self.mono.color == color;
                                div()
                                    .id(("settings-color", index))
                                    .role(Role::Button)
                                    .aria_label(COLOR_NAMES[index])
                                    .aria_selected(selected)
                                    .size(px(36.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .child(
                                        div()
                                            .size(px(32.))
                                            .rounded_full()
                                            .border_2()
                                            .border_color(if selected {
                                                content(0.8)
                                            } else {
                                                content(0.)
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                div().size(px(28.)).rounded_full().bg(rgb(color)),
                                            ),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.mono.color = color;
                                        this.custom_open = false;
                                        this.custom
                                            .update(cx, |picker, cx| picker.set_color(color, cx));
                                        this.color.update(cx, |f, cx| {
                                            f.set_text(format!("#{color:06x}"), cx)
                                        });
                                        cx.emit(LookChanged {
                                            mono: this.mono.clone(),
                                        });
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            } else {
                                div()
                                    .id("settings-custom-color")
                                    .role(Role::Button)
                                    .aria_label("Custom color")
                                    .tooltip(crate::theme::chrome_tip("Custom color", None))
                                    .size(px(36.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .child(
                                        div()
                                            .size(px(28.))
                                            .rounded_full()
                                            .when(
                                                !mono::COLORS_MONO.contains(&self.mono.color),
                                                |d| d.bg(rgb(self.mono.color)),
                                            )
                                            .when(
                                                mono::COLORS_MONO.contains(&self.mono.color),
                                                |d| {
                                                    d.child(
                                                        div()
                                                            .absolute()
                                                            .inset_0()
                                                            .child(super::color_picker::spectrum()),
                                                    )
                                                },
                                            )
                                            .relative()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(
                                                icon("pipette", 14.)
                                                    .relative()
                                                    .text_color(gpui::white()),
                                            ),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.custom_open = !this.custom_open;
                                        cx.notify();
                                    }))
                                    .into_any_element()
                            }
                        }))
                    })),
            )
            .when(self.custom_open, |d| {
                d.child(div().px_1().pt_2().child(self.custom.clone()))
            })
            .into_any_element()
    }
}
impl Monos {
    fn open_settings_look(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mono) = self.roster.get(id).cloned() else {
            return;
        };
        let editor = cx.new(|cx| {
            let mut editor = LookEditor::new(mono, Vec::new(), cx);
            editor.settings = true;
            editor
        });
        let focus = editor.read(cx).focus.clone();
        let changed = cx.subscribe(&editor, |this, _, event: &LookChanged, cx| {
            if let Some(mono) = this.roster.get_mut(&event.mono.id) {
                mono.mascot = event.mono.mascot.clone();
                mono.color = event.mono.color;
            }
            this.configure_chat(&event.mono.id, cx);
            this.save(cx);
        });
        let menu = cx.new(|cx| {
            Menu::new(
                "Mascot and color",
                vec![MenuItem::Custom(editor.into(), focus)],
                window,
                cx,
            )
            .width(272.)
        });
        let closed = cx.subscribe(&menu, |this, _, _: &MenuEvent, cx| {
            this.picker = None;
            cx.notify();
        });
        let anchor = Anchor::Slot(self.settings_anchor.clone());
        self.picker = Some(OpenPicker {
            menu,
            anchor,
            width: 272.,
            align: crate::popover::Align::Center,
            _events: vec![changed, closed],
        });
        cx.notify();
    }
    pub(super) fn field(
        &mut self,
        key: &str,
        label: &str,
        text: String,
        multi: bool,
        cx: &mut Context<Self>,
    ) -> Entity<Input> {
        if let Some(field) = self.fields.get(key) {
            return field.clone();
        }
        let label = label.to_string();
        let field = cx.new(|cx| {
            let mut f = if multi {
                Input::markdown_editor(&label, cx)
            } else if key.starts_with("memory-fact:") || key.starts_with("memory-edit:") {
                Input::memory_fact(&label, cx)
            } else {
                Input::field(label.clone(), label.clone(), content(0.35), cx)
            };
            f.set_font_size(
                if key.starts_with("memory-fact:") || key.starts_with("memory-edit:") {
                    12.
                } else {
                    13.
                },
            );
            f.set_placeholder(label, cx);
            f.set_text(text, cx);
            f
        });
        let key_owned = key.to_string();
        self.observations.push(
            cx.subscribe(&field, move |this, input, _: &input::Changed, cx| {
                if key_owned == "mono-specialty" || key_owned == "daily-brief-time" {
                    let text = input.read(cx).content.to_string();
                    this.bot_field_changed(&key_owned, &text, cx);
                    return;
                }
                if key_owned == "mono-name" {
                    let name = input.read(cx).content.trim().chars().take(40).collect();
                    if let Some(id) = this.active.clone() {
                        if let Some(mono) = this.roster.get_mut(&id) {
                            mono.name = name;
                        }
                        this.configure_chat(&id, cx);
                        this.save(cx);
                    }
                }
                cx.notify();
            }),
        );
        self.fields.insert(key.into(), field.clone());
        field
    }
    pub(super) fn value(&self, key: &str, cx: &App) -> String {
        self.fields
            .get(key)
            .map(|f| f.read(cx).content.to_string())
            .unwrap_or_default()
    }
    pub(super) fn topbar(&self, mono: &Mono, cx: &mut Context<Self>) -> AnyElement {
        let id = mono.id.clone();
        div()
            .absolute()
            .top_0()
            .right(px(10.))
            .h(px(40.))
            .flex()
            .items_center()
            .child(
                icon_button("mono-settings", "Mono settings", "settings")
                    .debug_selector(|| "mono-settings".into())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.settings = Some(SettingsSection::General);
                        window.focus(&this.settings_focus, cx);
                        this.reload_files(&id, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }
    /// The tab shown: one the other kind of agent was left on falls back to
    /// this kind's first.
    pub(super) fn shown_overview_tab(&self, mono: &Mono) -> OverviewTab {
        let tabs = overview_tabs(mono);
        if self.overview_tab == OverviewTab::Activity || tabs.contains(&self.overview_tab) {
            self.overview_tab
        } else {
            tabs[0]
        }
    }
    pub(super) fn select_overview(&mut self, tab: OverviewTab, cx: &mut Context<Self>) {
        if self.overview_tab == OverviewTab::Call && tab != OverviewTab::Call {
            self.call_hang_up(cx);
        }
        if tab != OverviewTab::Board {
            self.hide_group_board(cx);
        }
        if tab != OverviewTab::Changes {
            self.pause_changes(cx);
        }
        if self.route.is_some() {
            self.save_open_file(cx);
            self.route = None;
            cx.notify();
        }
        if self.overview_tab != tab {
            self.overview_reveal =
                Some(crate::project_tabs::TabReveal::new(tab, self.overview_tab));
            if tab != OverviewTab::Activity {
                self.overview_previous = tab;
            }
            self.overview_tab = tab;
            cx.notify();
        }
    }
    /// MonoSidebarHeader lives in the base page, so routed pages replace its
    /// tabs and close control together with the overview body.
    pub(super) fn original_overview_header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let owner = self.owner.clone();
        div()
            .id("original-mono-overview-header")
            .debug_selector(|| "original-mono-overview-header".into())
            .h(px(40.))
            .flex_shrink_0()
            // MonoSidebarHeader's pl-4 and OverviewTabs' -ml-2 combine
            // into an 8px inset, keeping the tab icons aligned with actions.
            .pl(px(8.))
            // The window's top-right corner: clear of client-drawn controls.
            .pr(px(12. + crate::shell::corner_controls_width(window)))
            .border_b_1()
            .border_color(content(0.07))
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.overview_controls(true, window, cx))
            .child(
                div()
                    .id("original-hide-mono-overview")
                    .debug_selector(|| "original-hide-mono-overview".into())
                    .role(Role::Button)
                    .aria_label("Hide overview")
                    .tooltip(chrome_tip("Hide overview", None))
                    .aria_toggled(gpui::Toggled::True)
                    .size(px(24.))
                    .flex_shrink_0()
                    .rounded_md()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(content(1.))
                    .hover(|s| s.bg(content(0.1)))
                    .child(icon("sidebar-right", 14.).text_color(content(1.)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let owner = owner.clone();
                        cx.spawn(async move |_, cx| {
                            let _ = owner.update_in(cx, |shell, window, cx| {
                                shell.close_mono_overview(window, cx)
                            });
                        })
                        .detach();
                    })),
            )
            .into_any_element()
    }
    pub(crate) fn overview_controls(
        &mut self,
        expand_label: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.current().is_none() {
            return div().into_any_element();
        }
        // In flight, as a popover from the header.
        let in_flight = self.in_flight_button(cx);
        let Some(mono) = self.current() else {
            return div().into_any_element();
        };
        let current = self.shown_overview_tab(mono);
        let progress = self
            .overview_reveal
            .as_ref()
            .and_then(|r| r.progress(current, window, cx));
        let tabs: Vec<(OverviewTab, &str, &str, usize)> = overview_tabs(mono)
            .iter()
            .map(|&tab| match tab {
                OverviewTab::Overview => (tab, "Overview", "dashboard", 0),
                // A workstream's sessions are its agents.
                OverviewTab::Sessions if mono.is_workstream() => {
                    (tab, "Agents", "message-multiple", mono.launches.len())
                }
                OverviewTab::Sessions => {
                    (tab, "Sub-agents", "message-multiple", mono.launches.len())
                }
                OverviewTab::Documents => {
                    let files: usize = self
                        .document_folders(&mono.id, cx)
                        .iter()
                        .map(|f| f.files.len())
                        .sum();
                    (tab, "Documents", "file", mono.documents.len() + files)
                }
                OverviewTab::Habits => (tab, "Habits", "clock", self.habits.len()),
                OverviewTab::Changes => (
                    tab,
                    "Changes",
                    "file-diff",
                    self.project_changes.count(&mono.id),
                ),
                OverviewTab::News => {
                    let unseen = self
                        .news
                        .feed_items()
                        .iter()
                        .filter(|item| !item.seen)
                        .count();
                    (tab, "News", "bell", unseen)
                }
                OverviewTab::Bots => (tab, "Bots", "users", 0),
                OverviewTab::Subagents => (tab, "Sub-agents", "users", 0),
                OverviewTab::Members => (
                    tab,
                    "Members",
                    "users",
                    mono.group.as_ref().map(|g| g.members.len()).unwrap_or(0),
                ),
                OverviewTab::Board => (tab, "Board", "share", 0),
                OverviewTab::Call => (tab, "Call", "mic-01", 0),
                OverviewTab::Prs => (tab, "PRs", "git-pull-request", self.open_pr_count(mono)),
                OverviewTab::Files => (tab, "Files", "folder-01", 0),
                OverviewTab::Gallery => (tab, "Gallery", "image-01", 0),
                OverviewTab::Styles => (tab, "Styles", "palette", 0),
                OverviewTab::Activity => (tab, "Activity", "list-bullet", 0),
            })
            .collect();
        div()
            .id("mono-overview-tabs")
            .debug_selector(|| "mono-overview-tabs".into())
            .role(Role::TabList)
            .aria_label("Mono details")
            .h(px(TITLE_BAR_HEIGHT))
            .flex_1()
            .min_w_0()
            .mr(px(2.))
            .flex()
            .items_center()
            .gap(px(2.))
            .children(tabs.into_iter().map(|(tab, label, glyph, count)| {
                let selected = current == tab;
                let unfolded = match progress {
                    Some((_, p)) if selected => p,
                    Some((closing, p)) if tab == closing => 1. - p,
                    _ if selected => 1.,
                    _ => 0.,
                };
                let id = match tab {
                    OverviewTab::Overview => "mono-overview-Overview",
                    OverviewTab::Sessions => "mono-overview-Sessions",
                    OverviewTab::Documents => "mono-overview-Documents",
                    OverviewTab::Habits => "mono-overview-Habits",
                    OverviewTab::Changes => "mono-overview-Changes",
                    OverviewTab::News => "mono-overview-News",
                    OverviewTab::Bots => "mono-overview-Bots",
                    OverviewTab::Subagents => "mono-overview-Subagents",
                    OverviewTab::Members => "mono-overview-Members",
                    OverviewTab::Board => "mono-overview-Board",
                    OverviewTab::Call => "mono-overview-Call",
                    OverviewTab::Prs => "mono-overview-Prs",
                    OverviewTab::Files => "mono-overview-Files",
                    OverviewTab::Gallery => "mono-overview-Gallery",
                    OverviewTab::Styles => "mono-overview-Styles",
                    OverviewTab::Activity => unreachable!(),
                };
                crate::project_tabs::tab_button(
                    id,
                    (label, count),
                    glyph,
                    selected,
                    tab == OverviewTab::Changes && count > 0 && !selected,
                    if expand_label { unfolded } else { 0. },
                    window,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.select_overview(tab, cx)))
            }))
            .child(crate::shell::titlebar_drag_area().flex_1().min_w_0())
            .when(current == OverviewTab::Habits, |d| {
                d.child(
                    icon_button("mono-new-habit", "New habit", "plus")
                        .debug_selector(|| "mono-new-habit".into())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.route = Some(Route::NewHabit);
                            this.clear_habit_fields();
                            cx.notify();
                        })),
                )
            })
            .child(in_flight)
            .child(
                icon_button("mono-activity", "Show activity", "list-bullet")
                    .debug_selector(|| "mono-activity".into())
                    .when(current == OverviewTab::Activity, |d| d.bg(content(0.1)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let tab = if this.overview_tab == OverviewTab::Activity {
                            this.overview_previous
                        } else {
                            OverviewTab::Activity
                        };
                        this.select_overview(tab, cx);
                    })),
            )
            .into_any_element()
    }
    pub(super) fn overview_panel(
        &mut self,
        mono: &Mono,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.overview_tab = self.shown_overview_tab(mono);
        self.ensure_changes_summary(mono, cx);
        if self.overview_tab == OverviewTab::Changes {
            self.ensure_changes(mono, window, cx);
        } else {
            self.pause_changes(cx);
        }
        let body = match self.overview_tab {
            OverviewTab::Overview => {
                let dashboard = self.dashboard(mono, window, cx);
                match self.in_flight_section(cx) {
                    Some(section) => div()
                        .size_full()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(section)
                        .child(div().flex_1().min_h_0().child(dashboard))
                        .into_any_element(),
                    None => dashboard,
                }
            }
            OverviewTab::Sessions => self.session_list(mono, cx),
            OverviewTab::Habits => self.habits_list(mono, cx),
            OverviewTab::Documents => self.document_list(mono, cx),
            OverviewTab::Changes => self.changes_list(mono, cx),
            OverviewTab::News => self.news_list(cx),
            OverviewTab::Bots => self.delegations_list(mono, cx),
            OverviewTab::Subagents => self.subagents_list(mono, cx),
            OverviewTab::Members => self.members_list(mono, cx),
            OverviewTab::Board => self.group_board(mono, cx),
            OverviewTab::Call => self.call_panel(mono, cx),
            OverviewTab::Prs => self.workstream_prs(mono, cx),
            OverviewTab::Files => self.workstream_files(mono, cx),
            OverviewTab::Gallery => self.gallery_view(mono, cx),
            OverviewTab::Styles => self.styles_view(mono, cx),
            OverviewTab::Activity => self.activity_view(mono, cx),
        };
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .child(body)
            .into_any_element()
    }
    fn session_list(&mut self, mono: &Mono, cx: &mut Context<Self>) -> AnyElement {
        let filter = self.field(
            "mono-session-search",
            if mono.is_workstream() {
                "Search agents…"
            } else {
                "Search sub-agents…"
            },
            String::new(),
            false,
            cx,
        );
        let query = filter.read(cx).content.to_lowercase();
        let views = self
            .owner
            .upgrade()
            .map(|owner| owner.read(cx).mono_session_views(cx))
            .unwrap_or_default();
        let mut launches: Vec<_> = mono
            .launches
            .iter()
            .rev()
            .filter(|l| {
                self.session_filters
                    .matches(l, views.iter().find(|v| v.id == l.session_id))
                    && format!(
                        "{} {} {}",
                        views
                            .iter()
                            .find(|v| v.id == l.session_id)
                            .map(|v| v.title.as_str())
                            .unwrap_or(&l.title),
                        views
                            .iter()
                            .find(|v| v.id == l.session_id)
                            .map(|v| v.cwd.as_str())
                            .unwrap_or(&l.cwd),
                        l.harness
                    )
                    .to_lowercase()
                    .contains(&query)
            })
            .cloned()
            .collect();
        // Most recent activity first: running or waiting sessions, then by
        // last update. Launch order alone puts re-attached old sessions on top.
        launches.sort_by_cached_key(|l| {
            std::cmp::Reverse(
                views
                    .iter()
                    .find(|v| v.id == l.session_id)
                    .map(|v| (v.busy || v.needs_input, v.updated_at)),
            )
        });
        let search_bar = search_bar(filter).child(
            icon_button("mono-session-filter", "Filter sub-agents", "filter")
                .relative()
                .child(self.session_filter_anchor.probe())
                .on_click(cx.listener(|this, _, window, cx| this.filter_menu(window, cx))),
        );
        let no_matches = launches.is_empty() && !mono.launches.is_empty();
        let workstream = mono.is_workstream();
        let empty = if workstream {
            "Tell the orchestrator the goal. Each agent it starts shows up here; open one to answer it or follow its work.".to_string()
        } else {
            format!(
                "Ask {} to hand work to a sub-agent on one of your projects, like a bug fix or a review, and it shows up here.",
                mono.label()
            )
        };
        let cards: Vec<(AgentGroup, AnyElement)> = launches
            .into_iter()
            .map(|launch| {
                let id = launch.session_id;
                let state = views.iter().find(|v| v.id == id);
                let title = state
                    .map(|s| s.title.clone())
                    .unwrap_or(launch.title.clone());
                let cwd = state.map(|s| &s.cwd).unwrap_or(&launch.cwd);
                let project = mono
                    .projects
                    .iter()
                    .find(|p| {
                        monocode_core::files::path_key(p) == monocode_core::files::path_key(cwd)
                    })
                    .unwrap_or(cwd);
                let project = std::path::Path::new(project)
                    .file_name()
                    .map_or(project.clone(), |n| n.to_string_lossy().to_string());
                let branch = state.and_then(|s| s.branch.clone());
                let group = AgentGroup::of(
                    state.is_some_and(|s| s.busy),
                    state.is_some_and(|s| s.needs_input),
                );
                let card = sub_agent_card(SubAgent {
                    id,
                    title,
                    harness: &launch.harness,
                    model: state.map(|s| s.model.clone()).filter(|m| !m.is_empty()),
                    model_id: launch.model.as_deref(),
                    place: match &branch {
                        Some(b) => format!("{project} · {b}"),
                        None => project,
                    },
                    branch: branch.is_some(),
                    state: match state {
                        Some(s) if s.needs_input => AgentState::NeedsInput,
                        Some(s) if s.busy => AgentState::Working,
                        Some(s) => AgentState::Idle(s.updated_at),
                        None => AgentState::Unavailable,
                    },
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.route = Some(Route::Session(id));
                    cx.notify();
                }))
                .into_any_element();
                (group, card)
            })
            .collect();
        // A workstream's agents by what needs the user first.
        let rows: Vec<AnyElement> = if workstream {
            let mut rows = Vec::new();
            let mut cards = cards;
            for group in AgentGroup::ALL {
                let (these, rest): (Vec<_>, Vec<_>) =
                    cards.into_iter().partition(|(g, _)| *g == group);
                cards = rest;
                if these.is_empty() {
                    continue;
                }
                rows.push(list_heading(
                    format!("mono-agents-{group:?}"),
                    format!("{} · {}", group.label(), these.len()),
                ));
                rows.extend(these.into_iter().map(|(_, card)| card));
            }
            rows
        } else {
            cards.into_iter().map(|(_, card)| card).collect()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!mono.launches.is_empty(), |d| d.child(search_bar))
            .child(
                div()
                    .id("mono-session-list")
                    .debug_selector(|| "mono-session-list".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .when(mono.launches.is_empty(), |d| {
                        d.child(empty_state("message-multiple", &empty))
                    })
                    .when(no_matches, |d| {
                        d.child(empty_state(
                            "search-01",
                            match (workstream, query.trim().is_empty()) {
                                (true, true) => "No agents match these filters.",
                                (true, false) => "No agents match this search.",
                                (false, true) => "No sub-agents match these filters.",
                                (false, false) => "No sub-agents match this search.",
                            },
                        ))
                    })
                    .children(rows),
            )
            .into_any_element()
    }
    fn document_list(&mut self, mono: &Mono, cx: &mut Context<Self>) -> AnyElement {
        let filter = self.field(
            "mono-document-search",
            "Search documents…",
            String::new(),
            false,
            cx,
        );
        let query = filter.read(cx).content.to_string();
        let documents: Vec<_> = mono
            .documents
            .iter()
            .rev()
            .filter(|d| matches_query(&query, &format!("{} {}", d.title, d.summary)))
            .collect();
        let all_folders = self.document_folders(&mono.id, cx);
        let nothing = mono.documents.is_empty() && all_folders.is_empty();
        let folders: Vec<_> = all_folders
            .into_iter()
            .filter_map(|mut folder| {
                if !matches_query(&query, &folder.title) {
                    folder
                        .files
                        .retain(|path| matches_query(&query, file_name(path)));
                }
                (!folder.files.is_empty()).then_some(folder)
            })
            .collect();
        let folder_rows: Vec<AnyElement> = folders
            .into_iter()
            .map(|folder| self.document_folder(folder, cx))
            .collect();
        let list = div()
            .id("mono-document-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_1p5()
            .when(nothing, |d| {
                d.child(empty_state(
                    "file",
                    &format!(
                        "Ask {} to write something up, like a plan or a summary, and it shows up here.",
                        mono.label()
                    ),
                ))
            })
            .when(documents.is_empty() && folder_rows.is_empty() && !nothing, |d| {
                d.child(empty_state("search-01", "No documents match this search."))
            })
            .children(folder_rows)
            .children(documents.into_iter().map(|document| {
                // MonoOverview's DocumentRow: laid out like a habit.
                let id = document.id.clone();
                let visual = matches!(document.kind.as_str(), "html" | "visual");
                let label = if visual { "Visual" } else { "Document" };
                outlined(div().id(SharedString::from(format!("mono-document-{id}"))))
                    .debug_selector({
                        let id = id.clone();
                        move || format!("mono-document-{id}")
                    })
                    .role(Role::Button)
                    .aria_label(format!("Open {} {}", label.to_lowercase(), document.title))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .flex_shrink_0()
                    .px(px(10.))
                    .py_2()
                    .child(
                        div()
                            .size(px(28.))
                            .flex_shrink_0()
                            .rounded_md()
                            .bg(content(0.06))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                icon(if visual { "chart-square" } else { "file" }, 14.)
                                .text_color(content(0.6)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .line_height(px(20.))
                                    .text_color(content(0.85))
                                    .child(document.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(11.))
                                    .line_height(px(16.))
                                    .text_color(content(0.4))
                                    .child(if document.summary.trim().is_empty() {
                                        label.to_string()
                                    } else {
                                        document.summary.clone()
                                    }),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_document(&id, cx);
                        this.route = Some(Route::Document(id.clone()));
                        cx.notify();
                    }))
            }));
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(!nothing, |d| d.child(search_bar(filter)))
            .child(list)
            .into_any_element()
    }
    /// The files each request left in a Mono's chat, newest request first.
    pub(super) fn document_folders(
        &self,
        id: &str,
        cx: &App,
    ) -> Vec<monocode_core::mono::folders::Folder> {
        let Some(chat) = self.chats.get(id) else {
            return Vec::new();
        };
        let rows = chat.read(cx).mono_rows(cx);
        let key = (
            id.to_owned(),
            rows.len(),
            rows.last().map_or(0, |row| row.text.len()),
        );
        if let Some((cached, folders)) = &*self.document_folders.borrow()
            && *cached == key
        {
            return folders.clone();
        }
        let folders = monocode_core::mono::folders::folders(rows);
        *self.document_folders.borrow_mut() = Some((key, folders.clone()));
        folders
    }
    /// A request's files under its name, like a folder that opens in place.
    fn document_folder(
        &mut self,
        folder: monocode_core::mono::folders::Folder,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = !self.closed_folders.contains(&folder.id);
        let id = folder.id.clone();
        let count = folder.files.len();
        let header = outlined(div().id(SharedString::from(format!("mono-folder-{id}"))))
            .debug_selector({
                let id = id.clone();
                move || format!("mono-folder-{id}")
            })
            .role(Role::Button)
            .aria_expanded(open)
            .aria_label(format!("Folder {}", folder.title))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2p5()
            .flex_shrink_0()
            .px(px(10.))
            .py_2()
            .cursor_pointer()
            .child(
                div()
                    .size(px(28.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::file_icons::file_type_icon("", true, open, 18.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(20.))
                            .text_color(content(0.85))
                            .child(folder.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(content(0.4))
                            .child(if count == 1 {
                                "1 file".to_string()
                            } else {
                                format!("{count} files")
                            }),
                    ),
            )
            .child(
                icon(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    12.,
                )
                .text_color(content(0.4)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.closed_folders.remove(&id) {
                    this.closed_folders.insert(id.clone());
                }
                cx.notify();
            }));
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(header)
            .when(open, |d| {
                d.children(folder.files.into_iter().enumerate().map(|(ix, path)| {
                    let name = file_name(&path).to_owned();
                    let pdf = std::path::Path::new(&name)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
                    let selector = format!("mono-folder-file-{}-{ix}", folder.id);
                    div()
                        .id(SharedString::from(selector.clone()))
                        .debug_selector(move || selector.clone())
                        .role(Role::Button)
                        .aria_label(format!("Open {name}"))
                        .ml(px(18.))
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded_md()
                        .cursor_pointer()
                        .hover(|s| s.bg(content(0.06)))
                        .child(crate::file_icons::file_type_icon(&name, false, false, 16.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(content(0.8))
                                .child(name.clone()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if pdf {
                                this.open_paper(path.clone(), 0, None, name.clone(), cx);
                            } else {
                                cx.open_with_system(std::path::Path::new(&path));
                            }
                        }))
                }))
            })
            .into_any_element()
    }
    pub(super) fn page_header(&self, title: &str, cx: &mut Context<Self>) -> Div {
        div()
            .h(px(40.))
            .flex_shrink_0()
            .min_w_0()
            .overflow_hidden()
            .border_b_1()
            .border_color(content(0.1))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .child(
                icon_button("mono-page-back", "Back", "chevron-left")
                    .debug_selector(|| "mono-page-back".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.route = None;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.to_string()),
            )
    }
    pub(super) fn route_page(
        &mut self,
        mono: &Mono,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let interactive = self.route.as_ref() == Some(&route);
        match route {
            Route::Review => div()
                .size_full()
                .flex()
                .flex_col()
                .child(self.page_header("Changes", cx))
                .when_some(self.review.clone(), |d, review| {
                    d.child(div().flex_1().min_h_0().child(review))
                })
                .into_any_element(),
            Route::Session(id) => {
                let view = self.owner.upgrade().and_then(|owner| {
                    owner.update(cx, |owner, cx| owner.mono_ensure_session(id, cx))
                });
                if let Some(view) = &view {
                    view.update(cx, |v, cx| v.load(cx));
                }
                let title = view
                    .as_ref()
                    .map(|v| v.read(cx).summary.title.clone())
                    .unwrap_or_else(|| "Session unavailable".into());
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        self.page_header(&title, cx).child(
                            icon_button(
                                "mono-open-session",
                                "Open session in workspace",
                                "external-link",
                            )
                            .on_click(
                                cx.listener(move |this, _, w, cx| this.open_workspace(id, w, cx)),
                            ),
                        ),
                    )
                    .when_some(view, |d, view| {
                        d.child(div().flex_1().min_h_0().child(view))
                    })
                    .into_any_element()
            }
            Route::Document(id) => {
                let Some(document) = self
                    .work
                    .documents
                    .get(&id)
                    .or_else(|| {
                        mono.documents.iter().find(|d| {
                            d.id == id
                                && (d.kind == "visual" || !mono.desktop_document_ids.contains(&id))
                        })
                    })
                    .cloned()
                else {
                    return empty(if self.work.loading_documents.contains(&id) {
                        "Loading document…"
                    } else {
                        "Document unavailable"
                    });
                };
                let view: AnyElement = if document.kind == "html"
                    && (self.settings.is_some()
                        || self.menu.is_some()
                        || self.picker.is_some()
                        || self.background.is_some())
                {
                    div().into_any_element()
                } else if document.kind == "html" {
                    let html = self
                        .html_documents
                        .entry(id.clone())
                        .or_insert_with(|| {
                            cx.new(|_| super::html::Html::new(document.body.clone()))
                        })
                        .clone();
                    html.update(cx, |html, _| html.set_interactive(interactive));
                    html.into_any_element()
                } else if document.kind == "visual" {
                    // The same native dither visual the chat shows, on its own page.
                    let visual = match self.visual_documents.get(&id) {
                        Some(view) => Some(view.clone()),
                        None => serde_json::from_str(&document.body).ok().map(|visual| {
                            // The page header already titles it.
                            let view = cx.new(|cx| {
                                let mut view = crate::visuals::VisualView::new(visual, cx);
                                view.set_inline(Some(String::new()), cx);
                                view
                            });
                            self.visual_documents.insert(id.clone(), view.clone());
                            view
                        }),
                    };
                    match visual {
                        Some(view) => div()
                            .id("mono-visual-document")
                            .size_full()
                            .overflow_y_scroll()
                            .px_4()
                            .py_3()
                            .child(view)
                            .into_any_element(),
                        None => empty("Visual unavailable"),
                    }
                } else {
                    self.documents
                        .entry(id.clone())
                        .or_insert_with(|| {
                            cx.new(|cx| {
                                crate::transcript::TranscriptView::document(
                                    document.body.clone(),
                                    cx,
                                )
                            })
                        })
                        .clone()
                        .into_any_element()
                };
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(self.page_header(&document.title, cx).when(
                        document.kind != "visual",
                        |header| {
                            header.child(
                                icon_button("mono-document-copy", "Copy document", "response-copy")
                                    .on_click(move |_, _, cx| {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            document.body.clone(),
                                        ))
                                    }),
                            )
                        },
                    ))
                    .child(div().flex_1().min_h_0().child(view))
                    .into_any_element()
            }
            Route::Paper(path) => self.paper_page(&path, cx),
            Route::PaperRecord(url) => self.paper_record_page(&url, cx),
            Route::Habit(id) => self.habit_page(mono, Some(&id), window, cx),
            Route::NewHabit => self.habit_page(mono, None, window, cx),
        }
    }
    /// A group's activity leads with what its members are doing: their work
    /// happens in their own seats, where the group's chat cannot show it.
    fn members_activity(&self, mono: &Mono, cx: &mut Context<Self>) -> Option<AnyElement> {
        let working = self.group_working(mono, cx);
        if working.is_empty() {
            return None;
        }
        Some(
            div()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .pt_2()
                .pb_1()
                .children(working.into_iter().map(|(member, state)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(avatar::avatar(
                            &member.face(),
                            member.color,
                            state,
                            16.,
                            false,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(content(0.8))
                                .child(member.label()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(11.))
                                .text_color(accent_color())
                                .child(if state == "needs-you" {
                                    "Needs you"
                                } else {
                                    "Working…"
                                }),
                        )
                }))
                .into_any_element(),
        )
    }
    fn activity_view(&mut self, mono: &Mono, cx: &mut Context<Self>) -> AnyElement {
        let Some(members) = self.members_activity(mono, cx) else {
            return self.turn_activity_view(mono, cx);
        };
        let body = self.turn_activity_view(mono, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(members)
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }
    fn turn_activity_view(&mut self, mono: &Mono, cx: &mut Context<Self>) -> AnyElement {
        let Some(chat) = self.chat() else {
            return empty("Loading…");
        };
        // Response actions number turns across every loaded page.
        let source = chat.read(cx).transcript.read(cx).history_rows();
        // Until a message's activity is picked, follow the latest turn.
        let latest = source.iter().rposition(|r| r.is_prompt() && r.first);
        let Some(start) = self.activity_turn.filter(|i| *i < source.len()).or(latest) else {
            return empty_state(
                "list-bullet",
                &format!(
                    "Select the activity on one of {}’s messages to see each step it took.",
                    mono.label()
                ),
            );
        };
        let end = source
            .iter()
            .enumerate()
            .skip(start + 1)
            .find(|(_, r)| r.is_prompt() && r.first)
            .map(|(i, _)| i)
            .unwrap_or(source.len());
        let live = end == source.len() && chat.read(cx).mono_status() == "working";
        let turn = &source[start..end];
        let rows = turn
            .iter()
            .filter(|r| matches!(r.role.as_str(), "tool" | "reasoning"))
            .cloned()
            .collect::<Vec<_>>();
        if rows.is_empty() {
            return empty_state(
                "list-bullet",
                if live {
                    "Working…"
                } else {
                    "No activity in this turn yet."
                },
            );
        }
        let key = mono::files::content_hash(&format!("{turn:?}"));
        if self.activity.as_ref().is_none_or(|(old, _, _)| old != &key) {
            let research = monocode_core::research::turn_research(turn);
            self.activity = Some((
                key,
                cx.new(|cx| crate::transcript::TranscriptView::activity(rows, cx)),
                research,
            ));
        }
        let (_, trail, research) = self.activity.clone().unwrap();
        let section = self.research_section(&research, cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px_3()
                    .pt_2()
                    .pb_2()
                    .text_size(px(11.))
                    .text_color(content(0.45))
                    .child(
                        div()
                            .size(px(6.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(if live {
                                rgb(mono.color).into()
                            } else {
                                content(0.3)
                            }),
                    )
                    .child(div().text_color(content(0.7)).child(if live {
                        "Working"
                    } else {
                        "Finished"
                    })),
            )
            .when_some(section, |d, section| {
                d.child(div().flex_shrink_0().child(section))
            })
            .child(div().flex_1().min_h_0().child(trail))
            .into_any_element()
    }
    pub(super) fn settings_modal(
        &mut self,
        mono: &Mono,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let section = self.settings?;
        let size = window.viewport_size();
        let width = 880f32.min(size.width.as_f32() - 24.);
        let height = 680f32.min(size.height.as_f32() - 32.);
        let body = match section {
            SettingsSection::General => self.general_settings(mono, window, cx),
            SettingsSection::Soul => self.soul_page(mono, cx),
            SettingsSection::Memory => self.memory_page(mono, window, cx),
        };
        self.bind_settings_blurs(window, cx);
        let weak = cx.weak_entity();
        Some(
            div()
                .absolute()
                .size_full()
                .child(
                    gpui::deferred(
                        gpui::anchored()
                            .position(gpui::point(px(0.), px(0.)))
                            .child(
                                div()
                                    .w(size.width)
                                    .h(size.height)
                                    .bg(gpui::black().opacity(0.4))
                                    .occlude(),
                            ),
                    )
                    .with_priority(69),
                )
                .child(
                    popover(
                        "mono-settings-modal",
                        Anchor::Point(gpui::point(
                            px((size.width.as_f32() - width) / 2.),
                            px((size.height.as_f32() - height) / 2.),
                        )),
                    )
                    .ignore(self.notice_region.clone())
                    .modal_surface(true)
                    .without_animation()
                    .priority(70)
                    .width(width)
                    .height(height)
                    .gap(0.)
                    .on_dismiss(move |_, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.save_open_file(cx);
                            this.settings = None;
                            this.picker = None;
                            cx.notify();
                        });
                    })
                    .child(
                        div()
                            .id("mono-settings-dialog")
                            .debug_selector(|| "mono-settings-dialog".into())
                            .role(Role::Dialog)
                            .track_focus(&self.settings_focus)
                            .aria_label(format!("{} settings", mono.label()))
                            .h_full()
                            .w_full()
                            .flex()
                            .relative()
                            .child(
                                div()
                                    .id("mono-settings-navigation")
                                    .debug_selector(|| "mono-settings-navigation".into())
                                    .role(Role::Navigation)
                                    .aria_label("Settings sections")
                                    .w(px(192.))
                                    .flex_shrink_0()
                                    .h_full()
                                    .border_r_1()
                                    .border_color(content(0.04))
                                    .p_2()
                                    .flex()
                                    .flex_col()
                                    .gap_px()
                                    .child(
                                        div()
                                            .px_2p5()
                                            .pt_1p5()
                                            .pb_2()
                                            .text_size(px(11.))
                                            .text_color(content(0.45))
                                            .child("Settings"),
                                    )
                                    .children(
                                        [
                                            (SettingsSection::General, "General", "settings"),
                                            (SettingsSection::Soul, "Soul", "sparkles"),
                                            (SettingsSection::Memory, "Memory", "sticky-note"),
                                        ]
                                        .into_iter()
                                        .map(
                                            |(tab, label, glyph)| {
                                                let row_id = format!("mono-settings-{label}");
                                                div()
                                                    .id(SharedString::from(row_id.clone()))
                                                    .debug_selector(move || row_id.clone())
                                                    .role(Role::Button)
                                                    .aria_label(label)
                                                    .w_full()
                                                    .h(px(32.))
                                                    .flex_shrink_0()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_start()
                                                    .text_align(gpui::TextAlign::Left)
                                                    .gap(px(10.))
                                                    .px(px(10.))
                                                    .py(px(6.))
                                                    .rounded_lg()
                                                    .text_size(px(13.))
                                                    .line_height(px(20.))
                                                    .text_color(content(if section == tab {
                                                        1.
                                                    } else {
                                                        0.65
                                                    }))
                                                    .when(section == tab, |d| d.bg(content(0.08)))
                                                    .when(section != tab, |d| {
                                                        d.hover(|d| {
                                                            d.bg(content(0.05))
                                                                .text_color(content(1.))
                                                        })
                                                    })
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "mono-settings-icon-{label}"
                                                            )))
                                                            .debug_selector(move || {
                                                                format!(
                                                                    "mono-settings-icon-{label}"
                                                                )
                                                            })
                                                            .size(px(14.))
                                                            .flex_shrink_0()
                                                            .child(icon(glyph, 14.).text_color(
                                                                content(if section == tab {
                                                                    1.
                                                                } else {
                                                                    0.65
                                                                }),
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .id(SharedString::from(format!(
                                                                "mono-settings-label-{label}"
                                                            )))
                                                            .debug_selector(move || {
                                                                format!(
                                                                    "mono-settings-label-{label}"
                                                                )
                                                            })
                                                            .child(label),
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.save_open_file(cx);
                                                            this.settings = Some(tab);
                                                            window.focus(&this.settings_focus, cx);
                                                            cx.notify();
                                                        },
                                                    ))
                                            },
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .child(body),
                            )
                            .child(
                                div().absolute().right_3().top_1p5().child(
                                    icon_button(
                                        "mono-settings-close",
                                        "Close Mono settings",
                                        "close",
                                    )
                                    .size(px(28.))
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.save_open_file(cx);
                                            this.settings = None;
                                            cx.notify();
                                        },
                                    )),
                                ),
                            ),
                    ),
                )
                .into_any_element(),
        )
    }
    fn general_settings(
        &mut self,
        mono: &Mono,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = self.field("mono-name", "Name", mono.name.clone(), false, cx);
        name.update(cx, |f, cx| {
            f.set_font_size(15.);
            f.set_line_height(20.);
            f.set_centered(true);
            f.set_placeholder(mono.label(), cx);
        });
        let look = mono.id.clone();
        let add = mono.id.clone();
        let reset = mono.id.clone();
        let chat = self.chat();
        let model = chat
            .as_ref()
            .map(|v| v.read(cx).mono_model_label())
            .unwrap_or_else(|| "Loading…".into());
        let provider = chat
            .as_ref()
            .map(|v| v.read(cx).summary.provider.clone())
            .unwrap_or_else(|| "codex".into());
        let mode = chat
            .as_ref()
            .map(|v| v.read(cx).settings.access)
            .unwrap_or(AccessMode::Auto);
        let model_options = chat
            .as_ref()
            .map(|v| v.read(cx).mono_model_options())
            .unwrap_or_default();
        let sub = self.subsession_choice(mono, cx);
        let access_icon = match mode {
            AccessMode::FullAccess => "shield-alert",
            AccessMode::Auto => "sparkles",
            AccessMode::AutoAcceptEdits => "pencil-edit",
            _ => "square-lock",
        };
        let plain = |id, label: SharedString| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .h(px(28.))
                .px_1p5()
                .mx(px(-6.))
                .rounded_md()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(12.))
                .text_color(content(0.85))
                .hover(|s| s.bg(content(0.06)))
                .child(label)
        };
        // A bot is not a coding Mono: no heartbeat over projects and no
        // defaults for sessions it starts. A group answers through its lead.
        let personal = mono.is_personal();
        let group = mono.is_group();
        let members = self.group_mention_people(mono);
        let group_model = format!(
            "{} answers here with its own model, effort and permissions. Change them in its settings.",
            self.roster
                .monos
                .iter()
                .find(|m| m.is_principal())
                .map(|m| m.label())
                .unwrap_or_else(|| "The Principal".into())
        );
        div().id("mono-general-settings").debug_selector(||"mono-general-settings".into())
            .flex_1().min_h_0().overflow_y_scroll().px_8().pt_6().pb_8()
            .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child("General"))
            .child(div().flex().flex_col().items_center().pt_4().pb_6()
                .when(group, |d| d.child(div().id("mono-settings-members").debug_selector(||"mono-settings-members".into())
                    .w_full().flex().flex_wrap().justify_center().gap_3()
                    .children(members.into_iter().map(|member| {
                        let selector = format!("mono-settings-member-{}", member.id);
                        div().id(SharedString::from(selector.clone())).debug_selector(move || selector.clone())
                            .flex().flex_col().items_center().gap_1().w(px(80.))
                            .child(div().size(px(64.)).rounded_2xl().bg(content(0.04))
                                .flex().items_center().justify_center()
                                .child(avatar::avatar(&member.mascot, member.color, "idle", 48., true)))
                            .child(div().w_full().text_center().text_size(px(11.)).text_color(content(0.65))
                                .truncate().child(member.name))
                    }))))
                .when(!group, |d| d.child(div().id("mono-look").debug_selector(||"mono-look".into()).role(Role::Button)
                    .aria_label("Change mascot and color").relative().size(px(80.)).flex_shrink_0()
                    .flex().items_center().justify_center().rounded_2xl().border_1().border_color(content(0.04))
                    .bg(content(0.04)).hover(|s|s.bg(content(0.08)))
                    .child(self.settings_anchor.probe())
                    .child(avatar::avatar(&mono.face(), mono.color, "idle", 48., false))
                    .on_click(cx.listener(move |this, _, w, cx|this.open_settings_look(&look,w,cx)))))
                .child(div().id("mono-name-field").debug_selector(||"mono-name-field".into()).mt_3().h(px(32.)).w(px(256.)).max_w_full().px_2().py_1p5()
                    .rounded_md().font_weight(FontWeight::MEDIUM).hover(|s|s.bg(content(0.05))).child(name))
                .when(mono.is_principal(),|d|d.child(super::bot_settings::orchestrator_badge())))
            .children(self.bot_identity_settings(mono, cx))
            .when(group, |d| d.child(heading("Model", Some(&group_model))))
            .when(!group, |d| d.child(heading("Model", None))
            .child(card()
                .child(setting("Model",Some("What it thinks and replies with."),
                    div().id("mono-settings-model").role(Role::Button).aria_label(format!("Choose model, {model}"))
                        .h(px(28.)).px_1p5().mx(px(-6.)).rounded_md().flex().items_center().gap_2()
                        .text_size(px(12.)).text_color(content(0.85)).hover(|s|s.bg(content(0.06)))
                        .child(self.model_anchor.probe()).child(provider_icon(&provider,14.)).child(model)
                        .on_click(cx.listener(|this,_,w,cx|this.open_model_picker(w,cx))).into_any_element()))
                .children(model_options.into_iter().filter_map(|item| {
                    let MenuItem::Action(option)=item else { return None; };
                    let label=option.label.clone();
                    let value=option.value.clone().unwrap_or_else(||if option.checked {"On"}else{"Off"}.into());
                    let anchor=AnchorSlot::default(); let probe=anchor.probe();
                    Some(setting(&label,None,
                        plain(SharedString::from(format!("mono-option-{}",option.id)),value).child(probe)
                            .on_click(cx.listener(move |this,_,w,cx| {
                                if option.submenu.is_empty() {
                                    if let Some(chat)=this.chat() && let Err(e)=chat.update(cx,|v,cx|v.mono_pick_model_option(&option.id,cx)) { this.error=Some(e); }
                                    this.changed(cx);
                                } else { this.open_model_option(option.label.clone(),option.submenu.clone(),anchor.clone(),w,cx); }
                            })).into_any_element()).border_t_1().border_color(content(0.04)))
                }))
                .child(setting("Permissions",Some("What it may do without asking."),
                    div().id("mono-settings-access").role(Role::Button).aria_label(format!("Permissions, {}",mode.label()))
                        .h(px(28.)).max_w(px(208.)).px_1p5().mx(px(-6.)).rounded_md().flex().items_center().gap_2()
                        .text_size(px(12.)).text_color(content(0.85)).hover(|s|s.bg(content(0.06)))
                        .child(self.access_anchor.probe()).child(icon(access_icon,14.).when(mode==AccessMode::FullAccess,|i|i.text_color(rgb(0xffb900))))
                        .child(mode.label()).child(icon("chevron-down",12.))
                        .on_click(cx.listener(|this,_,w,cx|this.open_access_picker(w,cx))).into_any_element())
                    .border_t_1().border_color(content(0.04)))))
            .children(self.bot_tools_settings(mono, cx))
            .child(heading("Projects",Some("It can see every session, note and folder in these.")))
            .child(card()
                .children(mono.projects.iter().enumerate().map(|(ix,project)| {
                    let remove=project.clone();
                    let appearance=self.owner.upgrade().and_then(|o|o.read(cx).workspace.project_appearance.get(project).cloned()).unwrap_or_default();
                    let label=appearance.label(project);
                    let pretty=std::env::var("HOME").ok().and_then(|home|project.strip_prefix(&home).map(|rest|format!("~{rest}"))).unwrap_or_else(||project.clone());
                    let group:SharedString=format!("mono-project-{ix}").into();
                    div().id(("mono-project",ix)).group(group.clone()).min_h(px(48.)).flex().items_center().gap_3().px_3().py_2()
                        .when(ix>0,|d|d.border_t_1().border_color(content(0.04)))
                        .child(div().size(px(32.)).flex_shrink_0().rounded_lg().bg(content(0.05)).flex().items_center().justify_center()
                            .child(crate::project_settings::project_icon(&appearance,project,16.)))
                        .child(div().flex_1().min_w_0()
                            .child(div().text_size(px(13.)).line_height(px(20.)).text_color(content(0.9)).truncate().child(label))
                            .child(div().text_size(px(11.)).line_height(px(16.)).text_color(content(0.4)).truncate().child(pretty)))
                        .child(icon_button("mono-remove-project","Remove project","close").opacity(0.).group_hover(group,|s|s.opacity(1.))
                            .on_click(cx.listener(move |this,_,_,cx| { if let Some(id)=this.active.clone() {
                                if let Some(m)=this.roster.get_mut(&id) {m.projects.retain(|p|p!=&remove);}
                                this.configure_chat(&id,cx);this.save(cx);
                            }})))
                }))
                .child(div().id("mono-add-project").role(Role::Button).aria_label("Add project").h(px(44.)).px_3().flex().items_center().gap_3()
                    .text_size(px(13.)).text_color(content(0.55)).hover(|s|s.bg(content(0.04)).text_color(content(1.)))
                    .when(!mono.projects.is_empty(),|d|d.border_t_1().border_color(content(0.04)))
                    .child(self.projects_anchor.probe())
                    .child(div().size(px(32.)).rounded_lg().border_1().border_color(content(0.15)).flex().items_center().justify_center().child(icon("plus",14.)))
                    .child("Add project").on_click(cx.listener(move |this,_,w,cx|this.pick_project(&add,w,cx)))))
            .child(heading("Sessions it starts",None))
            .child(card()
                .child(switch_setting("Show sessions in sidebar","Sessions it starts appear in your project sidebar. Hidden ones stay saved and open from its overview.",false,
                    self.switch("mono-show-started",mono.show_started_sessions_in_sidebar,false,|m,on|m.show_started_sessions_in_sidebar=on,cx)))
                .child(switch_setting("Group in a folder",&format!("Sessions it starts go in a “{}” folder in your project sidebar.",mono.label()),!mono.show_started_sessions_in_sidebar,
                    self.switch("mono-group-started",mono.show_started_sessions_in_sidebar&&mono.use_sidebar_folders,!mono.show_started_sessions_in_sidebar,|m,on|m.use_sidebar_folders=on,cx))
                    .border_t_1().border_color(content(0.04)))
                .when(!personal, |d| d.child(setting("Model",Some("For sessions it starts without naming one."),
                    div().id("mono-subsession-model").role(Role::Button).aria_label(format!("Model for sessions it starts, {}",sub.model_label))
                        .h(px(28.)).px_1p5().mx(px(-6.)).rounded_md().flex().items_center().gap_2()
                        .text_size(px(12.)).text_color(content(0.85)).hover(|s|s.bg(content(0.06)))
                        .child(self.subsession_model_anchor.probe())
                        .when_some(sub.provider,|d,kind|d.child(provider_icon(kind.id(),14.))).child(sub.model_label.clone())
                        .on_click(cx.listener(|this,_,w,cx|this.open_subsession_model_picker(w,cx))).into_any_element())
                    .border_t_1().border_color(content(0.04)))
                .when(!sub.efforts.is_empty(),|d|d.child(setting("Effort",None,
                    plain(SharedString::from("mono-subsession-effort"),sub.effort_label.clone()).child(self.subsession_effort_anchor.probe())
                        .on_click(cx.listener(|this,_,w,cx|this.open_subsession_effort_picker(w,cx))).into_any_element())
                    .border_t_1().border_color(content(0.04))))))
            .when(!personal, |d| d.child(heading("Heartbeat",Some("When it has been quiet for a while, it looks over its recent work, sessions you left, your notes and inbox, and suggests what to do next. It never acts without asking.")))
            .child(card()
                .child(switch_setting("Check in on its own","Quiet check-ins leave nothing behind; you only hear from it when it has an idea.",false,
                    self.switch("mono-heartbeat",mono.heartbeat_minutes>0,false,|m,on|m.heartbeat_minutes=if on {heartbeat::DEFAULT_MINUTES} else {0},cx)))
                .child(setting("After it has been quiet for",None,self.heartbeat_intervals(mono,cx))
                    .when(mono.heartbeat_minutes==0,|d|d.opacity(0.4)).border_t_1().border_color(content(0.04)))))
            .child(heading("Conversation",None))
            .child(card().child(setting("Reset conversation",Some("Clear all messages and start fresh. Its soul, memory and habits stay."),
                div().id("mono-reset").role(Role::Button).aria_label("Reset").flex().items_center().px_3().py_1p5().rounded_md().text_size(px(12.)).border_1().border_color(content(0.04)).text_color(crate::theme::danger()).hover(|s|s.bg(crate::theme::danger().opacity(0.1))).child("Reset")
                    .on_click(cx.listener(move |this,_,w,cx|this.reset_conversation(&reset,w,cx))).into_any_element())))
            .into_any_element()
    }
    fn heartbeat_intervals(&self, mono: &Mono, cx: &mut Context<Self>) -> AnyElement {
        let enabled = mono.heartbeat_minutes > 0;
        div()
            .flex()
            .gap_1()
            .children(heartbeat::INTERVALS.iter().map(|&minutes| {
                let selected = enabled && mono.heartbeat_minutes == minutes;
                let label = if minutes < 60 {
                    format!("{minutes}m")
                } else {
                    format!("{}h", minutes / 60)
                };
                div()
                    .id(("mono-heartbeat-interval", minutes as usize))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .aria_selected(selected)
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .text_size(px(12.))
                    .border_1()
                    .border_color(content(if selected { 0.2 } else { 0.06 }))
                    .when(selected, |d| d.bg(content(0.08)).text_color(content(1.)))
                    .when(!selected, |d| d.text_color(content(0.55)))
                    .when(enabled, |d| d.hover(|s| s.bg(content(0.05))))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(id) = this.active.clone()
                            && let Some(m) = this.roster.get_mut(&id)
                            && m.heartbeat_minutes > 0
                        {
                            m.heartbeat_minutes = minutes;
                            this.save(cx);
                            cx.notify();
                        }
                    }))
            }))
            .into_any_element()
    }
    fn switch(
        &self,
        id: &'static str,
        on: bool,
        disabled: bool,
        change: fn(&mut Mono, bool),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .role(Role::Switch)
            .aria_label(id)
            .aria_selected(on)
            .w(px(36.))
            .h(px(20.))
            .flex_shrink_0()
            .bg(if on { accent_color() } else { content(0.2) })
            .child(
                div()
                    .size(px(16.))
                    .mt(px(2.))
                    .ml(px(if on { 18. } else { 2. }))
                    .bg(gpui::white()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if disabled {
                    return;
                }
                if let Some(id) = this.active.clone() {
                    if let Some(m) = this.roster.get_mut(&id) {
                        change(m, !on);
                    }
                    this.configure_chat(&id, cx);
                    this.save(cx);
                }
            }))
            .into_any_element()
    }
    /// MonoMenu, beside the row's options button or at a right-click.
    pub(super) fn open_options(
        &mut self,
        id: &str,
        at: Option<gpui::Point<gpui::Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mono) = self.roster.get(id).cloned() else {
            return;
        };
        let members = if mono.is_group() {
            self.group_mention_people(&mono)
        } else {
            Vec::new()
        };
        let editor = cx.new(|cx| LookEditor::new(mono.clone(), members, cx));
        let focus = editor.read(cx).name.focus_handle(cx);
        let changed = cx.subscribe(&editor, |this, _, event: &LookChanged, cx| {
            if let Some(mono) = this.roster.get_mut(&event.mono.id) {
                mono.name = event.mono.name.clone();
                mono.mascot = event.mono.mascot.clone();
                mono.color = event.mono.color;
            }
            this.configure_chat(&event.mono.id, cx);
            this.save(cx);
        });
        let submitted = cx.subscribe(&editor, |this, _, _: &LookSubmitted, cx| {
            this.menu = None;
            cx.notify();
        });
        let mut items = vec![
            MenuItem::Custom(AnyView::from(editor), focus.clone()),
            MenuItem::Separator,
        ];
        // A group's settings are its own dialog; other Monos have theirs in
        // their chat (MonoMenu's onSettings).
        if mono.is_group() {
            items.push(
                MenuAction::new("group-settings", "Group settings…")
                    .icon("settings")
                    .into(),
            );
        }
        items.extend([
            MenuAction::new("background", "Background image")
                .icon("image-add")
                .into(),
            MenuAction::new(
                "delete",
                if mono.is_group() {
                    "Delete group…"
                } else if super::agents::is_captain(&mono) {
                    "Delete Captain…"
                } else {
                    "Delete mono…"
                },
            )
            .icon("trash")
            .danger()
            .into(),
        ]);
        let captain = super::agents::is_captain(&mono);
        let menu = cx.new(|cx| {
            Menu::new(
                if captain {
                    "Captain options"
                } else {
                    "Mono options"
                },
                items,
                window,
                cx,
            )
            .width(280.)
            .style(MenuStyle::Group)
        });
        let target = id.to_string();
        let picked = cx.subscribe_in(&menu, window, move |this, _, event: &MenuEvent, w, cx| {
            this.menu = None;
            if let MenuEvent::Picked(action, _) = event {
                match action.as_ref() {
                    "group-settings" => this.open_group_dialog(Some(target.clone()), w, cx),
                    "background" => this.open_background(&target, w, cx),
                    "delete" => this.delete_mono(&target, w, cx),
                    _ => {}
                }
            }
            cx.notify();
        });
        self.menu_anchor = match at {
            Some(at) => Anchor::Point(at),
            None => self
                .rail_bounds
                .get(id)
                .cloned()
                .map(Anchor::Slot)
                .unwrap_or_else(|| Anchor::Slot(self.settings_anchor.clone())),
        };
        self.menu = Some((id.into(), menu, vec![changed, submitted, picked]));
        window.focus(&focus, cx);
        cx.notify();
    }
    pub(super) fn options_surface(&self, cx: &App) -> Option<AnyElement> {
        self.menu.as_ref().map(|(_, menu, _)| {
            menu_popover(menu, self.menu_anchor.clone(), cx)
                .without_animation()
                .side(Side::Right)
                .priority(90)
                .gap(0.)
                .into_any_element()
        })
    }
    pub(super) fn picker_surface(&self, cx: &App) -> Option<AnyElement> {
        self.picker.as_ref().map(|p| {
            menu_popover(&p.menu, p.anchor.clone(), cx)
                .align(p.align)
                .without_animation()
                .priority(90)
                .width(p.width)
                .into_any_element()
        })
    }
    fn open_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat() else {
            return;
        };
        let view = chat.read(cx);
        let provider = Kind::from_id(&view.summary.provider);
        let model = view.mono_model();
        let project = view.summary.cwd.clone();
        let account = view.settings.account.clone();
        let list = cx.new(|cx| ModelList::new_for(provider, model, &project, account, cx));
        let focus = list.read(cx).search_focus(cx);
        let picked = cx.subscribe(&list, |this, _, picked: &ModelPicked, cx| {
            if let Some(view) = this.chat()
                && let Err(e) = view.update(cx, |v, cx| {
                    v.mono_config(picked.0, picked.1.clone(), HashMap::new(), cx)
                })
            {
                this.error = Some(e);
            }
            this.picker = None;
            this.changed(cx);
        });
        let menu = cx.new(|cx| {
            Menu::new(
                "Model",
                vec![MenuItem::Custom(list.into(), focus)],
                window,
                cx,
            )
            .width(400.)
            .height(crate::pickers::MODEL_FLYOUT_HEIGHT)
        });
        let closed = cx.subscribe(&menu, |this, _, _: &MenuEvent, cx| {
            this.picker = None;
            cx.notify();
        });
        self.picker = Some(OpenPicker {
            menu,
            anchor: Anchor::Slot(self.model_anchor.clone()),
            width: 400.,
            align: crate::popover::Align::Start,
            _events: vec![picked, closed],
        });
        cx.notify();
    }
    /// What sessions it starts run on, as its settings show it.
    fn subsession_choice(&self, mono: &Mono, cx: &App) -> SubsessionChoice {
        let set = mono.subsessions.clone().unwrap_or_default();
        let chat = self.chat();
        let own = chat
            .as_ref()
            .map(|v| v.read(cx).summary.provider.clone())
            .unwrap_or_else(|| "codex".into());
        let kind = Kind::from_id(set.harness.as_deref().unwrap_or(&own));
        let profile = chat
            .as_ref()
            .filter(|v| v.read(cx).summary.provider == kind.id())
            .map(|v| v.read(cx).settings.account.clone())
            .or_else(|| {
                let project = chat.as_ref().map(|v| v.read(cx).summary.cwd.clone())?;
                crate::accounts::get(cx).map(|c| c.read(cx).selected(kind, &project))
            })
            .unwrap_or_default();
        let models = monocode_core::catalog::cached_models_for(kind, &profile).unwrap_or_default();
        // Inherited, its effort levels are those of the Mono's own model.
        let model = if set.harness.is_some() {
            set.model.clone()
        } else {
            chat.as_ref().and_then(|v| v.read(cx).mono_model())
        };
        let entry = model
            .as_deref()
            .and_then(|id| models.iter().find(|m| m.id == id));
        let entry = entry.or_else(|| {
            set.harness
                .is_some()
                .then(|| models.iter().find(|m| m.default).or(models.first()))
                .flatten()
        });
        let model_label = match &set.harness {
            None => format!("Same as {}", mono.label()),
            Some(_) => entry
                .map(|m| m.name.clone())
                .or(set.model.clone())
                .unwrap_or_else(|| kind.label().into()),
        };
        let efforts = entry
            .map(|m| monocode_core::app_access::effort_choices(kind, m))
            .unwrap_or_default();
        let effort_label = match &set.effort {
            Some(effort) => efforts
                .iter()
                .find(|(value, _)| value == effort)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| effort.clone()),
            None if set.harness.is_none() => format!("Same as {}", mono.label()),
            None => "Model default".into(),
        };
        SubsessionChoice {
            provider: set.harness.is_some().then_some(kind),
            kind,
            profile,
            current_model: entry.map(|m| m.id.clone()),
            model_label: model_label.into(),
            efforts,
            effort_label: effort_label.into(),
        }
    }
    fn set_subsessions(
        &mut self,
        change: impl FnOnce(&mut monocode_core::mono::Subsessions),
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.active.clone()
            && let Some(mono) = self.roster.get_mut(&id)
        {
            let mut next = mono.subsessions.clone().unwrap_or_default();
            change(&mut next);
            mono.subsessions = next.normalized();
            self.save(cx);
            self.changed(cx);
        }
    }
    fn open_subsession_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mono) = self.current().cloned() else {
            return;
        };
        let inherited = mono
            .subsessions
            .as_ref()
            .is_none_or(|s| s.harness.is_none());
        let choice = self.subsession_choice(&mono, cx);
        let project = self
            .chat()
            .map(|v| v.read(cx).summary.cwd.clone())
            .unwrap_or_default();
        let current = (!inherited).then_some(choice.current_model).flatten();
        let list =
            cx.new(|cx| ModelList::new_for(choice.kind, current, &project, choice.profile, cx));
        let focus = list.read(cx).search_focus(cx);
        let picked = cx.subscribe(&list, |this, _, picked: &ModelPicked, cx| {
            let harness = picked.0.id().to_owned();
            let model = picked.1.clone();
            this.set_subsessions(
                |s| {
                    // An effort set for another model may not fit this one.
                    if s.harness.as_deref() != Some(harness.as_str()) || s.model != model {
                        s.effort = None;
                    }
                    s.harness = Some(harness);
                    s.model = model;
                },
                cx,
            );
            this.picker = None;
            cx.notify();
        });
        let items = vec![
            MenuAction::new("subsessions:inherit", format!("Same as {}", mono.label()))
                .checked(inherited)
                .into(),
            MenuItem::Separator,
            MenuItem::Custom(list.into(), focus),
        ];
        let menu = cx.new(|cx| {
            Menu::new("Model", items, window, cx)
                .width(400.)
                .height(crate::pickers::MODEL_FLYOUT_HEIGHT)
        });
        let closed = cx.subscribe(&menu, |this, _, event: &MenuEvent, cx| {
            if let MenuEvent::Picked(id, _) = event
                && id == "subsessions:inherit"
            {
                this.set_subsessions(
                    |s| {
                        s.harness = None;
                        s.model = None;
                        s.effort = None;
                    },
                    cx,
                );
            }
            this.picker = None;
            cx.notify();
        });
        self.picker = Some(OpenPicker {
            menu,
            anchor: Anchor::Slot(self.subsession_model_anchor.clone()),
            width: 400.,
            align: crate::popover::Align::Start,
            _events: vec![picked, closed],
        });
        cx.notify();
    }
    fn open_subsession_effort_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mono) = self.current().cloned() else {
            return;
        };
        let choice = self.subsession_choice(&mono, cx);
        let effort = mono.subsessions.as_ref().and_then(|s| s.effort.clone());
        let unset = if mono
            .subsessions
            .as_ref()
            .is_none_or(|s| s.harness.is_none())
        {
            format!("Same as {}", mono.label())
        } else {
            "Model default".into()
        };
        let mut items: Vec<MenuItem> = vec![
            MenuAction::new("effort:", unset)
                .checked(effort.is_none())
                .into(),
        ];
        items.extend(choice.efforts.iter().map(|(value, name)| {
            MenuAction::effort(format!("effort:{value}"), value, name.clone())
                .checked(effort.as_deref() == Some(value.as_str()))
                .into()
        }));
        let menu = cx.new(|cx| Menu::new("Effort", items, window, cx));
        let picked = cx.subscribe(&menu, |this, _, event: &MenuEvent, cx| {
            if let MenuEvent::Picked(id, _) = event
                && let Some(value) = id.strip_prefix("effort:")
            {
                let value = (!value.is_empty()).then(|| value.to_owned());
                this.set_subsessions(|s| s.effort = value, cx);
            }
            this.picker = None;
            cx.notify();
        });
        self.picker = Some(OpenPicker {
            menu,
            anchor: Anchor::Slot(self.subsession_effort_anchor.clone()),
            width: 228.,
            align: crate::popover::Align::Start,
            _events: vec![picked],
        });
        cx.notify();
    }
    fn open_model_option(
        &mut self,
        label: SharedString,
        choices: Vec<MenuAction>,
        anchor: AnchorSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = cx.new(|cx| {
            Menu::new(
                label,
                choices.into_iter().map(Into::into).collect(),
                window,
                cx,
            )
        });
        let picked = cx.subscribe(&menu, |this, _, event: &MenuEvent, cx| {
            if let MenuEvent::Picked(id, _) = event
                && let Some(chat) = this.chat()
                && let Err(e) = chat.update(cx, |v, cx| v.mono_pick_model_option(id, cx))
            {
                this.error = Some(e);
            }
            this.picker = None;
            this.changed(cx);
        });
        self.picker = Some(OpenPicker {
            menu,
            anchor: Anchor::Slot(anchor),
            width: 228.,
            align: crate::popover::Align::Start,
            _events: vec![picked],
        });
        cx.notify();
    }
    fn open_access_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self
            .chat()
            .map(|chat| chat.read(cx).mono_access_options())
            .unwrap_or_default();
        let menu = cx.new(|cx| {
            Menu::new("Permissions", options, window, cx)
                .style(MenuStyle::Access)
                .width(288.)
        });
        let picked = cx.subscribe(&menu, |this, _, event: &MenuEvent, cx| {
            if let MenuEvent::Picked(id, _) = event
                && let Some(view) = this.chat()
            {
                view.update(cx, |v, cx| {
                    v.mono_access(
                        AccessMode::from_id(id.strip_prefix("access:").unwrap_or(id)),
                        cx,
                    )
                });
            }
            this.picker = None;
            cx.notify();
        });
        self.picker = Some(OpenPicker {
            menu,
            anchor: Anchor::Slot(self.access_anchor.clone()),
            width: 288.,
            align: crate::popover::Align::Start,
            _events: vec![picked],
        });
        cx.notify();
    }
    fn pick_project(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let projects = self
            .owner
            .upgrade()
            .map(|owner| owner.read(cx).workspace.projects.clone())
            .unwrap_or_default();
        let mono = id.to_string();
        let paths = projects.clone();
        let mut items: Vec<MenuItem> = projects
            .into_iter()
            .enumerate()
            .map(|(ix, path)| MenuAction::new(format!("project:{ix}"), path).into())
            .collect();
        items.push(MenuItem::Separator);
        items.push(MenuAction::new("browse", "Open project…").into());
        let menu = cx.new(|cx| Menu::new("Add project", items, window, cx).width(300.));
        let picked = cx.subscribe(&menu, move |this, _, event: &MenuEvent, cx| {
            this.picker = None;
            if let MenuEvent::Picked(action, _) = event {
                if action == "browse" {
                    this.browse_project(&mono, cx);
                } else if let Some(path) = action
                    .strip_prefix("project:")
                    .and_then(|n| n.parse::<usize>().ok())
                    .and_then(|ix| paths.get(ix))
                {
                    this.add_project(&mono, path.clone(), cx);
                }
            }
            cx.notify();
        });
        self.picker = Some(OpenPicker {
            menu,
            anchor: Anchor::Slot(self.projects_anchor.clone()),
            width: 300.,
            align: crate::popover::Align::Start,
            _events: vec![picked],
        });
        cx.notify();
    }
    fn add_project(&mut self, id: &str, path: String, cx: &mut Context<Self>) {
        if let Some(m) = self.roster.get_mut(id) {
            m.projects.push(path);
            m.normalize();
        }
        self.configure_chat(id, cx);
        self.save(cx);
    }
    fn browse_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add project".into()),
        });
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.add_project(&id, path.to_string_lossy().into(), cx)
                });
            }
        })
        .detach();
    }
    pub(super) fn open_background(&mut self, id: &str, window: &Window, cx: &mut Context<Self>) {
        let Some(mono) = self.roster.get(id).cloned() else {
            return;
        };
        let view = cx.new(|cx| {
            BackgroundDialog::new(
                format!("mono:{id}"),
                ProjectAppearance {
                    name: mono.label(),
                    color: Some(mono.color),
                    mascot: Some(mono.mascot),
                    background: mono.background,
                    ..Default::default()
                },
                cx,
            )
            .above(BACKGROUND_LAYER)
        });
        let id = id.to_string();
        let events = cx.subscribe(
            &view,
            move |this, _, event: &BackgroundEvent, cx| match event {
                BackgroundEvent::Changed(appearance) => {
                    if let Some(mono) = this.roster.get_mut(&id) {
                        mono.background = appearance.background.clone();
                    }
                    this.save(cx);
                }
                BackgroundEvent::Close => {
                    this.background = None;
                    cx.notify();
                }
            },
        );
        let width = window.viewport_size().width.as_f32();
        let at = gpui::point(px((width - 640.) / 2.), px(50.));
        self.background = Some((view, events, at));
        cx.notify();
    }
    /// The background dialog, centred like the project's
    /// (ProjectBackgroundDialog): a fixed point anchor left its clicks
    /// landing below the controls it painted.
    pub(super) fn background_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (view, _, _) = self.background.as_ref()?;
        let popup_region = view.read(cx).popup_region();
        let weak = cx.weak_entity();
        Some(
            div()
                .absolute()
                .size_full()
                .child(crate::modal::scrim("mono-background-scrim"))
                .child(
                    popover("mono-background", Anchor::Center)
                        .modal_surface(false)
                        .without_animation()
                        .width(640.)
                        .gap(0.)
                        .ignore(popup_region)
                        .priority(BACKGROUND_LAYER)
                        .on_dismiss(move |_, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.background = None;
                                cx.notify();
                            });
                        })
                        .child(view.clone()),
                )
                .into_any_element(),
        )
    }
    pub(crate) fn finish_reorder(&mut self, cx: &mut Context<Self>) {
        if let Some((id, _, Some(over))) = self.drag.take()
            && self.skip_click
        {
            let mut ids = self.rail_ids.clone();
            if let Some((from, to)) = ids
                .iter()
                .position(|s| s == &id)
                .zip(ids.iter().position(|s| s == &over))
            {
                let id = ids.remove(from);
                ids.insert(to, id);
                self.roster.reorder(&ids);
                self.save(cx);
            }
        }
    }
}

/// The model and effort for sessions a Mono starts, as its settings show it.
struct SubsessionChoice {
    /// Set only when a provider is picked; inherited shows no logo.
    provider: Option<Kind>,
    kind: Kind,
    profile: monocode_core::accounts::Profile,
    current_model: Option<String>,
    model_label: SharedString,
    efforts: Vec<(String, String)>,
    effort_label: SharedString,
}

/// The layer the Mono background dialog paints on.
const BACKGROUND_LAYER: usize = 100;
