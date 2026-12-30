//! The runs: a list of them, the history of all, and what a script wrote.

use std::borrow::Cow;

use rune::{Color, Cursor, El, GrowthSpec, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{self, capitalized};
use snowkite_core::protocol::{ScriptOutcome, TriggerRun};
use snowkite_core::rules::js;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::teams::board::{RunTone, needs_check, tone_of};
use snowkite_core::state::teams::triggers::{RunAction, RunStatus, run_action};
use snowkite_core::words::t;

use super::{Board, Line, cancel, follow, list, pick, relist};
use crate::kit::{Button, Choice, digits, frames, icon_button, segmented};
use crate::theme::{Colors, sizes};
use crate::{Snowkite, icons};

pub(super) const NAMES: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM).lh(sizes::TEXT_XS * sizes::LEADING);
pub(super) const MEDIUM: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);
/// What a row counts for in the scroll bar until it is built.
const GUESS: f32 = 37.0;

pub(super) fn outcome_words(status: RunStatus) -> &'static str {
    use RunStatus as S;
    let words = &t().automata.triggers.outcome;
    match status {
        S::Queued => words.queued,
        S::Seat => words.seat,
        S::Script => words.script,
        S::Cancelled => words.cancelled,
        S::Skipped => words.skipped,
        S::Failed => words.failed,
        S::Missed => words.missed,
        S::Working => words.working,
        S::Asking => words.asking,
        S::Done => words.done,
        S::Nothing => words.nothing,
        S::Succeeded => words.succeeded,
        S::Errored => words.errored,
        S::Limited => words.limited,
        S::Capped => words.capped,
        S::Unfinished => words.unfinished,
    }
}

pub(super) fn tone_color(tone: RunTone, c: &Colors) -> Color {
    match tone {
        RunTone::Ok => c.reply,
        RunTone::Capped | RunTone::Ask => c.permission,
        RunTone::Bad => c.error,
        RunTone::Live => c.working,
        RunTone::Idle => c.text_faint,
    }
}

fn tone_icon(tone: RunTone) -> El {
    match tone {
        RunTone::Ok => icons::ready(),
        RunTone::Capped => icons::alert(),
        RunTone::Bad => icons::failed(),
        RunTone::Ask => icons::question(),
        RunTone::Live => icons::starting(),
        RunTone::Idle => icons::clock(),
    }
}

/// The button a row ends with.
fn action(board: &Board, run: &TriggerRun) -> Option<El> {
    let words = &t().automata.triggers;
    let session = board.session(run);
    let key = format!("run-{}-action", run.id);
    let id = run.id.clone();
    let stop = move |app: &mut Snowkite, tx: &mut Tx| cancel(app, &id, tx);
    let button = match run_action(run, session, board.can("cancelTriggerRun"))? {
        RunAction::CancelQueued => Button::new(key, words.cancel_queued).small().on_press(stop),
        RunAction::Stop => icon_button(key, words.stop, icons::stop()).small().on_press(stop),
        RunAction::Open => {
            let session = session?;
            let name = format!("{} · {}", display_name(&session.name, session.title.as_deref()), words.open_session);
            let id = session.id.clone();
            icon_button(key, name, icons::message()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &id, tx))
        }
        RunAction::Output => {
            let detail = &t().automata.board.detail;
            let open = board.app.automations.outputs.contains(&run.id);
            let id = run.id.clone();
            let turn = move |app: &mut Snowkite, _: &mut Tx| {
                let outputs = &mut app.automations.outputs;
                if !outputs.remove(&id) {
                    outputs.insert(id.clone());
                }
            };
            return Some(icon_button(key, if open { detail.hide_output } else { detail.show_output }, icons::terminal()).small().on_press(turn).build(board.theme).expanded(open));
        }
    };
    Some(button.build(board.theme))
}

