//! Quick add: one line of text becomes a task.
//!
//! `Fix login tomorrow 3pm 45m #auth !high @Ivy https://…` reads as the title
//! "Fix login", due tomorrow at 15:00, 45 minutes long, tagged `auth`, High
//! priority, owned by the Captain named Ivy, with the link kept in the notes.
//!
//! What it understands, in English and basic Spanish:
//! - Days: `today`/`hoy`, `tomorrow`/`mañana`, weekday names (`fri`,
//!   `friday`, `viernes`), `next monday`/`próximo lunes`, ISO dates
//!   (`2026-12-03`), `in 2 days`/`in 1 week`/`en 3 días`.
//!   A weekday is the next one on or after today; `next <day>` is the next
//!   one after today.
//! - Times: `3pm`, `3:30pm`, `3 pm`, `15:00`, `at 15`, `a las 15`.
//!   A time with no day is today, or tomorrow once that time has passed.
//! - Length: `45m`, `90min`, `1h`, `1h30m`, `1h30`, `1.5h`.
//! - Priority: `!1` (urgent) to `!4` (low), or `!low`, `!med`, `!high`,
//!   `!urgent` (also `!baja`, `!media`, `!alta`, `!urgente`).
//! - `#tag`, `+project`, `@Captain` (matched case-insensitively against the
//!   names given; an unknown `@name` stays in the title), and links.
//!
//! The parser is pure: it takes `now` so every rule is testable.
use super::{Due, Priority};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    /// Links found in the text, one per line.
    pub notes: String,
    pub due: Option<Due>,
    pub length_minutes: Option<u32>,
    pub tags: Vec<String>,
    pub project: Option<String>,
    pub priority: Priority,
    /// The matched Captain's id.
    pub owner: Option<String>,
}

/// One recognized piece of the text, for the chips shown while typing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chip {
    Due(Due),
    Length(u32),
    Tag(String),
    Project(String),
    Priority(Priority),
    /// The Captain's id and name.
    Owner(String, String),
    Link(String),
}

impl Chip {
    pub fn label(&self, today: NaiveDate) -> String {
        match self {
            Self::Due(due) => due.label(today),
            Self::Length(minutes) => super::length_label(*minutes),
            Self::Tag(tag) => format!("#{tag}"),
            Self::Project(project) => format!("+{project}"),
            Self::Priority(priority) => priority.label().to_string(),
            Self::Owner(_, name) => name.clone(),
            Self::Link(link) => link.clone(),
        }
    }
}

impl Draft {
    /// What was recognized, in a stable order.
    pub fn chips(&self) -> Vec<Chip> {
        let mut chips = Vec::new();
        if let Some(due) = self.due {
            chips.push(Chip::Due(due));
        }
        if let Some(minutes) = self.length_minutes {
            chips.push(Chip::Length(minutes));
        }
        if self.priority != Priority::None {
            chips.push(Chip::Priority(self.priority));
        }
        chips.extend(self.tags.iter().cloned().map(Chip::Tag));
        if let Some(project) = &self.project {
            chips.push(Chip::Project(project.clone()));
        }
        chips.extend(self.notes.lines().map(|l| Chip::Link(l.to_string())));
        chips
    }

    /// The owner chip needs the Captain's name, which only the caller knows.
    pub fn owner_chip(&self, captains: &[(String, String)]) -> Option<Chip> {
        let id = self.owner.as_ref()?;
        captains
            .iter()
            .find(|(cid, _)| cid == id)
            .map(|(id, name)| Chip::Owner(id.clone(), name.clone()))
    }
}

