//! The React Mono habit schedule, claiming and run-history policy.
use super::files;
use super::outcomes::ReportStatus;
use chrono::{DateTime, Datelike, Duration, Local, TimeZone, Timelike};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::Path;
pub const MAX: usize = 20;
/// Runs kept per habit, newest first.
pub const RUNS_KEPT: usize = 20;
/// Longest report kept with a run.
pub const REPORT_KEPT_CHARS: usize = 4000;
pub const GRACE_MS: u64 = 2 * 60 * 60 * 1000;
/// Hourly habits skip missed runs after 15 minutes instead of catching up later.
pub const HOURLY_GRACE_MS: u64 = 15 * 60 * 1000;
pub const TIMEOUT_MS: u64 = 60 * 60 * 1000;
pub const APPROVAL_WAIT_MS: u64 = 12 * 60 * 60 * 1000;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    #[serde(alias = "kind")]
    pub schedule_kind: String,
    #[serde(default)]
    pub minute: u32,
    #[serde(default = "nine")]
    pub time: String,
    #[serde(default = "monday")]
    pub day_of_week: u32,
}
fn nine() -> String {
    "09:00".into()
}
fn monday() -> u32 {
    1
}
impl Default for Schedule {
    fn default() -> Self {
        Self {
            schedule_kind: "daily".into(),
            minute: 0,
            time: nine(),
            day_of_week: 1,
        }
    }
}
impl Schedule {
    pub fn validate(&self) -> Result<(), String> {
        let (h, m) = self.time.split_once(':').ok_or("Time must be HH:MM")?;
        if !["hourly", "daily", "weekdays", "weekly"].contains(&self.schedule_kind.as_str())
            || h.len() != 2
            || m.len() != 2
            || h.parse::<u32>().ok().is_none_or(|h| h > 23)
            || m.parse::<u32>().ok().is_none_or(|m| m > 59)
            || self.minute > 59
            || self.day_of_week > 6
        {
            return Err("Choose hourly, daily, weekdays or weekly, a valid 24-hour time, minute 0–59 and weekday 0–6".into());
        }
        Ok(())
    }
    pub fn label(&self) -> String {
        match self.schedule_kind.as_str() {
            "hourly" => format!("Hourly at :{:02}", self.minute),
            "weekdays" => format!("Weekdays at {}", self.time),
            "weekly" => format!(
                "{} at {}",
                [
                    "Sunday",
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday"
                ][self.day_of_week.min(6) as usize],
                self.time
            ),
            _ => format!("Daily at {}", self.time),
        }
    }
    pub fn next(&self, after: u64) -> Result<u64, String> {
        self.validate()?;
        let start = DateTime::from_timestamp_millis(after as i64)
            .ok_or("Invalid schedule date")?
            .with_timezone(&Local);
        let hour = self.time[..2].parse::<u32>().unwrap();
        let minute = self.time[3..].parse::<u32>().unwrap();
        // Iterate real minutes across DST transitions. Wall-clock predicates
        // avoid invalid or duplicated local-time arithmetic.
        let mut at =
            start.with_second(0).unwrap().with_nanosecond(0).unwrap() + Duration::minutes(1);
        for _ in 0..8 * 24 * 60 {
            let day = at.weekday().num_days_from_sunday();
            let matches = if self.schedule_kind == "hourly" {
                at.minute() == self.minute
            } else {
                at.hour() == hour
                    && at.minute() == minute
                    && match self.schedule_kind.as_str() {
                        "weekdays" => (1..=5).contains(&day),
                        "weekly" => day == self.day_of_week,
                        _ => true,
                    }
            };
            if matches {
                return Ok(at.timestamp_millis().max(0) as u64);
            }
            at += Duration::minutes(1);
        }
        Err("No next habit run found".into())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Habit {
    pub id: String,
    pub name: String,
    pub instructions: String,
    pub schedule: Schedule,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub next_run_at: u64,
    pub last_run_at: Option<u64>,
    pub last_outcome: Option<String>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub runs: Vec<Run>,
    #[serde(default)]
    pub run_requested: bool,
    #[serde(default)]
    pub running_since: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_card: Option<String>,
    /// A wake the agent set for itself: it runs once at `next_run_at` and is
    /// then removed. Written as `"once": true`, and only when true.
    #[serde(
        default,
        deserialize_with = "only_true",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub once: bool,
}
fn yes() -> bool {
    true
}
/// The desktop app honours `once` only when it is exactly `true`.
fn only_true<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)? == serde_json::Value::Bool(true))
}
/// The desktop app keeps a run's status only when it is one of the four known
/// values, and an unknown one must not discard the run.
fn known_status<'de, D: Deserializer<'de>>(d: D) -> Result<Option<ReportStatus>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or(None))
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub at: u64,
    #[serde(default)]
    pub duration_ms: u64,
    pub outcome: String,
    pub report: Option<String>,
    /// Where the report stands (see [`ReportStatus`]); absent on plain runs.
    #[serde(
        default,
        deserialize_with = "known_status",
        skip_serializing_if = "Option::is_none"
    )]
    pub status: Option<ReportStatus>,
    pub error: Option<String>,
}
impl Habit {
    pub fn new(
        name: String,
        instructions: String,
        schedule: Schedule,
        now: u64,
    ) -> Result<Self, String> {
        if name.trim().is_empty()
            || name.chars().count() > 120
            || instructions.trim().is_empty()
            || instructions.len() > 32000
        {
            return Err("A habit needs a name and instructions".into());
        }
        let next_run_at = schedule.next(now)?;
        Ok(Self {
            id: super::new_id(),
            name: name.trim().into(),
            instructions: instructions.trim().into(),
            schedule,
            enabled: true,
            created_at: now,
            next_run_at,
            last_run_at: None,
            last_outcome: None,
            last_error: None,
            runs: Vec::new(),
            run_requested: false,
            running_since: None,
            from_card: None,
            once: false,
        })
    }
    /// When the habit runs, as its row says it: "Once, Thu 09:30" for a wake.
    pub fn when_label(&self) -> String {
        if !self.once {
            return self.schedule.label();
        }
        match DateTime::from_timestamp_millis(self.next_run_at as i64) {
            Some(at) => format!("Once, {}", at.with_timezone(&Local).format("%a %H:%M")),
            None => "Once".into(),
        }
    }
    /// The habit as `habits.list` and friends show it to an agent.
    pub fn view(&self) -> serde_json::Value {
        use serde_json::{json, Map, Value};
        let local = |ms: u64| {
            DateTime::from_timestamp_millis(ms as i64)
                .map(|at| {
                    at.with_timezone(&Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default()
        };
        let mut view = Map::new();
        view.insert("id".into(), json!(self.id));
        view.insert("name".into(), json!(self.name));
        view.insert("instructions".into(), json!(self.instructions));
        view.insert("schedule".into(), json!(self.when_label()));
        if self.once {
            view.insert("wake".into(), json!(true));
        }
        view.insert("enabled".into(), json!(self.enabled));
        view.insert(
            "nextRun".into(),
            if self.enabled {
                json!(local(self.next_run_at))
            } else {
                Value::Null
            },
        );
        if self.running_since.is_some() {
            view.insert("running".into(), json!(true));
        }
        if let Some(at) = self.last_run_at.filter(|at| *at != 0) {
            view.insert("lastRun".into(), json!(local(at)));
            if let Some(outcome) = &self.last_outcome {
                view.insert("lastOutcome".into(), json!(outcome));
            }
            if let Some(error) = self.last_error.as_ref().filter(|e| !e.is_empty()) {
                view.insert("lastError".into(), json!(error));
            }
        }
        Value::Object(view)
    }
    /// Takes the habit's next run at `now`: marks it running and moves the
    /// schedule on. A manual run (`run_requested`) leaves a pending time alone.
    /// A wake keeps its time and stays enabled while it runs; it is removed
    /// when the run is recorded (see `outcomes::record_run`).
    pub fn claim(&mut self, now: u64) -> Result<(), String> {
        self.running_since = Some(now);
        let manual = std::mem::take(&mut self.run_requested);
        if !self.once && (!manual || self.next_run_at <= now) {
            self.next_run_at = self.schedule.next(now)?;
        }
        Ok(())
    }
    pub fn grace_ms(&self) -> u64 {
        if self.schedule.schedule_kind == "hourly" {
            HOURLY_GRACE_MS
        } else {
            GRACE_MS
        }
    }
    /// Moves a habit that came due longer ago than the grace period (the app
    /// was closed) on to its next time instead of catching up. A missed wake
    /// has no next time, so it is switched off.
    pub fn skip_missed(&mut self, now: u64) -> Result<(), String> {
        let grace = self.grace_ms();
        if self.enabled && self.next_run_at < now && now - self.next_run_at > grace {
            if self.once {
                if !self.run_requested {
                    self.enabled = false;
                }
            } else {
                self.next_run_at = self.schedule.next(now)?;
            }
        }
        Ok(())
    }
    pub fn due(&self, now: u64) -> bool {
        let grace = self.grace_ms();
        self.running_since.is_none()
            && (self.run_requested
                || self.enabled && self.next_run_at <= now && now - self.next_run_at <= grace)
    }
    pub fn finish(&mut self, run: Run) -> Result<(), String> {
        self.last_run_at = Some(run.at);
        self.last_outcome = Some(run.outcome.clone());
        self.last_error = run.error.clone();
        self.running_since = None;
        self.runs.insert(0, run);
        self.runs.truncate(RUNS_KEPT);
        Ok(())
    }
}
pub fn load(root: &Path, id: &str) -> Result<Vec<Habit>, String> {
    let file = files::read(root, id, None, "habits.json")?;
    parse(file.text.as_deref())
}
fn parse(text: Option<&str>) -> Result<Vec<Habit>, String> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let values: Vec<serde_json::Value> =
        serde_json::from_str(text).map_err(|e| format!("Cannot read habits: {e}"))?;
    Ok(values
        .into_iter()
        .filter_map(|mut value| {
            // The desktop parser accepts each recent run independently. A bad
            // history item must not make the habit (and its controls) disappear.
            if let Some(items) = value.get_mut("runs") {
                let runs: Vec<Run> = items
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|run| serde_json::from_value::<Run>(run.clone()).ok())
                    .filter(|run| {
                        ["posted", "quiet", "failed", "interrupted"].contains(&run.outcome.as_str())
                    })
                    .take(RUNS_KEPT)
                    .collect();
                *items = serde_json::to_value(runs).ok()?;
            }
            serde_json::from_value::<Habit>(value).ok()
        })
        .filter(|h| {
            !h.id.trim().is_empty()
                && !h.name.trim().is_empty()
                && !h.instructions.trim().is_empty()
                && h.schedule.validate().is_ok()
        })
        .take(MAX)
        .collect())
}
pub fn update<T>(
    root: &Path,
    id: &str,
    change: impl Fn(&mut Vec<Habit>) -> Result<T, String>,
) -> Result<T, String> {
    for _ in 0..5 {
        let file = files::read(root, id, None, "habits.json")?;
        let mut habits = parse(file.text.as_deref())?;
        let result = change(&mut habits)?;
        if habits.len() > MAX {
            return Err("At most 20 habits per Mono".into());
        }
        let text = serde_json::to_string_pretty(&habits).map_err(|e| e.to_string())? + "\n";
        match files::save(root, id, None, "habits.json", &text, Some(&file.hash)) {
            Ok(_) => return Ok(result),
            Err(e) if e == files::CONFLICT => continue,
            Err(e) => return Err(e),
        }
    }
    Err("Habits kept changing; try again".into())
}
pub fn report(text: &str) -> Option<String> {
    let t = text.trim();
    let simple = t
        .chars()
        .filter(|c| !c.is_whitespace() && !"`*.".contains(*c))
        .collect::<String>();
    if simple == "NOTHING_TO_REPORT" {
        return None;
    }
    let text = t.trim_end_matches("NOTHING_TO_REPORT").trim();
    (!text.is_empty()).then(|| text.chars().take(4000).collect())
}

/// The most occurrences one habit gives a calendar range: an hourly habit over a long month.
pub const OCCURRENCES_KEPT: usize = 24 * 42;

impl Schedule {
    /// Every time this schedule runs in `[from, to)` (milliseconds since the epoch) on the
    /// clock of `zone`, earliest first, at most [`OCCURRENCES_KEPT`]. A wall time the clock
    /// skips (a daylight-saving jump) has no run; one it repeats runs at its first instance.
    /// Nothing for an invalid schedule or a range that runs backwards.
    pub fn occurrences<Z: TimeZone>(&self, from: i64, to: i64, zone: &Z) -> Vec<i64> {
        let (Ok(()), Some(first), Some(last)) = (
            self.validate(),
            DateTime::from_timestamp_millis(from),
            DateTime::from_timestamp_millis(to),
        ) else {
            return Vec::new();
        };
        if to <= from {
            return Vec::new();
        }
        let hour = self.time[..2].parse::<u32>().unwrap_or(9);
        let minute = self.time[3..].parse::<u32>().unwrap_or(0);
        let (first, last) = (
            first.with_timezone(zone).date_naive(),
            last.with_timezone(zone).date_naive(),
        );
        let mut found = Vec::new();
        let mut day = first;
        while day <= last && found.len() < OCCURRENCES_KEPT {
            let weekday = day.weekday().num_days_from_sunday();
            let times: Vec<(u32, u32)> = match self.schedule_kind.as_str() {
                "hourly" => (0..24).map(|h| (h, self.minute)).collect(),
                "weekdays" if !(1..=5).contains(&weekday) => Vec::new(),
                "weekly" if weekday != self.day_of_week => Vec::new(),
                _ => vec![(hour, minute)],
            };
            for (h, m) in times {
                let Some(wall) = day.and_hms_opt(h, m, 0) else {
                    continue;
                };
                let Some(at) = zone.from_local_datetime(&wall).earliest() else {
                    continue;
                };
                let at = at.timestamp_millis();
                if (from..to).contains(&at) && found.len() < OCCURRENCES_KEPT {
                    found.push(at);
                }
            }
            day = match day.succ_opt() {
                Some(next) => next,
                None => break,
            };
        }
        found
    }
}

/// One run of a habit, as a calendar draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub habit_id: String,
    pub name: String,
    /// Milliseconds since the epoch.
    pub at: i64,
}

