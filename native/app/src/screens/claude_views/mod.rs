//! Claude's own panels: tools, context, usage (`src/command/ClaudeViews.tsx`). Claude Code answers /mcp, /context and
//! /usage with a line of text, or not at all: Snowkite asks it for them.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use rune::{Cx, El, TextStyle, Tx, col, el, text};
use snowkite_core::help::format::Locale;
use snowkite_core::protocol::{self, InspectView, Inspection, McpAction, McpState, Message, Session};
use snowkite_core::state::desk::PanelView;
use snowkite_core::state::list::labels::locale;
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::reach_of;
use snowkite_core::state::{Change, desk};
use snowkite_core::words::t;

use crate::kit::frames::PanelFrame;
use crate::kit::over;
use crate::screens::shared::marks::can;
use crate::screens::window::out::shown_in;
use crate::theme::{Theme, sizes};
use crate::{Panel, Place, Snowkite};

mod context;
mod mcp;
mod usage;

pub use context::meter;

#[cfg(test)]
mod tests;

/// The server stops waiting for Claude Code after as long.
const SILENT: Duration = Duration::from_secs(60);
/// How often the servers are read again while one connects or waits for a sign-in, and for how long at most.
const AGAIN: Duration = Duration::from_secs(2);
const AGAIN_FOR: Duration = Duration::from_secs(120);
const MINUTE: Duration = Duration::from_secs(60);

#[cfg(not(test))]
fn clock() -> Instant {
    Instant::now()
}
#[cfg(test)]
use tests::clock;

#[derive(Default)]
pub struct ClaudeViews {
    kept: HashMap<String, Kept>,
    open: Option<Meter>,
}

/// The meter whose panel is open, and the window it is in.
struct Meter {
    session: String,
    window: Option<String>,
    /// when its limits are told again: they free up by themselves
    due: Instant,
}

/// What is known of a session some window draws.
#[derive(Default)]
struct Kept {
    turns: u64,
    /// none while its computer is not there
    reach: Option<u64>,
    /// the panel shown
    view: Option<InspectView>,
    /// what is not answered yet
    asked: HashMap<InspectView, Asked>,
    /// the server something is done to
    working: Option<(String, McpAction)>,
    /// the servers a sign-in was opened for
    signing: HashSet<String>,
    /// since when the servers are read again and again, and the next time
    again: Option<(Instant, Instant)>,
}

struct Asked {
    since: Instant,
    /// the time to say that nobody answers has come, and was drawn
    told: bool,
}

impl Asked {
    fn now() -> Self {
        Self { since: clock(), told: false }
    }
}

fn session<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn reach(app: &Snowkite, session: &Session) -> Option<u64> {
    let store = &app.state.store;
    (store.connection() == Connection::Live).then(|| reach_of(store, session.machine.as_deref())).flatten()
}

fn panel(app: &Snowkite, id: &str) -> Option<InspectView> {
    match app.state.desk.ui().panel(id) {
        PanelView::Inspect(view) => Some(view),
        _ => None,
    }
}

fn answer<'a, T>(app: &'a Snowkite, id: &str, pick: impl Fn(&'a Inspection) -> Option<T>) -> Option<T> {
    app.state.desk.ui().inspections.get(id)?.iter().find_map(pick)
}

/// Claude Code was asked for this a minute ago, and says nothing.
fn silent(app: &Snowkite, id: &str, view: &InspectView) -> bool {
    let asked = app.claude_views.kept.get(id).and_then(|kept| kept.asked.get(view));
    asked.is_some_and(|asked| clock().duration_since(asked.since) >= SILENT)
}

/// The words of the server for it, which the page only has in a toast.
fn too_long(locale: Locale) -> &'static str {
    match locale {
        Locale::Fr => "Claude Code a mis trop de temps à répondre.",
        Locale::En => "Claude Code took too long to answer.",
    }
}

/// Asks for a view, by the user or not. What someone looks at is waited for from now on.
fn ask(app: &mut Snowkite, id: &str, view: InspectView, tx: &mut Tx) -> bool {
    let sent = app.act(tx, |desk| desk.inspect(id, view.clone()));
    let looked_at = panel(app, id).as_ref() == Some(&view) || app.claude_views.open.as_ref().is_some_and(|open| open.session == id);
    if let Some(kept) = app.claude_views.kept.get_mut(id).filter(|_| sent && looked_at) {
        kept.asked.entry(view).or_insert_with(Asked::now);
        tx.wake_after(SILENT);
    }
    sent
}

