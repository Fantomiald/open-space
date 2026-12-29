//! The integrated terminal (`src/command/TerminalPanel.tsx`): at the bottom of a session's window, a tab for each of its
//! shells, which the server runs. Which panels are open and which tab each shows is in `state.workspace.tabs`; here are
//! the views of the shells, kept while their panel is open, and the drawing. One shell's screen is in `screen`.

mod find;
mod screen;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::time::Duration;

use rune::{Cursor, Cx, Drag, El, Ime, Key, KeyEvent, Phase, Tx, col, el, row, text};
use rune_kit::headless;
use serde_json::json;
use snowkite_core::Part;
use snowkite_core::help::shell_code::{Family, one_line};
use snowkite_core::protocol::{ShellFamily, TerminalTab};
use snowkite_core::rules::machines::machine_of;
use snowkite_core::state::store::{self, Connection};
use snowkite_core::state::workspace::reach_of;
use snowkite_core::state::workspace::tabs::{Tabs, opening_for, tabs_of};
use snowkite_core::state::workspace::terminal::{Said, said};
use snowkite_core::state::{Change, Effects, State};
use snowkite_core::words::{language, t};

use crate::kit::icon_button;
use crate::screens::shared::marks::away_note;
use crate::screens::window::out;
use crate::theme::{Theme, sizes};
use crate::{Panel, Place, Snowkite, icons};
use screen::{Replay, View};

/// The least height of a panel, how far an arrow moves its edge, and the share of its window it never passes.
const LEAST: f32 = 120.0;
const STEP: f32 = 24.0;
const MOST: f32 = 0.75;
/// A window this narrow has narrower tabs, and a panel that takes less of it.
const NARROW: f32 = 640.0;
const MOST_NARROW: f32 = 0.6;
/// A command waits for the shell's screen, then for the shell to have been quiet this long (its prompt drawn, bracketed
/// paste turned on), but no longer than that, in seconds.
const SETTLE: f64 = 0.15;
const DEADLINE: f64 = 2.0;

#[derive(Default)]
pub struct Terminal {
    /// by shell, while the panel of its session is open and drawn
    views: BTreeMap<String, View>,
    /// by session
    panels: BTreeMap<String, Drawer>,
    /// shells gone with their server: their screen stays until the user closes their tab
    lost: Vec<String>,
    /// the width of a cell
    cell: f32,
    measured: bool,
    /// what an input method is composing
    composing: String,
    /// the panel whose edge is dragged, and its height meanwhile
    dragged: Option<(String, f32)>,
    /// `--part terminal`: the panel was opened
    opened: bool,
}

/// What the window keeps of a session's panel.
#[derive(Default)]
struct Drawer {
    /// the room its shell has
    room: (f32, f32),
    /// the tab drawn, which was given the keyboard
    visible: Option<String>,
    /// a lost shell picked, and the tab the state showed then: another shown since takes its place
    picked: Option<(String, Option<String>)>,
    find: Option<find::Find>,
}

impl Terminal {
    fn is_lost(&self, id: &str) -> bool {
        self.lost.iter().any(|lost| lost == id)
    }

    fn lost_of(&self, session: &str) -> impl Iterator<Item = &View> {
        self.lost.iter().filter_map(|id| self.views.get(id)).filter(move |view| view.tab.session_id == session)
    }
}

/// The session's panel is open, and its computer has a terminal: a machine has its own, whatever this computer can do.
fn open(app: &Snowkite, session: &str) -> bool {
    let tabs = &app.state.workspace.tabs;
    tabs.shown(session) && (tabs.available() || machine_of(session).is_some())
}

/// Which connection reaches the computer of a session or a shell, none while there is none.
fn reach(app: &Snowkite, id: &str) -> Option<u64> {
    let store = &app.state.store;
    if store.connection() == Connection::Live { reach_of(store, machine_of(id)) } else { None }
}

/// The tab the state shows for the session.
fn chosen<'a>(app: &'a Snowkite, session: &str) -> Option<&'a String> {
    app.state.workspace.tabs.book().active.get(session)
}