/// The runs of the enabled habits in `[from, to)` on the clock of `zone`, earliest first. A
/// wake the agent set for itself (`once`) runs only at its `next_run_at`.
pub fn occurrences<Z: TimeZone>(habits: &[Habit], from: i64, to: i64, zone: &Z) -> Vec<Occurrence> {
    let mut found: Vec<Occurrence> = habits
        .iter()
        .filter(|habit| habit.enabled)
        .flat_map(|habit| {
            let times = if habit.once {
                let at = habit.next_run_at as i64;
                if (from..to).contains(&at) {
                    vec![at]
                } else {
                    Vec::new()
                }
            } else {
                habit.schedule.occurrences(from, to, zone)
            };
            times.into_iter().map(|at| Occurrence {
                habit_id: habit.id.clone(),
                name: habit.name.clone(),
                at,
            })
        })
        .collect();
    found.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.name.cmp(&b.name)));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_habit_optional_timestamps_and_partial_history_remain_editable() {
        let text = r#"[{"id":"desktop","name":"Digest","instructions":"Check the news",
            "schedule":{"scheduleKind":"daily"},"fromCard":"suggestion-1",
            "runs":[{"at":100,"outcome":"posted","report":"**News**"},
                    {"at":"bad","outcome":"failed"},
                    {"at":80,"outcome":"quiet"}]}]"#;
        let habits = parse(Some(text)).unwrap();
        assert_eq!(habits.len(), 1);
        let h = &habits[0];
        assert_eq!(h.created_at, 0);
        assert_eq!(h.next_run_at, 0);
        assert_eq!(h.runs.len(), 2);
        assert_eq!(h.runs[0].duration_ms, 0);
        assert_eq!(h.runs[0].report.as_deref(), Some("**News**"));
        assert_eq!(h.from_card.as_deref(), Some("suggestion-1"));
        let serialized = serde_json::to_string(&habits).unwrap();
        assert_eq!(parse(Some(&serialized)).unwrap()[0].from_card, h.from_card);
    }

    #[test]
    fn malformed_history_does_not_hide_an_otherwise_valid_habit() {
        let text = r#"[{"id":"desktop","name":"Digest","instructions":"Check updates",
            "schedule":{"scheduleKind":"hourly","minute":15},"runs":null}]"#;
        let habits = parse(Some(text)).unwrap();
        assert_eq!(habits.len(), 1);
        assert!(habits[0].runs.is_empty());
    }

    #[test]
    fn hourly_habits_use_shorter_grace_period_to_skip_missed_runs_after_sleep() {
        let text = r#"[{"id":"desktop","name":"Hourly Audit","instructions":"Check inbox",
            "schedule":{"scheduleKind":"hourly","minute":0},"runs":[]}]"#;
        let mut habit = parse(Some(text)).unwrap().remove(0);
        assert_eq!(habit.grace_ms(), HOURLY_GRACE_MS);

        let scheduled_time = 1_000_000_000;
        habit.next_run_at = scheduled_time;

        // Within 15 minutes (HOURLY_GRACE_MS), it is due
        assert!(habit.due(scheduled_time + 10 * 60 * 1000));

        // After 20 minutes (e.g. computer was asleep), it is not due and skips missed
        assert!(!habit.due(scheduled_time + 20 * 60 * 1000));
        habit.skip_missed(scheduled_time + 20 * 60 * 1000).unwrap();
        assert!(habit.next_run_at > scheduled_time);
    }

    fn schedule(kind: &str, time: &str, minute: u32, day_of_week: u32) -> Schedule {
        Schedule {
            schedule_kind: kind.into(),
            minute,
            time: time.into(),
            day_of_week,
        }
    }

    fn ms(text: &str) -> i64 {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .timestamp_millis()
    }

    #[test]
    fn schedules_expand_into_their_runs_in_a_range() {
        let utc = chrono::Utc;
        // Monday 30 November to Monday 7 December 2026.
        let (from, to) = (ms("2026-11-30T00:00:00Z"), ms("2026-12-07T00:00:00Z"));
        let daily = schedule("daily", "09:30", 0, 1).occurrences(from, to, &utc);
        assert_eq!(daily.len(), 7);
        assert_eq!(daily[0], ms("2026-11-30T09:30:00Z"));
        let weekdays = schedule("weekdays", "08:00", 0, 1).occurrences(from, to, &utc);
        assert_eq!(weekdays.len(), 5);
        assert_eq!(*weekdays.last().unwrap(), ms("2026-12-04T08:00:00Z"));
        let weekly = schedule("weekly", "17:00", 0, 3).occurrences(from, to, &utc);
        assert_eq!(weekly, [ms("2026-12-02T17:00:00Z")], "Wednesday");
        let hourly = schedule("hourly", "09:00", 15, 1).occurrences(from, from + 86_400_000, &utc);
        assert_eq!(hourly.len(), 24);
        assert_eq!(hourly[1], ms("2026-11-30T01:15:00Z"));
        // The range is half open and an invalid schedule or range gives nothing.
        let edge = schedule("daily", "00:00", 0, 1).occurrences(from, to, &utc);
        assert_eq!(edge.first(), Some(&from));
        assert!(!edge.contains(&to));
        assert!(schedule("daily", "25:00", 0, 1)
            .occurrences(from, to, &utc)
            .is_empty());
        assert!(schedule("daily", "09:00", 0, 1)
            .occurrences(to, from, &utc)
            .is_empty());
    }

    #[test]
    fn runs_follow_the_wall_clock_across_daylight_saving() {
        let madrid = chrono_tz::Europe::Madrid;
        // Spain falls back on 25 October 2026: 09:00 is 07:00 UTC before, 08:00 UTC after.
        let (from, to) = (ms("2026-10-24T00:00:00Z"), ms("2026-10-27T00:00:00Z"));
        let runs = schedule("daily", "09:00", 0, 1).occurrences(from, to, &madrid);
        assert_eq!(
            runs,
            [
                ms("2026-10-24T07:00:00Z"),
                ms("2026-10-25T08:00:00Z"),
                ms("2026-10-26T08:00:00Z")
            ]
        );
        // On the spring jump 02:30 does not exist, so that day has no run.
        let (from, to) = (ms("2026-03-28T00:00:00Z"), ms("2026-03-31T00:00:00Z"));
        let runs = schedule("daily", "02:30", 0, 1).occurrences(from, to, &madrid);
        assert_eq!(runs.len(), 2);
    }

    #[test]
    fn enabled_habits_and_wakes_become_calendar_occurrences() {
        let utc = chrono::Utc;
        let (from, to) = (ms("2026-11-30T00:00:00Z"), ms("2026-12-01T00:00:00Z"));
        let habit = |name: &str, kind: &str, time: &str| {
            let mut habit = Habit::new(
                name.into(),
                "Do it".into(),
                schedule(kind, time, 0, 1),
                from as u64,
            )
            .unwrap();
            habit.id = name.into();
            habit
        };
        let mut off = habit("Off", "daily", "10:00");
        off.enabled = false;
        let mut wake = habit("Wake", "daily", "23:00");
        wake.once = true;
        wake.next_run_at = ms("2026-11-30T12:00:00Z") as u64;
        let mut late_wake = habit("Late", "daily", "23:00");
        late_wake.once = true;
        late_wake.next_run_at = to as u64;
        let all = [habit("Digest", "daily", "09:00"), off, wake, late_wake];
        let found = occurrences(&all, from, to, &utc);
        let names: Vec<(&str, i64)> = found.iter().map(|o| (o.name.as_str(), o.at)).collect();
        assert_eq!(
            names,
            [
                ("Digest", ms("2026-11-30T09:00:00Z")),
                ("Wake", ms("2026-11-30T12:00:00Z"))
            ]
        );
    }
}
