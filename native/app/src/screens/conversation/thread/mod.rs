//! The conversation of each session shown (`src/command/Feed.tsx`): a list that follows its end, one row for each thing
//! said or done, the thread of each of its agents, and the search over it.
//!
//! Only the rows in view are built. Each conversation keeps its own place, search and selection.

mod back;
mod files;
mod find;
mod list;
mod rows;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use rune::{Cx, El, Key, KeyEvent, Tx, col};
use snowkite_core::protocol::{SentFile, Session, SessionState};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::labels::is_running;
use snowkite_core::state::thread::feed::{Subagent, SubagentStatus, thread_of};
use snowkite_core::state::workspace::left_off;
use snowkite_core::state::{Change, Kind, Row, desk, store, thread};

use crate::screens::window::out;
use crate::{Panel, Place, Snowkite};
use find::Find;

pub use files::{given, page_title, published};
pub use list::{Sources, copied_across, copy_selected, heard, noted, one_author, scroll_key, to_end};
pub use rows::{agent_face, agent_title, clock};

/// Who the session's own agent is, as the server names those who write.
const MAIN: &str = "chef";

/// A list one reads: the conversation of a session, or what one of its agents said and did.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Spot {
    session: String,
    agent: Option<String>,
}

impl Spot {
    fn new(session: &str, agent: Option<&str>) -> Self {
        Self { session: session.to_owned(), agent: agent.map(str::to_owned) }
    }

    /// The key of its list, which opens at its end the first time it is drawn.
    fn list(&self) -> String {
        match &self.agent {
            Some(agent) => format!("feed-{}-{agent}", self.session),
            None => format!("feed-{}", self.session),
        }
    }

    /// Who writes there, as the server names them.
    fn who(&self) -> &str {
        self.agent.as_deref().unwrap_or(MAIN)
    }
}

/// A row, by its place among the entries of the thread.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
    entry: usize,
    /// the item it starts with
    item: u64,
    /// its own for as long as it is there, whatever comes before it: its key
    name: u32,
}

/// Where one list is read.
#[derive(Default)]
struct View {
    lines: Vec<Line>,
    /// the entries of an agent's thread; the state has those of the conversation
    entries: Vec<Row>,
    next: u32,
    /// changes when a name of `lines` does
    version: u64,
    /// the name kept for the message being written, which the message takes when it is said
    draft: Option<u32>,
    /// a message was being written the last time one looked, and what was said last before it was
    writing: bool,
    after: Option<u64>,
    /// scrolled away from the end, by the user or because the message being written no longer fits
    away: bool,
    /// the message being written that was put at the top, to be read as it grows: once for each, so that going back down
    /// follows it again
    held: Option<u32>,
    /// it was asked to stay there
    holding: bool,
    /// there is more than a glimpse hidden under what is shown
    below: bool,
    /// what came since the user went away, by the items
    unread: Vec<u64>,
    /// the last item there ever was: one before it that comes back is not new
    last: u64,
    /// where it was left, until its rows are there to go back to
    returning: Option<left_off::Place>,
    /// what the session let the thread offer the last time: undoing a rewind, other versions of its last answer
    offers: back::Offers,
    /// how tall the list is on the screen
    height: f32,
    find: Option<Find>,
}

/// What the pointer selected and copied by itself, said where it was let go.
struct Copied {
    at: (f32, f32),
    window: Option<String>,
    until: f64,
}

