//! Drawing the Tasks page: header, quick add with live chips, List and Board.
use super::*;
use crate::monos::avatar;
use crate::popover::{Anchor, popover};
use gpui::{AnyElement, FontWeight, MouseButton, Role, SharedString, div, px};
use monocode_core::tasks::{Priority, quick_add::Chip};

impl Render for DraggedTask {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1p5()
            .rounded_md()
            .border_1()
            .border_color(content(0.15))
            .bg(pane_fill())
            .text_size(px(12.))
            .text_color(content(1.))
            .max_w(px(260.))
            .truncate()
            .child(self.title.clone())
    }
}

/// A small rounded label: due, length, tag, priority.
fn chip(text: impl Into<SharedString>, ink: gpui::Hsla) -> gpui::Div {
    div()
        .flex_shrink_0()
        .px_1p5()
        .py(px(1.))
        .rounded_sm()
        .bg(content(0.06))
        .text_size(px(11.))
        .text_color(ink)
        .child(text.into())
}

fn priority_ink(priority: Priority) -> gpui::Hsla {
    match priority {
        Priority::Urgent => danger(),
        Priority::High => warning(),
        Priority::Medium => info(),
        Priority::Low | Priority::None => content(0.55),
    }
}

impl Tasks {
    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let open = self.count();
        let segment =
            |id: &'static str, label: &'static str, mode: Mode, cx: &mut Context<Self>| {
                let on = self.mode == mode;
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .role(Role::Tab)
                    .aria_label(label)
                    .aria_selected(on)
                    .cursor_pointer()
                    .px_2()
                    .py_0p5()
                    .rounded_md()
                    .text_size(px(12.))
                    .text_color(content(if on { 1. } else { 0.55 }))
                    .when(on, |d| d.bg(content(0.1)))
                    .hover(|s| s.text_color(content(1.)))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.mode = mode;
                        cx.notify();
                    }))
            };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(content(1.))
                    .child("Tasks"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(content(0.45))
                    .child(if open == 1 {
                        "1 open".to_string()
                    } else {
                        format!("{open} open")
                    }),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap_0p5()
                    .p_0p5()
                    .rounded_lg()
                    .bg(content(0.04))
                    .child(segment("tasks-mode-list", "List", Mode::List, cx))
                    .child(segment("tasks-mode-board", "Board", Mode::Board, cx)),
            )
            .child(
                icon_button("tasks-close", "Close Tasks", "close")
                    .size(px(28.))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
            .into_any_element()
    }

    fn quick_add_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let draft = self.draft(cx);
        let today = self.now().date();
        let mut chips: Vec<AnyElement> = Vec::new();
        if let Some(Chip::Owner(id, name)) = draft.owner_chip(&self.captain_pairs())
            && let Some(captain) = self.captains.iter().find(|c| c.id == id)
        {
            chips.push(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(avatar::avatar(
                        &captain.face,
                        captain.color,
                        "idle",
                        16.,
                        true,
                    ))
                    .child(chip(name, content(0.8)))
                    .into_any_element(),
            );
        }
        for (ix, piece) in draft.chips().into_iter().enumerate() {
            let ink = match &piece {
                Chip::Priority(p) => priority_ink(*p),
                Chip::Due(_) | Chip::Length(_) => accent_color(),
                _ => content(0.7),
            };
            chips.push(
                chip(piece.label(today), ink)
                    .debug_selector(move || format!("task-chip-{ix}"))
                    .into_any_element(),
            );
        }
        div()
            .id("tasks-quick-add")
            .flex()
            .flex_col()
            .gap_1p5()
            .px_3()
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(content(0.1))
            .bg(content(0.03))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("plus", 14.))
                    .child(div().flex_1().min_w_0().child(self.quick.clone())),
            )
            .when(!chips.is_empty(), |d| {
                d.child(
                    div()
                        .id("tasks-quick-chips")
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .pl(px(22.))
                        .children(chips),
                )
            })
            .into_any_element()
    }

    fn owner_slot(&self, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let id = task.id.clone();
        let progress = self.progress(task, cx);
        let still = cx.reduce_motion();
        let picker_open = self.owner_picker.as_deref() == Some(task.id.as_str());
        div()
            .id(SharedString::from(format!("task-owner-{}", task.id)))
            .role(Role::Button)
            .aria_label("Assign to a Captain")
            .cursor_pointer()
            .relative()
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .py_0p5()
            .rounded_md()
            .hover(|s| s.bg(content(0.08)))
            .when(picker_open, |d| d.child(self.owner_anchor.probe()))
            .map(|d| match progress {
                Some((captain, status, line)) => d
                    .child(avatar::avatar(
                        &captain.face,
                        captain.color,
                        status,
                        18.,
                        still || status != "working",
                    ))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(content(if status == "idle" { 0.5 } else { 0.8 }))
                            .child(line),
                    ),
                None => d.child(icon("account-user", 14.)),
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.owner_picker = if this.owner_picker.as_deref() == Some(id.as_str()) {
                    None
                } else {
                    Some(id.clone())
                };
                cx.notify();
            }))
            .into_any_element()
    }

    fn owner_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.owner_picker.clone()?;
        let weak = cx.weak_entity();
        let row = |key: String,
                   label: String,
                   face: Option<&Captain>,
                   owner: Option<String>,
                   cx: &mut Context<Self>| {
            let id = id.clone();
            div()
                .id(SharedString::from(format!("task-assign-{key}")))
                .role(Role::MenuItem)
                .aria_label(label.clone())
                .cursor_pointer()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1p5()
                .rounded_md()
                .text_size(px(12.))
                .hover(|s| s.bg(content(0.08)))
                .map(|d| match face {
                    Some(c) => d.child(avatar::avatar(&c.face, c.color, "idle", 18., true)),
                    None => d.child(icon("account-user", 14.)),
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.assign(&id, owner.clone(), cx)))
        };
        let mut rows = vec![row("me".into(), "Me".into(), None, None, cx).into_any_element()];
        for captain in self.captains.clone() {
            rows.push(
                row(
                    captain.id.clone(),
                    captain.name.clone(),
                    Some(&captain),
                    Some(captain.id.clone()),
                    cx,
                )
                .into_any_element(),
            );
        }
        Some(
            popover("task-owner-picker", Anchor::Slot(self.owner_anchor.clone()))
                .width(220.)
                .max_height(320.)
                .on_dismiss(move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.owner_picker = None;
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .id("task-owner-list")
                        .p_1()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .when(self.captains.is_empty(), |d| {
                            d.child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .text_size(px(11.))
                                    .text_color(content(0.5))
                                    .child("No Captains yet"),
                            )
                        })
                        .children(rows),
                )
                .into_any_element(),
        )
    }

    fn details(&self, task: &Task) -> Vec<AnyElement> {
        let today = self.now().date();
        let mut out = Vec::new();
        if let Some(due) = task.due {
            let late = !task.is_done()
                && (due.date < today
                    || (due.date == today && due.time.is_some_and(|t| t < self.now().time())));
            out.push(
                chip(due.label(today), if late { danger() } else { content(0.6) })
                    .into_any_element(),
            );
        }
        if let Some(minutes) = task.length_minutes {
            out.push(chip(tasks::length_label(minutes), content(0.6)).into_any_element());
        }
        if task.priority != Priority::None {
            out.push(chip(task.priority.label(), priority_ink(task.priority)).into_any_element());
        }
        if let Some((done, all)) = task.subtask_progress() {
            out.push(chip(format!("{done}/{all}"), content(0.6)).into_any_element());
        }
        for tag in &task.tags {
            out.push(chip(format!("#{tag}"), content(0.5)).into_any_element());
        }
        if let Some(project) = &task.project {
            out.push(chip(format!("+{project}"), content(0.5)).into_any_element());
        }
        out
    }

    fn check(&self, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let id = task.id.clone();
        let done = task.is_done();
        div()
            .id(SharedString::from(format!("task-check-{}", task.id)))
            .role(Role::CheckBox)
            .aria_label(if done { "Mark not done" } else { "Mark done" })
            .aria_selected(done)
            .cursor_pointer()
            .size(px(16.))
            .flex_shrink_0()
            .rounded_full()
            .border_1()
            .border_color(if done { accent_color() } else { content(0.35) })
            .when(done, |d| d.bg(accent_color()))
            .when(task.status == Status::Doing, |d| {
                d.border_color(accent_color())
            })
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.border_color(accent_color()))
            .when(done, |d| {
                d.child(icon("check", 10.).text_color(background_base()))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_done(&id, cx)
            }))
            .into_any_element()
    }

    fn title(&self, task: &Task) -> AnyElement {
        if let Some((id, field, _)) = &self.editing
            && *id == task.id
        {
            return div()
                .flex_1()
                .min_w_0()
                .child(field.clone())
                .into_any_element();
        }
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(13.))
            .text_color(content(if task.is_done() { 0.45 } else { 1. }))
            .when(task.is_done(), |d| d.line_through())
            .child(task.title.clone())
            .into_any_element()
    }

    fn row(&self, ix: usize, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let id = task.id.clone();
        let selected = self.selected.as_deref() == Some(task.id.as_str());
        div()
            .id(SharedString::from(format!("task-row-{}", task.id)))
            .debug_selector(move || format!("task-row-{ix}"))
            .role(Role::ListItem)
            .aria_label(task.title.clone())
            .aria_selected(selected)
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .min_h(px(34.))
            .rounded_md()
            .when(selected, |d| d.bg(text_selection()))
            .when(!selected, |d| d.hover(|s| s.bg(content(0.04))))
            .child(self.check(task, cx))
            .child(self.title(task))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .children(self.details(task)),
            )
            .child(self.owner_slot(task, cx))
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.selected = Some(id.clone());
                    if event.click_count() >= 2 {
                        this.start_edit(&id, window, cx);
                    } else {
                        window.focus(&this.focus, cx);
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut body = div().flex().flex_col().gap_3();
        let mut ix = 0;
        for status in Status::ALL {
            let column: Vec<Task> = self.column(status).into_iter().cloned().collect();
            if column.is_empty() && status != Status::Todo {
                continue;
            }
            let mut group = div().flex().flex_col().gap_0p5().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .child(section_label(status.label()))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(content(0.4))
                            .child(column.len().to_string()),
                    ),
            );
            for task in &column {
                group = group.child(self.row(ix, task, cx));
                ix += 1;
            }
            body = body.child(group);
        }
        body.into_any_element()
    }

    fn card(&self, ix: usize, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let id = task.id.clone();
        let selected = self.selected.as_deref() == Some(task.id.as_str());
        let drag = DraggedTask {
            id: task.id.clone(),
            title: task.title.clone(),
        };
        div()
            .id(SharedString::from(format!("task-card-{}", task.id)))
            .debug_selector(move || format!("task-card-{ix}"))
            .role(Role::ListItem)
            .aria_label(task.title.clone())
            .aria_selected(selected)
            .cursor_grab()
            .flex()
            .flex_col()
            .gap_1p5()
            .p_2()
            .rounded_lg()
            .border_1()
            .border_color(if selected {
                accent_color().opacity(0.5)
            } else {
                content(0.08)
            })
            .bg(pane_fill())
            .hover(|s| s.border_color(content(0.18)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.check(task, cx))
                    .child(self.title(task)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(self.details(task)),
            )
            .when(task.owner.is_some(), |d| d.child(self.owner_slot(task, cx)))
            .on_drag(drag, |task, _, _, cx| cx.new(|_| task.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected = Some(id.clone());
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn board(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut ix = 0;
        let mut columns = Vec::new();
        for status in Status::ALL {
            let tasks: Vec<Task> = self.column(status).into_iter().cloned().collect();
            let key = match status {
                Status::Todo => "todo",
                Status::Doing => "doing",
                Status::Done => "done",
            };
            let mut cards = Vec::new();
            for task in &tasks {
                cards.push(self.card(ix, task, cx));
                ix += 1;
            }
            columns.push(
                div()
                    .id(SharedString::from(format!("board-column-{key}")))
                    .debug_selector(move || format!("board-column-{key}"))
                    .role(Role::List)
                    .aria_label(status.label())
                    .flex_1()
                    .min_w(px(200.))
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .p_2()
                    .rounded_lg()
                    .bg(content(0.025))
                    .drag_over::<DraggedTask>(|s, _, _, _| s.bg(accent_color().opacity(0.08)))
                    .on_drop(cx.listener(move |this, task: &DraggedTask, _, cx| {
                        this.set_status(&task.id, status, cx)
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_1()
                            .pb_1()
                            .child(section_label(status.label()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(content(0.4))
                                    .child(tasks.len().to_string()),
                            ),
                    )
                    .children(cards)
                    .child(div().min_h(px(40.)).flex_1())
                    .into_any_element(),
            );
        }
        div()
            .flex()
            .items_start()
            .gap_3()
            .min_h(px(320.))
            .children(columns)
            .into_any_element()
    }
}

impl Render for Tasks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = !self.loading && self.tasks.is_empty();
        div()
            .id("tasks")
            .debug_selector(|| "tasks".into())
            .role(Role::Main)
            .aria_label("Tasks")
            .key_context("Tasks")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .min_h_0()
            .bg(main_pane_fill())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_6()
                    .pt_5()
                    .pb_3()
                    .child(self.header(cx))
                    .child(self.quick_add_box(cx))
                    .when_some(self.error.clone(), |d, error| {
                        d.child(
                            div()
                                .id("tasks-error")
                                .text_size(px(12.))
                                .text_color(danger())
                                .cursor_pointer()
                                .child(error)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.error = None;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .id("tasks-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_6()
                    .pb_6()
                    .when(empty, |d| {
                        d.child(
                            div()
                                .pt_8()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_1()
                                .text_size(px(13.))
                                .text_color(content(0.5))
                                .child("Nothing to do yet.")
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(content(0.4))
                                        .child("Press C to add a task. J/K move, X marks done, Enter renames, B switches to Board."),
                                ),
                        )
                    })
                    .when(!empty, |d| {
                        d.child(match self.mode {
                            Mode::List => self.list(cx),
                            Mode::Board => self.board(cx),
                        })
                    }),
            )
            .children(self.owner_menu(cx))
    }
}
