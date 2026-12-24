//! server/glance-sender.ts: keeps the native app's Live Activity and widget right once the app is closed, through Apple:
//! the Live Activity by its own push token, the widget by a silent push that wakes the app a moment. Nothing goes to a
//! phone that has the app in front (it draws both itself), nor without the user's APNs key. Apple allows few of these:
//! what asks for an answer goes at once, the rest is spaced out.

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use futures_util::future::{join, join_all};
use shared::types::{Glance, Secret};
use tokio::task::{AbortHandle, spawn_local};

use super::{
    apns::{ApnsConfig, ApnsKind, ApnsOutcome, ApnsRegistration, ApnsTokens, ApnsWire, send_apns_activity, send_apns_glance},
    glance::{activity_key, widget_key},
    web::PageState,
};
use crate::base::now_ms;

/// Changes come in bursts: gathered this long.
pub const GLANCE_GATHER_MS: i64 = 2_000;
/// Between two updates of a Live Activity that ask nothing of the user.
pub const ACTIVITY_EVERY_MS: i64 = 60_000;
/// Between two silent pushes: Apple recommends no more than two or three an hour.
pub const WIDGET_EVERY_MS: i64 = 20 * 60_000;
/// How long a Live Activity stays with nothing to show: a session often goes on after a pause, and only the app may start
/// another.
pub const ACTIVITY_QUIET_MS: i64 = 10 * 60_000;

/// A phone with the app: its APNs registration, and the token of its running Live Activity when there is one.
pub struct GlanceTarget {
    pub device_id: String,
    pub registration: ApnsRegistration,
    pub activity: Option<Secret>,
}

/// What the sender asks of the server.
pub trait GlanceDeps {
    fn config(&self) -> Option<Rc<ApnsConfig>>;
    fn targets(&self) -> Vec<GlanceTarget>;
    fn pages(&self) -> Vec<PageState>;
    fn glance(&self, now: i64) -> Glance;
    /// this Live Activity ended, or Apple no longer knows its token
    fn drop_activity(&self, device_id: &str, token: &str);
    fn log(&self, message: &str);
    fn now(&self) -> i64 {
        now_ms()
    }
}

/// What a phone shows, as far as this computer knows.
#[derive(Default)]
struct Shown {
    activity: Option<String>,
    activity_token: Option<Secret>,
    activity_at: i64,
    asking: f64,
    quiet_since: Option<i64>,
    widget: Option<String>,
    widget_at: i64,
}

impl Shown {
    /// The app is in front: it drew this itself.
    fn drawn_by_the_app(&mut self, glance: &Glance, now: i64) {
        self.activity = Some(activity_key(glance));
        self.asking = glance.asking.0;
        self.widget = Some(widget_key(glance));
        self.quiet_from(glance, now);
    }

    /// Since when there is nothing to show, if so.
    fn quiet_from(&mut self, glance: &Glance, now: i64) {
        if glance.focus.is_some() {
            self.quiet_since = None;
        } else {
            self.quiet_since.get_or_insert(now);
        }
    }
}

struct Inner {
    deps: Rc<dyn GlanceDeps>,
    apple: Rc<dyn ApnsWire>,
    /// shared with sender.rs
    tokens: Rc<ApnsTokens>,
    shown: RefCell<HashMap<String, Rc<RefCell<Shown>>>>,
    /// the next look, and when
    timer: RefCell<Option<(i64, AbortHandle)>>,
}

/// To be used on the server's thread, inside its `LocalSet`.
#[derive(Clone)]
pub struct GlanceSender(Rc<Inner>);

impl GlanceSender {
    pub fn new(deps: Rc<dyn GlanceDeps>, apple: Rc<dyn ApnsWire>, tokens: Rc<ApnsTokens>) -> Self {
        Self(Rc::new(Inner { deps, apple, tokens, shown: RefCell::default(), timer: RefCell::default() }))
    }

    /// Something of a session, a phone or its Live Activity changed.
    pub fn changed(&self) {
        if self.0.deps.config().is_some() && !self.0.deps.targets().is_empty() {
            self.wake(self.0.deps.now() + GLANCE_GATHER_MS);
        }
    }

    fn wake(&self, at: i64) {
        let mut timer = self.0.timer.borrow_mut();
        if timer.as_ref().is_some_and(|(due, _)| at >= *due) {
            return;
        }
        if let Some((_, later)) = timer.take() {
            later.abort();
        }
        let wait = Duration::from_millis((at - self.0.deps.now()).max(0) as u64);
        let sender = self.clone();
        let task = spawn_local(async move {
            tokio::time::sleep(wait).await;
            // no longer to be stopped: what it sends is on its way
            sender.0.timer.borrow_mut().take();
            sender.flush().await;
        });
        *timer = Some((at, task.abort_handle()));
    }