#[derive(Default)]
pub struct Thread {
    views: HashMap<Spot, View>,
    /// the agent whose thread is shown in place of the conversation, by session
    agents: HashMap<String, String>,
    /// what is drawn of each session: the search is of that
    drawn: RefCell<HashMap<String, Spot>>,
    /// the sessions whose agents another screen shows by itself
    elsewhere: RefCell<HashSet<String>>,
    /// what the user unfolded: the session and the item
    open: HashSet<(String, u64)>,
    /// rows whose texts are no longer those the search read: something in them was unfolded or folded
    reread: RefCell<HashSet<(Spot, usize)>>,
    /// drawn before their view was made: made at the next frame
    wanted: RefCell<Vec<Spot>>,
    /// the windows where a list came to its end or left it: drawn at the next frame
    moved: HashSet<Option<String>>,
    /// the time shown by what is under way, and the second each window last drew
    now: f64,
    ticked: HashMap<Option<String>, i64>,
    /// where the pointer is, and whether it is selecting
    pointer: (f32, f32),
    dragging: bool,
    copied: Option<Copied>,
}

/// The session, when it is still there.
fn session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// The name of a session, as what it says is signed.
fn speaker(app: &Snowkite, id: &str) -> String {
    session(app, id).map(|session| display_name(&session.name, session.title.as_deref()).to_owned()).unwrap_or_default()
}

/// At work on a turn, and not waiting for the user.
fn working(app: &Snowkite, id: &str) -> bool {
    session(app, id).is_some_and(|session| is_running(session) && session.state != SessionState::Perm)
}

/// The card of one of a session's agents.
fn card<'a>(app: &'a Snowkite, session: &str, agent: &str) -> Option<&'a Subagent> {
    app.state.items(session).iter().rev().find_map(|item| match &item.kind {
        Kind::Subagent(card) if card.agent_id == agent => Some(&**card),
        _ => None,
    })
}

/// The agent whose thread is shown in place of the conversation of this session, for its tabs.
pub fn shown_agent<'a>(app: &'a Snowkite, session: &str) -> Option<&'a Subagent> {
    card(app, session, app.thread.agents.get(session)?)
}

/// Shows the thread of one of a session's agents in place of its conversation; none goes back to it.
pub fn show_agent(app: &mut Snowkite, session: &str, agent: Option<&str>) {
    let before = app.thread.agents.get(session).cloned();
    if before.as_deref() == agent {
        return;
    }
    match agent {
        Some(agent) => app.thread.agents.insert(session.to_owned(), agent.to_owned()),
        None => app.thread.agents.remove(session),
    };
    // another thread is read from its end
    for spot in [Spot::new(session, before.as_deref()), Spot::new(session, agent)] {
        if let Some(view) = app.thread.views.get_mut(&spot) {
            (view.away, view.held, view.below, view.unread) = (false, None, false, vec![]);
        }
    }
    let (left, spot) = (Spot::new(session, before.as_deref()), Spot::new(session, agent));
    app.thread.views.remove(&spot);
    follow(app, &spot, 0);
    find::carry(app, &left, &spot);
}

/// What is shown of a session: its conversation, or the thread of the agent chosen.
fn spot_of(app: &Snowkite, session: &str) -> Spot {
    Spot::new(session, shown_agent(app, session).map(|card| card.agent_id.as_str()))
}

/// What is drawn of a session, by this screen or the one that shows an agent.
fn drawn(app: &Snowkite, session: &str) -> Spot {
    app.thread.drawn.borrow().get(session).cloned().unwrap_or_else(|| spot_of(app, session))
}

impl Thread {
    fn view(&self, spot: &Spot) -> Option<&View> {
        self.views.get(spot)
    }

    fn find(&self, spot: &Spot) -> Option<&Find> {
        self.views.get(spot)?.find.as_ref()
    }

    fn find_mut(&mut self, spot: &Spot) -> Option<&mut Find> {
        self.views.get_mut(spot)?.find.as_mut()
    }

    /// Forgets what is no longer shown.
    fn keep(&mut self, held: &[String]) {
        let kept = |session: &String| held.contains(session);
        self.views.retain(|spot, _| kept(&spot.session));
        self.agents.retain(|session, _| kept(session));
        self.open.retain(|(session, _)| kept(session));
        self.drawn.get_mut().retain(|session, _| kept(session));
    }
}

