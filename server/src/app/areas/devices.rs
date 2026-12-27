//! Phones and notifications.

use std::cell::RefCell;
use std::io;
use std::rc::{Rc, Weak};
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use jiff::tz::TimeZone;
use serde_json::Value;
use shared::accounts::devices::{ACCESS_CHECK_MS, ACCESS_RETRY_MS, AccessNews, MAX_DEVICES, access_news, serve_again, tailscale_state};
use shared::types::{
    AccessState, AccessWait, AccessWatch, AttentionKind, ClientMessage, DeviceInfo, DeviceKind, DevicePermissions, DeviceVia, DevicesState, Glance, Hello, HelloDevice, HelloPush,
    LimitQuestion, Num, OwnMessage, PairingState, PermissionDecision, PushDetail, ServeOutcome, SessionInfo, TailscaleFacts, TailscaleSeen, ToastKind,
};
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::sleep;

use super::{Area, Asker};
use crate::app::hub::{Hub, Page};
use crate::devices::linked::answers::{DeviceAnswers, Held};
use crate::devices::linked::computer_scope::{To, computer_scope};
use crate::devices::linked::device_scope::{device_may, device_scope};
use crate::devices::linked::devices::{Claim as LinkedClaim, Devices as LinkedDevices, Link as LinkedLink, offer_url, parse_claim_input, parse_link_input, parse_trusted_input};
use crate::devices::linked::tailscale::{Seen, bridge_served, find_tailscale, read_tailscale, serve_bridge, serve_mods, stop_serving};
use crate::devices::push::apns::{ApnsConfig, ApnsRegistration, ApnsTokens, ApnsWire, read_apns_config};
use crate::devices::push::glance::glance_of;
use crate::devices::push::glance_sender::{GlanceDeps, GlanceSender};
use crate::devices::push::http2::Http2;
use crate::devices::push::https::Https;
use crate::devices::push::notifier::notify_text;
use crate::devices::push::sender::{ApnsTarget, PushDeps, PushSender};
use crate::devices::push::web::{PageState, PushWire, Subscription, VapidKeys, allowable, deniable, parse_push_subscription, read_or_create_vapid_keys};
use crate::i18n::st;
use crate::web::http::sides::{self, ClaimOutcome, LinkOutcome};
use crate::web::security::{allow_phone, forget_phone};

struct Inner {
    hub: Rc<Hub>,
    linked: LinkedDevices,
    /// the files and streams still being sent to them
    answers: DeviceAnswers,
    seen: RefCell<TailscaleSeen>,
    vapid: RefCell<Option<Rc<VapidKeys>>>,
    now: Rc<dyn Fn() -> i64>,
    pairing_timer: RefCell<Option<AbortHandle>>,
    phone_name: RefCell<Option<String>>,
    phone_owner: RefCell<Option<String>>,
    serve_again_times: RefCell<Vec<f64>>,
    access_watch: RefCell<AccessWatch>,
    /// the phones' access and permissions as last applied: what a change of the settings changed
    applied: RefCell<(bool, DevicePermissions)>,
    phone_change: tokio::sync::Mutex<()>,
    access_timer: RefCell<Option<AbortHandle>>,
    idle_timer: RefCell<Option<AbortHandle>>,
    push: PushSender,
    glance: GlanceSender,
    apns: RefCell<Option<Rc<ApnsConfig>>>,
}

impl Inner {
    fn new(hub: &Rc<Hub>, now: Rc<dyn Fn() -> i64>, web: Rc<dyn PushWire>, apple: Rc<dyn ApnsWire>) -> Rc<Self> {
        let file = hub.config().data_dir.join("devices.json");
        let access_watch = AccessWatch { known: None, since: Num(now() as f64) };
        let applied = {
            let preferences = &hub.settings.borrow().preferences;
            (preferences.phone_access, preferences.device_permissions.clone())
        };
        Rc::new_cyclic(move |weak: &std::rc::Weak<Inner>| {
            let weak = weak.clone();
            let forgotten = weak.clone();
            let clock = now.clone();
            let linked = LinkedDevices::new(
                Some(file),
                move || clock(),
                move |gone| {
                    if let Some(inner) = forgotten.upgrade() {
                        inner.disconnect(gone);
                        for device in gone {
                            println!("  ·  {}", (st().devices.revoked)(&device.name));
                        }
                        // once whoever was reading the list is done
                        spawn_local(async move { inner.broadcast_devices(To::Master) });
                    }
                },
            );
            let deps = Rc::new(Deps { inner: weak.clone() });
            let apns_tokens = Rc::new(ApnsTokens::default());
            let push = PushSender::new(deps.clone(), web, apple.clone(), apns_tokens.clone());
            let glance = GlanceSender::new(deps, apple, apns_tokens.clone());
            let apns = read_apns_config(&hub.config().data_dir.join("apns.json")).map(Rc::new);
            Self {
                hub: hub.clone(),
                linked,
                answers: DeviceAnswers::default(),
                seen: RefCell::new(TailscaleSeen { checked: false, installed: false, name: None, serve: None, taken: None }),
                vapid: RefCell::default(),
                now,
                pairing_timer: RefCell::default(),
                phone_name: RefCell::default(),
                phone_owner: RefCell::default(),
                serve_again_times: RefCell::default(),
                access_watch: RefCell::new(access_watch),
                applied: RefCell::new(applied),
                phone_change: tokio::sync::Mutex::new(()),
                access_timer: RefCell::default(),
                idle_timer: RefCell::default(),
                push,
                glance,
                apns: RefCell::new(apns),
            }
        })
    }

    fn access_state(&self) -> AccessState {
        let enabled = self.hub.settings.borrow().preferences.phone_access;
        tailscale_state(&TailscaleFacts { seen: self.seen.borrow().clone(), enabled })
    }

    fn access_address(&self, via: &DeviceVia) -> Option<String> {
        match via {
            DeviceVia::Tailscale => match self.access_state() {
                AccessState::Ready { address } => Some(address),
                _ => None,
            },
            DeviceVia::Other(_) => None,
        }
    }

    fn state(&self) -> DevicesState {
        let pairing = self.linked.pairing().and_then(|pairing| {
            let address = self.access_address(&pairing.via)?;
            Some(PairingState {
                via: pairing.via.clone(),
                kind: pairing.kind.clone(),
                url: offer_url(&address, &pairing.kind, &pairing.offer_id, pairing.code.expose()),
                expires_at: Num(pairing.expires_at as f64),
                request: pairing.request,
            })
        });
        let access = [(DeviceVia::Tailscale.as_str().to_owned(), self.access_state())].into_iter().collect();
        DevicesState { devices: self.linked.list(), pairing, max: Num(MAX_DEVICES as f64), access }
    }

    fn broadcast_devices(&self, to: To) {
        self.hub.broadcast_to(OwnMessage::Devices { state: self.state() }, to);
    }

    fn push_changed(&self, device_id: &str) {
        let on = self.linked.push_on(device_id);
        for page in self.hub.pages() {
            if page.device_id() == Some(device_id) {
                self.hub.send(&page, OwnMessage::Push { on });
            }
        }
        self.broadcast_devices(To::Master);
    }

    fn pairing_changed(self: &Rc<Self>) {
        if let Some(timer) = self.pairing_timer.borrow_mut().take() {
            timer.abort();
        }
        self.broadcast_devices(To::All);
        let Some(pairing) = self.linked.pairing() else { return };
        let delay = Duration::from_millis((pairing.expires_at - (self.now)() + 500).max(0) as u64);
        let weak = Rc::downgrade(self);
        let task = spawn_local(async move {
            sleep(delay).await;
            if let Some(inner) = weak.upgrade() {
                inner.pairing_changed();
            }
        });
        *self.pairing_timer.borrow_mut() = Some(task.abort_handle());
    }

    fn trusted(&self, login: &str) -> bool {
        self.hub.settings.borrow().preferences.tailscale_trust && self.phone_owner.borrow().as_deref().is_some_and(|owner| login.trim().to_lowercase() == owner)
    }

    fn access_changed(&self) {
        let state = self.access_state();
        let (watch, news) = access_news(&self.access_watch.borrow(), &state, (self.now)() as f64);
        *self.access_watch.borrow_mut() = watch;
        match news {
            Some(AccessNews::Back) => self.device_news(st().devices.access_back),
            Some(AccessNews::Lost) => {
                let AccessState::Waiting { reason, .. } = state else { return };
                let words = &st().devices.access_lost;
                let text = match reason {
                    AccessWait::Starting => words.starting,
                    AccessWait::NoTailscale => words.no_tailscale,
                    AccessWait::SignedOut => words.signed_out,
                    AccessWait::HttpsOff => words.https_off,
                    AccessWait::Taken => words.taken,
                    AccessWait::Failed | AccessWait::Other(_) => words.failed,
                };
                self.device_news(text);
            }
            None => {}
        }
    }

