//! The window of one session: its head, its conversation and its message box, a panel in their place or beside them, and
//! its terminal at the bottom. A session of a pipeline shows its group's room first.

use std::collections::HashMap;

use atrium_core::protocol::{ClientMessage, Session, TeamRun};
use atrium_core::rules::js;
use atrium_core::rules::providers::{Capability, provider_can};
use atrium_core::rules::session_names::display_name;
use atrium_core::state::desk::{PanelView, TeamView};
use atrium_core::state::list::machines::{reach_of, window_asks};
use atrium_core::state::store::Connection;
use atrium_core::state::teams::graph::LEAD;
use atrium_core::state::thread::diff::changes_message;
use atrium_core::state::thread::feed::{Subagent, SubagentStatus, last_new_page, published_pages};
use atrium_core::state::workspace::computer::has_computer_tab;
use atrium_core::state::{Change, Kind, desk, thread};
use atrium_core::words::t;
use rune::{Cx, El, PointerButton, PointerEvent, Shadow, TextEdit, Tx, col, el, row};
use serde_json::{Value, json};

use crate::kit::buttons::{Button, Tone};
use crate::kit::frames::ResizeHandle;
use crate::screens::composer::r#box::{self as message_box, MessageBox};
use crate::screens::conversation::{blocks, thread as conversation};
use crate::screens::pipelines::{graph, room};
use crate::screens::shared::marks::{can, machine_away_line};
use crate::screens::window::out;
use crate::screens::{browser, changes, claude_views, computer, files, pages, questions, terminal};
use crate::theme::sizes;
use crate::{Atrium, Panel, Place, icons};

mod chips;
mod head;
mod leave;
mod tabs;

pub use chips::chips;

#[cfg(test)]
mod tests;

/// Narrower, a session shows its conversation or a panel, not both.
const ROOMY: f32 = 840.0;
/// The least a conversation and the panel beside it are given.
const LEAST: (f32, f32) = (380.0, 360.0);
/// The most of the window its terminal takes.
const TERMINAL: f32 = 0.75;

/// What each open session keeps of its own. Its elements are keyed under "s-<id>": that tells them from those of the
/// other sessions. What is pressed, typed or focused in it gives the session the keyboard.
#[derive(Default)]
pub struct SessionWindow {
    windows: HashMap<String, Window>,
    /// the menu or list open under a control of a head
    open: Option<Open>,
    /// resting or switching off, asked about
    leaving: Option<leave::Asked>,
    /// the text of a name field that is closing: Rune asks for it once more
    blank: TextEdit,
}

struct Window {
    /// 0 until it is laid out
    width: f32,
    /// the panel shown beside the conversation
    side: PanelView,
    /// the panel beside was closed
    closed: bool,
    /// the part of the width the conversation has; none for half
    share: Option<f32>,
    /// the sub-agent whose thread is shown in place of the conversation
    agent: Option<String>,
    /// its name being written
    rename: Option<TextEdit>,
    /// the pointer is on its name
    pointed: bool,
    /// the pages it published
    pages: usize,
    /// the last page it shared, by its place in the thread; none until the thread is there
    shared: Option<Option<u64>>,
    /// how many files it changed, and the lines added and removed
    changes: (usize, u64, u64),
    /// what its changes and its branch were last asked for
    asked: Option<Asked>,
}

#[derive(PartialEq)]
struct Asked {
    reach: Option<u64>,
    turns: u64,
    helpers: usize,
    branch: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Opened {
    PullRequests,
    Plan,
    /// the chips there is no room for; `plan`: with the steps of the plan under it
    More {
        plan: bool,
    },
    /// `hovered`: open while the pointer is on it, in place of until it is dismissed
    Agents {
        hovered: bool,
    },
}

struct Open {
    session: String,
    window: Option<String>,
    what: Opened,
}

impl SessionWindow {
    fn opened(&self, session: &str) -> Option<Opened> {
        self.open.as_ref().filter(|open| open.session == session).map(|open| open.what)
    }

    fn window(&mut self, session: &str) -> Option<&mut Window> {
        self.windows.get_mut(session)
    }
}

/// Opens this under the head of a session, or closes what is open there.
fn open(app: &mut Atrium, session: &str, what: Option<Opened>, tx: &Tx) {
    app.session_window.open = what.map(|what| Open { session: session.to_owned(), window: tx.window_key().map(str::to_owned), what });
}

/// What a frame draws a session from.
struct Shown<'a> {
    id: &'a str,
    session: &'a Session,
    window: &'a Window,
    /// the panel, or the conversation
    view: PanelView,
    /// `view` is a panel, not the conversation nor a view of Claude Code
    side: bool,
    /// there is room for a panel beside the conversation
    roomy: bool,
    /// it is alone in a window of its own
    detached: bool,
    /// it is one of several
    several: bool,
    active: bool,
    run: Option<&'a TeamRun>,
    /// those at work first, then the others, the last one first
    agents: Vec<&'a Subagent>,
}

