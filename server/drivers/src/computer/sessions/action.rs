//! One action of an agent: its turn, no card and the user out of that app, a new reading of the screen, the rules, the
//! driver, then a look.

use std::fmt::Write as _;
use std::rc::Rc;
use std::time::Duration;

use fancy_regex::Regex;
use ring::rand::{SecureRandom, SystemRandom};
use shared::types::{ComputerApp, ComputerAsked, ComputerCard, ComputerPoint, ComputerReason};
use tokio::task::spawn_local;

use super::super::driver::{Button, Click, Direction, Done, Driver, DriverElement, DriverError, DriverReason, Scroll, Spot, Target};
use super::super::rules::gate::{ComputerAction, Reading, Refusal, ScreenWindow, Verdict, for_session, has_secure_field, is_browser, overlap};
use super::super::rules::watch::shown_name;
use super::computers::{Card, Session, SessionRef, Signal, View, aborted, taken_since};
use super::*;

/// how long the window of an app just opened is waited for
const OPEN: Duration = Duration::from_millis(2500);
const SCROLL_AMOUNT: f64 = 3.0;
/// a longer text is typed in parts of this many characters, each judged: the user may go to another app meanwhile
const TYPED_AT_ONCE: usize = 200;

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

/// One thing done in the app.
#[derive(Debug, PartialEq)]
enum Step {
    Open,
    Look,
    Click { at: ClickAt, button: Button, double: bool },
    Set { element: usize, text: String },
    Type(String),
    Press(Vec<String>),
    Scroll { direction: Direction, amount: Option<f64>, x: Option<f64>, y: Option<f64> },
}

/// How an action that was allowed went.
enum Carried {
    Done,
    Stop(ComputerOutcome),
    /// the screen is to be judged again
    Again,
}

/// A text is typed up to each tab and return, which are pressed: they may lead anywhere, and what follows is judged
/// again.
fn steps_of(request: &ComputerRequest) -> Vec<Step> {
    match request {
        ComputerRequest::Open { .. } => vec![Step::Open],
        ComputerRequest::Look => vec![Step::Look],
        &ComputerRequest::Click { at, button, double } => vec![Step::Click { at, button, double }],
        ComputerRequest::Set { element, text } => vec![Step::Set { element: *element, text: text.clone() }],
        ComputerRequest::Press { keys } => vec![Step::Press(keys.clone())],
        &ComputerRequest::Scroll { direction, amount, x, y } => vec![Step::Scroll { direction, amount, x, y }],
        ComputerRequest::Type { text } => {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            let mut steps = Vec::new();
            for part in text.split_inclusive(['\t', '\n']) {
                let typed: Vec<char> = part.trim_end_matches(['\t', '\n']).chars().collect();
                steps.extend(typed.chunks(TYPED_AT_ONCE).map(|characters| Step::Type(characters.iter().collect())));
                if part.ends_with(['\t', '\n']) {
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

/// What a character nobody sees, or one that turns the text around, is on the card.
fn visible(text: &str) -> String {
    static HIDDEN: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]").expect("a set of classes"));
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut shown = String::new();
    for each in text.chars() {
        let mut bytes = [0; 4];
        if each != '\n' && each != '\t' && HIDDEN.is_match(each.encode_utf8(&mut bytes)).unwrap_or(true) {
            let _ = write!(shown, "<U+{:04X}>", u32::from(each));
        } else {
            shown.push(each);
        }
    }
    shown
}

/// The request as its card says it.
fn asked_of(request: &ComputerRequest, view: Option<&View>) -> ComputerAsked {
    match request {
        ComputerRequest::Open { .. } => ComputerAsked::Open,
        ComputerRequest::Look => ComputerAsked::Look,
        ComputerRequest::Set { text, .. } | ComputerRequest::Type { text } => ComputerAsked::Type { text: visible(text) },
        ComputerRequest::Press { keys } => ComputerAsked::Press { keys: keys.iter().map(|key| visible(key)).collect::<Vec<_>>().join(" ") },
        ComputerRequest::Scroll { direction, .. } => ComputerAsked::Scroll { direction: direction.word().to_owned() },
        &ComputerRequest::Click { at, button, double } => {
            let point = match at {
                ClickAt::Point { x, y } => Some((x, y)),
                ClickAt::Element(element) => view.and_then(|view| view.controls.get(element)?.at).map(|at| (at.x, at.y)),
            };
            let at = view.zip(point).map(|(view, (x, y))| ComputerPoint { x, y, width: view.size.width, height: view.size.height });
            ComputerAsked::Click { button: button.word().to_owned(), double, at }
        }
    }
}

/// The app's main window: its frontmost ordinary one on screen.
pub(super) fn window_of<'a>(reading: &'a Reading, app: Option<&ComputerApp>) -> Option<&'a ScreenWindow> {
    let app = app?;
    reading.windows.iter().find(|each| each.bundle_id == app.bundle_id && each.layer == 0 && each.bounds.width > 1.0 && each.bounds.height > 1.0)
}

fn in_front(reading: &Reading, app: Option<&ComputerApp>) -> bool {
    app.is_some_and(|app| reading.front.as_ref().is_some_and(|front| front.bundle_id == app.bundle_id))
}

pub(super) fn target_of(window: &ScreenWindow) -> Target {
    Target { pid: window.pid, window_id: window.id }
}

/// The larger window of the same app under this one. What an app lays over its window while one types (a suggestion) is a
/// window too, with no element for the driver to read; a sheet's elements are in the list of the window that holds it.
pub(super) fn window_under<'a>(reading: &'a Reading, top: &ScreenWindow) -> Option<&'a ScreenWindow> {
    let area = |window: &ScreenWindow| window.bounds.width * window.bounds.height;
    let at = reading.windows.iter().position(|each| each == top)?;
    reading.windows[at + 1..].iter().find(|each| each.pid == top.pid && each.layer == 0 && overlap(&each.bounds, &top.bounds) && area(each) > area(top))
}

