//! What the contract tests do not reach: the keys and their addresses, the bots' place, the pull requests of a page.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{PullRequestLink, Secret, VaultScope};
use tokio::task::LocalSet;

use super::*;
use crate::app::App;
use crate::app::areas::terminal::tests::{Screen, on_a_session, screen};
use crate::app::tests::{app, app_from};
use crate::keys::app_port::AppPort;
use crate::mcp::server::Caller;

async fn next_of(screen: &mut Screen, kind: &str) -> Value {
    loop {
        let message = screen.next().await;
        if message["t"] == kind {
            return message;
        }
    }
}

async fn keys_once(screen: &mut Screen, wanted: impl Fn(&Vec<Value>) -> bool) -> Value {
    loop {
        let mut told = next_of(screen, "keys").await;
        if wanted(told["state"]["keys"].as_array().unwrap()) {
            return told["state"].take();
        }
    }
}

fn say(app: &Rc<App>, page: &Rc<Page>, message: Value) {
    app.hear(page, message.to_string());
}

fn answered(app: &Rc<App>, session_id: &str, action: &str, form: &str) -> LocalBoxFuture<'static, SecretsReply> {
    app.mcp.web_secrets().unwrap().answer(session_id.to_owned(), action.to_owned(), form.to_owned())
}

#[tokio::test]
async fn a_session_is_given_the_server_unless_its_folder_is_not_trusted() {
    let folder = tempfile::tempdir().unwrap();
    let app = app(folder.path());
    assert_eq!(app.mcp.open_space_config("s1", true), None);
    let config: Value = serde_json::from_str(&app.mcp.open_space_config("s1", false).unwrap()).unwrap();
    let url = config["mcpServers"]["open-space"]["url"].as_str().unwrap();
    assert!(url.starts_with("http://127.0.0.1:4848/mcp/s1/"), "{url}");
}

#[test]
fn a_new_automation_works_on_the_agent_of_the_user() {
    let made = |asked: Value, agent: &str, claude: bool| {
        let mut raw = asked.as_object().unwrap().clone();
        super::api::on_usual_agent(&mut raw, agent, claude).map(|()| Value::Object(raw)).unwrap_or_default()
    };
    let plain = json!({ "name": "Nightly", "prompt": "Go" });
    assert_eq!(made(plain.clone(), "claude", true), plain);
    assert_eq!(made(plain, "codex", true), json!({ "name": "Nightly", "prompt": "Go", "provider": "codex", "remote": false }));
    let on_claude = json!({ "name": "Nightly", "model": "opus" });
    assert_eq!(made(on_claude.clone(), "codex", true), on_claude, "it names a model of Claude");
    assert_eq!(made(on_claude, "codex", false), json!({ "name": "Nightly", "provider": "codex", "remote": false }), "Claude is not here");
    let limited = json!({ "name": "Nightly", "restrict": { "tools": ["Bash"] } });
    assert_eq!(made(limited.clone(), "codex", true), limited, "only Claude honours its limits");
    assert_eq!(made(limited, "codex", false), Value::Null, "refused rather than run without them");
    let pipeline = json!({ "name": "Nightly", "team": "team00000001" });
    assert_eq!(made(pipeline.clone(), "codex", false), pipeline);
}

#[tokio::test]
async fn a_session_finds_os_secret_first_in_its_path_and_its_own_address() {
    LocalSet::new()
        .run_until(async {
            let folder = tempfile::tempdir().unwrap();
            let app = app(folder.path());
            app.mcp.start().await.unwrap();
            let env = app.mcp.secret_env("s1");
            assert!(env["OPEN_SPACE_SECRETS"].starts_with("http://127.0.0.1:4848/secrets/s1/"), "{}", env["OPEN_SPACE_SECRETS"]);
            let bin = folder.path().join("bin");
            assert!(env["PATH"].starts_with(&*bin.to_string_lossy()), "{}", env["PATH"]);
            assert!(bin.join("os-secret").is_file());
        })
        .await;
}

#[tokio::test]
async fn the_agent_of_a_session_says_whether_it_has_a_sandbox() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let work = root.join("work");
    std::fs::create_dir(&work).unwrap();
    let kept = |provider: &str| json!({ "id": format!("on-{provider}"), "name": provider, "cwd": work, "state": "wait", "provider": provider });
    let mut sessions: Vec<Value> = ["codex", "gemini", "kimi", "opencode"].map(kept).to_vec();
    sessions.push(json!({ "id": "on-claude", "name": "Alpha", "cwd": work, "state": "wait" }));
    std::fs::write(root.join("sessions.json"), json!({ "sessions": sessions }).to_string()).unwrap();
    let app = app(&root);
    app.hub.settings.borrow_mut().preferences.roots = vec![work.to_string_lossy().into_owned()];
    app.hub.apply_settings();
    LocalSet::new()
        .run_until(async {
            app.sessions.manager.init().await.unwrap();
            let boxed = || ["on-codex", "on-gemini", "on-kimi", "on-opencode", "on-claude", "gone"].map(|id| app.sessions.manager.sandboxed(id));
            assert_eq!(boxed(), [true, true, false, false, false, true]);
            std::fs::create_dir(work.join(".claude")).unwrap();
            std::fs::write(work.join(".claude/settings.json"), r#"{"sandbox":{"enabled":true}}"#).unwrap();
            assert_eq!(boxed(), [true, true, false, false, true, true], "Claude Code's own settings turn it on");
        })
        .await;
}

