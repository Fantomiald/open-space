//! What to look at first: what waits for a go, what went wrong, what is at work.

use rune::{Cursor, El, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::help::format::folder_name;
use snowkite_core::protocol::{Session, SessionState, Trigger};
use snowkite_core::state::teams::board::{Busy, RunTone, WatchKind, folder_of, last_tones, tone_of, watch_of};
use snowkite_core::words::t;

use super::list::{UNDER_BAR, heading_under};
use super::rows::{duration, since};
use super::runs::{MEDIUM, outcome_words, tone_color, tone_icon};
use super::{Board, DISMISSED, asks, cancel, follow, interrupt, pick, run_now};
use crate::kit::{Button, Tone, digits, frames, icon_button};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The most shown before the others are asked for.
const MOST: usize = 4;
/// The place of what went wrong among the filters.
const CHECK: usize = 4;

fn dismissed(app: &Snowkite) -> Vec<String> {
    app.state.desk.kept(DISMISSED).and_then(|kept| serde_json::from_value(kept.clone()).ok()).unwrap_or_default()
}

/// What an alert is put aside by: the run it is about, so that the next one that fails is said again.
fn dismiss_key(board: &Board, id: &str) -> String {
    format!("{id}:{}", board.last(id).map_or_else(String::new, |run| run.at.to_string()))
}

fn dismiss(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let board = Board::of(app);
    let mut keys: Vec<String> = board.state.triggers.iter().map(|trigger| dismiss_key(&board, &trigger.id)).collect();
    let before = dismissed(app);
    keys.retain(|key| before.contains(key));
    keys.push(dismiss_key(&board, id));
    app.act(tx, |desk| desk.keep(DISMISSED, keys.into()));
}

pub(super) fn watch(board: &Board, narrow: bool) -> Option<El> {
    let tones = last_tones(&board.state.runs, board.app.state.sessions());
    let aside = dismissed(board.app);
    let mut found: Vec<(WatchKind, &Trigger)> = board
        .state
        .triggers
        .iter()
        .filter_map(|trigger| {
            let busy = match board.working(&trigger.id).first() {
                Some(session) if asks(session) => Some(Busy::Perm),
                Some(_) => Some(Busy::Work),
                None => board.script(&trigger.id).map(|_| Busy::Work),
            };
            let kind = watch_of(busy, tones.get(trigger.id.as_str()).copied())?;
            (kind != WatchKind::Check || !aside.contains(&dismiss_key(board, &trigger.id))).then_some((kind, trigger))
        })
        .collect();
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|(kind, _)| *kind);
    let words = &t().automata.board;
    let all = found.len();
    let more = (all > MOST && found.iter().any(|(kind, _)| *kind == WatchKind::Check)).then(|| {
        let see = Button::new("auto-watch-all", (words.see_all)(all as f64)).tone(Tone::Quiet);
        see.on_press(|app: &mut Snowkite, _: &mut Tx| app.automations.filter = CHECK).build(board.theme)
    });
    let items = found.into_iter().take(MOST).enumerate().map(|(at, (kind, trigger))| watched(board, kind, trigger, at == 0, narrow));
    let list = frames::block(board.theme).key("auto-watch").role("list").label(words.watch.title).children(items.collect::<Vec<_>>());
    Some(col().w_full().child(heading_under(UNDER_BAR, words.watch.title, Some(all), more, board.theme)).child(list))
}

