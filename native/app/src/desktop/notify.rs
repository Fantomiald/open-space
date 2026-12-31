//! System notifications and the count of what waits.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rune::{AppHandle, Taskbar, Tray, Tx, Waker};
use rune_notify::Identity;
pub use rune_notify::{Click, Notification, Permission};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::list::queue::tab_title;
use snowkite_core::state::list::status::{RunReason as ListRunReason, user_queue};
use snowkite_core::state::teams::runs::{RunReason as TeamRunReason, run_progress};
use snowkite_core::words;

use super::{background, window};
use crate::{MAIN, Place, Snowkite};

const KEPT: usize = 20;
const SESSION: &str = "session";

type Wake = Arc<Mutex<Option<Waker>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

enum Event {
    Click(Click),
    Permission(Permission),
}

/// From whatever thread the system speaks on to the next frame.
fn send(events: &Sender<Event>, wake: &Wake, event: Event) {
    let _ = events.send(event);
    if let Some(wake) = lock(wake).as_ref() {
        wake();
    }
}

/// What is asked of the system: tests stand in for it.
trait System {
    fn listen(&self, events: Sender<Event>, wake: Wake);
    fn permission(&self, events: Sender<Event>, wake: Wake);
    fn post(&self, notification: Notification) -> bool;
    fn remove(&self, id: &str);
    fn open(&self, key: &str, token: Option<&str>, app: Option<&AppHandle<Snowkite>>, tx: &mut Tx);
    fn badge(&self, count: usize, title: &str, tray: Option<Arc<Tray>>);
}

#[cfg_attr(test, expect(dead_code, reason = "tests stand in for the system"))]
struct Real {
    /// a run that only takes a picture says nothing to the system
    quiet: bool,
}

impl System for Real {
    fn listen(&self, events: Sender<Event>, wake: Wake) {
        if self.quiet {
            return;
        }
        if let Err(why) = rune_notify::register(&Identity::new(background::APP_ID, "Snowkite")) {
            eprintln!("Snowkite cannot register for notifications: {why}");
        }
        rune_notify::set_click_retention(KEPT);
        rune_notify::prepare();
        let (click_events, click_wake) = (events.clone(), wake.clone());
        rune_notify::on_click(move |click| send(&click_events, &click_wake, Event::Click(click)));
        rune_notify::on_permission_change(move |permission| send(&events, &wake, Event::Permission(permission)));
    }

    fn permission(&self, events: Sender<Event>, wake: Wake) {
        if !self.quiet {
            rune_notify::permission(move |permission| send(&events, &wake, Event::Permission(permission)));
        }
    }

    fn post(&self, notification: Notification) -> bool {
        self.quiet || rune_notify::post(&notification)
    }

    fn remove(&self, id: &str) {
        if !self.quiet {
            rune_notify::remove(&[id]);
        }
    }

    fn open(&self, key: &str, token: Option<&str>, app: Option<&AppHandle<Snowkite>>, tx: &mut Tx) {
        if self.quiet {
            return;
        }
        // the app's handle brings the main window back even once it was closed
        if key == MAIN
            && let Some(app) = app
        {
            match token {
                Some(token) => app.activate(token),
                None => app.open(),
            }
        } else if let Some(handle) = window::handle(key) {
            match token {
                Some(token) => handle.activate(token),
                None => handle.open(),
            }
        } else {
            tx.focus_window(key);
        }
    }

    fn badge(&self, count: usize, title: &str, tray: Option<Arc<Tray>>) {
        if self.quiet {
            return;
        }
        // the Dock is the app's, the taskbar a window's
        if cfg!(target_os = "macos") {
            let shown = (count > 0).then(|| u32::try_from(count).unwrap_or(u32::MAX));
            if let Err(why) = rune::taskbar::set_app_badge(shown) {
                eprintln!("Snowkite cannot badge its Dock icon: {why:?}");
            }
        } else if let Some(handle) = window::handle(MAIN) {
            handle.set_taskbar(taskbar(count, &(words::t().session.list.waiting_count)(count as f64)));
        }
        if let Some(tray) = tray {
            tray.set_tooltip(title);
        }
    }
}

fn taskbar(count: usize, description: &str) -> Taskbar {
    Taskbar::new().badge(u32::try_from(count).unwrap_or(u32::MAX), description)
}