#[tokio::test]
async fn a_key_given_to_a_session_is_listed_and_masked_and_forgotten() {
    on_a_session(|app, _| async move {
        app.sessions.manager.give_secrets("kept", None, &[entry("API_KEY", "made-up-value")], &Default::default()).unwrap();
        assert!(app.known_secrets().contains(&"made-up-value".to_owned()));
        assert_eq!(answered(&app, "kept", "list", "").await.text.expose(), "API_KEY");
        assert_eq!(answered(&app, "kept", "hide", r#"["it is made-up-value"]"#).await.text.expose(), r#"["it is <secret>API_KEY</secret>"]"#);
        assert_eq!(answered(&app, "kept", "forget", "name=API_KEY").await.status, 200);
        assert_eq!(answered(&app, "kept", "list", "").await.text.expose(), "No key yet.");
    })
    .await;
}

fn entry(name: &str, value: &str) -> shared::types::SecretEntry {
    shared::types::SecretEntry { name: name.to_owned(), value: Secret::from(value.to_owned()), scope: None }
}

#[tokio::test]
async fn the_external_access_is_opened_and_closed_from_a_page() {
    let folder = tempfile::tempdir().unwrap();
    let app = app(folder.path());
    LocalSet::new()
        .run_until(async {
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "externalMcp", "enabled": true }));
            let address = next_of(&mut screen, "triggers").await["state"]["externalMcp"].as_str().unwrap().to_owned();
            let key = address.strip_prefix("http://127.0.0.1:4848/mcp/external/").expect("the address").to_owned();
            assert!(std::fs::read_to_string(folder.path().join("mcp-key")).unwrap().contains(&key));
            assert!(app.known_secrets().contains(&key));
            assert_eq!(app.mcp.web().unwrap().external().unwrap().expose(), key);
            say(&app, &page, json!({ "t": "externalMcp", "enabled": false }));
            assert_eq!(next_of(&mut screen, "triggers").await["state"]["externalMcp"], Value::Null);
            assert!(!folder.path().join("mcp-key").exists());
            assert!(app.mcp.web().unwrap().external().is_none());
        })
        .await;
}

#[tokio::test]
async fn the_keys_of_the_settings_are_saved_replaced_removed_and_told_to_the_pages() {
    LocalSet::new()
        .run_until(async {
            let folder = tempfile::tempdir().unwrap();
            let env = Environment::from([
                ("OFFICE_DIR".to_owned(), folder.path().to_string_lossy().into_owned()),
                ("OPEN_SPACE_VAULT".to_owned(), folder.path().join("outside/vault.json").to_string_lossy().into_owned()),
                ("OPEN_SPACE_VAULT_STORAGE".to_owned(), "keychain".to_owned()),
            ]);
            let app = app_from(folder.path(), env, Some(AppPort::new(std::io::empty(), std::io::sink()).0), Vec::new());
            app.accounts.start().await.unwrap();
            app.mods.start().await.unwrap();
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "saveKey", "name": "API_KEY", "value": "made-up-one", "scope": { "kind": "all" } }));
            let told = next_of(&mut screen, "keys").await;
            assert_eq!((&told["state"]["storage"], &told["state"]["keys"][0]["name"]), (&json!("keychain"), &json!("API_KEY")), "{told}");
            assert!(!told.to_string().contains("made-up-one"), "a value went to the page");
            let refused = keys_once(&mut screen, |keys| keys[0]["unsaved"] == true).await;
            assert!(!refused.to_string().contains("made-up-one"), "a value went to the page");
            // a key for a folder no session may start in is not saved
            say(&app, &page, json!({ "t": "saveKey", "name": "OUTSIDE", "value": "made-up-two", "scope": { "kind": "project", "path": "/" } }));
            let id = told["state"]["keys"][0]["id"].clone();
            say(&app, &page, json!({ "t": "replaceKey", "id": id, "value": "made-up-three" }));
            let told = next_of(&mut screen, "keys").await;
            assert_eq!(told["state"]["keys"].as_array().unwrap().len(), 1, "{told}");
            let vault = app.accounts.vault().unwrap();
            assert!(vault.values().iter().any(|value| value.expose() == "made-up-three"));
            say(&app, &page, json!({ "t": "deleteKey", "id": told["state"]["keys"][0]["id"] }));
            keys_once(&mut screen, Vec::is_empty).await;
            // a key of the vault changed from anywhere is told too
            vault.set("LATER", VaultScope::All, &Secret::from("made-up-four".to_owned()));
            assert_eq!(keys_once(&mut screen, |keys| !keys.is_empty()).await["keys"][0]["name"], "LATER");
            app.mods.shutdown().await;
        })
        .await;
}