/// The entries a list is made of.
fn entries<'a>(app: &'a Snowkite, spot: &Spot) -> &'a [Row] {
    if spot.agent.is_none() {
        return app.state.rows(&spot.session);
    }
    app.thread.view(spot).map_or(&[], |view| &view.entries)
}

/// What counts as new under what is read: what was said or asked, not the actions.
fn counts_as_news(app: &Snowkite, session: &str, row: &Row) -> bool {
    match row {
        Row::Pictures(_) => true,
        Row::Tools(_) | Row::Action(_) => false,
        Row::Item(at) => !matches!(app.state.items(session)[*at].kind, Kind::User { .. } | Kind::Turn { .. } | Kind::Shell(_) | Kind::Tool(_)),
    }
}

/// Whether an entry is drawn at all.
fn is_shown(app: &Snowkite, session: &str, row: &Row) -> bool {
    let Row::Item(at) = row else { return true };
    match &app.state.items(session)[*at].kind {
        Kind::Turn { ok, stopped, .. } if *ok || *stopped => says_turns(app) || back::versions_at(app, session, app.state.items(session)[*at].id).is_some(),
        Kind::Rewound { .. } => back::undoable(app, session) == Some(app.state.items(session)[*at].id),
        _ => true,
    }
}

/// Whether the settings show how long a turn took.
fn says_turns(app: &Snowkite) -> bool {
    app.state.store.preferences().and_then(|preferences| preferences.turn_duration).unwrap_or(true)
}

/// Brings a list up to date: the entries from `from` on changed. True when the user said something new.
fn follow(app: &mut Snowkite, spot: &Spot, from: usize) -> bool {
    let mut view = app.thread.views.remove(spot).unwrap_or_default();
    let mut from = from;
    if let Some(agent) = &spot.agent {
        let detailed = app.state.store.preferences().and_then(|preferences| preferences.detailed_actions).unwrap_or(false);
        view.entries = thread_of(app.state.items(&spot.session), Some(agent), detailed);
        from = 0;
    }
    let entries = if spot.agent.is_some() { &view.entries[..] } else { app.state.rows(&spot.session) };
    let items = app.state.items(&spot.session);
    let start = view.lines.partition_point(|line| line.entry < from);
    let before = view.lines.split_off(start);
    let first = view.next == 0;
    let mut known: HashMap<u64, u32> = before.iter().map(|line| (line.item, line.name)).collect();
    let mut sent = false;
    for (entry, row) in entries.iter().enumerate().skip(from) {
        if !is_shown(app, &spot.session, row) {
            continue;
        }
        let item = &items[row.first()];
        let name = known.remove(&item.id).unwrap_or_else(|| {
            let new = item.id > view.last;
            let said = new && matches!(&item.kind, Kind::Assistant { agent, .. } if *agent == spot.agent);
            // the message takes the place of what was shown of it: nothing blinks and a selection stays
            let replaced = view.draft.take_if(|_| said);
            sent |= new && matches!(item.kind, Kind::User { .. });
            // one that was being read as it grew is no news
            if new && view.away && counts_as_news(app, &spot.session, row) && (replaced.is_none() || replaced != view.held) {
                view.unread.push(item.id);
            }
            replaced.unwrap_or_else(|| {
                view.next += 1;
                view.next - 1
            })
        });
        view.lines.push(Line { entry, item: item.id, name });
    }
    if before != view.lines[start..] {
        view.version += 1;
    }
    if !known.is_empty() {
        // what was cut is no longer to be read
        view.unread.retain(|id| view.lines.iter().any(|line| line.item == *id));
    }
    view.last = items.iter().map(|item| item.id).max().unwrap_or(0).max(view.last);
    view.offers = back::offers(app, &spot.session);
    app.thread.views.insert(spot.clone(), view);
    if first {
        // it may be opened while a message is written
        name_draft(app, spot);
    }
    find::reread(app, spot, start);
    // what was there when the conversation opened is no new message
    sent && !first
}