pub struct Notify {
    system: Box<dyn System>,
    events: Receiver<Event>,
    send: Sender<Event>,
    wake: Wake,
    /// the ids of the notifications left in the system, the oldest first
    kept: VecDeque<String>,
    next: u64,
    warned: bool,
    /// the count last shown, and whether there was a main window to show it on
    shown: Option<(usize, bool)>,
}

impl Default for Notify {
    fn default() -> Self {
        #[cfg(test)]
        let system = Memory::default();
        #[cfg(not(test))]
        let system = Real { quiet: background::headless() };
        Self::with_system(Box::new(system))
    }
}

impl Notify {
    fn with_system(system: Box<dyn System>) -> Self {
        let (send, events) = channel();
        let wake = Wake::default();
        system.listen(send.clone(), wake.clone());
        Self { system, events, send, wake, kept: VecDeque::new(), next: 0, warned: false, shown: None }
    }
}

impl Place for Notify {
    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        // a window taken out keeps its own title, and the news is heard once
        if tx.window_key().unwrap_or(MAIN) != MAIN {
            return false;
        }
        (*lock(&app.notify.wake)).clone_from(&app.waker);
        let events: Vec<Event> = app.notify.events.try_iter().collect();
        let mut changed = false;
        for event in events {
            match event {
                Event::Click(click) => {
                    clicked(app, &click, tx);
                    changed = true;
                }
                Event::Permission(Permission::Denied | Permission::Unavailable) => changed |= refuse(app, tx),
                Event::Permission(_) => {}
            }
        }
        let count = waiting_count(app);
        let shown = (count, window::handle(MAIN).is_some());
        if app.notify.shown != Some(shown) {
            app.notify.shown = Some(shown);
            let title = tab_title(count, "Snowkite");
            app.notify.system.badge(count, &title, app.background.tray());
            tx.set_title(title);
            changed = true;
        }
        changed
    }
}

/// Opens the session of a clicked notification, in its own window when it has one. A session gone meanwhile only
/// brings the main window forward.
fn clicked(app: &mut Snowkite, click: &Click, tx: &mut Tx) {
    app.notify.kept.retain(|id| id != &click.id);
    bring(app, click.get(SESSION), click.activation_token(), tx);
}

/// Brings Snowkite forward on this session, in its own window when it has one.
pub fn bring(app: &mut Snowkite, session: Option<&str>, token: Option<&str>, tx: &mut Tx) {
    let mut key = MAIN.to_owned();
    if let Some(session) = session.filter(|session| app.state.sessions().iter().any(|each| each.id == *session)) {
        let own = format!("session:{session}");
        if app.state.desk.ui().out.contains(&own) {
            key = own;
        } else {
            app.show(session, tx);
        }
    }
    app.notify.system.open(&key, token, app.background.app_handle(), tx);
}

/// Says `title` and `body` to the system; a click opens the session.
pub fn show(app: &mut Snowkite, title: &str, body: &str, session: &str, tx: &mut Tx) {
    let id = format!("n{}", app.notify.next);
    app.notify.next += 1;
    let notification = Notification::new(&id, title).body(body).info(SESSION, session);
    app.notify.system.permission(app.notify.send.clone(), app.notify.wake.clone());
    if !app.notify.system.post(notification) {
        refuse(app, tx);
        return;
    }
    if app.notify.kept.len() == KEPT
        && let Some(oldest) = app.notify.kept.pop_front()
    {
        app.notify.system.remove(&oldest);
    }
    app.notify.kept.push_back(id);
}

/// Says once in the window that the system shows none of them.
fn refuse(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if app.notify.warned {
        return false;
    }
    app.notify.warned = true;
    let words = if words::language() == "fr" {
        "Les notifications système sont bloquées. Autorise Snowkite dans les réglages de notifications du système."
    } else {
        "System notifications are blocked. Allow Snowkite in the system’s notification settings."
    };
    app.act(tx, |desk| desk.toast(ToastKind::Error, words));
    true
}

