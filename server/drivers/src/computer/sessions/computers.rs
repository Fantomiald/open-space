//! Computers: the sessions, whose turn it is to act, the driver and what is missing before an agent can act.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::rc::{Rc, Weak};
use std::time::Duration;

use bytes::Bytes;
use shared::types::{ComputerAnswer, ComputerApp, ComputerCard, ComputerHidden, ComputerMissing, ComputerPhase, ComputerState, ComputerSupport, Record};
use tokio::sync::watch;
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::sleep;

use super::super::driver::{Driver, DriverElement, DriverError, DriverReason, Permission, Size, Target};
use super::super::rules::gate::{ComputerAction, GateContext, Reading, Refusal, Verdict, is_browser, judge, user_is_in};
use super::action::Failure;
use super::pictures::Watching;
use super::stage::Stage;
use super::*;

const READING: Duration = Duration::from_secs(5);
/// the watcher reads the screen for a millisecond or two before it stamps a line: one stamped just after may be from before
const STAMP_MS: f64 = 5.0;

/// Who acts, its driver and the calls under way. One per server, on its `LocalSet`.
pub struct Computers {
    /// itself, for the tasks it starts
    pub(super) me: Weak<Computers>,
    driver: Rc<dyn ComputerDriver>,
    support: ComputerSupport,
    pub(super) server: Rc<dyn ComputerServer>,
    pub(super) limits: Limits,
    pub(super) watcher: Box<dyn Watcher>,
    pub(super) stage: Stage,
    pub(super) always: AgreedApps,
    icons: RefCell<HashMap<String, Bytes>>,
    pub(super) state: RefCell<State>,
    /// ticked at each change a wait may be for
    changes: watch::Sender<()>,
}

#[derive(Default)]
pub(super) struct State {
    sessions: Vec<(String, SessionRef)>,
    pub(super) holder: Option<String>,
    pub(super) queue: VecDeque<String>,
    /// the user is using the app of the session that acts
    pub(super) user_in_app: bool,
    mouse_idle: Option<JoinHandle<()>>,
    driver: Option<Launch>,
    launches: u64,
    /// the session whose driver call is under way
    busy: Option<String>,
    driver_idle: Option<JoinHandle<()>>,
    /// a look for the viewers is under way
    pub(super) peeking: bool,
    pub(super) looking: Option<JoinHandle<()>>,
    pub(super) viewers: u64,
    pub(super) missing: Vec<ComputerMissing>,
    installing: bool,
    /// true once the check under way is done
    checking: Option<watch::Receiver<bool>>,
    failure: Option<String>,
    /// the windows being given back
    closing: Option<JoinHandle<()>>,
}

type Started = Option<Result<Rc<dyn Driver>, DriverError>>;

struct Launch {
    number: u64,
    ready: Option<Rc<dyn Driver>>,
    coming: watch::Receiver<Started>,
}

/// The last look the agent was given, which its next action names.
#[derive(Debug, Clone)]
pub(super) struct View {
    pub(super) target: Target,
    pub(super) size: Size,
    pub(super) snapshot: String,
    pub(super) controls: Vec<DriverElement>,
    /// a picture serves one action
    pub(super) used: bool,
}

pub(super) struct Card {
    pub(super) card: ComputerCard,
    /// the request it was opened for
    pub(super) asked: ComputerRequest,
}

pub(super) struct Answered {
    pub(super) asked: ComputerRequest,
    pub(super) app: ComputerApp,
    pub(super) allow: bool,
    pub(super) once: bool,
}

/// Why a session's calls were ended, once they were.
pub(super) type Signal = watch::Receiver<Option<ComputerOutcome>>;

/// Waits until the calls that listen are ended.
pub(super) async fn aborted(signal: &mut Signal) -> ComputerOutcome {
    let reason = signal.wait_for(Option::is_some).await.ok().and_then(|reason| reason.clone());
    match reason {
        Some(reason) => reason,
        None => std::future::pending().await,
    }
}