/// The tab drawn: a lost shell the user looks at, else the state's, else what is left.
fn active(app: &Snowkite, session: &str) -> Option<String> {
    let chosen = chosen(app, session);
    let picked = app.terminal.panels.get(session).and_then(|panel| panel.picked.as_ref());
    let picked = picked.filter(|(id, beside)| app.terminal.is_lost(id) && beside.as_ref() == chosen).map(|(id, _)| id);
    picked.or(chosen).cloned().or_else(|| app.terminal.lost_of(session).next().map(|view| view.tab.id.clone()))
}

fn edit(app: &mut Snowkite, tx: &mut Tx, act: impl FnOnce(&mut Tabs, &store::Store, &mut Effects)) {
    let (_, effects) = app.state.edit(|State { workspace, store, .. }, effects| act(&mut workspace.tabs, store, effects));
    app.apply(effects, tx);
}

/// The views of panels closed, or of sessions no window draws: the server is told, their shells run on.
fn let_go(app: &mut Snowkite) {
    let kept: Vec<String> = app.state.desk.held().iter().filter(|session| open(app, session)).cloned().collect();
    let known = |session: &str| app.state.store.gone() || app.state.sessions().iter().any(|each| each.id == session);
    let closed: Vec<String> = app.terminal.views.iter().filter(|(_, view)| !kept.contains(&view.tab.session_id)).map(|(id, _)| id.clone()).collect();
    for id in closed {
        if app.terminal.is_lost(&id) {
            if known(&app.terminal.views[&id].tab.session_id) {
                continue;
            }
            app.terminal.lost.retain(|lost| *lost != id);
        } else if app.terminal.views[&id].attached.is_some() && reach(app, &id).is_some() {
            app.outbox.send(&json!({ "t": "terminalDetach", "terminalId": id }));
        }
        app.terminal.views.remove(&id);
    }
    app.terminal.panels.retain(|session, _| kept.contains(session));
}

/// A shell the server no longer lists: closed by someone, or gone with the server, which is said.
fn forget(app: &mut Snowkite, session: &str, id: &str) {
    let Some(view) = app.terminal.views.get_mut(id) else { return };
    if !view.cut {
        app.terminal.views.remove(id);
        return;
    }
    // its tab says it: trying again would change nothing
    view.unsent = false;
    app.terminal.lost.push(id.to_owned());
    let beside = chosen(app, session).cloned();
    if let Some(panel) = app.terminal.panels.get_mut(session)
        && panel.visible.as_deref() == Some(id)
    {
        panel.picked = Some((id.to_owned(), beside));
    }
}

/// Has the server send what the shell writes, its screen first: anew on each connection.
fn attach(app: &mut Snowkite, id: &str) {
    let reach = reach(app, id);
    let Some(view) = app.terminal.views.get_mut(id).filter(|view| view.attached != reach) else { return };
    view.cut |= view.attached.take().is_some();
    if reach.is_some() && app.outbox.send(&json!({ "t": "terminalAttach", "terminalId": id })) {
        view.attached = reach;
        view.replay = Replay::Awaited;
        view.told = None;
        view.unsent = false;
    }
}

/// Fits the shell drawn to the room it has, and tells the server.
fn fit(app: &mut Snowkite, id: &str, size: (u16, u16)) -> bool {
    let Some(view) = app.terminal.views.get_mut(id) else { return false };
    let changed = view.resize(size);
    let size = view.size();
    if view.attached.is_some() && view.told != Some(size) && app.outbox.send(&json!({ "t": "terminalResize", "terminalId": id, "cols": size.0, "rows": size.1 })) {
        view.told = Some(size);
    }
    // a new tab starts at it
    app.state.edit(|state, _| state.workspace.tabs.note_size(size.0, size.1));
    changed
}

fn family(shell: Option<&ShellFamily>) -> Family {
    match shell {
        Some(ShellFamily::Cmd) => Family::Cmd,
        Some(ShellFamily::Powershell) => Family::PowerShell,
        _ => Family::Posix,
    }
}

