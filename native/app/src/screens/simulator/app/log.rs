//! What the app writes, followed as it comes: held where it is while the user reads higher up, or once frozen
//! (`AppLogView` of `src/command/SimulatorApp.tsx`).

use std::borrow::Cow;

use rune::time::LocalTime;
use rune::{Cx, El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, row, text};
use snowkite_core::protocol::{AppLog, AppLogLevel, AppPhase, SimulatorApp, SimulatorAppAction};
use snowkite_core::state::simulator::app::{chosen, shown_logs, trouble_of};
use snowkite_core::words::t;

use super::{NARROW, act, fill, log_key, open_of, shown, trouble, width_of};
use crate::kit::frames::{empty, line};
use crate::kit::{Button, Choice, Field, digits, icon_button, segmented};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The log of an app while it shows.
#[derive(Default)]
pub(super) struct Log {
    level: Option<AppLogLevel>,
    /// what is searched, none while the field is not there
    query: Option<TextEdit>,
    /// the lines it was frozen on
    frozen: Option<Vec<AppLog>>,
    /// those of the level that hold what is searched
    lines: Vec<AppLog>,
}

const LEVELS: [Option<AppLogLevel>; 3] = [None, Some(AppLogLevel::Warn), Some(AppLogLevel::Error)];
/// About how high a line is.
const GUESS: f32 = 22.0;

fn list_key(session: &str) -> String {
    format!("simulator-app-lines-{session}")
}

fn search_key(session: &str) -> String {
    format!("simulator-app-search-{session}")
}

fn field_key(session: &str) -> String {
    format!("simulator-app-searched-{session}")
}

fn log_of<'a>(app: &'a mut Snowkite, session: &str) -> Option<&'a mut Log> {
    app.simulator_app.open.get_mut(session)?.log.as_mut()
}

/// It is open, and the errors of a launch are not over it.
pub(super) fn is_shown(app: &Snowkite, session: &str) -> bool {
    !app.simulator_eyes.sheets.contains_key(session) && app.simulator_app.open.get(session).is_some_and(|open| open.log.is_some()) && !trouble::is_shown(app, session)
}

pub(super) fn toggle(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    let shows = is_shown(app, session);
    if trouble::is_shown(app, session) {
        trouble::toggle(app, session);
    }
    app.simulator_eyes.sheets.remove(session);
    let open = open_of(app, session);
    if shows {
        open.log = None;
        // from the cross in its head too, which goes with it
        tx.focus(log_key(session), tx.by_keys());
    } else {
        open.log.get_or_insert_default();
        follow(app, session);
    }
}

/// The lines to show, chosen again.
pub(super) fn follow(app: &mut Snowkite, session: &str) {
    let Some(log) = app.simulator_app.open.get_mut(session).and_then(|open| open.log.as_mut()) else { return };
    let all = log.frozen.as_deref().unwrap_or_else(|| app.state.simulators.apps.log(session));
    log.lines = shown_logs(all, log.level.as_ref(), log.query.as_ref().map_or("", |query| &query.text));
}

fn search(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    let Some(log) = log_of(app, session) else { return };
    if log.query.take().is_some() {
        tx.focus(search_key(session), tx.by_keys());
    } else {
        log.query = Some(TextEdit::default());
        tx.focus_when_shown(field_key(session), true);
    }
    follow(app, session);
}

fn freeze(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    let now = app.state.simulators.apps.log(session).to_vec();
    let Some(log) = log_of(app, session) else { return };
    log.frozen = if log.frozen.is_some() { None } else { Some(now) };
    follow(app, session);
    tx.scroll_to_bottom_instant(list_key(session));
}

fn clear(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    if let Some(log) = log_of(app, session) {
        log.frozen = None;
    }
    follow(app, session);
    act(app, session, SimulatorAppAction::ClearLog, tx);
}

