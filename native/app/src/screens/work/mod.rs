//! The pull requests and issues of every repository that wait for the user (`src/command/WorkPage.tsx`).

mod detail;
#[cfg(test)]
mod tests;
mod view;

use rune::{Cx, El, TextEdit, Tx};
use snowkite_core::protocol::{WorkItem, WorkList};
use snowkite_core::state::desk::AddonsPage;
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::work::{WORK_LISTS, in_list, matching, repos_of};
use snowkite_core::state::{Change, desk, store};

use crate::{MAIN, Place, Snowkite};

/// How often the forges are read again while the page is open, in milliseconds.
const READ_EVERY: i64 = 120_000;
/// How often the ages are written again, in milliseconds.
const EVERY: i64 = 30_000;

#[derive(Default)]
pub struct WorkPage {
    open: bool,
    /// the one picked; without it, the first list that has something
    list: Option<WorkList>,
    repo: Option<String>,
    query: TextEdit,
    /// by its address; without it, the first one is shown where there is room
    chosen: Option<String>,
    /// what the ages are written from, in milliseconds
    now: i64,
    read_at: i64,
}

fn items(app: &Snowkite) -> &[WorkItem] {
    app.state.workspace.work.items().unwrap_or_default()
}

fn list_of(app: &Snowkite) -> WorkList {
    let filled = || WORK_LISTS.into_iter().find(|list| !in_list(items(app), list).is_empty());
    app.work.list.clone().or_else(filled).unwrap_or(WorkList::Review)
}

/// The repository that holds the list, while the list still has something of it.
fn repo_of<'a>(app: &'a Snowkite, listed: &[&WorkItem]) -> Option<&'a str> {
    app.work.repo.as_deref().filter(|repo| repos_of(listed).iter().any(|each| each == repo))
}

fn rows(app: &Snowkite) -> Vec<&WorkItem> {
    let listed = in_list(items(app), &list_of(app));
    matching(&listed, &app.work.query.text, repo_of(app, &listed))
}

fn picked<'a>(app: &Snowkite, rows: &[&'a WorkItem], narrow: bool) -> Option<&'a WorkItem> {
    let chosen = rows.iter().copied().find(|item| app.work.chosen.as_ref() == Some(&item.url));
    chosen.or_else(|| rows.first().copied().filter(|_| !narrow))
}

fn change_list(app: &mut Snowkite, list: WorkList) {
    (app.work.list, app.work.repo, app.work.chosen) = (Some(list), None, None);
}

fn pick(app: &mut Snowkite, url: &str, tx: &mut Tx) {
    app.work.chosen = Some(url.to_owned());
    tx.scroll_to_instant(detail::BODY, 0.0, 0.0);
}

fn read(app: &mut Snowkite, tx: &mut Tx) {
    app.work.read_at = tx.unix_ms();
    let ((), effects) = app.state.edit(|state, effects| state.workspace.work.read(&state.store, effects));
    app.apply(effects, tx);
}

fn is_live(app: &Snowkite) -> bool {
    app.state.store.connection() == Connection::Live
}

impl Place for WorkPage {
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        view::page(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Pages) => {
                let open = app.state.desk.ui().addons == Some(AddonsPage::Work);
                if open == app.work.open {
                    return;
                }
                app.work = Self { open, now: tx.unix_ms(), ..Self::default() };
                if open && is_live(app) {
                    read(app, tx);
                }
            }
            Change::Store(store::Change::Server) if app.work.open && is_live(app) => read(app, tx),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        if !app.work.open || tx.window_key().unwrap_or(MAIN) != MAIN {
            return false;
        }
        let wall = tx.unix_ms();
        if wall - app.work.read_at >= READ_EVERY && is_live(app) {
            read(app, tx);
        }
        let old = wall - app.work.now >= EVERY;
        if old {
            app.work.now = wall;
        }
        tx.wake_after(std::time::Duration::from_millis((EVERY - (wall - app.work.now)).clamp(1, EVERY).unsigned_abs()));
        old
    }
}
