//! Now & Next's calendar: the events the Agenda keeps on this computer (the user's own and
//! the calendar they follow), read off the UI thread while that choice is shown.
use chrono::{DateTime, Local, TimeZone};
use monocode_core::{
    inbox::workspace::{CalendarEvent, Service},
    menu_bar::{Agenda, Upcoming},
};
use std::path::Path;

/// Today around `at` on this computer's clock, from the stored events. It never asks the
/// network, so it is cheap to read every half minute; call it off the UI thread.
pub(crate) fn read(data_dir: &Path, at: DateTime<Local>) -> Agenda {
    let (from, to) = today(at);
    let events = Service::new(data_dir)
        .agenda_on_disk(from, to)
        .unwrap_or_default();
    agenda(&events, at)
}

/// The start and end of `at`'s day on this computer's clock, in milliseconds.
fn today(at: DateTime<Local>) -> (i64, i64) {
    let midnight = |day: chrono::NaiveDate| {
        day.and_hms_opt(0, 0, 0)
            .and_then(|time| Local.from_local_datetime(&time).earliest())
            .map(|time| time.timestamp_millis())
    };
    let day = at.date_naive();
    let start = midnight(day).unwrap_or(at.timestamp_millis());
    let end = day
        .succ_opt()
        .and_then(midnight)
        .unwrap_or(start + 86_400_000);
    (start, end)
}

/// The events as Now & Next reads them at `at`.
pub(crate) fn agenda(events: &[CalendarEvent], at: DateTime<Local>) -> Agenda {
    let (_, day_end) = today(at);
    Agenda {
        at: at.timestamp_millis(),
        day_end,
        events: events
            .iter()
            .filter_map(|event| {
                let (start, end) = event.span_millis()?;
                let clock = Local
                    .timestamp_millis_opt(start)
                    .single()?
                    .format("%H:%M")
                    .to_string();
                Some(Upcoming {
                    title: event.title.clone(),
                    start,
                    end,
                    clock,
                    all_day: event.all_day,
                })
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn stored_events_become_now_and_next_on_this_computers_clock() {
        let at = Local::now()
            .with_hour(12)
            .and_then(|t| t.with_minute(0))
            .unwrap();
        let start = at + chrono::Duration::minutes(30);
        let event = CalendarEvent {
            id: "1".into(),
            title: "Review".into(),
            start: start.to_rfc3339(),
            end: (start + chrono::Duration::hours(1)).to_rfc3339(),
            ..Default::default()
        };
        let broken = CalendarEvent {
            start: "soon".into(),
            ..event.clone()
        };
        let agenda = agenda(&[event, broken], at);
        assert_eq!(agenda.events.len(), 1, "an unreadable time is left out");
        assert_eq!(agenda.events[0].clock, start.format("%H:%M").to_string());
        assert!(agenda.day_end > agenda.at);
        let item = monocode_core::menu_bar::item(
            "calendar",
            &monocode_core::menu_bar::Now {
                agenda,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            item.rows,
            [format!("Next {} Review", start.format("%H:%M"))]
        );

        let dir = std::env::temp_dir().join(format!(
            "monobot-now-next-{}",
            monocode_core::mono::new_id()
        ));
        assert!(read(&dir, at).events.is_empty(), "no agenda yet");
    }
}
