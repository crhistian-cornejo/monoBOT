//! How a day's time grid places what happens in it: events that overlap share the day's
//! width in columns, and the layers drawn beside the events (planned blocks).

/// Something with a place in a day's time grid, in milliseconds since the epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timed {
    pub start: i64,
    pub end: i64,
    /// A whole-day event sits above the grid, never in it.
    pub all_day: bool,
}

/// Where each event of one day goes: `Some((column, columns))`, its column counted from the
/// left and how many columns its group shares, or `None` for a whole-day event. Events that
/// overlap, directly or through others (A over B, B over C), form one group and share its
/// column count; each takes the leftmost column that is free when it starts. Touching
/// events (one ends as the next starts) do not overlap. The result is in the input's order.
pub fn layout_together(events: &[Timed]) -> Vec<Option<(usize, usize)>> {
    let mut placed = vec![None; events.len()];
    let mut order: Vec<usize> = (0..events.len()).filter(|&i| !events[i].all_day).collect();
    // Earliest first; of two that start together, the longer stays left.
    order.sort_by_key(|&i| (events[i].start, std::cmp::Reverse(events[i].end)));
    // A moment-long event still takes room, so it gets a millisecond.
    let end = |i: usize| events[i].end.max(events[i].start + 1);

    let mut columns: Vec<i64> = Vec::new();
    let mut group: Vec<(usize, usize)> = Vec::new();
    let mut group_end = i64::MIN;
    let mut close = |group: &mut Vec<(usize, usize)>, count: usize| {
        for (i, column) in group.drain(..) {
            placed[i] = Some((column, count));
        }
    };
    for i in order {
        let start = events[i].start;
        if !group.is_empty() && start >= group_end {
            close(&mut group, columns.len());
            columns.clear();
        }
        let column = match columns.iter().position(|&busy| busy <= start) {
            Some(free) => {
                columns[free] = end(i);
                free
            }
            None => {
                columns.push(end(i));
                columns.len() - 1
            }
        };
        group.push((i, column));
        group_end = if group.len() == 1 {
            end(i)
        } else {
            group_end.max(end(i))
        };
    }
    close(&mut group, columns.len());
    placed
}

/// A block of time planned for some work, drawn in the time grid as its own layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedBlock {
    pub id: String,
    pub title: String,
    /// Milliseconds since the epoch.
    pub start: i64,
    pub end: i64,
    /// Where it was planned ("task").
    pub source: String,
}

/// The blocks planned between `from` and `to` (milliseconds since the epoch), earliest first:
/// the tasks with a due time and a length (`crate::tasks`), in the local time zone. Reads the
/// tasks file, so call it off the UI thread; a missing or unreadable file plans nothing.
pub fn planned_blocks(data_dir: &std::path::Path, from: i64, to: i64) -> Vec<PlannedBlock> {
    let tasks = crate::tasks::load(&crate::tasks::path(data_dir)).unwrap_or_default();
    blocks_in_range(&tasks, from, to, &chrono::Local)
}

