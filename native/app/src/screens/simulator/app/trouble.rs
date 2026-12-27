//! Why the app does not run: the compiler's errors, or what the step printed, and the session asked to fix it
//! (`AppTrouble` of `src/command/SimulatorApp.tsx`).

use rune::{Cursor, Cx, El, ScrollSpec, Span, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{AppFailure, AppPhase, BuildError};
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::simulator::app::{chosen, place_of, trouble_of};
use snowkite_core::words::t;

use super::{fill, open_of, shown, status_key, title_of};
use crate::kit::frames::line;
use crate::kit::{Button, Tone, icon_button, ring};
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The last launch went wrong.
pub(super) fn is_there(app: &Snowkite, session: &str) -> bool {
    shown(app, session).is_some_and(|launched| matches!(launched.phase, AppPhase::Failed | AppPhase::Crashed))
}

/// Its errors show: they were not closed since, and no other sheet is in their place.
pub(super) fn is_shown(app: &Snowkite, session: &str) -> bool {
    let since = shown(app, session).map(|launched| launched.since);
    is_there(app, session) && !app.simulator_eyes.sheets.contains_key(session) && app.simulator_app.open.get(session).is_none_or(|open| open.closed != since)
}

pub(super) fn toggle(app: &mut Snowkite, session: &str) {
    let closes = is_shown(app, session);
    // the elements or the notification give their place
    app.simulator_eyes.sheets.remove(session);
    let since = shown(app, session).map(|launched| launched.since);
    open_of(app, session).closed = since.filter(|_| closes);
}

fn mono(words: String, theme: &Theme) -> El {
    text(words).font(sizes::SMALL.mono()).color(theme.colors.text_secondary).wrap_anywhere().selectable(true).w_full()
}

/// Under the screens; none without any, or closed. `draft`: the message box the session is asked in, none where nothing
/// can be written.
pub fn trouble(app: &Snowkite, session: &str, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> Option<El> {
    if !is_shown(app, session) {
        return None;
    }
    let launched = shown(app, session)?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let title = title_of(launched);
    let crashed = launched.phase == AppPhase::Crashed;
    // the output of a tool that says a module is missing teaches nothing more
    let modules = launched.failure == Some(AppFailure::Modules);
    let why = if crashed { Some(words.crashed_text) } else { modules.then_some(words.modules_text) };
    let output = launched.output.trim();
    let output = (!modules && !output.is_empty()).then_some(output);
    let listed = !launched.errors.is_empty();
    let whole = app.simulator_app.open.get(session).is_some_and(|open| open.whole == Some(launched.since));

    let of = session.to_owned();
    let close = icon_button(format!("simulator-app-trouble-close-{session}"), words.hide_errors, icons::close()).small();
    let close = close.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        toggle(app, &of);
        tx.focus(status_key(&of), tx.by_keys());
    });
    let head = text(title).font(sizes::STRONG).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading");
    let head = row().w_full().min_h(40.0).shrink_by(0.0).pl(12.0).pr(8.0).gap(8.0).items_center().child(head).child(close.build(theme));

    let mut body = col().w_full().children(why.map(|why| row().key("why").w_full().px(12.0).pb(12.0).child(text(why).font(sizes::SMALL).color(c.text_secondary).wrap())));
    if listed && !whole {
        let errors = launched.errors.iter().enumerate().map(|(at, error)| said(app, session, at, error));
        body = body.child(col().key("errors").w_full().role("list").label(title).children(errors));
    }
    if let Some(output) = output.filter(|_| whole || !listed) {
        body = body.child(row().key("output").w_full().px(12.0).pb(12.0).child(mono(output.to_owned(), theme)));
    }
    let body = col()
        .key(format!("simulator-app-troubles-{session}"))
        .w_full()
        .shrink()
        .min_h(0.0)
        .focusable(true)
        .focus_ring(2.0, -2.0, c.focus)
        .scroll(ScrollSpec::default())
        .child(body);

    let fix = draft.map(|draft| {
        let (of, draft) = (session.to_owned(), draft.to_owned());
        let fix = Button::new(format!("simulator-app-fix-{session}"), words.fix).icon(icons::send_up()).tone(Tone::Primary);
        fix.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            if let Some(words) = asked(app, &of) {
                fill(app, &draft, &words, tx);
            }
        })
        .build(theme)
    });
    let printed = output.filter(|_| listed).map(|_| {
        let (of, since) = (session.to_owned(), launched.since);
        let printed = Button::new(format!("simulator-app-output-{session}"), if whole { words.hide_output } else { words.output });
        printed.on_press(move |app: &mut Snowkite, _: &mut Tx| open_of(app, &of).whole = (!whole).then_some(since)).build(theme)
    });
    let buttons: Vec<El> = fix.into_iter().chain(printed).collect();
    let foot = (!buttons.is_empty()).then(|| {
        let buttons = row().w_full().flex_wrap().px(12.0).pt(10.0).pb(12.0).gap(8.0).children(buttons);
        col().w_full().shrink_by(0.0).child(line(theme)).child(buttons)
    });
    let height = cx.layout_size(&format!("simulator-{session}")).map_or(320.0, |[_, height]| height * 0.42);
    let sheet = col().key(format!("simulator-app-trouble-{session}")).w_full().max_h(height).min_h(0.0).shrink().role("region").label(title);
    Some(sheet.child(line(theme)).child(head).child(body).children(foot))
}