/// A code block's command: pasted as the user would, once the shell is ready, then Enter if it is to run.
fn paste_waiting(app: &mut Snowkite, session: &str, id: &str, now: f64, tx: &mut Tx) {
    let Some(waiting) = app.state.workspace.tabs.book().pastes.get(id).cloned() else { return };
    let Some(view) = app.terminal.views.get(id) else { return };
    let Replay::At(replayed) = view.replay else { return };
    if view.tab.exit_code.is_none() {
        if !view.quiet_since().is_some_and(|quiet| now - quiet >= SETTLE) && now - replayed < DEADLINE {
            tx.wake_after(Duration::from_secs_f64(SETTLE));
            return;
        }
        // a shell that marks no paste runs each line at once: unless asked to run, it gets one line
        let several = !waiting.run && !view.marks_pastes() && waiting.text.contains('\n');
        let words = if several { one_line(&waiting.text, family(view.tab.shell.as_ref())) } else { waiting.text };
        screen::paste(app, id, &words);
        if waiting.run {
            screen::typed(app, id, "\r");
        }
        if let Some(panel) = app.terminal.panels.get_mut(session) {
            panel.picked = None;
        }
        tx.focus_when_shown(screen::key_of(id), false);
    }
    edit(app, tx, |tabs, _, effects| tabs.pasted(id, effects));
}

/// Brings an open panel up to what the state says, then lets its shells speak. True when it is drawn otherwise.
fn follow(app: &mut Snowkite, session: &str, now: f64, tx: &mut Tx) -> bool {
    let book = app.state.workspace.tabs.book();
    let listed: Vec<TerminalTab> = tabs_of(&book.tabs, session).cloned().collect();
    let opening = opening_for(book, session).is_some();
    let views = app.terminal.views.iter().filter(|(id, view)| view.tab.session_id == session && !app.terminal.is_lost(id));
    let mut missing: Vec<String> = views.filter(|(id, _)| !listed.iter().any(|tab| tab.id == **id)).map(|(id, _)| id.clone()).collect();
    missing.sort_by_key(|id| app.terminal.views[id].at);
    let mut changed = !missing.is_empty();
    for id in missing {
        forget(app, session, &id);
    }
    // its last tab closed: the panel goes too
    if listed.is_empty() && !opening && app.terminal.lost_of(session).next().is_none() {
        edit(app, tx, |tabs, store, effects| tabs.show(session, false, store, effects));
        return true;
    }
    let room = app.terminal.panels.entry(session.to_owned()).or_default().room;
    // before that a shell would be read at a size it will not have
    if !app.terminal.measured || room.0 <= 0.0 || room.1 <= 0.0 {
        return changed;
    }
    let size = screen::cells(room, app.terminal.cell);
    for (at, tab) in listed.iter().enumerate() {
        let view = app.terminal.views.entry(tab.id.clone()).or_insert_with(|| View::new(tab.clone(), size));
        view.at = at;
        if view.tab != *tab {
            view.tab = tab.clone();
            changed = true;
        }
        attach(app, &tab.id);
    }
    let active = active(app, session);
    if let Some(id) = &active {
        changed |= fit(app, id, size);
    }
    for tab in &listed {
        changed |= screen::tick(app, &tab.id, now, tx);
        paste_waiting(app, session, &tab.id, now, tx);
    }
    changed |= find::follow(app, session, now, tx);
    let panel = app.terminal.panels.entry(session.to_owned()).or_default();
    if panel.visible != active {
        if let Some(id) = active.as_ref().filter(|_| panel.find.is_none()) {
            tx.focus_when_shown(screen::key_of(id), false);
        }
        panel.visible = active;
        changed = true;
    }
    changed
}

/// The shell that has the keyboard in this window: each window has its own.
fn focused(app: &Snowkite, tx: &Tx) -> Option<String> {
    let path = tx.focused_path()?;
    app.terminal.views.keys().find(|id| path.split('/').any(|key| key == screen::key_of(id))).cloned()
}

