//! The window of one session: its head, its conversation and its message box, a tool in their place or beside them, and
//! its terminal at the bottom. A session of a pipeline shows its group's room first.

use std::collections::HashMap;

use rune::{Cx, El, PointerButton, PointerEvent, Shadow, TextEdit, Tx, col, el, row};
use serde_json::{Value, json};
use snowkite_core::protocol::{ClientMessage, Session, TeamRun};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::desk::{PanelView, TeamView};
use snowkite_core::state::list::machines::{reach_of, window_asks};
use snowkite_core::state::store::Connection;
use snowkite_core::state::teams::graph::LEAD;
use snowkite_core::state::thread::diff::changes_message;
use snowkite_core::state::thread::feed::{Subagent, SubagentStatus, last_new_page, published_pages};
use snowkite_core::state::workspace::computer::has_computer_tab;
use snowkite_core::state::{Change, Kind, desk, git as repositories, thread};
use snowkite_core::words::t;

use crate::kit::buttons::{Button, Tone};
use crate::kit::frames::ResizeHandle;
use crate::screens::composer::r#box::{self as message_box, MessageBox};
use crate::screens::conversation::{blocks, thread as conversation};
use crate::screens::pipelines::{graph, room};
use crate::screens::shared::marks::{can, machine_away_line};
use crate::screens::simulator::view::Simulator;
use crate::screens::window::{out, stack, tabs as tabs_open};
use crate::screens::{browser, claude_views, computer, files, git, pages, questions, terminal};
use crate::theme::sizes;
use crate::{Panel, Place, Snowkite, icons};

mod allowed;
mod chips;
mod head;
mod leave;
mod tabs;
mod tools;

pub use chips::chips;
pub use head::{last_there, machine_words, search_keys, write_name};
pub use leave::leave;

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
    /// how many files each session changed, and the lines added and removed, as last told
    changes: HashMap<String, (usize, u64, u64)>,
    /// the menu or list open under a control of a head
    open: Option<Open>,
    /// resting or switching off, asked about
    leaving: Option<leave::Asked>,
    allowed: Option<allowed::Shown>,
    /// the text of a name field that is closing: Rune asks for it once more
    blank: TextEdit,
}

struct Window {
    /// 0 until it is laid out
    width: f32,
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
    /// the tool shown is over the conversation, though there is room for both
    full: bool,
    /// it shared a page that was not opened, since its tools were last looked at
    fresh: bool,
    /// the tab the pointer or the keyboard is on, whose cross is seen
    lit: Option<String>,
    /// what its changes and its branch were last asked for
    asked: Option<Asked>,
}