/// What the session is told of it.
fn asked(app: &Snowkite, session: &str) -> Option<String> {
    let launched = shown(app, session)?;
    let words = &t().session.simulator.app;
    let name = chosen(launched).map_or("", |app| app.name.as_str());
    let trouble = trouble_of(launched, app.state.simulators.apps.log(session));
    Some(if launched.phase == AppPhase::Crashed {
        (words.ask_crashed)(name, &trouble)
    } else {
        (words.ask_failed)(name, title_of(launched), if launched.failure == Some(AppFailure::Modules) { "" } else { &trouble })
    })
}

/// An error of the compiler: where it is, which opens the file at its line, then what it says and the code.
fn said(app: &Snowkite, session: &str, at: usize, error: &BuildError) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let place = place_of(error);
    let opens = !error.file.starts_with('/') && can(&app.state.store, "listFolder", None);
    let shown = text(place.clone()).font(sizes::SMALL.mono()).color(c.text_muted).wrap_anywhere();
    let place = (!error.file.is_empty()).then(|| {
        if !opens {
            return shown.selectable(true);
        }
        let (of, file, line) = (session.to_owned(), error.file.clone(), error.line.max(1));
        let whole = Span::new(0, place.len()).color(c.text_secondary).underline(c.tint_3);
        let shown = shown.spans(vec![whole]);
        let body = ring(row().max_w_full().radius(sizes::RADIUS_XS).hover_fill(c.tint_2).cursor(Cursor::Pointer).child(shown), theme);
        let body = body.key(format!("simulator-app-error-{session}-{at}")).help(words.open_file);
        headless::Button::new(body).label(place).description(words.open_file).on_press(move |app: &mut Snowkite, tx: &mut Tx| open_file(app, &of, &file, line, tx)).build()
    });
    let message = text(error.message.clone()).font(sizes::BODY).color(c.text).wrap_anywhere().selectable(true).w_full();
    let code = (!error.code.is_empty()).then(|| row().w_full().pt(6.0).child(mono(error.code.clone(), theme)));
    let body = col().w_full().px(12.0).py(10.0).gap(2.0).items_start().children(place).child(message).children(code);
    col().w_full().role("listitem").child(line(theme)).child(body)
}

fn open_file(app: &mut Snowkite, session: &str, file: &str, line: u64, tx: &mut Tx) {
    let unsaved = app.state.workspace.files.explorer(session).file.as_ref().is_some_and(|open| open.draft.is_some() && open.disk.path != file);
    if unsaved {
        app.warn(t().session.simulator.app.unsaved_first, tx);
        return;
    }
    let (opened, effects) = app.state.edit(|state, effects| state.workspace.files.open_at(session, file, line, &state.store, effects));
    app.apply(effects, tx);
    if opened {
        app.act(tx, |desk| desk.set_panel(session, PanelView::Files));
    }
}
