use super::quick_add::{parse, Chip, Draft};
use super::*;

/// Monday 2026-11-30, 10:00.
fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 30)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap()
}
fn day(m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, d).unwrap()
}
fn at(h: u32, m: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(h, m, 0).unwrap()
}
fn captains() -> Vec<(String, String)> {
    vec![
        ("mono-ivy".into(), "Ivy".into()),
        ("mono-rex".into(), "Rex".into()),
    ]
}
fn quick(text: &str) -> Draft {
    parse(text, now(), &captains())
}

#[test]
fn the_example_reads_every_part() {
    let draft = quick("Fix login tomorrow 3pm 45m #auth !high @Ivy https://example.com/issue/1");
    assert_eq!(draft.title, "Fix login");
    assert_eq!(draft.due, Some(Due::at(day(12, 1), at(15, 0))));
    assert_eq!(draft.length_minutes, Some(45));
    assert_eq!(draft.tags, vec!["auth"]);
    assert_eq!(draft.priority, Priority::High);
    assert_eq!(draft.owner.as_deref(), Some("mono-ivy"));
    assert_eq!(draft.notes, "https://example.com/issue/1");
}

#[test]
fn plain_text_is_only_a_title() {
    let draft = quick("Write the release notes");
    assert_eq!(draft.title, "Write the release notes");
    assert_eq!(
        draft,
        Draft {
            title: "Write the release notes".into(),
            ..Draft::default()
        }
    );
    assert!(draft.chips().is_empty());
}

#[test]
fn relative_days() {
    assert_eq!(quick("a today").due, Some(Due::day(day(11, 30))));
    assert_eq!(quick("a tomorrow").due, Some(Due::day(day(12, 1))));
    assert_eq!(quick("a hoy").due, Some(Due::day(day(11, 30))));
    assert_eq!(quick("a mañana").due, Some(Due::day(day(12, 1))));
    assert_eq!(quick("a manana").due, Some(Due::day(day(12, 1))));
    assert_eq!(quick("a in 2 days").due, Some(Due::day(day(12, 2))));
    assert_eq!(quick("a in 1 week").due, Some(Due::day(day(12, 7))));
    assert_eq!(quick("a en 3 días").due, Some(Due::day(day(12, 3))));
    assert_eq!(quick("a in 2 days").title, "a");
}

#[test]
fn weekdays_count_from_today() {
    // Today is a Monday.
    assert_eq!(quick("x monday").due, Some(Due::day(day(11, 30))));
    assert_eq!(quick("x next monday").due, Some(Due::day(day(12, 7))));
    assert_eq!(quick("x friday").due, Some(Due::day(day(12, 4))));
    assert_eq!(quick("x Fri").due, Some(Due::day(day(12, 4))));
    assert_eq!(quick("x next friday").due, Some(Due::day(day(12, 4))));
    assert_eq!(quick("x domingo").due, Some(Due::day(day(12, 6))));
    assert_eq!(quick("x miércoles").due, Some(Due::day(day(12, 2))));
    assert_eq!(quick("x próximo lunes").due, Some(Due::day(day(12, 7))));
    assert_eq!(quick("x sábado").due, Some(Due::day(day(12, 5))));
}

#[test]
fn iso_dates_and_connectors() {
    let draft = quick("Ship it on 2027-01-15");
    assert_eq!(draft.title, "Ship it");
    assert_eq!(
        draft.due,
        Some(Due::day(NaiveDate::from_ymd_opt(2027, 1, 15).unwrap()))
    );
    let draft = quick("Pay rent due friday");
    assert_eq!(draft.title, "Pay rent");
    let draft = quick("Llamar a Ana el viernes a las 15");
    assert_eq!(draft.title, "Llamar a Ana");
    assert_eq!(draft.due, Some(Due::at(day(12, 4), at(15, 0))));
}

#[test]
fn times_in_both_clocks() {
    assert_eq!(
        quick("x tomorrow 3pm").due,
        Some(Due::at(day(12, 1), at(15, 0)))
    );
    assert_eq!(
        quick("x tomorrow 3:30pm").due,
        Some(Due::at(day(12, 1), at(15, 30)))
    );
    assert_eq!(
        quick("x tomorrow 3 pm").due,
        Some(Due::at(day(12, 1), at(15, 0)))
    );
    assert_eq!(
        quick("x tomorrow 12am").due,
        Some(Due::at(day(12, 1), at(0, 0)))
    );
    assert_eq!(
        quick("x tomorrow 12pm").due,
        Some(Due::at(day(12, 1), at(12, 0)))
    );
    assert_eq!(
        quick("x tomorrow 9:05").due,
        Some(Due::at(day(12, 1), at(9, 5)))
    );
    assert_eq!(
        quick("x tomorrow at 15").due,
        Some(Due::at(day(12, 1), at(15, 0)))
    );
    assert_eq!(
        quick("x mañana a las 9").due,
        Some(Due::at(day(12, 1), at(9, 0)))
    );
    assert_eq!(
        quick("x 3pm tomorrow").due,
        Some(Due::at(day(12, 1), at(15, 0)))
    );
    // Out of range stays in the title.
    assert_eq!(quick("x 25:00").due, None);
    assert_eq!(quick("x 13pm").title, "x 13pm");
}