#[derive(PartialEq)]
struct Asked {
    reach: Option<u64>,
    turns: u64,
    helpers: usize,
    branch: bool,
    /// how many times its repositories were said to have moved
    moved: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Opened {
    PullRequests,
    /// the chips there is no room for
    More,
    Agents,
    Tools,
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
fn open(app: &mut Snowkite, session: &str, what: Option<Opened>, tx: &Tx) {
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
    /// drawn in the room of its run, which has a conversation and a cross of its own
    room: bool,
    active: bool,
    run: Option<&'a TeamRun>,
    /// those at work first, then the others, the last one first
    agents: Vec<&'a Subagent>,
}

impl Shown<'_> {
    /// The panel is beside the conversation.
    fn split(&self) -> bool {
        self.roomy && self.side && (self.room || !self.window.full)
    }

    /// The panel takes the place of the conversation, though there is room for both.
    fn expanded(&self) -> bool {
        self.roomy && self.side && !self.room && self.window.full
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

fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

fn run_of<'a>(app: &'a Snowkite, session: &Session) -> Option<&'a TeamRun> {
    let id = &session.team.as_ref()?.run_id;
    app.state.teams.pipelines().runs.iter().find(|run| run.id == *id)
}

/// Whether a session has a simulator to show: its folder holds an app for one, or it runs one already. Never one of a
/// machine: a folder of the same path here is not its own.
fn has_simulator(app: &Snowkite, session: &Session) -> bool {
    let all = &app.state.simulators;
    let drives = || can(&app.state.store, "simulator", None) && all.apps.folders().contains(&session.cwd);
    session.machine.is_none() && (all.all().contains_key(&session.id) || drives())
}

/// The view asked for, unless this session or this window no longer has it.
fn asked_view(app: &Snowkite, session: &Session) -> PanelView {
    let store = &app.state.store;
    let there = |view: &PanelView| match view {
        PanelView::Computer => has_computer_tab(app.state.workspace.computers.support(), session),
        PanelView::Simulator => has_simulator(app, session),
        PanelView::Files => can(store, "listFolder", None),
        PanelView::Inspect(_) => can(store, "inspect", None) && provider_can(session.provider.as_deref(), Capability::Views),
        _ => true,
    };
    Some(app.state.desk.ui().panel(&session.id)).filter(there).unwrap_or_default()
}

fn shown<'a>(app: &'a Snowkite, id: &'a str, window_key: Option<&str>) -> Option<Shown<'a>> {
    let session = find(app, id)?;
    let window = app.session_window.windows.get(id)?;
    let run = run_of(app, session);
    let roomy = window.width >= ROOMY;
    let view = asked_view(app, session);
    let all = app.state.items(id).iter().filter_map(|item| match &item.kind {
        Kind::Subagent(agent) => Some(&**agent),
        _ => None,
    });
    let (mut agents, others): (Vec<_>, Vec<_>) = all.partition(|agent| agent.status == SubagentStatus::Working);
    agents.extend(others.into_iter().rev());
    let detached = out::shown_in(app, window_key) == Some(id);
    Some(Shown {
        id,
        session,
        window,
        side: is_side(&view, run.is_some()),
        view,
        roomy,
        detached,
        several: !detached && app.state.desk.ui().swarm_panel().is_none() && app.state.desk.shown().len() > 1,
        room: false,
        active: detached || app.state.desk.focused() == Some(id),
        run,
        agents,
    })
}

/// Whether something else stands in the place of the conversation of `id`, in this window: a panel without room beside it,
/// or a view of Claude Code.
pub fn covers_talk(app: &Snowkite, id: &str, window_key: Option<&str>) -> bool {
    shown(app, id, window_key).is_some_and(|shown| shown.view != PanelView::Thread && !shown.split())
}

impl Place for SessionWindow {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let here = cx.window_key().map(str::to_owned);
        if let Some(asked) = app.session_window.leaving.as_ref().filter(|asked| asked.window == here) {
            return leave::dialog(app, asked, cx);
        }
        if let Some(shown) = app.session_window.allowed.as_ref().filter(|shown| shown.window == here) {
            return allowed::dialog(app, shown, cx);
        }
        let open = app.session_window.open.as_ref().filter(|open| open.window == here)?;
        // the head draws its controls, and what they open is drawn here, over the whole window
        let mut layer = vec![];
        match open.what {
            Opened::Tools => {
                let with_git = shown(app, &open.session, here.as_deref()).is_some_and(|shown| head::git_is_a_tool(app, &shown));
                drop(tools::list(app, &open.session, with_git, &mut layer));
            }
            Opened::Agents => drop(tools::agents(app, &shown(app, &open.session, here.as_deref())?, false, &mut layer)),
            Opened::PullRequests | Opened::More => drop(chips::line(app, &shown(app, &open.session, here.as_deref())?, cx, &mut layer)),
        }
        Some(el().absolute(0.0, 0.0).w_full().h_full().children(layer))
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown | desk::Change::Out) => {
                hold(app);
                follow(app);
                ask(app, tx);
            }
            Change::Desk(desk::Change::Views) | Change::Simulator(_) | Change::Teams(_) => follow(app),
            Change::Git(repositories::Change::Stale(_)) => ask(app, tx),
            Change::Thread(thread::Change::Rows(id, _)) => read(app, id, tx),
            Change::Store(_) => ask(app, tx),
            _ => {}
        }
        let left = |id: Option<&String>| id.is_some_and(|id| find(app, id).is_none());
        let window = &app.session_window;
        let (leaving, allowed) = (left(window.leaving.as_ref().map(|asked| &asked.session)), left(window.allowed.as_ref().map(|shown| &shown.session)));
        if leaving {
            app.session_window.leaving = None;
        }
        if allowed {
            app.session_window.allowed = None;
        }
        if let Change::Store(_) = change {
            let sessions = app.state.sessions();
            app.session_window.changes.retain(|id, _| sessions.iter().any(|session| session.id == *id));
        }
    }

    fn heard(app: &mut Snowkite, message: &str, _: &mut Tx) {
        if let Some((session, changes)) = changes_message(message) {
            app.session_window.changes.insert(session, (changes.files.len(), changes.added, changes.removed));
        }
    }
}

