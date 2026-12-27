//! A schedule, for those who do not write cron: a frequency from the list, the time and the days it needs, or a cron of
//! one's own (`src/command/ScheduleField.tsx`).

use rune::{Cursor, El, Shadow, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::state::teams::triggers::{Schedule, cron_of, schedule_of};
use snowkite_core::words::t;

use super::fields::Text;
use super::view::Form;
use super::{edited, kept};
use crate::Snowkite;
use crate::kit::{Opt, digits, ring};
use crate::theme::sizes;

const FREQUENCIES: [&str; 6] = ["hours1", "hours3", "hours6", "daily", "days", "custom"];
/// The days as the week is shown, Monday first: cron's numbers (0 Sunday).
const WEEK: [u8; 7] = [1, 2, 3, 4, 5, 6, 0];
const WEEKDAYS: [u8; 5] = [1, 2, 3, 4, 5];

/// The days and the time shown for a schedule, those proposed when it has none.
fn at_of(schedule: &Schedule) -> (Vec<u8>, u8, u8) {
    match schedule {
        Schedule::Days { days, hour, minute } => (days.clone(), *hour, *minute),
        _ => (WEEKDAYS.to_vec(), 8, 0),
    }
}

fn frequency_of(schedule: &Schedule) -> &'static str {
    match schedule {
        Schedule::Hours { every: 1, .. } => "hours1",
        Schedule::Hours { every: 3, .. } => "hours3",
        Schedule::Hours { .. } => "hours6",
        Schedule::Days { days, .. } if days.len() == 7 => "daily",
        Schedule::Days { .. } => "days",
        Schedule::Custom => "custom",
    }
}

/// The schedule once a frequency of the list was picked: none for a cron of one's own, which starts from the one there.
fn picked(schedule: &Schedule, frequency: &str) -> Option<Schedule> {
    let (days, hour, minute) = at_of(schedule);
    match frequency {
        "custom" => None,
        "daily" => Some(Schedule::Days { days: (0..7).collect(), hour, minute }),
        "days" => Some(Schedule::Days { days: if days.len() == 7 { WEEKDAYS.to_vec() } else { days }, hour, minute }),
        hours => Some(Schedule::Hours { every: hours.trim_start_matches("hours").parse().unwrap_or(1), minute: 0 }),
    }
}

/// With a day more, or less: never no day at all, the last one stays.
fn toggled(schedule: &Schedule, day: u8) -> Option<Schedule> {
    let (mut days, hour, minute) = at_of(schedule);
    if days.contains(&day) {
        days.retain(|each| *each != day);
    } else {
        days.push(day);
    }
    (!days.is_empty()).then_some(Schedule::Days { days, hour, minute })
}

fn set(app: &mut Snowkite, next: impl FnOnce(&Schedule) -> Option<Schedule>, tx: &mut Tx) {
    edited(
        app,
        |input| {
            if let Some(cron) = next(&schedule_of(&input.cron)).and_then(|schedule| cron_of(&schedule)) {
                input.cron = cron;
            }
        },
        tx,
    );
}

