//! `PushSender`: the notifier's events (permission, question, finished, error) to the subscribed phones,
//! one per session after PUSH_DEBOUNCE without another (the last one wins, and its tag replaces the one shown), sent only
//! if what it says still holds (a permission answered meanwhile goes nowhere), to the devices push_recipients picks. A
//! permission or a question that a device did not get (its push service or Apple failed) is sent to it again
//! (PUSH_RETRY); one held back from a device for having Snowkite in front goes to it once that page is gone (`page_gone`),
//! if it still waits.

use std::{cell::RefCell, collections::HashMap, io, rc::Rc, time::Duration};

use futures_util::future::{join, join_all};
use shared::lists::js::is_id;
use shared::types::{AttentionKind, Glance, LimitQuestion, PushDetail, PushPayload, SessionInfo};
use tokio::task::{AbortHandle, spawn_local};

use super::{
    apns::{ApnsConfig, ApnsKind, ApnsRegistration, ApnsTokens, ApnsWire, send_apns},
    web::{PageState, PushKind, PushWire, Subscription, VapidKeys, labels, push_endpoint, push_payload, push_recipients, send_push},
};
use crate::{base::now_ms, i18n::st, sessions::activity::cut};

/// Events of one session closer than this make one notification: the last one.
pub const PUSH_DEBOUNCE: Duration = Duration::from_millis(1500);
/// A permission or a question whose notification failed is sent again after these, while it waits.
pub const PUSH_RETRY: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(30)];
const SUMMARY: usize = 120;

pub struct PushTarget {
    pub device_id: String,
    pub subscription: Subscription,
}

/// A phone with the native app.
pub struct ApnsTarget {
    pub device_id: String,
    pub registration: ApnsRegistration,
}

/// What the sender asks of the server. The `apns` ones are the native app's: without a config, nothing goes to Apple.
pub trait PushDeps {
    fn keys(&self) -> io::Result<Rc<VapidKeys>>;
    /// the devices subscribed now, each with its subscription
    fn targets(&self) -> Vec<PushTarget>;
    /// the pages open now
    fn pages(&self) -> Vec<PageState>;
    /// a session as it is now; None once it is gone
    fn session(&self, id: &str) -> Option<SessionInfo>;
    fn detail(&self) -> PushDetail;
    /// the push service no longer knows this subscription of the device: it goes, unless the device subscribed anew meanwhile
    fn drop_subscription(&self, device_id: &str, endpoint: &str);
    fn log(&self, message: &str);
    fn now(&self) -> i64 {
        now_ms()
    }
    fn apns_config(&self) -> Option<Rc<ApnsConfig>> {
        None
    }
    fn apns_targets(&self) -> Vec<ApnsTarget> {
        Vec::new()
    }
    /// Apple no longer knows this token: it goes, unless the device registered anew meanwhile
    fn drop_token(&self, _device_id: &str, _token: &str) {}
    /// the sessions at a glance, for the app's widget (glance.rs)
    fn glance(&self, _now: i64) -> Option<Glance> {
        None
    }
}

/// What the native app is told of: what waits for an answer, or broke. The end of a turn shows in its list and its Live
/// Activity, not as a notification.
fn for_the_app(kind: &AttentionKind) -> bool {
    matches!(kind, AttentionKind::Permission | AttentionKind::Question | AttentionKind::Error)
}

fn urgent(kind: &AttentionKind) -> bool {
    matches!(kind, AttentionKind::Permission | AttentionKind::Question)
}

/// The next notification of a session, not sent yet.
struct Waiting {
    timer: AbortHandle,
    /// None: a new event, for every device; else another try, for those
    only: Option<Vec<String>>,
}

struct Inner {
    deps: Rc<dyn PushDeps>,
    web: Rc<dyn PushWire>,
    apple: Rc<dyn ApnsWire>,
    /// shared with glance_sender.rs
    tokens: Rc<ApnsTokens>,
    /// by session, the notification to send next: after the debounce, or a retry
    waiting: RefCell<HashMap<String, Waiting>>,
    /// by device, the sessions whose permission or question it was not sent for having Snowkite in front
    held_back: RefCell<HashMap<String, Vec<(String, AttentionKind)>>>,
}

/// To be used on the server's thread, inside its `LocalSet`.
#[derive(Clone)]
pub struct PushSender(Rc<Inner>);

impl PushSender {
    pub fn new(deps: Rc<dyn PushDeps>, web: Rc<dyn PushWire>, apple: Rc<dyn ApnsWire>, tokens: Rc<ApnsTokens>) -> Self {
        Self(Rc::new(Inner { deps, web, apple, tokens, waiting: RefCell::default(), held_back: RefCell::default() }))
    }

    fn apns_targets(&self) -> Vec<ApnsTarget> {
        if self.0.deps.apns_config().is_some() { self.0.deps.apns_targets() } else { Vec::new() }
    }

