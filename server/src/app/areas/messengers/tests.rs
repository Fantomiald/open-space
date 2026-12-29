//! The bots plugged into a server, with a stand-in Telegram: nothing leaves the computer.

use std::{path::PathBuf, rc::Rc};

use serde_json::{Value, json};
use shared::types::{ClientMessage, MemberStep, MessengerInput, SessionInfo, SessionOptions};

use super::super::Area;
use crate::app::App;
use crate::app::areas::devices::tests::fake_claude;
use crate::app::hub::Page;
use crate::app::tests::app_from;
use crate::base::environment::Environment;
use crate::claude::process::ClaudeBinary;
use crate::messengers::bots::talk::fake::{Fake, TOKEN, button, buttoned, local, until};

const BOT: &str = "a1b2c3d4e5f60718";

/// A server with one linked bot that follows everything, a project folder `proj`, and contract/fake-claude.ts.
struct Server {
    app: Rc<App>,
    fake: Rc<Fake>,
    office: PathBuf,
    project: PathBuf,
}

async fn started(office: PathBuf, claude: &str) -> Server {
    let project = office.join("work").join("proj");
    std::fs::create_dir_all(&project).unwrap();
    let bot = json!([{ "id": BOT, "kind": "telegram", "name": "Phone", "token": TOKEN, "chatId": 42, "username": "office_bot", "allSessions": true, "model": "" }]);
    std::fs::write(office.join("messengers.json"), bot.to_string()).unwrap();
    // the stand-in of Claude Code is a Node script: it is found through the PATH
    let mut env = Environment::from([("OFFICE_DIR".to_owned(), office.to_string_lossy().into_owned()), ("PATH".to_owned(), std::env::var("PATH").unwrap())]);
    // Node does not start on Windows without it
    env.extend(std::env::var("SystemRoot").map(|root| ("SystemRoot".to_owned(), root)));
    let app = app_from(&office, env, None, Vec::new());
    app.hub.settings.borrow_mut().preferences.roots = vec![office.join("work").to_string_lossy().into_owned()];
    app.hub.apply_settings();
    app.hub.set_claude(ClaudeBinary { path: claude.to_owned(), version: "2.1.337".to_owned() });
    let fake = Rc::new(Fake::default());
    app.messengers.over(fake.clone());
    Area::start(&app.sessions).await.unwrap();
    app.automation.start().await.unwrap();
    app.automation.loaded().await;
    app.messengers.start().await.unwrap();
    Server { app, fake, office, project }
}

async fn on_a_server<F: Future<Output = ()>>(test: impl FnOnce(Server) -> F) {
    let folder = tempfile::tempdir().unwrap();
    let office = std::fs::canonicalize(folder.path()).unwrap();
    local(async move {
        let server = started(office.clone(), &fake_claude(folder.path())).await;
        let app = server.app.clone();
        test(server).await;
        app.messengers.shutdown().await;
        app.automation.shutdown().await;
        app.sessions.shutdown().await;
    })
    .await;
}

impl Server {
    async fn session(&self, name: &str, text: &str) -> SessionInfo {
        let options: SessionOptions = serde_json::from_value(json!({ "cwd": self.project, "name": name, "text": text })).unwrap();
        self.app.sessions.manager.create(options, Default::default()).await.unwrap()
    }

    /// The message with buttons that holds `words`, once there.
    async fn asked(&self, words: &str) -> (i64, Value) {
        let find = || buttoned(&self.fake).into_iter().find(|call| call.body["text"].as_str().is_some_and(|text| text.contains(words)));
        until(|| find().is_some()).await;
        let call = find().unwrap();
        (call.id, call.body.clone())
    }

    /// Presses the button of the first row, at `column`, under the message that holds `words`.
    async fn press(&self, words: &str, column: usize) {
        let (id, _) = self.asked(words).await;
        let call = buttoned(&self.fake).into_iter().find(|call| call.id == id).unwrap();
        self.fake.press(&button(&call, 0, column), id);
    }

    fn said_by(&self, session_id: &str) -> String {
        self.app.sessions.manager.last_said(session_id)
    }

    async fn page_says(&self, message: Value) {
        let message: ClientMessage = serde_json::from_value(message).unwrap();
        let from = super::super::Asker { page: self.page().await, from_device: false };
        assert!(self.app.messengers.handle(message, &from).await.unwrap().is_none(), "left unanswered");
    }

    async fn page(&self) -> Rc<Page> {
        crate::app::tests::page(&self.app, crate::web::security::Principal::Master, false).await.0
    }
}

#[tokio::test]
async fn a_permission_is_allowed_from_a_button() {
    on_a_server(|server| async move {
        let session = server.session("Alpha", "ask permission").await;
        server.press("echo hello", 0).await;
        until(|| server.said_by(&session.id).contains("allowed: echo hello")).await;
    })
    .await;
}

#[tokio::test]
async fn a_session_is_started_from_the_chat() {
    on_a_server(|server| async move {
        server.fake.message("/new proj tidy the notes", json!({}));
        let started = || server.app.sessions.manager.list().into_iter().next();
        until(|| started().is_some_and(|session| server.said_by(&session.id).contains("you said: tidy the notes"))).await;
        let session = started().unwrap();
        assert_eq!(std::path::Path::new(&session.cwd), server.project);
    })
    .await;
}

