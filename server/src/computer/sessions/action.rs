//! One action of an agent: the mouse, no pause and no card, a new reading of the screen, the rules, the driver, then a
//! look.

use std::rc::Rc;
use std::time::Duration;

use ring::rand::{SecureRandom, SystemRandom};
use shared::types::{ComputerApp, ComputerCard, ComputerReason};
use tokio::task::spawn_local;

use super::super::driver::{Button, Click, Direction, Done, Driver, DriverError, DriverReason, Scroll};
use super::super::rules::gate::{ComputerAction, Point, Reading, Refusal, ScreenWindow, Verdict, is_atrium, overlap};
use super::computers::{Card, Session, SessionRef, Signal, View, aborted, taken_since};
use super::*;

/// how long an app is waited for, once opened or brought back in front
const OPEN: Duration = Duration::from_secs(10);
const FRONT: Duration = Duration::from_secs(2);
const SCROLL_AMOUNT: f64 = 3.0;

pub(super) enum Failure {
    NoReading,
    Driver(DriverError),
}

impl From<DriverError> for Failure {
    fn from(error: DriverError) -> Self {
        Self::Driver(error)
    }
}

struct Call<'a> {
    id: &'a str,
    session: SessionRef,
    request: ComputerRequest,
    signal: Signal,
    deadline: f64,
    app: Option<ComputerApp>,
    typed: usize,
    confirmed: bool,
}

/// One thing done on the screen.
enum Step {
    Open,
    Look,
    Click { x: f64, y: f64, button: Button, double: bool },
    Type(String),
    Press(Vec<String>),
    Scroll { direction: Direction, amount: Option<f64>, x: Option<f64>, y: Option<f64> },
}

/// What the driver is asked.
enum Input {
    Open(String),
    Click(Click),
    Type(i64, String),
    Press(i64, Vec<String>),
    Scroll(Scroll),
}

async fn send(driver: Rc<dyn Driver>, input: Input) -> Result<Done, DriverError> {
    match input {
        Input::Open(bundle_id) => driver.open(&bundle_id).await.map(|()| Done { confirmed: true }),
        Input::Click(click) => driver.click(click).await,
        Input::Type(window_id, text) => driver.type_text(window_id, text).await,
        Input::Press(window_id, keys) => driver.press(window_id, keys).await,
        Input::Scroll(scroll) => driver.scroll(scroll).await,
    }
}

/// What a step does before the screen is judged again.
enum Back {
    Nothing,
    /// the screen is to be read anew
    Again,
    Stop(ComputerOutcome),
}

/// The pointer's move is Atrium's own until this is dropped.
struct Acting<'a>(&'a Computers);

impl Drop for Acting<'_> {
    fn drop(&mut self) {
        self.0.state.borrow_mut().acting = false;
    }
}

/// A text is typed up to each tab and return, which are pressed: they may lead anywhere, and what follows is judged
/// again.
fn steps_of(request: &ComputerRequest) -> Vec<Step> {
    match request {
        ComputerRequest::Open { .. } => vec![Step::Open],
        ComputerRequest::Look => vec![Step::Look],
        &ComputerRequest::Click { x, y, button, double } => vec![Step::Click { x, y, button, double }],
        ComputerRequest::Press { keys } => vec![Step::Press(keys.clone())],
        &ComputerRequest::Scroll { direction, amount, x, y } => vec![Step::Scroll { direction, amount, x, y }],
        ComputerRequest::Type { text } => {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let mut steps = Vec::new();
            for part in text.split_inclusive(['\t', '\n']) {
                let typed = part.trim_end_matches(['\t', '\n']);
                if !typed.is_empty() {
                    steps.push(Step::Type(typed.to_owned()));
                }
                if typed.len() < part.len() {
                    let key = if part.ends_with('\t') { "tab" } else { "return" };
                    steps.push(Step::Press(vec![key.to_owned()]));
                }
            }
            if steps.is_empty() {
                steps.push(Step::Look);
            }
            steps
        }
    }
}

/// The app's main window: its frontmost ordinary one.
pub(super) fn front_window(reading: &Reading) -> Option<&ScreenWindow> {
    let pid = reading.front.as_ref()?.pid;
    reading.windows.iter().find(|each| each.pid == pid && each.layer == 0 && each.bounds.width > 1.0 && each.bounds.height > 1.0)
}