impl Place for Terminal {
    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        // it may be back before the next frame: what was attached to it is attached again
        if matches!(change, Change::Store(store::Change::Server)) && app.state.gone() {
            for view in app.terminal.views.values_mut() {
                view.cut |= view.attached.take().is_some();
            }
        }
    }

    fn heard(app: &mut Snowkite, message: &str, _: &mut Tx) {
        if app.terminal.views.is_empty() {
            return;
        }
        if let Some(Said::TerminalOutput { terminal_id, data, replay }) = said(message)
            && let Some(view) = app.terminal.views.get_mut(&terminal_id)
        {
            view.hear(data, replay);
        }
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        if app.part == Some(Part::Terminal)
            && !app.terminal.opened
            && app.state.workspace.tabs.available()
            && let Some(session) = app.state.opened().map(str::to_owned)
        {
            app.terminal.opened = true;
            edit(app, tx, |tabs, store, effects| tabs.show(&session, true, store, effects));
        }
        let_go(app);
        let drawn = match out::shown_in(app, tx.window_key()) {
            Some(session) => vec![session.to_owned()],
            None => app.state.desk.shown().to_vec(),
        };
        let mut changed = false;
        for session in drawn {
            if open(app, &session) {
                changed |= follow(app, &session, now, tx);
            }
        }
        changed
    }

    /// What an input method composes: dead keys, CJK, the emoji picker, dictation.
    fn ime(app: &mut Snowkite, ime: &Ime, tx: &mut Tx) -> bool {
        let Some(id) = focused(app, tx) else { return false };
        match ime {
            Ime::Preedit(composing, ..) => app.terminal.composing.clone_from(composing),
            Ime::Commit(text) => {
                app.terminal.composing.clear();
                screen::typed(app, &id, text);
            }
            _ => app.terminal.composing.clear(),
        }
        true
    }

    /// A paste the shell takes as typed.
    fn paste(app: &mut Snowkite, text: &str, tx: &mut Tx) -> bool {
        let Some(id) = focused(app, tx) else { return false };
        screen::paste(app, &id, text);
        true
    }
}

impl Panel for Terminal {
    /// Nothing while the session's panel is closed. For the bottom of the session's window, keyed "s-<id>", under all the
    /// rest: its height is a share of it.
    fn of(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
        let alone = app.part == Some(Part::Terminal);
        let window = if alone { "terminal".to_owned() } else { format!("s-{id}") };
        let panel = if open(app, id) { drawer(app, id, &window, cx) } else { el().key("terminal-closed") };
        if alone { col().key(window).w_full().grow(1.0).min_h(0.0).justify_end().child(panel) } else { panel }
    }
}

fn drawer(app: &Snowkite, session: &str, window: &str, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().session.terminal;
    let (width, height) = (cx.window_width(), cx.window_height());
    let narrow = width <= NARROW;
    // unknown before it is laid out: the whole window then
    let room = cx.layout_size(window).map_or(height, |[_, height]| height);
    let most = (room * if narrow { MOST_NARROW } else { MOST }).max(LEAST);
    let kept = app.state.workspace.tabs.height() as f32;
    let height = app.terminal.dragged.as_ref().filter(|(id, _)| id == session).map_or(kept, |(_, height)| *height).clamp(LEAST, most);
    let active = active(app, session);
    // the sunken surface of the page: a shade over the pane
    let c = &theme.colors;
    let ground = c.work_low.mix(c.shade_2.alpha(1.0), c.shade_2.a);

    let owner = session.to_owned();
    let mut body = col().key("terminal-body").w_full().grow(1.0).min_h(0.0).pt(sizes::SPACE_1).pl(sizes::SPACE_2);
    let mut inside =
        col().key("terminal-room").w_full().fill(c.canvas).grow(1.0).min_h(0.0).child(screen::measure()).on_layout(move |app: &mut Snowkite, [_, _, width, height]| {
            app.terminal.panels.entry(owner.clone()).or_default().room = (width, height);
        });
    if let Some(view) = active.as_ref().and_then(|id| app.terminal.views.get(id)) {
        let needle = app.terminal.panels.get(session).and_then(|panel| panel.find.as_ref()).map_or("", |find| find.needle.as_str());
        inside = inside.child(screen::screen(app, &view.tab.id, view, needle, cx));
    } else if active.is_none() {
        inside = inside.child(note("terminal-opening", words.opening, theme));
    }
    body = body.child(inside);

    let owner = session.to_owned();
    let panel = col()
        .key("terminal-panel")
        .role("region")
        .label(words.label)
        .w_full()
        .h(height)
        .fill(ground)
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| screen::panel_key(app, &owner, event, tx))
        .child(el().w_full().h(sizes::BORDER).fill(c.tint_3))
        .child(bar(app, session, active.as_deref(), narrow))
        .children(find::bar(app, session))
        .children(said_over(app, session, active.as_deref()))
        .child(body)
        .child(grip(session, height, most, theme));
    col().key(format!("terminal-of-{session}")).w_full().shrink_by(0.0).child(panel)
}

fn note(key: &str, words: &str, theme: &Theme) -> El {
    text(words.to_owned()).key(key.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted).wrap().w_full().padding(sizes::SPACE_2).role("status")
}

