//! The search in the files of the open session (`src/command/ProjectSearch.tsx`): by their name (Cmd+P), or for a text in
//! them (Cmd+Shift+F). What is found opens in the session's files.

#[cfg(test)]
mod tests;
mod view;

use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx};
use snowkite_core::protocol::TextPlace;
use snowkite_core::rules::js;
use snowkite_core::rules::search::fold_query;
use snowkite_core::state::desk::{PanelView, ProjectSearch};
use snowkite_core::state::store::Connection;
use snowkite_core::state::thread::path_mentions::{PathScope, scope_key};
use snowkite_core::state::workspace::text_search::Results;
use snowkite_core::state::{Change, desk, store, thread, workspace};
use snowkite_core::words::t;

use crate::{MAIN, Place, Snowkite};

const TYPING_PAUSE: f64 = 0.18;

#[derive(Default)]
pub struct ProjectFiles {
    /// the session searched, and what for, while the search is open
    open: Option<(String, ProjectSearch)>,
    times: usize,
    query: TextEdit,
    active: usize,
    ask_at: Option<f64>,
}

fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_project_search(None));
}

fn typed(app: &Snowkite) -> &str {
    js::trim(&app.project_search.query.text)
}

fn long_enough(query: &str) -> bool {
    fold_query(query).chars().count() >= 2
}

/// The files whose name fits what is typed, as last answered.
fn files<'a>(app: &'a Snowkite, session: &str) -> Vec<&'a str> {
    let scope = scope_key(&PathScope::Session(session.to_owned()));
    let latest = app.state.thread.paths().latest().filter(|latest| latest.scope == scope);
    latest.map(|latest| latest.paths.iter().filter(|entry| !entry.folder).map(|entry| entry.path.as_str()).collect()).unwrap_or_default()
}

fn results<'a>(app: &'a Snowkite, session: &str) -> Option<&'a Results> {
    app.state.workspace.text.latest().filter(|found| found.session == session && long_enough(typed(app)))
}

fn places<'a>(app: &'a Snowkite, session: &str) -> &'a [TextPlace] {
    results(app, session).map_or(&[], |found| &found.matches)
}

fn count(app: &Snowkite) -> usize {
    match &app.project_search.open {
        Some((session, ProjectSearch::Files)) => files(app, session).len(),
        Some((session, ProjectSearch::Text)) => places(app, session).len(),
        None => 0,
    }
}

/// Another text or another way of searching: from the first result, asked once the typing pauses.
fn changed(app: &mut Snowkite, tx: &mut Tx) {
    app.project_search.active = 0;
    tx.scroll_to_instant(view::LIST, 0.0, 0.0);
    app.project_search.ask_at = Some(tx.clock() + TYPING_PAUSE);
    tx.wake_at(tx.clock() + TYPING_PAUSE);
}

fn ask(app: &mut Snowkite, tx: &mut Tx) {
    let Some((session, mode)) = app.project_search.open.clone() else { return };
    let query = typed(app).to_owned();
    let effects = match mode {
        ProjectSearch::Files => app.state.ask_files(&PathScope::Session(session), &query),
        ProjectSearch::Text if long_enough(&query) => app.state.edit(|state, effects| state.workspace.text.ask(&session, &query, &state.store, effects)).1,
        ProjectSearch::Text => return,
    };
    app.apply(effects, tx);
}

fn switch_to(app: &mut Snowkite, mode: ProjectSearch, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_project_search(Some(mode)));
    tx.focus(view::FIELD, false);
}

fn pick(app: &mut Snowkite, at: usize, tx: &mut Tx) {
    let Some((session, mode)) = app.project_search.open.clone() else { return };
    let (path, line) = match mode {
        ProjectSearch::Files => match files(app, &session).get(at) {
            Some(path) => ((*path).to_owned(), None),
            None => return,
        },
        ProjectSearch::Text => match places(app, &session).get(at) {
            Some(place) => (place.path.clone(), Some(place.line)),
            None => return,
        },
    };
    let unsaved = app.state.workspace.files.explorer(&session).file.as_ref().is_some_and(|open| open.draft.is_some() && open.disk.path != path);
    if unsaved {
        app.warn(t().session.simulator.app.unsaved_first, tx);
        return;
    }
    close(app, tx);
    app.show(&session, tx);
    let ((), effects) = app.state.edit(|state, effects| match line {
        Some(line) => {
            state.workspace.files.open_at(&session, &path, line, &state.store, effects);
        }
        None => state.workspace.files.open(&session, &path, &state.store, effects),
    });
    app.apply(effects, tx);
    app.act(tx, |desk| desk.set_panel(&session, PanelView::Files));
}

fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    if app.project_search.query.preedit().is_some() {
        return false;
    }
    let last = count(app).saturating_sub(1);
    let at = app.project_search.active.min(last);
    let mut go = |to: usize, tx: &mut Tx| {
        app.project_search.active = to;
        tx.scroll_into_view_in(view::LIST, view::row_key(to));
    };
    match event.key {
        Key::Down => go((at + 1).min(last), tx),
        Key::Up => go(at.saturating_sub(1), tx),
        Key::Enter => pick(app, at, tx),
        Key::Tab => {
            let other = if app.state.desk.ui().project_search == Some(ProjectSearch::Files) { ProjectSearch::Text } else { ProjectSearch::Files };
            switch_to(app, other, tx);
        }
        _ => return false,
    }
    true
}

impl Place for ProjectFiles {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let (session, mode) = app.project_search.open.as_ref().filter(|_| cx.window_key().is_none_or(|key| key == MAIN))?;
        let session = app.state.sessions().iter().find(|each| each.id == *session)?;
        Some(view::search(app, session, *mode, cx))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) => {
                let asked = app.state.desk.ui().project_search.and_then(|mode| Some((app.state.opened()?.to_owned(), mode)));
                if asked == app.project_search.open {
                    return;
                }
                if app.project_search.open.is_none() || asked.is_none() {
                    app.project_search.query.clear();
                    app.project_search.times += usize::from(asked.is_some());
                }
                let opens = asked.is_some();
                app.project_search.open = asked;
                if opens {
                    changed_now(app, tx);
                } else {
                    app.project_search.ask_at = None;
                }
            }
            Change::Store(store::Change::Server) if app.state.store.connection() == Connection::Live && app.project_search.open.is_some() => changed_now(app, tx),
            Change::Thread(thread::Change::Paths) | Change::Workspace(workspace::Change::TextFound) => {}
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let due = app.project_search.ask_at.is_some_and(|at| tx.clock() >= at);
        if due {
            app.project_search.ask_at = None;
            ask(app, tx);
        } else if let Some(at) = app.project_search.ask_at {
            tx.wake_at(at);
        }
        due
    }
}

fn changed_now(app: &mut Snowkite, tx: &mut Tx) {
    changed(app, tx);
    app.project_search.ask_at = Some(tx.clock());
    tx.wake_at(tx.clock());
}