/// A run; `name`: that of its automation, where there are several. `bare`: no row of the list has a button. `last`: none follows.
pub(super) fn draw(board: &Board, run: &TriggerRun, name: Option<&str>, bare: bool, last: bool) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.triggers;
    let status = board.status(run);
    let tone = tone_of(status);
    let mut said = capitalized(outcome_words(status));
    if let Some(times) = run.times.filter(|&times| status == RunStatus::Nothing && times > 1) {
        said += &format!(" × {times}");
    }
    if let Some(places) = run.places.filter(|&places| status == RunStatus::Seat && places > 0) {
        said += &format!(" ({places}/{places})");
    }
    // what a script run found nothing to do says is in its words already
    let error = run.error.as_deref().filter(|error| status != RunStatus::Nothing && !error.is_empty());
    let line_of = error.map(js::squeeze);
    let source = words.source.get(run.source.as_str()).unwrap_or_default();
    let more = line_of.as_ref().map_or_else(|| format!("· {source}"), |error| format!("· {source} · {error}"));
    let at = run.at as i64;
    let when = if name.is_some() { board.clock.time(at) } else { board.clock.short(at) };

    let label = [name, Some(said.as_str()), Some(source), line_of.as_deref(), Some(when.as_str())].into_iter().flatten().collect::<Vec<_>>().join(", ");
    let icon = icons::sized(tone_icon(tone), sizes::ICON_SM).color(tone_color(tone, c));
    let mut line = row().w_full().min_h(if name.is_some() { 37.0 } else { 34.0 }).gap(10.0).items_center().hover_group().child(icon);
    line = if name.is_some() { line.pl(10.0).pr(6.0).radius(sizes::RADIUS_MD).hover_fill(c.tint_1) } else { line };
    if let Some(name) = name {
        let id = run.trigger_id.clone();
        let words = text(name.to_owned()).font(NAMES).color(c.text).truncate().a11y_hidden();
        let button = row().key(format!("run-{}-name", run.id)).max_w_full().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(words);
        let button = headless::Button::new(button).label(name.to_owned()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            super::show_view(app, super::View::List, tx);
            pick(app, &id, true, tx);
        });
        line = line.child(row().w(150.0).min_w(0.0).child(button.build().help(name.to_owned())));
    }
    let more = text(more).font(sizes::SMALL).color(c.text_muted).truncate().shrink();
    let mut told = row().grow(1.0).min_w(0.0).gap(4.0).items_center().child(text(said).font(sizes::SMALL).color(c.text).nowrap()).child(more);
    if let Some(why) = error.or((status == RunStatus::Seat).then_some(words.seat_why)) {
        told = told.help(why.to_owned());
    }
    line = line.child(told).child(digits(text(when).font(sizes::SMALL).color(c.text_muted).nowrap()));
    if !bare {
        line = line.child(row().w(if name.is_some() { 64.0 } else { sizes::HEIGHT }).justify_end().group_opacity(0.6, 1.0).children(action(board, run)));
    }
    let output = run.script.as_ref().filter(|_| board.app.automations.outputs.contains(&run.id) && board.session(run).is_none());
    let output = output.map(|outcome| col().w_full().pt(4.0).pb(10.0).child(script_result(&run.id, outcome, board)));
    let body = col().key(format!("run-{}", run.id)).w_full().role("listitem").label(label).child(line).children(output);
    if name.is_some() || last { body } else { body.child(el().w_full().h(1.0).fill(c.tint_1)) }
}