/// Gives the message that starts to be written its name. One that is taken up again, the server having gone in the
/// middle, keeps its own: the user, a notice or the end of a turn came since when it is another one.
fn name_draft(app: &mut Snowkite, spot: &Spot) {
    let writing = app.state.store.writing_by(&spot.session, spot.who()).is_some();
    let starts = |view: &View| writing && (!view.writing || view.draft.is_none());
    if !app.thread.view(spot).is_some_and(starts) {
        if let Some(view) = app.thread.views.get_mut(spot) {
            view.writing = writing;
        }
        return;
    }
    let ends = |kind: &Kind| matches!(kind, Kind::User { .. } | Kind::Turn { .. } | Kind::Notice(_) | Kind::Permission(_));
    let after = app.state.items(&spot.session).iter().rev().find(|item| ends(&item.kind)).map(|item| item.id);
    let Some(view) = app.thread.views.get_mut(spot) else { return };
    view.writing = true;
    if view.draft.is_none() || view.after != after {
        view.draft = Some(view.next);
        view.next += 1;
        view.holding = false;
    }
    view.after = after;
}

/// Every list drawn of a session.
fn spots(app: &Snowkite, session: &str) -> Vec<Spot> {
    app.thread.views.keys().filter(|spot| spot.session == session).cloned().collect()
}

/// Every list drawn made again: a preference says which entries are shown.
fn refollow(app: &mut Snowkite) {
    for spot in app.thread.views.keys().cloned().collect::<Vec<_>>() {
        follow(app, &spot, 0);
    }
}

/// What ticks: a turn or an agent at work.
fn ticks(app: &Snowkite) -> bool {
    app.thread.views.keys().any(|spot| {
        spot.agent.is_none()
            && (working(app, &spot.session)
                || session(app, &spot.session).is_some_and(is_running)
                    && app.state.items(&spot.session).iter().rev().take(200).any(|item| matches!(&item.kind, Kind::Subagent(card) if card.status == SubagentStatus::Working)))
    })
}

impl Place for Thread {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        list::copied(app, cx)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            // the search is of the conversation left behind: it closes with it
            Change::Desk(desk::Change::Shown) => {
                let held = app.state.desk.held().to_vec();
                back::leave(app, &held, tx);
                app.thread.keep(&held);
                for id in &held {
                    let spot = Spot::new(id, None);
                    if app.thread.view(&spot).is_none() {
                        follow(app, &spot, 0);
                        back::come_back(app, &spot, tx);
                    }
                }
            }
            Change::Desk(desk::Change::Search) => find::asked(app, tx),
            Change::Thread(thread::Change::Rows(id, from)) => {
                if app.thread.view(&Spot::new(id, None)).is_none() && app.state.desk.held().contains(id) {
                    follow(app, &Spot::new(id, None), 0);
                }
                for spot in spots(app, id) {
                    // asked before reading: the new message may hold the first match
                    let looking = app.thread.find(&spot).is_some_and(|find| find.search.current().is_some());
                    // a message of the user's own brings the view back down, unless a match is being looked at
                    if follow(app, &spot, *from) && !looking {
                        tx.scroll_to_bottom(spot.list());
                    }
                    back::find_place(app, &spot, tx);
                    find::settle(app, &spot, tx);
                }
            }
            Change::Store(store::Change::Session(_) | store::Change::Sessions) => {
                let other: Vec<Spot> = app.thread.views.iter().filter(|(spot, view)| view.offers != back::offers(app, &spot.session)).map(|(spot, _)| spot.clone()).collect();
                for spot in other {
                    follow(app, &spot, 0);
                }
            }
            Change::Store(store::Change::Writing(id)) => {
                for spot in spots(app, id) {
                    name_draft(app, &spot);
                    let lines = app.thread.view(&spot).map_or(0, |view| view.lines.len());
                    find::reread(app, &spot, lines);
                }
            }
            Change::Store(store::Change::Preferences) => refollow(app),
            _ => {}
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let window = tx.window_key().map(str::to_owned);
        let mut changed = app.thread.moved.remove(&window);
        // the thread of an agent was chosen in the tabs: the one chosen here gives way to it
        for session in app.thread.elsewhere.take() {
            app.thread.agents.remove(&session);
        }
        for spot in app.thread.wanted.take() {
            if app.thread.view(&spot).is_none() {
                follow(app, &spot, 0);
                changed = true;
            }
        }
        changed |= find::follow(app, tx);
        if ticks(app) {
            let at = tx.unix_ms();
            if app.thread.ticked.insert(window, at / 1000) != Some(at / 1000) {
                app.thread.now = at as f64;
                changed = true;
            }
            tx.wake_after(Duration::from_millis((1000 - at.rem_euclid(1000)) as u64));
        }
        if app.thread.copied.as_ref().is_some_and(|copied| now >= copied.until) {
            app.thread.copied = None;
            changed = true;
        }
        changed
    }

    /// The search shortcut, and Escape to close its bar, for the conversation that has the keyboard.
    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        if app.part.is_some() {
            return false;
        }
        let Some(id) = out::shown_in(app, tx.window_key()).or(app.state.opened()).map(str::to_owned) else { return false };
        let spot = drawn(app, &id);
        match event.key {
            Key::Command('f') => find::open(app, &spot, None, tx),
            Key::Escape if app.thread.find(&spot).is_some() => find::close(app, &spot, tx),
            _ => return false,
        }
        true
    }
}

