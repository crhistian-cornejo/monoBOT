use super::*;
use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

fn tasks_window(
    cx: &mut TestAppContext,
    path: Option<PathBuf>,
) -> (Entity<Tasks>, VisualTestContext) {
    cx.update(input::bind);
    cx.update(|cx| cx.set_reduce_motion(true));
    let window = cx.update(|cx| {
        cx.open_window(Default::default(), |_, cx| {
            cx.new(|cx| {
                let mut tasks = Tasks::new(path, cx);
                // Monday 2026-11-30, 10:00.
                tasks.set_clock(
                    chrono::NaiveDate::from_ymd_opt(2026, 11, 30)
                        .unwrap()
                        .and_hms_opt(10, 0, 0)
                        .unwrap(),
                );
                tasks.set_captains(vec![Captain {
                    id: "mono-ivy".into(),
                    name: "Ivy".into(),
                    face: "cat".into(),
                    color: 0x10b981,
                    crew: true,
                }]);
                tasks
            })
        })
        .unwrap()
    });
    let view = window.root(cx).unwrap();
    let visual = VisualTestContext::from_window(window.into(), cx);
    (view, visual)
}

fn focus_page(view: &Entity<Tasks>, visual: &mut VisualTestContext) {
    visual.update(|window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
}

/// Types into quick add from the page, as a user does: C, then the text.
fn quick_add(view: &Entity<Tasks>, visual: &mut VisualTestContext, text: &str) {
    focus_page(view, visual);
    visual.simulate_keystrokes("c");
    visual.simulate_input(text);
    visual.run_until_parked();
}

#[gpui::test]
fn quick_add_shows_chips_and_adds_the_task(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!(
        "monobot-tasks-test-{}",
        monocode_core::tasks::new_id()
    ));
    let file = monocode_core::tasks::path(&dir);
    let (view, mut visual) = tasks_window(cx, Some(file.clone()));
    visual.run_until_parked();
    quick_add(
        &view,
        &mut visual,
        "Fix login tomorrow 3pm 45m #auth !high @ivy",
    );
    // The chips show what was read before the task exists.
    let first = visual.debug_bounds("task-chip-0");
    assert!(first.is_some(), "a chip for the due date");
    assert!(visual.debug_bounds("task-chip-3").is_some(), "the tag chip");
    let draft = visual.read(|cx| view.read(cx).draft(cx));
    assert_eq!(draft.title, "Fix login");
    assert_eq!(draft.owner.as_deref(), Some("mono-ivy"));

    visual.simulate_keystrokes("enter");
    visual.run_until_parked();
    let (tasks, text) = visual.read(|cx| {
        let view = view.read(cx);
        (view.tasks.clone(), view.quick.read(cx).content.to_string())
    });
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].title, "Fix login");
    assert_eq!(tasks[0].length_minutes, Some(45));
    assert_eq!(tasks[0].owner.as_deref(), Some("mono-ivy"));
    assert_eq!(text, "", "the field clears for the next task");
    assert!(visual.debug_bounds("task-row-0").is_some(), "the new row");
    // Saved to disk off the UI thread.
    let saved = monocode_core::tasks::load(&file).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].title, "Fix login");
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn keys_move_and_toggle_done(cx: &mut TestAppContext) {
    let (view, mut visual) = tasks_window(cx, None);
    visual.run_until_parked();
    quick_add(&view, &mut visual, "First tomorrow");
    visual.simulate_keystrokes("enter");
    visual.simulate_input("Second friday");
    visual.simulate_keystrokes("enter");
    focus_page(&view, &mut visual);
    visual.run_until_parked();
    assert_eq!(visual.read(|cx| view.read(cx).tasks.len()), 2);

    // Back on the list: k selects up, x marks done.
    visual.simulate_keystrokes("k k x");
    visual.run_until_parked();
    let status = |visual: &mut VisualTestContext, title: &str| {
        visual.read(|cx| {
            view.read(cx)
                .tasks
                .iter()
                .find(|t| t.title == title)
                .unwrap()
                .status
        })
    };
    assert_eq!(status(&mut visual, "First"), Status::Done);
    assert_eq!(status(&mut visual, "Second"), Status::Todo);

    // A click on the circle toggles it back.
    let id = visual.read(|cx| {
        view.read(cx)
            .tasks
            .iter()
            .find(|t| t.title == "First")
            .unwrap()
            .id
            .clone()
    });
    let row = visual.debug_bounds("task-row-1").expect("the done row");
    // The check circle sits at the row's left edge.
    visual.simulate_click(
        point(row.origin.x + px(16.), row.center().y),
        Modifiers::default(),
    );
    visual.run_until_parked();
    let back = visual.read(|cx| {
        view.read(cx)
            .tasks
            .iter()
            .find(|t| t.id == id)
            .unwrap()
            .status
    });
    assert_eq!(back, Status::Todo);
}

#[gpui::test]
fn cards_move_between_board_columns(cx: &mut TestAppContext) {
    let (view, mut visual) = tasks_window(cx, None);
    visual.run_until_parked();
    quick_add(&view, &mut visual, "Drag me");
    visual.simulate_keystrokes("enter");
    focus_page(&view, &mut visual);
    visual.run_until_parked();

    let tab = visual
        .debug_bounds("tasks-mode-board")
        .expect("the Board tab");
    visual.simulate_click(tab.center(), Modifiers::default());
    visual.run_until_parked();
    assert_eq!(visual.read(|cx| view.read(cx).mode), Mode::Board);

    let card = visual.debug_bounds("task-card-0").expect("the card");
    let doing = visual
        .debug_bounds("board-column-doing")
        .expect("the Doing column");
    let start = point(card.center().x + px(30.), card.center().y);
    let end = point(doing.center().x, doing.origin.y + px(80.));
    visual.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    visual.simulate_mouse_move(
        point(start.x + px(20.), start.y + px(10.)),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    visual.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    visual.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    visual.run_until_parked();
    let status = visual.read(|cx| view.read(cx).tasks[0].status);
    assert_eq!(status, Status::Doing);
}