fn watched(board: &Board, kind: WatchKind, trigger: &Trigger, first: bool, narrow: bool) -> El {
    let c = &board.theme.colors;
    let words = &t().automata.board.watch;
    let id = trigger.id.as_str();
    let key = |what: &str| format!("watch-{id}-{what}");
    let busy = board.working(id).first().copied();
    let script = board.script(id).filter(|_| kind == WatchKind::Work && busy.is_none());
    let last = board.last(id);
    let session = last.and_then(|run| board.session(run));
    let status = last.map(|run| board.status(run));
    let tone = match (kind, status) {
        (WatchKind::Check, Some(status)) => tone_of(status),
        (WatchKind::Ask, _) => RunTone::Ask,
        _ => RunTone::Live,
    };
    let now = board.clock.now;
    let said = match (kind, last, busy, script) {
        (WatchKind::Check, Some(run), ..) => format!("{} {}", outcome_words(board.status(run)), board.clock.day_and_time(run.at as i64)),
        (_, _, Some(session), _) => format!("{} {}", if kind == WatchKind::Ask { words.ask } else { words.work }, (words.since)(&duration(now - since(session)))),
        (.., Some(run)) => format!("{} {}", t().automata.board.detail.script_working, (words.since)(&duration(now - run.at as i64))),
        _ => String::new(),
    };
    let folder = folder_name(folder_of(trigger, &board.app.state.teams.pipelines().teams));
    let said = if folder.is_empty() { said } else { format!("{folder}, {}", lower_first(&said)) };

    let small = |what: &str, name: &str| Button::new(key(what), name).small();
    let opens = |button: Button, session: &Session| {
        let id = session.id.clone();
        button.on_press(move |app: &mut Snowkite, tx: &mut Tx| follow(app, &id, tx)).build(board.theme)
    };
    let mut actions = vec![];
    if kind == WatchKind::Check {
        let id = id.to_owned();
        let close = icon_button(key("close"), (words.dismiss)(&trigger.input.name), icons::close()).small().help(words.dismiss_title);
        let close = close.on_press(move |app: &mut Snowkite, tx: &mut Tx| dismiss(app, &id, tx)).build(board.theme);
        actions.push(row().group_opacity(0.0, 1.0).group_focus_within(key("item")).child(close));
    }
    match (kind, busy) {
        (WatchKind::Ask, Some(session)) => actions.push(opens(small("reply", words.reply).tone(Tone::Primary), session)),
        (WatchKind::Check, _) => {
            actions.extend(session.map(|session| opens(small("see", words.see_run).tone(Tone::Quiet), session)));
            if board.can("runTrigger") {
                let id = id.to_owned();
                actions.push(small("retry", words.retry).icon(icons::refresh()).on_press(move |app: &mut Snowkite, tx: &mut Tx| run_now(app, &id, tx)).build(board.theme));
            }
        }
        (WatchKind::Work, Some(session)) => {
            if board.can("runTrigger") {
                let id = session.id.clone();
                let stop = small("stop", t().automata.triggers.stop).tone(Tone::Quiet).disabled(session.state == SessionState::Starting);
                actions.push(stop.on_press(move |app: &mut Snowkite, tx: &mut Tx| interrupt(app, &id, tx)).build(board.theme));
            }
            actions.push(opens(small("open", t().automata.board.detail.open).icon(icons::message()), session));
        }
        _ => {}
    }
    if let Some(run) = script.filter(|_| board.can("cancelTriggerRun")) {
        let id = run.id.clone();
        actions.push(small("stop", t().automata.triggers.stop).tone(Tone::Quiet).on_press(move |app: &mut Snowkite, tx: &mut Tx| cancel(app, &id, tx)).build(board.theme));
    }
    let actions = row().shrink_by(0.0).gap(6.0).items_center().children(actions);

    let name = text(trigger.input.name.clone()).font(MEDIUM).color(c.text).truncate().a11y_hidden();
    let name = row().key(key("name")).shrink().min_w(0.0).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(name);
    let picked = id.to_owned();
    let name = headless::Button::new(name).label(trigger.input.name.clone()).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, tx)).build();
    let said = digits(text(said.clone()).font(sizes::SMALL).color(c.text_muted).truncate()).shrink_by(1000.0).min_w(24.0).help_when_truncated(said);
    let icon = icons::sized(tone_icon(tone), sizes::ICON_MD).color(tone_color(tone, c));
    let told = row().min_w(0.0).gap(10.0).items_center().child(icon).child(name).child(said);
    let item =
        if narrow { col().py(10.0).gap(8.0).child(told.w_full()).child(actions.pl(26.0)) } else { row().min_h(40.0).gap(10.0).items_center().child(told.grow(1.0)).child(actions) };
    let item = item.key(key("item")).w_full().px(14.0).role("listitem").label(trigger.input.name.clone()).hover_group().hover_fill(c.tint_1).cursor(Cursor::Pointer);
    let item = if first { item } else { item.border_sides([1.0, 0.0, 0.0, 0.0], c.tint_2) };
    let picked = id.to_owned();
    item.on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, tx))
}

pub(super) fn lower_first(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| first.to_lowercase().chain(letters).collect())
}