impl Shown<'_> {
    /// The panel is beside the conversation.
    fn split(&self) -> bool {
        self.roomy && self.side
    }

    fn working_agents(&self) -> usize {
        self.agents.iter().filter(|agent| agent.status == SubagentStatus::Working).count()
    }

    fn agent(&self) -> Option<&Subagent> {
        let id = self.window.agent.as_deref()?;
        self.agents.iter().find(|agent| agent.agent_id == id).copied()
    }
}

fn is_side(view: &PanelView, team: bool) -> bool {
    match view {
        PanelView::Thread | PanelView::Inspect(_) => false,
        PanelView::Flow => team,
        _ => true,
    }
}

fn find<'a>(app: &'a Atrium, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn run_of<'a>(app: &'a Atrium, session: &Session) -> Option<&'a TeamRun> {
    let id = &session.team.as_ref()?.run_id;
    app.state.teams.pipelines().runs.iter().find(|run| run.id == *id)
}

/// The view asked for, unless this session or this window no longer has it.
fn asked_view(app: &Atrium, session: &Session) -> PanelView {
    let store = &app.state.store;
    let there = |view: &PanelView| match view {
        PanelView::Computer => has_computer_tab(app.state.workspace.computers.support(), session),
        PanelView::Files => can(store, "listFolder", None),
        PanelView::Inspect(_) => can(store, "inspect", None) && provider_can(session.provider.as_deref(), Capability::Views),
        _ => true,
    };
    Some(app.state.desk.ui().panel(&session.id)).filter(there).unwrap_or_default()
}

fn shown<'a>(app: &'a Atrium, id: &'a str, window_key: Option<&str>) -> Option<Shown<'a>> {
    let session = find(app, id)?;
    let window = app.session_window.windows.get(id)?;
    let run = run_of(app, session);
    let roomy = window.width >= ROOMY;
    let asked = asked_view(app, session);
    let view = if roomy && asked == PanelView::Thread && !window.closed { window.side.clone() } else { asked };
    let all = app.state.items(id).iter().filter_map(|item| match &item.kind {
        Kind::Subagent(agent) => Some(&**agent),
        _ => None,
    });
    let (mut agents, others): (Vec<_>, Vec<_>) = all.partition(|agent| agent.status == SubagentStatus::Working);
    agents.extend(others.into_iter().rev());
    let detached = out::session_of(window_key) == Some(id);
    Some(Shown {
        id,
        session,
        window,
        side: is_side(&view, run.is_some()),
        view,
        roomy,
        detached,
        several: !detached && app.state.desk.shown().len() > 1,
        active: detached || app.state.desk.focused() == Some(id),
        run,
        agents,
    })
}

impl Place for SessionWindow {
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        let here = cx.window_key().map(str::to_owned);
        if let Some(asked) = app.session_window.leaving.as_ref().filter(|asked| asked.window == here) {
            return leave::dialog(app, asked, cx);
        }
        let open = app.session_window.open.as_ref().filter(|open| open.window == here)?;
        let shown = shown(app, &open.session, here.as_deref())?;
        // the head draws its controls, and what they open is drawn here, over the whole window
        let mut layer = vec![];
        match open.what {
            Opened::Agents { .. } => drop(tabs::agents_menu(app, &shown, &mut layer)),
            _ => drop(chips::line(app, &shown, cx, &mut layer)),
        }
        Some(el().absolute(0.0, 0.0).w_full().h_full().children(layer))
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown | desk::Change::Out) => {
                hold(app);
                ask(app, tx);
            }
            Change::Desk(desk::Change::Views) => {
                for id in app.state.desk.held().to_vec() {
                    settle(app, &id, tx);
                }
            }
            Change::Thread(thread::Change::Rows(id, _)) => read(app, id, tx),
            Change::Store(_) => ask(app, tx),
            _ => {}
        }
        let gone = |id: &str| find(app, id).is_none();
        if app.session_window.leaving.as_ref().is_some_and(|asked| gone(&asked.session)) {
            app.session_window.leaving = None;
        }
    }

    fn heard(app: &mut Atrium, message: &str, _: &mut Tx) {
        if let Some((session, changes)) = changes_message(message)
            && let Some(window) = app.session_window.window(&session)
        {
            window.changes = (changes.files.len(), changes.added, changes.removed);
        }
    }
}