#[derive(Default)]
pub(super) struct Session {
    pub(super) on: bool,
    pub(super) agreed: HashSet<String>,
    pub(super) card: Option<Card>,
    pub(super) answered: Option<Answered>,
    pub(super) app: Option<ComputerApp>,
    /// its process, once opened
    pub(super) pid: Option<i64>,
    pub(super) hidden: Option<ComputerHidden>,
    pub(super) view: Option<View>,
    /// the app's window holds a page of Snowkite
    pub(super) shows_snowkite: bool,
    pub(super) picture: Option<Rc<Picture>>,
    /// the pages watching
    pub(super) viewers: Vec<Watching>,
    /// ends every call under way
    pub(super) cancel: watch::Sender<Option<ComputerOutcome>>,
    pub(super) calls: u32,
    /// the calls of a session go one after the other
    pub(super) lane: Rc<tokio::sync::Mutex<()>>,
    /// the state last told
    told: Option<ComputerState>,
}

pub(super) type SessionRef = Rc<RefCell<Session>>;

pub(super) fn taken_since(reading: &Reading, moment: f64) -> bool {
    reading.at > moment + STAMP_MS
}

/// Marks a driver call as under way, and as over however it ends.
struct Busy<'a>(&'a Computers, &'a str);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.borrow_mut();
        if state.busy.as_deref() == Some(self.1) {
            state.busy = None;
        }
    }
}

/// The driver is ended long after the last call, however that one ends.
struct ArmLater<'a>(&'a Computers);

impl Drop for ArmLater<'_> {
    fn drop(&mut self) {
        self.0.arm_driver();
    }
}

impl Computers {
    /// On the server's `LocalSet`: it starts tasks of its own.
    pub fn new(deps: ComputersDeps) -> Rc<Self> {
        let ComputersDeps { driver, watch, support, server, always, limits } = deps;
        let computers = Rc::new_cyclic(|me: &Weak<Self>| {
            let heard = me.clone();
            let watcher = watch(Box::new(move |reading| {
                if let Some(computers) = heard.upgrade() {
                    computers.read(reading);
                }
            }));
            let stage = Stage::new(driver.clone(), server.clone());
            Self { me: me.clone(), driver, support, server, limits, watcher, stage, always, icons: RefCell::default(), state: RefCell::default(), changes: watch::Sender::new(()) }
        });
        let (me, every) = (computers.me.clone(), limits.look);
        computers.state.borrow_mut().looking = Some(spawn_local(async move {
            loop {
                sleep(every).await;
                let Some(computers) = me.upgrade() else { return };
                computers.peek();
            }
        }));
        computers
    }

    // --- what the page does ---

    /// Turned on at once; what is returned waits for the check of what is missing.
    pub fn turn_on(&self, session_id: &str) -> impl Future<Output = ()> + use<> {
        let session = self.session(session_id).unwrap_or_else(|| {
            let session = SessionRef::default();
            self.state.borrow_mut().sessions.push((session_id.to_owned(), session.clone()));
            session
        });
        session.borrow_mut().on = true;
        self.publish();
        self.check()
    }

    pub fn turn_off(&self, session_id: &str) {
        self.off(session_id, ComputerOutcome::Off);
    }

    /// The agreements and the pictures go with it.
    fn off(&self, session_id: &str, outcome: ComputerOutcome) {
        let Some(session) = self.session(session_id) else { return };
        self.cancel(session_id, outcome);
        {
            let mut session = session.borrow_mut();
            // their streams end
            session.viewers.clear();
            session.on = false;
            session.app = None;
            session.pid = None;
            session.hidden = None;
            session.view = None;
            session.picture = None;
            session.agreed.clear();
        }
        self.publish();
    }