#[test]
fn a_time_alone_is_today_or_tomorrow() {
    // It is 10:00.
    assert_eq!(
        quick("Standup 11:00").due,
        Some(Due::at(day(11, 30), at(11, 0)))
    );
    assert_eq!(
        quick("Standup 9am").due,
        Some(Due::at(day(12, 1), at(9, 0)))
    );
}

#[test]
fn a_bare_number_is_not_a_time() {
    let draft = quick("Read chapter 3");
    assert_eq!(draft.title, "Read chapter 3");
    assert_eq!(draft.due, None);
    // But "at 3" is: three in the morning has passed, so tomorrow.
    assert_eq!(quick("Call at 3").due, Some(Due::at(day(12, 1), at(3, 0))));
    assert_eq!(quick("Call at 3").title, "Call");
}

#[test]
fn lengths() {
    assert_eq!(quick("x 45m").length_minutes, Some(45));
    assert_eq!(quick("x 90min").length_minutes, Some(90));
    assert_eq!(quick("x 1h").length_minutes, Some(60));
    assert_eq!(quick("x 2hr").length_minutes, Some(120));
    assert_eq!(quick("x 1h30m").length_minutes, Some(90));
    assert_eq!(quick("x 1h30").length_minutes, Some(90));
    assert_eq!(quick("x 1.5h").length_minutes, Some(90));
    assert_eq!(quick("Focus for 2h").title, "Focus");
    assert_eq!(quick("x 0m").length_minutes, None);
    assert_eq!(quick("x 48h").length_minutes, None);
    assert_eq!(quick("x 48h").title, "x 48h");
    assert_eq!(quick("high five").title, "high five");
}

#[test]
fn priorities() {
    assert_eq!(quick("x !1").priority, Priority::Urgent);
    assert_eq!(quick("x !2").priority, Priority::High);
    assert_eq!(quick("x !3").priority, Priority::Medium);
    assert_eq!(quick("x !4").priority, Priority::Low);
    assert_eq!(quick("x !low").priority, Priority::Low);
    assert_eq!(quick("x !med").priority, Priority::Medium);
    assert_eq!(quick("x !HIGH").priority, Priority::High);
    assert_eq!(quick("x !urgent").priority, Priority::Urgent);
    assert_eq!(quick("x !alta").priority, Priority::High);
    assert_eq!(quick("x !5").priority, Priority::None);
    assert_eq!(quick("x !5").title, "x !5");
    assert_eq!(quick("Wow!").title, "Wow!");
}

#[test]
fn tags_projects_and_owners() {
    let draft = quick("x #Auth #ui #auth +website @rex");
    assert_eq!(draft.tags, vec!["auth", "ui"]);
    assert_eq!(draft.project.as_deref(), Some("website"));
    assert_eq!(draft.owner.as_deref(), Some("mono-rex"));
    assert_eq!(draft.title, "x");
    // An unknown name and a lone mark stay in the title.
    let draft = quick("Email @bob about # and C++");
    assert_eq!(draft.owner, None);
    assert_eq!(draft.title, "Email @bob about # and C++");
    // A two-word name.
    let two = vec![("m1".to_string(), "Dr Who".to_string())];
    let draft = parse("Plan @dr who tomorrow", now(), &two);
    assert_eq!(draft.owner.as_deref(), Some("m1"));
    assert_eq!(draft.title, "Plan");
}

#[test]
fn links_keep_their_marks() {
    let draft = quick("Review https://github.com/a/b/pull/1#issuecomment-2 and http://x.dev/@me");
    assert_eq!(draft.title, "Review and");
    assert_eq!(
        draft.notes,
        "https://github.com/a/b/pull/1#issuecomment-2\nhttp://x.dev/@me"
    );
    assert!(draft.tags.is_empty());
}

#[test]
fn only_the_first_date_and_time_are_taken() {
    let draft = quick("Move monday meeting to friday");
    assert_eq!(draft.due, Some(Due::day(day(11, 30))));
    assert_eq!(draft.title, "Move meeting to friday");
}

#[test]
fn chips_follow_what_was_read() {
    let draft = quick("Fix login tomorrow 3pm 45m #auth !high +web @Ivy https://e.x");
    let today = now().date();
    let labels: Vec<String> = draft.chips().iter().map(|c| c.label(today)).collect();
    assert_eq!(
        labels,
        vec![
            "Tomorrow 3pm",
            "45m",
            "High",
            "#auth",
            "+web",
            "https://e.x"
        ]
    );
    assert_eq!(
        draft.owner_chip(&captains()),
        Some(Chip::Owner("mono-ivy".into(), "Ivy".into()))
    );
}