/// Under the screens; none while it is closed. `draft`: the message box the session is asked in, none where nothing can be
/// written.
pub fn log(app: &Snowkite, session: &str, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> Option<El> {
    if !is_shown(app, session) {
        return None;
    }
    let launched = shown(app, session)?;
    let log = app.simulator_app.open.get(session)?.log.as_ref()?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let tool = |key: String, name: &str, icon: El, press: fn(&mut Snowkite, &str, &mut Tx)| {
        let of = session.to_owned();
        icon_button(key, name, icon).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| press(app, &of, tx))
    };
    let title = (width_of(session, cx) > NARROW).then(|| text(words.log).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text).nowrap().role("heading"));
    let count = |count: u64| if count > 0 { count.to_string() } else { String::new() };
    let choice = |id: &str, name: &str, number: String| {
        let choice = Choice::new(id, name);
        if number.is_empty() { choice } else { choice.count(number, false) }
    };
    let filters = &words.log_filters;
    let choices = vec![choice("all", filters.all, String::new()), choice("warn", filters.warn, count(launched.warned)), choice("error", filters.error, count(launched.failed))];
    let of = session.to_owned();
    let levels = segmented(&format!("simulator-app-levels-{session}"), words.log, choices, LEVELS.iter().position(|level| *level == log.level));
    let levels = levels.on_choose(move |app: &mut Snowkite, at, _: &mut Tx| {
        if let Some(log) = log_of(app, &of) {
            log.level.clone_from(&LEVELS[at]);
        }
        follow(app, &of);
    });
    let frozen = log.frozen.is_some();
    let (hold, held) = if frozen { (words.follow, icons::play()) } else { (words.freeze, icons::pause()) };
    let tools = row().shrink_by(0.0).gap(2.0).items_center().children([
        tool(search_key(session), words.search_log, icons::search(), search).pressed(log.query.is_some()).build(theme),
        tool(format!("simulator-app-freeze-{session}"), hold, held, freeze).pressed(frozen).build(theme),
        tool(format!("simulator-app-clear-{session}"), words.clear_log, icons::clean(), clear).build(theme),
        tool(format!("simulator-app-log-close-{session}"), words.close_log, icons::close(), toggle).build(theme),
    ]);
    let head = row().w_full().min_h(40.0).shrink_by(0.0).pl(12.0).pr(8.0).gap(8.0).items_center().children(title);
    let head = head.child(row().grow(1.0).min_w(0.0).child(levels.build(theme))).child(tools);

    let field = log.query.as_ref().map(|query| {
        let (of, changed, left) = (session.to_owned(), session.to_owned(), session.to_owned());
        let field = Field::new(field_key(session), words.search_log, query).placeholder(words.search_log).icon(icons::search());
        let field = field.on_edit(move |app: &mut Snowkite| open_of(app, &of).log.get_or_insert_default().query.get_or_insert_default());
        let field = field.on_change(move |app: &mut Snowkite, _: &mut Tx| follow(app, &changed));
        let field = field.on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            let leaves = event.key == Key::Escape;
            if leaves {
                search(app, &left, tx);
            }
            leaves
        });
        row().w_full().shrink_by(0.0).px(12.0).pb(6.0).child(field.build(theme))
    });

    let body = if log.lines.is_empty() {
        let none = log.frozen.as_deref().unwrap_or_else(|| app.state.simulators.apps.log(session)).is_empty();
        let said = if none {
            empty(icons::logs(), words.empty_log, Some(words.empty_log_text), theme)
        } else {
            empty(icons::search(), words.no_log_match, Some(words.no_log_match_text), theme)
        };
        let said = col().w_full().min_h_frac(1.0).justify_center().child(said);
        col().key(format!("simulator-app-no-lines-{session}")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(said)
    } else {
        lines(app, session, log)
    };
    let asks = draft.filter(|_| launched.failed > 0).map(|draft| {
        let (of, draft) = (session.to_owned(), draft.to_owned());
        let ask = Button::new(format!("simulator-app-ask-{session}"), words.ask_session).icon(icons::send_up());
        let ask = ask.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            let Some(name) = shown(app, &of).and_then(chosen).map(|app| app.name.clone()) else { return };
            let running = SimulatorApp { phase: AppPhase::Running, ..SimulatorApp::default() };
            let words = (t().session.simulator.app.ask_log)(&name, &trouble_of(&running, app.state.simulators.apps.log(&of)));
            fill(app, &draft, &words, tx);
        });
        let since = text((words.since_launch)(launched.failed as f64)).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
        row().w_full().shrink_by(0.0).px(12.0).pt(8.0).pb(10.0).gap(12.0).items_center().child(since).child(ask.build(theme))
    });
    let height = cx.layout_size(&format!("simulator-{session}")).map_or(240.0, |[_, height]| (height * 0.38).max(144.0));
    let sheet = col().key(format!("simulator-app-journal-{session}")).w_full().h(height).min_h(144.0).shrink().role("region").label(words.log);
    Some(sheet.child(line(theme)).child(head).children(field).child(body).children(asks))
}

/// Only those in view are built.
fn lines(app: &Snowkite, session: &str, log: &Log) -> El {
    let c = &app.look.theme.colors;
    let (of, on) = (session.to_owned(), session.to_owned());
    let line_of = |app: &'_ Snowkite, session: &str, at: usize| app.simulator_app.open.get(session)?.log.as_ref()?.lines.get(at).cloned();
    let rows = col().key(format!("simulator-app-rows-{session}")).w_full().pb(8.0).selection_group(true).growth(GrowthSpec::default()).virtual_rows(
        log.lines.len(),
        GUESS,
        move |app: &Snowkite, at| Cow::Owned(line_of(app, &of, at).map_or_else(|| format!("none-{at}"), |line| format!("line-{}", line.n))),
        move |app: &Snowkite, at| line_of(app, &on, at).map_or_else(rune::el, |line| written(app, &line)),
    );
    let key = list_key(session);
    let list = col().key(key.clone()).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::stick_bottom()).focusable(true).focus_ring(2.0, -2.0, c.focus);
    let list = list.role("list").label(t().session.simulator.app.log);
    list.on_key(move |_: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| scroll_key(&key, event, tx)).child(rows)
}

fn scroll_key(list: &str, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::PageDown => tx.scroll_page(list, 1),
        Key::PageUp => tx.scroll_page(list, -1),
        Key::Home => tx.scroll_to_y(list, 0.0),
        Key::End => tx.scroll_to_bottom(list),
        _ => return false,
    }
    true
}

fn written(app: &Snowkite, line: &AppLog) -> El {
    let c = &app.look.theme.colors;
    let font = sizes::SMALL.mono();
    let LocalTime { hour, minute, second, .. } = LocalTime::at(line.at as i64);
    let (level, ink) = match line.level {
        AppLogLevel::Error => (c.error, c.text),
        AppLogLevel::Warn => (c.permission, c.text),
        _ => (c.text_muted, c.text_secondary),
    };
    let time = digits(text(format!("{hour:02}:{minute:02}:{second:02}")).font(font)).color(c.text_muted).nowrap();
    let level = text(t().session.simulator.app.log_levels.get(line.level.as_str()).unwrap_or_default()).font(font).color(level).w(56.0).shrink_by(0.0);
    let said = text(line.text.to_string()).font(font).color(ink).wrap_anywhere().selectable(true).grow(1.0).min_w(0.0);
    row().w_full().px(12.0).py(2.0).gap(10.0).items_start().role("listitem").child(time).child(level).child(said)
}