    /// The Stop button: nothing of the agent or of the driver is waited for.
    pub fn stop(&self, session_id: &str) {
        if !self.session(session_id).is_some_and(|session| session.borrow().on) {
            return;
        }
        if self.holds(session_id) {
            self.kill_driver();
        }
        self.off(session_id, ComputerOutcome::Stopped);
        let (server, id) = (self.server.clone(), session_id.to_owned());
        spawn_local(async move {
            if let Err(error) = server.interrupt(&id).await {
                server.log("cannot interrupt the session", &error);
            }
        });
    }

    pub fn answer(&self, session_id: &str, card_id: &str, answer: ComputerAnswer) {
        let Some(session) = self.session(session_id) else { return };
        let Some(Card { card, asked }) = session.borrow_mut().card.take_if(|card| card.card.id == card_id) else { return };
        // a word this server does not know is no yes
        let allow = matches!(answer, ComputerAnswer::Allow | ComputerAnswer::Always | ComputerAnswer::Session);
        let for_session = !card.once || answer == ComputerAnswer::Session && card.session == Some(true);
        if answer == ComputerAnswer::Always && card.always == Some(true) {
            self.agree_for_good(card.app.clone());
        }
        {
            let mut session = session.borrow_mut();
            if allow && for_session {
                session.agreed.insert(card.app.bundle_id.clone());
            }
            session.answered = Some(Answered { asked, app: card.app, once: card.once, allow });
        }
        self.arm_mouse();
        self.changed();
        self.publish();
    }

    /// The apps agreed to for good.
    pub fn apps(&self) -> Vec<ComputerApp> {
        self.always.list()
    }

    fn agree_for_good(&self, app: ComputerApp) {
        // the yes still holds for the session
        if let Err(error) = self.always.add(app) {
            self.server.log("cannot keep an app of the Mac", &error.to_string());
        }
        self.server.on_apps(self.apps());
    }

    /// The app asks again, in the sessions under way too.
    pub fn forget_app(&self, bundle_id: &str) -> io::Result<()> {
        self.always.remove(bundle_id)?;
        for (_, session) in &self.state.borrow().sessions {
            session.borrow_mut().agreed.remove(bundle_id);
        }
        self.server.on_apps(self.apps());
        Ok(())
    }

    /// The icon of the app the session is in or asks for, or of one agreed to for good, and of no other: the page is not to
    /// learn which apps are installed.
    pub async fn icon(&self, session_id: &str, bundle_id: &str) -> Option<Bytes> {
        let mut shown = self.apps();
        if let Some(session) = self.session(session_id) {
            let session = session.borrow();
            shown.extend(session.app.clone());
            shown.extend(session.card.as_ref().map(|card| card.card.app.clone()));
        }
        if bundle_id.is_empty() || !shown.iter().any(|app| app.bundle_id == bundle_id) {
            return None;
        }
        let known = self.icons.borrow().get(bundle_id).cloned();
        if known.is_some() {
            return known;
        }
        let icon = Bytes::from(self.server.app_icon(bundle_id).await?);
        self.icons.borrow_mut().insert(bundle_id.to_owned(), icon.clone());
        Some(icon)
    }

    pub fn state(&self, session_id: &str) -> Option<ComputerState> {
        let session = self.session(session_id)?;
        let host = self.server.host();
        let session = session.borrow();
        let state = self.state.borrow();
        Some(ComputerState {
            on: session.on,
            phase: phase_of(&state, session_id, &session),
            app: session.app.clone(),
            card: session.card.as_ref().map(|card| card.card.clone()),
            holder: state.holder.clone(),
            hidden: session.hidden.clone(),
            missing: if session.on { state.missing.clone() } else { Vec::new() },
            host,
            failure: state.failure.clone(),
        })
    }

    pub fn states(&self) -> Record<ComputerState> {
        self.ids().into_iter().filter_map(|id| self.state(&id).map(|state| (id, state))).collect()
    }

    // --- the driver and the permissions ---

    /// What is missing before an agent can act: looked for at once, and waited for by what is returned.
    pub fn check(&self) -> impl Future<Output = ()> + use<> {
        let mut done = self.checking();
        async move {
            let _ = done.wait_for(|done| *done).await;
        }
    }