    fn nobody(&self) -> bool {
        self.0.deps.targets().is_empty() && self.apns_targets().is_empty()
    }

    pub fn attention(&self, kind: &AttentionKind, session: &SessionInfo) {
        if !self.nobody() {
            self.later(session.id.clone(), PUSH_DEBOUNCE, kind.clone(), 0, None);
        }
    }

    /// A notice of Snowkite about a session (a pipeline member that is KO, late, or waits for a go), to the phones like its
    /// events: `brief` at the detail level `name`, `body` at `full`, neither when discreet.
    pub fn notice(&self, title: &str, body: &str, session_id: &str, kind: &AttentionKind, brief: Option<&str>) {
        if self.nobody() || !is_id(session_id, 100) {
            return;
        }
        let discreet = st().push.discreet;
        let (title, body) = match self.0.deps.detail() {
            PushDetail::Discreet => ("Snowkite", discreet),
            PushDetail::Name => (title, brief.unwrap_or(body)),
            _ => (title, body),
        };
        self.say(PushPayload { title: cut(title, 100), body: cut(body, SUMMARY), session_id: session_id.to_owned(), kind: kind.clone(), request_id: None, labels: labels() });
    }

    /// A usage limit asks what its stopped sessions do: one notification for the whole question, opening its first session.
    pub fn limit_question(&self, question: &LimitQuestion, title: &str, body: &str) {
        let Some(first) = question.sessions.first().filter(|_| !self.nobody()) else { return };
        let (title, body) = if self.0.deps.detail() == PushDetail::Discreet { ("Snowkite", st().push.discreet) } else { (title, body) };
        self.say(PushPayload { title: title.to_owned(), body: cut(body, SUMMARY), session_id: first.clone(), kind: AttentionKind::Question, request_id: None, labels: labels() });
    }

    /// One notification, sent at once and not tried again.
    fn say(&self, payload: PushPayload) {
        let sender = self.clone();
        spawn_local(async move {
            let kind = payload.kind.clone();
            sender.send(&payload, &kind, None, None).await;
        });
    }

    /// A device's page in front was hidden or closed, or stopped answering (a phone locked before it said so): what was
    /// held back from it and still waits goes to it now.
    pub fn page_gone(&self, device_id: &str) {
        let held = self.0.held_back.borrow_mut().remove(device_id);
        for (session_id, kind) in held.into_iter().flatten() {
            let (sender, only) = (self.clone(), vec![device_id.to_owned()]);
            spawn_local(async move { sender.flush(&session_id, kind, 0, Some(only)).await });
        }
    }

    /// A device's page came in front or left it (hidden, locked, closed): leaving it is `page_gone`.
    pub fn page_moved(&self, device_id: &str, before: bool, after: bool) {
        if before && !after {
            self.page_gone(device_id);
        }
    }

    /// The session's next notification, replacing one not sent yet. A retry (`only`) never takes the place of a newer
    /// event, which goes to everyone; two retries make one.
    fn later(&self, session_id: String, delay: Duration, kind: AttentionKind, attempt: usize, mut only: Option<Vec<String>>) {
        let mut waiting = self.0.waiting.borrow_mut();
        if let (Some(devices), Some(next)) = (&mut only, waiting.get(&session_id)) {
            let Some(others) = &next.only else { return };
            devices.extend(others.iter().filter(|id| !devices.contains(id)).cloned().collect::<Vec<_>>());
        }
        let (sender, id, devices) = (self.clone(), session_id.clone(), only.clone());
        let task = spawn_local(async move {
            tokio::time::sleep(delay).await;
            sender.0.waiting.borrow_mut().remove(&id);
            sender.flush(&id, kind, attempt, devices).await;
        });
        if let Some(replaced) = waiting.insert(session_id, Waiting { timer: task.abort_handle(), only }) {
            replaced.timer.abort();
        }
    }

    /// The session's notification, to the devices of `only` when given; the devices it failed to reach get it again while
    /// it waits.
    async fn flush(&self, session_id: &str, kind: AttentionKind, attempt: usize, only: Option<Vec<String>>) {
        let Some(session) = self.0.deps.session(session_id) else { return };
        if urgent(&kind) && session.permissions.is_empty() {
            return;
        }
        let payload = push_payload(&session, &kind, &self.0.deps.detail());
        let held_for = urgent(&kind).then_some(session_id);
        let missed = self.send(&payload, &kind, only.as_deref(), held_for).await;
        if let Some(delay) = PUSH_RETRY.get(attempt).filter(|_| urgent(&kind) && !missed.is_empty()) {
            self.later(session_id.to_owned(), *delay, kind, attempt + 1, Some(missed));
        }
    }