/// Keeps something for each session some window draws, and lets go of the others.
fn hold(app: &mut Atrium) {
    let held = app.state.desk.held().to_vec();
    let closed = app.state.desk.kept("panelClosed").and_then(Value::as_bool).unwrap_or_default();
    let share = app.state.desk.kept("splitShare").and_then(Value::as_f64).map(|share| share as f32);
    let me = &mut app.session_window;
    me.windows.retain(|id, _| held.contains(id));
    me.open = me.open.take().filter(|open| held.contains(&open.session));
    for id in held {
        if me.windows.contains_key(&id) {
            continue;
        }
        let items = app.state.items(&id);
        let loaded = app.state.store.log(&id).is_some_and(|log| log.loaded());
        let window = Window {
            width: 0.0,
            side: PanelView::Changes,
            closed,
            share,
            agent: None,
            rename: None,
            pointed: false,
            pages: published_pages(items, &id).len(),
            shared: loaded.then(|| last_new_page(items).map(|(at, _)| at)),
            changes: (0, 0, 0),
            asked: None,
        };
        me.windows.insert(id, window);
    }
}

/// Asks what each session changed, and its branch: as its window opens, after each of its turns, when a sub-agent comes
/// or goes, and once its computer is back.
fn ask(app: &mut Atrium, tx: &mut Tx) {
    let mut messages = vec![];
    let store = &app.state.store;
    let live = store.connection() == Connection::Live;
    for (id, window) in &mut app.session_window.windows {
        let Some(session) = app.state.sessions().iter().find(|session| session.id == *id).filter(|_| live) else {
            window.asked = None;
            continue;
        };
        let asked = Asked {
            reach: reach_of(store, session.machine.as_deref()),
            turns: session.turns,
            helpers: session.subagents.len(),
            branch: session.worktree.is_some() && can(store, "branch", None),
        };
        if window.asked.as_ref() != Some(&asked) {
            messages.extend(window_asks(id, asked.reach, Some(asked.turns), asked.branch));
            window.asked = Some(asked);
        }
    }
    if !messages.is_empty() {
        let ((), effects) = app.state.edit(|_, effects| effects.send.extend(messages));
        app.apply(effects, tx);
    }
}

/// The thread of a session moved: the pages it has, and a new one opens beside the conversation when there is room.
fn read(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let items = app.state.items(id);
    let loaded = app.state.store.log(id).is_some_and(|log| log.loaded());
    let (pages, last) = (published_pages(items, id).len(), last_new_page(items));
    let Some(window) = app.session_window.window(id) else { return };
    window.pages = pages;
    if !loaded {
        return;
    }
    let at = last.as_ref().map(|(at, _)| *at);
    let before = window.shared.replace(at);
    let roomy = window.width >= ROOMY;
    // those already there when it loads stay listed
    if let Some((_, url)) = last
        && roomy
        && before.is_some_and(|before| before != at)
    {
        app.act(tx, |desk| desk.show_page(id, &url));
    }
}

/// The panel asked for is the one beside from now on, and opens it again if it was closed.
fn settle(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let Some(session) = find(app, id) else { return };
    let (asked, team) = (asked_view(app, session), run_of(app, session).is_some());
    let Some(window) = app.session_window.window(id).filter(|_| is_side(&asked, team)) else { return };
    window.side = asked;
    if window.closed && window.width >= ROOMY {
        close_panel(app, id, false, tx);
    }
}

fn close_panel(app: &mut Atrium, id: &str, closed: bool, tx: &mut Tx) {
    if let Some(window) = app.session_window.window(id) {
        window.closed = closed;
    }
    app.act(tx, |desk| desk.keep("panelClosed", json!(closed)));
}

/// Shows this view of the session: a tab.
fn show(app: &mut Atrium, id: &str, view: PanelView, tx: &mut Tx) {
    app.act(tx, |desk| desk.set_panel(id, view));
}

/// What the cross does: closes the window. An agent of a pipeline under way gives its place back to its group.
fn hide(app: &mut Atrium, id: &str, tx: &mut Tx) {
    if out::session_of(tx.window_key()) == Some(id) {
        tx.close_window();
        return;
    }
    let agent = find(app, id).filter(|session| session.team.as_ref().is_some_and(|team| team.member != LEAD));
    let run = agent.and_then(|session| run_of(app, session)).map(|run| (run.id.clone(), run.lead_session_id.clone()));
    match run {
        Some((run, lead)) => app.act(tx, |desk| desk.team_tab(&run, id, None, lead.as_deref().unwrap_or(id))),
        None => app.close(id, tx),
    }
}