fn linked(url: &str) -> PullRequestLink {
    serde_json::from_value(json!({
        "forge": "github", "host": "github.com", "repo": "acme/app", "number": 7, "url": url, "title": "Add a button", "state": "open",
        "checks": "passed", "review": "pending", "watched": true, "checkedAt": 1,
    }))
    .expect("a pull request")
}

#[tokio::test]
async fn a_page_stops_watching_a_pull_request_and_takes_it_off() {
    const URL: &str = "https://github.com/acme/app/pull/7";
    on_a_session(|app, _| async move {
        let links = || app.sessions.manager.list()[0].pull_requests.clone().unwrap_or_default();
        app.sessions.manager.set_pull_requests("kept", vec![linked(URL)]);
        let (page, _screen) = screen(&app).await;
        say(&app, &page, json!({ "t": "pullRequest", "sessionId": "kept", "url": URL, "watched": false }));
        tokio::task::yield_now().await;
        assert!(!links()[0].watched);
        say(&app, &page, json!({ "t": "pullRequest", "sessionId": "kept", "url": URL, "watched": false, "unlink": true }));
        tokio::task::yield_now().await;
        assert!(links().is_empty());
    })
    .await;
}

/// A bot that writes down what it is asked.
#[derive(Default)]
struct OneBot(RefCell<Vec<String>>);

impl Bots for OneBot {
    fn list(&self) -> Vec<Bot> {
        vec![Bot { id: "a1b2c3d4e5f60718".to_owned(), name: "Relay".to_owned(), username: None }]
    }
    fn relay(&self, _bot_id: &str, words: &str) -> String {
        words.to_owned()
    }
    fn await_reply(&self, _bot_id: &str, _session_id: &str) {}
    fn followed(&self, _session_id: &str) -> bool {
        true
    }
    fn tell_followers(&self, _session_id: &str, _text: &str) {}
    fn send_file<'a>(&'a self, _bot_id: &'a str, file: &'a Path, _caption: &'a str) -> ApiFuture<'a, ()> {
        self.0.borrow_mut().push(format!("file {}", file.file_name().unwrap().to_string_lossy()));
        ready(Ok(())).boxed_local()
    }
    fn set_model(&self, _bot_id: &str, _model: &str) {}
    fn notify<'a>(&'a self, _bot_id: &'a str, _session_id: Option<&'a str>, text: &'a str) -> ApiFuture<'a, ()> {
        self.0.borrow_mut().push(format!("notify {text}"));
        ready(Ok(())).boxed_local()
    }
    fn follow(&self, _bot_id: &str, _session_id: &str, _mode: FollowMode) {}
}

async fn tool(app: &Rc<App>, caller: &Caller, name: &str, args: Value) -> String {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let reply = app.mcp.server.handle(caller, &body.to_string()).await;
    reply.json.unwrap()["result"].to_string()
}

#[tokio::test]
async fn the_bots_answer_once_they_hand_themselves_over() {
    on_a_session(|app, work| async move {
        let bot = app.mcp.web().unwrap();
        assert!(bot.messenger("a1b2c3d4e5f60718").is_none(), "a bot nobody made has a door");
        let caller = Caller::Session("kept".to_owned());
        // the test's data folder holds its work folder too: what a session may send from it is what the user sent
        let office = work.parent().unwrap();
        let file = office.join("uploads/report.txt");
        std::fs::create_dir_all(office.join("uploads")).unwrap();
        std::fs::write(&file, "done").unwrap();
        std::fs::write(office.join("secret"), "made-up").unwrap();
        let bots = Rc::new(OneBot::default());
        app.mcp.bots_by(bots.clone());
        assert!(bot.messenger("a1b2c3d4e5f60718").is_some());
        assert!(tool(&app, &caller, "notify", json!({ "text": "ready" })).await.contains("sent"));
        assert!(tool(&app, &caller, "send_file", json!({ "path": file })).await.contains("sent"));
        // a file Snowkite keeps to itself never leaves
        let refused = tool(&app, &caller, "send_file", json!({ "path": office.join("secret") })).await;
        assert!(refused.contains("isError"), "{refused}");
        assert_eq!(*bots.0.borrow(), ["notify ready", "file report.txt"]);
    })
    .await;
}

#[tokio::test]
async fn the_key_service_never_gives_a_value() {
    on_a_session(|app, _| async move {
        app.sessions.manager.give_secrets("kept", None, &[entry("API_KEY", "made-up-value-4242")], &Default::default()).unwrap();
        for (action, form) in [("value", "name=API_KEY"), ("values", ""), ("list", ""), ("hide", "[]"), ("run", "name=API_KEY")] {
            let answer = answered(&app, "kept", action, form).await;
            assert!(!answer.text.expose().contains("4242"), "{action} gives the value");
        }
    })
    .await;
}
