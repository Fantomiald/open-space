//! Windows taken out of Atrium: each draws what its key says, from the same state as the main one.
//! `src/command/OutApp.tsx`, `src/command/OutControls.tsx` and `src/net/out.ts`; where they sit is `desktop::window`.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use atrium_core::protocol::{ClientMessage, Mod, Session, SessionState};
use atrium_core::rules::machines::machine_of;
use atrium_core::rules::session_names::display_name;
use atrium_core::state::desk::{self, PanelView};
use atrium_core::state::layout::Size;
use atrium_core::state::layout::out::{MOD_HEAD, OutTarget, out_key, out_size, parse_out};
use atrium_core::state::list::labels::is_running;
use atrium_core::state::store::Connection;
use atrium_core::state::thread::feed::running_drawings;
use atrium_core::state::{Change, State};
use atrium_core::words::t;
use rune::{CloseResponse, Cx, El, Key, KeyEvent, SharedWindowSpec, Tx, WindowHandle, col, row, text};
use serde_json::{Value, json};

use crate::desktop::{old_data, window};
use crate::keys::Shortcuts;
use crate::kit::buttons::{Tone, icon_button};
use crate::kit::frames::line;
use crate::screens::browser::Browser;
use crate::screens::menus::Item;
use crate::screens::mods::windows as mods;
use crate::screens::window::session::SessionWindow;
use crate::theme::sizes;
use crate::{Atrium, MAIN, Panel, Place, icons, window_spec};

#[cfg(test)]
mod tests;

/// Where the windows out are listed for the next start, beside where they sit (`desktop::window`).
const FILE: &str = "out-windows.json";

#[derive(Default)]
pub struct Out {
    /// the windows open now, by key
    open: BTreeMap<String, Opened>,
    /// those the user chose to keep above the others or not, open or closed since
    on_top: BTreeMap<String, bool>,
    /// the one that has the keyboard of the system
    pub front: Option<String>,
    /// those of the last start were opened again
    started: bool,
    folder: Option<PathBuf>,
    /// the frame being drawn has its controls: its place drew a head
    headed: Cell<bool>,
}

struct Opened {
    handle: WindowHandle,
    title: String,
}

impl Place for Out {
    fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        let Some(target) = cx.window_key().and_then(parse_out) else { return col() };
        app.out.headed.set(false);
        let body = match &target {
            OutTarget::Session { session_id } => SessionWindow::of(app, session_id, cx),
            OutTarget::Mod { mod_id } => mods::window(app, mod_id, cx),
            OutTarget::Browser { session_id, .. } => Browser::of(app, session_id, cx),
        };
        let c = &app.look.theme.colors;
        let ground = match target {
            OutTarget::Session { .. } => c.work,
            OutTarget::Mod { .. } => c.nav,
            OutTarget::Browser { .. } => c.canvas,
        };
        let page = col().key("out").w_full().h_full().fill(ground);
        if app.out.headed.get() {
            return page.child(body);
        }
        page.child(head(app, &target))
            .children((!matches!(target, OutTarget::Browser { .. })).then(|| line(&app.look.theme)))
            .child(col().w_full().grow(1.0).min_h(0.0).child(body))
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        if let Change::Desk(desk::Change::PopOut(key)) = change {
            take_out(app, key, tx);
        }
    }

    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        match tx.window_key().map(str::to_owned) {
            Some(key) if key != MAIN => follow(app, &key, tx),
            _ => start(app, tx),
        }
    }
}

/// The session a window is of, from its key.
pub fn session_of(window: Option<&str>) -> Option<&str> {
    window?.strip_prefix("session:")
}

/// Opens a window for a session that is shown, the main one left as it is. `Click::pop_out` takes it out of there.
pub fn open(session: &str, tx: &mut Tx) {
    let target = OutTarget::Session { session_id: session.to_owned() };
    tx.open_shared_window(spec(&target, None));
}

