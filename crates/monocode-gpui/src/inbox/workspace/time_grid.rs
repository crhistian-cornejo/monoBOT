//! The Agenda's day and week as a time grid: a column per day, an hour per row, each event
//! placed by its start and end (`model::layout_together` shares the width of overlapping
//! ones), whole-day events above the grid, the line for now, and two layers drawn apart from
//! the events: the Captains' habits (toggled in the bar) and planned work.
use super::view::hint;
use super::*;
use gpui::{Div, FontWeight, Role, SharedString, Stateful, div, point, prelude::*, px, relative};
use monocode_core::inbox::workspace::{Timed, layout_together};

/// The height of an hour.
pub(super) const HOUR: f32 = 44.;
/// The hours' labels at the left.
const GUTTER: f32 = 48.;
/// How much of the day the grid shows before it scrolls.
const VISIBLE: f32 = 12. * HOUR;
/// The hour the grid opens at.
const OPEN_AT: f32 = 8.;
/// The shortest an event is drawn, so its title still reads.
const SHORTEST: f32 = 20.;

/// Something drawn in a day's column, from its start to its end on this computer's clock.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Block {
    /// An event, by its index in the shown events.
    Event(usize),
    /// Planned work, by its index in `planned`.
    Planned(usize),
}

/// A block's part of `day`: its start and end in minutes since that day's midnight.
pub(super) fn minutes_in(
    day: NaiveDate,
    start: NaiveDateTime,
    end: NaiveDateTime,
) -> Option<(f32, f32)> {
    let midnight = day.and_hms_opt(0, 0, 0)?;
    let from = (start - midnight).num_minutes().max(0);
    let to = (end - midnight).num_minutes().min(24 * 60);
    // An event that lasts no time still shows where it is.
    let to = if end == start { from + 1 } else { to };
    (from < to && from < 24 * 60).then_some((from as f32, to as f32))
}

/// Where each block of a day goes: its minutes and its (column, columns).
pub(super) fn place(blocks: &[(Block, f32, f32)]) -> Vec<(Block, f32, f32, usize, usize)> {
    let timed: Vec<Timed> = blocks
        .iter()
        .map(|(_, start, end)| Timed {
            start: *start as i64,
            end: *end as i64,
            all_day: false,
        })
        .collect();
    blocks
        .iter()
        .zip(layout_together(&timed))
        .filter_map(|((block, start, end), place)| {
            let (column, columns) = place?;
            Some((block.clone(), *start, *end, column, columns))
        })
        .collect()
}

/// A local time as a wall time on this computer's clock.
fn local(ms: i64) -> Option<NaiveDateTime> {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.naive_local())
}

