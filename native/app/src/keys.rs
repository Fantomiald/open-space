//! The keys of the whole window. Its `Place` hooks come before every screen's.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use rune::{Cx, El, Key, KeyEvent, Mods, Tx, el};
use snowkite_core::help::platform;
use snowkite_core::protocol::{ClientMessage, SessionExtras, SessionOptions, SessionState};
use snowkite_core::rules::folders::default_folder;
use snowkite_core::rules::shortcuts::{KeyNames, KeyPress, ShortcutAction, action_of, combo_keys, combo_of, resolve_shortcuts};
use snowkite_core::state::desk::{NewSessionDraft, PanelView, ProjectSearch, TeamView, ToastKind, View};
use snowkite_core::state::layout::docking::shift_slot;
use snowkite_core::state::layout::stack::Beside;
use snowkite_core::state::list::projects::{Project, active_project, projects_of};
use snowkite_core::state::store::scope;
use snowkite_core::state::thread::feed::{running_drawings, running_shells};
use snowkite_core::words::t;

use crate::desktop::background::{zoom_in, zoom_out, zoom_reset};
use crate::screens::accounts::claude::several;
use crate::screens::composer::r#box as message_box;
use crate::screens::composer::dictation;
use crate::screens::conversation::thread::{self, Thread};
use crate::screens::menus::{self, Leaving};
use crate::screens::sessions::{self, card};
use crate::screens::shared::marks::can;
use crate::screens::window::{out, session, tabs};
use crate::{MAIN, Place, Snowkite};

#[derive(Default)]
pub struct Shortcuts {
    /// The session whose tag editor is open, drawn by the rail.
    pub tag: Option<String>,
    /// the windows that last drew a modal dialog
    modals: RefCell<HashSet<String>>,
}

thread_local! {
    /// a modal dialog was drawn in the frame under way
    static MODAL: Cell<bool> = const { Cell::new(false) };
}

/// Called where a modal dialog is built (`kit::Dialog`, and the few built by hand): plain shortcuts stay out of it.
pub fn modal_drawn() {
    MODAL.set(true);
}

/// Around the drawing of a window: [`dialog`] then knows what that window shows.
pub(crate) fn noting_modals(app: &Snowkite, window: &str, draw: impl FnOnce() -> El) -> El {
    MODAL.set(false);
    let drawn = draw();
    let mut modals = app.shortcuts.modals.borrow_mut();
    if MODAL.take() {
        modals.insert(window.to_owned());
    } else {
        modals.remove(window);
    }
    drawn
}

/// The usual physical code of a character, for a headless key that has no physical one.
fn usual_code(key: &str) -> String {
    let mut letters = key.chars();
    match (letters.next(), letters.next()) {
        (Some(' '), None) => "Space".to_owned(),
        (Some(letter), None) if letter.is_ascii_alphabetic() => format!("Key{}", letter.to_ascii_uppercase()),
        (Some(digit), None) if digit.is_ascii_digit() => format!("Digit{digit}"),
        _ => String::new(),
    }
}

fn physical_code(event: &KeyEvent, tx: &Tx) -> String {
    let Some(key) = rune::dom_key(&event.key) else { return String::new() };
    let fallback = usual_code(&key);
    tx.physical_key().and_then(rune::dom_code).unwrap_or(&fallback).to_owned()
}

pub(crate) fn combo(event: &KeyEvent, tx: &Tx) -> Option<String> {
    let key = rune::dom_key(&event.key)?;
    let fallback = usual_code(&key);
    let code = tx.physical_key().and_then(rune::dom_code).unwrap_or(&fallback);
    let mods = event.mods;
    let mac = cfg!(target_os = "macos");
    if (mac && mods.ctrl && !mods.cmd) || (!mac && mods.logo) {
        return None;
    }
    combo_of(&KeyPress { key: key.as_ref(), code, meta: mac && (mods.cmd || mods.logo), ctrl: !mac && (mods.ctrl || mods.cmd), alt: mods.alt, shift: mods.shift })
}

/// A real dialog, not the launcher or a page that replaces the sessions.
pub fn dialog(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    app.shortcuts.modals.borrow().contains(MAIN)
        || ui.palette.is_some()
        || ui.project_search.is_some()
        || (ui.usage_open && several(app))
        || ui.whats_new_open
        || ui.settings_open
        || ui.secrets.is_some()
        || ui.board_open
        || ui.team_ask.is_some()
        || ui.naming_section.is_some()
        || ui.trust.is_some()
        || ui.branches_for.is_some()
        || ui.mod_connecting.is_some()
}

/// A dialog over this window: most are over the main one alone.
pub fn dialog_in(app: &Snowkite, window: Option<&str>) -> bool {
    if out::session_of(window).is_none() {
        return dialog(app);
    }
    let ui = app.state.desk.ui();
    let drawn = window.is_some_and(|window| app.shortcuts.modals.borrow().contains(window));
    drawn || ui.trust.is_some() || ui.branches_for.is_some() || ui.mod_connecting.is_some() || ui.secrets.is_some()
}