    fn checking(&self) -> watch::Receiver<bool> {
        if let Some(done) = &self.state.borrow().checking {
            return done.clone();
        }
        let (told, done) = watch::channel(false);
        self.state.borrow_mut().checking = Some(done.clone());
        if let Some(computers) = self.me.upgrade() {
            spawn_local(async move {
                if let Err(error) = computers.find_missing().await {
                    computers.state.borrow_mut().failure = Some(error.message);
                }
                computers.state.borrow_mut().checking = None;
                computers.publish();
                told.send_replace(true);
            });
        }
        done
    }

    /// Until the check under way, if any, is done.
    pub(super) async fn checked(&self) {
        let checking = self.state.borrow().checking.clone();
        if let Some(mut done) = checking {
            let _ = done.wait_for(|done| *done).await;
        }
    }

    async fn find_missing(&self) -> Result<(), DriverError> {
        if self.support != ComputerSupport::Yes {
            self.state.borrow_mut().missing = vec![ComputerMissing::System];
            return Ok(());
        }
        if !self.driver.installed().await {
            self.state.borrow_mut().missing = vec![ComputerMissing::Install];
            return Ok(());
        }
        // one driver call at a time, and the session that acts was let through by the permissions
        if self.state.borrow().holder.is_some() {
            return Ok(());
        }
        // macOS may tell a permission just given to a new process only
        self.kill_driver();
        let given = self.drive(None, |driver| async move { driver.permissions().await }).await?;
        let missing = [(given.screen, ComputerMissing::Screen), (given.accessibility, ComputerMissing::Accessibility)];
        let mut state = self.state.borrow_mut();
        state.missing = missing.into_iter().filter(|(given, _)| !given).map(|(_, missing)| missing).collect();
        state.failure = None;
        Ok(())
    }

    /// A task of its own: a page that goes away leaves no install half told.
    pub fn install(&self) -> impl Future<Output = ()> + use<> {
        let under_way = std::mem::replace(&mut self.state.borrow_mut().installing, true);
        let started = self.me.upgrade().filter(|_| !under_way).map(|computers| {
            computers.state.borrow_mut().failure = None;
            computers.publish();
            spawn_local(async move {
                if let Err(error) = computers.driver.install().await {
                    computers.state.borrow_mut().failure = Some(error.message);
                }
                computers.state.borrow_mut().installing = false;
                computers.checked().await;
                computers.check().await;
            })
        });
        async move {
            if let Some(installing) = started {
                let _ = installing.await;
            }
        }
    }

    /// Only from a click of the user: macOS asks.
    pub fn ask(&self, permission: Permission) -> impl Future<Output = ()> + use<> {
        self.on_click(move |driver| async move { driver.ask(permission).await })
    }

    pub fn open_pane(&self, permission: Permission) -> impl Future<Output = ()> + use<> {
        self.on_click(move |driver| async move { driver.open_pane(permission).await })
    }

    /// A task of its own, as for the install: the page that sent the click may go away. Why it did nothing is told.
    fn on_click<A, F>(&self, action: A) -> impl Future<Output = ()> + use<A, F>
    where
        A: FnOnce(Rc<dyn ComputerDriver>) -> F,
        F: Future<Output = Result<(), DriverError>> + 'static,
    {
        let (me, action) = (self.me.clone(), action(self.driver.clone()));
        let clicked = spawn_local(async move {
            if let (Err(error), Some(computers)) = (action.await, me.upgrade()) {
                computers.state.borrow_mut().failure = Some(error.message);
                computers.publish();
            }
        });
        async move {
            let _ = clicked.await;
        }
    }

    // --- the end of things ---

    pub fn turn_ended(&self, session_id: &str) {
        self.cancel(session_id, ComputerOutcome::failed("turnEnded"));
    }

