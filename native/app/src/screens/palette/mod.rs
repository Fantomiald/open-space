//! The search over everything (Cmd+K, `src/command/SearchPalette.tsx`): sessions, what was said in their threads,
//! commands, actions, settings, mods and pipelines. And the keys the user can change, a section of the settings.

mod act;
mod find;
mod keys;
#[cfg(test)]
mod tests;
mod view;

use std::cell::Cell;

use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};
use snowkite_core::rules::js;
use snowkite_core::rules::shortcuts::ShortcutAction;
use snowkite_core::state::list::search::{Filter, Found, is_command_query};
use snowkite_core::state::store::Connection;
use snowkite_core::state::thread::commands::typed_name;
use snowkite_core::state::{Change, desk, store};

use crate::{MAIN, Place, Snowkite};

pub use act::write_snippet;
pub use keys::{GROUPS, cap, group_name, keys_of, shortcuts};
pub use view::{NARROW, dialog};

/// How long the field waits after a key before the threads are searched again, in seconds.
const TYPING_PAUSE: f64 = 0.14;

#[derive(Default)]
pub struct Palette {
    open: bool,
    /// how many times it was opened: one that opens again while the last one still fades is another
    times: usize,
    query: TextEdit,
    filter: Filter,
    /// the commands go to a new session, not to the open one
    for_new: bool,
    /// the result the keyboard is on
    active: usize,
    /// what the threads are, or will be, searched for
    wanted: String,
    /// when to ask the server for it
    ask_at: Option<f64>,
    /// the width of the window
    width: Cell<f64>,
    /// the shortcut that waits for its keys
    listening: Option<ShortcutAction>,
    /// why the keys just given to one were refused
    problem: Option<(ShortcutAction, String)>,
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_palette(None));
}

/// Other words in the field, which has the keyboard.
fn write(app: &mut Snowkite, words: &str, tx: &mut Tx) {
    app.palette.query.replace_text(words);
    typed(app, tx);
    tx.focus(view::FIELD, false);
}

/// What is searched changed: from its first result, and in the threads once the typing pauses.
fn typed(app: &mut Snowkite, tx: &mut Tx) {
    from_the_top(app, tx);
    let palette = &mut app.palette;
    let wanted = find::thread_query(&palette.query.text);
    if palette.wanted != wanted {
        palette.wanted = wanted.to_owned();
        palette.ask_at = (!wanted.is_empty()).then(|| tx.clock() + TYPING_PAUSE);
        if let Some(at) = palette.ask_at {
            tx.wake_at(at);
        }
    }
}

fn from_the_top(app: &mut Snowkite, tx: &mut Tx) {
    app.palette.active = 0;
    tx.scroll_to_instant(view::LIST, 0.0, 0.0);
}

fn choose_filter(app: &mut Snowkite, filter: Filter, tx: &mut Tx) {
    app.palette.filter = filter;
    from_the_top(app, tx);
}

/// The keys of the field, before it reads them.
fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    // an input method writes: its keys are its own
    if app.palette.query.preedit().is_some() {
        return false;
    }
    let commands = is_command_query(&app.palette.query.text);
    let words = js::trim(&app.palette.query.text).to_owned();
    let (last, chips) = find::with(app, |found| (found.len().saturating_sub(1), found.chips(None)));
    let at = app.palette.active.min(last);
    let mut go = |to: usize, tx: &mut Tx| {
        app.palette.active = to;
        tx.scroll_into_view_in(view::LIST, view::row_key(to));
    };
    match event.key {
        Key::Down => go((at + 1).min(last), tx),
        Key::Up => go(at.saturating_sub(1), tx),
        // a command and its arguments go as typed, even when the list shows another command
        Key::Enter if commands && words.contains(js::is_space) => act::run_command(app, &words, tx),
        Key::Enter => act::pick(app, at, !(event.mods.cmd || event.mods.ctrl), tx),
        Key::Tab if commands => {
            let name = find::with(app, |found| match found.groups.first()?.results.get(at)?.found {
                Found::Command { command } => Some(format!("/{} ", typed_name(command))),
                _ => None,
            });
            if let Some(name) = name {
                write(app, &name, tx);
            }
        }
        Key::Tab if !words.is_empty() => {
            let at = chips.iter().position(|(filter, _)| *filter == app.palette.filter);
            let next = match (at, event.mods.shift) {
                (Some(at), true) => at + chips.len() - 1,
                (Some(at), false) => at + 1,
                // the chip chosen has nothing any more
                (None, back) => {
                    if back {
                        chips.len().saturating_sub(2)
                    } else {
                        0
                    }
                }
            };
            choose_filter(app, chips[next % chips.len()].0, tx);
        }
        _ => return false,
    }
    true
}

/// The palette was opened with these words, or closed.
fn turned(app: &mut Snowkite, tx: &mut Tx) {
    let asked = app.state.desk.ui().palette.clone();
    if asked.is_some() == app.palette.open {
        return;
    }
    app.palette.open = asked.is_some();
    app.palette.query.clear();
    (app.palette.filter, app.palette.wanted, app.palette.ask_at) = (Filter::All, String::new(), None);
    if let Some(words) = asked {
        app.palette.times += 1;
        app.palette.for_new = find::selected(app).is_none();
        app.palette.query.replace_text(&words);
        typed(app, tx);
    }
}

impl Place for Palette {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        app.palette.width.set(f64::from(cx.window_width()));
        let here = app.palette.open && cx.window_key().is_none_or(|key| key == MAIN);
        here.then(|| view::palette(app, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) => {
                // the settings closed, or show another section
                (app.palette.listening, app.palette.problem) = (None, None);
                turned(app, tx);
            }
            // the answer that was awaited will not come: asked again
            Change::Store(store::Change::Server) if app.state.store.connection() == Connection::Live && !app.palette.wanted.is_empty() => {
                app.palette.ask_at = Some(tx.clock());
                tx.wake_at(tx.clock());
            }
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let due = app.palette.ask_at.is_some_and(|at| tx.clock() >= at);
        if due {
            app.palette.ask_at = None;
            let wanted = app.palette.wanted.clone();
            app.act(tx, |desk| desk.search_threads(&wanted));
        } else if let Some(at) = app.palette.ask_at {
            tx.wake_at(at);
        }
        due
    }
}