/// The larger window of the same app under this one. What an app lays over its window while one types (a suggestion) is a
/// window too, with no element for the driver to read; a sheet's elements are in the list of the window that holds it.
pub(super) fn window_under<'a>(reading: &'a Reading, top: &ScreenWindow) -> Option<&'a ScreenWindow> {
    let area = |window: &ScreenWindow| window.bounds.width * window.bounds.height;
    let at = reading.windows.iter().position(|each| each == top)?;
    reading.windows[at + 1..].iter().find(|each| each.pid == top.pid && each.layer == 0 && overlap(&each.bounds, &top.bounds) && area(each) > area(top))
}

/// From the pixels of a picture to the screen's points.
fn on_screen(view: &View, x: f64, y: f64) -> Point {
    let View { bounds, size, .. } = view;
    Point { x: bounds.x + (x * bounds.width) / size.width, y: bounds.y + (y * bounds.height) / size.height }
}

/// Why this click cannot be meant, before anything else is looked at.
fn bad_click(request: &ComputerRequest, session: &Session) -> Option<ComputerOutcome> {
    let &ComputerRequest::Click { x, y, .. } = request else { return None };
    let Some(view) = &session.view else { return Some(ComputerOutcome::blocked(Blocked::NoPicture)) };
    let inside = (0.0..view.size.width).contains(&x) && (0.0..view.size.height).contains(&y);
    (!inside).then(|| ComputerOutcome::blocked(Blocked::Outside))
}

/// The yes given to this very request, for an app that is asked at each action.
fn allowed_once(session: &SessionRef, request: &ComputerRequest) -> Option<ComputerApp> {
    let session = session.borrow();
    let answered = session.answered.as_ref().filter(|answered| answered.allow && answered.once && answered.asked == *request)?;
    Some(answered.app.clone())
}

fn refused_before(session: &SessionRef, request: &ComputerRequest, app: &ComputerApp) -> bool {
    session.borrow().answered.as_ref().is_some_and(|answered| !answered.allow && answered.asked == *request && answered.app.bundle_id == app.bundle_id)
}

impl Computers {
    /// The call is made at once, not when what is returned is first awaited: an end of the turn right after it ends it
    /// too. It runs in a task of its own, to its end, whether or not its caller stays (a connection that closed): only
    /// the session ends it (Stop, off, the end of the turn). Dropped half way, a yes for one action would be served
    /// again, and the driver would go on with nobody to end it.
    pub fn act(&self, session_id: &str, request: ComputerRequest) -> impl Future<Output = ComputerOutcome> + use<> {
        let call = self.me.upgrade().zip(self.session(session_id).filter(|session| session.borrow().on)).map(|(computers, session)| {
            let (signal, lane) = {
                let mut session = session.borrow_mut();
                session.calls += 1;
                (session.cancel.subscribe(), session.lane.clone())
            };
            if self.holds(session_id) {
                self.disarm_mouse();
            }
            let deadline = self.server.now() + self.limits.wait.as_secs_f64() * 1000.0;
            let id = session_id.to_owned();
            spawn_local(async move {
                let call = Call { id: &id, session, request, signal, deadline, app: None, typed: 0, confirmed: true };
                computers.run(call, &lane).await
            })
        });
        async move {
            match call {
                // an error only when the server's tasks are dropped
                Some(call) => call.await.unwrap_or(ComputerOutcome::Stopped),
                None => ComputerOutcome::Off,
            }
        }
    }

    async fn run(&self, mut call: Call<'_>, lane: &tokio::sync::Mutex<()>) -> ComputerOutcome {
        let mut signal = call.signal.clone();
        // ended calls are dropped where they wait: nothing of them goes on
        let done = tokio::select! {
            biased;
            reason = aborted(&mut signal) => Err(reason),
            done = async {
                let _turn = lane.lock().await;
                self.perform(&mut call).await
            } => Ok(done),
        };
        let outcome = match done {
            Err(reason) => reason,
            Ok(Ok(outcome)) => outcome,
            Ok(Err(failure)) => self.failed(&call, failure),
        };
        call.session.borrow_mut().calls -= 1;
        if self.holds(call.id) {
            self.arm_mouse();
        }
        {
            // a yes for one action does not outlive it; an app agreed for good and still to bring back is kept for the
            // next call
            let mut session = call.session.borrow_mut();
            if !matches!(outcome, ComputerOutcome::Waiting { .. }) && !session.answered.as_ref().is_some_and(|answered| answered.raise && !answered.once) {
                session.answered = None;
            }
        }
        self.publish();
        if call.typed > 0 { outcome.with_typed(call.typed) } else { outcome }
    }