    /// The session's process ends: not for the restart that gives it the tools.
    pub fn rest(&self, session_id: &str) {
        self.turn_off(session_id);
    }

    pub fn forget(&self, session_id: &str) {
        if self.session(session_id).is_none() {
            return;
        }
        self.turn_off(session_id);
        self.state.borrow_mut().sessions.retain(|(id, _)| id != session_id);
        self.server.on_state(session_id, None);
    }

    /// What it returns is over once the user's windows are back.
    pub fn shutdown(&self) -> impl Future<Output = ()> + use<> {
        {
            let mut state = self.state.borrow_mut();
            if let Some(looking) = state.looking.take() {
                looking.abort();
            }
            state.queue.clear();
        }
        for id in self.ids() {
            self.turn_off(&id);
        }
        self.kill_driver();
        self.watcher.stop();
        let mut state = self.state.borrow_mut();
        if let Some(idle) = state.driver_idle.take() {
            idle.abort();
        }
        let closing = state.closing.take();
        async move {
            if let Some(closing) = closing {
                let _ = closing.await;
            }
        }
    }

    /// Ends the calls of a session with `outcome`, closes its card and frees the mouse.
    fn cancel(&self, session_id: &str, outcome: ComputerOutcome) {
        let Some(session) = self.session(session_id) else { return };
        // what the driver was asked must not happen later
        let busy = self.state.borrow().busy.as_deref() == Some(session_id);
        if busy {
            self.kill_driver();
        }
        {
            let mut session = session.borrow_mut();
            session.cancel.send_replace(Some(outcome));
            session.cancel = watch::Sender::new(None);
            session.lane = Rc::default();
            session.card = None;
            session.answered = None;
        }
        self.release(session_id);
    }

    // --- the sessions ---

    pub(super) fn session(&self, session_id: &str) -> Option<SessionRef> {
        self.state.borrow().sessions.iter().find(|(id, _)| id == session_id).map(|(_, session)| session.clone())
    }

    pub(super) fn ids(&self) -> Vec<String> {
        self.state.borrow().sessions.iter().map(|(id, _)| id.clone()).collect()
    }

    // --- the mouse ---

    pub(super) fn holds(&self, session_id: &str) -> bool {
        self.state.borrow().holder.as_deref() == Some(session_id)
    }

    pub(super) fn grant(&self) {
        let granted = {
            let mut state = self.state.borrow_mut();
            let next = if state.holder.is_none() { state.queue.pop_front() } else { None };
            let granted = next.is_some();
            if granted {
                state.holder = next;
            }
            granted
        };
        if granted {
            self.watcher.start();
            self.arm_mouse();
        }
        self.changed();
        self.publish();
    }

    pub(super) fn release(&self, session_id: &str) {
        let (held, idle) = {
            let mut state = self.state.borrow_mut();
            state.queue.retain(|each| each != session_id);
            let held = state.holder.as_deref() == Some(session_id);
            if held {
                state.holder = None;
                state.user_in_app = false;
            }
            (held, held && state.queue.is_empty())
        };
        if held {
            let closing = self.stage.close();
            self.state.borrow_mut().closing = Some(closing);
            self.disarm_mouse();
        }
        if idle {
            self.watcher.stop();
        }
        self.grant();
    }

    pub(super) fn disarm_mouse(&self) {
        if let Some(idle) = self.state.borrow_mut().mouse_idle.take() {
            idle.abort();
        }
    }

    /// Counts down while the holder asks nothing.
    pub(super) fn arm_mouse(&self) {
        self.disarm_mouse();
        let Some(id) = self.state.borrow().holder.clone() else { return };
        if self.session(&id).is_some_and(|session| session.borrow().calls > 0) {
            return;
        }
        let idle = self.after(self.limits.mouse_idle, move |computers| computers.cancel(&id, ComputerOutcome::failed("idle")));
        self.state.borrow_mut().mouse_idle = Some(idle);
    }

