//! The Tasks page: a quick-add field, a List grouped by status and a Board
//! with a column per status. The model, the quick-add parser and storage are
//! in `monocode_core::tasks`; this view keeps the list in memory and saves
//! every change on a background thread.
//!
//! A task given to a Captain goes to that Captain's chat (`Monos::hand_task`
//! for code monos, a queued message for personal bots), shows its face and
//! what it is doing, and closes when a handed task's answer arrives.
#[cfg(test)]
mod tests;
mod view;

use crate::{
    input::{self, Input},
    monos::Monos,
    theme::*,
};
use chrono::NaiveDateTime;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Subscription, Window,
    prelude::*,
};
use monocode_core::tasks::{self, Status, Task, quick_add};
use std::path::PathBuf;

pub(crate) enum Event {
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    List,
    Board,
}

/// A Captain who can own a task, as the view draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Captain {
    pub id: String,
    pub name: String,
    pub face: String,
    pub color: u32,
    /// A code mono, which takes tasks through `hand_task`.
    pub crew: bool,
}

/// A card being dragged between board columns.
#[derive(Clone, Debug)]
pub(crate) struct DraggedTask {
    pub id: String,
    pub title: String,
}

pub(crate) struct Tasks {
    path: Option<PathBuf>,
    tasks: Vec<Task>,
    loading: bool,
    error: Option<String>,
    revision: u64,
    focus: FocusHandle,
    quick: Entity<Input>,
    /// The task being renamed and its field.
    editing: Option<(String, Entity<Input>, Subscription)>,
    mode: Mode,
    selected: Option<String>,
    /// The task whose owner picker is open.
    owner_picker: Option<String>,
    owner_anchor: crate::popover::AnchorSlot,
    monos: Option<Entity<Monos>>,
    captains: Vec<Captain>,
    /// Fixed in tests; the wall clock otherwise.
    clock: Option<NaiveDateTime>,
    _subscriptions: Vec<Subscription>,
    _monos: Vec<Subscription>,
}