    fn failed(&self, call: &Call<'_>, failure: Failure) -> ComputerOutcome {
        if let Some(reason) = call.signal.borrow().clone() {
            return reason;
        }
        match failure {
            Failure::NoReading => {
                self.release(call.id);
                ComputerOutcome::failed("noReading")
            }
            Failure::Driver(error) => {
                if matches!(error.reason, DriverReason::Stopped | DriverReason::Timeout) {
                    self.kill_driver();
                    self.release(call.id);
                }
                ComputerOutcome::failed(error.message)
            }
        }
    }

    async fn perform(&self, call: &mut Call<'_>) -> Result<ComputerOutcome, Failure> {
        self.checked().await;
        let missing = self.state.borrow().missing.clone();
        if !missing.is_empty() {
            return Ok(ComputerOutcome::Missing { missing });
        }
        if let ComputerRequest::Open { app } = &call.request {
            match self.server.find_app(app).await {
                AppSearch::Close(close) => return Ok(ComputerOutcome::UnknownApp { close }),
                AppSearch::App(app) => call.app = Some(app),
            }
        }
        if let Some(wrong) = bad_click(&call.request, &call.session.borrow()) {
            return Ok(wrong);
        }
        for step in steps_of(&call.request) {
            if let Some(stopped) = self.step(call, &step).await? {
                return Ok(stopped);
            }
        }
        self.see_after(call).await
    }

    /// Waits for the mouse, the user and the card: None when the session may act.
    async fn ready(&self, call: &Call<'_>) -> Option<ComputerOutcome> {
        let id = call.id;
        if !self.holds(id) {
            {
                let mut state = self.state.borrow_mut();
                if !state.queue.iter().any(|each| each == id) {
                    state.queue.push_back(id.to_owned());
                }
            }
            self.grant();
        }
        let may = || {
            let state = self.state.borrow();
            state.holder.as_deref() == Some(id) && state.paused_on.is_none() && call.session.borrow().card.is_none()
        };
        let left = Duration::from_secs_f64((call.deadline - self.server.now()).max(0.0) / 1000.0);
        if self.wait(left, may).await {
            return None;
        }
        let state = self.state.borrow();
        let (on, app) = if state.holder.as_deref() != Some(id) {
            (WaitingFor::Mouse, None)
        } else if state.paused_on.is_some() {
            (WaitingFor::User, None)
        } else {
            (WaitingFor::Card, call.session.borrow().card.as_ref().map(|card| card.card.app.clone()))
        };
        Some(ComputerOutcome::Waiting { on, holder: state.holder.clone(), app, typed: 0 })
    }

    /// One thing done on the screen, once the rules allow it on a new reading: None when done, else why not.
    async fn step(&self, call: &mut Call<'_>, step: &Step) -> Result<Option<ComputerOutcome>, Failure> {
        let mut left = false;
        loop {
            if let Some(waiting) = self.ready(call).await {
                return Ok(Some(waiting));
            }
            self.wait(Duration::MAX, || !self.state.borrow().peeking).await;
            self.checked().await;
            let reading = self.screen_for_driver().await?;
            match self.come_back(call, step, &reading, &mut left).await? {
                Back::Again => continue,
                Back::Stop(stopped) => return Ok(Some(stopped)),
                Back::Nothing => {}
            }
            let action = match self.action_of(call, step, &reading) {
                Ok(action) => action,
                Err(why) => return Ok(Some(self.blocked(&call.session, why, None))),
            };
            let verdict = self.verdict(call.id, &reading, &action, allowed_once(&call.session, &call.request), self.server.plan_mode(call.id));
            match verdict {
                Verdict::Allow => return self.carry_out(call, step, &action, &reading).await,
                Verdict::Refuse { why, app } => return Ok(Some(self.blocked(&call.session, Blocked::Rules(why), app))),
                Verdict::Ask { app, once, reason } => {
                    if let Some(stopped) = self.ask_user(call, app, once, reason).await {
                        return Ok(Some(stopped));
                    }
                }
            }
        }
    }

