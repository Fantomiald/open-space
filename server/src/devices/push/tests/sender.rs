use std::{
    cell::{Cell, RefCell},
    io,
    rc::Rc,
    time::Duration,
};

use serde_json::json;
use shared::types::{AttentionKind, LimitDirection, LimitQuestion, PushDetail, SessionInfo};

use super::{
    PERMISSION,
    apns::{Apple, config, registration, token},
    local, question, session,
    web::{Service, subscription},
};
use crate::devices::push::{
    apns::{ApnsConfig, ApnsTokens},
    sender::*,
    web::{PageState, VapidKeys, read_or_create_vapid_keys},
};
use crate::i18n::st;

/// The server around the sender: one phone in the browser (`web`) or with the app (`app`), one session.
#[derive(Default)]
struct Deps {
    web: bool,
    app: bool,
    apns: Option<Rc<ApnsConfig>>,
    pages: RefCell<Vec<PageState>>,
    session: RefCell<Option<SessionInfo>>,
    detail: Cell<Option<&'static str>>,
    no_keys: bool,
    dropped: RefCell<Vec<String>>,
    logged: RefCell<Vec<String>>,
}

impl PushDeps for Deps {
    fn keys(&self) -> io::Result<Rc<VapidKeys>> {
        if self.no_keys {
            return Err(io::Error::other("the disk is full"));
        }
        let folder = tempfile::tempdir()?;
        read_or_create_vapid_keys(&folder.path().join("push-vapid.json")).map(Rc::new)
    }
    fn targets(&self) -> Vec<PushTarget> {
        if self.web { vec![PushTarget { device_id: "d1".to_owned(), subscription: subscription() }] } else { Vec::new() }
    }
    fn pages(&self) -> Vec<PageState> {
        self.pages.borrow().clone()
    }
    fn session(&self, id: &str) -> Option<SessionInfo> {
        self.session.borrow().clone().filter(|session| session.id == id)
    }
    fn detail(&self) -> PushDetail {
        PushDetail::from(self.detail.get().unwrap_or("name"))
    }
    fn drop_subscription(&self, device_id: &str, endpoint: &str) {
        self.dropped.borrow_mut().push(format!("{device_id} {endpoint}"));
    }
    fn log(&self, message: &str) {
        self.logged.borrow_mut().push(message.to_owned());
    }
    fn apns_config(&self) -> Option<Rc<ApnsConfig>> {
        self.apns.clone()
    }
    fn apns_targets(&self) -> Vec<ApnsTarget> {
        if self.app { vec![ApnsTarget { device_id: "d1".to_owned(), registration: registration(false) }] } else { Vec::new() }
    }
    fn drop_token(&self, device_id: &str, token: &str) {
        self.dropped.borrow_mut().push(format!("{device_id} {token}"));
    }
}

struct Sender {
    push: PushSender,
    deps: Rc<Deps>,
    web: Rc<Service>,
    apple: Rc<Apple>,
}

fn sender_of(deps: Deps, web: Service, apple: Apple) -> Sender {
    if deps.session.borrow().is_none() {
        *deps.session.borrow_mut() = Some(session(json!({})));
    }
    let (deps, web, apple) = (Rc::new(deps), Rc::new(web), Rc::new(apple));
    let push = PushSender::new(deps.clone(), web.clone(), apple.clone(), Rc::new(ApnsTokens::default()));
    Sender { push, deps, web, apple }
}

/// A browser phone whose push service answers `statuses`, then 201.
fn phones(statuses: &[u16]) -> Sender {
    let mut statuses = statuses.to_vec();
    statuses.push(201);
    let service = Service { statuses: RefCell::new(statuses), ..Service::default() };
    sender_of(Deps { web: true, ..Deps::default() }, service, Apple::answering(200, None))
}

fn native(apns: Option<ApnsConfig>, status: u16) -> Sender {
    sender_of(Deps { app: true, apns: apns.map(Rc::new), detail: Cell::new(Some("full")), ..Deps::default() }, Service::default(), Apple::answering(status, None))
}