pub fn field(form: &mut Form) -> El {
    let words = &t().automata.triggers.fields;
    let schedule = schedule_of(&form.input.cron);
    // kept once picked, even when what is typed reads like one of the list
    let frequency = if form.ui.custom { "custom" } else { frequency_of(&schedule) };
    let (days, hour, minute) = at_of(&schedule);
    let options = FREQUENCIES.map(|each| Opt::new(each, words.frequencies.get(each).unwrap_or(each))).into();
    let pick = |app: &mut Snowkite, frequency: &str, tx: &mut Tx| {
        let frequency = frequency.to_owned();
        kept(app).custom = frequency == "custom";
        set(app, |schedule| picked(schedule, &frequency), tx);
    };
    let frequencies = form.select("auto-frequency", words.frequency, options, frequency, pick);
    let mut line = row().w_full().gap(8.0).items_center().child(col().grow(1.0).min_w(0.0).child(frequencies));
    if matches!(frequency, "daily" | "days") {
        let padded = |numbers: Vec<u8>| numbers.into_iter().map(|number| Opt::new(number.to_string(), format!("{number:02}"))).collect::<Vec<_>>();
        let mut minutes: Vec<u8> = (0..60).step_by(5).collect();
        if !minutes.contains(&minute) {
            minutes.push(minute);
            minutes.sort_unstable();
        }
        let at_hour = |app: &mut Snowkite, hour: &str, tx: &mut Tx| {
            let Ok(hour) = hour.parse() else { return };
            set(app, |schedule| Some(at_of(schedule)).map(|(days, _, minute)| Schedule::Days { days, hour, minute }), tx);
        };
        let at_minute = |app: &mut Snowkite, minute: &str, tx: &mut Tx| {
            let Ok(minute) = minute.parse() else { return };
            set(app, |schedule| Some(at_of(schedule)).map(|(days, hour, _)| Schedule::Days { days, hour, minute }), tx);
        };
        let hours = form.select("auto-hour", words.at, padded((0..24).collect()), &hour.to_string(), at_hour);
        let minutes = form.select("auto-minute", words.at, padded(minutes), &minute.to_string(), at_minute);
        let colon = text(":").font(sizes::BODY).color(form.theme.colors.text_muted).a11y_hidden();
        let time = row().key("auto-time").role("group").label(words.at).gap(4.0).items_center();
        line = line.child(time.child(digits(col().w(68.0).child(hours))).child(colon).child(digits(col().w(68.0).child(minutes))));
    }
    let mut body = col().w_full().gap(8.0).child(line);
    if frequency == "days" {
        let week = row().key("auto-days").role("group").label(words.days).w_full().gap(8.0);
        body = body.child(week.children(WEEK.map(|number| day(form, number, days.contains(&number)))));
    }
    if frequency == "custom" {
        body = body.child(form.field(Text::Cron, words.custom_cron, |field| field.placeholder("0 8 * * 1-5").code()));
    }
    body
}

fn day(form: &Form, number: u8, on: bool) -> El {
    let c = &form.theme.colors;
    let name = t().automata.triggers.fields.day_names[usize::from(number)];
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: if on { c.accent.alpha(0.5) } else { c.tint_2 }, inset: true };
    let ink = if on { c.text } else { c.text_muted };
    let words = text(name).font(sizes::LABEL).color(ink).group_color(if on { c.text } else { c.text_secondary }).truncate().a11y_hidden();
    let body = row().h(sizes::HEIGHT).grow(1.0).flex_basis(0.0).min_w(0.0).center().radius(sizes::RADIUS_SM).box_shadow(edge).hover_group().cursor(Cursor::Pointer);
    let body = if on { body.fill(c.tint_2) } else { body.hover_fill(c.tint_1) };
    let toggle = move |app: &mut Snowkite, tx: &mut Tx| set(app, |schedule| toggled(schedule, number), tx);
    headless::Button::new(ring(body.child(words), form.theme).key(format!("auto-day-{number}"))).label(name).pressed(on).on_press(toggle).build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(cron: &str, frequency: &str) -> String {
        picked(&schedule_of(cron), frequency).and_then(|schedule| cron_of(&schedule)).unwrap_or_else(|| cron.to_owned())
    }

    #[test]
    fn a_frequency_keeps_the_time_and_the_days_it_can() {
        assert_eq!(after("30 9 * * 1,3", "daily"), "30 9 * * *");
        assert_eq!(after("30 9 * * *", "days"), "30 9 * * 1-5");
        assert_eq!(after("30 9 * * 1,3", "hours3"), "0 */3 * * *");
        assert_eq!(after("0 * * * *", "days"), "0 8 * * 1-5");
        assert_eq!(after("30 9 * * 1,3", "custom"), "30 9 * * 1,3");
        assert_eq!(after("15 2 1 * *", "daily"), "0 8 * * *");
    }

    #[test]
    fn a_schedule_never_has_no_day() {
        let monday = schedule_of("0 8 * * 1");
        assert_eq!(toggled(&monday, 1), None);
        assert_eq!(toggled(&monday, 3).and_then(|schedule| cron_of(&schedule)).as_deref(), Some("0 8 * * 1,3"));
    }
}