    async fn apply_phone_access(&self) {
        let _round = self.phone_change.lock().await;
        let config = self.hub.config();
        let port = u16::try_from(config.port).unwrap_or(0);
        let mods_port = u16::try_from(config.mods_port).unwrap_or(0);
        let enabled = self.hub.settings.borrow().preferences.phone_access;
        let cli = enabled.then(|| find_tailscale(&self.hub.env)).flatten();
        let read = match cli.as_deref() {
            Some(cli) => read_tailscale(cli).await,
            None => Seen::default(),
        };
        let wanted = read.name;
        *self.phone_owner.borrow_mut() = read.owner;
        let before = self.seen.borrow().clone();
        {
            let mut seen = self.seen.borrow_mut();
            seen.installed = cli.is_some();
            seen.name = wanted.clone();
        }
        let previous = self.phone_name.borrow().clone();
        if previous.as_ref().is_some_and(|previous| wanted.as_ref() != Some(previous)) {
            let previous = previous.unwrap();
            forget_phone(&mut self.hub.policy.borrow_mut(), &previous);
            let gone = self.linked.list();
            self.disconnect(&gone);
            *self.phone_name.borrow_mut() = None;
            self.seen.borrow_mut().taken = Some(false);
            self.serve_again_times.borrow_mut().clear();
            if let Some(stopper) = find_tailscale(&self.hub.env) {
                match stop_serving(&stopper, &previous, port, mods_port).await {
                    Ok(left) if !left.is_empty() => {
                        let ports = left.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
                        self.hub.log(&format!("tailscale serve: https ports {ports} are not Snowkite's, left as they are"), None);
                    }
                    Ok(_) => {}
                    Err(error) => self.hub.log("cannot stop tailscale serve", Some(&error)),
                }
            }
        }
        if wanted.is_none() {
            self.seen.borrow_mut().serve = None;
        }
        self.seen.borrow_mut().checked = enabled;

        let current = self.phone_name.borrow().clone();
        if let (Some(cli), Some(name)) = (cli.as_deref(), wanted.as_deref())
            && current.as_deref() == Some(name)
        {
            match bridge_served(cli, name, port).await {
                Some(true) => {
                    self.seen.borrow_mut().taken = Some(false);
                    self.serve_again_times.borrow_mut().clear();
                }
                Some(false) if self.seen.borrow().taken != Some(true) => {
                    let (serve, times) = {
                        let times = self.serve_again_times.borrow();
                        serve_again(&times, (self.now)() as f64)
                    };
                    *self.serve_again_times.borrow_mut() = times;
                    if serve {
                        self.hub.log(&format!("tailscale serve no longer hands https://{name} to Snowkite: served again"), None);
                        forget_phone(&mut self.hub.policy.borrow_mut(), name);
                        *self.phone_name.borrow_mut() = None;
                    } else {
                        self.hub.log(&format!("tailscale serve: https://{name} keeps being taken by another program: not served again until it lets go or Retry"), None);
                        self.seen.borrow_mut().taken = Some(true);
                    }
                }
                _ => {}
            }
        }

        let current = self.phone_name.borrow().clone();
        if let (Some(cli), Some(name)) = (cli.as_deref(), wanted.as_deref())
            && current.as_deref() != Some(name)
        {
            match serve_bridge(cli, port).await {
                Ok(()) => {
                    if let Err(error) = serve_mods(cli, mods_port).await {
                        self.hub.log("cannot serve the mods to the phone", Some(&error));
                    }
                    allow_phone(&mut self.hub.policy.borrow_mut(), name);
                    *self.phone_name.borrow_mut() = Some(name.to_owned());
                    self.seen.borrow_mut().serve = Some(ServeOutcome { name: name.to_owned(), ok: true, error: None });
                }
                Err(error) => {
                    self.hub.log("cannot start tailscale serve", Some(&error));
                    self.seen.borrow_mut().serve = Some(ServeOutcome { name: name.to_owned(), ok: false, error: Some(error) });
                }
            }
        }
        if self.seen.borrow().clone() != before {
            self.broadcast_devices(To::Master);
        }
        self.access_changed();
    }

    fn vapid_keys(&self) -> io::Result<Rc<VapidKeys>> {
        if let Some(keys) = self.vapid.borrow().as_ref() {
            return Ok(keys.clone());
        }
        let keys = Rc::new(read_or_create_vapid_keys(&self.hub.config().data_dir.join("push-vapid.json"))?);
        *self.vapid.borrow_mut() = Some(keys.clone());
        Ok(keys)
    }

    fn vapid_or_null(&self) -> Option<Rc<VapidKeys>> {
        self.vapid_keys().map_err(|error| self.hub.log("cannot make the notification keys", Some(&error.to_string()))).ok()
    }

    fn glance(&self, now: i64) -> Glance {
        let sessions = self.hub.app().map(|app| app.sessions.manager.list()).unwrap_or_default();
        let detail = self.hub.settings.borrow().preferences.push_detail.clone();
        glance_of(&sessions, &detail, now, &TimeZone::system())
    }

    fn device_news(&self, text: &str) {
        println!("  ·  {text}");
        if self.hub.settings.borrow().notifications() {
            let hub = self.hub.clone();
            notify_text(self.hub.app_port.as_deref(), &self.hub.env, st().devices.title, text, "", move |message| hub.log(message, None));
        }
    }

    /// Unlinked and cut at once. Err: the file could not be written, the device would be back after a restart.
    fn revoke(&self, device_id: &str) -> Result<(), String> {
        let (gone, saved) = self.linked.revoke(device_id);
        if let Some(gone) = gone {
            self.disconnect(std::slice::from_ref(&gone));
            self.device_news(&(st().devices.revoked)(&gone.name));
            self.broadcast_devices(To::All);
        }
        saved.map_err(|error| error.to_string())
    }

    fn revoke_all(&self) -> Result<(), String> {
        let (gone, saved) = self.linked.revoke_all();
        self.disconnect(&gone);
        if !gone.is_empty() {
            self.device_news(&(st().devices.revoked_all)(gone.len() as f64));
        }
        self.broadcast_devices(To::All);
        saved.map_err(|error| error.to_string())
    }

    /// Looks at Tailscale now rather than at the next round: its serve too, whatever it answered last.
    async fn retry_access(&self) {
        self.seen.borrow_mut().serve = None;
        self.seen.borrow_mut().taken = Some(false);
        self.serve_again_times.borrow_mut().clear();
        self.apply_phone_access().await;
    }

    fn answer(&self, device_id: &str, session_id: &str, request_id: &str, address: &str, decision: PermissionDecision) -> bool {
        let message = ClientMessage::Answer { session_id: session_id.to_owned(), request_id: request_id.to_owned(), decision: decision.clone() };
        let permissions = self.hub.settings.borrow().preferences.device_permissions.clone();
        let pairing = self.linked.pairing().map(|pairing| pairing.kind);
        if !device_may(&message, &permissions, pairing.as_ref()) {
            return false;
        }
        let Some(app) = self.hub.app() else { return false };
        let session = app.sessions.manager.list().into_iter().find(|session| session.id == session_id);
        let allowed = match &decision {
            PermissionDecision::Deny => deniable(session.as_ref(), request_id),
            PermissionDecision::Allow => allowable(session.as_ref(), request_id),
            _ => false,
        };
        if !allowed || app.sessions.manager.answer(session_id, request_id, &decision).is_err() {
            return false;
        }
        self.linked.touch(device_id, address);
        true
    }

    /// Cuts the pages, the files still being sent and the Mac's picture streams of these devices: at once, without waiting
    /// for their goodbye.
    fn disconnect(&self, gone: &[DeviceInfo]) {
        let ids: Vec<String> = gone.iter().map(|device| device.id.clone()).collect();
        self.answers.cut(&ids);
        if let Some(app) = self.hub.app() {
            app.computer.cut_off(&ids);
            app.simulator.cut_off(&ids);
        }
        for page in self.hub.pages() {
            if page.device_id().is_some_and(|id| gone.iter().any(|device| device.id == id)) {
                self.hub.leave(&page);
                page.client.terminate();
            }
        }
    }
}

struct Deps {
    inner: Weak<Inner>,
}

impl Deps {
    fn inner(&self) -> Rc<Inner> {
        self.inner.upgrade().expect("the devices are still running")
    }

    fn page_states(&self) -> Vec<PageState> {
        self.inner()
            .hub
            .pages()
            .iter()
            .map(|page| {
                let presence = page.presence.get().unwrap_or_default();
                PageState { device_id: page.device_id().map(str::to_owned), active: presence.active, input_at: presence.input_at }
            })
            .collect()
    }
}

impl PushDeps for Deps {
    fn keys(&self) -> io::Result<Rc<VapidKeys>> {
        self.inner().vapid_keys()
    }

    fn targets(&self) -> Vec<crate::devices::push::sender::PushTarget> {
        self.inner().linked.push_targets()
    }

    fn pages(&self) -> Vec<PageState> {
        self.page_states()
    }

    fn session(&self, id: &str) -> Option<SessionInfo> {
        let inner = self.inner();
        let app = inner.hub.app()?;
        app.sessions.manager.list().into_iter().find(|session| session.id == id).or_else(|| app.machines.session(id))
    }

    fn detail(&self) -> PushDetail {
        self.inner().hub.settings.borrow().preferences.push_detail.clone()
    }

    fn drop_subscription(&self, device_id: &str, endpoint: &str) {
        let inner = self.inner();
        inner.linked.drop_push(device_id, endpoint);
        inner.push_changed(device_id);
    }

    fn log(&self, message: &str) {
        println!("  ·  {message}");
    }

    fn now(&self) -> i64 {
        (self.inner().now)()
    }

    fn apns_config(&self) -> Option<Rc<ApnsConfig>> {
        self.inner().apns.borrow().clone()
    }

    fn apns_targets(&self) -> Vec<ApnsTarget> {
        self.inner().linked.apns_targets().into_iter().map(|target| ApnsTarget { device_id: target.device_id, registration: target.registration }).collect()
    }

    fn drop_token(&self, device_id: &str, token: &str) {
        let inner = self.inner();
        inner.linked.drop_apns(device_id, token);
        inner.push_changed(device_id);
    }