fn spec(target: &OutTarget, of_mod: Option<Size>) -> SharedWindowSpec<Atrium> {
    let Size { width, height } = out_size(target, of_mod);
    let mut spec = window_spec(out_key(target), "Atrium", (width.clamp(280.0, 2400.0) as f32, height.clamp(160.0, 1600.0) as f32));
    spec.on_key = Some(key);
    spec.on_focus = Some(|app, focused, tx| {
        let Some(key) = tx.window_key() else { return };
        if focused {
            app.out.front = Some(key.to_owned());
        } else if app.out.front.as_deref() == Some(key) {
            app.out.front = None;
        }
    });
    spec.on_close_request = Some(|app, tx| {
        if let Some(key) = tx.window_key().map(str::to_owned) {
            leave(app, &key, tx);
        }
        CloseResponse::Close
    });
    spec.on_open_failed = Some(failed);
    spec
}

/// Opens the window of this key, and what it shows leaves the main one; open already, it comes forward.
fn take_out(app: &mut Atrium, key: &str, tx: &mut Tx) {
    if app.out.open.contains_key(key) {
        tx.focus_window(key);
        return;
    }
    let Some(target) = parse_out(key) else { return };
    let of_mod = match &target {
        OutTarget::Mod { mod_id } => mod_of(&app.state, mod_id).map(|found| Size { width: found.width as f64, height: found.height as f64 }),
        _ => None,
    };
    let spec = spec(&target, of_mod);
    let kept = spec.options.always_on_top;
    let on_top = *app.out.on_top.entry(key.to_owned()).or_insert(kept);
    let handle = tx.open_shared_window(spec);
    if on_top != kept {
        window::keep_on_top(key, &handle, on_top);
    }
    app.out.open.insert(key.to_owned(), Opened { handle, title: String::new() });
    list(app, key, true);
    app.act(tx, |desk| {
        desk.note_out(key, true);
        if let OutTarget::Browser { session_id, lane } = &target {
            desk.show_lane(session_id, u64::from(*lane));
        }
    });
}

/// The window of this key closes: what it showed is no longer out.
fn leave(app: &mut Atrium, key: &str, tx: &mut Tx) {
    app.out.open.remove(key);
    if app.out.front.as_deref() == Some(key) {
        app.out.front = None;
    }
    list(app, key, false);
    if app.state.desk.ui().out.iter().any(|out| out == key) {
        app.act(tx, |desk| desk.note_out(key, false));
    }
}

fn close(app: &mut Atrium, tx: &mut Tx) {
    if let Some(key) = tx.window_key().map(str::to_owned) {
        leave(app, &key, tx);
        tx.close_window();
    }
}

fn give_back(app: &mut Atrium, tx: &mut Tx) -> bool {
    let Some(target) = tx.window_key().and_then(parse_out) else { return false };
    leave(app, &out_key(&target), tx);
    app.act(tx, |desk| desk.put_back(&target));
    true
}

/// Back into the main window, opened again when it was closed.
fn put_back(app: &mut Atrium, tx: &mut Tx) {
    if !give_back(app, tx) {
        return;
    }
    tx.close_window();
    match app.background.app_handle() {
        Some(handle) => handle.open(),
        None => tx.focus_window(MAIN),
    }
}

/// The system gave no window: what was taken out is shown where it was.
fn failed(app: &mut Atrium, why: &str, tx: &mut Tx) {
    eprintln!("Atrium could not open a window of its own: {why}");
    give_back(app, tx);
}

fn on_top(app: &Atrium, key: &str) -> bool {
    app.out.on_top.get(key).copied().unwrap_or(true)
}

fn toggle_on_top(app: &mut Atrium, tx: &mut Tx) {
    let Some(key) = tx.window_key().map(str::to_owned) else { return };
    let above = !on_top(app, &key);
    if let Some(opened) = app.out.open.get(&key) {
        window::keep_on_top(&key, &opened.handle, above);
        app.out.on_top.insert(key, above);
    }
}

fn session<'a>(state: &'a State, id: &str) -> Option<&'a Session> {
    state.sessions().iter().find(|session| session.id == id)
}

fn mod_of<'a>(state: &'a State, id: &str) -> Option<&'a Mod> {
    state.mods().iter().find(|found| found.id == id)
}