/// Why what this names in the last picture cannot be used, before anything else is looked at.
fn bad_aim(request: &ComputerRequest, session: &Session) -> Option<ComputerOutcome> {
    let (element, point) = match request {
        ComputerRequest::Click { at: ClickAt::Element(element), .. } | ComputerRequest::Set { element, .. } => (Some(*element), None),
        &ComputerRequest::Click { at: ClickAt::Point { x, y }, .. } => (None, Some((x, y))),
        &ComputerRequest::Scroll { x, y, .. } => (None, x.zip(y)),
        _ => return None,
    };
    let Some(view) = &session.view else { return Some(ComputerOutcome::blocked(Blocked::NoPicture)) };
    if let Some(element) = element {
        return view.controls.get(element).is_none().then(|| ComputerOutcome::blocked(Blocked::NoElement));
    }
    let inside = point.is_none_or(|(x, y)| (0.0..view.size.width).contains(&x) && (0.0..view.size.height).contains(&y));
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
        let session = self.session(session_id).filter(|session| session.borrow().on);
        let refused = match &session {
            None => Some(ComputerOutcome::Off),
            Some(_) if !self.server.in_turn(session_id) => Some(ComputerOutcome::failed("turnEnded")),
            Some(_) => None,
        };
        let call = self.me.upgrade().zip(session).filter(|_| refused.is_none()).map(|(computers, session)| {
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
                None => refused.unwrap_or(ComputerOutcome::Off),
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
        // a yes for one action does not outlive it
        if !matches!(outcome, ComputerOutcome::Waiting { .. }) {
            call.session.borrow_mut().answered = None;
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
        if let Some(wrong) = bad_aim(&call.request, &call.session.borrow()) {
            return Ok(wrong);
        }
        for step in steps_of(&call.request) {
            if let Some(stopped) = self.step(call, &step).await? {
                return Ok(stopped);
            }
        }
        self.see_after(call).await
    }

    /// Waits for the turn, the user and the card: None when the session may act.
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
        // looking and opening take nothing from the user
        let beside = matches!(call.request, ComputerRequest::Look | ComputerRequest::Open { .. });
        let may = || {
            let state = self.state.borrow();
            state.holder.as_deref() == Some(id) && call.session.borrow().card.is_none() && (!state.user_in_app || beside)
        };
        let left = Duration::from_secs_f64((call.deadline - self.server.now()).max(0.0) / 1000.0);
        if self.wait(left, may).await {
            return None;
        }
        let state = self.state.borrow();
        let (on, app) = if state.holder.as_deref() != Some(id) {
            (WaitingFor::Mouse, None)
        } else if let Some(card) = &call.session.borrow().card {
            (WaitingFor::Card, Some(card.card.app.clone()))
        } else {
            (WaitingFor::User, None)
        };
        Some(ComputerOutcome::Waiting { on, holder: state.holder.clone(), app, typed: 0 })
    }

    /// One thing done in the app, once the rules allow it on a new reading: None when done, else why not.
    async fn step(&self, call: &mut Call<'_>, step: &Step) -> Result<Option<ComputerOutcome>, Failure> {
        loop {
            if let Some(waiting) = self.ready(call).await {
                return Ok(Some(waiting));
            }
            self.wait(Duration::MAX, || !self.state.borrow().peeking).await;
            self.checked().await;
            let reading = self.screen_for_driver().await?;
            if self.state.borrow().user_in_app && !matches!(step, Step::Look | Step::Open) {
                continue;
            }
            let action = match step {
                Step::Open => ComputerAction::Open { app: call.app.clone().ok_or_else(|| DriverError::new(DriverReason::Refused, "No app to open."))? },
                Step::Look => ComputerAction::Look,
                Step::Click { .. } => ComputerAction::Click,
                Step::Set { .. } => ComputerAction::Set,
                Step::Type(_) => ComputerAction::Type,
                Step::Press(keys) => ComputerAction::Press { keys: keys.clone() },
                Step::Scroll { .. } => ComputerAction::Scroll,
            };
            let verdict = self.verdict(call.id, &reading, &action, allowed_once(&call.session, &call.request), self.server.plan_mode(call.id));
            match verdict {
                Verdict::Refuse { why } => return Ok(Some(self.blocked(&call.session, Blocked::Rules(why)))),
                Verdict::Ask { app, once, reason } => {
                    if let Some(stopped) = self.ask_user(call, app, once, reason).await {
                        return Ok(Some(stopped));
                    }
                }
                Verdict::Allow => match self.carry_out(call, step, &reading).await? {
                    Carried::Done => return Ok(None),
                    Carried::Stop(stopped) => return Ok(Some(stopped)),
                    Carried::Again => {}
                },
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

    fn blocked(&self, session: &SessionRef, why: Blocked) -> ComputerOutcome {
        if why == Blocked::Rules(Refusal::Password) {
            self.hide(session);
        }
        ComputerOutcome::blocked(why)
    }

    /// One driver call of this session.
    async fn input<T, F>(&self, call: &Call<'_>, ask: impl FnOnce(Rc<dyn Driver>) -> F) -> Result<T, DriverError>
    where
        F: Future<Output = Result<T, DriverError>>,
    {
        self.drive(Some((call.id, &call.signal)), ask).await
    }

    async fn carry_out(&self, call: &mut Call<'_>, step: &Step, reading: &Reading) -> Result<Carried, Failure> {
        let stop = |why| Ok(Carried::Stop(ComputerOutcome::blocked(why)));
        if *step == Step::Look {
            return Ok(Carried::Done);
        }
        if *step == Step::Open {
            {
                let mut session = call.session.borrow_mut();
                session.app.clone_from(&call.app);
                session.pid = None;
                session.view = None;
                session.shows_snowkite = false;
                session.picture = None;
                session.hidden = None;
            }
            self.publish();
            let bundle_id = call.app.as_ref().map(|app| app.bundle_id.clone()).unwrap_or_default();
            let pid = self.input(call, |driver| async move { driver.open(&bundle_id).await }).await?;
            call.session.borrow_mut().pid = Some(pid);
            if let Some(main) = self.input(call, |driver| async move { driver.main_window(pid).await }).await? {
                self.set_aside(&call.session, main).await;
            }
            self.input(call, |driver| async move { driver.show(pid).await }).await?;
            return Ok(Carried::Done);
        }
        let view = call.session.borrow().view.clone();
        let target = match self.target_for(call, step, reading, view.as_ref()).await? {
            Ok(target) => target,
            Err(why) => return stop(why),
        };
        let moved = self.set_aside(&call.session, target).await;
        if moved && matches!(step, Step::Scroll { .. } | Step::Click { at: ClickAt::Point { .. }, .. }) {
            return stop(Blocked::StalePicture);
        }
        if !matches!(step, Step::Click { .. } | Step::Scroll { .. }) {
            let elements = self.input(call, |driver| async move { driver.elements(target).await }).await?;
            let Some(elements) = elements.filter(|elements| !has_secure_field(Some(&elements.iter().map(|each| &each.screen).collect::<Vec<_>>()))) else {
                return Ok(Carried::Stop(self.blocked(&call.session, Blocked::Rules(Refusal::Password))));
            };
            if !call.session.borrow().shows_snowkite && self.holds_snowkite(&elements) {
                call.session.borrow_mut().shows_snowkite = true;
                return Ok(Carried::Again);
            }
        }
        if let Some(view) = &mut call.session.borrow_mut().view {
            view.used = true;
        }
        let element = |index: usize| view.as_ref().and_then(|view| view.controls.get(index)).map(|control| control.id.clone());
        let done: Done = match step {
            &Step::Click { at, button, double } => {
                let spot = match at {
                    ClickAt::Element(index) => element(index).map(Spot::Element),
                    ClickAt::Point { x, y } => view.as_ref().map(|view| Spot::Point { snapshot: view.snapshot.clone(), x, y }),
                };
                let Some(spot) = spot else { return stop(Blocked::NoPicture) };
                self.input(call, |driver| async move { driver.click(target, Click { spot, button, double }).await }).await?
            }
            Step::Set { element: index, text } => {
                let Some(id) = element(*index) else { return stop(Blocked::NoPicture) };
                let text = text.clone();
                self.input(call, |driver| async move { driver.set_value(target, id, text).await }).await?
            }
            &Step::Scroll { direction, amount, x, y } => {
                let Some(view) = &view else { return stop(Blocked::NoPicture) };
                let (x, y) = (x.unwrap_or(view.size.width / 2.0), y.unwrap_or(view.size.height / 2.0));
                let scroll = Scroll { x, y, direction, amount: amount.unwrap_or(SCROLL_AMOUNT) };
                self.input(call, |driver| async move { driver.scroll(target, scroll).await }).await?
            }
            Step::Type(text) => {
                let typed = text.clone();
                let done = self.input(call, |driver| async move { driver.type_text(target, typed).await }).await?;
                call.typed += text.encode_utf16().count();
                done
            }
            Step::Press(keys) => {
                let chord = keys.first().cloned().unwrap_or_default();
                self.input(call, |driver| async move { driver.press(target, chord).await }).await?
            }
            Step::Open | Step::Look => return Ok(Carried::Done),
        };
        call.confirmed &= done.confirmed;
        Ok(Carried::Done)
    }

    /// The window goes to the screen nobody sees, unless the user has the app in front: whether it moved.
    pub(super) async fn set_aside(&self, session: &SessionRef, target: Target) -> bool {
        let app = session.borrow().app.clone();
        match self.watcher.last() {
            Some(reading) if !in_front(&reading, app.as_ref()) => self.stage.place(target).await,
            _ => false,
        }
    }

    pub(super) fn holds_snowkite(&self, elements: &[DriverElement]) -> bool {
        elements.iter().any(|each| !each.url.is_empty() && self.server.is_snowkite_page(&each.url))
    }

    /// The window an action goes to: the one of the last picture when the action aims at something in it.
    async fn target_for(&self, call: &Call<'_>, step: &Step, reading: &Reading, view: Option<&View>) -> Result<Result<Target, Blocked>, Failure> {
        let (app, pid) = {
            let session = call.session.borrow();
            (session.app.clone(), session.pid)
        };
        let current = match (window_of(reading, app.as_ref()), pid) {
            (Some(window), _) => Some(target_of(window)),
            (None, Some(pid)) => self.input(call, |driver| async move { driver.main_window(pid).await }).await?,
            (None, None) => None,
        };
        let Some(current) = current else { return Ok(Err(Blocked::NoWindow)) };
        // whether the window of the picture is still the app's main one, or the one under a suggestion laid over it
        let still_there = |view: &View| {
            view.target.window_id == current.window_id
                || reading
                    .windows
                    .iter()
                    .find(|each| each.id == current.window_id)
                    .is_some_and(|top| window_under(reading, top).is_some_and(|under| under.id == view.target.window_id))
        };
        if matches!(step, Step::Type(_) | Step::Press(_)) {
            return Ok(Ok(view.filter(|view| still_there(view)).map_or(current, |view| view.target)));
        }
        let Some(view) = view else { return Ok(Err(Blocked::NoPicture)) };
        Ok(if view.used || !still_there(view) { Err(Blocked::StalePicture) } else { Ok(view.target) })
    }

    /// Opens a card and waits for the answer: None when the user allowed it.
    async fn ask_user(&self, call: &Call<'_>, app: ComputerApp, once: bool, reason: ComputerReason) -> Option<ComputerOutcome> {
        let refused = |app: ComputerApp| ComputerOutcome::Refused { app, typed: 0 };
        if refused_before(&call.session, &call.request, &app) {
            return Some(refused(app));
        }
        let (named, alone) = self.named(app.clone()).await;
        // never the Finder, which opens programs, a browser, signed in everywhere, nor an app that asks each time
        let always = reason == ComputerReason::New && alone && !is_browser(&app.bundle_id);
        if always && self.always.has(&named) {
            call.session.borrow_mut().agreed.insert(app.bundle_id);
            return None;
        }
        let mut id = [0; 16];
        let _ = SystemRandom::new().fill(&mut id);
        let id = id.iter().map(|byte| format!("{byte:02x}")).collect();
        let asked = asked_of(&call.request, call.session.borrow().view.as_ref());
        let session = once && for_session(&reason);
        let card = ComputerCard { id, app: named, once, reason, always: Some(always), session: Some(session), asked: Some(asked) };
        call.session.borrow_mut().card = Some(Card { card, asked: call.request.clone() });
        self.publish();
        let left = Duration::from_secs_f64((call.deadline - self.server.now()).max(0.0) / 1000.0);
        if !self.wait(left, || call.session.borrow().card.is_none()).await {
            let holder = Some(call.id.to_owned());
            return Some(ComputerOutcome::Waiting { on: WaitingFor::Card, holder, app: Some(app), typed: 0 });
        }
        refused_before(&call.session, &call.request, &app).then(|| refused(app))
    }

    /// The app as its card names it, and whether no other bears its identifier: one macOS cannot identify keeps its own
    /// name.
    async fn named(&self, app: ComputerApp) -> (ComputerApp, bool) {
        if app.bundle_id.is_empty() {
            return (app, false);
        }
        let names = self.server.app_names(&app.bundle_id).await;
        let name = shown_name(&app, &names);
        let alone = names.first().is_some_and(|(first, _)| *first == name);
        (ComputerApp { name, ..app }, alone)
    }

    /// The picture that goes back with an action.
    async fn see_after(&self, call: &Call<'_>) -> Result<ComputerOutcome, Failure> {
        if let Some(app) = call.app.as_ref().filter(|_| matches!(call.request, ComputerRequest::Open { .. })) {
            self.window_on_screen(app, OPEN).await;
        }
        let app = call.session.borrow().app.clone();
        let once = allowed_once(&call.session, &call.request);
        let (picture, unread) = match self.look(call.id, &call.session, &call.signal, once, false).await {
            Ok(picture) => (picture, false),
            // what was done is done: told as failed, the agent would do it again
            Err(Failure::Driver(_)) if call.request != ComputerRequest::Look => (None, true),
            Err(failure) => return Err(failure),
        };
        let session = call.session.borrow();
        let controls = session.view.as_ref().filter(|_| picture.is_some()).map(|view| view.controls.as_slice()).unwrap_or_default();
        let controls = controls
            .iter()
            .enumerate()
            .map(|(element, each)| {
                let role = each.screen.role.strip_prefix("AX").unwrap_or(&each.screen.role).to_owned();
                Control { element, role, label: each.label.clone(), value: each.value.clone() }
            })
            .collect();
        Ok(ComputerOutcome::Ok { app, confirmed: call.confirmed, picture, controls, hidden: session.hidden.clone(), unread })
    }

    async fn window_on_screen(&self, app: &ComputerApp, time: Duration) {
        let from = self.server.now();
        self.wait(time, || self.watcher.last().is_some_and(|reading| taken_since(&reading, from) && window_of(&reading, Some(app)).is_some())).await;
    }
}