    fn glance(&self, now: i64) -> Option<Glance> {
        Some(self.inner().glance(now))
    }
}

impl GlanceDeps for Deps {
    fn config(&self) -> Option<Rc<ApnsConfig>> {
        self.inner().apns.borrow().clone()
    }

    fn targets(&self) -> Vec<crate::devices::push::glance_sender::GlanceTarget> {
        self.inner().linked.apns_targets()
    }

    fn pages(&self) -> Vec<PageState> {
        self.page_states()
    }

    fn glance(&self, now: i64) -> Glance {
        self.inner().glance(now)
    }

    fn drop_activity(&self, device_id: &str, token: &str) {
        self.inner().linked.drop_activity(device_id, token);
    }

    fn log(&self, message: &str) {
        println!("  ·  {message}");
    }

    fn now(&self) -> i64 {
        (self.inner().now)()
    }
}

pub struct Devices {
    inner: Rc<Inner>,
    web: Rc<Web>,
}

struct Web {
    inner: Rc<Inner>,
}

fn link_outcome(outcome: LinkedLink) -> LinkOutcome {
    match outcome {
        LinkedLink::Requested { request_id, .. } => LinkOutcome::Requested { request_id },
        LinkedLink::Cancelled => LinkOutcome::Cancelled,
        LinkedLink::Refused => LinkOutcome::Refused,
        LinkedLink::Closed => LinkOutcome::Closed,
    }
}

fn claim_outcome(inner: &Inner, outcome: io::Result<LinkedClaim>) -> ClaimOutcome {
    match outcome {
        Ok(LinkedClaim::Pending) => ClaimOutcome::Pending,
        Ok(LinkedClaim::Linked { cookie, .. }) => ClaimOutcome::Linked { cookie },
        Ok(LinkedClaim::Refused) => ClaimOutcome::Refused,
        Ok(LinkedClaim::Expired) => ClaimOutcome::Expired,
        Ok(LinkedClaim::Cancelled) => ClaimOutcome::Cancelled,
        Ok(LinkedClaim::Full) => ClaimOutcome::Full,
        Ok(LinkedClaim::Busy) => ClaimOutcome::Busy,
        Err(error) => {
            inner.hub.log("cannot write the devices file", Some(&error.to_string()));
            ClaimOutcome::Refused
        }
    }
}

impl sides::Devices for Web {
    fn authenticate(&self, cookie: &str, via: DeviceVia) -> Option<String> {
        self.inner.linked.authenticate(cookie, &via).map(|device| device.id)
    }

    fn challenge(&self, device_id: &str) -> String {
        self.inner.linked.challenge(device_id)
    }

    fn proof_valid(&self, device_id: &str, proof: Option<&str>) -> bool {
        self.inner.linked.proof_valid(device_id, proof)
    }

    fn computer(&self, device_id: &str) -> bool {
        self.inner.linked.computer(device_id)
    }

    fn hold(&self, device_id: &str) -> Option<Held> {
        Some(self.inner.answers.hold(device_id))
    }

    fn offer_open(&self, via: DeviceVia, kind: DeviceKind) -> bool {
        self.inner.linked.offer_open(&via, &kind)
    }

    fn link(&self, body: Value, via: DeviceVia, kind: DeviceKind) -> LocalBoxFuture<'static, LinkOutcome> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let outcome = inner.linked.link(parse_link_input(&body), &via, &kind);
            match &outcome {
                LinkedLink::Requested { name, .. } => {
                    inner.device_news(&(st().devices.asks)(name));
                    inner.pairing_changed();
                }
                LinkedLink::Cancelled => {
                    inner.device_news(st().devices.twice);
                    inner.hub.broadcast_to(OwnMessage::Toast { kind: ToastKind::Error, text: st().devices.twice.to_owned(), r#ref: None, back: None }, To::Master);
                    inner.pairing_changed();
                }
                _ => {}
            }
            link_outcome(outcome)
        })
    }

    fn claim(&self, body: &Value, via: DeviceVia) -> Option<ClaimOutcome> {
        let (request_id, code) = parse_claim_input(body)?;
        let outcome = self.inner.linked.claim(&request_id, code.expose(), &via);
        match &outcome {
            Ok(LinkedClaim::Linked { device, .. }) => {
                self.inner.device_news(&(st().devices.linked)(&device.name));
                self.inner.pairing_changed();
            }
            Ok(LinkedClaim::Expired) => self.inner.pairing_changed(),
            _ => {}
        }
        Some(claim_outcome(&self.inner, outcome))
    }

    fn trusted(&self, login: &str) -> bool {
        self.inner.trusted(login)
    }

    fn link_trusted(&self, body: &Value, via: DeviceVia) -> Option<ClaimOutcome> {
        let (name, public_key) = parse_trusted_input(body)?;
        let outcome = self.inner.linked.link_trusted(name, public_key, via);
        if let Ok(LinkedClaim::Linked { device, .. }) = &outcome {
            self.inner.device_news(&(st().devices.linked)(&device.name));
            self.inner.pairing_changed();
        }
        Some(claim_outcome(&self.inner, outcome))
    }

    fn deny(&self, device_id: &str, session_id: &str, request_id: &str, address: &str) -> bool {
        self.inner.answer(device_id, session_id, request_id, address, PermissionDecision::Deny)
    }

    fn allow(&self, device_id: &str, session_id: &str, request_id: &str, address: &str) -> bool {
        self.inner.answer(device_id, session_id, request_id, address, PermissionDecision::Allow)
    }

    fn resubscribe(&self, device_id: &str, subscription: &Value) -> bool {
        // null: the push service dropped the subscription, and the old one goes
        let parsed = parse_push_subscription(subscription);
        if parsed.is_none() && !subscription.is_null() {
            return false;
        }
        match self.inner.linked.set_push(device_id, parsed) {
            Ok(true) => {
                self.inner.push_changed(device_id);
                true
            }
            Ok(false) => false,
            Err(error) => {
                self.inner.hub.log("cannot write the devices file", Some(&error.to_string()));
                false
            }
        }
    }
}