/// The server is there and no longer has it. A session of a machine that has not spoken yet is waited for.
fn gone(state: &State, target: &OutTarget) -> bool {
    if state.store.connection() != Connection::Live {
        return false;
    }
    match target {
        OutTarget::Mod { mod_id } => mod_of(state, mod_id).is_none(),
        OutTarget::Session { session_id: id } | OutTarget::Browser { session_id: id, .. } => {
            let waits = machine_of(id).and_then(|machine| state.store.machine(machine)).is_some_and(|machine| machine.heard.is_none() && !machine.shut());
            session(state, id).is_none() && !waits
        }
    }
}

/// Once a frame of a window out: it closes when what it shows is gone, bears its name, and marks what is seen in it.
fn follow(app: &mut Atrium, key: &str, tx: &mut Tx) -> bool {
    let Some(target) = parse_out(key) else { return false };
    if gone(&app.state, &target) {
        close(app, tx);
        return true;
    }
    let name = match &target {
        OutTarget::Mod { mod_id } => mod_of(&app.state, mod_id).map(|found| &found.name),
        OutTarget::Session { session_id } | OutTarget::Browser { session_id, .. } => session(&app.state, session_id).map(|session| &session.name),
    };
    let title = name.map_or_else(|| "Atrium".to_owned(), |name| format!("{name} · Atrium"));
    if let Some(opened) = app.out.open.get_mut(key).filter(|opened| opened.title != title) {
        tx.set_title(title.clone());
        opened.title = title;
    }
    let OutTarget::Session { session_id } = &target else { return false };
    let last = session(&app.state, session_id).map_or(0, |session| session.last_seq);
    if app.out.front.as_deref() != Some(key) || app.state.store.connection() != Connection::Live || app.state.store.seen().get(session_id).copied().unwrap_or(0) >= last {
        return false;
    }
    let effects = app.state.mark_seen(session_id, true);
    app.apply(effects, tx);
    true
}

/// Once, when the server has said what there is: the windows out at the last quit open again.
fn start(app: &mut Atrium, tx: &mut Tx) -> bool {
    if app.out.started || app.state.store.connection() != Connection::Live {
        return false;
    }
    app.out.started = true;
    if app.out.folder.is_none() {
        app.out.folder = old_data::own_folder();
    }
    let Some(folder) = &app.out.folder else { return false };
    let keys = listed(&read(folder));
    for key in &keys {
        if parse_out(key).is_some_and(|target| !gone(&app.state, &target)) {
            take_out(app, key, tx);
        } else {
            list(app, key, false);
        }
    }
    !keys.is_empty()
}

fn read(folder: &Path) -> Value {
    let saved = std::fs::read_to_string(folder.join(FILE)).ok().and_then(|text| serde_json::from_str(&text).ok());
    saved.filter(Value::is_object).unwrap_or_else(|| json!({ "open": [], "bounds": {}, "behind": [] }))
}