/// Keeps something for each session some window draws, and lets go of the others.
fn hold(app: &mut Snowkite) {
    let held = app.state.desk.held().to_vec();
    let share = app.state.desk.kept("splitShare").and_then(Value::as_f64).map(|share| share as f32);
    // the room of a pipeline, in the window of one of its sessions, has the tools of the one that leads
    let leads: Vec<String> = held.iter().filter_map(|id| run_of(app, find(app, id)?)?.lead_session_id.clone()).collect();
    let me = &mut app.session_window;
    me.windows.retain(|id, _| held.contains(id));
    me.open = me.open.take().filter(|open| held.contains(&open.session) || leads.contains(&open.session));
    for id in held {
        if me.windows.contains_key(&id) {
            continue;
        }
        let items = app.state.items(&id);
        let loaded = app.state.store.log(&id).is_some_and(|log| log.loaded());
        let window = Window {
            width: 0.0,
            share,
            agent: None,
            rename: None,
            pointed: false,
            pages: published_pages(items, &id).len(),
            shared: loaded.then(|| last_new_page(items).map(|(at, _)| at)),
            full: false,
            fresh: false,
            lit: None,
            asked: None,
        };
        me.windows.insert(id, window);
    }
}

/// What a window shows moved: the tool shown is one of those open, and a panel closed is no longer expanded.
fn follow(app: &mut Snowkite) {
    for id in app.state.desk.held().to_vec() {
        let Some(session) = find(app, &id) else { continue };
        let view = asked_view(app, session);
        let side = is_side(&view, run_of(app, session).is_some());
        let key = tabs::key_of(app, &id, &view);
        if let Some(window) = app.session_window.window(&id) {
            window.full &= side;
            window.fresh &= view != PanelView::Pages;
        }
        let open = &mut app.state.workspace.left_off;
        if let Some(key) = key.filter(|key| !open.tools(&id).contains(key)) {
            open.open_tool(&id, &key);
        }
    }
}