    /// A new reading, the driver started before it: a start takes a while, in which a password field may get the focus or
    /// the user take the mouse.
    async fn screen_for_driver(&self) -> Result<Reading, Failure> {
        let driver = self.ensure_driver().await?;
        self.arm_driver();
        let reading = self.fresh().await?;
        // another one would be started after the judging
        if !driver.alive() {
            return Err(DriverError::new(DriverReason::Stopped, "The driver stopped.").into());
        }
        Ok(reading)
    }

    fn blocked(&self, session: &SessionRef, why: Blocked, app: Option<ComputerApp>) -> ComputerOutcome {
        if why == Blocked::Rules(Refusal::Password) {
            self.hide(session);
        }
        ComputerOutcome::Blocked { why, app, typed: 0 }
    }

    /// The action as the rules judge it, or why there is none.
    fn action_of(&self, call: &Call<'_>, step: &Step, reading: &Reading) -> Result<ComputerAction, Blocked> {
        let session = call.session.borrow();
        let view = session.view.as_ref();
        Ok(match step {
            Step::Open => ComputerAction::Open { app: call.app.clone().ok_or(Blocked::Rules(Refusal::NoApp))? },
            Step::Look => ComputerAction::Look,
            Step::Type(_) => ComputerAction::Type,
            Step::Press(keys) => ComputerAction::Press { keys: keys.clone() },
            // a driver started again has none of the pictures the agent was given
            &Step::Click { x, y, .. } => ComputerAction::Click { at: on_screen(view.ok_or(Blocked::NoPicture)?, x, y) },
            &Step::Scroll { x, y, .. } => {
                let at = match (view, x, y) {
                    (Some(view), Some(x), Some(y)) => on_screen(view, x, y),
                    _ => {
                        let bounds = front_window(reading).ok_or(Blocked::NoWindow)?.bounds;
                        Point { x: bounds.x + bounds.width / 2.0, y: bounds.y + bounds.height / 2.0 }
                    }
                };
                ComputerAction::Scroll { at }
            }
        })
    }

    async fn carry_out(&self, call: &mut Call<'_>, step: &Step, action: &ComputerAction, reading: &Reading) -> Result<Option<ComputerOutcome>, Failure> {
        // the rules allow nothing but `open` without an app in front
        call.session.borrow_mut().app = match action {
            ComputerAction::Open { app } => Some(app.clone()),
            _ => reading.front.as_ref().map(|front| ComputerApp { bundle_id: front.bundle_id.clone(), name: front.name.clone() }),
        };
        self.publish();
        let window = front_window(reading).map(|window| window.id);
        let view = call.session.borrow().view.clone();
        // the window the keys go to: the one the picture shows, when what is over it could not be read
        let target = match (&view, window) {
            (Some(view), Some(window)) if view.front_id == window => view.window_id,
            _ => window.unwrap_or_default(),
        };
        let stop = |why| Ok(Some(ComputerOutcome::blocked(why)));
        let input = match step {
            Step::Look => return Ok(None),
            Step::Type(_) | Step::Press(_) if window.is_none() => return stop(Blocked::NoWindow),
            Step::Type(text) => Input::Type(target, text.clone()),
            Step::Press(keys) => Input::Press(target, keys.clone()),
            &Step::Click { x, y, button, double } => {
                // a picture serves one click, on the window it shows
                let shown = view.as_ref().filter(|view| !view.stale && window.is_some_and(|window| view.window_id == window || view.front_id == window));
                let Some(shown) = shown else { return stop(Blocked::StalePicture) };
                if let Some(view) = &mut call.session.borrow_mut().view {
                    view.stale = true;
                }
                Input::Click(Click { snapshot: shown.snapshot.clone(), x, y, button, double })
            }
            &Step::Scroll { direction, amount, .. } => {
                let &ComputerAction::Scroll { at } = action else { return stop(Blocked::NoWindow) };
                Input::Scroll(Scroll { x: at.x, y: at.y, direction, amount: amount.unwrap_or(SCROLL_AMOUNT) })
            }
            Step::Open => Input::Open(call.app.as_ref().map(|app| app.bundle_id.clone()).unwrap_or_default()),
        };
        {
            let mut state = self.state.borrow_mut();
            state.acting = true;
            state.expected = None;
        }
        let _acting = Acting(self);
        let done = self.drive(Some((call.id, &call.signal)), |driver| send(driver, input)).await?;
        call.confirmed &= done.confirmed;
        if let Step::Type(text) = step {
            call.typed += text.encode_utf16().count();
        }
        let expected = match action {
            &(ComputerAction::Click { at } | ComputerAction::Scroll { at }) => at,
            _ => reading.pointer,
        };
        let now = self.server.now();
        let mut state = self.state.borrow_mut();
        state.expected = Some(expected);
        state.since = now;
        Ok(None)
    }