    fn after(&self, delay: Duration, then: impl FnOnce(&Self) + 'static) -> JoinHandle<()> {
        let me = self.me.clone();
        spawn_local(async move {
            sleep(delay).await;
            if let Some(computers) = me.upgrade() {
                then(&computers);
            }
        })
    }

    // --- the screen ---

    /// What the watcher says, each time.
    fn read(&self, reading: Option<&Reading>) {
        let holder = self.state.borrow().holder.clone();
        match (reading, holder) {
            // nothing goes on without a reading
            (None, Some(holder)) => self.cancel(&holder, ComputerOutcome::failed("noReading")),
            (Some(reading), Some(holder)) => {
                if let Some(session) = self.session(&holder) {
                    let app = session.borrow().app.clone();
                    let in_front = app.as_ref().is_some_and(|app| reading.front.as_ref().is_some_and(|front| front.bundle_id == app.bundle_id));
                    if reading.secure && in_front {
                        self.hide(&session);
                    }
                    self.state.borrow_mut().user_in_app = user_is_in(Some(reading), app.as_ref());
                    if in_front && !self.stage.empty() {
                        drop(self.stage.give_back());
                    }
                    self.publish();
                }
            }
            _ => {}
        }
        self.changed();
    }

    /// Whether `done` became true within `time`; it is asked at each change.
    pub(super) async fn wait(&self, time: Duration, mut done: impl FnMut() -> bool) -> bool {
        let mut changes = self.changes.subscribe();
        let late = sleep(time);
        tokio::pin!(late);
        loop {
            if done() {
                return true;
            }
            tokio::select! {
                biased;
                _ = changes.changed() => {}
                () = &mut late => return done(),
            }
        }
    }

    pub(super) fn changed(&self) {
        self.changes.send_replace(());
    }

    /// A reading taken from now on.
    pub(super) async fn fresh(&self) -> Result<Reading, Failure> {
        let from = self.server.now();
        let mut found = None;
        self.wait(READING, || {
            found = self.watcher.last().filter(|last| taken_since(last, from));
            found.is_some()
        })
        .await;
        found.ok_or(Failure::NoReading)
    }

    pub(super) fn verdict(&self, session_id: &str, reading: &Reading, action: &ComputerAction, allowed_once: Option<ComputerApp>, plan_mode: bool) -> Verdict {
        let (now, snowkite_in_browser) = (self.server.now(), self.server.snowkite_in_browser());
        let state = self.state.borrow();
        let card_waiting = state.sessions.iter().any(|(_, session)| session.borrow().card.is_some());
        let Some(session) = state.sessions.iter().find(|(id, _)| id == session_id).map(|(_, session)| session.borrow()) else {
            return Verdict::Refuse { why: Refusal::NoApp };
        };
        let in_browser = session.app.as_ref().is_some_and(|app| is_browser(&app.bundle_id)) && snowkite_in_browser;
        let context = GateContext { now, plan_mode, shows_snowkite: session.shows_snowkite || in_browser, card_waiting, allowed_once };
        judge(Some(reading), session.app.as_ref(), action, &session.agreed, &context)
    }

    // --- the driver ---

    pub(super) async fn ensure_driver(&self) -> Result<Rc<dyn Driver>, DriverError> {
        let dead = self.state.borrow().driver.as_ref().and_then(|launch| launch.ready.as_ref()).is_some_and(|ready| !ready.alive());
        if dead {
            self.kill_driver();
        }
        let launched = self.state.borrow().driver.as_ref().map(|launch| (launch.ready.clone(), launch.coming.clone()));
        let mut coming = match launched {
            // one that is there is given at once: nothing may come between a judgement and its action
            Some((Some(ready), _)) => return Ok(ready),
            Some((None, coming)) => coming,
            None => self.launch(),
        };
        let started = coming.wait_for(Option::is_some).await.ok().and_then(|started| started.clone());
        started.unwrap_or_else(|| Err(DriverError::new(DriverReason::Stopped, "The driver stopped.")))
    }

