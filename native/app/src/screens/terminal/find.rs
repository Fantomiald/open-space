use rune::{El, TextEdit, Tx};
use snowkite_core::state::thread::search::fold_query;
use snowkite_core::state::workspace::terminal::Match;
use snowkite_core::words::t;

use super::{active, screen};
use crate::Snowkite;
use crate::screens::shared::search_bar::{Act, SearchBar};

const REREAD: f64 = 0.2;

#[derive(Default)]
pub(super) struct Find {
    edit: TextEdit,
    pub needle: String,
    shell: Option<String>,
    matches: Vec<Match>,
    at: Option<usize>,
    read: f64,
    output: u64,
}

fn find_of<'a>(app: &'a mut Snowkite, session: &str) -> Option<&'a mut Find> {
    app.terminal.panels.get_mut(session)?.find.as_mut()
}

pub(super) fn open(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    let Some(panel) = app.terminal.panels.get_mut(session) else { return };
    let find = panel.find.get_or_insert_default();
    let end = find.edit.text.len();
    find.edit.set_selection(0, end);
    tx.focus_in(format!("terminal-of-{session}"), "query", true);
}

fn close(app: &mut Snowkite, session: &str, tx: &mut Tx) {
    if let Some(panel) = app.terminal.panels.get_mut(session) {
        panel.find = None;
    }
    let Some(id) = active(app, session) else { return };
    if let Some(view) = app.terminal.views.get_mut(&id) {
        view.unselect();
    }
    tx.focus_when_shown(screen::key_of(&id), false);
}

fn read(app: &mut Snowkite, session: &str, id: &str, now: f64) {
    let Some(find) = app.terminal.panels.get_mut(session).and_then(|panel| panel.find.as_mut()) else { return };
    let Some(view) = app.terminal.views.get(id) else { return };
    find.matches = view.find(&find.needle);
    find.at = view.nearest(&find.matches);
    find.shell = Some(id.to_owned());
    find.output = view.heard;
    find.read = now;
}

pub(super) fn follow(app: &mut Snowkite, session: &str, now: f64, tx: &mut Tx) -> bool {
    let Some(id) = active(app, session) else { return false };
    let Some(find) = app.terminal.panels.get(session).and_then(|panel| panel.find.as_ref()) else { return false };
    let Some(view) = app.terminal.views.get(&id) else { return false };
    let moved = find.shell.as_ref() != Some(&id);
    if !moved && find.output == view.heard {
        return false;
    }
    let wait = find.read + REREAD - now;
    if !moved && wait > 0.0 {
        tx.wake_after(std::time::Duration::from_secs_f64(wait));
        return false;
    }
    read(app, session, &id, now);
    true
}

fn show(app: &mut Snowkite, session: &str) {
    let Some(find) = app.terminal.panels.get(session).and_then(|panel| panel.find.as_ref()) else { return };
    let (Some(id), Some(found)) = (find.shell.clone(), find.at.and_then(|at| find.matches.get(at)).copied()) else { return };
    if let Some(view) = app.terminal.views.get_mut(&id) {
        view.show(found);
    }
}

fn act(app: &mut Snowkite, session: &str, asked: Act, tx: &mut Tx) {
    let Some(id) = active(app, session) else { return };
    let Some(find) = find_of(app, session) else { return };
    match asked {
        Act::Close => return close(app, session, tx),
        Act::Typed => {
            find.needle = fold_query(&find.edit.text);
            if let Some(view) = app.terminal.views.get_mut(&id) {
                view.unselect();
            }
            read(app, session, &id, 0.0);
        }
        Act::Next | Act::Previous => {
            read(app, session, &id, 0.0);
            let Some(find) = find_of(app, session) else { return };
            let count = find.matches.len();
            find.at = find.at.map(|at| (at + if asked == Act::Next { 1 } else { count - 1 }) % count);
        }
    }
    show(app, session);
}

pub(super) fn bar(app: &Snowkite, session: &str) -> Option<El> {
    let find = app.terminal.panels.get(session)?.find.as_ref()?;
    let bar = SearchBar { key: "terminal-find", label: t().session.terminal.search, edit: &find.edit, position: find.at.map(|at| (at + 1, find.matches.len())) };
    let (edited, asked) = (session.to_owned(), session.to_owned());
    Some(bar.build(&app.look.theme, move |app| find_of(app, &edited).map(|find| &mut find.edit), move |app, act, tx| self::act(app, &asked, act, tx)))
}