fn waiting_count(app: &Snowkite) -> usize {
    let sessions = app.state.sessions();
    let runs = &app.state.teams.pipelines().runs;
    let seen = app.state.store.seen();
    user_queue(sessions.iter(), runs, seen, |run| match run_progress(run, sessions, seen).reason {
        TeamRunReason::Permission => ListRunReason::Permission,
        TeamRunReason::Question => ListRunReason::Question,
        TeamRunReason::Go => ListRunReason::Go,
        TeamRunReason::Blocked => ListRunReason::Blocked,
        TeamRunReason::Interrupted => ListRunReason::Interrupted,
        TeamRunReason::Answer => ListRunReason::Answer,
        TeamRunReason::Ko => ListRunReason::Ko,
        TeamRunReason::Halted => ListRunReason::Halted,
        TeamRunReason::Working => ListRunReason::Working,
        TeamRunReason::Failed => ListRunReason::Failed,
        TeamRunReason::Waiting => ListRunReason::Waiting,
        TeamRunReason::Finished => ListRunReason::Finished,
        TeamRunReason::Resting => ListRunReason::Resting,
    })
    .len()
}

#[cfg(test)]
#[derive(Clone, Default)]
struct Memory {
    shared: Arc<Mutex<MemoryState>>,
}

#[cfg(test)]
struct MemoryState {
    posts: Vec<Notification>,
    removed: Vec<String>,
    waits: Vec<(usize, String)>,
    opens: Vec<(String, Option<String>)>,
    permission: Permission,
    post_result: bool,
    events: Option<Sender<Event>>,
    wake: Option<Wake>,
}

#[cfg(test)]
impl Default for MemoryState {
    fn default() -> Self {
        Self { posts: vec![], removed: vec![], waits: vec![], opens: vec![], permission: Permission::Allowed, post_result: true, events: None, wake: None }
    }
}

#[cfg(test)]
impl Memory {
    fn state(&self) -> std::sync::MutexGuard<'_, MemoryState> {
        self.shared.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn deny(&self) {
        let mut state = self.state();
        state.permission = Permission::Denied;
        state.post_result = false;
    }

    fn click(&self, click: Click) {
        let (events, wake) = {
            let state = self.state();
            (state.events.clone(), state.wake.clone())
        };
        if let (Some(events), Some(wake)) = (events, wake) {
            send(&events, &wake, Event::Click(click));
        }
    }

    fn permission(&self, permission: Permission) {
        let (events, wake) = {
            let state = self.state();
            (state.events.clone(), state.wake.clone())
        };
        if let (Some(events), Some(wake)) = (events, wake) {
            send(&events, &wake, Event::Permission(permission));
        }
    }

    fn waits(&self) -> Vec<(usize, String)> {
        self.state().waits.clone()
    }

    fn opens(&self) -> Vec<(String, Option<String>)> {
        self.state().opens.clone()
    }
}

#[cfg(test)]
impl System for Memory {
    fn listen(&self, events: Sender<Event>, wake: Wake) {
        let mut state = self.state();
        state.events = Some(events);
        state.wake = Some(wake);
    }

    fn permission(&self, events: Sender<Event>, wake: Wake) {
        let permission = self.state().permission;
        send(&events, &wake, Event::Permission(permission));
    }

    fn post(&self, notification: Notification) -> bool {
        let mut state = self.state();
        state.posts.push(notification);
        state.post_result
    }

    fn remove(&self, id: &str) {
        self.state().removed.push(id.to_owned());
    }

    fn open(&self, key: &str, token: Option<&str>, _: Option<&AppHandle<Snowkite>>, _: &mut Tx) {
        self.state().opens.push((key.to_owned(), token.map(str::to_owned)));
    }