pub fn go_to_ask(session: &str, down: bool, tx: &mut Tx) {
    let spot = Spot::new(session, None);
    let list = spot.list();
    tx.read_anchors(format!("{list}/rows"), 1, move |app: &mut Snowkite, anchors, tx| {
        let top = anchors.first().and_then(|anchor| Some((anchor.key.strip_prefix("row-")?.parse::<u32>().ok()?, anchor.local_offset)));
        let Some(view) = app.thread.view(&spot) else { return };
        let items = app.state.items(&spot.session);
        let asks = |line: &&Line| items.binary_search_by_key(&line.item, |item| item.id).is_ok_and(|at| matches!(items[at].kind, Kind::User { .. }));
        let at = top.and_then(|(name, _)| view.lines.iter().position(|line| line.name == name)).unwrap_or(if down { view.lines.len() } else { 0 });
        let into = top.is_some_and(|(_, offset)| offset > NEAR);
        let found = if down {
            view.lines.get(at + 1..).unwrap_or_default().iter().find(asks)
        } else {
            view.lines[..(at + usize::from(into)).min(view.lines.len())].iter().rev().find(asks)
        };
        match found {
            Some(line) => tx.scroll_key_to(format!("{list}/rows/row-{}", line.name), 0.0),
            None if down => tx.scroll_to_bottom(list.clone()),
            None => tx.scroll_to_instant(list.clone(), 0.0, 0.0),
        }
    });
}

const NEAR: f64 = 8.0;

impl Panel for Thread {
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let spot = spot_of(app, id);
        let back = spot.agent.is_some().then(|| list::back(app, id));
        // the same elements around the list whether there is a way back or not
        col().w_full().grow(1.0).min_h(0.0).child(col().w_full().children(back)).child(list::feed(app, &spot, cx))
    }
}

/// A file a session sent, shown in its conversation and in the room of a run: `key` is its own on the screen.
pub fn sent(app: &Snowkite, key: &str, session: &str, file: &SentFile, caption: &str) -> El {
    files::sent(app, key, session, file, caption, None)
}

/// The thread of one of a session's own agents.
pub fn agent(app: &Snowkite, session: &str, agent: &str, cx: &mut Cx<Snowkite>) -> El {
    if app.thread.agents.contains_key(session) {
        app.thread.elsewhere.borrow_mut().insert(session.to_owned());
    }
    list::feed(app, &Spot::new(session, Some(agent)), cx)
}