#[tokio::test]
async fn a_pipeline_is_given_its_go_from_a_button() {
    on_a_server(|server| async move {
        let teams = server.app.automation.teams();
        let member = json!({ "id": "dev", "name": "Dev", "job": "Code", "command": "", "prompt": "Tidy.", "model": "", "effort": "", "after": [], "wait": { "kind": "you" } });
        let team = teams.save(None, &json!({ "name": "Build", "cwd": server.project, "lead": { "name": "Paula" }, "members": [member] })).await.unwrap();
        teams.launch(&team.id, "Tidy the notes", None, &[], false, None).await.unwrap();
        let step = || teams.state().runs[0].members.iter().find(|each| each.member_id == "dev").unwrap().step.clone();
        server.asked("Dev").await;
        assert_eq!(step(), MemberStep::Ready);
        server.press("Dev", 0).await;
        until(|| step() != MemberStep::Ready).await;
    })
    .await;
}

/// Claude's usage limit asks once for the sessions it stopped: the chat shows the question, and a button answers it.
#[tokio::test]
async fn a_usage_limit_is_told_and_answered_from_the_chat() {
    let folder = tempfile::tempdir().unwrap();
    let office = std::fs::canonicalize(folder.path()).unwrap();
    // Claude is back: go on on it, or stay with the agent that took over
    let took_over = json!({ "id": "moved-1", "name": "Iris", "cwd": office.join("work").join("proj"), "state": "wait", "model": "", "turns": 1, "resumable": true,
        "provider": "codex", "limitOrigin": { "agent": "claude" } });
    let question = json!({ "id": "limit-1", "account": "", "direction": "back", "sessions": ["moved-1"] });
    std::fs::write(office.join("sessions.json"), json!({ "version": 1, "sessions": [took_over], "limitQuestions": [question] }).to_string()).unwrap();
    local(async move {
        let server = started(office.clone(), &fake_claude(folder.path())).await;
        server.app.sessions.manager.init().await.unwrap();
        let manager = server.app.sessions.manager.clone();
        let question = manager.open_limit_questions().pop().expect("the saved question");
        // the second button: stay
        let (id, _) = server.asked(&manager.limit_words(&question).title).await;
        let call = buttoned(&server.fake).into_iter().find(|call| call.id == id).unwrap();
        server.fake.press(&button(&call, 1, 0), id);
        until(|| manager.open_limit_questions().is_empty()).await;
        server.app.messengers.shutdown().await;
        server.app.sessions.shutdown().await;
    })
    .await;
}

#[tokio::test]
async fn what_the_user_is_told_reaches_the_chat() {
    on_a_server(|server| async move {
        server.app.hub.tell_user("Chore", "Chore was changed", "");
        until(|| server.fake.said("Chore was changed")).await;
    })
    .await;
}

#[tokio::test]
async fn the_page_adds_and_removes_a_bot_and_the_pages_hear_of_it() {
    on_a_server(|server| async move {
        let (_, mut screen) = crate::app::tests::page(&server.app, crate::web::security::Principal::Master, false).await;
        let mut bots = async || loop {
            let message = screen.next().await;
            if message["t"] == "triggers" {
                return message["state"]["messengers"].clone();
            }
        };
        let token = "999999:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let input = MessengerInput {
            kind: None,
            name: "Second".to_owned(),
            token: Some(token.to_owned().into()),
            app_token: None,
            all_sessions: false,
            mark_relayed: None,
            model: String::new(),
        };
        server.page_says(json!({ "t": "saveMessenger", "messenger": serde_json::to_value(&input).unwrap() })).await;
        let added = bots().await;
        assert_eq!((added[0]["name"].as_str(), added[1]["name"].as_str()), (Some("Phone"), Some("Second")));
        assert!(!added.to_string().contains(token) && !added.to_string().contains(TOKEN), "a token is never sent to a page");
        assert!(server.app.known_secrets().iter().any(|secret| secret == token), "a token is masked wherever it shows");
        server.page_says(json!({ "t": "deleteMessenger", "id": added[1]["id"] })).await;
        let left = loop {
            let left = bots().await;
            if left.as_array().is_some_and(|left| left.len() == 1) {
                break left;
            }
        };
        assert_eq!(left[0]["id"], BOT);
        assert!(!std::fs::read_to_string(server.office.join("messengers.json")).unwrap().contains(token));
    })
    .await;
}

#[tokio::test]
async fn the_tools_reach_the_bots_once_they_run() {
    on_a_server(|server| async move {
        let tools = server.app.mcp.web().unwrap();
        assert!(tools.messenger(BOT).is_some());
        assert!(tools.messenger("ffffffffffffffff").is_none());
    })
    .await;
}

/// The bot's agent is the user's Claude Code: reached at the bot's own door, and kept from the server's own files.
#[cfg(unix)]
#[tokio::test]
async fn plain_words_go_to_an_agent_at_the_bots_own_door() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let office = std::fs::canonicalize(folder.path()).unwrap();
    let script = office.join("claude");
    let asked = office.join("asked");
    // the server also starts Claude Code for its list of models, at any time: only what is given a bot's door is written
    let body = format!("case \"$*\" in *'/mcp/messenger/'*) printf '%s\\n' \"$@\" > '{}' ;; esac\necho '{{\"result\":\"on it\"}}'\n", asked.display());
    std::fs::write(&script, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
    local(async move {
        let server = started(office.clone(), &script.to_string_lossy()).await;
        server.fake.message("what is going on?", json!({}));
        until(|| server.fake.said("on it")).await;
        let asked = std::fs::read_to_string(&asked).expect("the agent was given a bot's door");
        let key = crate::web::security::messenger_mcp_key(&server.app.hub.policy.borrow().secret, BOT);
        assert!(asked.contains(&format!("/mcp/messenger/{BOT}/{}", key.expose())), "{asked}");
        assert!(asked.contains("messengers.json"), "{asked}");
        server.app.messengers.shutdown().await;
    })
    .await;
}