impl Panel for SessionWindow {
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        let (pressed, focused, sized) = (id.to_owned(), id.to_owned(), id.to_owned());
        // a field's focus is in its `TextEdit`, one for all windows: it moves in a window behind too
        let in_front = cx.window_focused();
        let window_key = cx.window_key().map(str::to_owned);
        let shown = shown(app, id, window_key.as_deref());
        let c = &app.look.theme.colors;
        // the edge of a card, which a window of its own has not
        let border = if out::session_of(window_key.as_deref()).is_none() { sizes::BORDER } else { 0.0 };
        let mut window = col()
            .key(format!("s-{id}"))
            .w_full()
            .h_full()
            .fill(c.work)
            // a press anywhere in the window is told to every column: only the one it fell in answers
            .on_any_press(move |app: &mut Atrium, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
                if at.x >= 0.0 && at.y >= 0.0 && at.x < at.w && at.y < at.h {
                    take_keyboard(app, &pressed, tx);
                }
            })
            .on_focus_within_change(move |app: &mut Atrium, within, tx: &mut Tx| {
                if within && in_front {
                    take_keyboard(app, &focused, tx);
                }
            })
            .on_layout_tx(move |app: &mut Atrium, [_, _, width, _]: [f32; 4], tx: &mut Tx| {
                let width = width - 2.0 * border;
                // a width of 0 is a window out of sight, not a narrow one: its panel stays beside
                if width > 0.0
                    && let Some(window) = app.session_window.window(&sized)
                    && window.width != width
                {
                    window.width = width;
                    settle(app, &sized, tx);
                }
            });
        if border > 0.0 {
            let edge = if shown.as_ref().is_some_and(|shown| shown.several && shown.active) { c.tint_4 } else { c.border };
            window = window.radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).border(border, edge).padding(border).box_shadow(Shadow {
                x: 0.0,
                y: 1.0,
                blur: 0.0,
                spread: 0.0,
                color: c.tint_1,
                inset: true,
            });
        }
        let Some(shown) = shown else {
            // no session yet: what is typed meanwhile is for the first one
            return window.child(col().w_full().grow(1.0).min_h(0.0).child(conversation::Thread::of(app, id, cx))).child(MessageBox::of(app, id, cx));
        };
        if let Some(run) = shown.run.filter(|run| app.state.desk.ui().team_view(&run.id) == TeamView::Salon) {
            return window.child(col().key(format!("room-{id}")).w_full().grow(1.0).min_h(0.0).child(room::Room::of(app, &run.id, cx)));
        }
        let team = shown.session.team.as_ref().map(|_| room::bar(app, id, cx));
        window = window.child(head::head(app, &shown, cx)).child(col().w_full().children(team)).child(body(app, &shown, cx));
        if let Some(height) = terminal_height(app, &shown, cx) {
            window = window.child(col().key(format!("terminal-{id}")).w_full().h(height).child(terminal::Terminal::of(app, id, cx)));
        }
        window.child(message_box::drop_overlay(app, id, cx))
    }
}

/// How high the terminal of this session is, while its panel is open and its computer has one.
fn terminal_height(app: &Atrium, shown: &Shown, cx: &Cx<Atrium>) -> Option<f32> {
    let tabs = &app.state.workspace.tabs;
    let there = tabs.shown(shown.id) && (tabs.available() || shown.session.machine.is_some());
    there.then(|| (tabs.height() as f32).min(cx.window_size().1 * TERMINAL))
}