    /// Sends to the recipients (those of `only`, when given); the devices it failed to reach. `held_for`: the session whose
    /// notification a device with Snowkite in front does not get now, kept for `page_gone`.
    async fn send(&self, payload: &PushPayload, kind: &AttentionKind, only: Option<&[String]>, held_for: Option<&str>) -> Vec<String> {
        let deps = &self.0.deps;
        let now = deps.now();
        let wanted = |id: &String| only.is_none_or(|only| only.contains(id));
        let mut web = deps.targets();
        web.retain(|target| wanted(&target.device_id));
        let mut apple = self.apns_targets();
        apple.retain(|target| wanted(&target.device_id));
        let ids: Vec<String> = web.iter().map(|target| &target.device_id).chain(apple.iter().map(|target| &target.device_id)).cloned().collect();
        let pages = deps.pages();
        let to = push_recipients(&ids, &pages, now);
        if let Some(session_id) = held_for {
            let desk: Vec<PageState> = pages.into_iter().filter(|page| page.device_id.is_none()).collect();
            self.hold_back(session_id, kind, &ids, &to, &push_recipients(&ids, &desk, now));
        }
        web.retain(|target| to.contains(&target.device_id));
        apple.retain(|target| for_the_app(kind) && to.contains(&target.device_id));
        let (mut missed, more) = join(self.send_web(web, payload, kind, now), self.send_apple(apple, payload, now)).await;
        missed.extend(more.into_iter().filter(|id| !missed.contains(id)).collect::<Vec<_>>());
        missed
    }

    /// Keeps the devices that did not get the session's notification only for having Snowkite in front (`reachable`: those
    /// that would have without their own page).
    fn hold_back(&self, session_id: &str, kind: &AttentionKind, ids: &[String], to: &[String], reachable: &[String]) {
        let mut all = self.0.held_back.borrow_mut();
        for id in ids {
            let held = all.entry(id.clone()).or_default();
            held.retain(|(session, _)| session != session_id);
            if !to.contains(id) && reachable.contains(id) {
                held.push((session_id.to_owned(), kind.clone()));
            }
            if held.is_empty() {
                all.remove(id);
            }
        }
    }

    async fn send_apple(&self, targets: Vec<ApnsTarget>, payload: &PushPayload, now: i64) -> Vec<String> {
        let deps = &self.0.deps;
        let Some(config) = deps.apns_config().filter(|_| !targets.is_empty()) else { return Vec::new() };
        let jwt = self.0.tokens.token(&config, now);
        let glance = deps.glance(now);
        let sends = targets.into_iter().map(|ApnsTarget { device_id, registration }| {
            let (config, jwt, glance) = (&config, &jwt, &glance);
            async move {
                let outcome = send_apns(&registration, payload, config, jwt, now, &*self.0.apple, glance.as_ref()).await;
                match outcome.kind {
                    ApnsKind::Sent => {}
                    ApnsKind::Gone => {
                        deps.drop_token(&device_id, registration.token.expose());
                        deps.log(&format!("push: Apple no longer knows a device's token{}, dropped", outcome.said()));
                    }
                    ApnsKind::Failed => deps.log(&format!("push to Apple failed{}", outcome.said())),
                }
                (outcome.kind == ApnsKind::Failed).then_some(device_id)
            }
        });
        join_all(sends).await.into_iter().flatten().collect()
    }

    async fn send_web(&self, targets: Vec<PushTarget>, payload: &PushPayload, kind: &AttentionKind, now: i64) -> Vec<String> {
        let deps = &self.0.deps;
        if targets.is_empty() {
            return Vec::new();
        }
        let keys = match deps.keys() {
            Ok(keys) => keys,
            Err(error) => {
                deps.log(&format!("push failed: {error}"));
                return Vec::new();
            }
        };
        let sends = targets.into_iter().map(|PushTarget { device_id, subscription }| {
            let keys = &keys;
            async move {
                let outcome = send_push(&subscription, payload, keys, urgent(kind), now, &*self.0.web).await;
                let endpoint = subscription.endpoint.expose();
                // the host only: the rest of the address is the phone's own
                let host = push_endpoint(endpoint).and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_else(|| "?".to_owned());
                let status = outcome.status.map(|status| format!(" ({status})")).unwrap_or_default();
                match outcome.kind {
                    PushKind::Sent => {}
                    PushKind::Gone => {
                        deps.drop_subscription(&device_id, endpoint);
                        deps.log(&format!("push: {host} no longer knows a device's subscription{status}, dropped"));
                    }
                    PushKind::Failed => deps.log(&format!("push to {host} failed{status}")),
                    PushKind::Refused => deps.log(&format!("push to {host} refused")),
                }
                (outcome.kind == PushKind::Failed).then_some(device_id)
            }
        });
        join_all(sends).await.into_iter().flatten().collect()
    }
}