/// Reads `text` as a task. `captains` are `(id, name)` pairs for `@name`.
pub fn parse(text: &str, now: NaiveDateTime, captains: &[(String, String)]) -> Draft {
    let words: Vec<&str> = text.split_whitespace().collect();
    let today = now.date();
    let mut draft = Draft::default();
    let mut title: Vec<&str> = Vec::new();
    let mut links: Vec<String> = Vec::new();
    let mut date: Option<NaiveDate> = None;
    let mut time: Option<NaiveTime> = None;
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        let lower = word.to_lowercase();
        let next = words.get(i + 1).map(|w| w.to_lowercase());
        let after = words.get(i + 2).map(|w| w.to_lowercase());

        // Links first: they may hold '#', '@' or digits.
        if lower.starts_with("http://") || lower.starts_with("https://") {
            links.push(word.to_string());
            i += 1;
            continue;
        }
        if let Some(tag) = word.strip_prefix('#').filter(|t| is_name(t)) {
            let tag = tag.to_lowercase();
            if !draft.tags.contains(&tag) {
                draft.tags.push(tag);
            }
            i += 1;
            continue;
        }
        if let Some(project) = word.strip_prefix('+').filter(|t| is_name(t)) {
            draft.project = Some(project.to_string());
            i += 1;
            continue;
        }
        if let Some(level) = lower.strip_prefix('!').and_then(priority) {
            draft.priority = level;
            i += 1;
            continue;
        }
        if let Some(name) = word.strip_prefix('@') {
            // Two words first, for a Captain called "Dr Who".
            let pair = words
                .get(i + 1)
                .and_then(|second| captain(&format!("{name} {second}"), captains));
            if let Some(id) = pair {
                draft.owner = Some(id);
                i += 2;
                continue;
            }
            if let Some(id) = captain(name, captains) {
                draft.owner = Some(id);
                i += 1;
                continue;
            }
        }
        if date.is_none() {
            // "next monday", "próximo lunes"
            let next_day = next.as_deref().and_then(weekday).filter(|_| {
                matches!(
                    lower.as_str(),
                    "next" | "próximo" | "proximo" | "próxima" | "proxima"
                )
            });
            if let Some(day) = next_day {
                date = Some(weekday_after(today, day, true));
                drop_connector(&mut title);
                i += 2;
                continue;
            }
            // "in 2 days", "en 3 días", "in 1 week"
            let offset = matches!(lower.as_str(), "in" | "en")
                .then(|| {
                    let count = next.as_deref()?.parse::<i64>().ok()?;
                    let unit = after.as_deref().and_then(day_unit)?;
                    (0..=3650).contains(&count).then_some(count * unit)
                })
                .flatten();
            if let Some(days) = offset {
                date = Some(today + Duration::days(days));
                i += 3;
                continue;
            }
            if let Some(day) = relative_day(&lower, today) {
                date = Some(day);
                drop_connector(&mut title);
                i += 1;
                continue;
            }
            if let Some(day) = weekday(&lower) {
                date = Some(weekday_after(today, day, false));
                drop_connector(&mut title);
                i += 1;
                continue;
            }
            if let Ok(day) = NaiveDate::parse_from_str(word, "%Y-%m-%d") {
                date = Some(day);
                drop_connector(&mut title);
                i += 1;
                continue;
            }
        }
        if time.is_none() {
            // "a las 15", "a las 3pm"
            let las = after
                .as_deref()
                .and_then(|w| clock(w, true))
                .filter(|_| lower == "a" && next.as_deref() == Some("las"));
            if let Some(t) = las {
                time = Some(t);
                i += 3;
                continue;
            }
            // "at 3", "at 15:00": a bare hour is enough after "at".
            let at = matches!(lower.as_str(), "at" | "@")
                .then(|| time_at(&words[i + 1..], true))
                .flatten();
            if let Some((t, used)) = at {
                time = Some(t);
                i += 1 + used;
                continue;
            }
            if let Some((t, used)) = time_at(&words[i..], false) {
                time = Some(t);
                drop_connector(&mut title);
                i += used;
                continue;
            }
        }
        let minutes = draft
            .length_minutes
            .is_none()
            .then(|| length(&lower))
            .flatten();
        if let Some(minutes) = minutes {
            draft.length_minutes = Some(minutes);
            if matches!(
                title.last().map(|w| w.to_lowercase()).as_deref(),
                Some("for" | "durante")
            ) {
                title.pop();
            }
            i += 1;
            continue;
        }
        title.push(word);
        i += 1;
    }

    draft.due = match (date, time) {
        (Some(date), time) => Some(Due { date, time }),
        (None, Some(time)) => Some(Due::at(
            if time > now.time() {
                today
            } else {
                today + Duration::days(1)
            },
            time,
        )),
        (None, None) => None,
    };
    draft.title = title.join(" ");
    draft.notes = links.join("\n");
    draft
}

/// A tag, project or name: letters, digits, `-`, `_`, `/`, `.`.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.chars().next().is_some_and(char::is_alphanumeric)
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '.'))
}

fn priority(level: &str) -> Option<Priority> {
    Some(match level {
        "1" | "urgent" | "urgente" => Priority::Urgent,
        "2" | "high" | "hi" | "alta" => Priority::High,
        "3" | "med" | "medium" | "media" => Priority::Medium,
        "4" | "low" | "lo" | "baja" => Priority::Low,
        _ => return None,
    })
}

fn captain(name: &str, captains: &[(String, String)]) -> Option<String> {
    let name = name.trim_end_matches([',', '.', ':', ';']);
    captains
        .iter()
        .find(|(_, candidate)| candidate.trim().eq_ignore_ascii_case(name))
        .map(|(id, _)| id.clone())
}

/// A connector left dangling once its date or time is taken: "due",
/// "on", "by", "el", "para".
fn drop_connector(title: &mut Vec<&str>) {
    if matches!(
        title.last().map(|w| w.to_lowercase()).as_deref(),
        Some("on" | "by" | "due" | "el" | "para" | "at")
    ) {
        title.pop();
    }
}