/// The conversation, or the panel in its place, and the panel beside it. The elements around the conversation are the
/// same whatever is beside: a list that moved in the tree would be a new one, back at its end.
fn body(app: &Atrium, shown: &Shown, cx: &mut Cx<Atrium>) -> El {
    let (id, split) = (shown.id, shown.split());
    let theme = &app.look.theme;
    let agent = shown.agent();
    let back = agent.filter(|_| split).map(|_| {
        let session = id.to_owned();
        let back = Button::new(format!("agent-back-{id}"), t().focus.tabs.thread).tone(Tone::Quiet).icon(icons::back());
        let back = back.on_press(move |app: &mut Atrium, _: &mut Tx| {
            if let Some(window) = app.session_window.window(&session) {
                window.agent = None;
            }
        });
        row().px(sizes::SPACE_3).pt(sizes::SPACE_2).child(back.build(theme))
    });
    let content = match &shown.view {
        view if shown.side && !split => panel(app, shown, view, cx),
        PanelView::Inspect(_) => claude_views::ClaudeViews::of(app, id, cx),
        _ => match agent {
            Some(agent) => col().key(format!("agent-{id}-{}", agent.agent_id)).w_full().grow(1.0).min_h(0.0).child(conversation::agent(app, id, &agent.agent_id, cx)),
            None => conversation::Thread::of(app, id, cx),
        },
    };
    let mut talk = col()
        .h_full()
        .min_w(0.0)
        .child(col().w_full().children(back))
        .child(col().w_full().grow(1.0).min_h(0.0).child(content))
        .child(blocks::aside(app, id, cx))
        .child(col().w_full().children(machine_away_line(&format!("away-{id}"), shown.session, &app.state.store, theme).map(|line| row().w_full().px(sizes::SPACE_4).child(line))))
        .child(questions::Questions::of(app, id, cx));
    // the view of the Mac's apps holds the card itself
    if shown.view != PanelView::Computer && app.state.workspace.computers.all().get(id).is_some_and(|computer| computer.card.is_some()) {
        talk = talk.child(computer::card(app, id, cx));
    }
    talk = talk.child(MessageBox::of(app, id, cx));
    let whole = row().w_full().grow(1.0).min_h(0.0);
    if !split {
        return whole.child(talk.grow(1.0));
    }

    let width = shown.window.width;
    let most = width - LEAST.1;
    let taken = (width * shown.window.share.unwrap_or(0.5)).clamp(LEAST.0, most);
    let (moved, ended, reset) = (id.to_owned(), id.to_owned(), id.to_owned());
    let handle = ResizeHandle::new(&format!("split-{id}"), t().session.detail.resize_split, taken, LEAST.0..=most)
        .on_move(move |app: &mut Atrium, size, _| {
            if let Some(window) = app.session_window.window(&moved) {
                window.share = Some(size / window.width);
            }
        })
        .on_end(move |app: &mut Atrium, tx| {
            let share = app.session_window.window(&ended).and_then(|window| window.share);
            app.act(tx, |desk| desk.keep("splitShare", json!(share)));
        })
        .on_reset(move |app: &mut Atrium, tx| {
            if let Some(window) = app.session_window.window(&reset) {
                window.share = None;
            }
            app.act(tx, |desk| desk.keep("splitShare", Value::Null));
        });
    let c = &theme.colors;
    let beside = col()
        .key(format!("work-{id}"))
        .role("region")
        .label(t().focus.panel_tabs)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(c.canvas)
        .child(tabs::work(app, shown, width - taken))
        .child(panel(app, shown, &shown.view, cx));
    let edge = el().w(1.0).h_full().fill(c.tint_2);
    whole
        .child(talk.w(taken))
        .child(edge)
        .child(beside)
        .child(handle.build(theme).absolute(taken - 4.5, 0.0))
        // measured by the tests, seen by nobody
        .child(el().key(format!("split-box-{id}")).absolute(0.0, 0.0).w_full().h_full().inert().a11y_hidden())
}

/// The panel of a tab, all but the conversation.
fn panel(app: &Atrium, shown: &Shown, view: &PanelView, cx: &mut Cx<Atrium>) -> El {
    let id = shown.id;
    let content = match view {
        PanelView::Files => files::Files::of(app, id, cx),
        PanelView::Browser => browser::Browser::of(app, id, cx),
        PanelView::Computer => computer::Computer::of(app, id, cx),
        PanelView::Pages => pages::Pages::of(app, id, cx),
        PanelView::Flow => shown.run.map(|run| graph::run(app, &run.id, cx)).unwrap_or_else(el),
        PanelView::Agents => tabs::agents_panel(app, shown),
        PanelView::Changes | PanelView::Thread | PanelView::Inspect(_) => changes::Changes::of(app, id, cx),
    };
    col().key(format!("panel-{id}-{}", tabs::name_of(view))).w_full().grow(1.0).min_h(0.0).child(content)
}

fn take_keyboard(app: &mut Atrium, id: &str, tx: &mut Tx) {
    // a window of its own leaves the main one as it was
    if out::session_of(tx.window_key()).is_none() && app.state.desk.focused() != Some(id) && app.state.desk.shown().iter().any(|shown| shown == id) {
        app.show(id, tx);
    }
}

/// Sends a new name; false when it cannot leave.
fn rename(app: &mut Atrium, id: &str, name: String, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(&ClientMessage::Rename { session_id: id.to_owned(), name }))
}

/// The name of a session as its head shows it, cut to what a name can be.
fn name_of(session: &Session) -> String {
    js::head(display_name(&session.name, session.title.as_deref()), NAME_MAX)
}

/// The most letters of a name.
const NAME_MAX: usize = 40;