    async fn flush(&self) {
        let deps = &self.0.deps;
        let (config, targets) = (deps.config(), deps.targets());
        self.0.shown.borrow_mut().retain(|id, _| targets.iter().any(|target| target.device_id == *id));
        let Some(config) = config.filter(|_| !targets.is_empty()) else { return };
        let now = deps.now();
        let glance = deps.glance(now);
        let in_front: Vec<String> = deps.pages().into_iter().filter(|page| page.active).filter_map(|page| page.device_id).collect();
        let sends = targets.iter().map(|target| {
            let (config, glance, in_front) = (&config, &glance, &in_front);
            async move {
                let shown = self.shown_on(target);
                if in_front.contains(&target.device_id) {
                    shown.borrow_mut().drawn_by_the_app(glance, now);
                    return;
                }
                join(self.activity(target, &shown, glance, config, now), self.widget(target, &shown, glance, config, now)).await;
            }
        });
        join_all(sends).await;
    }

    fn shown_on(&self, target: &GlanceTarget) -> Rc<RefCell<Shown>> {
        let shown = self.0.shown.borrow_mut().entry(target.device_id.clone()).or_default().clone();
        let mut new = shown.borrow_mut();
        if new.activity_token != target.activity {
            new.activity_token.clone_from(&target.activity);
            (new.activity, new.quiet_since, new.activity_at) = (None, None, 0);
        }
        drop(new);
        shown
    }

    async fn activity(&self, target: &GlanceTarget, shown: &RefCell<Shown>, glance: &Glance, config: &ApnsConfig, now: i64) {
        let Some(token) = &target.activity else { return };
        let (ends, urgent) = {
            let mut shown = shown.borrow_mut();
            shown.quiet_from(glance, now);
            let ends = shown.quiet_since.is_some_and(|since| now - since >= ACTIVITY_QUIET_MS);
            if let Some(since) = shown.quiet_since.filter(|_| !ends) {
                self.wake(since + ACTIVITY_QUIET_MS);
            }
            let key = activity_key(glance);
            if shown.activity.as_ref() == Some(&key) && !ends {
                return;
            }
            let urgent = glance.asking.0 != shown.asking;
            if !urgent && !ends && now - shown.activity_at < ACTIVITY_EVERY_MS {
                self.wake(shown.activity_at + ACTIVITY_EVERY_MS);
                return;
            }
            (shown.activity, shown.activity_at, shown.asking) = (Some(key), now, glance.asking.0);
            (ends, urgent)
        };
        let activity = ApnsRegistration { token: token.clone(), sandbox: target.registration.sandbox };
        let jwt = self.0.tokens.token(config, now);
        let outcome = send_apns_activity(&activity, glance, ends, urgent, config, &jwt, now, &*self.0.apple).await;
        if outcome.kind == ApnsKind::Gone || (ends && outcome.kind == ApnsKind::Sent) {
            self.0.deps.drop_activity(&target.device_id, token.expose());
        }
        if outcome.kind == ApnsKind::Failed {
            shown.borrow_mut().activity = None;
        }
        self.told("Live Activity", &outcome);
    }

    async fn widget(&self, target: &GlanceTarget, shown: &RefCell<Shown>, glance: &Glance, config: &ApnsConfig, now: i64) {
        {
            let mut shown = shown.borrow_mut();
            let key = widget_key(glance);
            if shown.widget.as_ref() == Some(&key) {
                return;
            }
            if now - shown.widget_at < WIDGET_EVERY_MS {
                self.wake(shown.widget_at + WIDGET_EVERY_MS);
                return;
            }
            (shown.widget, shown.widget_at) = (Some(key), now);
        }
        let jwt = self.0.tokens.token(config, now);
        let outcome = send_apns_glance(&target.registration, glance, config, &jwt, now, &*self.0.apple).await;
        if outcome.kind == ApnsKind::Failed {
            shown.borrow_mut().widget = None;
        }
        self.told("widget", &outcome);
    }

    fn told(&self, what: &str, outcome: &ApnsOutcome) {
        let kind = match outcome.kind {
            ApnsKind::Sent => return,
            ApnsKind::Gone => "gone",
            ApnsKind::Failed => "failed",
        };
        self.0.deps.log(&format!("{what} push {kind}{}", outcome.said()));
    }
}