/// What is to be known of the shell: its computer is away, what was typed was not sent, some of the history is missing.
fn said_over(app: &Snowkite, session: &str, active: Option<&str>) -> Option<El> {
    let theme = &app.look.theme;
    if app.state.store.connection() == Connection::Live
        && let Some(away) = away_note("terminal-away", machine_of(session), Some(t().focus.machine_typing), &app.state.store, theme)
    {
        return Some(away.padding(sizes::SPACE_2));
    }
    let view = app.terminal.views.get(active?)?;
    if view.unsent {
        return Some(note("terminal-unsent", t().common.notices.not_connected, theme));
    }
    view.skipped.then(|| note("terminal-skipped", skipped(), theme))
}

/// The page keeps all that a shell writes, and has no words for this.
fn skipped() -> &'static str {
    match language() {
        "fr" => "La sortie est allée trop vite pour être gardée en entier\u{a0}: une partie de l’historique manque.",
        _ => "Output came too fast to be kept whole: some of the history was skipped.",
    }
}

/// The tabs, the button for a new one and the one that hides the panel.
fn bar(app: &Snowkite, session: &str, active: Option<&str>, narrow: bool) -> El {
    let theme = &app.look.theme;
    let words = &t().session.terminal;
    let listed = tabs_of(&app.state.workspace.tabs.book().tabs, session).map(|shell| (shell, false));
    let shells: Vec<(&TerminalTab, bool)> = listed.chain(app.terminal.lost_of(session).map(|view| (&view.tab, true))).collect();
    // what scrolls shrinks nothing in Rune: the tabs share the room the two buttons leave, then scroll
    let (basis, least) = if narrow { (128.0, 72.0) } else { (176.0, 88.0) };
    let taken = sizes::SPACE_2 + 3.0 * (sizes::HEIGHT + sizes::SPACE_1);
    let room = app.terminal.panels.get(session).map_or(0.0, |panel| panel.room.0) - taken;
    let share = (room + sizes::SPACE_1) / shells.len().max(1) as f32 - sizes::SPACE_1;
    let width = share.clamp(least, basis);
    let tabs = shells.into_iter().map(|(shell, lost)| tab(shell, lost, active == Some(shell.id.as_str()), width, theme));
    let (new, hide, search) = (session.to_owned(), session.to_owned(), session.to_owned());
    let bar = row()
        .key("terminal-bar")
        .w_full()
        .shrink_by(0.0)
        .items_center()
        .gap(sizes::SPACE_1)
        .px(sizes::SPACE_2)
        .py(sizes::SPACE_1)
        .child(row().key("terminal-tabs").role("tablist").label(words.tabs).grow(1.0).min_w(0.0).gap(sizes::SPACE_1).scroll_x().children(tabs))
        .child(
            icon_button("terminal-search", words.search, icons::search())
                .help((words.search_title)(screen::FIND_KEYS))
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| find::open(app, &search, tx))
                .build(theme),
        )
        .child(
            icon_button("terminal-new", words.new_tab, icons::plus())
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| edit(app, tx, |tabs, store, effects| tabs.open_tab(&new, None, None, store, effects)))
                .build(theme),
        )
        .child(
            icon_button("terminal-hide", words.hide, icons::chevron_down())
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| edit(app, tx, |tabs, store, effects| tabs.show(&hide, false, store, effects)))
                .build(theme),
        );
    col().w_full().shrink_by(0.0).child(bar).child(el().w_full().h(sizes::BORDER).fill(theme.colors.tint_2))
}