#[test]
fn a_draft_becomes_a_task() {
    let task = Task::from_draft(quick("Fix login tomorrow 3pm 45m #auth !high @Ivy"), 1_000);
    assert_eq!(task.title, "Fix login");
    assert_eq!(task.status, Status::Todo);
    assert_eq!(task.owner.as_deref(), Some("mono-ivy"));
    assert_eq!(task.created_at, 1_000);
    assert_eq!(task.id.len(), 32);
}

#[test]
fn toggling_done_and_back() {
    let mut task = Task::from_draft(quick("x"), 1);
    task.toggle_done(2);
    assert_eq!(task.status, Status::Done);
    assert_eq!(task.updated_at, 2);
    task.toggle_done(3);
    assert_eq!(task.status, Status::Todo);
    assert!(!task.set_status(Status::Todo, 4));
    assert_eq!(task.updated_at, 3);
}

#[test]
fn planned_blocks_need_a_time_and_a_length() {
    let mk = |text: &str| Task::from_draft(quick(text), 1);
    let tasks = vec![
        mk("Late tomorrow 4pm 30m"),
        mk("Early tomorrow 9am 1h"),
        mk("No time tomorrow 1h"),
        mk("No length tomorrow 9am"),
        mk("Next week next monday 9am 1h"),
        mk("Overnight tomorrow 11pm 2h"),
    ];
    let blocks = planned_blocks(&tasks, day(12, 1), day(12, 2));
    let titles: Vec<&str> = blocks.iter().map(|b| b.title.as_str()).collect();
    assert_eq!(titles, vec!["Early", "Late", "Overnight"]);
    assert_eq!(blocks[0].start, day(12, 1).and_time(at(9, 0)));
    assert_eq!(blocks[0].end, day(12, 1).and_time(at(10, 0)));
    assert_eq!(blocks[2].end, day(12, 2).and_time(at(1, 0)));
    assert_eq!(planned_blocks(&tasks, day(12, 1), day(12, 8)).len(), 4);
    assert!(planned_blocks(&tasks, day(11, 1), day(11, 30)).is_empty());
}

#[test]
fn sort_puts_dated_work_first() {
    let mk = |text: &str, created: i64| Task::from_draft(quick(text), created);
    let mut tasks = vec![
        mk("Undated low !4", 1),
        mk("Undated urgent !1", 2),
        mk("Weekly friday", 3),
        mk("Soon tomorrow 9am", 4),
        mk("All day tomorrow", 5),
    ];
    sort(&mut tasks);
    let titles: Vec<&str> = tasks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(
        titles,
        vec!["All day", "Soon", "Weekly", "Undated urgent", "Undated low"]
    );
}

#[test]
fn saves_and_loads_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let file = path(dir.path());
    assert_eq!(load(&file).unwrap(), Vec::new(), "no file is no tasks");
    let mut task = Task::from_draft(quick("Fix login tomorrow 3pm 45m #auth !high @Ivy"), 1);
    task.subtasks.push(Subtask {
        id: "s1".into(),
        title: "Repro".into(),
        done: true,
    });
    save(&file, std::slice::from_ref(&task)).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("\"date\": \"2026-12-01\""), "{text}");
    assert!(text.contains("\"time\": \"15:00\""), "{text}");
    assert!(text.contains("\"lengthMinutes\": 45"), "{text}");
    assert_eq!(load(&file).unwrap(), vec![task.clone()]);
    // A newer revision is not undone by an older one finishing late.
    save_revision(&file, &[], 5).unwrap();
    save_revision(&file, std::slice::from_ref(&task), 4).unwrap();
    assert!(load(&file).unwrap().is_empty());
    // Damage is reported, not replaced.
    std::fs::write(&file, "{not json").unwrap();
    assert!(load(&file).is_err());
}

#[test]
fn old_files_without_new_fields_still_load() {
    let dir = tempfile::tempdir().unwrap();
    let file = path(dir.path());
    std::fs::write(
        &file,
        r#"{"tasks":[{"id":"a","title":"Hi","createdAt":1,"updatedAt":1,"due":{"date":"2026-12-01"}}]}"#,
    )
    .unwrap();
    let tasks = load(&file).unwrap();
    assert_eq!(tasks[0].status, Status::Todo);
    assert_eq!(tasks[0].due, Some(Due::day(day(12, 1))));
}

#[test]
fn labels() {
    let today = day(11, 30);
    assert_eq!(Due::day(today).label(today), "Today");
    assert_eq!(
        Due::at(day(12, 1), at(9, 30)).label(today),
        "Tomorrow 9:30am"
    );
    assert_eq!(Due::day(day(12, 4)).label(today), "Fri");
    assert_eq!(Due::day(day(12, 20)).label(today), "Dec 20");
    assert_eq!(
        Due::day(NaiveDate::from_ymd_opt(2027, 2, 1).unwrap()).label(today),
        "Feb 1 2027"
    );
    assert_eq!(length_label(90), "1h 30m");
    assert_eq!(length_label(120), "2h");
    assert_eq!(length_label(5), "5m");
}