impl Workspace {
    /// The grid's days with their names, today marked; a click lists that day.
    fn grid_header(&self, days: &[NaiveDate], cx: &mut Context<Self>) -> Div {
        let today = Local::now().date_naive();
        div()
            .flex()
            .child(div().w(px(GUTTER)).flex_shrink_0())
            .children(days.iter().map(|&day| {
                let chosen = day == self.selected;
                div()
                    .id(SharedString::from(format!("agenda-day-{day}")))
                    .debug_selector(move || format!("agenda-day-{day}"))
                    .role(Role::Button)
                    .aria_label(day.format("%A %-d %B").to_string())
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .py(px(4.))
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if chosen { accent_color() } else { content(0.) })
                    .hover(|s| s.bg(content(0.04)))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(content(0.5))
                            .child(day.format("%a").to_string()),
                    )
                    .child(
                        div()
                            .px(px(5.))
                            .rounded_full()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .when(day == today, |d| {
                                d.bg(accent_color()).text_color(gpui::white())
                            })
                            .when(day != today, |d| d.text_color(content(0.8)))
                            .child(day.format("%-d").to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.select_day(day, cx)))
            }))
    }

    /// Whole-day events above the grid, when the span has any.
    fn all_day_row(&self, days: &[NaiveDate], entries: &[Entry]) -> Option<Stateful<Div>> {
        let of_day = |day: NaiveDate| -> Vec<&Entry> {
            entries
                .iter()
                .filter(|entry| match (entry.start, entry.end) {
                    // A whole day's end is the next day's start.
                    (Some(Moment::AllDay(start)), Some(Moment::AllDay(end))) => {
                        start <= day && (day < end || start == end && day == start)
                    }
                    (Some(Moment::AllDay(start)), _) => start == day,
                    _ => false,
                })
                .collect()
        };
        if days.iter().all(|&day| of_day(day).is_empty()) {
            return None;
        }
        Some(
            div()
                .id("agenda-all-day")
                .debug_selector(|| "agenda-all-day".into())
                .flex()
                .border_b_1()
                .border_color(content(0.08))
                .child(
                    div()
                        .w(px(GUTTER))
                        .flex_shrink_0()
                        .pt(px(3.))
                        .text_size(px(10.))
                        .text_color(content(0.4))
                        .child("All day"),
                )
                .children(days.iter().map(|&day| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .p(px(2.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(of_day(day).into_iter().map(|entry| {
                            div()
                                .px(px(6.))
                                .rounded(px(3.))
                                .bg(content(0.08))
                                .text_size(px(11.))
                                .line_height(px(18.))
                                .text_color(content(0.9))
                                .truncate()
                                .child(entry.event.title.clone())
                        }))
                })),
        )
    }

    /// One event or planned block, at its place in its day's column.
    fn grid_block(
        &self,
        entries: &[Entry],
        (block, start, end, column, columns): (Block, f32, f32, usize, usize),
        day: NaiveDate,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let top = start / 60. * HOUR;
        let height = ((end - start) / 60. * HOUR).max(SHORTEST);
        let width = 1. / columns as f32;
        let (id, title, when, planned, followed) = match &block {
            Block::Event(i) => {
                let entry = &entries[*i];
                (
                    format!("agenda-block-{}", entry.event.id),
                    entry.event.title.clone(),
                    when_label(entry),
                    false,
                    entry.event.source == "feed",
                )
            }
            Block::Planned(i) => {
                let block = &self.planned[*i];
                let when = local(block.start)
                    .zip(local(block.end))
                    .map(|(a, b)| format!("{} \u{2013} {}", a.format("%H:%M"), b.format("%H:%M")))
                    .unwrap_or_default();
                (
                    format!("agenda-planned-{}", block.id),
                    block.title.clone(),
                    when,
                    true,
                    false,
                )
            }
        };
        let tall = height >= 34.;
        div()
            .id(SharedString::from(format!("{id}-{day}")))
            .role(Role::Button)
            .aria_label(format!("{title}, {when}"))
            .absolute()
            .top(px(top))
            .h(px(height - 1.))
            .left(relative(column as f32 * width))
            .w(relative(width))
            .pr(px(2.))
            .child(
                div()
                    .size_full()
                    .overflow_hidden()
                    .px(px(5.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .border_l_2()
                    .when(planned, |d| {
                        d.bg(draft_bubble_fill())
                            .border_1()
                            .border_dashed()
                            .border_color(draft_bubble_edge())
                    })
                    .when(!planned, |d| {
                        d.bg(if followed {
                            content(0.08)
                        } else {
                            accent_color().opacity(0.16)
                        })
                        .border_color(if followed {
                            content(0.4)
                        } else {
                            accent_color()
                        })
                    })
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(content(0.95))
                            .child(title),
                    )
                    .when(tall, |d| {
                        d.child(div().truncate().text_color(content(0.55)).child(when))
                    }),
            )
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.select_day(day, cx)))
    }

    /// A habit's run: a hairline across the column with the habit's name, apart from events.
    fn habit_mark(mark: &HabitMark, index: usize) -> Div {
        let minutes = mark.at.time().num_seconds_from_midnight() as f32 / 60.;
        div()
            .absolute()
            .top(px(minutes / 60. * HOUR - 8.))
            .left_0()
            .right_0()
            .h(px(16.))
            .flex()
            .items_center()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .bg(accent_color().opacity(0.5)),
            )
            .child(
                div()
                    .id(SharedString::from(format!("agenda-habit-{index}")))
                    .relative()
                    .ml(px(2.))
                    .max_w(relative(0.9))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .px(px(5.))
                    .rounded_full()
                    .bg(background_base())
                    .border_1()
                    .border_color(accent_color().opacity(0.5))
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .text_color(content(0.75))
                    .child(icon("clock", 10.).text_color(accent_color()))
                    .child(
                        div()
                            .truncate()
                            .child(format!("{} \u{b7} {}", mark.name, mark.mono)),
                    )
                    .tooltip(crate::theme::chrome_tip(
                        format!(
                            "{} \u{b7} {} \u{b7} {}",
                            mark.at.format("%H:%M"),
                            mark.name,
                            mark.mono
                        ),
                        None,
                    )),
            )
    }

    /// The day or week as a time grid that scrolls on its own and opens near 8:00.
    pub(super) fn time_grid(&self, cx: &mut Context<Self>) -> Div {
        let days = grid_days(self.span, self.anchor);
        let entries: Vec<Entry> = self.events.iter().map(entry_for).collect();
        let now = Local::now().naive_local();
        if self.grid_scrolled.get() != Some((self.span, self.anchor)) {
            self.grid_scrolled.set(Some((self.span, self.anchor)));
            self.grid_scroll
                .set_offset(point(px(0.), px(-OPEN_AT * HOUR)));
        }
        let hours = div()
            .relative()
            .w(px(GUTTER))
            .flex_shrink_0()
            .children((1..24).map(|hour| {
                div()
                    .absolute()
                    .top(px(hour as f32 * HOUR - 7.))
                    .right(px(8.))
                    .text_size(px(10.))
                    .text_color(content(0.4))
                    .child(format!("{hour:02}:00"))
            }));
        let header = self.grid_header(&days, cx);
        let columns: Vec<Div> = days
            .iter()
            .map(|&day| {
                let mut blocks: Vec<(Block, f32, f32)> = entries
                    .iter()
                    .enumerate()
                    .filter_map(|(i, entry)| match (entry.start, entry.end) {
                        (Some(Moment::Timed(start)), end) => {
                            let end = match end {
                                Some(Moment::Timed(end)) if end >= start => end,
                                _ => start,
                            };
                            let (a, b) = minutes_in(day, start, end)?;
                            Some((Block::Event(i), a, b))
                        }
                        _ => None,
                    })
                    .collect();
                blocks.extend(self.planned.iter().enumerate().filter_map(|(i, block)| {
                    let (a, b) = minutes_in(day, local(block.start)?, local(block.end)?)?;
                    Some((Block::Planned(i), a, b))
                }));
                let placed = place(&blocks);
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(24. * HOUR))
                    .border_l_1()
                    .border_color(content(0.07))
                    .when(day == self.selected && days.len() > 1, |d| {
                        d.bg(content(0.02))
                    })
                    .children((1..24).map(|hour| {
                        div()
                            .absolute()
                            .top(px(hour as f32 * HOUR))
                            .left_0()
                            .right_0()
                            .h(px(1.))
                            .bg(content(0.06))
                    }))
                    .children(
                        placed
                            .into_iter()
                            .map(|placed| self.grid_block(&entries, placed, day, cx)),
                    )
                    .when(self.show_habits, |d| {
                        d.children(
                            self.habits
                                .iter()
                                .enumerate()
                                .filter(|(_, mark)| mark.at.date() == day)
                                .map(|(i, mark)| Self::habit_mark(mark, i)),
                        )
                    })
                    .when(now.date() == day, |d| {
                        let minutes = now.time().num_seconds_from_midnight() as f32 / 60.;
                        d.child(
                            div()
                                .id("agenda-now")
                                .debug_selector(|| "agenda-now".into())
                                .absolute()
                                .top(px(minutes / 60. * HOUR - 1.))
                                .left_0()
                                .right_0()
                                .h(px(2.))
                                .bg(danger())
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(-4.))
                                        .top(px(-3.))
                                        .size(px(8.))
                                        .rounded_full()
                                        .bg(danger()),
                                ),
                        )
                    })
            })
            .collect();
        let empty = entries.is_empty() && self.planned.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(content(0.08))
                    .child(header)
                    .when_some(self.all_day_row(&days, &entries), |d, row| d.child(row))
                    .child(
                        div()
                            .id("agenda-time-grid")
                            .debug_selector(|| "agenda-time-grid".into())
                            .h(px(VISIBLE))
                            .overflow_y_scroll()
                            .track_scroll(&self.grid_scroll)
                            .child(div().flex().child(hours).children(columns)),
                    ),
            )
            .when(empty && !self.loading, |d| {
                d.child(hint(if self.span == Span::Day {
                    "Nothing on this day."
                } else {
                    "Nothing this week."
                }))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: NaiveDate, h: u32, m: u32) -> NaiveDateTime {
        day.and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn a_block_keeps_only_its_part_of_each_day() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let next = day.succ_opt().unwrap();
        assert_eq!(
            minutes_in(day, at(day, 9, 30), at(day, 10, 15)),
            Some((570., 615.))
        );
        // Across midnight: the evening on the first day, the small hours on the next.
        let (start, end) = (at(day, 23, 0), at(next, 1, 0));
        assert_eq!(minutes_in(day, start, end), Some((1380., 1440.)));
        assert_eq!(minutes_in(next, start, end), Some((0., 60.)));
        assert_eq!(minutes_in(next.succ_opt().unwrap(), start, end), None);
        // A moment still shows.
        assert_eq!(
            minutes_in(day, at(day, 12, 0), at(day, 12, 0)),
            Some((720., 721.))
        );
    }

    #[test]
    fn events_and_planned_work_share_a_day_by_overlap() {
        let placed = place(&[
            (Block::Event(0), 540., 600.),
            (Block::Planned(0), 570., 630.),
            (Block::Event(1), 700., 760.),
        ]);
        assert_eq!(
            placed,
            [
                (Block::Event(0), 540., 600., 0, 2),
                (Block::Planned(0), 570., 630., 1, 2),
                (Block::Event(1), 700., 760., 0, 1),
            ]
        );
    }
}