/// Asked by the user: it is waited for anew.
fn refresh(app: &mut Snowkite, id: &str, view: InspectView, tx: &mut Tx) {
    if ask(app, id, view.clone(), tx)
        && let Some(kept) = app.claude_views.kept.get_mut(id)
    {
        kept.asked.insert(view, Asked::now());
    }
}

/// Follows the sessions the windows draw: another panel, a turn that ended, their computer gone or back.
fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let held = app.state.desk.held().to_vec();
    app.claude_views.kept.retain(|id, _| held.contains(id));
    if app.claude_views.open.as_ref().is_some_and(|open| !held.contains(&open.session)) {
        app.claude_views.open = None;
    }
    for id in held {
        let Some(session) = session(app, &id) else { continue };
        let (turns, reach, view) = (session.turns, reach(app, session), panel(app, &id));
        let metered = has_meter(app, session);
        let known = app.claude_views.kept.contains_key(&id);
        let kept = app.claude_views.kept.entry(id.clone()).or_insert_with(|| Kept { turns, reach, ..Kept::default() });
        if kept.view != view {
            // the state asked for it as it showed it
            let asked = view.clone().map(|view| (view, Asked::now())).into_iter().collect();
            *kept = Kept { turns: kept.turns, reach: kept.reach, view, asked, ..Kept::default() };
            tx.wake_after(SILENT);
        }
        let mut asks = vec![];
        if kept.reach != reach {
            // what was asked of a computer that went has no answer; what was done to a server is read, not done again
            if kept.working.take().is_some() {
                kept.asked.insert(InspectView::Mcp, Asked::now());
            }
            if reach.is_some() {
                asks.extend(kept.asked.drain().map(|(view, _)| view));
            }
            kept.reach = reach;
        }
        if known && kept.turns != turns && reach.is_some() {
            asks.extend(kept.view.clone());
            asks.extend(metered.then_some(InspectView::Context));
        }
        kept.turns = turns;
        let mut once = HashSet::new();
        for view in asks.into_iter().filter(|view| once.insert(view.clone())) {
            ask(app, &id, view, tx);
        }
    }
}

/// Whether the message box of this session has a meter.
fn has_meter(app: &Snowkite, session: &Session) -> bool {
    can(&app.state.store, "inspect", session.machine.as_deref()) && session.context.as_ref().is_some_and(|context| context.max > 0)
}

/// Whether this window is the one that draws the session.
fn here(app: &Snowkite, window: Option<&str>, id: &str) -> bool {
    match shown_in(app, window) {
        Some(own) => own == id,
        None => app.state.desk.shown().iter().any(|shown| shown == id),
    }
}

/// The servers are read again while one connects or waits for a sign-in, for a while. Gives when the next time is.
fn again(app: &mut Snowkite, id: &str, now: Instant, tx: &mut Tx) -> Option<Instant> {
    let servers = answer(app, id, mcp::servers);
    let kept = app.claude_views.kept.get(id)?;
    let waits = |server: &protocol::McpServer| server.state == McpState::Pending || server.state == McpState::NeedsAuth && kept.signing.contains(&server.name);
    let waiting = kept.view == Some(InspectView::Mcp) && servers.is_some_and(|servers| servers.iter().any(waits));
    let there = kept.reach.is_some();
    // one that is not answered yet is enough
    let unanswered = kept.asked.contains_key(&InspectView::Mcp) && !silent(app, id, &InspectView::Mcp);
    let kept = app.claude_views.kept.get_mut(id)?;
    if !waiting {
        kept.again = None;
        return None;
    }
    let (since, next) = kept.again.get_or_insert((now, now + AGAIN));
    if now.duration_since(*since) >= AGAIN_FOR {
        return None;
    }
    let due = *next <= now;
    if due {
        *next = now + AGAIN;
    }
    let next = *next;
    if due && there && !unanswered {
        ask(app, id, InspectView::Mcp, tx);
    }
    Some(next)
}