impl Devices {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self::with_clock(hub, Rc::new(crate::base::now_ms))
    }

    fn with_clock(hub: &Rc<Hub>, now: Rc<dyn Fn() -> i64>) -> Self {
        Self::with_wires(hub, now, Rc::new(Https::new(&hub.env)), Rc::new(Http2::new(&hub.env)))
    }

    fn with_wires(hub: &Rc<Hub>, now: Rc<dyn Fn() -> i64>, web: Rc<dyn PushWire>, apple: Rc<dyn ApnsWire>) -> Self {
        let inner = Inner::new(hub, now, web, apple);
        let web = Rc::new(Web { inner: inner.clone() });
        Self { inner, web }
    }

    #[cfg(all(test, unix))]
    async fn apply_phone_access(&self) {
        self.inner.apply_phone_access().await;
    }

    /// The settings changed: the computer's pages see the phones' access as it is,
    /// each phone is told what it may do now, and the access follows without waiting for the next look.
    pub fn preferences_changed(&self) {
        let inner = &self.inner;
        let (access, permissions) = {
            let preferences = &inner.hub.settings.borrow().preferences;
            (preferences.phone_access, preferences.device_permissions.clone())
        };
        let (access_before, before) = inner.applied.replace((access, permissions.clone()));
        if access != access_before {
            // Tailscale is slow to answer: until it did, an access just turned on shows as starting, never as before
            inner.seen.borrow_mut().checked = false;
        }
        inner.broadcast_devices(To::Master);
        for page in inner.hub.pages().iter().filter(|page| page.device_id().is_some() && !page.computer()) {
            if permissions.full != before.full {
                // full access given or taken back: its page starts over from what it may have now
                page.client.close();
            } else if permissions != before {
                inner.hub.send(page, OwnMessage::DeviceScope { scope: device_scope(&permissions) });
            }
        }
        let inner = inner.clone();
        spawn_local(async move { inner.apply_phone_access().await });
    }

    /// A linked device, as it is now; None: it gets nothing.
    pub fn device(&self, device_id: &str) -> Option<DeviceInfo> {
        self.inner.linked.list().into_iter().find(|device| device.id == device_id)
    }

    /// A device in use is not idle.
    pub fn touch(&self, device_id: &str, address: &str) {
        self.inner.linked.touch(device_id, address);
    }

    /// The kind of device a pairing under way is for.
    pub fn pairing_kind(&self) -> Option<DeviceKind> {
        self.inner.linked.pairing().map(|pairing| pairing.kind)
    }

    /// A device's page came to the front or left it.
    pub fn page_moved(&self, page: &Page, was_in_front: bool, in_front: bool) {
        if let Some(device_id) = page.device_id() {
            self.inner.push.page_moved(device_id, was_in_front, in_front);
        }
        self.glance_changed();
    }

    /// What is not a message the server knows.
    pub fn unread(&self, raw: &Value, page: &Page) {
        let Some(device_id) = page.device_id() else { return };
        if raw.get("t").and_then(Value::as_str) != Some("pushSubscribe") {
            return;
        }
        self.inner.hub.send(page, OwnMessage::Toast { kind: ToastKind::Error, text: st().push.bad_subscription.to_owned(), r#ref: None, back: None });
        self.inner.hub.send(page, OwnMessage::Push { on: self.inner.linked.push_on(device_id) });
    }

    /// A session starts to wait for the user: the phones' notification.
    pub fn push_attention(&self, kind: AttentionKind, session: &SessionInfo) {
        self.inner.push.attention(&kind, session);
    }

    /// The phones' notification for a question of Claude's usage limit.
    pub fn push_limit_question(&self, question: LimitQuestion, title: &str, body: &str) {
        self.inner.push.limit_question(&question, title, body);
    }

    /// A notice about a session to the phones.
    pub fn push_notice(&self, title: &str, body: &str, session_id: &str, kind: &AttentionKind, brief: Option<&str>) {
        if !session_id.is_empty() {
            self.inner.push.notice(title, body, session_id, kind, brief);
        }
    }

    /// A session or a phone changed: what the phones' app shows of them may have to.
    pub fn glance_changed(&self) {
        self.inner.glance.changed();
    }

    /// The linked devices: their cookies and proofs, and the pairing.
    pub fn web(&self) -> Option<Rc<dyn sides::Devices>> {
        Some(self.web.clone())
    }
}

impl Area for Devices {
    async fn start(&self) -> io::Result<()> {
        let weak = Rc::downgrade(&self.inner);
        let task = spawn_local(async move {
            loop {
                sleep(Duration::from_secs(3600)).await;
                let Some(inner) = weak.upgrade() else { return };
                if inner.hub.stopping() {
                    return;
                }
                inner.linked.list();
            }
        });
        *self.inner.idle_timer.borrow_mut() = Some(task.abort_handle());
        Ok(())
    }

    fn listening(&self) {
        let weak = Rc::downgrade(&self.inner);
        let task = spawn_local(async move {
            let mut first = true;
            loop {
                let delay = {
                    let Some(inner) = weak.upgrade() else { return };
                    let enabled = inner.hub.settings.borrow().preferences.phone_access;
                    if first || enabled || inner.phone_name.borrow().is_some() {
                        inner.apply_phone_access().await;
                    }
                    first = false;
                    let waiting = inner.hub.settings.borrow().preferences.phone_access && !matches!(inner.access_state(), AccessState::Ready { .. });
                    Duration::from_millis(if waiting { ACCESS_RETRY_MS } else { ACCESS_CHECK_MS } as u64)
                };
                sleep(delay).await;
                if weak.upgrade().is_none_or(|inner| inner.hub.stopping()) {
                    return;
                }
            }
        });
        *self.inner.access_timer.borrow_mut() = Some(task.abort_handle());
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        if matches!(
            &message,
            ClientMessage::PushSubscribe { .. }
                | ClientMessage::PushUnsubscribe
                | ClientMessage::ApnsRegister { .. }
                | ClientMessage::ApnsUnregister
                | ClientMessage::ApnsActivity { .. }
        ) && from.page.device_id().is_none()
        {
            self.inner.hub.send(&from.page, OwnMessage::Toast { kind: ToastKind::Error, text: st().push.only_device.to_owned(), r#ref: None, back: None });
            return Ok(None);
        }
        match message {
            ClientMessage::ApnsRegister { token, sandbox } => {
                let device_id = from.page.device_id().unwrap_or_default();
                *self.inner.apns.borrow_mut() = read_apns_config(&self.inner.hub.config().data_dir.join("apns.json")).map(Rc::new);
                self.inner.linked.set_apns(device_id, Some(ApnsRegistration { token, sandbox })).map_err(|error| error.to_string())?;
                self.inner.push_changed(device_id);
                Ok(None)
            }
            ClientMessage::ApnsUnregister => {
                let device_id = from.page.device_id().unwrap_or_default();
                self.inner.linked.set_apns(device_id, None).map_err(|error| error.to_string())?;
                self.inner.push_changed(device_id);
                Ok(None)
            }
            ClientMessage::ApnsActivity { token } => {
                let device_id = from.page.device_id().unwrap_or_default();
                self.inner.linked.set_activity(device_id, token).map_err(|error| error.to_string())?;
                self.inner.glance.changed();
                Ok(None)
            }
            ClientMessage::PushSubscribe { subscription } => {
                let device_id = from.page.device_id().unwrap_or_default();
                let subscription = Subscription { endpoint: subscription.endpoint, p256dh: subscription.keys.p256dh, auth: subscription.keys.auth };
                self.inner.linked.set_push(device_id, Some(subscription)).map_err(|error| error.to_string())?;
                self.inner.push_changed(device_id);
                Ok(None)
            }
            ClientMessage::PushUnsubscribe => {
                let device_id = from.page.device_id().unwrap_or_default();
                self.inner.linked.set_push(device_id, None).map_err(|error| error.to_string())?;
                self.inner.push_changed(device_id);
                Ok(None)
            }
            ClientMessage::DeviceOffer { via, kind } => {
                if self.inner.access_address(&via).is_none() {
                    return Err(st().devices.no_access.to_owned());
                }
                self.inner.linked.create_offer(via, kind).ok_or_else(|| (st().devices.full)(MAX_DEVICES as f64))?;
                self.inner.pairing_changed();
                Ok(None)
            }
            ClientMessage::DeviceOfferCancel => {
                self.inner.linked.cancel_offer();
                self.inner.pairing_changed();
                Ok(None)
            }
            ClientMessage::AccessRetry => {
                self.inner.retry_access().await;
                Ok(None)
            }
            ClientMessage::DeviceRename { id, name } => {
                if self.inner.linked.rename(&id, &name).map_err(|error| error.to_string())? {
                    self.inner.broadcast_devices(To::All);
                }
                Ok(None)
            }
            ClientMessage::DeviceRevoke { id } => {
                self.inner.revoke(&id)?;
                Ok(None)
            }
            ClientMessage::DeviceRevokeAll => {
                self.inner.revoke_all()?;
                Ok(None)
            }
            // a linked computer takes itself off; a phone is unlinked from this computer only
            ClientMessage::UnlinkMe => {
                match from.page.device_id().filter(|_| from.page.computer()) {
                    Some(device_id) => self.inner.revoke(device_id)?,
                    None => self.inner.hub.send(&from.page, OwnMessage::Toast { kind: ToastKind::Error, text: st().devices.forbidden.to_owned(), r#ref: None, back: None }),
                }
                Ok(None)
            }
            ClientMessage::DeviceDecide { request_id, allow } => {
                if let Some(name) = self.inner.linked.decide(&request_id, allow).filter(|_| !allow) {
                    println!("  ·  {}", (st().devices.refused)(&name));
                }
                self.inner.pairing_changed();
                Ok(None)
            }
            other => Ok(Some(other)),
        }
    }

    fn hello(&self, hello: &mut Hello, page: &Page) -> Vec<OwnMessage> {
        let permissions = self.inner.hub.settings.borrow().preferences.device_permissions.clone();
        let mut after = Vec::new();
        if page.is_master() || (page.device_id().is_some() && !page.computer() && permissions.full) {
            after.push(OwnMessage::Devices { state: self.inner.state() });
        }
        let Some(device_id) = page.device_id() else { return after };
        let Some(device) = self.device(device_id) else { return after };
        if self.inner.linked.touch(device_id, &page.address) {
            self.inner.device_news(&(st().devices.first_connection)(&device.name));
        }
        self.inner.broadcast_devices(To::Master);
        if page.computer() {
            hello.version = Some(self.inner.hub.version.clone());
            hello.boot = Some(self.inner.hub.boot.clone());
            hello.device = Some(HelloDevice { id: device.id, name: device.name, scope: computer_scope(), push: None });
        } else {
            let push = self.inner.vapid_or_null().map(|keys| HelloPush { key: keys.public_key.clone(), on: self.inner.linked.push_on(device_id) });
            hello.device = Some(HelloDevice { id: device.id, name: device.name, scope: device_scope(&permissions), push });
        }
        after
    }

    fn closed(&self, page: &Page) {
        if let Some(device_id) = page.device_id() {
            // a phone that locks or loses its network: what was held while it was in front goes to it
            let in_front = page.presence.get().is_some_and(|presence| presence.active);
            self.inner.push.page_moved(device_id, in_front, false);
        }
    }

    async fn shutdown(&self) {
        for timer in [&self.inner.access_timer, &self.inner.idle_timer, &self.inner.pairing_timer] {
            if let Some(timer) = timer.borrow_mut().take() {
                timer.abort();
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::tests::app;

    /// The program that stands in for Claude Code, contract/fake-claude.ts. Windows runs no script: there it is laid out in
    /// `folder` as npm lays Claude Code out, a .cmd with its package beside it (see `claude_command`).
    pub(crate) fn fake_claude(folder: &std::path::Path) -> String {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../contract/fake-claude.ts");
        if !cfg!(windows) {
            return script.to_owned();
        }
        let package = folder.join("node_modules").join("@anthropic-ai").join("claude-code");
        std::fs::create_dir_all(&package).unwrap();
        let load = format!("import(require('node:url').pathToFileURL({}).href);\n", serde_json::to_string(script).unwrap());
        std::fs::write(package.join("cli.js"), load).unwrap();
        let shim = folder.join("claude.cmd");
        std::fs::write(&shim, "@node \"%~dp0node_modules\\@anthropic-ai\\claude-code\\cli.js\" %*\r\n").unwrap();
        shim.to_string_lossy().into_owned()
    }

    async fn on_app<F: std::future::Future<Output = ()>>(test: impl FnOnce(Rc<App>) -> F) {
        let folder = tempfile::tempdir().unwrap();
        let app = app(folder.path());
        tokio::task::LocalSet::new().run_until(test(app)).await;
    }

    #[cfg(unix)]
    fn fake_tailscale(folder: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
        let served = folder.join("served.json");
        let cli = folder.join("fake-tailscale.ts");
        let placeholder = "path.join(process.env.HOME!, 'served.json')";
        let script = include_str!("../../../../contract/fake-tailscale.ts").replace(placeholder, &serde_json::to_string(&served.to_string_lossy()).unwrap());
        std::fs::write(&cli, script).unwrap();
        let mut permissions = std::fs::metadata(&cli).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&cli, permissions).unwrap();
        let status = std::process::Command::new(&cli).arg("status").output().unwrap();
        assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
        (served, cli)
    }

    fn app_with(folder: &std::path::Path, extra: (&str, String)) -> Rc<App> {
        let home = folder.to_string_lossy().into_owned();
        let mut env = Environment::from([("OFFICE_DIR".to_owned(), home.clone()), (extra.0.to_owned(), extra.1)]);
        // Node, which runs the stand-ins, does not start on Windows without it
        env.extend(std::env::var("SystemRoot").map(|root| ("SystemRoot".to_owned(), root)));
        let config = load_config(&env, &home, std::path::Path::exists);
        let mut settings = Settings::new(folder.join("settings.json"), home.clone());
        settings.preferences.notifications = false;
        App::new(Started {
            env,
            home,
            build: "dev".to_owned(),
            dev: false,
            config,
            settings,
            crew: Crew::new(folder.join("crew.json")),
            agents: Agents::new(folder.join("agents.json")),
            claude_defaults: serde_json::from_value(json!({ "current": {}, "outputStyles": [] })).unwrap(),
            policy: loopback_policy(&[4848], create_secret()),
            app_port: None,
        })
    }

    #[tokio::test]
    async fn starts_with_the_http_side_of_the_linked_devices() {
        on_app(|app| async move {
            app.devices.start().await.unwrap();
            assert!(app.devices.web().is_some(), "the device addresses are plugged in");
        })
        .await;
    }

    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
    use ring::rand::SystemRandom;
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
    use serde_json::json;
    use shared::accounts::devices::OFFER_TTL_MS;
    use shared::types::{ClientMessage, LimitDirection, PushKeys, PushSubscription, Secret, ServeOutcome};

    use crate::app::App;
    use crate::app::areas::Asker;
    use crate::app::hub::{Page, Presence, Started};
    use crate::base::config::load_config;
    use crate::base::environment::Environment;
    use crate::claude::process::ClaudeBinary;
    use crate::claude::stream::requests::{ElicitationField, ElicitationRequest, FieldKind};
    use crate::devices::linked::computer_scope::computer_scope;
    use crate::devices::linked::device_scope::device_scope;
    use crate::devices::push::apns::{ApnsAnswer, ApnsRequest, ApnsWire};
    use crate::devices::push::glance_sender::GLANCE_GATHER_MS;
    use crate::devices::push::sender::PUSH_DEBOUNCE;
    use crate::devices::push::web::{PushWire, WebAnswer, WebRequest};
    use crate::settings::agents::Agents;
    use crate::settings::crew::Crew;
    use crate::settings::preferences::Settings;
    use crate::web::http::socket;
    use crate::web::security::{Principal, create_secret, loopback_policy};
    use futures_util::StreamExt as _;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::protocol::Role;

    struct TestScreen(WebSocketStream<tokio::io::DuplexStream>);

    impl TestScreen {
        /// Waits for the server to say goodbye.
        async fn until_closed(&mut self) {
            loop {
                match tokio::time::timeout(Duration::from_secs(5), self.0.next()).await.expect("a goodbye") {
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                    _ => continue,
                }
            }
        }

        async fn next(&mut self) -> Value {
            loop {
                let message = tokio::time::timeout(std::time::Duration::from_secs(5), self.0.next()).await.expect("a message").expect("connected").unwrap();
                match message {
                    Message::Text(text) => return serde_json::from_str(&text).unwrap(),
                    Message::Close(_) => panic!("closed before the expected message"),
                    _ => continue,
                }
            }
        }
    }

    async fn page(app: &App, caller: Principal, computer: bool) -> (Rc<Page>, TestScreen) {
        let (near, far) = tokio::io::duplex(1 << 20);
        let (client, _) = socket::open(WebSocketStream::from_raw_socket(near, Role::Server, None).await);
        let page = app.hub.join(client, &caller, computer, "127.0.0.1".to_owned());
        (page, TestScreen(WebSocketStream::from_raw_socket(far, Role::Client, None).await))
    }

    fn link_in(devices: &Devices, name: &str, kind: DeviceKind) -> (String, String) {
        let devices = &devices.inner.linked;
        let offer = devices.create_offer(DeviceVia::Tailscale, kind.clone()).unwrap();
        let random = SystemRandom::new();
        let document = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, document.as_ref(), &random).unwrap();
        let point = pair.public_key().as_ref();
        let public = json!({ "kty": "EC", "crv": "P-256", "x": B64.encode(&point[1..33]), "y": B64.encode(&point[33..]) });
        let body = json!({ "id": offer.id, "code": offer.code.expose(), "nonce": "n".repeat(22), "name": name, "publicKey": public });
        let LinkedLink::Requested { request_id, .. } = devices.link(parse_link_input(&body), &DeviceVia::Tailscale, &kind) else { panic!("the offer takes the request") };
        devices.decide(&request_id, true);
        let LinkedClaim::Linked { cookie, device } = devices.claim(&request_id, offer.code.expose(), &DeviceVia::Tailscale).unwrap() else { panic!("the approved request links") };
        (device.id, cookie.expose().to_owned())
    }

    fn link(app: &App, name: &str, kind: DeviceKind) -> (String, String) {
        link_in(&app.devices, name, kind)
    }

    #[tokio::test]
    async fn a_phone_gets_its_own_scope_and_notification_key_in_hello() {
        on_app(|app| async move {
            let (id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (page, _screen) = page(&app, Principal::Device { device_id: id.clone() }, false).await;
            let mut hello = app.hello_of_the_server();
            let after = app.devices.hello(&mut hello, &page);
            let device = hello.device.expect("the phone knows itself");
            assert_eq!(device.id, id);
            assert_eq!(device.scope, device_scope(&app.hub.settings.borrow().preferences.device_permissions));
            assert!(device.push.is_some(), "the public VAPID key is made on demand");
            assert!(after.is_empty(), "a limited phone gets no devices message");
        })
        .await;
    }

    #[tokio::test]
    async fn a_computer_gets_its_own_scope_and_the_server_boot_in_hello() {
        on_app(|app| async move {
            let (id, _) = link(&app, "Laptop", DeviceKind::Computer);
            let (page, _screen) = page(&app, Principal::Device { device_id: id.clone() }, true).await;
            let mut hello = app.hello_of_the_server();
            let after = app.devices.hello(&mut hello, &page);
            let device = hello.device.expect("the computer knows itself");
            assert_eq!(device.scope, computer_scope());
            assert!(device.push.is_none());
            assert_eq!(hello.version.as_deref(), Some(app.hub.version.as_str()));
            assert_eq!(hello.boot.as_deref(), Some(app.hub.boot.as_str()));
            assert!(after.is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn an_offer_waits_for_a_ready_phone_access() {
        on_app(|app| async move {
            let (master, _screen) = page(&app, Principal::Master, false).await;
            let from = Asker { page: master, from_device: false };
            let error = app.devices.handle(ClientMessage::DeviceOffer { via: DeviceVia::Tailscale, kind: DeviceKind::Mobile }, &from).await.unwrap_err();
            assert_eq!(error, crate::i18n::st().devices.no_access);
            assert_eq!(app.devices.pairing_kind(), None);
        })
        .await;
    }

    #[tokio::test]
    async fn revoking_a_device_cuts_its_page_and_its_cookie_at_once() {
        on_app(|app| async move {
            let (id, cookie) = link(&app, "Pocket", DeviceKind::Mobile);
            let (phone, _screen) = page(&app, Principal::Device { device_id: id.clone() }, false).await;
            let (master, mut master_screen) = page(&app, Principal::Master, false).await;
            let held = app.devices.web().unwrap().hold(&id).expect("held");
            let from = Asker { page: master, from_device: false };
            let left = app.devices.handle(ClientMessage::DeviceRevoke { id: id.clone() }, &from).await.unwrap();
            assert!(left.is_none());
            assert!(app.devices.device(&id).is_none());
            assert!(!app.hub.connected(&phone));
            assert_eq!(app.devices.web().unwrap().authenticate(&cookie, DeviceVia::Tailscale), None);
            // nor is anything more of what was being sent to it
            let mut body = held.wrap(crate::web::http::reply::stream(futures_util::stream::pending()));
            assert!(http_body_util::BodyExt::frame(&mut body).await.unwrap().is_err());
            let message = master_screen.next().await;
            assert_eq!(message["t"], "devices");
            assert_eq!(message["state"]["devices"], json!([]));
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_pairing_disappears_when_its_offer_expires() {
        on_app(|app| async move {
            let now = Rc::new(std::cell::Cell::new(1_800_000_000_000));
            let clock = now.clone();
            let devices = Devices::with_clock(&app.hub, Rc::new(move || clock.get()));
            ready_to_pair(&devices, &app);
            let (master, mut screen) = page(&app, Principal::Master, false).await;
            let from = Asker { page: master, from_device: false };
            let left = devices.handle(ClientMessage::DeviceOffer { via: DeviceVia::Tailscale, kind: DeviceKind::Mobile }, &from).await.unwrap();
            assert!(left.is_none());
            let first = screen.next().await;
            assert_eq!(first["state"]["pairing"]["kind"], "mobile");
            assert!(first["state"]["pairing"]["url"].as_str().unwrap().starts_with("https://box.tail0000.ts.net/link#"));

            now.set(now.get() + OFFER_TTL_MS as i64 + 500);
            tokio::time::advance(std::time::Duration::from_millis(OFFER_TTL_MS as u64 + 500)).await;
            let second = screen.next().await;
            assert_eq!(second["state"]["pairing"], Value::Null);
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn phone_access_serves_the_bridge_and_stops_it_cleanly() {
        let folder = tempfile::tempdir().unwrap();
        let (served, cli) = fake_tailscale(folder.path());
        let app = app_with(folder.path(), ("OFFICE_TAILSCALE", cli.to_string_lossy().into_owned()));
        tokio::task::LocalSet::new()
            .run_until(async move {
                let devices = Devices::with_clock(&app.hub, Rc::new(crate::base::now_ms));
                app.hub.settings.borrow_mut().preferences.phone_access = true;
                app.hub.settings.borrow_mut().preferences.tailscale_trust = true;
                devices.apply_phone_access().await;
                assert_eq!(devices.inner.access_state(), AccessState::Ready { address: "https://box.tail0000.ts.net".to_owned() });
                assert!(devices.web().unwrap().trusted(" Dev@example.com "));
                assert!(!devices.web().unwrap().trusted("other@example.com"));
                {
                    let policy = app.hub.policy.borrow();
                    assert!(policy.allowed_hosts.contains("box.tail0000.ts.net"));
                    assert!(policy.phone_hosts.contains("box.tail0000.ts.net"));
                    assert!(policy.allowed_origins.contains("https://box.tail0000.ts.net"));
                }
                let config = app.hub.config();
                let served_now: Value = serde_json::from_str(&std::fs::read_to_string(&served).unwrap()).unwrap();
                assert_eq!(served_now["443"], json!(format!("http://127.0.0.1:{}", config.port)));
                assert_eq!(served_now["8443"], json!(format!("http://127.0.0.1:{}", config.mods_port)));

                app.hub.settings.borrow_mut().preferences.phone_access = false;
                devices.apply_phone_access().await;
                assert_eq!(devices.inner.access_state(), AccessState::Off);
                let policy = app.hub.policy.borrow();
                assert!(!policy.allowed_hosts.contains("box.tail0000.ts.net"));
                assert!(!policy.phone_hosts.contains("box.tail0000.ts.net"));
                assert!(!policy.allowed_origins.contains("https://box.tail0000.ts.net"));
                drop(policy);
                let served_now: Value = serde_json::from_str(&std::fs::read_to_string(&served).unwrap()).unwrap();
                assert_eq!(served_now, json!({}));
            })
            .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn listening_applies_phone_access_and_shutdown_stops_the_watch() {
        let folder = tempfile::tempdir().unwrap();
        let (_served, cli) = fake_tailscale(folder.path());
        let app = app_with(folder.path(), ("OFFICE_TAILSCALE", cli.to_string_lossy().into_owned()));
        tokio::task::LocalSet::new()
            .run_until(async move {
                let devices = Devices::with_clock(&app.hub, Rc::new(crate::base::now_ms));
                app.hub.settings.borrow_mut().preferences.phone_access = true;
                devices.listening();
                tokio::time::timeout(std::time::Duration::from_secs(5), async {
                    loop {
                        if matches!(devices.inner.access_state(), AccessState::Ready { .. }) {
                            break;
                        }
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .expect("listening applies the access");
                devices.shutdown().await;
            })
            .await;
    }

    #[tokio::test]
    async fn pairing_moves_from_the_offer_to_the_linked_device() {
        on_app(|app| async move {
            let devices = Devices::with_clock(&app.hub, Rc::new(crate::base::now_ms));
            ready_to_pair(&devices, &app);
            let (master, mut screen) = page(&app, Principal::Master, false).await;
            let from = Asker { page: master, from_device: false };
            let web = devices.web().unwrap();
            devices.handle(ClientMessage::DeviceOffer { via: DeviceVia::Tailscale, kind: DeviceKind::Mobile }, &from).await.unwrap();
            let offer = screen.next().await;
            let url = offer["state"]["pairing"]["url"].as_str().unwrap();
            let (offer_id, code) = url.split('#').nth(1).unwrap().split_once('.').unwrap();

            let random = SystemRandom::new();
            let document = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
            let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, document.as_ref(), &random).unwrap();
            let point = pair.public_key().as_ref();
            let public = json!({ "kty": "EC", "crv": "P-256", "x": B64.encode(&point[1..33]), "y": B64.encode(&point[33..]) });
            let body = json!({ "id": offer_id, "code": code, "nonce": "n".repeat(22), "name": "Pocket", "publicKey": public });
            let LinkOutcome::Requested { request_id } = web.link(body, DeviceVia::Tailscale, DeviceKind::Mobile).await else { panic!("the offer takes the request") };
            let requested = tokio::time::timeout(Duration::from_secs(1), screen.next()).await.expect("the request is shown");
            assert_eq!(requested["state"]["pairing"]["request"]["name"], "Pocket");

            let left = devices.handle(ClientMessage::DeviceDecide { request_id: request_id.clone(), allow: true }, &from).await.unwrap();
            assert!(left.is_none());
            let approved = screen.next().await;
            assert_eq!(approved["state"]["pairing"]["request"]["approved"], true);
            let claimed = web.claim(&json!({ "requestId": request_id, "code": code }), DeviceVia::Tailscale);
            assert!(matches!(claimed, Some(ClaimOutcome::Linked { .. })));
            let linked = screen.next().await;
            assert_eq!(linked["state"]["devices"][0]["name"], "Pocket");
            assert_eq!(linked["state"]["pairing"], Value::Null);
        })
        .await;
    }

    #[derive(Clone, Default)]
    struct FakeWeb(Rc<RefCell<Vec<WebRequest>>>);

    impl PushWire for FakeWeb {
        fn post(&self, request: WebRequest) -> LocalBoxFuture<'_, Result<WebAnswer, String>> {
            self.0.borrow_mut().push(request);
            Box::pin(async { Ok(WebAnswer { status: 201, body: String::new() }) })
        }
    }

    #[derive(Clone, Default)]
    struct FakeApple(Rc<RefCell<Vec<ApnsRequest>>>);

    impl ApnsWire for FakeApple {
        fn send(&self, _host: &'static str, request: ApnsRequest) -> LocalBoxFuture<'_, Result<ApnsAnswer, String>> {
            self.0.borrow_mut().push(request);
            Box::pin(async { Ok(ApnsAnswer { status: 200, reason: None }) })
        }
    }

    fn subscription() -> PushSubscription {
        PushSubscription {
            endpoint: Secret::from("https://fcm.googleapis.com/fcm/send/abc".to_owned()),
            keys: PushKeys {
                p256dh: Secret::from("BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".to_owned()),
                auth: Secret::from("BTBZMqHH6r4Tts7J_aSIgg".to_owned()),
            },
        }
    }

    fn subscribe(devices: &Devices, device_id: &str) {
        let typed = subscription();
        devices.inner.linked.set_push(device_id, Some(Subscription { endpoint: typed.endpoint, p256dh: typed.keys.p256dh, auth: typed.keys.auth })).unwrap();
    }

    #[tokio::test]
    async fn a_phone_subscribes_and_unsubscribes_its_own_notifications() {
        on_app(|app| async move {
            let (id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (phone, mut phone_screen) = page(&app, Principal::Device { device_id: id }, false).await;
            let (_master, mut master_screen) = page(&app, Principal::Master, false).await;
            let from = Asker { page: phone, from_device: true };
            let left = app.devices.handle(ClientMessage::PushSubscribe { subscription: subscription() }, &from).await.unwrap();
            assert!(left.is_none());
            assert_eq!(phone_screen.next().await, json!({ "t": "push", "on": true }));
            let listed = master_screen.next().await;
            assert_eq!(listed["state"]["devices"][0]["notifications"], true);

            let left = app.devices.handle(ClientMessage::PushUnsubscribe, &from).await.unwrap();
            assert!(left.is_none());
            assert_eq!(phone_screen.next().await, json!({ "t": "push", "on": false }));
            let listed = master_screen.next().await;
            assert_eq!(listed["state"]["devices"][0]["notifications"], false);
        })
        .await;
    }

    #[tokio::test]
    async fn an_unreadable_subscription_is_refused_and_the_real_state_is_sent() {
        on_app(|app| async move {
            let (id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (phone, mut screen) = page(&app, Principal::Device { device_id: id }, false).await;
            app.devices.unread(&json!({ "t": "pushSubscribe", "subscription": { "endpoint": "https://example.com" } }), &phone);
            let toast = screen.next().await;
            assert_eq!(toast["t"], "toast");
            assert_eq!(toast["text"], crate::i18n::st().push.bad_subscription);
            assert_eq!(screen.next().await, json!({ "t": "push", "on": false }));
        })
        .await;
    }

    fn limit_question() -> LimitQuestion {
        LimitQuestion {
            id: "q1".to_owned(),
            account: "main".to_owned(),
            direction: LimitDirection::Away,
            resets_at: None,
            sessions: vec!["s1".to_owned()],
            answer: None,
            agent: None,
        }
    }

    #[tokio::test]
    async fn a_limit_question_reaches_the_subscribed_phone_through_the_push_transport() {
        on_app(|app| async move {
            let web = Rc::new(FakeWeb::default());
            let apple = Rc::new(FakeApple::default());
            let devices = Devices::with_wires(&app.hub, Rc::new(crate::base::now_ms), web.clone(), apple.clone());
            let (id, _) = link_in(&devices, "Pocket", DeviceKind::Mobile);
            subscribe(&devices, &id);
            devices.push_limit_question(limit_question(), "Limit reached", "Choose an agent");
            settle().await;
            assert_eq!(web.0.borrow().len(), 1, "one Web Push request");
            assert_eq!(web.0.borrow()[0].url.as_str(), "https://fcm.googleapis.com/fcm/send/abc");
            assert!(apple.0.borrow().is_empty(), "no APNs registration, no Apple request");
            devices.shutdown().await;
        })
        .await;
    }

    /// An app whose sessions can run the stand-in for Claude Code, a script that names node on its first line.
    async fn on_claude_app<F: std::future::Future<Output = ()>>(test: impl FnOnce(Rc<App>) -> F) {
        let folder = tempfile::tempdir().unwrap();
        let app = app_with(folder.path(), ("PATH", std::env::var("PATH").unwrap()));
        tokio::task::LocalSet::new().run_until(test(app)).await;
    }

    /// Lets what was just started run as far as it can without the clock moving.
    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    /// A subscribed phone with its page in front, and a permission its notification is held back for.
    async fn held_in_front(devices: &Devices, app: &App, web: &FakeWeb, session: &SessionInfo) -> Rc<Page> {
        let (id, _) = link_in(devices, "Pocket", DeviceKind::Mobile);
        subscribe(devices, &id);
        let (phone, _screen) = page(app, Principal::Device { device_id: id }, false).await;
        phone.presence.set(Some(Presence { active: true, input_at: 0 }));
        devices.push_attention(AttentionKind::Permission, session);
        // moved by hand, once the push waits on it: on Windows the output of the session's Claude is read on a blocking
        // thread, and a paused clock does not move by itself while one runs
        settle().await;
        tokio::time::advance(PUSH_DEBOUNCE + Duration::from_millis(1)).await;
        settle().await;
        assert!(web.0.borrow().is_empty(), "the phone in front draws the request itself");
        phone
    }

    async fn permission_session(app: &App) -> SessionInfo {
        let config = app.hub.config();
        let work = config.data_dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        app.hub.settings.borrow_mut().preferences.roots = vec![work.to_string_lossy().into_owned()];
        app.hub.apply_settings();
        Area::start(&app.sessions).await.unwrap();
        app.hub.set_claude(ClaudeBinary { path: fake_claude(&config.data_dir), version: "2.1.337".to_owned() });
        let info =
            app.sessions.manager.create(serde_json::from_value(json!({ "cwd": work, "name": "Alpha", "text": "ask permission" })).unwrap(), Default::default()).await.unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let session = app.sessions.manager.session(&info.id).unwrap();
            let snapshot = session.snapshot();
            if !snapshot.permissions.is_empty() {
                return snapshot;
            }
            assert!(std::time::Instant::now() < until, "the fake Claude asks a permission");
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn the_sender_reads_a_session_of_a_linked_machine() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let world = crate::app::areas::machines::tests::World::new().await;
                let id = format!("{}_s1", world.linked().await);
                world.app.machines.start().await.unwrap();
                crate::machines::link::tests::until("known", || world.app.machines.session(&id).is_some()).await;
                let devices = Devices::new(&world.app.hub);
                let deps = Deps { inner: Rc::downgrade(&devices.inner) };
                assert!(PushDeps::session(&deps, &id).is_some(), "the phones are told of it");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_permission_goes_to_the_phone_when_its_page_leaves() {
        on_claude_app(|app| async move {
            let session = permission_session(&app).await;
            assert_eq!(session.permissions.len(), 1);
            let web = Rc::new(FakeWeb::default());
            let apple = Rc::new(FakeApple::default());
            let now = Rc::new(std::cell::Cell::new(1_800_000_000_000));
            let clock = now.clone();
            let devices = Devices::with_wires(&app.hub, Rc::new(move || clock.get()), web.clone(), apple.clone());
            let deps = Deps { inner: Rc::downgrade(&devices.inner) };
            assert!(PushDeps::session(&deps, &session.id).is_some(), "the sender reads the live session");
            let phone = held_in_front(&devices, &app, &web, &session).await;

            phone.presence.set(Some(Presence { active: false, input_at: 0 }));
            devices.page_moved(&phone, true, false);
            settle().await;
            assert_eq!(web.0.borrow().len(), 1, "leaving the page releases the held permission");
            devices.shutdown().await;
            app.sessions.shutdown().await;
        })
        .await;
    }

    fn write_apns_config(app: &App) {
        let document = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new()).unwrap();
        let base64 = base64::engine::general_purpose::STANDARD.encode(document.as_ref());
        // a PEM body is cut in lines of 64
        let lines: Vec<_> = base64.as_bytes().chunks(64).map(String::from_utf8_lossy).collect();
        let key = format!("-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n", lines.join("\n"));
        let config = json!({ "keyId": "MADEUP0000", "teamId": "MADEUP0000", "topic": "com.example.made-up", "key": key });
        std::fs::write(app.hub.config().data_dir.join("apns.json"), config.to_string()).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn the_native_app_registers_and_receives_alerts_and_its_glance() {
        on_app(|app| async move {
            let web = Rc::new(FakeWeb::default());
            let apple = Rc::new(FakeApple::default());
            let now = Rc::new(std::cell::Cell::new(1_800_000_000_000));
            let clock = now.clone();
            let devices = Devices::with_wires(&app.hub, Rc::new(move || clock.get()), web.clone(), apple.clone());
            let (id, _) = link_in(&devices, "Pocket", DeviceKind::Mobile);
            let (phone, mut phone_screen) = page(&app, Principal::Device { device_id: id }, false).await;
            let (_master, mut master_screen) = page(&app, Principal::Master, false).await;
            let from = Asker { page: phone, from_device: true };
            write_apns_config(&app);

            let left = devices.handle(ClientMessage::ApnsRegister { token: Secret::from("a".repeat(64)), sandbox: true }, &from).await.unwrap();
            assert!(left.is_none());
            assert_eq!(phone_screen.next().await, json!({ "t": "push", "on": true }));
            assert_eq!(master_screen.next().await["state"]["devices"][0]["notifications"], true);

            devices.push_limit_question(limit_question(), "Limit reached", "Choose an agent");
            settle().await;
            assert_eq!(apple.0.borrow().len(), 1, "the alert goes to the registered token");
            assert!(apple.0.borrow()[0].path.ends_with(&"a".repeat(64)));
            let alert: Value = serde_json::from_str(&apple.0.borrow()[0].body).unwrap();
            assert!(alert["body"]["glance"].is_object(), "the alert carries the widget state");

            let left = devices.handle(ClientMessage::ApnsActivity { token: Some(Secret::from("b".repeat(64))) }, &from).await.unwrap();
            assert!(left.is_none());
            tokio::time::sleep(Duration::from_millis((GLANCE_GATHER_MS + 1) as u64)).await;
            settle().await;
            assert_eq!(apple.0.borrow().len(), 3, "the alert, the Live Activity and the widget");
            assert!(apple.0.borrow().iter().any(|request| request.path.ends_with(&"b".repeat(64))));

            let left = devices.handle(ClientMessage::ApnsUnregister, &from).await.unwrap();
            assert!(left.is_none());
            assert_eq!(phone_screen.next().await, json!({ "t": "push", "on": false }));
            assert_eq!(master_screen.next().await["state"]["devices"][0]["notifications"], false);
            devices.shutdown().await;
        })
        .await;
    }

    #[tokio::test]
    async fn a_service_worker_resubscribes_only_a_valid_service() {
        on_app(|app| async move {
            let (id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (_phone, mut phone_screen) = page(&app, Principal::Device { device_id: id.clone() }, false).await;
            let (_master, mut master_screen) = page(&app, Principal::Master, false).await;
            let web = app.devices.web().unwrap();
            assert!(web.resubscribe(&id, &serde_json::to_value(subscription()).unwrap()));
            assert_eq!(phone_screen.next().await, json!({ "t": "push", "on": true }));
            assert_eq!(master_screen.next().await["state"]["devices"][0]["notifications"], true);

            assert!(!web.resubscribe(&id, &json!({ "endpoint": "https://example.com", "keys": {} })));
            assert!(app.devices.inner.linked.push_on(&id), "a bad replacement leaves the working subscription alone");

            // the push service dropped it and gave no other
            assert!(web.resubscribe(&id, &Value::Null));
            assert!(!app.devices.inner.linked.push_on(&id));
        })
        .await;
    }

    #[tokio::test]
    async fn notification_answers_are_checked_against_the_live_request() {
        on_claude_app(|app| async move {
            let (id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let web = app.devices.web().unwrap();
            let denied = permission_session(&app).await;
            let request = denied.permissions[0].request_id.clone();
            assert!(web.deny(&id, &denied.id, &request, "100.64.0.1"));
            assert!(app.sessions.manager.session(&denied.id).unwrap().snapshot().permissions.is_empty());
            assert_eq!(app.devices.device(&id).unwrap().last_address, "100.64.0.1");

            let allowed = permission_session(&app).await;
            let request = allowed.permissions[0].request_id.clone();
            assert!(web.allow(&id, &allowed.id, &request, "100.64.0.2"));
            assert!(app.sessions.manager.session(&allowed.id).unwrap().snapshot().permissions.is_empty());

            let asked = permission_session(&app).await;
            let live = app.sessions.manager.session(&asked.id).unwrap();
            live.on_elicitation(ElicitationRequest {
                request_id: "r3".to_owned(),
                server: "Bash".to_owned(),
                title: String::new(),
                message: "Choose".to_owned(),
                url: None,
                fields: vec![ElicitationField { name: "answer".to_owned(), label: "Answer".to_owned(), description: String::new(), kind: FieldKind::Text, options: Vec::new() }],
            });
            assert!(!web.deny(&id, &asked.id, "r3", "100.64.0.3"), "a question is not a permission");
            assert!(!web.allow(&id, &asked.id, "r3", "100.64.0.3"));
            assert_eq!(live.snapshot().permissions.len(), 2, "the permission and the question still wait");
            app.sessions.shutdown().await;
        })
        .await;
    }

    /// The computer's own page, as the sender of a message.
    async fn desk(app: &App) -> (Asker, TestScreen) {
        let (master, screen) = page(app, Principal::Master, false).await;
        (Asker { page: master, from_device: false }, screen)
    }

    async fn says(devices: &Devices, from: &Asker, message: ClientMessage) {
        assert!(devices.handle(message, from).await.unwrap().is_none(), "the phones' area answers it");
    }

    fn names(message: &Value) -> Vec<&str> {
        message["state"]["devices"].as_array().unwrap().iter().map(|device| device["name"].as_str().unwrap()).collect()
    }

    #[tokio::test]
    async fn the_computer_renames_a_device() {
        on_app(|app| async move {
            let (id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (from, mut screen) = desk(&app).await;
            says(&app.devices, &from, ClientMessage::DeviceRename { id, name: "Couch".to_owned() }).await;
            assert_eq!(names(&screen.next().await), ["Couch"]);
        })
        .await;
    }

    #[tokio::test]
    async fn revoking_every_device_cuts_them_all() {
        on_app(|app| async move {
            let (one, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (two, _) = link(&app, "Laptop", DeviceKind::Computer);
            let (phone, _phone_screen) = page(&app, Principal::Device { device_id: one }, false).await;
            let (laptop, _laptop_screen) = page(&app, Principal::Device { device_id: two }, true).await;
            let (from, mut screen) = desk(&app).await;
            says(&app.devices, &from, ClientMessage::DeviceRevokeAll).await;
            assert!(!app.hub.connected(&phone) && !app.hub.connected(&laptop));
            assert_eq!(names(&screen.next().await), Vec::<&str>::new());
        })
        .await;
    }

    #[tokio::test]
    async fn a_linked_computer_unlinks_itself_and_a_phone_may_not() {
        on_app(|app| async move {
            let (phone_id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (laptop_id, _) = link(&app, "Laptop", DeviceKind::Computer);
            let (phone, mut phone_screen) = page(&app, Principal::Device { device_id: phone_id }, false).await;
            says(&app.devices, &Asker { page: phone, from_device: true }, ClientMessage::UnlinkMe).await;
            assert_eq!(phone_screen.next().await["text"], crate::i18n::st().devices.forbidden);
            let (laptop, _screen) = page(&app, Principal::Device { device_id: laptop_id.clone() }, true).await;
            says(&app.devices, &Asker { page: laptop.clone(), from_device: true }, ClientMessage::UnlinkMe).await;
            assert!(app.devices.device(&laptop_id).is_none());
            assert!(!app.hub.connected(&laptop));
        })
        .await;
    }

    #[tokio::test]
    async fn an_unlinking_that_cannot_be_saved_cuts_the_device_and_says_why() {
        on_app(|app| async move {
            let (id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (phone, _phone_screen) = page(&app, Principal::Device { device_id: id.clone() }, false).await;
            let file = app.hub.config().data_dir.join("devices.json");
            std::fs::remove_file(&file).unwrap();
            std::fs::create_dir(&file).unwrap();
            let (from, _screen) = desk(&app).await;
            assert!(app.devices.handle(ClientMessage::DeviceRevoke { id }, &from).await.is_err(), "it would be back after a restart");
            assert!(!app.hub.connected(&phone));
        })
        .await;
    }

    fn ready_to_pair(devices: &Devices, app: &App) {
        app.hub.settings.borrow_mut().preferences.phone_access = true;
        *devices.inner.seen.borrow_mut() = TailscaleSeen {
            checked: true,
            installed: true,
            name: Some("box.tail0000.ts.net".to_owned()),
            serve: Some(ServeOutcome { name: "box.tail0000.ts.net".to_owned(), ok: true, error: None }),
            taken: None,
        };
    }

    #[tokio::test]
    async fn a_pairing_under_way_is_cancelled() {
        on_app(|app| async move {
            ready_to_pair(&app.devices, &app);
            let (from, mut screen) = desk(&app).await;
            says(&app.devices, &from, ClientMessage::DeviceOffer { via: DeviceVia::Tailscale, kind: DeviceKind::Mobile }).await;
            assert_eq!(screen.next().await["state"]["pairing"]["kind"], "mobile");
            says(&app.devices, &from, ClientMessage::DeviceOfferCancel).await;
            assert_eq!(screen.next().await["state"]["pairing"], Value::Null);
            assert_eq!(app.devices.pairing_kind(), None);
        })
        .await;
    }

    #[tokio::test]
    async fn a_device_forgotten_after_a_month_leaves_the_computers_list() {
        on_app(|app| async move {
            let now = Rc::new(std::cell::Cell::new(1_800_000_000_000));
            let clock = now.clone();
            let devices = Devices::with_clock(&app.hub, Rc::new(move || clock.get()));
            let (id, _) = link_in(&devices, "Pocket", DeviceKind::Mobile);
            let (phone, _phone_screen) = page(&app, Principal::Device { device_id: id }, false).await;
            let (_from, mut screen) = desk(&app).await;
            now.set(now.get() + 31 * 24 * 3600 * 1000);
            // what the hourly sweep does
            devices.inner.linked.list();
            assert!(!app.hub.connected(&phone));
            assert_eq!(names(&screen.next().await), Vec::<&str>::new());
        })
        .await;
    }

    #[cfg(unix)]
    async fn on_tailscale_app<F: std::future::Future<Output = ()>>(test: impl FnOnce(Rc<App>) -> F) {
        let folder = tempfile::tempdir().unwrap();
        let (_served, cli) = fake_tailscale(folder.path());
        let app = app_with(folder.path(), ("OFFICE_TAILSCALE", cli.to_string_lossy().into_owned()));
        tokio::task::LocalSet::new().run_until(test(app)).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn retry_looks_at_tailscale_again_at_once() {
        on_tailscale_app(|app| async move {
            app.hub.settings.borrow_mut().preferences.phone_access = true;
            let (from, _screen) = desk(&app).await;
            says(&app.devices, &from, ClientMessage::AccessRetry).await;
            assert_eq!(app.devices.inner.access_state(), AccessState::Ready { address: "https://box.tail0000.ts.net".to_owned() });
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn phone_access_turned_on_in_the_settings_is_served_without_waiting_for_the_next_look() {
        on_tailscale_app(|app| async move {
            let (_from, mut screen) = desk(&app).await;
            app.hub.settings.borrow_mut().preferences.phone_access = true;
            app.devices.preferences_changed();
            assert_eq!(screen.next().await["state"]["access"]["tailscale"]["state"], "waiting", "starting, not as before");
            assert_eq!(screen.next().await["state"]["access"]["tailscale"]["state"], "ready");
        })
        .await;
    }

    #[tokio::test]
    async fn a_phone_is_told_its_new_scope_and_starts_over_when_full_access_changes() {
        on_app(|app| async move {
            let (phone_id, _) = link(&app, "Pocket", DeviceKind::Mobile);
            let (laptop_id, _) = link(&app, "Laptop", DeviceKind::Computer);
            let (_phone, mut phone_screen) = page(&app, Principal::Device { device_id: phone_id }, false).await;
            let (laptop, mut laptop_screen) = page(&app, Principal::Device { device_id: laptop_id }, true).await;

            app.hub.settings.borrow_mut().preferences.device_permissions.files = true;
            app.devices.preferences_changed();
            let told = phone_screen.next().await;
            assert_eq!(told["t"], "deviceScope");
            assert!(told["scope"]["messages"].as_array().unwrap().contains(&json!("readFile")));

            app.hub.settings.borrow_mut().preferences.device_permissions.full = true;
            app.devices.preferences_changed();
            // with full access it is told what the computer is told, then its page is closed to start over
            phone_screen.until_closed().await;
            // a linked computer's scope never depends on these: it is told nothing and stays
            app.hub.send(&laptop, OwnMessage::Toast { kind: ToastKind::Info, text: "still here".to_owned(), r#ref: None, back: None });
            assert_eq!(laptop_screen.next().await["text"], "still here");
        })
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_permission_goes_to_the_phone_when_its_connection_drops() {
        on_claude_app(|app| async move {
            let session = permission_session(&app).await;
            let web = Rc::new(FakeWeb::default());
            let devices = Devices::with_wires(&app.hub, Rc::new(crate::base::now_ms), web.clone(), Rc::new(FakeApple::default()));
            let phone = held_in_front(&devices, &app, &web, &session).await;

            app.hub.leave(&phone);
            devices.closed(&phone);
            settle().await;
            assert_eq!(web.0.borrow().len(), 1, "a phone that locks or loses its network gets the notification");
            devices.shutdown().await;
            app.sessions.shutdown().await;
        })
        .await;
    }
}