/// How a run of a script ended and what it wrote, as plain text: a script's output is never read as Markdown.
fn script_result(run: &str, outcome: &ScriptOutcome, board: &Board) -> El {
    let c = &board.theme.colors;
    let words = &t().common.script;
    let end = match (outcome.timed_out, outcome.stopped, outcome.code) {
        (true, ..) => words.timed_out.to_owned(),
        (_, true, _) => words.stopped.to_owned(),
        // no code: killed by a signal, or never started; the outcome does not say which
        (.., None) => words.no_code.to_owned(),
        (.., Some(code)) => (words.exit_code)(code as f64),
    };
    let small = |words: &str| text(words.to_owned()).font(sizes::SMALL).color(c.text_muted);
    let fact = |icon: Option<El>, name: &str, value: String| {
        let head = row().gap(4.0).items_center().children(icon.map(|icon| icons::sized(icon, sizes::ICON_SM).color(c.text_muted))).child(small(name));
        col().child(head).child(text(value).font(sizes::BODY).color(c.text))
    };
    let facts = row().gap(sizes::SPACE_5).child(fact(Some(icons::terminal()), words.result, end)).child(fact(None, words.duration, format::duration(&Words, outcome.ms as i64)));
    let wrote = if outcome.output.is_empty() { words.no_output } else { &outcome.output };
    let wrote = text(wrote.to_owned()).font(sizes::SMALL.mono()).color(c.text).wrap_anywhere().w_full().selectable(true);
    let wrote = col()
        .key(format!("run-{run}-output"))
        .w_full()
        .max_h(256.0)
        .px(12.0)
        .py(8.0)
        .radius(sizes::RADIUS_MD)
        .border(1.0, c.border)
        .fill(c.canvas)
        .scroll(ScrollSpec::default())
        .child(wrote);
    col().w_full().gap(12.0).child(facts).child(col().w_full().gap(4.0).child(small(words.output)).child(wrote))
}

/// The key of a line is that of its element.
fn key_of(app: &Snowkite, at: usize) -> Cow<'_, str> {
    let run = |run: &usize| app.state.teams.automations().runs.get(*run);
    match app.automations.lines.get(at) {
        Some(Line::Day { title, .. }) => format!("day-{title}").into(),
        Some(Line::Run { at, .. }) if let Some(run) = run(at) => format!("run-{}", run.id).into(),
        _ => format!("line-{at}").into(),
    }
}

/// The runs of `lines`, only those in view being built. `named`: with the name of their automation.
pub(super) fn long_list(app: &Snowkite, key: &str, named: bool) -> El {
    col().key(key.to_owned()).w_full().growth(GrowthSpec::default()).virtual_rows(app.automations.lines.len(), GUESS, key_of, move |app: &Snowkite, at| {
        let board = Board::of(app);
        let c = &board.theme.colors;
        match app.automations.lines.get(at) {
            Some(Line::Day { title, count }) => {
                let title = text(title.clone()).font(NAMES).color(c.text_muted);
                let count = digits(text(count.to_string()).font(sizes::CAPTION).color(c.text_faint));
                row().w_full().px(10.0).pt(14.0).pb(6.0).gap(8.0).items_center().role("heading").child(title).child(count)
            }
            Some(Line::Run { at: run, bare }) => match board.state.runs.get(*run) {
                Some(run) => {
                    let name = board.state.triggers.iter().find(|trigger| trigger.id == run.trigger_id).map_or(run.trigger_id.as_str(), |trigger| trigger.input.name.as_str());
                    draw(&board, run, named.then_some(name), *bare, at + 1 == app.automations.lines.len())
                }
                None => el(),
            },
            None => el(),
        }
    })
}

/// The runs of all the automations, by day.
pub(super) fn history(board: &Board) -> El {
    let words = &t().automata.board;
    let app = board.app;
    let wrong = board.state.runs.iter().filter(|run| needs_check(Some(tone_of(board.status(run))))).count();
    let choices = vec![
        Choice::new("all", words.history.all).count(board.state.runs.len().to_string(), false),
        Choice::new("failed", words.history.failed).count(wrong.to_string(), wrong > 0),
    ];
    let choice = segmented("auto-history", words.views.history, choices, Some(usize::from(app.automations.failed))).on_choose(|app: &mut Snowkite, at, tx: &mut Tx| {
        app.automations.failed = at == 1;
        tx.scroll_to_instant("auto-rows", 0.0, 0.0);
        relist(app);
    });
    let body = if app.automations.lines.is_empty() {
        let words = &t().common.empty.trigger_runs;
        frames::empty(icons::clock(), words.title, Some(words.text), board.theme)
    } else {
        long_list(app, "auto-history-rows", true).role("list").label(words.views.history)
    };
    list::card(board, "auto-runs").child(list::filters(board).child(choice.build(board.theme))).child(list::scrolled("auto-rows", body.px(6.0).py(6.0)))
}