impl Place for ClaudeViews {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let open = app.claude_views.open.as_ref().filter(|open| open.window.as_deref() == cx.window_key())?;
        // the message box draws the button, and its panel is drawn here, over the whole window
        let mut layer = vec![];
        drop(context::with_panel(app, &open.session, cx, &mut layer));
        (!layer.is_empty()).then(|| over(el(), layer).absolute(0.0, 0.0).w_full().h_full())
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if matches!(change, Change::Desk(desk::Change::Views | desk::Change::Shown | desk::Change::Out) | Change::Store(_)) {
            follow(app, tx);
        }
    }

    fn heard(app: &mut Snowkite, message: &str, _: &mut Tx) {
        if app.claude_views.kept.is_empty() {
            return;
        }
        if let Some(Message::Inspection { session_id, inspection }) = protocol::parse(message)
            && let Some(kept) = app.claude_views.kept.get_mut(&session_id)
        {
            let view = match inspection {
                Inspection::Mcp { .. } => InspectView::Mcp,
                Inspection::Context { .. } => InspectView::Context,
                Inspection::Usage { .. } => InspectView::Usage,
                Inspection::Other => return,
            };
            if view == InspectView::Mcp {
                kept.working = None;
            }
            kept.asked.remove(&view);
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let now = clock();
        let window = tx.window_key().map(str::to_owned);
        let mut changed = false;
        let mut dues = vec![];
        let ids: Vec<String> = app.claude_views.kept.keys().filter(|id| here(app, window.as_deref(), id)).cloned().collect();
        for id in ids {
            dues.extend(again(app, &id, now, tx));
            for asked in app.claude_views.kept.get_mut(&id).into_iter().flat_map(|kept| kept.asked.values_mut()).filter(|asked| !asked.told) {
                asked.told = asked.since + SILENT <= now;
                changed |= asked.told;
                dues.push(asked.since + SILENT);
            }
        }
        if let Some(open) = app.claude_views.open.as_mut().filter(|open| open.window == window) {
            if open.due <= now {
                open.due = now + MINUTE;
                changed = true;
            }
            dues.push(open.due);
        }
        if let Some(due) = dues.into_iter().filter(|due| *due > now).min() {
            tx.wake_after(due - now);
        }
        changed
    }
}

impl Panel for ClaudeViews {
    /// The panel asked of this session.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let (Some(session), Some(view)) = (session(app, id), panel(app, id)) else { return el() };
        let words = &t().session;
        let (name, asking, answered) = match view {
            InspectView::Mcp => (words.mcp.label, words.mcp.asking, answer(app, id, mcp::servers).map(|servers| mcp::draw(app, session, servers, cx))),
            InspectView::Context => (words.context.label, words.context.asking, answer(app, id, context::usage).map(|usage| context::draw(app, id, usage))),
            InspectView::Usage => (words.usage.label, words.usage.asking, answer(app, id, usage::report).map(|report| usage::draw(app, id, report))),
            InspectView::Other(_) => return el(),
        };
        let (summary, body) = answered.unwrap_or_else(|| (asking.to_owned(), el()));
        let summary = if silent(app, id, &view) { too_long(locale()).to_owned() } else { summary };
        let (back, again) = (id.to_owned(), id.to_owned());
        PanelFrame::new(&format!("views-{id}"), name, &summary)
            .back(move |app: &mut Snowkite, tx: &mut Tx| leave(app, &back, tx))
            .refresh_named(words.panel.ask_again, move |app: &mut Snowkite, tx: &mut Tx| refresh(app, &again, view.clone(), tx))
            // a little more room around it than beside a conversation, as on the page
            .build(col().w_full().px(4.0).pb(12.0).child(body), &app.look.theme)
    }
}

/// Back to the conversation.
fn leave(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    app.act(tx, |desk| desk.set_panel(id, PanelView::Thread));
}

fn heading(words: &str, theme: &Theme) -> El {
    text(words.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(18.0)).color(theme.colors.text_muted).wrap().w_full().role("heading")
}

fn note(words: String, theme: &Theme) -> El {
    text(words).font(sizes::SMALL).color(theme.colors.text_muted).wrap().w_full()
}
