//! Personal tasks: what the user plans to do, when, for how long, and which
//! Captain (if any) works on it. Saved as one JSON file in the app's data
//! folder (`tasks.json`), written atomically off the UI thread.
//!
//! Dates and times are local wall-clock values (`NaiveDate`/`NaiveTime`): a
//! task due "tomorrow 3pm" stays at 3pm when the user travels.
//!
//! The calendar reads planned work through [`planned_blocks`].
pub mod quick_add;
#[cfg(test)]
mod tests;

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "tasks.json";
pub const MAX_TITLE: usize = 300;
pub const MAX_NOTES: usize = 100_000;
pub const MAX_TASKS: usize = 10_000;
pub const MAX_SUBTASKS: usize = 100;
/// The longest a task can be planned for: one day.
pub const MAX_LENGTH_MINUTES: u32 = 24 * 60;
const MAX_FILE: u64 = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Todo,
    Doing,
    Done,
}

impl Status {
    pub const ALL: [Status; 3] = [Status::Todo, Status::Doing, Status::Done];
    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "To do",
            Self::Doing => "Doing",
            Self::Done => "Done",
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    #[default]
    None,
    Low,
    Medium,
    High,
    Urgent,
}

impl Priority {
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "No priority",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Urgent => "Urgent",
        }
    }
}

/// When a task is due: a day, and optionally a time on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Due {
    #[serde(with = "date_format")]
    pub date: NaiveDate,
    #[serde(default, with = "time_format", skip_serializing_if = "Option::is_none")]
    pub time: Option<NaiveTime>,
}

impl Due {
    pub fn day(date: NaiveDate) -> Self {
        Self { date, time: None }
    }
    pub fn at(date: NaiveDate, time: NaiveTime) -> Self {
        Self {
            date,
            time: Some(time),
        }
    }
    /// "Today", "Tomorrow", "Mon 3", or "Mar 3 2027" past this year,
    /// followed by the time when there is one.
    pub fn label(&self, today: NaiveDate) -> String {
        let days = (self.date - today).num_days();
        let day = match days {
            0 => "Today".to_string(),
            1 => "Tomorrow".to_string(),
            -1 => "Yesterday".to_string(),
            2..=6 => self.date.format("%a").to_string(),
            _ if self.date.format("%Y").to_string() == today.format("%Y").to_string() => {
                self.date.format("%b %-d").to_string()
            }
            _ => self.date.format("%b %-d %Y").to_string(),
        };
        match self.time {
            Some(time) => format!("{day} {}", time_label(time)),
            None => day,
        }
    }
}

/// `15:00` → "3pm", `09:30` → "9:30am".
pub fn time_label(time: NaiveTime) -> String {
    if time.format("%M").to_string() == "00" {
        time.format("%-I%P").to_string()
    } else {
        time.format("%-I:%M%P").to_string()
    }
}

/// `90` → "1h 30m", `45` → "45m", `120` → "2h".
pub fn length_label(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subtask {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub priority: Priority,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<Due>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_minutes: Option<u32>,
    /// The Captain (a Mono's id) working on it; `None` is the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// The message queued in the owner's chat when the task was handed over,
    /// so its answer can close the task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    #[serde(default)]
    pub subtasks: Vec<Subtask>,
    pub created_at: i64,
    pub updated_at: i64,
}

pub fn new_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}