    /// Starts a driver, in a task of its own: one that comes after it was given up is ended.
    fn launch(&self) -> watch::Receiver<Started> {
        let (told, coming) = watch::channel(None);
        let number = {
            let mut state = self.state.borrow_mut();
            state.launches += 1;
            state.driver = Some(Launch { number: state.launches, ready: None, coming: coming.clone() });
            state.launches
        };
        let (me, driver) = (self.me.clone(), self.driver.clone());
        spawn_local(async move {
            let started = driver.start().await;
            let Some(computers) = me.upgrade() else { return };
            {
                let mut state = computers.state.borrow_mut();
                match (&mut state.driver, &started) {
                    (Some(launch), Ok(ready)) if launch.number == number => launch.ready = Some(ready.clone()),
                    (Some(launch), Err(_)) if launch.number == number => state.driver = None,
                    (_, Ok(late)) => late.kill(),
                    (_, Err(_)) => {}
                }
            }
            told.send_replace(Some(started));
        });
        coming
    }

    pub(super) fn kill_driver(&self) {
        let launch = {
            let mut state = self.state.borrow_mut();
            // the pictures the agent had name captures of this one
            for (_, session) in &state.sessions {
                session.borrow_mut().view = None;
            }
            state.driver.take()
        };
        if let Some(ready) = launch.and_then(|launch| launch.ready) {
            ready.kill();
        }
    }

    /// One call to the driver, which is started for it if need be. `session`: whose call it is, and what ends it.
    pub(super) async fn drive<T, F>(&self, session: Option<(&str, &Signal)>, call: impl FnOnce(Rc<dyn Driver>) -> F) -> Result<T, DriverError>
    where
        F: Future<Output = Result<T, DriverError>>,
    {
        if let Some(idle) = self.state.borrow_mut().driver_idle.take() {
            idle.abort();
        }
        let _later = ArmLater(self);
        let driver = self.ensure_driver().await?;
        let _busy = match session {
            Some((id, signal)) => {
                // ended while the driver was waited for: nothing is sent
                if signal.borrow().is_some() {
                    std::future::pending::<()>().await;
                }
                self.state.borrow_mut().busy = Some(id.to_owned());
                Some(Busy(self, id))
            }
            None => None,
        };
        call(driver).await
    }

    pub(super) fn arm_driver(&self) {
        let idle = self.after(self.limits.driver_idle, Self::kill_driver);
        if let Some(before) = self.state.borrow_mut().driver_idle.replace(idle) {
            before.abort();
        }
    }

    pub(super) fn hide(&self, session: &SessionRef) {
        {
            let mut session = session.borrow_mut();
            if session.hidden.is_some() && session.picture.is_none() {
                return;
            }
            session.hidden = Some(ComputerHidden::Password);
            session.picture = None;
            session.view = None;
        }
        self.publish();
    }

    /// Tells each session's state when it changed.
    pub(super) fn publish(&self) {
        for id in self.ids() {
            let (Some(session), Some(state)) = (self.session(&id), self.state(&id)) else { continue };
            if session.borrow().told.as_ref() == Some(&state) {
                continue;
            }
            session.borrow_mut().told = Some(state.clone());
            self.server.on_state(&id, Some(&state));
        }
    }
}

fn phase_of(state: &State, session_id: &str, session: &Session) -> ComputerPhase {
    if !session.on {
        ComputerPhase::Off
    } else if state.installing {
        ComputerPhase::Installing
    } else if !state.missing.is_empty() {
        ComputerPhase::Missing
    } else if state.holder.as_deref() != Some(session_id) {
        if state.queue.iter().any(|each| each == session_id) { ComputerPhase::Waiting } else { ComputerPhase::Ready }
    } else if session.card.is_some() {
        ComputerPhase::Waiting
    } else if state.user_in_app {
        ComputerPhase::Paused
    } else {
        ComputerPhase::Acting
    }
}