/// A tab: its shell's name, how it ended, and its cross. The kit's tabs have neither the end nor the font of code.
fn tab(shell: &TerminalTab, lost: bool, on: bool, width: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().session.terminal;
    let ended = shell.exit_code.map(|code| (words.ended)(code as f64)).or_else(|| lost.then(|| words.ended_title.to_owned()));
    let small = sizes::SMALL.lh(sizes::TEXT_XS * sizes::LEADING);
    let ink = if on && ended.is_none() { c.text } else { c.text_muted };
    let title = text(shell.title.clone()).key("words").font(small.mono()).color(ink).truncate().shrink().min_w(20.0).a11y_hidden();
    let said = ended.as_ref().map(|ended| {
        text(ended.clone()).key("ended").font(small).color(if shell.run.is_some() && shell.exit_code == Some(0) { c.reply } else { c.error }).truncate().shrink().a11y_hidden()
    });
    let name = ended.as_ref().map_or_else(|| shell.title.clone(), |ended| format!("{} {ended}", shell.title));
    let help = if ended.is_some() { words.ended_title.to_owned() } else { shell.title.clone() };
    let face = row().key(format!("terminal-tab-{}", shell.id)).grow(1.0).min_w(0.0).gap(sizes::SPACE_1).items_center().px(sizes::SPACE_2).py(sizes::SPACE_1);
    let face = face.radius(sizes::RADIUS_SM).focus_ring(2.0, -2.0, c.focus).cursor(Cursor::Pointer).help(help).child(title).children(said);
    let picked = shell.clone();
    let pick = move |app: &mut Snowkite, tx: &mut Tx| {
        let beside = chosen(app, &picked.session_id).cloned();
        app.terminal.panels.entry(picked.session_id.clone()).or_default().picked = lost.then(|| (picked.id.clone(), beside));
        if !lost {
            edit(app, tx, |tabs, _, effects| tabs.pick(&picked.session_id, &picked.id, effects));
        }
    };
    let face = headless::Button::new(face).label(name).on_press(pick).build().role("tab").a11y_selected(on);

    let (id, close) = (shell.id.clone(), (words.close)(&shell.title));
    let cross = row().key(format!("terminal-close-{id}")).size(20.0, 20.0).shrink_by(0.0).items_center().justify_center().radius(10.0).hover_group().hover_fill(c.tint_1);
    let cross = cross.focus_ring(2.0, 0.0, c.focus).cursor(Cursor::Pointer).help(close.clone());
    let cross = cross.child(icons::sized(icons::close(), sizes::ICON_XS).color(if on { c.text } else { c.text_muted }).group_color(c.text));
    let cross = headless::Button::new(cross).label(close).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if lost {
            // the server knows nothing of it any more
            app.terminal.lost.retain(|lost| *lost != id);
            app.terminal.views.remove(&id);
        } else {
            edit(app, tx, |tabs, store, effects| tabs.close(&id, store, effects));
        }
    });
    let whole = row().w(width).shrink_by(0.0).items_center().pr(2.0).radius(sizes::RADIUS_SM);
    if on { whole.fill(c.tint_2) } else { whole }.child(face).child(cross.build())
}

/// The edge of the panel, over it: dragged, or moved by the arrows. The kit's handle is between two panes side by side.
fn grip(session: &str, height: f32, most: f32, theme: &Theme) -> El {
    let words = &t().session.terminal;
    let owner = session.to_owned();
    el().key("terminal-grip")
        .absolute(0.0, -4.0)
        .w_full()
        .h(8.0)
        .role("separator")
        .orientation(rune::Orientation::Horizontal)
        .label(words.resize)
        .range_value(f64::from(height), f64::from(LEAST), f64::from(most))
        .focusable(true)
        // a drag leaves the keyboard where it is
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .hover_fill(theme.colors.accent_soft)
        .focus_fill(theme.colors.accent_soft)
        .cursor(Cursor::ResizeRow)
        .on_drag(move |app: &mut Snowkite, drag: &mut Drag, tx: &mut Tx| {
            let at = drag.window_point()[1];
            if drag.phase == Phase::Down {
                // the panel is drawn again while it moves: what it was is kept with the drag
                drag.set_data_xy([height, at]);
                return;
            }
            let [before, from] = drag.data_xy();
            let to = (before + from - at).clamp(LEAST, most);
            tx.instant();
            if drag.phase != Phase::Up {
                app.terminal.dragged = Some((owner.clone(), to));
                return;
            }
            app.terminal.dragged = None;
            // cut short, or not moved: as before
            if !drag.cancelled() && at != from {
                edit(app, tx, |tabs, _, effects| tabs.set_height(f64::from(to), effects));
            }
        })
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            let step = match event.key {
                Key::Up => STEP,
                Key::Down => -STEP,
                _ => return false,
            };
            if event.mods != rune::Mods::default() {
                return false;
            }
            edit(app, tx, |tabs, _, effects| tabs.set_height(f64::from((height + step).clamp(LEAST, most)), effects));
            true
        })
}