    /// Brings to the front the app the agent is due back in, once the rules allow it as they would `open`.
    async fn come_back(&self, call: &Call<'_>, step: &Step, reading: &Reading, left: &mut bool) -> Result<Back, Failure> {
        // paused by this very reading: wait for the user, then read again
        if self.state.borrow().paused_on.is_some() {
            return Ok(Back::Again);
        }
        let raised = self.to_raise(call);
        let was_raised = raised.is_some();
        let app = raised.or_else(|| if *left { None } else { self.left_for_atrium(call, step, reading) });
        let Some(app) = app else { return Ok(Back::Nothing) };
        if was_raised && reading.secure && reading.front.as_ref().is_some_and(|front| front.bundle_id == app.bundle_id) {
            // in front already, on a password field of its own: the action is judged there
            call.session.borrow_mut().answered.iter_mut().for_each(|answered| answered.raise = false);
            return Ok(Back::Nothing);
        }
        match self.may_come_back(call, step, reading, &app) {
            // a yes still to serve is kept: the app comes back once what refused it is gone
            Err((why, app)) => return Ok(Back::Stop(self.blocked(&call.session, why, app))),
            Ok(Verdict::Ask { app, once, reason }) => return Ok(self.ask_user(call, app, once, reason).await.map_or(Back::Again, Back::Stop)),
            Ok(_) => {}
        }
        if was_raised {
            call.session.borrow_mut().answered.iter_mut().for_each(|answered| answered.raise = false);
        } else {
            *left = true;
        }
        self.bring_back(call, app.bundle_id).await?;
        Ok(Back::Again)
    }

    /// Whether the app may be brought to the front for this step: not when the step would be refused there anyway.
    fn may_come_back(&self, call: &Call<'_>, step: &Step, reading: &Reading, app: &ComputerApp) -> Result<Verdict, (Blocked, Option<ComputerApp>)> {
        let judged = |verdict: Verdict| match verdict {
            Verdict::Refuse { why, app } => Err((Blocked::Rules(why), app)),
            verdict => Ok(verdict),
        };
        let once = allowed_once(&call.session, &call.request);
        // plan mode only looks, and a look needs its app in front
        let plan_mode = !matches!(step, Step::Look) && self.server.plan_mode(call.id);
        let opening = judged(self.verdict(call.id, reading, &ComputerAction::Open { app: app.clone() }, once.clone(), plan_mode))?;
        if matches!(step, Step::Click { .. }) && call.session.borrow().view.as_ref().is_none_or(|view| view.stale) {
            return Err((Blocked::StalePicture, None));
        }
        let action = match step {
            Step::Press(keys) => ComputerAction::Press { keys: keys.clone() },
            Step::Type(_) => ComputerAction::Type,
            _ => return Ok(opening),
        };
        // the ordinary windows now over the app go behind it with Atrium's
        let mut there = reading.clone();
        there.windows.retain(|each| each.layer > 0);
        there.front = Some(super::super::rules::gate::Front { pid: 0, bundle_id: app.bundle_id.clone(), name: app.name.clone() });
        judged(self.verdict(call.id, &there, &action, once, self.server.plan_mode(call.id)))?;
        Ok(opening)
    }