fn listed(saved: &Value) -> Vec<String> {
    saved["open"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// Writes that the window is out, or no longer. Not while the app quits: those still open are for the next start.
fn list(app: &Atrium, key: &str, out: bool) {
    let Some(folder) = app.out.folder.as_deref().filter(|_| app.memory.is_some()) else { return };
    let mut saved = read(folder);
    let mut open = listed(&saved);
    if open.iter().any(|each| each == key) == out {
        return;
    }
    open.retain(|each| each != key);
    if out {
        open.push(key.to_owned());
    }
    saved["open"] = json!(open);
    if let Err(why) = std::fs::write(folder.join(FILE), saved.to_string()) {
        eprintln!("Atrium could not remember its windows: {why}");
    }
}

/// A key no element took. The shortcuts are those of the main window: here, only the places' own keys and Escape.
fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
    type Hook = fn(&mut Atrium, &KeyEvent, &mut Tx) -> bool;
    let shortcuts: Hook = <Shortcuts as Place>::key;
    let taken = crate::PLACES.iter().filter(|place| !std::ptr::fn_addr_eq(place.key, shortcuts)).any(|place| (place.key)(app, event, tx));
    taken || (event.key == Key::Escape && escape(app, tx))
}

/// As in the main window: back to the conversation from another view, then the session at work is interrupted.
fn escape(app: &mut Atrium, tx: &mut Tx) -> bool {
    let Some(session) = session_of(tx.window_key()).and_then(|id| session(&app.state, id)) else { return false };
    let id = session.id.clone();
    let in_files = tx.focused_path().is_some_and(|path| path.contains("files"));
    let drawings = running_drawings(session);
    let messages: Vec<ClientMessage> = if app.state.store.aside(&id).is_some() {
        vec![ClientMessage::AsideClose { session_id: id }]
    } else if app.state.desk.ui().panel(&id) != PanelView::Thread && !in_files {
        app.act(tx, |desk| desk.set_panel(&id, PanelView::Thread));
        return true;
    } else if !drawings.is_empty() {
        drawings.into_iter().map(|worker_id| ClientMessage::StopWorker { session_id: id.clone(), worker_id }).collect()
    } else if is_running(session) && session.state != SessionState::Starting {
        vec![ClientMessage::Interrupt { session_id: id }]
    } else {
        return false;
    };
    app.act(tx, |desk| {
        for message in &messages {
            desk.send(message);
        }
    });
    true
}

/// What a window of its own has in its corner. The head of a session, a mod or a browser calls it when it is drawn in
/// one (`parse_out(cx.window_key())`): a window whose place draws none gets a plain head from here. A session has
/// only its close button there, the rest being in its menu: `rows`.
pub fn controls(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    app.out.headed.set(true);
    match cx.window_key().and_then(parse_out) {
        Some(target) => buttons(app, &target, !matches!(target, OutTarget::Session { .. })),
        None => row(),
    }
}

fn buttons(app: &Atrium, target: &OutTarget, all: bool) -> El {
    let (words, theme) = (&t().common.out, &app.look.theme);
    let tone = if matches!(target, OutTarget::Mod { .. }) { Tone::Secondary } else { Tone::Quiet };
    let above = on_top(app, &out_key(target));
    let mut controls = row().items_center().gap(4.0);
    if all {
        let pin = icon_button("out-pin", words.pin, if above { icons::pin() } else { icons::unpin() }).help(if above { words.unpin } else { words.pin });
        controls = controls
            .child(pin.pressed(above).tone(tone).on_press(toggle_on_top).build(theme))
            .child(icon_button("out-back", words.put_back, icons::put_back()).tone(tone).on_press(put_back).build(theme));
    }
    controls.child(icon_button("out-close", words.close, icons::close()).tone(tone).on_press(close).build(theme))
}

/// The rows the menu of a session has in its own window (`SessionActions::view`).
pub fn rows(app: &Atrium, session: &str) -> Vec<Item> {
    let words = &t().common.out;
    let (label, icon) = if on_top(app, &format!("session:{session}")) { (words.unpin, icons::unpin()) } else { (words.pin, icons::pin()) };
    vec![Item::new(label).key("out-pin").icon(icon).on_select(toggle_on_top), Item::new(words.put_back).key("out-back").icon(icons::put_back()).on_select(put_back)]
}

/// The head of a window whose place draws none: it carries the window, which has no title bar.
fn head(app: &Atrium, target: &OutTarget) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let named = |id: &str| session(&app.state, id).map(|session| display_name(&session.name, session.title.as_deref()).to_owned());
    let (name, icon, height, font, ground) = match target {
        OutTarget::Mod { mod_id } => {
            let found = mod_of(&app.state, mod_id);
            let icon = found.map(|found| icons::sized(icons::mod_icon(found.icon.as_str()), sizes::ICON_MD).color(c.accent));
            (found.map(|found| found.name.clone()), icon, MOD_HEAD as f32 - 1.0, sizes::HEADING, c.nav)
        }
        OutTarget::Session { session_id } => (named(session_id), None, MOD_HEAD as f32 - 1.0, sizes::HEADING, c.head),
        OutTarget::Browser { session_id, .. } => (named(session_id), None, 36.0, sizes::STRONG, c.field),
    };
    let name = text(name.unwrap_or_else(|| "Atrium".to_owned())).font(font).color(c.text).truncate();
    row()
        .key("out-head")
        .w_full()
        .h(height)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .fill(ground)
        .window_drag()
        .children(icon)
        .child(col().grow(1.0).min_w(0.0).child(name))
        .child(buttons(app, target, true))
}