impl Sender {
    fn session(&self) -> SessionInfo {
        self.deps.session.borrow().clone().unwrap()
    }
    fn web_calls(&self) -> usize {
        self.web.sent.borrow().len()
    }
    fn apple_calls(&self) -> usize {
        self.apple.sent.borrow().len()
    }
    fn answered_meanwhile(&self) {
        *self.deps.session.borrow_mut() = Some(session(json!({ "state": "wait", "permissions": [] })));
    }
}

/// Moves the clock, and lets what was due run.
async fn pass(time: Duration) {
    tokio::time::sleep(time).await;
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

async fn debounced() {
    pass(PUSH_DEBOUNCE + Duration::from_millis(1)).await;
}

fn page(device_id: Option<&str>, active: bool) -> PageState {
    PageState { device_id: device_id.map(str::to_owned), active, input_at: crate::base::now_ms() }
}

/// makes one notification of a burst of one session’s events, the last one
#[tokio::test(start_paused = true)]
async fn makes_one_notification_of_a_burst() {
    local(async {
        let sender = phones(&[]);
        sender.push.attention(&AttentionKind::Finished, &sender.session());
        pass(Duration::from_millis(1000)).await;
        sender.push.attention(&PERMISSION, &sender.session());
        pass(Duration::from_millis(1000)).await;
        assert_eq!(sender.web_calls(), 0, "the wait starts again");
        debounced().await;
        assert_eq!(sender.web_calls(), 1);
        assert_eq!(sender.web.header(0, "urgency"), "high", "the permission, not the end of the turn");
    })
    .await;
}

/// sends Claude’s limit question once, urgent, opening its first session
#[tokio::test(start_paused = true)]
async fn sends_the_limit_question_once() {
    local(async {
        let sender = phones(&[503]);
        let mut question = LimitQuestion {
            id: "q1".to_owned(),
            account: String::new(),
            direction: LimitDirection::Away,
            resets_at: None,
            sessions: vec!["s1".to_owned(), "s2".to_owned()],
            answer: None,
            agent: None,
        };
        sender.push.limit_question(&question, "Claude a atteint sa limite", "2 sessions arrêtées.");
        pass(Duration::from_secs(60)).await;
        assert_eq!(sender.web_calls(), 1);
        assert_eq!(sender.web.header(0, "urgency"), "high");
        question.sessions.clear();
        sender.push.limit_question(&question, "Claude a atteint sa limite", "Aucune.");
        debounced().await;
        assert_eq!(sender.web_calls(), 1, "about no session");
    })
    .await;
}

/// drops a subscription its push service no longer knows
#[tokio::test(start_paused = true)]
async fn drops_a_subscription_its_push_service_no_longer_knows() {
    local(async {
        let sender = phones(&[410]);
        sender.push.attention(&PERMISSION, &sender.session());
        debounced().await;
        assert_eq!(*sender.deps.dropped.borrow(), [format!("d1 {}", subscription().endpoint.expose())]);
        assert_eq!(*sender.deps.logged.borrow(), ["push: fcm.googleapis.com no longer knows a device's subscription (410), dropped"]);
    })
    .await;
}

/// drops a subscription its push service refuses for another key (403), never for a wrong clock or no given cause
#[tokio::test(start_paused = true)]
async fn drops_a_subscription_made_for_another_key() {
    local(async {
        let dropped_after = async |answer: &str| {
            let sender = phones(&[403, 403, 403, 403]);
            *sender.web.answer.borrow_mut() = answer.to_owned();
            sender.push.attention(&PERMISSION, &sender.session());
            debounced().await;
            sender.deps.dropped.borrow().len()
        };
        for answer in
            [r#"{"reason":"VapidPkHashMismatch"}"#, "the VAPID credentials in the authorization header do not correspond to the credentials used to create the subscriptions."]
        {
            assert_eq!(dropped_after(answer).await, 1, "{answer}");
        }
        for answer in [r#"{"reason":"BadJwtToken"}"#, r#"{"reason":"ExpiredJwtToken"}"#, ""] {
            assert_eq!(dropped_after(answer).await, 0, "{answer}");
        }
    })
    .await;
}

/// sends a permission again while it waits, after a failure
#[tokio::test(start_paused = true)]
async fn sends_a_permission_again_while_it_waits() {
    local(async {
        let sender = phones(&[503, 503]);
        sender.push.attention(&PERMISSION, &sender.session());
        debounced().await;
        assert_eq!(sender.web_calls(), 1);
        assert_eq!(*sender.deps.logged.borrow(), ["push to fcm.googleapis.com failed (503)"]);
        pass(PUSH_RETRY[0]).await;
        assert_eq!(sender.web_calls(), 2);
        sender.answered_meanwhile();
        pass(PUSH_RETRY[1]).await;
        assert_eq!(sender.web_calls(), 2, "answered meanwhile: not sent again");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn gives_up_after_two_more_tries_and_never_tries_an_ended_turn_again() {
    local(async {
        let sender = phones(&[503, 503, 503, 503]);
        sender.push.attention(&PERMISSION, &sender.session());
        pass(Duration::from_secs(600)).await;
        assert_eq!(sender.web_calls(), 3);
        sender.push.attention(&AttentionKind::Finished, &sender.session());
        pass(Duration::from_secs(600)).await;
        assert_eq!(sender.web_calls(), 4);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_retry_never_takes_the_place_of_a_newer_notification() {
    local(async {
        struct Slow(Service);
        impl crate::devices::push::web::PushWire for Slow {
            fn post(&self, request: crate::devices::push::web::WebRequest) -> futures_util::future::LocalBoxFuture<'_, Result<crate::devices::push::web::WebAnswer, String>> {
                let answer = self.0.post(request);
                Box::pin(async {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    answer.await
                })
            }
        }
        let deps = Rc::new(Deps { web: true, session: RefCell::new(Some(session(json!({})))), ..Deps::default() });
        let web = Rc::new(Slow(Service { statuses: RefCell::new(vec![503, 201]), ..Service::default() }));
        let push = PushSender::new(deps.clone(), web.clone(), Rc::new(Apple::default()), Rc::new(ApnsTokens::default()));
        let current = deps.session.borrow().clone().unwrap();
        push.attention(&PERMISSION, &current);
        debounced().await;
        // the turn ends while the first one is still on its way: it must still be said once the first one has failed
        *deps.session.borrow_mut() = Some(session(json!({ "state": "wait", "permissions": [question()] })));
        pass(Duration::from_secs(1)).await;
        push.attention(&AttentionKind::Error, &current);
        pass(Duration::from_secs(60)).await;
        assert_eq!(web.0.sent.borrow().len(), 2);
        assert_eq!(web.0.header(1, "urgency"), "normal", "the newer one");
    })
    .await;
}

/// goes to a phone that had Snowkite in front once that page is gone, if it still waits
#[tokio::test(start_paused = true)]
async fn goes_to_a_phone_once_its_page_is_gone() {
    local(async {
        let sender = phones(&[]);
        *sender.deps.pages.borrow_mut() = vec![page(Some("d1"), true)];
        sender.push.attention(&PERMISSION, &sender.session());
        debounced().await;
        assert_eq!(sender.web_calls(), 0);
        sender.push.page_moved("d1", true, true);
        debounced().await;
        assert_eq!(sender.web_calls(), 0, "still in front");
        *sender.deps.pages.borrow_mut() = vec![page(Some("d1"), false)];
        sender.push.page_moved("d1", true, false);
        debounced().await;
        assert_eq!(sender.web_calls(), 1);
        sender.deps.pages.borrow_mut().clear();
        sender.push.page_moved("d1", false, false);
        sender.push.page_gone("d1");
        debounced().await;
        assert_eq!(sender.web_calls(), 1, "once");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn holds_nothing_back_while_this_computer_is_in_use_nor_once_answered() {
    local(async {
        let sender = phones(&[]);
        *sender.deps.pages.borrow_mut() = vec![page(None, true), page(Some("d1"), true)];
        sender.push.attention(&PERMISSION, &sender.session());
        debounced().await;
        sender.deps.pages.borrow_mut().clear();
        sender.push.page_gone("d1");
        debounced().await;
        assert_eq!(sender.web_calls(), 0, "the user was at this computer");
        *sender.deps.pages.borrow_mut() = vec![page(Some("d1"), true)];
        sender.push.attention(&PERMISSION, &sender.session());
        debounced().await;
        sender.answered_meanwhile();
        sender.deps.pages.borrow_mut().clear();
        sender.push.page_gone("d1");
        debounced().await;
        assert_eq!(sender.web_calls(), 0);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn says_so_when_the_keys_cannot_be_written() {
    local(async {
        let sender = sender_of(Deps { web: true, app: true, apns: Some(Rc::new(config())), no_keys: true, ..Deps::default() }, Service::default(), Apple::answering(200, None));
        sender.push.attention(&PERMISSION, &sender.session());
        debounced().await;
        assert_eq!((sender.web_calls(), sender.apple_calls()), (0, 1), "Apple's phones are told all the same");
        assert_eq!(*sender.deps.logged.borrow(), ["push failed: the disk is full"]);
    })
    .await;
}

/// sends nothing to Apple without the settings, nor to a phone that has the app in front
#[tokio::test(start_paused = true)]
async fn sends_nothing_to_apple_without_the_settings() {
    local(async {
        let without = native(None, 200);
        without.push.attention(&PERMISSION, &without.session());
        debounced().await;
        assert_eq!(without.apple_calls(), 0);
        let in_front = native(Some(config()), 200);
        *in_front.deps.pages.borrow_mut() = vec![page(Some("d1"), true)];
        in_front.push.attention(&PERMISSION, &in_front.session());
        debounced().await;
        assert_eq!(in_front.apple_calls(), 0);
    })
    .await;
}

/// tells the native app nothing of a finished turn
#[tokio::test(start_paused = true)]
async fn tells_the_native_app_nothing_of_a_finished_turn() {
    local(async {
        let sender = native(Some(config()), 200);
        sender.answered_meanwhile();
        sender.push.attention(&AttentionKind::Finished, &sender.session());
        debounced().await;
        assert_eq!(sender.apple_calls(), 0);
    })
    .await;
}

/// sends to the registered phone and drops a token Apple no longer knows
#[tokio::test(start_paused = true)]
async fn sends_to_the_registered_phone_and_drops_a_dead_token() {
    local(async {
        let sender = native(Some(config()), 410);
        sender.push.attention(&PERMISSION, &sender.session());
        debounced().await;
        assert_eq!(sender.apple_calls(), 1);
        assert_eq!(*sender.deps.dropped.borrow(), [format!("d1 {}", token())]);
        assert_eq!(*sender.deps.logged.borrow(), ["push: Apple no longer knows a device's token (410), dropped"]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn tries_apple_again_and_logs_no_token() {
    local(async {
        let sender = native(Some(config()), 500);
        sender.push.attention(&PERMISSION, &sender.session());
        pass(Duration::from_secs(600)).await;
        assert_eq!(sender.apple_calls(), 3);
        assert_eq!(*sender.deps.logged.borrow(), ["push to Apple failed (500)"; 3]);
        assert_eq!(sender.apple.header(0, "authorization"), sender.apple.header(2, "authorization"), "one provider token");
    })
    .await;
}

/// tells the phones a pipeline notice at the detail level of the settings
#[tokio::test(start_paused = true)]
async fn tells_the_phones_a_pipeline_notice() {
    local(async {
        let mut told = Vec::new();
        for detail in ["discreet", "name", "full"] {
            let sender = native(Some(config()), 200);
            sender.deps.detail.set(Some(detail));
            sender.push.notice("Release", "Tester: KO, the logs say why", "s1", &AttentionKind::Error, Some("Tester: KO"));
            debounced().await;
            let alert = sender.apple.body(0)["aps"]["alert"].clone();
            told.push(json!([alert["title"], alert["body"]]));
            sender.push.notice("Release", "x", "not an id", &AttentionKind::Error, None);
            debounced().await;
            assert_eq!(sender.apple_calls(), 1);
        }
        assert_eq!(json!(told), json!([["Snowkite", st().push.discreet], ["Release", "Tester: KO"], ["Release", "Tester: KO, the logs say why"]]));
    })
    .await;
}