impl EventEmitter<Event> for Tasks {}
impl Focusable for Tasks {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Tasks {
    /// `path` is the tasks file; `None` keeps them in memory only.
    pub(crate) fn new(path: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let quick = cx.new(|cx| {
            let mut input = Input::field(
                "Quick add task",
                "Add a task: Fix login tomorrow 3pm 45m #auth !high @Captain",
                content(0.4),
                cx,
            );
            input.set_max_chars(tasks::MAX_TITLE + tasks::MAX_NOTES.min(4_000));
            input
        });
        let subscriptions = vec![
            cx.subscribe(&quick, |_, _, _: &input::Changed, cx| cx.notify()),
            cx.subscribe(&quick, |this, _, _: &input::Submitted, cx| {
                this.quick_add(cx)
            }),
        ];
        let mut this = Self {
            path,
            tasks: Vec::new(),
            loading: true,
            error: None,
            revision: 0,
            focus: cx.focus_handle(),
            quick,
            editing: None,
            mode: Mode::List,
            selected: None,
            owner_picker: None,
            owner_anchor: Default::default(),
            monos: None,
            captains: Vec::new(),
            clock: None,
            _subscriptions: subscriptions,
            _monos: Vec::new(),
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            self.loading = false;
            return;
        };
        let work = cx
            .background_executor()
            .spawn(async move { tasks::load(&path) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    // Edits made while loading stay on top of the file.
                    Ok(mut saved) => {
                        saved.retain(|t| !this.tasks.iter().any(|mine| mine.id == t.id));
                        this.tasks.extend(saved);
                    }
                    Err(error) => {
                        // Never overwrite a file that could not be read.
                        this.path = None;
                        this.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps the Captains and their progress current.
    pub(crate) fn set_monos(&mut self, monos: Option<Entity<Monos>>, cx: &mut Context<Self>) {
        if self.monos.as_ref().map(Entity::entity_id) == monos.as_ref().map(Entity::entity_id) {
            self.refresh_captains(cx);
            return;
        }
        self._monos.clear();
        if let Some(monos) = &monos {
            self._monos.push(cx.observe(monos, |this, _, cx| {
                this.refresh_captains(cx);
                cx.notify();
            }));
            self._monos.push(cx.subscribe(
                monos,
                |this, _, done: &crate::monos::MonoTaskDone, cx| {
                    this.handoff_done(&done.message, done.ok, &done.reply, cx)
                },
            ));
        }
        self.monos = monos;
        self.refresh_captains(cx);
        cx.notify();
    }

    fn refresh_captains(&mut self, cx: &App) {
        let Some(monos) = &self.monos else {
            self.captains.clear();
            return;
        };
        self.captains = monos
            .read(cx)
            .roster
            .monos
            .iter()
            .filter(|m| (m.is_bot() || m.is_coding()) && !m.name.trim().is_empty())
            .map(|m| Captain {
                id: m.id.clone(),
                name: m.label(),
                face: m.face().into_owned(),
                color: m.color,
                crew: m.is_coding(),
            })
            .collect();
    }

    #[cfg(test)]
    pub(crate) fn set_captains(&mut self, captains: Vec<Captain>) {
        self.captains = captains;
    }

    #[cfg(test)]
    pub(crate) fn set_clock(&mut self, now: NaiveDateTime) {
        self.clock = Some(now);
    }

    fn now(&self) -> NaiveDateTime {
        self.clock
            .unwrap_or_else(|| chrono::Local::now().naive_local())
    }

    fn now_ms() -> i64 {
        monocode_core::time::now_ms().min(i64::MAX as u64) as i64
    }

    fn captain_pairs(&self) -> Vec<(String, String)> {
        self.captains
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect()
    }

    /// What the quick-add field reads as right now.
    pub(crate) fn draft(&self, cx: &App) -> quick_add::Draft {
        quick_add::parse(
            &self.quick.read(cx).content,
            self.now(),
            &self.captain_pairs(),
        )
    }

    pub(crate) fn count(&self) -> usize {
        self.tasks.iter().filter(|t| !t.is_done()).count()
    }

    pub(crate) fn focus_quick_add(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.quick.focus_handle(cx), cx);
    }

    fn quick_add(&mut self, cx: &mut Context<Self>) {
        let draft = self.draft(cx);
        if draft.title.trim().is_empty() {
            if !self.quick.read(cx).content.trim().is_empty() {
                self.error = Some("Give the task a title.".into());
                cx.notify();
            }
            return;
        }
        if self.tasks.len() >= tasks::MAX_TASKS {
            self.error = Some(format!("Keep at most {} tasks.", tasks::MAX_TASKS));
            cx.notify();
            return;
        }
        let task = Task::from_draft(draft, Self::now_ms());
        let id = task.id.clone();
        let owned = task.owner.is_some();
        self.tasks.push(task);
        self.selected = Some(id.clone());
        self.error = None;
        self.quick
            .update(cx, |input, cx| input.set_text(String::new(), cx));
        if owned {
            self.hand_over(&id, cx);
        }
        self.changed(cx);
    }

    /// Saves after every change, newest revision wins.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.revision += 1;
        cx.notify();
        let Some(path) = self.path.clone() else {
            return;
        };
        let snapshot = self.tasks.clone();
        let revision = self.revision;
        let work = cx
            .background_executor()
            .spawn(async move { tasks::save_revision(&path, &snapshot, revision) });
        cx.spawn(async move |this, cx| {
            if let Err(error) = work.await {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(error);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn task_mut(&mut self, id: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    pub(crate) fn toggle_done(&mut self, id: &str, cx: &mut Context<Self>) {
        let now = Self::now_ms();
        if let Some(task) = self.task_mut(id) {
            task.toggle_done(now);
            self.changed(cx);
        }
    }

    pub(crate) fn set_status(&mut self, id: &str, status: Status, cx: &mut Context<Self>) {
        let now = Self::now_ms();
        if self
            .task_mut(id)
            .is_some_and(|task| task.set_status(status, now))
        {
            self.changed(cx);
        }
    }

    fn delete(&mut self, id: &str, cx: &mut Context<Self>) {
        let before = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        if self.tasks.len() != before {
            if self.selected.as_deref() == Some(id) {
                self.selected = None;
            }
            self.changed(cx);
        }
    }

    /// Gives the task to a Captain (or back to the user with `None`).
    fn assign(&mut self, id: &str, owner: Option<String>, cx: &mut Context<Self>) {
        self.owner_picker = None;
        let now = Self::now_ms();
        let Some(task) = self.task_mut(id) else {
            return;
        };
        if task.owner == owner {
            cx.notify();
            return;
        }
        task.owner = owner.clone();
        task.handoff = None;
        task.updated_at = now;
        if owner.is_some() {
            self.hand_over(id, cx);
        }
        self.changed(cx);
    }

    /// Queues the task in its owner's chat and marks it Doing.
    fn hand_over(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let Some(owner) = task.owner.clone() else {
            return;
        };
        let Some(monos) = self.monos.clone() else {
            self.error =
                Some("Your Captains are still loading; the task is saved for later.".into());
            return;
        };
        let Some(captain) = self.captains.iter().find(|c| c.id == owner).cloned() else {
            self.error = Some("That Captain is no longer available.".into());
            return;
        };
        let text = handoff_text(&task, self.now());
        let result = if captain.crew {
            monos
                .update(cx, |m, cx| {
                    m.hand_task(&owner, "Tasks", &text, &|_| false, cx)
                })
                .map(|(_, message)| Some(message))
        } else {
            monos
                .update(cx, |m, cx| m.mobile_send(&owner, text, Vec::new(), cx))
                .map(|_| None)
        };
        let now = Self::now_ms();
        match result {
            Ok(message) => {
                if let Some(task) = self.task_mut(id) {
                    task.handoff = message;
                    task.set_status(Status::Doing, now);
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// A handed task's answer arrived: done, or back to To do on failure.
    fn handoff_done(&mut self, message: &str, ok: bool, reply: &str, cx: &mut Context<Self>) {
        let now = Self::now_ms();
        let Some(task) = self
            .tasks
            .iter_mut()
            .find(|t| t.handoff.as_deref() == Some(message))
        else {
            return;
        };
        task.handoff = None;
        task.set_status(if ok { Status::Done } else { Status::Todo }, now);
        if !ok {
            self.error = Some(format!("A Captain could not finish a task: {reply}"));
        }
        self.changed(cx);
    }

    /// What the owner is doing, for the row: its face status and a line.
    fn progress(&self, task: &Task, cx: &App) -> Option<(Captain, &'static str, String)> {
        let owner = task.owner.as_deref()?;
        let captain = self.captains.iter().find(|c| c.id == owner)?.clone();
        let monos = self.monos.as_ref()?.read(cx);
        let status = match monos
            .open_chat(owner)
            .map(|chat| chat.read(cx).mono_status())
        {
            Some("working") => "working",
            Some("needs-you") => "needs-you",
            _ => "idle",
        };
        let line = match (task.status, status) {
            (Status::Done, _) => format!("Done by {}", captain.name),
            (_, "working") => format!("{} is working", captain.name),
            (_, "needs-you") => format!("{} needs you", captain.name),
            (Status::Doing, _) if monos.is_busy(owner, cx) => {
                format!("Queued for {}", captain.name)
            }
            (Status::Doing, _) => format!("With {}", captain.name),
            _ => captain.name.clone(),
        };
        Some((captain, status, line))
    }

    /// The order j/k walk: the list's order in List, column by column in
    /// Board.
    fn visible(&self) -> Vec<&Task> {
        let mut out = Vec::new();
        for status in Status::ALL {
            out.extend(self.column(status));
        }
        out
    }

    fn column(&self, status: Status) -> Vec<&Task> {
        let mut tasks: Vec<Task> = self
            .tasks
            .iter()
            .filter(|t| t.status == status)
            .cloned()
            .collect();
        tasks::sort(&mut tasks);
        tasks
            .into_iter()
            .filter_map(|t| self.tasks.iter().find(|mine| mine.id == t.id))
            .collect()
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.visible().iter().map(|t| t.id.clone()).collect();
        if ids.is_empty() {
            return;
        }
        let at = self
            .selected
            .as_ref()
            .and_then(|id| ids.iter().position(|x| x == id));
        let next = match at {
            Some(at) => (at as isize + delta).clamp(0, ids.len() as isize - 1) as usize,
            None if delta < 0 => ids.len() - 1,
            None => 0,
        };
        self.selected = Some(ids[next].clone());
        cx.notify();
    }

    fn start_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.iter().find(|t| t.id == id) else {
            return;
        };
        let title = task.title.clone();
        let field = cx.new(|cx| {
            let mut input = Input::field("Task title", "Task title", content(0.4), cx);
            input.set_max_chars(tasks::MAX_TITLE);
            input.set_text(title, cx);
            input
        });
        let task_id = id.to_string();
        let submitted = cx.subscribe_in(
            &field,
            window,
            move |this, _, _: &input::Submitted, window, cx| this.finish_edit(&task_id, window, cx),
        );
        window.focus(&field.focus_handle(cx), cx);
        self.editing = Some((id.to_string(), field, submitted));
        cx.notify();
    }

    fn finish_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((editing, field, _)) = self.editing.take() else {
            return;
        };
        if editing != id {
            return;
        }
        let title = field.read(cx).content.trim().to_string();
        let now = Self::now_ms();
        if !title.is_empty()
            && let Some(task) = self.task_mut(id)
            && task.title != title
        {
            task.title = title;
            task.updated_at = now;
            self.changed(cx);
        }
        // After this key press is done, so its Enter does not reopen the
        // field from the page.
        cx.defer_in(window, |this, window, cx| window.focus(&this.focus, cx));
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let m = &event.keystroke.modifiers;
        if key == "escape" {
            if self.editing.take().is_some() || self.owner_picker.take().is_some() {
                window.focus(&self.focus, cx);
                cx.notify();
                cx.stop_propagation();
            } else if self.quick.focus_handle(cx).is_focused(window) {
                window.focus(&self.focus, cx);
                cx.stop_propagation();
            }
            return;
        }
        // Letters belong to a field being typed in.
        if !self.focus.is_focused(window) || m.control || m.alt || m.platform || m.function {
            return;
        }
        let selected = self.selected.clone();
        match key {
            "j" | "down" => self.step(1, cx),
            "k" | "up" => self.step(-1, cx),
            "x" | "space" => {
                if let Some(id) = selected {
                    self.toggle_done(&id, cx)
                }
            }
            "enter" => {
                if let Some(id) = selected {
                    self.start_edit(&id, window, cx)
                }
            }
            "c" => self.focus_quick_add(window, cx),
            "b" => {
                self.mode = match self.mode {
                    Mode::List => Mode::Board,
                    Mode::Board => Mode::List,
                };
                cx.notify();
            }
            "backspace" | "delete" => {
                if let Some(id) = selected {
                    self.delete(&id, cx)
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

/// The message a Captain receives for a task.
fn handoff_text(task: &Task, now: NaiveDateTime) -> String {
    let mut text = format!("Task: {}", task.title);
    if let Some(due) = task.due {
        text.push_str(&format!("\nDue: {}", due.label(now.date())));
    }
    if let Some(minutes) = task.length_minutes {
        text.push_str(&format!("\nPlanned: {}", tasks::length_label(minutes)));
    }
    if task.priority != tasks::Priority::None {
        text.push_str(&format!("\nPriority: {}", task.priority.label()));
    }
    if !task.tags.is_empty() {
        text.push_str(&format!("\nTags: {}", task.tags.join(", ")));
    }
    if let Some(project) = &task.project {
        text.push_str(&format!("\nProject: {project}"));
    }
    if !task.notes.trim().is_empty() {
        text.push_str(&format!("\n\n{}", task.notes.trim()));
    }
    for sub in &task.subtasks {
        text.push_str(&format!(
            "\n- [{}] {}",
            if sub.done { "x" } else { " " },
            sub.title
        ));
    }
    text
}
