//! The search over a conversation (`FeedSearch.tsx`, `useFeedSearch.ts`): its bar, what it found, and going from one
//! match to the next.

use rune::{El, TextEdit, Tx};
use snowkite_core::state::thread::search::Search;
use snowkite_core::words::t;

use super::{Spot, list, rows};
use crate::Snowkite;
use crate::screens::shared::search_bar::{Act, SearchBar};

#[derive(Default)]
pub(super) struct Find {
    pub edit: TextEdit,
    pub search: Search,
    /// the texts each row shows, read when the bar opens and as rows change
    shown: Vec<Vec<String>>,
    /// opened on words given to it: its first match is shown as soon as there is one
    seeded: bool,
}

impl Find {
    /// Whether a row shows other texts than those searched.
    pub fn read_otherwise(&self, index: usize, now: impl FnOnce() -> Vec<String>) -> bool {
        self.shown.get(index).is_some_and(|read| *read != now())
    }
}

/// Takes the search to the list shown now in place of another of the same session: its bar and its words are the
/// session's, and it starts again at the latest match.
pub(super) fn carry(app: &mut Snowkite, from: &Spot, to: &Spot) {
    if from == to {
        return;
    }
    let Some(edit) = app.thread.views.get_mut(from).and_then(|view| view.find.take()).map(|find| find.edit) else { return };
    let Some(view) = app.thread.views.get_mut(to) else { return };
    view.find = Some(Find { edit, seeded: true, ..Find::default() });
    reread(app, to, 0);
    if let Some(find) = app.thread.find_mut(to) {
        find.search.seek(&find.edit.text, &find.shown);
    }
}

/// Follows what was drawn: another thread of the session, a row that unfolded or folded, a first match to show. True
/// when the view changed.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let drawn = app.thread.drawn.borrow();
    let left: Vec<(Spot, Spot)> = app
        .thread
        .views
        .iter()
        .filter(|(_, view)| view.find.is_some())
        .filter_map(|(spot, _)| Some((spot.clone(), drawn.get(&spot.session)?.clone())))
        .filter(|(from, to)| from != to)
        .collect();
    drop(drawn);
    let other = app.thread.reread.take();
    let changed = !left.is_empty() || !other.is_empty();
    for (from, to) in left {
        carry(app, &from, &to);
    }
    for (spot, index) in other {
        let plan = list::plan(app, &spot);
        if index >= plan.count() {
            continue;
        }
        let now = rows::texts(app, &spot, &plan, index);
        if let Some(find) = app.thread.find_mut(&spot).filter(|find| index < find.shown.len()) {
            find.shown[index] = now;
            find.search.read(index, &find.shown);
        }
    }
    let seeded: Vec<Spot> = app.thread.views.iter().filter(|(_, view)| view.find.as_ref().is_some_and(|find| find.seeded)).map(|(spot, _)| spot.clone()).collect();
    for spot in seeded {
        settle(app, &spot, tx);
    }
    changed
}

/// Brings the search up to date: the rows from `from` on changed.
pub(super) fn reread(app: &mut Snowkite, spot: &Spot, from: usize) {
    let Some(read) = app.thread.find(spot).map(|find| find.shown.len()) else { return };
    let plan = list::plan(app, spot);
    // the task of an agent, above its entries, never changes
    let from = (from + plan.brief()).min(plan.count()).min(read);
    let fresh: Vec<_> = (from..plan.count()).map(|index| rows::texts(app, spot, &plan, index)).collect();
    if let Some(find) = app.thread.find_mut(spot) {
        find.shown.truncate(from);
        find.shown.extend(fresh);
        find.search.read(from, &find.shown);
    }
}