/// The keys of a shortcut as the user set them, empty when it has none.
pub fn keys_of(app: &Snowkite, action: ShortcutAction) -> String {
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let names = KeyNames { r#mod: platform::modifier(mac).into(), alt: platform::option(mac).into(), shift: platform::shift(mac).into(), mac };
    let keys = resolve_shortcuts(&own).get(action.as_str()).map(|combo| combo_keys(combo, &names)).unwrap_or_default();
    keys.join(if mac { "" } else { "+" })
}

fn selected(app: &Snowkite, tx: &Tx) -> Option<String> {
    out::shown_in(app, tx.window_key()).map(str::to_owned).or_else(|| app.state.opened().map(str::to_owned))
}

fn focus_opened(app: &Snowkite, tx: &mut Tx) {
    if let Some(id) = app.state.opened() {
        tabs::focus_session(app, id, tx);
    }
}

fn projects(app: &Snowkite) -> Vec<Project> {
    let store = &app.state.store;
    projects_of(store.sessions(), store.seen(), &app.state.teams.pipelines().runs, |id| store.machine(id).map(|machine| machine.listed.name.as_str()))
}

fn resolved(app: &Snowkite, event: &KeyEvent, tx: &Tx) -> Option<(ShortcutAction, bool)> {
    let combo = combo(event, tx)?;
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let action = action_of(&combo, &resolve_shortcuts(&own))?;
    Some((action, !combo.starts_with("Mod+")))
}

fn quick_options(app: &Snowkite) -> (SessionOptions, Option<String>) {
    let preferences = app.state.store.preferences();
    let roots = preferences.and_then(|preferences| preferences.roots.clone()).unwrap_or_default();
    let chosen = preferences.and_then(|preferences| preferences.default_folder.clone()).unwrap_or_default();
    let extras = SessionExtras {
        model: preferences.and_then(|preferences| preferences.model.clone()),
        effort: preferences.and_then(|preferences| preferences.effort.clone()),
        permission_mode: preferences.and_then(|preferences| preferences.permission_mode.clone()),
        ..SessionExtras::default()
    };
    let projects = projects(app);
    let picked = active_project(&projects, &app.state.desk.ui().project);
    let project = projects.iter().find(|project| project.folder == picked);
    let (cwd, machine) = match project {
        Some(project) => match &project.machine {
            Some(machine) => (project.path.clone(), Some(machine.clone())),
            None => (default_folder(&roots, &project.path).to_owned(), None),
        },
        None => (default_folder(&roots, &chosen).to_owned(), None),
    };
    (SessionOptions { cwd, extras }, machine)
}

#[allow(clippy::too_many_lines)]
fn run(app: &mut Snowkite, action: ShortcutAction, tx: &mut Tx) -> bool {
    match action {
        ShortcutAction::Search => {
            let open = app.state.desk.ui().palette.is_none();
            app.act(tx, |desk| desk.open_palette(open.then_some("")));
        }
        ShortcutAction::OpenFile | ShortcutAction::SearchFiles => {
            let open = app.state.desk.ui().project_search;
            let covered = open.is_none() && dialog(app);
            if app.state.opened().is_none() || out::session_of(tx.window_key()).is_some() || covered || !can(&app.state.store, "searchText", None) {
                return false;
            }
            let mode = if action == ShortcutAction::OpenFile { ProjectSearch::Files } else { ProjectSearch::Text };
            app.act(tx, |desk| desk.open_project_search((open != Some(mode)).then_some(mode)));
        }
        ShortcutAction::Settings => {
            let open = !app.state.desk.ui().settings_open;
            app.act(tx, |desk| desk.open_settings(open, None, None));
        }
        ShortcutAction::Usage => {
            // nothing would be drawn
            if !several(app) {
                return true;
            }
            let open = !app.state.desk.ui().usage_open;
            app.act(tx, |desk| desk.open_usage(open));
        }
        ShortcutAction::Terminal => {
            let id = selected(app, tx);
            let (_, effects) = app.state.edit(|state, effects| state.workspace.tabs.open_terminal(id.as_deref(), id.as_deref(), &state.store, effects));
            app.apply(effects, tx);
        }
        ShortcutAction::ThreadSearch => {
            if selected(app, tx).is_none() {
                return false;
            }
            if dialog(app) {
                return true;
            }
            return <Thread as Place>::key(app, &KeyEvent { key: Key::Command('f'), mods: Mods::CMD }, tx);
        }
        ShortcutAction::NewSession | ShortcutAction::QuickSession => {
            let dashboards = app.state.desk.ui().view == View::Dashboards;
            if action == ShortcutAction::QuickSession {
                let (options, machine) = quick_options(app);
                app.act(tx, |desk| {
                    if dashboards {
                        desk.set_view(View::Focus);
                    }
                    desk.create(options, machine);
                });
            } else {
                app.act(tx, |desk| {
                    if dashboards {
                        desk.set_view(View::Focus);
                    }
                    desk.open_new_session(Some(NewSessionDraft::default()));
                });
            }
        }
        ShortcutAction::NextWaiting => {
            if dialog(app) {
                return false;
            }
            let (found, effects) = app.state.show_next_waiting(true);
            app.apply(effects, tx);
            if found {
                focus_opened(app, tx);
            } else {
                app.act(tx, |desk| desk.toast(ToastKind::Info, t().focus.open_tabs.none_waiting));
            }
        }
        ShortcutAction::LastTab => {
            if dialog(app) || !app.act(tx, |desk| desk.show_last_tab()) {
                return false;
            }
            focus_opened(app, tx);
        }
        ShortcutAction::Dictate => {
            let id = selected(app, tx).filter(|_| out::session_of(tx.window_key()).is_some() || !app.state.desk.ui().launcher_open);
            return !dialog_in(app, tx.window_key()) && dictation::toggle(app, id.as_deref(), tx);
        }
        ShortcutAction::TagSession => {
            let Some(id) = selected(app, tx) else { return false };
            app.shortcuts.tag = Some(id);
        }
        ShortcutAction::WindowLeft | ShortcutAction::WindowRight => {
            let Some(id) = selected(app, tx) else { return false };
            let ui = app.state.desk.ui();
            if ui.zoomed.is_some() || ui.sessions_covered() || dialog(app) {
                return false;
            }
            let toward = if action == ShortcutAction::WindowLeft { Beside::Before } else { Beside::After };
            let to = shift_slot(&ui.columns, &id, toward);
            app.act(tx, |desk| {
                desk.dock_window(&id, to);
            });
        }
        ShortcutAction::NextSession | ShortcutAction::PreviousSession => {
            if dialog(app) {
                return false;
            }
            let Some(id) = sessions::beside(app, action == ShortcutAction::NextSession) else { return false };
            app.show(&id, tx);
            focus_opened(app, tx);
        }
        ShortcutAction::PreviousAsk | ShortcutAction::NextAsk => {
            let Some(id) = selected(app, tx).filter(|_| !dialog(app)) else { return false };
            if tx.text_focused() && !app.message_box.text(&id).is_empty() {
                return false;
            }
            thread::go_to_ask(&id, action == ShortcutAction::NextAsk, tx);
        }
        ShortcutAction::FocusMessage => {
            let Some(id) = selected(app, tx).filter(|_| !dialog(app)) else { return false };
            message_box::focus(app, &id, tx);
        }
        ShortcutAction::RenameSession => {
            let Some(id) = selected(app, tx).filter(|_| !dialog(app) && can(&app.state.store, "rename", None)) else { return false };
            session::write_name(app, &id, tx);
        }
        ShortcutAction::PinSession => {
            let Some(id) = selected(app, tx).filter(|_| !dialog(app)) else { return false };
            return menus::turn_pin(app, &id, tx);
        }
        ShortcutAction::RestSession => {
            let Some(id) = selected(app, tx).filter(|_| !dialog(app) && can(&app.state.store, "rest", None)) else { return false };
            session::leave(app, &id, Leaving::Rest, tx);
        }
        ShortcutAction::CloseSession => {
            let Some(id) = selected(app, tx).filter(|_| !dialog(app)) else { return false };
            app.close(&id, tx);
        }
        ShortcutAction::Changes | ShortcutAction::Files | ShortcutAction::Browser => {
            let Some(id) = selected(app, tx).filter(|_| !dialog(app)) else { return false };
            let view = match action {
                ShortcutAction::Changes => PanelView::Changes,
                ShortcutAction::Files => PanelView::Files,
                _ => PanelView::Browser,
            };
            let view = if app.state.desk.ui().panel(&id) == view { PanelView::Thread } else { view };
            app.act(tx, |desk| desk.set_panel(&id, view));
        }
        ShortcutAction::WindowZoom => {
            let Some(id) = selected(app, tx) else { return false };
            let ui = app.state.desk.ui();
            if ui.sessions_covered() || dialog(app) {
                return false;
            }
            let zoom = ui.zoomed.is_none().then_some(id);
            app.act(tx, |desk| desk.zoom(zoom.as_deref()));
        }
    }
    true
}

fn escape(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if app.shortcuts.tag.take().is_some() || card::escape(app, tx) {
        return true;
    }
    if dialog(app) {
        return false;
    }
    let ui = app.state.desk.ui();
    if !ui.escape_reaches_sessions() {
        if ui.mod_page.is_some() && !ui.settings_open && !tx.text_focused() {
            app.act(tx, |desk| desk.open_mod_page(None));
            return true;
        }
        return false;
    }
    if ui.launcher_open {
        app.act(tx, |desk| desk.close_launcher());
        return true;
    }
    let Some(id) = selected(app, tx) else { return false };
    if stop(app, &id, tx) {
        return true;
    }
    if app.state.desk.ui().zoomed.is_some() {
        app.act(tx, |desk| desk.zoom(None));
        return true;
    }
    // a tab stays: it is closed by its cross
    if !tx.text_focused() && !app.state.desk.tabbed() {
        app.close(&id, tx);
        return true;
    }
    false
}

/// What Escape does in a session, in the main window or in one of its own (`src/command/stopOnEscape.ts`): closes the
/// side question, then a panel, then stops what is under way.
#[allow(clippy::too_many_lines)]
pub fn stop(app: &mut Snowkite, id: &str, tx: &mut Tx) -> bool {
    let id = id.to_owned();
    if app.state.store.aside(&id).is_some() {
        app.act(tx, |desk| {
            desk.send(&ClientMessage::AsideClose { session_id: id.clone() });
        });
        return true;
    }
    // the Files view, by its own key: a row of another panel may hold a path that says "files"
    let in_files = tx.focus_within(&format!("files-{id}"));
    if app.state.desk.ui().panel(&id) != PanelView::Thread && !in_files {
        app.act(tx, |desk| desk.set_panel(&id, PanelView::Thread));
        return true;
    }
    let Some(session) = app.state.store.sessions().iter().find(|session| session.id == id).cloned() else { return false };
    let drawings = running_drawings(&session);
    if !drawings.is_empty() {
        app.act(tx, |desk| {
            for worker in &drawings {
                desk.send(&ClientMessage::StopWorker { session_id: id.clone(), worker_id: worker.clone() });
            }
        });
        return true;
    }
    let halt = session.team.as_ref().and_then(|team| {
        if app.state.desk.ui().team_view(&team.run_id) != TeamView::Salon {
            return None;
        }
        let run = app.state.teams.pipelines().runs.iter().find(|run| run.id == team.run_id)?;
        if run.ended == Some(true) || run.halted == Some(true) {
            return None;
        }
        let working = run
            .members
            .iter()
            .filter_map(|member| member.session_id.as_deref())
            .filter_map(|id| app.state.store.sessions().iter().find(|session| session.id == id))
            .any(|session| matches!(session.state, SessionState::Work | SessionState::Perm));
        working.then(|| run.id.clone())
    });
    if let Some(run) = halt {
        app.act(tx, |desk| {
            desk.send(&ClientMessage::HaltTeamRun { run_id: run });
        });
        return true;
    }
    let shells = app.state.store.log(&id).map_or_else(Vec::new, |log| running_shells(log.events()));
    let working = matches!(session.state, SessionState::Work | SessionState::Perm);
    if working || !shells.is_empty() {
        let may_stop = scope::can(app.state.store.scope(), "stopShell", None);
        app.act(tx, |desk| {
            if may_stop {
                for shell in &shells {
                    desk.send(&ClientMessage::StopShell { session_id: id.clone(), shell_id: shell.clone() });
                }
            }
            if working {
                desk.send(&ClientMessage::Interrupt { session_id: id.clone() });
            }
        });
        return true;
    }
    false
}

/// The arrows of a shortcut while a field has the keyboard: it would keep them to move in what is typed.
pub fn over_field(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(event.key, Key::Left | Key::Right | Key::Up | Key::Down) || !event.mods.cmd || !tx.text_focused() {
        return false;
    }
    // a window of its own has none of them
    if out::session_of(tx.window_key()).is_some() {
        return false;
    }
    resolved(app, event, tx).is_some_and(|(action, plain)| !plain && run(app, action, tx))
}

/// The one shortcut of a session in its own window: its dictation. The keys of the zoom work there too, for every window.
pub fn dictates(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    match resolved(app, event, tx) {
        Some((action, _)) => action == ShortcutAction::Dictate && run(app, action, tx),
        None => zooms(app, event, tx, cfg!(target_os = "macos")),
    }
}

/// The keys of the zoom where the system has no View menu to take them, everywhere but on a Mac (see [`typed_plus`]).
fn zooms(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx, mac: bool) -> bool {
    let mods = event.mods;
    if mac || !mods.cmd || mods.alt || mods.logo {
        return false;
    }
    match event.key {
        Key::Command('=' | '+') => zoom_in(app, tx),
        Key::Command('-') => zoom_out(app, tx),
        Key::Command('0') => zoom_reset(app, tx),
        _ => return false,
    }
    true
}

/// The keys of the tabs in a browser: Command with w, t and the digits, by their place on the keyboard, and Control+Tab.
fn tab_key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx, mac: bool) -> bool {
    let mods = event.mods;
    if mods.alt || (!mac && mods.logo) || dialog(app) {
        return false;
    }
    if event.key == Key::Tab {
        let control = if mac { mods.ctrl && !mods.cmd } else { mods.ctrl || mods.cmd };
        return control && tabs::go_beside(app, !mods.shift, tx);
    }
    if !mods.cmd || (mac && mods.ctrl) {
        return false;
    }
    match event.key {
        Key::Command('t') if mods.shift => return tabs::reopen_last(app, tx),
        _ if mods.shift => return false,
        Key::Command('w') => return tabs::close_current(app, tx),
        Key::Command('t') => return run(app, ShortcutAction::NewSession, tx),
        _ => {}
    }
    let code = physical_code(event, tx);
    let Some(digit) = code.strip_prefix("Digit").and_then(|digit| digit.parse::<usize>().ok()).filter(|digit| (1..=9).contains(digit)) else { return false };
    tabs::go_to(app, digit, tx);
    true
}