    fn badge(&self, count: usize, title: &str, _: Option<Arc<Tray>>) {
        self.state().waits.push((count, title.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use rune::Env;
    use serde_json::{Value, json};

    use snowkite_core::state::layout::out::OutTarget;

    use super::{Click, Memory, Notification, Notify, Permission, show, taskbar};
    use crate::testing::{Window, nowhere};
    use crate::{Snowkite, app};

    fn window(memory: Memory) -> Window {
        let (outbox, news) = nowhere();
        let mut snowkite = Snowkite::new(outbox, news, None, None);
        snowkite.notify = Notify::with_system(Box::new(memory));
        let mut rt = app(snowkite).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        Window { rt }
    }

    fn session(id: &str, state: &str) -> Value {
        json!({ "id": id, "name": id, "title": null, "state": state, "turns": 1, "lastSeq": 1, "seenSeq": 0, "permissions": [], "subagents": [] })
    }

    fn click(id: &str, session: &str) -> Click {
        Click { id: id.to_owned(), info: vec![("session".to_owned(), session.to_owned())] }
    }

    #[test]
    fn a_click_opens_its_session() {
        let memory = Memory::default();
        let mut window = window(memory.clone());
        window.hears(&json!({ "t": "hello", "sessions": [session("a", "wait"), session("b", "wait")] }));
        memory.click(click("n0", "b"));
        window.frame();
        assert_eq!(window.opened(), Some("b"));
        assert_eq!(memory.opens(), [("main".to_owned(), None)]);
    }

    #[test]
    fn a_click_after_its_session_went_away_only_brings_the_window_forward() {
        let memory = Memory::default();
        let mut window = window(memory.clone());
        memory.click(click("n0", "gone"));
        window.frame();
        assert_eq!(window.opened(), None);
        assert_eq!(memory.opens(), [("main".to_owned(), None)]);
    }

    #[test]
    fn a_click_raises_the_sessions_own_window() {
        let memory = Memory::default();
        let mut window = window(memory.clone());
        window.hears(&json!({ "t": "hello", "sessions": [session("a", "wait"), session("b", "wait")] }));
        window.rt.update(|app, tx| {
            app.act(tx, |desk| desk.pop_out(&OutTarget::Session { session_id: "b".to_owned() }));
            app.act(tx, |desk| desk.note_out("session:b", true));
        });
        let mut clicked = click("n0", "b");
        clicked.info.push(("rune.activation_token".to_owned(), "token".to_owned()));
        memory.click(clicked);
        let before = window.opened().map(str::to_owned);
        window.frame();
        assert_eq!(window.opened().map(str::to_owned), before, "the main window keeps what it showed");
        assert_eq!(memory.opens(), [("session:b".to_owned(), Some("token".to_owned()))]);
    }

    #[test]
    fn the_twenty_first_notification_evicts_the_oldest() {
        let memory = Memory::default();
        let mut window = window(memory.clone());
        for n in 0..21 {
            window.rt.update(|app, tx| show(app, &format!("Title {n}"), "Body", &format!("s{n}"), tx));
        }
        window.frame();
        let state = memory.state();
        assert_eq!(state.posts.len(), 21);
        // no `.sound(true)`: the system makes no sound, as before
        assert_eq!(state.posts[0], Notification::new("n0", "Title 0").body("Body").info("session", "s0"));
        assert_eq!(state.removed, ["n0"]);
        assert_eq!(window.rt.state.notify.kept.len(), 20);
        assert_eq!(window.rt.state.notify.kept.front().map(String::as_str), Some("n1"));
        assert_eq!(window.rt.state.notify.kept.back().map(String::as_str), Some("n20"));
    }

    #[test]
    fn no_permission_is_said_once() {
        let memory = Memory::default();
        memory.deny();
        let mut window = window(memory);
        window.rt.update(|app, tx| show(app, "One", "Body", "a", tx));
        window.frame();
        assert!(window.rt.state.notify.warned);
        let toast = window.rt.state.state.desk.ui().toasts[0].id;
        window.rt.update(|app, tx| app.act(tx, |desk| desk.dismiss_toast(toast)));
        window.rt.update(|app, tx| show(app, "Two", "Body", "b", tx));
        window.frame();
        assert!(window.rt.state.state.desk.ui().toasts.is_empty(), "the refusal is not said again");
    }

    #[test]
    fn the_waiting_count_comes_and_goes() {
        let memory = Memory::default();
        let mut window = window(memory.clone());
        window.hears(&json!({ "t": "hello", "sessions": [session("a", "perm")] }));
        assert_eq!(memory.waits(), [(0, "Snowkite".to_owned()), (1, "(1) Snowkite".to_owned())]);
        assert_eq!(window.rt.window_title(), Some("(1) Snowkite"));
        window.hears(&json!({ "t": "session", "session": session("a", "work") }));
        assert_eq!(memory.waits().last(), Some(&(0, "Snowkite".to_owned())));
        assert_eq!(window.rt.window_title(), Some("Snowkite"));
    }

    #[test]
    fn permission_changes_are_heard_without_a_real_system() {
        let memory = Memory::default();
        let mut window = window(memory.clone());
        memory.permission(Permission::Denied);
        window.frame();
        assert!(window.rt.state.notify.warned);
    }

    #[test]
    fn the_taskbar_has_no_count_at_zero() {
        assert_eq!(taskbar(3, "3 sessions wait for you").count(), 3);
        assert_eq!(taskbar(3, "3 sessions wait for you").badge_description(), "3 sessions wait for you");
        assert_eq!(taskbar(0, "Snowkite").count(), 0);
        assert_eq!(taskbar(0, "Snowkite").shown_badge(), None);
    }
}
