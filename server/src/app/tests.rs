//! Who is told what, and what is refused, with pages that have no network between them and the server.

use std::rc::Rc;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Value, json};
use shared::types::{OwnMessage, ToastKind};
use tokio::io::{DuplexStream, duplex};
use tokio::task::LocalSet;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::App;
use super::hub::{Page, Started};
use crate::base::config::load_config;
use crate::base::environment::Environment;
use crate::keys::app_port::AppPort;
use crate::settings::agents::Agents;
use crate::settings::crew::Crew;
use crate::settings::preferences::Settings;
use crate::web::http::socket;
use crate::web::security::{Principal, create_secret, loopback_policy};

/// An app on an empty folder, with no Claude Code.
pub(crate) fn app(folder: &std::path::Path) -> Rc<App> {
    let env = Environment::from([("OFFICE_DIR".to_owned(), folder.to_string_lossy().into_owned())]);
    app_from(folder, env, None, Vec::new())
}

/// The same with an environment of its own, the desktop app's channel and the server's own folders.
pub(crate) fn app_from(folder: &std::path::Path, env: Environment, app_port: Option<Rc<AppPort>>, own_roots: Vec<std::path::PathBuf>) -> Rc<App> {
    let home = folder.to_string_lossy().into_owned();
    let mut config = load_config(&env, &home, std::path::Path::exists);
    config.own_roots = own_roots;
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
        app_port,
    })
}

/// A page's end of its connection.
pub(crate) struct Screen(WebSocketStream<DuplexStream>);

impl Screen {
    pub(crate) async fn next(&mut self) -> Value {
        let message = tokio::time::timeout(Duration::from_secs(5), self.0.next()).await.expect("a message").expect("connected").unwrap();
        match message {
            Message::Text(text) => serde_json::from_str(&text).unwrap(),
            other => panic!("{other:?}"),
        }
    }
}

pub(crate) async fn page(app: &App, caller: Principal, computer: bool) -> (Rc<Page>, Screen) {
    let (near, far) = duplex(1 << 20);
    let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
    let page = app.hub.join(client, &caller, computer, "127.0.0.1".to_owned());
    (page, Screen(WebSocketStream::from_raw_socket(far, Role::Client, None).await))
}

fn device(id: &str) -> Principal {
    Principal::Device { device_id: id.to_owned() }
}