/// The tasks' planned blocks that overlap `[from, to)`, placed in `zone`.
fn blocks_in_range<Z: chrono::TimeZone>(
    tasks: &[crate::tasks::Task],
    from: i64,
    to: i64,
    zone: &Z,
) -> Vec<PlannedBlock> {
    let day = |ms: i64| {
        zone.timestamp_millis_opt(ms)
            .earliest()
            .map(|t| t.naive_local().date())
    };
    let (Some(first), Some(last)) = (day(from), day(to)) else {
        return Vec::new();
    };
    // A block that starts the day before can run past midnight into the range.
    let first = first.pred_opt().unwrap_or(first);
    let last = last.succ_opt().unwrap_or(last);
    let millis = |t: chrono::NaiveDateTime| {
        zone.from_local_datetime(&t)
            .earliest()
            .map(|t| t.timestamp_millis())
    };
    crate::tasks::planned_blocks(tasks, first, last)
        .into_iter()
        .filter_map(|block| {
            let start = millis(block.start)?;
            let end = millis(block.end)?;
            (start < to && end > from).then(|| PlannedBlock {
                id: block.id,
                title: block.title,
                start,
                end,
                source: "task".into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3_600_000;

    fn at(start: f64, end: f64) -> Timed {
        Timed {
            start: (start * H as f64) as i64,
            end: (end * H as f64) as i64,
            all_day: false,
        }
    }

    #[test]
    fn apart_events_each_take_the_whole_width() {
        let placed = layout_together(&[at(9., 10.), at(10., 11.), at(13., 14.)]);
        assert_eq!(placed, [Some((0, 1)), Some((0, 1)), Some((0, 1))]);
    }

    #[test]
    fn a_chain_of_overlaps_is_one_group_and_reuses_free_columns() {
        // A 9–11 overlaps B 10–12, B overlaps C 11:30–13, but A and C never meet:
        // C takes A's column back, and the three share two columns.
        let placed = layout_together(&[at(9., 11.), at(10., 12.), at(11.5, 13.)]);
        assert_eq!(placed, [Some((0, 2)), Some((1, 2)), Some((0, 2))]);
        // A later event apart from the chain starts a group of its own.
        let placed = layout_together(&[at(9., 11.), at(10., 12.), at(14., 15.)]);
        assert_eq!(placed[2], Some((0, 1)));
    }

    #[test]
    fn nested_events_sit_side_by_side_in_input_order() {
        // A long event holding two short ones, given out of order.
        let placed = layout_together(&[at(10., 10.5), at(9., 12.), at(10.25, 11.)]);
        assert_eq!(
            placed[1],
            Some((0, 3)),
            "the long one starts first, at left"
        );
        assert_eq!(placed[0], Some((1, 3)));
        assert_eq!(placed[2], Some((2, 3)));
        // Same start: the longer stays left.
        let placed = layout_together(&[at(9., 9.5), at(9., 11.)]);
        assert_eq!(placed, [Some((1, 2)), Some((0, 2))]);
    }

    #[test]
    fn whole_day_events_stay_out_of_the_grid() {
        let mut day = at(0., 24.);
        day.all_day = true;
        let placed = layout_together(&[day, at(9., 10.), at(9.5, 10.5)]);
        assert_eq!(placed, [None, Some((0, 2)), Some((1, 2))]);
        assert!(layout_together(&[]).is_empty());
    }

    #[test]
    fn moment_long_events_still_take_a_column() {
        let placed = layout_together(&[at(9., 9.), at(9., 9.)]);
        assert_eq!(placed, [Some((0, 2)), Some((1, 2))]);
    }

    #[test]
    fn a_missing_tasks_file_plans_nothing() {
        assert!(planned_blocks(std::path::Path::new("/nowhere"), 0, H).is_empty());
    }

    #[test]
    fn tasks_with_a_time_and_length_become_blocks_that_overlap_the_range() {
        use crate::tasks::{Due, Task};
        use chrono::{NaiveDate, NaiveTime, Utc};
        let task = |id: &str, day: u32, hour: u32, minutes: Option<u32>| {
            let mut task: Task = serde_json::from_value(serde_json::json!({
                "id": id, "title": id, "createdAt": 0, "updatedAt": 0
            }))
            .unwrap();
            task.due = Some(Due {
                date: NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
                time: NaiveTime::from_hms_opt(hour, 0, 0),
            });
            task.length_minutes = minutes;
            task
        };
        let tasks = vec![
            task("morning", 1, 9, Some(60)),
            task("unsized", 1, 10, None),
            task("overnight", 1, 23, Some(120)),
            task("later", 3, 9, Some(30)),
        ];
        let ms = |day: u32, hour: u32| {
            NaiveDate::from_ymd_opt(2026, 12, day)
                .unwrap()
                .and_hms_opt(hour, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        let blocks = blocks_in_range(&tasks, ms(1, 0), ms(2, 0), &Utc);
        let ids: Vec<&str> = blocks.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["morning", "overnight"]);
        assert_eq!(blocks[0].start, ms(1, 9));
        assert_eq!(blocks[0].end, ms(1, 10));
        assert_eq!(blocks[0].source, "task");
        // The next day still sees the overnight block that started the day before.
        let next: Vec<String> = blocks_in_range(&tasks, ms(2, 0), ms(3, 0), &Utc)
            .into_iter()
            .map(|b| b.id)
            .collect();
        assert_eq!(next, ["overnight"]);
        assert!(blocks_in_range(&tasks, ms(5, 0), ms(6, 0), &Utc).is_empty());
    }
}