fn project_digit(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = event.mods;
    if !mods.alt || mods.cmd || mods.ctrl || mods.shift || tx.text_focused() || dialog(app) {
        return false;
    }
    let code = physical_code(event, tx);
    let Some(digit) = code.strip_prefix("Digit").and_then(|digit| digit.parse::<usize>().ok()).filter(|digit| (1..=9).contains(digit)) else { return false };
    let projects = projects(app);
    let Some(project) = projects.get(digit - 1) else { return true };
    let draft = if project.machine.is_some() { NewSessionDraft::default() } else { NewSessionDraft { folder: Some(project.folder.clone()), ..NewSessionDraft::default() } };
    app.act(tx, |desk| desk.open_new_session(Some(draft)));
    true
}

/// Zooms in on cmd and a typed + (number pad): macOS matches the character typed, and + is not =, so no menu item hears it.
pub(crate) fn typed_plus(app: &mut Snowkite, event: &KeyEvent, mac: bool) -> bool {
    let taken = mac && event.mods.cmd && !event.mods.ctrl && !event.mods.alt && event.key == Key::Command('+');
    if taken {
        app.look.zoom_by(1);
    }
    taken
}

impl Place for Shortcuts {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        let id = app.shortcuts.tag.as_deref()?;
        Some(el().key("tag-editor").child(crate::screens::rail::tag_editor(app, id, cx)))
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        key_on(app, event, tx, cfg!(target_os = "macos"))
    }
}