/// The bar was asked for, or closed, from elsewhere: the menu of the session, the search of everything.
pub(super) fn asked(app: &mut Snowkite, tx: &mut Tx) {
    let Some(id) = app.state.opened().map(str::to_owned) else { return };
    let spot = super::drawn(app, &id);
    let ui = app.state.desk.ui();
    if ui.search_open {
        let seed = ui.search_seed.clone();
        open(app, &spot, Some(seed).filter(|seed| !seed.is_empty()), tx);
    } else if app.thread.find(&spot).is_some() {
        close(app, &spot, tx);
    }
}

/// What the others know of the bar: whether that of the session that has the keyboard is open.
fn tell(app: &mut Snowkite, spot: &Spot, open: bool, tx: &mut Tx) {
    if app.state.opened() == Some(&spot.session) && app.state.desk.ui().search_open != open {
        app.act(tx, |desk| desk.open_search(open, ""));
    }
}

/// Opens the bar, or goes back to it: the words already there are selected, to be typed over.
pub(super) fn open(app: &mut Snowkite, spot: &Spot, seed: Option<String>, tx: &mut Tx) {
    if app.thread.find(spot).is_none() {
        app.thread.views.entry(spot.clone()).or_default().find = Some(Find::default());
        reread(app, spot, 0);
        tell(app, spot, true, tx);
    }
    if let Some(find) = app.thread.find_mut(spot) {
        if let Some(seed) = seed {
            find.edit = TextEdit::new(seed);
            find.search.seek(&find.edit.text, &find.shown);
            find.seeded = true;
        }
        let end = find.edit.text.len();
        find.edit.set_selection(0, end);
    }
    tx.focus_in(format!("s-{}", spot.session), "query", false);
    settle(app, spot, tx);
}

pub(super) fn close(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    if let Some(view) = app.thread.views.get_mut(spot) {
        view.find = None;
    }
    tell(app, spot, false, tx);
}

/// Shows the match of the words the bar was opened on, once the conversation is there.
pub(super) fn settle(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    let found = app.thread.find_mut(spot).is_some_and(|find| find.seeded && find.search.current().is_some());
    if found {
        if let Some(find) = app.thread.find_mut(spot) {
            find.seeded = false;
        }
        reveal(app, spot, tx);
    }
}

/// Brings the match in view to the middle of the conversation, building its row if it is far away, and unfolding what
/// hides it.
fn reveal(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    let Some(found) = app.thread.find(spot).and_then(|find| find.search.current()).cloned() else { return };
    let plan = list::plan(app, spot);
    if let Some(item) = rows::folded_at(app, spot, &plan, &found) {
        app.thread.open.insert((spot.session.clone(), item));
    }
    tx.scroll_center_in(spot.list(), format!("{}/found", plan.key(app, spot, found.row)));
}

fn typed(app: &mut Snowkite, spot: &Spot, tx: &mut Tx) {
    if let Some(find) = app.thread.find_mut(spot) {
        find.search.seek(&find.edit.text, &find.shown);
        find.seeded = false;
    }
    reveal(app, spot, tx);
}

fn step(app: &mut Snowkite, spot: &Spot, forward: bool, tx: &mut Tx) {
    if let Some(find) = app.thread.find_mut(spot) {
        find.search.step(forward);
    }
    reveal(app, spot, tx);
}

/// The bar over the conversation, when it is open.
pub(super) fn bar(app: &Snowkite, spot: &Spot) -> Option<El> {
    let find = app.thread.find(spot)?;
    let bar = SearchBar { key: "find", label: t().session.search.label, edit: &find.edit, position: find.search.position() };
    let (edited, asked) = (spot.clone(), spot.clone());
    let act = move |app: &mut Snowkite, act: Act, tx: &mut Tx| match act {
        Act::Typed => typed(app, &asked, tx),
        Act::Next => step(app, &asked, true, tx),
        Act::Previous => step(app, &asked, false, tx),
        Act::Close => close(app, &asked, tx),
    };
    Some(bar.build(&app.look.theme, move |app| app.thread.find_mut(&edited).map(|find| &mut find.edit), act))
}