/// Asks what each session changed, and its branch: as its window opens, after each of its turns, when a sub-agent comes
/// or goes, when something moved in its repositories, and once its computer is back.
fn ask(app: &mut Snowkite, tx: &mut Tx) {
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
            moved: app.state.git.stale(id),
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

/// The thread of a session moved: the pages it has, and a new one opens in the panel beside the conversation when a tool
/// is open there. No panel opens by itself: without one, the button of the tools says it.
fn read(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let items = app.state.items(id);
    let loaded = app.state.store.log(id).is_some_and(|log| log.loaded());
    let (pages, last) = (published_pages(items, id).len(), last_new_page(items));
    let split = shown(app, id, None).is_some_and(|shown| shown.split());
    let Some(window) = app.session_window.window(id) else { return };
    window.pages = pages;
    if !loaded {
        return;
    }
    let at = last.as_ref().map(|(at, _)| *at);
    let before = window.shared.replace(at);
    // those already there when it loads stay listed
    let Some((_, url)) = last.filter(|_| before.is_some_and(|before| before != at)) else { return };
    if split {
        app.act(tx, |desk| desk.show_page(id, &url));
    } else {
        window.fresh = true;
    }
}

/// Shows this view of the session.
fn show(app: &mut Snowkite, id: &str, view: PanelView, tx: &mut Tx) {
    app.act(tx, |desk| desk.set_panel(id, view));
}

/// What the cross does: closes the window. An agent of a pipeline under way gives its place back to its group.
fn hide(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if out::shown_in(app, tx.window_key()) == Some(id) {
        tx.close_window();
        return;
    }
    let agent = find(app, id).filter(|session| session.team.as_ref().is_some_and(|team| team.member != LEAD));
    let run = agent.and_then(|session| run_of(app, session)).map(|run| (run.id.clone(), run.lead_session_id.clone()));
    match run {
        Some((run, lead)) => out::team_tab(app, &run, id, None, lead.as_deref().unwrap_or(id), tx),
        None => app.close(id, tx),
    }
}

impl Panel for SessionWindow {
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let (pressed, focused, sized) = (id.to_owned(), id.to_owned(), id.to_owned());
        // a field's focus is in its `TextEdit`, one for all windows: it moves in a window behind too
        let in_front = cx.window_focused();
        let window_key = cx.window_key().map(str::to_owned);
        let shown = shown(app, id, window_key.as_deref());
        let c = &app.look.theme.colors;
        // the edge of a card, which a window of its own has not
        let border = if out::session_of(window_key.as_deref()).is_none() && !stack::in_place(app, id) { sizes::BORDER } else { 0.0 };
        let mut window = col()
            .key(format!("s-{id}"))
            .w_full()
            .h_full()
            .fill(app.look.theme.sheet())
            .on_key_preview(crate::keys::over_field)
            // a press anywhere in the window is told to every column: only the one it fell in answers
            .on_any_press(move |app: &mut Snowkite, _: PointerButton, at: PointerEvent, tx: &mut Tx| {
                if at.x >= 0.0 && at.y >= 0.0 && at.x < at.w && at.y < at.h {
                    take_keyboard(app, &pressed, tx);
                }
            })
            .on_focus_within_change(move |app: &mut Snowkite, within, tx: &mut Tx| {
                if within && in_front {
                    take_keyboard(app, &focused, tx);
                }
            })
            .on_layout(move |app: &mut Snowkite, [_, _, width, _]: [f32; 4]| {
                let width = width - 2.0 * border;
                // a width of 0 is a window out of sight, not a narrow one: its panel stays beside
                if width > 0.0
                    && let Some(window) = app.session_window.window(&sized)
                {
                    window.width = width;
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
            return window.child(col().w_full().grow(1.0).min_h(0.0).child(conversation::Thread::of(app, id, cx))).child(message_box::dock(
                app,
                id,
                false,
                [],
                Some(MessageBox::of(app, id, cx)),
            ));
        };
        if let Some(run) = shown.run.filter(|run| app.state.desk.ui().team_view(&run.id) == TeamView::Salon) {
            return takes_tabs(app, &shown, window.child(col().key(format!("room-{id}")).w_full().grow(1.0).min_h(0.0).child(room::Room::of(app, &run.id, cx))));
        }
        let team = shown.session.team.as_ref().map(|_| room::bar(app, id, cx));
        window = window.child(head::head(app, &shown, cx)).child(col().w_full().children(team)).child(body(app, &shown, cx));
        takes_tabs(app, &shown, window.children(terminal_of(app, shown.session, cx)).child(message_box::drop_overlay(app, id, cx)))
    }
}

/// The bar of a window takes the tabs carried over it.
fn takes_tabs(app: &Snowkite, shown: &Shown, window: El) -> El {
    if shown.detached || tabs_open::in_strip(app) || app.state.desk.ui().swarm_panel().is_some() { window } else { window.children(tabs_open::landing(app, shown.id, 0.0)) }
}

/// The terminal of this session, while its panel is open and its computer has one.
pub fn terminal_of(app: &Snowkite, session: &Session, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (tabs, id) = (&app.state.workspace.tabs, &session.id);
    let there = tabs.shown(id) && (tabs.available() || session.machine.is_some());
    let height = (tabs.height() as f32).min(cx.window_size().1 * TERMINAL);
    there.then(|| col().key(format!("terminal-{id}")).w_full().h(height).child(terminal::Terminal::of(app, id, cx)))
}

/// The tool looked at in the room of a run, `lead` being the session that leads it; the conversation when it has no such
/// tool.
pub fn room_view(app: &Snowkite, lead: &Session) -> PanelView {
    let view = asked_view(app, lead);
    if tabs::all(app, lead).iter().any(|tool| tool.view == view) { view } else { PanelView::Thread }
}

/// The tabs over the panel of a room, `width` wide, beside its conversation (`split`) or in its place.
pub fn room_tabs(app: &Snowkite, lead: &Session, split: bool, several: bool, width: f32) -> El {
    let Some(window) = app.session_window.windows.get(&lead.id) else { return el() };
    let view = PanelView::Flow;
    let shown = Shown { id: &lead.id, session: lead, window, view, side: true, roomy: split, detached: false, several, room: true, active: true, run: None, agents: vec![] };
    tabs::bar(app, &shown, width)
}

/// The conversation, or the panel in its place, and the panel beside it. The elements around the conversation are the
/// same whatever is beside: a list that moved in the tree would be a new one, back at its end.
fn body(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> El {
    let (id, split) = (shown.id, shown.split());
    let theme = &app.look.theme;
    let agent = shown.agent();
    let back = agent.filter(|_| split || shown.view == PanelView::Thread).map(|_| {
        let session = id.to_owned();
        let back = Button::new(format!("agent-back-{id}"), t().focus.panel_chat).tone(Tone::Quiet).icon(icons::back());
        let back = back.on_press(move |app: &mut Snowkite, _: &mut Tx| {
            if let Some(window) = app.session_window.window(&session) {
                window.agent = None;
            }
        });
        row().px(sizes::SPACE_3).pt(sizes::SPACE_2).child(back.build(theme))
    });
    let content = match &shown.view {
        _ if shown.side && !split => work(app, shown, shown.window.width, cx).w_full(),
        PanelView::Inspect(_) => claude_views::ClaudeViews::of(app, id, cx),
        _ => match agent {
            Some(agent) => col().key(format!("agent-{id}-{}", agent.agent_id)).w_full().grow(1.0).min_h(0.0).child(conversation::agent(app, id, &agent.agent_id, cx)),
            None => conversation::Thread::of(app, id, cx),
        },
    };
    // the file open is read over the conversation, which stays where it was
    let code = (split && app.state.git.opened(id).is_some())
        .then(|| col().key("code").absolute(0.0, 0.0).w_full().h_full())
        .map(|over| app.look.flat_pane(over, &format!("code-{id}"), theme.page).child(git::code::GitCode::of(app, id, cx)));
    let content = col().w_full().grow(1.0).min_h(0.0).child(content);
    let content = if code.is_some() { content.inert().a11y_hidden() } else { content };
    let mut talk =
        col().h_full().min_w(0.0).child(col().w_full().children(back)).child(col().w_full().grow(1.0).min_h(0.0).child(content).children(code)).child(blocks::aside(app, id, cx));
    let asked = (!shown.session.permissions.is_empty()).then(|| questions::Questions::of(app, id, cx));
    // the view of the Mac's apps holds the card itself
    let computer = shown.view != PanelView::Computer && app.state.workspace.computers.all().get(id).is_some_and(|computer| computer.card.is_some());
    let computer = computer.then(|| computer::card(app, id, cx));
    let asks = asked.is_some() || computer.is_some();
    let away = machine_away_line(&format!("away-{id}"), shown.session, &app.state.store, theme).map(|line| ("dock-away", line));
    let attached = away.into_iter().chain(asked.map(|asked| ("dock-asked", asked))).chain(computer.map(|card| ("dock-computer", card)));
    let composer = MessageBox::of(app, id, cx);
    talk = talk.child(message_box::dock(app, id, asks, attached, Some(composer)));
    let whole = row().w_full().grow(1.0).min_h(0.0);
    if !split {
        return whole.child(talk.grow(1.0));
    }

    let width = shown.window.width;
    let most = width - LEAST.1;
    let taken = (width * shown.window.share.unwrap_or(0.5)).clamp(LEAST.0, most);
    let (moved, ended, reset) = (id.to_owned(), id.to_owned(), id.to_owned());
    let handle = ResizeHandle::new(&format!("split-{id}"), t().session.detail.resize_split, taken, LEAST.0..=most)
        .on_move(move |app: &mut Snowkite, size, _| {
            if let Some(window) = app.session_window.window(&moved) {
                window.share = Some(size / window.width);
            }
        })
        .on_end(move |app: &mut Snowkite, tx| {
            let share = app.session_window.window(&ended).and_then(|window| window.share);
            app.act(tx, |desk| desk.keep("splitShare", json!(share)));
        })
        .on_reset(move |app: &mut Snowkite, tx| {
            if let Some(window) = app.session_window.window(&reset) {
                window.share = None;
            }
            app.act(tx, |desk| desk.keep("splitShare", Value::Null));
        });
    let c = &theme.colors;
    let beside = work(app, shown, width - taken, cx).grow(1.0).min_w(0.0).fill(c.canvas);
    let edge = el().w(1.0).h_full().fill(c.tint_2);
    whole
        .child(talk.w(taken))
        .child(edge)
        .child(beside)
        .child(handle.build(theme).absolute(taken - 4.5, 0.0))
        // measured by the tests, seen by nobody
        .child(el().key(format!("split-box-{id}")).absolute(0.0, 0.0).w_full().h_full().inert().a11y_hidden())
}

/// The tool shown, under the tabs of those open, `width` wide.
fn work(app: &Snowkite, shown: &Shown, width: f32, cx: &mut Cx<Snowkite>) -> El {
    let section = col().key(format!("work-{}", shown.id)).role("region").label(t().focus.panel_tabs).h_full();
    section.child(tabs::bar(app, shown, width)).child(panel(app, shown, &shown.view, cx))
}

/// What a tool shows.
fn panel(app: &Snowkite, shown: &Shown, view: &PanelView, cx: &mut Cx<Snowkite>) -> El {
    let id = shown.id;
    let content = match view {
        PanelView::Files => files::Files::of(app, id, cx),
        PanelView::Browser => browser::Browser::of(app, id, cx),
        PanelView::Simulator => Simulator::of(app, id, cx),
        PanelView::Computer => computer::Computer::of(app, id, cx),
        PanelView::Pages => pages::Pages::of(app, id, cx),
        PanelView::Flow => shown.run.map(|run| graph::run(app, &run.id, cx)).unwrap_or_else(el),
        PanelView::Changes | PanelView::Thread | PanelView::Inspect(_) if shown.split() => git::panel::beside(app, id, cx),
        PanelView::Changes | PanelView::Thread | PanelView::Inspect(_) => git::panel::GitPanel::of(app, id, cx),
    };
    col().key(format!("panel-{id}-{}", tabs::name_of(view))).w_full().grow(1.0).min_h(0.0).child(content)
}

fn take_keyboard(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    // one marked as unread is gone back to by a press in it, though it never lost the keyboard
    let there = app.state.desk.focused() == Some(id) && find(app, id).is_some_and(|session| !session.unread);
    // a window of its own leaves the main one as it was
    if out::session_of(tx.window_key()).is_none() && !there && app.state.desk.shown().iter().any(|shown| shown == id) {
        app.show(id, tx);
    }
}

/// The button of Git in the head of a session, or of a pipeline's room: the lines it changed. It opens the panel, or
/// closes it. Nothing without any change.
pub fn git_button(app: &Snowkite, session: &str, _: &mut Cx<Snowkite>) -> El {
    tools::git(app, session, false).unwrap_or_else(el)
}

pub fn has_changes(app: &Snowkite, session: &str) -> bool {
    tools::changed(app, session).0 > 0
}

/// The button of the other tools there: the list of those the session has, with a point on it while one is at work or
/// asks for something. What is picked opens in the panel.
pub fn tools_button(app: &Snowkite, session: &str, _: &mut Cx<Snowkite>) -> El {
    tools::list(app, session, false, &mut vec![])
}

/// Sends a new name; false when it cannot leave.
fn rename(app: &mut Snowkite, id: &str, name: String, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(&ClientMessage::Rename { session_id: id.to_owned(), name }))
}

/// The name of a session as its head shows it, cut to what a name can be.
fn name_of(session: &Session) -> String {
    js::head(display_name(&session.name, session.title.as_deref()), NAME_MAX)
}

/// The most letters of a name.
const NAME_MAX: usize = 40;