    /// The app the user just allowed on its card, still to bring back: their click left Atrium in front.
    fn to_raise(&self, call: &Call<'_>) -> Option<ComputerApp> {
        let mut session = call.session.borrow_mut();
        let answered = session.answered.as_mut().filter(|answered| answered.raise && (!answered.once || answered.asked == call.request))?;
        if !answered.app.bundle_id.is_empty() && !matches!(call.request, ComputerRequest::Open { .. }) {
            return Some(answered.app.clone());
        }
        // `open` brings it itself, and an app with no bundle id cannot be
        answered.raise = false;
        None
    }

    async fn bring_back(&self, call: &Call<'_>, bundle_id: String) -> Result<(), Failure> {
        let input = Input::Open(bundle_id.clone());
        self.drive(Some((call.id, &call.signal)), |driver| send(driver, input)).await?;
        self.front(&bundle_id, FRONT).await;
        Ok(())
    }

    /// Waits for the app to be in front, as long as `time`: what follows judges what is there.
    async fn front(&self, bundle_id: &str, time: Duration) {
        let from = self.server.now();
        self.wait(time, || {
            self.watcher.last().is_some_and(|reading| {
                taken_since(&reading, from)
                    && reading.front.as_ref().is_some_and(|front| front.bundle_id == bundle_id)
                    && front_window(&reading).is_some()
                    && !self.server.atrium_in_front()
            })
        })
        .await;
    }

    /// The app this session was in, when only Atrium is in front of it: the user sends a message or lets the agent go on
    /// from there, which is not another app to ask about. Not when the session is in Atrium itself.
    fn left_for_atrium(&self, call: &Call<'_>, step: &Step, reading: &Reading) -> Option<ComputerApp> {
        if matches!(step, Step::Open) {
            return None;
        }
        let app = call.session.borrow().app.clone()?;
        let front = reading.front.as_ref().map(|front| front.bundle_id.as_str()).unwrap_or_default();
        if app.bundle_id.is_empty() || is_atrium(&app.bundle_id) || front == app.bundle_id {
            return None;
        }
        (self.server.atrium_in_front() || is_atrium(front)).then_some(app)
    }

    /// Opens a card and waits for the answer: None when the user allowed it.
    async fn ask_user(&self, call: &Call<'_>, app: ComputerApp, once: bool, reason: ComputerReason) -> Option<ComputerOutcome> {
        let refused = || ComputerOutcome::Refused { app: app.clone(), typed: 0 };
        if refused_before(&call.session, &call.request, &app) {
            return Some(refused());
        }
        let mut id = [0; 16];
        let _ = SystemRandom::new().fill(&mut id);
        let id = id.iter().map(|byte| format!("{byte:02x}")).collect();
        call.session.borrow_mut().card = Some(Card { card: ComputerCard { id, app: app.clone(), once, reason }, asked: call.request.clone() });
        self.state.borrow_mut().expected = None;
        self.publish();
        let left = Duration::from_secs_f64((call.deadline - self.server.now()).max(0.0) / 1000.0);
        if !self.wait(left, || call.session.borrow().card.is_none()).await {
            let holder = Some(call.id.to_owned());
            return Some(ComputerOutcome::Waiting { on: WaitingFor::Card, holder, app: Some(app), typed: 0 });
        }
        refused_before(&call.session, &call.request, &app).then(refused)
    }

    /// The picture that goes back with an action.
    async fn see_after(&self, call: &Call<'_>) -> Result<ComputerOutcome, Failure> {
        if let Some(app) = call.app.as_ref().filter(|_| matches!(call.request, ComputerRequest::Open { .. })) {
            self.front(&app.bundle_id, OPEN).await;
        }
        let app = call.session.borrow().app.clone();
        let once = allowed_once(&call.session, &call.request);
        let (picture, unread) = match self.look(call.id, &call.session, &call.signal, once, false).await {
            Ok(picture) => (picture, false),
            // what was done is done: told as failed, the agent would do it again
            Err(Failure::Driver(_)) if call.request != ComputerRequest::Look => (None, true),
            Err(failure) => return Err(failure),
        };
        let hidden = call.session.borrow().hidden.clone();
        Ok(ComputerOutcome::Ok { app, confirmed: call.confirmed, picture, hidden, unread })
    }
}