fn toast(text: &str) -> OwnMessage {
    OwnMessage::Toast { kind: ToastKind::Info, text: text.to_owned(), r#ref: None, back: None }
}

async fn on_an_app<F: Future<Output = ()>>(test: impl FnOnce(Rc<App>) -> F) {
    let folder = tempfile::tempdir().unwrap();
    let app = app(folder.path());
    LocalSet::new().run_until(test(app)).await;
}

#[tokio::test]
async fn a_broadcast_gives_each_caller_what_its_scope_lets() {
    on_an_app(|app| async move {
        let (_, mut master) = page(&app, Principal::Master, false).await;
        let (_, mut computer) = page(&app, device("laptop"), true).await;
        // the code forges are this computer's alone
        app.hub.broadcast(OwnMessage::Forges { forges: Vec::new() });
        app.hub.broadcast(OwnMessage::Forgotten { session_id: "gone".to_owned() });
        assert_eq!(master.next().await["t"], "forges");
        assert_eq!(master.next().await["t"], "forgotten");
        assert_eq!(computer.next().await["t"], "forgotten");
    })
    .await;
}

#[tokio::test]
async fn a_toast_leaves_with_the_keys_it_names_masked_and_is_kept_for_the_logs() {
    on_an_app(|app| async move {
        let (_, mut master) = page(&app, Principal::Master, false).await;
        let secret = app.hub.policy.borrow().secret.expose().to_owned();
        app.hub.broadcast(toast(&format!("the key is {secret}")));
        let said = master.next().await["text"].as_str().unwrap().to_owned();
        assert!(!said.contains(&secret), "{said}");
        let kept = app.hub.logs();
        assert_eq!(kept.len(), 1);
        assert!(!kept[0].text.contains(&secret));
    })
    .await;
}

#[tokio::test]
async fn what_a_device_may_not_do_is_refused_whatever_its_page_shows() {
    on_an_app(|app| async move {
        let (computer, mut screen) = page(&app, device("laptop"), true).await;
        app.hear(&computer, json!({ "t": "clearLogs" }).to_string());
        let answer = screen.next().await;
        assert_eq!((&answer["t"], answer["text"].as_str()), (&json!("toast"), Some(crate::i18n::st().devices.forbidden)));
    })
    .await;
}

#[tokio::test]
async fn a_new_page_is_told_of_the_simulators_and_their_apps_and_their_addresses_answer() {
    on_an_app(|app| async move {
        let (master, mut screen) = page(&app, Principal::Master, false).await;
        app.greet(&master);
        let hello = screen.next().await;
        assert_eq!((&hello["t"], &hello["simulators"], &hello["simulatorApps"], &hello["iosFolders"]), (&json!("hello"), &json!({}), &json!({}), &json!([])));
        assert!(hello["simulatorSupport"].is_string());
        assert!(app.simulator.web().is_some());
    })
    .await;
}

/// going back and the unread mark are answered by the list of sessions
#[tokio::test]
async fn going_back_is_answered() {
    on_an_app(|app| async move {
        let (master, mut screen) = page(&app, Principal::Master, false).await;
        for message in [
            json!({ "t": "fork", "sessionId": "s1", "before": null }),
            json!({ "t": "previewRewind", "sessionId": "s1", "before": 2 }),
            json!({ "t": "rewind", "sessionId": "s1", "before": 2, "files": true }),
            json!({ "t": "undoRewind", "sessionId": "s1" }),
            json!({ "t": "retry", "sessionId": "s1" }),
            json!({ "t": "showVersion", "sessionId": "s1", "version": 0 }),
        ] {
            app.hear(&master, message.to_string());
            let answer = screen.next().await;
            assert_eq!((&answer["t"], answer["text"].as_str()), (&json!("toast"), Some(crate::i18n::st().sessions.not_found)), "{message}");
        }
        let hello = app.hello_of_the_server();
        assert!(hello.capabilities.unwrap_or_default().contains(&"rewind-1".to_owned()));
    })
    .await;
}

#[tokio::test]
async fn the_logs_are_sent_to_a_page_that_asks_then_each_new_line_until_it_stops() {
    on_an_app(|app| async move {
        let (master, mut screen) = page(&app, Principal::Master, false).await;
        app.hear(&master, json!({ "t": "getLogs" }).to_string());
        assert_eq!(screen.next().await, json!({ "t": "logs", "entries": [] }));
        app.hub.log("it broke", Some("here"));
        assert_eq!(screen.next().await["entry"]["text"], "it broke here");
        app.hear(&master, json!({ "t": "stopLogs" }).to_string());
        tokio::task::yield_now().await;
        app.hub.log("again", None);
        app.hub.broadcast(toast("after"));
        assert_eq!(screen.next().await["text"], "after");
    })
    .await;
}

/// a page's text cut in the middle of an emoji is answered like any other
#[tokio::test]
async fn a_message_with_half_an_emoji_is_read() {
    on_an_app(|app| async move {
        let (master, mut screen) = page(&app, Principal::Master, false).await;
        app.hear(&master, r#"{"t":"previewRewind","sessionId":"s1","before":2,"cut":"\ud83d"}"#.to_owned());
        assert_eq!(screen.next().await["text"], crate::i18n::st().sessions.not_found);
    })
    .await;
}

#[tokio::test]
async fn once_the_stop_began_a_message_is_refused_and_not_run() {
    on_an_app(|app| async move {
        let (master, mut screen) = page(&app, Principal::Master, false).await;
        app.hub.stop();
        app.hear(&master, json!({ "t": "getLogs" }).to_string());
        assert_eq!(screen.next().await["text"], crate::i18n::st().server.stopping_retry);
        assert!(!master.reads_log.get());
    })
    .await;
}

#[tokio::test]
async fn what_a_cut_page_had_already_sent_is_not_run() {
    on_an_app(|app| async move {
        let (near, _far) = duplex(1 << 20);
        let (client, _) = socket::open(WebSocketStream::from_raw_socket(socket::Metered::new(near), Role::Server, None).await);
        let (received, incoming) = tokio::sync::mpsc::unbounded_channel();
        let agent = json!({ "id": "own", "name": "Own", "role": "Reviewer", "prompt": "Review.", "model": "", "effort": "", "skills": [] });
        received.send(json!({ "t": "saveAgent", "agent": agent }).to_string()).unwrap();
        app.connect(socket::Connection { client: client.clone(), incoming, caller: Principal::Master, address: "127.0.0.1".to_owned() });
        client.terminate();
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        assert!(app.hub.agents.borrow().get("own").is_none(), "asked by a page that was cut off");
    })
    .await;
}

/// What is filed or pinned from a linked computer stays while it is away: it alone says which of its sessions are gone.
#[tokio::test]
async fn a_start_keeps_the_sections_of_a_linked_computers_sessions() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("machines.json"), r#"{"machines":[{"id":"box00001","name":"Build box","address":"https://made-up-box.invalid.ts.net"}]}"#).unwrap();
    let app = app(folder.path());
    app.hub.settings.borrow_mut().preferences.list_sections = Some(
        serde_json::from_value(json!({
            "sections": [{ "id": "s1", "name": "Work" }],
            "placed": { "box00001_a": "s1", "gone0001_a": "s1", "closed": "s1" },
            "pinned": ["box00001_a", "box00001_only-pinned", "gone0001_a", "closed"],
        }))
        .unwrap(),
    );
    LocalSet::new()
        .run_until(async {
            app.start().await.unwrap();
            app.listening();
            for _ in 0..50 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let kept = serde_json::to_value(&app.hub.settings.borrow().preferences.list_sections).unwrap();
            assert_eq!(kept["placed"], json!({ "box00001_a": "s1" }));
            assert_eq!(kept["pinned"], json!(["box00001_a", "box00001_only-pinned"]));
        })
        .await;
}