/// [`Shortcuts::key`] on a Mac or elsewhere.
fn key_on(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx, mac: bool) -> bool {
    if mac && event.mods.cmd && matches!(event.key, Key::Command('q' | 'w' | 'h' | 'm')) {
        return event.key == Key::Command('w') && tab_key(app, event, tx, mac);
    }
    if event.key == Key::Escape {
        return escape(app, tx);
    }
    if let Some((action, plain)) = resolved(app, event, tx) {
        if (plain || matches!(action, ShortcutAction::NewSession | ShortcutAction::QuickSession)) && (tx.text_focused() || dialog(app)) {
            return false;
        }
        if run(app, action, tx) {
            return true;
        }
    } else if zooms(app, event, tx, mac) || tab_key(app, event, tx, mac) {
        return true;
    }
    if typed_plus(app, event, mac) {
        return true;
    }
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let thread_changed = resolve_shortcuts(&own).get("threadSearch").is_some_and(|combo| combo != "Mod+f");
    if thread_changed && event.mods.cmd && matches!(event.key, Key::Command('f')) {
        return true;
    }
    project_digit(app, event, tx)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use crate::testing::{Window, nowhere};
    use crate::{Snowkite, app};
    use futures::channel::mpsc::unbounded;
    use rune::{Env, Key, KeyEvent, Mods, PhysicalKeyCode};
    use serde_json::{Value, json};
    use snowkite_core::Part;
    use snowkite_core::net::link::{News, Outbox};
    use snowkite_core::protocol;
    use snowkite_core::state::desk::PanelView;

    fn hears(window: &mut Window, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        window.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        window.frame();
    }

    fn make_window(outbox: Outbox, sessions: Vec<Value>, preferences: Value) -> Window {
        let mut window = Window::new(outbox);
        hears(&mut window, json!({ "t": "hello", "sessions": sessions, "preferences": preferences }));
        window
    }

    fn window_with(sessions: Vec<Value>, preferences: Value) -> Window {
        let (outbox, _) = nowhere();
        make_window(outbox, sessions, preferences)
    }

    fn sent_window(sessions: Vec<Value>, preferences: Value) -> (Window, Receiver<String>) {
        let (outbox, _, sent) = Outbox::kept();
        (make_window(outbox, sessions, preferences), sent)
    }

    fn window() -> Window {
        window_with(vec![], json!({}))
    }

    fn raw_hears(window: &mut Window, value: Value) {
        let text = value.to_string();
        window.rt.update(|app, tx| snowkite_core::net::link::news(&text).for_each(|one| app.hear(one, tx)));
        window.frame();
    }

    fn terminal_window() -> (Window, Receiver<String>) {
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = app(Snowkite::new(outbox, news, None, Some(Part::Terminal))).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        let mut window = Window { rt };
        raw_hears(&mut window, json!({ "t": "hello", "sessions": [session("a", "wait")] }));
        raw_hears(&mut window, json!({ "t": "terminalTabs", "available": true, "tabs": [{ "id": "t1", "sessionId": "a", "title": "zsh" }] }));
        raw_hears(&mut window, json!({ "t": "terminalOutput", "terminalId": "t1", "data": "$ ", "replay": true }));
        while sent.try_recv().is_ok() {}
        (window, sent)
    }

    fn session(id: &str, state: &str) -> Value {
        json!({ "id": id, "name": id, "title": null, "state": state, "cwd": format!("/work/{id}") })
    }

    fn show_all(window: &mut Window, ids: &[&str]) {
        for id in ids.iter().skip(1) {
            let id = (*id).to_owned();
            window.rt.update(|app, tx| app.show_beside(&id, tx));
        }
        window.frame();
    }

    fn press(window: &mut Window, key: Key, mods: Mods) {
        window.rt.key(KeyEvent { key, mods });
        window.frame();
    }

    fn focus_message(window: &mut Window, id: &str) {
        window.rt.update(|_, tx| tx.focus_in(format!("s-{id}"), "message", true));
        window.frame();
    }

    fn messages(sent: &Receiver<String>) -> Vec<Value> {
        sent.try_iter().map(|message| serde_json::from_str(&message).expect("a sent message")).collect()
    }

    #[test]
    fn search_toggles_the_palette() {
        let mut window = window();
        press(&mut window, Key::Command('k'), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().palette.is_some());
        press(&mut window, Key::Command('k'), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().palette.is_none());
    }

    #[test]
    fn settings_toggles_its_page() {
        let mut window = window();
        press(&mut window, Key::Command(','), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().settings_open);
        press(&mut window, Key::Command(','), Mods::CMD);
        assert!(!window.rt.state.state.desk.ui().settings_open);
    }

    fn accounts(window: &mut Window, ids: &[&str]) {
        let accounts: Vec<Value> = ids.iter().map(|id| json!({ "id": id, "name": id, "loggedIn": true })).collect();
        hears(window, json!({ "t": "accounts", "accounts": accounts }));
    }

    #[test]
    fn usage_toggles_its_panel() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        accounts(&mut window, &["home", "work"]);
        press(&mut window, Key::Command('u'), Mods::CMD | Mods::SHIFT);
        assert!(window.rt.state.state.desk.ui().usage_open);
        press(&mut window, Key::Text("n".into()), Mods::NONE);
        assert!(!window.rt.state.state.desk.ui().launcher_open, "behind the panel");
        press(&mut window, Key::Command('u'), Mods::CMD | Mods::SHIFT);
        assert!(!window.rt.state.state.desk.ui().usage_open);
    }

    #[test]
    fn usage_does_nothing_with_a_single_account() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        accounts(&mut window, &["home"]);
        press(&mut window, Key::Command('u'), Mods::CMD | Mods::SHIFT);
        assert!(!window.rt.state.state.desk.ui().usage_open);
        press(&mut window, Key::Text("n".into()), Mods::NONE);
        assert!(window.rt.state.state.desk.ui().launcher_open);
    }

    #[test]
    fn plain_keys_come_back_when_the_other_account_goes_under_the_open_usage() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        accounts(&mut window, &["home", "work"]);
        press(&mut window, Key::Command('u'), Mods::CMD | Mods::SHIFT);
        accounts(&mut window, &["home"]);
        press(&mut window, Key::Text("n".into()), Mods::NONE);
        assert!(window.rt.state.state.desk.ui().launcher_open);
    }

    /// Control as a system other than macOS says it.
    const CONTROL: Mods = Mods { cmd: true, ctrl: true, ..Mods::NONE };

    /// A key no element took, as the window hears it on a Mac or elsewhere: whether it was taken, and the zoom after it.
    fn heard(window: &mut Window, key: Key, mods: Mods, mac: bool) -> (bool, f32) {
        let mut taken = false;
        window.rt.update(|app, tx| taken = super::key_on(app, &KeyEvent { key, mods }, tx, mac));
        window.frame();
        (taken, window.rt.state.look.zoom())
    }

    #[test]
    fn control_zooms_the_window_where_no_menu_does() {
        let mut window = window();
        let shifted = CONTROL | Mods::SHIFT;
        for (key, mods, larger) in [('=', CONTROL, true), ('+', CONTROL, true), ('+', shifted, true), ('=', shifted, true), ('-', CONTROL, false)] {
            let (taken, zoom) = heard(&mut window, Key::Command(key), mods, false);
            assert!(taken && if larger { zoom > 1.0 } else { zoom < 1.0 }, "{key} {mods:?}: {zoom}");
            assert_eq!(heard(&mut window, Key::Command('0'), CONTROL, false), (true, 1.0), "back from {key}");
        }
    }

    #[test]
    fn the_zoom_keys_of_a_mac_stay_with_its_menu() {
        let mut window = window();
        window.rt.update(|app, _| app.look.zoom_by(1));
        let zoom = window.rt.state.look.zoom();
        for (key, mods) in [('=', Mods::CMD), ('-', Mods::CMD), ('0', Mods::CMD), ('=', CONTROL), ('+', CONTROL), ('-', CONTROL), ('0', CONTROL)] {
            assert_eq!(heard(&mut window, Key::Command(key), mods, true), (false, zoom), "{key} {mods:?}");
        }
        // + is not =, the character of the menu's item: with cmd alone the window takes it
        let (taken, larger) = heard(&mut window, Key::Command('+'), Mods::CMD, true);
        assert!(taken && larger > zoom, "{larger}");
    }

    #[test]
    fn other_modifiers_do_not_zoom() {
        let mut window = window();
        for mods in [CONTROL | Mods::ALT, CONTROL | Mods::LOGO] {
            assert_eq!(heard(&mut window, Key::Command('='), mods, false), (false, 1.0), "{mods:?}");
        }
        assert_eq!(heard(&mut window, Key::Text("-".into()), Mods::NONE, false), (false, 1.0));
    }

    #[test]
    fn a_shortcut_of_the_user_wins_over_the_zoom() {
        let mut window = window_with(vec![], json!({ "shortcuts": { "search": "Mod+-" } }));
        assert_eq!(heard(&mut window, Key::Command('-'), CONTROL, false), (true, 1.0));
        assert!(window.rt.state.state.desk.ui().palette.is_some());
    }

    #[test]
    fn a_minus_alone_is_typed_in_a_field() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        focus_message(&mut window, "a");
        press(&mut window, Key::Text("-".into()), Mods::NONE);
        assert_eq!(window.rt.state.message_box.text("a"), "-");
        assert_eq!(window.rt.state.look.zoom(), 1.0);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn control_zooms_while_a_field_has_the_keyboard() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        focus_message(&mut window, "a");
        press(&mut window, Key::Command('='), CONTROL);
        assert!(window.rt.state.look.zoom() > 1.0);
        assert_eq!(window.rt.state.message_box.text("a"), "");
    }

    #[test]
    fn new_session_opens_the_launcher_outside_a_field() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        press(&mut window, Key::Text("n".into()), Mods::NONE);
        assert!(window.rt.state.state.desk.ui().launcher_open);
    }

    #[test]
    fn quick_session_creates_in_the_default_folder() {
        let preferences = json!({ "roots": ["/work"], "defaultFolder": "/work/app", "model": "made-up-model", "effort": "high", "permissionMode": "auto" });
        let (mut window, sent) = sent_window(vec![], preferences);
        while sent.try_recv().is_ok() {}
        press(&mut window, Key::Text("N".into()), Mods::SHIFT);
        let messages = messages(&sent);
        let create = messages.iter().find(|message| message["t"] == "create").expect("a create");
        assert_eq!(create["options"]["cwd"], "/work/app");
        assert_eq!(create["options"]["model"], "made-up-model");
        assert_eq!(create["options"]["effort"], "high");
        assert_eq!(create["options"]["permissionMode"], "auto");
    }

    #[test]
    fn terminal_shortcut_opens_the_sessions_terminal() {
        let (mut window, sent) = sent_window(vec![session("a", "wait")], json!({ "terminalMode": "external" }));
        while sent.try_recv().is_ok() {}
        press(&mut window, Key::Command('t'), Mods::CMD | Mods::ALT);
        let messages = messages(&sent);
        let open = messages.iter().find(|message| message["t"] == "openTerminal").expect("an open terminal");
        assert_eq!(open["sessionId"], "a");
    }

    #[test]
    fn tag_shortcut_opens_the_editor_and_escape_closes_it_first() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        press(&mut window, Key::Text("t".into()), Mods::NONE);
        assert!(window.rt.find("tag-editor").is_some());
        press(&mut window, Key::Escape, Mods::NONE);
        assert!(window.rt.find("tag-editor").is_none());
        assert_eq!(window.rt.state.state.opened(), Some("a"));
    }

    #[test]
    fn a_changed_shortcut_replaces_the_default() {
        let mut window = window_with(vec![], json!({ "shortcuts": { "search": "Mod+p" } }));
        press(&mut window, Key::Command('p'), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().palette.is_some());
        press(&mut window, Key::Command('p'), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().palette.is_none());
        press(&mut window, Key::Command('k'), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().palette.is_none(), "the old default no longer fires");
    }

    #[test]
    fn a_changed_thread_search_uses_the_existing_search_bar() {
        let mut window = window_with(vec![session("a", "wait")], json!({ "shortcuts": { "threadSearch": "Mod+g" } }));
        press(&mut window, Key::Command('g'), Mods::CMD);
        assert!(window.rt.find("s-a/feed/find/query").is_some());
        press(&mut window, Key::Escape, Mods::NONE);
        assert!(window.rt.find("s-a/feed/find/query").is_none());
        press(&mut window, Key::Command('f'), Mods::CMD);
        assert!(window.rt.find("s-a/feed/find/query").is_none(), "the old default no longer fires");
    }

    #[test]
    fn window_shortcuts_move_and_zoom_the_focused_session() {
        let mut window = window_with(vec![session("a", "wait"), session("b", "wait"), session("c", "wait")], json!({}));
        show_all(&mut window, &["a", "b", "c"]);
        let id = window.rt.state.state.opened().expect("a focused session").to_owned();
        let before = window.rt.state.state.desk.ui().columns.clone();
        press(&mut window, Key::Right, Mods::CMD | Mods::ALT);
        assert_ne!(window.rt.state.state.desk.ui().columns, before);
        press(&mut window, Key::Left, Mods::CMD | Mods::ALT);
        assert_eq!(window.rt.state.state.desk.ui().columns, before);
        press(&mut window, Key::Up, Mods::CMD | Mods::ALT);
        assert_eq!(window.rt.state.state.desk.ui().zoomed.as_deref(), Some(id.as_str()));
        press(&mut window, Key::Up, Mods::CMD | Mods::ALT);
        assert_eq!(window.rt.state.state.desk.ui().zoomed, None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_typed_plus_with_cmd_alone_zooms_in_one_step() {
        let mut window = window();
        let normal = window.rt.state.look.zoom();
        for mods in [Mods::NONE, Mods { ctrl: true, ..Mods::NONE }, Mods::CMD | Mods::ALT, Mods { ctrl: true, ..Mods::CMD }] {
            press(&mut window, Key::Command('+'), mods);
            assert_eq!(window.rt.state.look.zoom(), normal, "{mods:?}");
        }
        window.rt.update(|app, _| app.look.zoom_by(1));
        let one_step = window.rt.state.look.zoom();
        window.rt.update(|app, _| app.look.zoom_reset());
        press(&mut window, Key::Command('+'), Mods::CMD);
        assert_eq!(window.rt.state.look.zoom(), one_step);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_typed_plus_zooms_from_the_terminal_and_sends_nothing_to_the_shell() {
        let (mut window, sent) = terminal_window();
        window.rt.update(|_, tx| tx.focus_in("s-a", "terminal", true));
        window.frame();
        let normal = window.rt.state.look.zoom();
        press(&mut window, Key::Command('+'), Mods::CMD);
        assert!(window.rt.state.look.zoom() > normal);
        assert!(messages(&sent).iter().all(|message| message["t"] != "terminalInput"));
    }

    #[test]
    fn escape_closes_one_layer_at_a_time() {
        let mut window = window_with(vec![session("a", "wait"), session("b", "wait")], json!({}));
        show_all(&mut window, &["a", "b"]);
        window.rt.update(|app, tx| {
            app.act(tx, |desk| {
                desk.open_new_session(Some(Default::default()));
                desk.show_panel(PanelView::Changes);
                desk.zoom(Some("b"));
            });
        });
        window.frame();
        assert!(window.rt.state.state.desk.ui().launcher_open);

        press(&mut window, Key::Escape, Mods::NONE);
        assert!(!window.rt.state.state.desk.ui().launcher_open);
        assert_eq!(window.rt.state.state.desk.ui().panel("b"), PanelView::Changes);
        assert_eq!(window.rt.state.state.desk.ui().zoomed.as_deref(), Some("b"));

        press(&mut window, Key::Escape, Mods::NONE);
        assert_eq!(window.rt.state.state.desk.ui().panel("b"), PanelView::Thread);
        assert_eq!(window.rt.state.state.desk.ui().zoomed.as_deref(), Some("b"));

        press(&mut window, Key::Escape, Mods::NONE);
        assert_eq!(window.rt.state.state.desk.ui().zoomed, None);
        assert_eq!(window.rt.state.state.opened(), Some("b"));

        press(&mut window, Key::Escape, Mods::NONE);
        assert_eq!(window.rt.state.state.opened(), Some("a"));
    }

    #[test]
    fn escape_interrupts_a_working_session_before_closing_it() {
        let (mut window, sent) = sent_window(vec![session("a", "work")], json!({}));
        while sent.try_recv().is_ok() {}
        press(&mut window, Key::Escape, Mods::NONE);
        assert!(messages(&sent).iter().any(|message| message["t"] == "interrupt" && message["sessionId"] == "a"));
        assert_eq!(window.rt.state.state.opened(), Some("a"));
    }

    #[test]
    fn escape_stays_with_the_files_view_that_has_the_keyboard() {
        let (mut window, sent) = sent_window(vec![session("a", "work")], json!({}));
        window.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Files)));
        window.frame();
        raw_hears(&mut window, json!({ "t": "folder", "sessionId": "a", "folder": "", "entries": [{ "name": "main.rs", "folder": false }] }));
        window.rt.update(|_, tx| tx.focus_in("files-a", "files-a-tree", true));
        window.frame();
        assert_eq!(window.rt.presented_focus_key(), Some("files-a-tree"));
        while sent.try_recv().is_ok() {}
        press(&mut window, Key::Escape, Mods::NONE);
        assert_eq!(window.rt.state.state.desk.ui().panel("a"), PanelView::Files);
    }

    /// The keys of the Git panel hold the paths of its files: one named "files" is not the Files view.
    #[test]
    fn escape_closes_the_git_panel_from_a_row_whose_path_says_files() {
        let (mut window, sent) = sent_window(vec![session("a", "work")], json!({}));
        window.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Changes)));
        let file = json!({ "path": "src/files/a.ts", "status": "modified", "added": 3, "removed": 1, "patch": "", "mine": true });
        let repo = json!({ "root": "/work/a", "name": "a", "branch": "export", "base": "main", "onBase": false, "behind": 0, "unpushed": 0, "published": true,
            "remote": null, "files": [file], "more": 0, "commits": [] });
        raw_hears(&mut window, json!({ "t": "git", "sessionId": "a", "state": { "repos": [repo] } }));
        window.rt.click("git-tick-src/files/a.ts");
        window.frame();
        while sent.try_recv().is_ok() {}
        press(&mut window, Key::Escape, Mods::NONE);
        assert_eq!(window.rt.state.state.desk.ui().panel("a"), PanelView::Thread);
        assert!(!messages(&sent).iter().any(|message| message["t"] == "interrupt"), "the agent goes on");
    }

    #[test]
    fn plain_keys_type_in_a_field_while_modified_shortcuts_still_work() {
        let mut window = window_with(vec![session("a", "wait")], json!({ "shortcuts": { "newSession": "Mod+n" } }));
        focus_message(&mut window, "a");
        press(&mut window, Key::Text("n".into()), Mods::NONE);
        assert_eq!(window.rt.state.message_box.text("a"), "n");
        assert!(!window.rt.state.state.desk.ui().launcher_open);
        press(&mut window, Key::Command('n'), Mods::CMD);
        assert!(!window.rt.state.state.desk.ui().launcher_open, "new session stays out of a field even with Mod");
        press(&mut window, Key::Command('k'), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().palette.is_some());
    }

    #[test]
    fn plain_and_new_session_keys_stay_out_of_a_dialog() {
        let mut window = window_with(vec![session("a", "wait")], json!({ "shortcuts": { "newSession": "Mod+n" } }));
        window.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
        window.frame();
        press(&mut window, Key::Text("n".into()), Mods::NONE);
        assert!(!window.rt.state.state.desk.ui().launcher_open);
        press(&mut window, Key::Command('n'), Mods::CMD);
        assert!(!window.rt.state.state.desk.ui().launcher_open);
        press(&mut window, Key::Command('k'), Mods::CMD);
        assert!(window.rt.state.state.desk.ui().palette.is_some(), "other Mod shortcuts still work");
    }

    /// Not only the dialogs the state knows of: whatever is drawn over the window as one.
    #[test]
    fn plain_keys_do_nothing_behind_any_dialog() {
        use crate::screens::shared::media::{self, Kind, Original, Source, Viewed};
        type Opens = fn(&mut Snowkite, &mut rune::Tx);
        let dialogs: [(&str, Opens); 2] = [
            ("switching a session off", |app, _| crate::screens::notices::ask_switch_off(app, "a")),
            ("a picture", |app, tx| {
                let source = Source::Server("/attachments/made-up.png".into());
                media::open(app, Viewed { source, name: "made up".into(), kind: Kind::Picture, caption: String::new(), original: Original::Itself, back: String::new() }, tx);
            }),
        ];
        for (what, open) in dialogs {
            let mut own = session("a", "wait");
            own["worktree"] = json!({ "branch": "a-tree", "base": "main", "status": { "ahead": 2, "dirty": 1 }, "borrowed": false });
            let (mut window, sent) = sent_window(vec![own], json!({ "roots": ["/work"] }));
            window.rt.update(open);
            window.frame();
            while sent.try_recv().is_ok() {}
            press(&mut window, Key::Text("N".into()), Mods::SHIFT);
            assert!(!messages(&sent).iter().any(|message| message["t"] == "create"), "behind {what}");
            press(&mut window, Key::Escape, Mods::NONE);
            press(&mut window, Key::Text("N".into()), Mods::SHIFT);
            assert!(messages(&sent).iter().any(|message| message["t"] == "create"), "once {what} is closed");
        }
    }

    #[test]
    fn alt_digit_uses_the_physical_key_and_opens_that_project() {
        let (mut window, sent) = sent_window(vec![session("a", "wait"), session("b", "wait")], json!({ "roots": ["/work"] }));
        window.rt.key_with(KeyEvent { key: Key::Text("¡".into()), mods: Mods::ALT }, PhysicalKeyCode::Digit2, Some('¡'));
        window.frame();
        assert!(window.rt.state.state.desk.ui().launcher_open);
        // the launcher asks about its folder once the choice rests
        window.rt.frame(0.3);
        window.frame();
        let asked = messages(&sent).into_iter().rfind(|message| message["t"] == "folderInfo").expect("the launcher's folder");
        assert_eq!(asked["cwd"], "/work/b");
    }

    #[test]
    fn a_focused_terminal_keeps_ordinary_keys_and_escape() {
        let (mut window, sent) = terminal_window();
        press(&mut window, Key::Text("n".into()), Mods::NONE);
        press(&mut window, Key::Escape, Mods::NONE);
        let typed: String = messages(&sent).iter().filter(|message| message["t"] == "terminalInput").map(|message| message["data"].as_str().unwrap_or_default()).collect();
        assert_eq!(typed, "n\x1b");
        assert!(!window.rt.state.state.desk.ui().launcher_open);
        assert_eq!(window.rt.state.state.opened(), Some("a"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_terminal_shortcut_leaves_the_shell() {
        let (mut window, sent) = terminal_window();
        press(&mut window, Key::Command('t'), Mods::CMD | Mods::ALT);
        let messages = messages(&sent);
        assert!(messages.iter().any(|message| message["t"] == "openTerminal"));
        assert!(!messages.iter().any(|message| message["t"] == "terminalInput"), "the shortcut is not typed into the shell");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn control_is_not_the_primary_modifier_on_a_mac() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        press(&mut window, Key::Text("k".into()), Mods::CTRL);
        assert!(window.rt.state.state.desk.ui().palette.is_none());
        press(&mut window, Key::Text("n".into()), Mods::CTRL);
        assert!(!window.rt.state.state.desk.ui().launcher_open, "Control+N is not bare N");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn control_is_the_primary_modifier_elsewhere() {
        let mut window = window_with(vec![session("a", "wait")], json!({}));
        press(&mut window, Key::Command('k'), Mods { cmd: true, ctrl: true, ..Mods::NONE });
        assert!(window.rt.state.state.desk.ui().palette.is_some());
        press(&mut window, Key::Text("n".into()), Mods::LOGO);
        assert!(!window.rt.state.state.desk.ui().launcher_open, "Super+N is not bare N");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn system_menu_keys_stay_with_the_system() {
        let mut window = window_with(vec![], json!({ "shortcuts": { "search": "Mod+q" } }));
        for key in ['q', 'w', 'h', 'm'] {
            press(&mut window, Key::Command(key), Mods::CMD);
            assert!(window.rt.state.state.desk.ui().palette.is_none(), "Cmd+{key}");
        }
    }
}