impl Task {
    /// A task from a quick-add draft; `now` is milliseconds since the epoch.
    pub fn from_draft(draft: quick_add::Draft, now: i64) -> Self {
        Self {
            id: new_id(),
            title: clip(draft.title.trim(), MAX_TITLE),
            notes: clip(&draft.notes, MAX_NOTES),
            status: Status::Todo,
            priority: draft.priority,
            tags: crate::notes::normalize_tags(&draft.tags),
            project: draft.project,
            due: draft.due,
            length_minutes: draft
                .length_minutes
                .map(|minutes| minutes.min(MAX_LENGTH_MINUTES)),
            owner: draft.owner,
            handoff: None,
            subtasks: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn is_done(&self) -> bool {
        self.status == Status::Done
    }

    pub fn set_status(&mut self, status: Status, now: i64) -> bool {
        if self.status == status {
            return false;
        }
        self.status = status;
        self.updated_at = now;
        true
    }

    /// Done goes back to To do; anything else becomes Done.
    pub fn toggle_done(&mut self, now: i64) {
        let next = if self.is_done() {
            Status::Todo
        } else {
            Status::Done
        };
        self.set_status(next, now);
    }

    pub fn subtask_progress(&self) -> Option<(usize, usize)> {
        (!self.subtasks.is_empty()).then(|| {
            (
                self.subtasks.iter().filter(|s| s.done).count(),
                self.subtasks.len(),
            )
        })
    }

    /// The planned block this task fills, when it has a day, a time and a
    /// length.
    pub fn planned(&self) -> Option<(NaiveDateTime, NaiveDateTime)> {
        let due = self.due?;
        let start = due.date.and_time(due.time?);
        let minutes = self.length_minutes.filter(|m| *m > 0)?;
        Some((start, start + Duration::minutes(i64::from(minutes))))
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || self.title.to_lowercase().contains(&query)
            || self.notes.to_lowercase().contains(&query)
            || self
                .tags
                .iter()
                .any(|tag| tag.contains(query.trim_start_matches('#')))
            || self
                .project
                .as_deref()
                .is_some_and(|p| p.to_lowercase().contains(&query))
    }
}

/// The order a list shows: open work by due time (undated last), then by
/// priority, then oldest first.
pub fn sort(tasks: &mut [Task]) {
    tasks.sort_by(|a, b| {
        let due = |t: &Task| t.due.map(|d| (d.date, d.time.unwrap_or(NaiveTime::MIN)));
        match (due(a), due(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then(b.priority.cmp(&a.priority))
        .then(a.created_at.cmp(&b.created_at))
    });
}

/// A task as a block on the calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedBlock {
    pub id: String,
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub status: Status,
    pub owner: Option<String>,
}

/// The tasks that are planned sessions between `from` (inclusive) and `to`
/// (exclusive), by the day they start, sorted by start time.
///
/// Only tasks with a due date, a due time and a length become blocks: an
/// all-day or unsized task has no place on a time grid. Done tasks are kept
/// (the calendar can dim them with `status`). A block may run past midnight;
/// it is listed on the day it starts.
pub fn planned_blocks(tasks: &[Task], from: NaiveDate, to: NaiveDate) -> Vec<PlannedBlock> {
    let mut blocks: Vec<PlannedBlock> = tasks
        .iter()
        .filter_map(|task| {
            let (start, end) = task.planned()?;
            (start.date() >= from && start.date() < to).then(|| PlannedBlock {
                id: task.id.clone(),
                title: task.title.clone(),
                start,
                end,
                status: task.status,
                owner: task.owner.clone(),
            })
        })
        .collect();
    blocks.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.title.cmp(&b.title)));
    blocks
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    tasks: Vec<Task>,
}

/// Where the tasks live inside the app's data folder.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

/// Reads the saved tasks; a missing file is an empty list. A file that
/// cannot be read is an error, so it is never overwritten with nothing.
pub fn load(path: &Path) -> Result<Vec<Task>, String> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("Could not read your tasks.".into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read your tasks.")?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("The tasks file is too large to open.".into());
    }
    let file: File = serde_json::from_slice(&bytes)
        .map_err(|_| "The tasks file is damaged; it was not overwritten.")?;
    Ok(file.tasks)
}

/// Writes every task beside the file and renames it over, so a crash leaves
/// the previous list whole. Call it off the UI thread.
pub fn save(path: &Path, tasks: &[Task]) -> Result<(), String> {
    if tasks.len() > MAX_TASKS {
        return Err(format!("Keep at most {MAX_TASKS} tasks."));
    }
    let parent = path.parent().ok_or("Invalid tasks path.")?;
    std::fs::create_dir_all(parent).map_err(|_| "Could not create the tasks folder.")?;
    let bytes = serde_json::to_vec_pretty(&File {
        version: 1,
        tasks: tasks.to_vec(),
    })
    .map_err(|_| "Could not encode your tasks.")?;
    let mut file =
        tempfile::NamedTempFile::new_in(parent).map_err(|_| "Could not save your tasks.")?;
    file.write_all(&bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "Could not save your tasks.")?;
    file.persist(path)
        .map_err(|_| "Could not replace your tasks.")?;
    Ok(())
}

/// Saves `tasks` unless a newer `revision` already reached `path`. Saves run
/// on background threads and can finish out of order; this keeps the last
/// edit on disk.
pub fn save_revision(path: &Path, tasks: &[Task], revision: u64) -> Result<(), String> {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex};
    static WRITTEN: LazyLock<Mutex<HashMap<PathBuf, u64>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    let mut written = WRITTEN.lock().map_err(|_| "Could not save your tasks.")?;
    if written.get(path).is_some_and(|last| *last > revision) {
        return Ok(());
    }
    save(path, tasks)?;
    written.insert(path.to_path_buf(), revision);
    Ok(())
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

mod date_format {
    use chrono::NaiveDate;
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(date: &NaiveDate, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&date.format("%Y-%m-%d").to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<NaiveDate, D::Error> {
        let text = String::deserialize(d)?;
        NaiveDate::parse_from_str(&text, "%Y-%m-%d").map_err(D::Error::custom)
    }
}

mod time_format {
    use chrono::NaiveTime;
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(time: &Option<NaiveTime>, s: S) -> Result<S::Ok, S::Error> {
        match time {
            Some(time) => s.serialize_str(&time.format("%H:%M").to_string()),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<NaiveTime>, D::Error> {
        match Option::<String>::deserialize(d)? {
            Some(text) => NaiveTime::parse_from_str(&text, "%H:%M")
                .map(Some)
                .map_err(D::Error::custom),
            None => Ok(None),
        }
    }
}