fn relative_day(word: &str, today: NaiveDate) -> Option<NaiveDate> {
    Some(match word {
        "today" | "hoy" => today,
        "tomorrow" | "tmr" | "tmrw" | "mañana" | "manana" => today + Duration::days(1),
        "pasado-mañana" | "pasado-manana" => today + Duration::days(2),
        _ => return None,
    })
}

fn weekday(word: &str) -> Option<Weekday> {
    Some(match word {
        // Short forms that are also common words ("sun", "sat", "mar")
        // are left out, so "Fix sun icon" keeps its title.
        "mon" | "monday" | "lunes" => Weekday::Mon,
        "tue" | "tues" | "tuesday" | "martes" => Weekday::Tue,
        "wednesday" | "miércoles" | "miercoles" => Weekday::Wed,
        "thu" | "thur" | "thurs" | "thursday" | "jueves" => Weekday::Thu,
        "fri" | "friday" | "viernes" => Weekday::Fri,
        "saturday" | "sábado" | "sabado" => Weekday::Sat,
        "sunday" | "domingo" => Weekday::Sun,
        _ => return None,
    })
}

/// The next `day` on or after `today`, or strictly after it.
fn weekday_after(today: NaiveDate, day: Weekday, strictly: bool) -> NaiveDate {
    let mut ahead = (i64::from(day.num_days_from_monday())
        - i64::from(today.weekday().num_days_from_monday()))
    .rem_euclid(7);
    if strictly && ahead == 0 {
        ahead = 7;
    }
    today + Duration::days(ahead)
}

fn day_unit(word: &str) -> Option<i64> {
    Some(match word {
        "day" | "days" | "d" | "día" | "días" | "dia" | "dias" => 1,
        "week" | "weeks" | "w" | "semana" | "semanas" => 7,
        _ => return None,
    })
}

/// A time at the start of `words`, and how many words it used: `3pm`,
/// `3:30pm`, `15:00`, `3 pm`. A bare hour (`15`) counts only when `bare`.
fn time_at(words: &[&str], bare: bool) -> Option<(NaiveTime, usize)> {
    let first = words.first()?.to_lowercase();
    let suffix = words
        .get(1)
        .map(|w| w.to_lowercase())
        .filter(|s| matches!(s.as_str(), "am" | "pm" | "a.m." | "p.m."))
        .filter(|_| first.chars().all(|c| c.is_ascii_digit() || c == ':'));
    if let Some(suffix) = suffix {
        return clock(&format!("{first}{}", suffix.replace('.', "")), false).map(|t| (t, 2));
    }
    clock(&first, bare).map(|t| (t, 1))
}

/// `3pm`, `3:30am`, `15:00`, and a bare `15` when `bare`.
fn clock(word: &str, bare: bool) -> Option<NaiveTime> {
    let word = word.trim_end_matches([',', '.']);
    let (body, meridiem) = if let Some(body) = word.strip_suffix("am") {
        (body, Some(false))
    } else if let Some(body) = word.strip_suffix("pm") {
        (body, Some(true))
    } else {
        (word, None)
    };
    let (hour, minute) = match body.split_once(':') {
        Some((h, m)) if m.len() == 2 => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        Some(_) => return None,
        None if meridiem.is_some() || bare => (body.parse::<u32>().ok()?, 0),
        None => return None,
    };
    if body.is_empty() || !body.starts_with(|c: char| c.is_ascii_digit()) || minute > 59 {
        return None;
    }
    let hour = match meridiem {
        Some(pm) if (1..=12).contains(&hour) => (hour % 12) + if pm { 12 } else { 0 },
        Some(_) => return None,
        None if hour <= 23 => hour,
        None => return None,
    };
    NaiveTime::from_hms_opt(hour, minute, 0)
}

/// `45m`, `45min`, `90mins`, `1h`, `2hr`, `1h30m`, `1h30`, `1.5h`.
fn length(word: &str) -> Option<u32> {
    let word = word.trim_end_matches([',', '.']);
    let minutes = |text: &str| -> Option<u32> {
        ["mins", "min", "m"]
            .iter()
            .find_map(|suffix| text.strip_suffix(suffix))
            .and_then(|n| n.parse::<u32>().ok())
    };
    let total = if let Some((hours, rest)) = word.split_once('h') {
        let hours: f32 = hours.parse().ok()?;
        if !hours.is_finite() || hours < 0. {
            return None;
        }
        let rest = rest
            .strip_prefix("rs")
            .or_else(|| rest.strip_prefix("r"))
            .unwrap_or(rest);
        let extra = if rest.is_empty() {
            0
        } else if hours.fract() == 0. {
            minutes(rest).or_else(|| rest.parse::<u32>().ok().filter(|m| *m < 60))?
        } else {
            return None;
        };
        (hours * 60.).round() as u32 + extra
    } else {
        minutes(word)?
    };
    (1..=super::MAX_LENGTH_MINUTES)
        .contains(&total)
        .then_some(total)
}
