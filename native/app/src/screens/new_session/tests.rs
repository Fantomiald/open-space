use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::time::LocalTime;
use rune::{AppSpec, ClipboardContent, ClipboardImage, Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::help::format::Locale;
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol::{self, Conversation, TimeFormat, Trust};
use snowkite_core::state::desk::NewSessionDraft;
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::words::{self, t};

use super::choice::last_there;
use super::view::{heading, without_link};
use super::{NewSession, Place, Snowkite, tune};
use crate::screens::menus::{TuneChange, Tuned};
use crate::testing::takes_uploads;
use crate::theme::sizes;

const M: &str = "ab12cd34";

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(NewSession::view, app, cx)
}

/// The launcher alone in a window, on news the test gives.
struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

fn session(id: &str, more: Value) -> Value {
    with(json!({ "id": id, "name": id, "state": "wait", "cwd": "/code/app", "createdAt": 1 }), more)
}

fn with(mut value: Value, more: Value) -> Value {
    for (key, one) in more.as_object().expect("fields") {
        value[key] = one.clone();
    }
    value
}

fn hello(more: Value) -> Value {
    let preferences = json!({ "language": "en", "model": "opus", "effort": "high", "permissionMode": "auto", "isolate": "busy" });
    with(json!({ "t": "hello", "sessions": [], "roots": ["/code/app", "/code/site"], "claude": { "found": true }, "preferences": preferences }), more)
}

fn repo(more: Value) -> Value {
    let repo = with(json!({ "root": "/code/app", "sub": "", "branch": "main", "branches": ["main", "next"], "dirty": 0, "merged": 0 }), more);
    json!({ "t": "folderInfo", "cwd": "/code/app", "repo": repo })
}

fn studio(state: &str) -> Value {
    json!([{ "id": M, "name": "Studio", "state": state, "sessions": [] }])
}

impl Desk {
    fn new(greeting: Value) -> Self {
        Self::sized(greeting, (1000.0, 900.0))
    }

    fn sized(greeting: Value, size: (f32, f32)) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Launcher", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, sent, up };
        desk.hears(greeting);
        desk
    }

    fn hears(&mut self, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.frame();
    }

    fn act(&mut self, click: impl FnOnce(&mut Snowkite, &mut rune::Tx)) {
        self.rt.update(click);
        self.frame();
    }

    fn frame(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    /// Long enough for a question that waits for the typing to rest.
    fn rests(&mut self) {
        for _ in 0..4 {
            self.rt.frame(0.1);
        }
        self.frame();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("no {key} in {}", self.rt.accessibility_json())).0;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.frame();
    }

    fn types(&mut self, words: &str) {
        self.click("launcher-field");
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    fn typed(&self) -> &str {
        &self.rt.state.new_session.edit.text
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(&serde_json::to_string(words).expect("words").trim_matches('"').to_owned())
    }

    fn toasts(&self) -> Vec<&str> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.as_str()).collect()
    }

    /// What the server was asked of this type since the last call, without the type.
    fn asked(&self, kind: &str) -> Vec<Value> {
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a sent message"));
        all.filter(|message| message["t"] == kind).collect()
    }

    fn created(&self) -> Value {
        let mut all = self.asked("create");
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }
}

/// What the page sends with the settings of `hello`, and nothing else chosen.
fn plain(more: Value) -> Value {
    with(json!({ "cwd": "/code/app", "model": "opus", "effort": "high", "permissionMode": "auto", "account": "", "provider": "claude" }), more)
}

#[test]
fn enter_starts_a_session_in_the_folder_as_the_page_asks_it() {
    let mut desk = Desk::new(hello(json!({})));
    assert!(desk.says("Build something great."));
    desk.key(Key::Enter);
    desk.types("  Fix the login ");
    desk.key(Key::Enter);
    assert_eq!(desk.created(), json!({ "t": "create", "options": plain(json!({ "text": "Fix the login" })) }));
    assert_eq!(desk.typed(), "");
    // it opens, and what left is not given back
    desk.hears(json!({ "t": "session", "session": session("new", json!({})) }));
    assert_eq!((desk.rt.state.state.opened(), desk.typed()), (Some("new"), ""));
}

#[test]
fn nothing_starts_without_words() {
    let mut desk = Desk::new(hello(json!({})));
    desk.click("launcher-send");
    desk.types("  ");
    desk.key(Key::Enter);
    assert!(desk.asked("create").is_empty());
}

#[test]
fn another_folder_is_chosen_and_its_conversations_asked_once_the_choice_rests() {
    let mut desk = Desk::new(hello(json!({})));
    desk.hears(json!({ "t": "directories", "directories": ["/code/app", "/code/site"] }));
    desk.rests();
    let asked = desk.sent.try_iter().filter(|text| !text.contains("\"seen\"")).collect::<Vec<_>>();
    assert_eq!(
        asked.iter().map(|text| serde_json::from_str(text).unwrap()).collect::<Vec<Value>>(),
        [
            json!({ "t": "tools", "list": true }),
            json!({ "t": "directories" }),
            json!({ "t": "folderInfo", "cwd": "/code/app" }),
            json!({ "t": "conversations", "cwd": "/code/app" })
        ]
    );
    assert!(desk.shows("launcher-hint"));
    desk.click("launcher-folder-trigger");
    for letter in "site".chars() {
        desk.key(Key::Text(letter.to_string()));
    }
    desk.key(Key::Enter);
    desk.rests();
    assert_eq!(desk.asked("conversations"), [json!({ "t": "conversations", "cwd": "/code/site" })]);
    assert!(!desk.shows("launcher-hint"), "the shortcut starts in the default folder");
    desk.types("go");
    desk.key(Key::Enter);
    assert_eq!(desk.created()["options"], plain(json!({ "cwd": "/code/site", "text": "go" })));
}

fn starts(desk: &mut Desk) {
    desk.click("launcher-place-trigger");
    desk.click("launcher-place-start");
}

/// Looks for it in the open menu of starts, and takes the first found.
fn choose(desk: &mut Desk, typed: &str) {
    for letter in typed.chars() {
        desk.key(Key::Text(letter.to_string()));
    }
    desk.key(Key::Enter);
}

#[test]
fn a_branch_of_its_own_is_offered_where_others_work_and_starts_from_the_one_chosen() {
    let working = session("Ada", json!({ "state": "work" }));
    let mut desk = Desk::new(hello(json!({ "sessions": [working] })));
    desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft::default()))));
    assert!(!desk.shows("launcher-place-trigger"));
    desk.hears(repo(json!({ "dirty": 2 })));
    assert!(desk.shows("launcher-place-trigger") && desk.shows("launcher-close"));
    desk.types("Add Apple Pay to checkout");
    desk.click("launcher-place-trigger");
    for words in ["Separate copy", "from main", "On your files", "Your files don’t change", "From main", "Without your 2 uncommitted files"] {
        assert!(desk.says(words), "{words}");
    }
    desk.key(Key::Escape);
    desk.click("launcher-send");
    assert_eq!(desk.created()["options"]["isolate"], json!({}));
    // refused: the same again, from another branch
    desk.hears(json!({ "t": "toast", "kind": "error", "text": "no room" }));
    assert_eq!(desk.typed(), "Add Apple Pay to checkout");
    starts(&mut desk);
    assert_eq!(desk.asked("startPoints"), [json!({ "t": "startPoints", "cwd": "/code/app" })]);
    assert!(desk.says("Reading the remote…"));
    desk.hears(json!({ "t": "startPoints", "cwd": "/code/app", "points": {
        "worktrees": [{ "folder": "/code/pay", "branch": "pay" }], "remote": ["release"], "repo": "acme/app",
        "pulls": [{ "number": 12, "title": "Round the total", "url": "https://github.com/acme/app/pull/12", "author": "lea" }],
        "issues": [{ "number": 7, "title": "Export is slow", "url": "https://github.com/acme/app/issues/7", "author": "sam" }],
    } }));
    for words in ["Existing worktrees", "release", "#12 Round the total", "#7 Export is slow"] {
        assert!(desk.says(words), "{words}");
    }
    choose(&mut desk, "next");
    desk.click("launcher-send");
    assert_eq!(desk.created()["options"]["isolate"], json!({ "base": "next" }));
    for (typed, isolate) in [("pay", json!({ "worktree": "/code/pay" })), ("#12", json!({ "pull": 12 })), ("https://github.com/acme/app/pull/40", json!({ "pull": 40 }))] {
        desk.hears(json!({ "t": "toast", "kind": "error", "text": "no room" }));
        starts(&mut desk);
        choose(&mut desk, typed);
        let said = if typed == "pay" {
            "in pay"
        } else if typed == "#12" {
            "on PR #12"
        } else {
            "on PR #40"
        };
        assert!(desk.says(said), "{typed}");
        desk.click("launcher-send");
        assert_eq!(desk.created()["options"]["isolate"], isolate, "{typed}");
    }
    desk.hears(json!({ "t": "toast", "kind": "error", "text": "no room" }));
    starts(&mut desk);
    choose(&mut desk, "#7");
    desk.click("launcher-send");
    assert_eq!(desk.created()["options"]["ticket"], json!({ "key": "#7", "title": "Export is slow", "url": "https://github.com/acme/app/issues/7" }));
    desk.hears(json!({ "t": "toast", "kind": "error", "text": "no room" }));
    desk.click("launcher-place-trigger");
    desk.click("launcher-place-here");
    assert!(!desk.shows("launcher-place-start"));
    desk.key(Key::Escape);
    desk.click("launcher-send");
    assert_eq!(desk.created()["options"].get("isolate"), None);
}

#[test]
fn a_machine_offline_says_why_nothing_can_start_there() {
    let mut desk = Desk::new(hello(json!({ "machines": studio("online") })));
    desk.act(|app, tx| super::choose_machine(app, M, tx));
    desk.hears(json!({ "t": "machines", "machines": studio("offline") }));
    let why = "Studio is offline: a session cannot start there for now.";
    assert!(desk.says(why), "{}", desk.rt.accessibility_json());
    assert!(!desk.shows("launcher-resume"));
    desk.types("go");
    desk.key(Key::Enter);
    assert!(desk.asked("create").is_empty());
    assert_eq!((desk.toasts(), desk.typed()), (vec![why], "go"));
}

/// A machine that spoke, with settings of its own.
fn on_studio() -> Desk {
    let mut desk = Desk::new(hello(json!({ "machines": studio("online") })));
    let theirs = json!({ "roots": ["/srv/app"], "preferences": { "model": "sonnet", "permissionMode": "plan" }, "claude": { "found": true } });
    desk.hears(json!({ "t": "machine", "id": M, "sessions": [], "hello": theirs }));
    desk.click("launcher-machine-trigger");
    desk.click(&format!("launcher-machine-{M}"));
    desk
}

#[test]
fn a_session_on_a_machine_takes_its_folder_and_its_settings_and_the_words_stay_until_it_shows() {
    let mut desk = on_studio();
    desk.rests();
    assert_eq!(desk.asked("folderInfo"), [json!({ "t": "folderInfo", "cwd": "/srv/app", "machine": M })]);
    desk.types("go");
    desk.key(Key::Enter);
    let created = desk.created();
    let reference = created["options"]["ref"].clone();
    let options = json!({ "cwd": "/srv/app", "model": "sonnet", "permissionMode": "plan", "text": "go", "provider": "claude", "ref": reference });
    assert_eq!(created, json!({ "t": "create", "options": options, "machine": M }));
    assert!(desk.typed() == "go" && desk.says("Starting on Studio… What you typed stays here until the session shows."));
    // not twice
    desk.key(Key::Enter);
    assert!(desk.asked("create").is_empty());
    let theirs = session(&format!("{M}_s"), json!({ "machine": M, "ref": reference }));
    desk.hears(json!({ "t": "session", "session": theirs }));
    assert_eq!(desk.typed(), "");
    assert_eq!(desk.rt.state.state.store.drafts().read(LAUNCHER_DRAFT), "");
}

#[test]
fn what_is_typed_after_a_start_on_a_machine_is_kept() {
    let mut desk = on_studio();
    desk.types("go");
    desk.key(Key::Enter);
    let reference = desk.created()["options"]["ref"].clone();
    desk.types(" on");
    let typed = desk.typed().to_owned();
    desk.hears(json!({ "t": "session", "session": session(&format!("{M}_s"), json!({ "machine": M, "ref": reference })) }));
    assert_eq!(desk.typed(), typed);
}

fn old() -> Value {
    let one = |at: usize| json!({ "id": format!("c{at}"), "title": format!("Talk {at}"), "updatedAt": 1000 });
    let named = json!({ "id": "named", "title": "Ada · Checkout", "name": "Ada", "updatedAt": 1000, "tags": ["pay"], "archived": true });
    let conversations: Vec<Value> = std::iter::once(named).chain((0..8).map(one)).collect();
    json!({ "t": "conversations", "cwd": "/code/app", "conversations": conversations })
}

#[test]
fn an_old_conversation_is_taken_up_without_a_word() {
    let mut desk = Desk::new(hello(json!({})));
    assert!(desk.says("Looking for conversations in /code/app…"));
    desk.hears(old());
    assert!(desk.shows("launcher-resume-c4") && !desk.shows("launcher-resume-c5"), "six at first");
    desk.click("launcher-resume-more");
    assert!(desk.shows("launcher-resume-c7"));
    desk.click("launcher-resume-named");
    assert_eq!(desk.rt.presented_focus_key(), Some("launcher-field"));
    desk.key(Key::Enter);
    let mut options = plain(json!({ "resumeId": "named" }));
    options.as_object_mut().unwrap().remove("provider");
    assert_eq!(desk.created()["options"], options);
}

#[test]
fn words_are_looked_for_in_the_conversations() {
    let mut desk = Desk::new(hello(json!({})));
    desk.hears(old());
    desk.rests();
    desk.asked("");
    desk.click("launcher-resume-c0");
    desk.click("launcher-find");
    for letter in "pay".chars() {
        desk.key(Key::Text(letter.to_string()));
    }
    // the one picked may not be among those found
    assert!(desk.rt.state.new_session.chosen.resume.is_none());
    assert!(desk.says("Searching the conversations in /code/app…"));
    desk.rests();
    assert_eq!(desk.asked("conversations"), [json!({ "t": "conversations", "cwd": "/code/app", "query": "pay" })]);
    desk.hears(json!({ "t": "conversations", "cwd": "/code/app", "query": "pay", "conversations": [] }));
    assert!(desk.says("No conversation in /code/app contains “pay”."));
}

#[test]
fn a_folder_that_needs_trust_asks_first_and_a_no_gives_the_words_back() {
    let mut desk = Desk::new(hello(json!({})));
    desk.types("go");
    desk.key(Key::Enter);
    desk.created();
    desk.hears(json!({ "t": "trustNeeded", "cwd": "/code/app", "code": { "hooks": ["a"] } }));
    assert!(desk.rt.state.state.desk.ui().trust.is_some());
    let answer = |app: &mut Snowkite, tx: &mut rune::Tx, choice| {
        let effects = app.state.answer_trust(choice);
        app.apply(effects, tx);
    };
    desk.act(|app, tx| answer(app, tx, Some(Trust::Folder)));
    assert_eq!(desk.created()["options"], plain(json!({ "text": "go", "trust": "folder" })));
    assert_eq!(desk.typed(), "");
    desk.hears(json!({ "t": "trustNeeded", "cwd": "/code/app", "code": {} }));
    desk.act(|app, tx| answer(app, tx, None));
    assert_eq!(desk.typed(), "go");
}

#[test]
fn a_start_refused_gives_back_all_that_was_typed_and_chosen() {
    let mut desk = Desk::new(hello(json!({})));
    desk.hears(old());
    desk.click("launcher-resume-c1");
    desk.types("go on");
    desk.key(Key::Enter);
    desk.created();
    desk.types("next");
    desk.hears(json!({ "t": "toast", "kind": "error", "text": "This folder is not allowed." }));
    assert_eq!(desk.typed(), "go on\n\nnext");
    assert_eq!(desk.rt.state.new_session.chosen.resume.as_deref(), Some("c1"));
    assert_eq!(desk.rt.state.state.store.drafts().read(LAUNCHER_DRAFT), "go on\n\nnext");
}

#[test]
fn a_server_cut_after_a_start_gives_the_words_back_and_says_it_may_have_started() {
    let mut desk = Desk::new(hello(json!({})));
    desk.types("go");
    desk.key(Key::Enter);
    desk.act(|app, tx| app.hear(News::Gone, tx));
    assert_eq!(desk.typed(), "go");
    let words = &t().composer.launcher;
    assert_eq!(desk.toasts(), [(words.may_not_have_started)(words.this_computer)]);
}

#[test]
fn nothing_leaves_and_nothing_is_lost_while_the_server_is_not_there() {
    let mut desk = Desk::new(hello(json!({})));
    desk.types("go");
    desk.up.store(false, Ordering::Relaxed);
    desk.act(|app, tx| app.hear(News::Gone, tx));
    desk.asked("");
    desk.key(Key::Enter);
    assert!(desk.asked("create").is_empty());
    assert_eq!((desk.typed(), desk.toasts()), ("go", vec![t().common.notices.not_connected]));
    // back: nothing starts by itself, and the folder is asked about again
    desk.up.store(true, Ordering::Relaxed);
    desk.hears(hello(json!({})));
    desk.rests();
    let asked: Vec<Value> = desk.sent.try_iter().map(|text| serde_json::from_str(&text).unwrap()).collect();
    let kinds: Vec<&str> = asked.iter().map(|message| message["t"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"folderInfo") && kinds.contains(&"conversations") && !kinds.contains(&"create"), "{kinds:?}");
    assert_eq!(desk.typed(), "go");
}

#[test]
fn an_agent_is_asked_with_its_own_model_and_options() {
    let signed = json!({ "codex": "ready", "gemini": "signedOut", "kimi": "ready" });
    let mut desk = Desk::new(hello(json!({ "workerStatus": signed })));
    desk.hears(old());
    desk.click("launcher-resume-c1");
    desk.act(|app, _| tune(app, Tuned::Provider("kimi".into())));
    assert!(desk.says("cannot resume a conversation"), "the list gives way to why");
    desk.act(|app, _| tune(app, Tuned::Provider("codex".into())));
    assert!(!desk.says("cannot resume a conversation"), "Codex has its own");
    desk.act(|app, _| {
        let change = TuneChange { model: Some("gpt".into()), effort: Some("low".into()), options: Some([("speed".into(), "fast".into())].into()), ..Default::default() };
        tune(app, Tuned::Change(change));
    });
    desk.types("go");
    desk.key(Key::Enter);
    let mut options = plain(json!({ "text": "go", "provider": "codex", "providerModel": "gpt", "providerOptions": { "speed": "fast" } }));
    options.as_object_mut().unwrap().remove("effort");
    assert_eq!(desk.created()["options"], options);
}

#[test]
fn what_is_chosen_in_the_settings_leaves_with_the_session() {
    let mut desk = Desk::new(hello(json!({})));
    desk.act(|app, _| {
        let change =
            TuneChange { model: Some("haiku".into()), effort: Some("".into()), ultracode: Some(true), fast_mode: Some(true), permission_mode: Some("plan".into()), options: None };
        tune(app, Tuned::Change(change));
        tune(app, Tuned::Account("work".into()));
    });
    desk.types("go");
    desk.key(Key::Enter);
    let mut options = plain(json!({ "text": "go", "model": "haiku", "ultracode": true, "fastMode": true, "permissionMode": "plan", "account": "work" }));
    options.as_object_mut().unwrap().remove("effort");
    assert_eq!(desk.created()["options"], options);
}

#[test]
fn a_pipeline_is_launched_in_its_own_folder_and_an_agent_brings_its_model() {
    let team = json!({ "id": "p", "name": "Release", "cwd": "/code/site", "members": [] });
    let mut desk = Desk::new(hello(json!({})));
    assert!(!desk.shows("launcher-who-trigger"));
    desk.hears(json!({ "t": "teams", "state": { "teams": [team], "runs": [] } }));
    desk.hears(json!({ "t": "agents", "agents": [{ "id": "a", "name": "Lin", "role": "Reviewer", "model": "haiku" }] }));
    desk.click("launcher-who-trigger");
    desk.click("launcher-who-list-option-agent-a");
    desk.types("go");
    desk.key(Key::Enter);
    assert_eq!(desk.created()["options"], plain(json!({ "text": "go", "agent": "a", "model": "haiku" })));
    desk.hears(json!({ "t": "toast", "kind": "error", "text": "no" }));
    desk.click("launcher-who-trigger");
    desk.click("launcher-who-list-option-pipeline-p");
    assert!(!desk.shows("launcher-tune-trigger") && !desk.shows("launcher-resume"));
    desk.click("launcher-send");
    let launched = desk.asked("launchTeam");
    assert_eq!((launched.len(), &launched[0]["task"]), (1, &json!("go")));
    assert_eq!(desk.typed(), "");
}

#[test]
fn the_draft_comes_back_and_a_request_brings_its_folder_and_its_command() {
    let mut desk = Desk::new(hello(json!({ "sessions": [session("a", json!({}))] })));
    desk.act(|app, tx| {
        let effects = app.state.write_draft(LAUNCHER_DRAFT, "half typed");
        app.apply(effects, tx);
        app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft::default())));
    });
    assert_eq!((desk.typed(), desk.rt.presented_focus_key()), ("half typed", Some("launcher-field")));
    // Escape leaves the launcher, and what is typed
    desk.key(Key::Escape);
    assert!(!desk.rt.state.state.desk.ui().launcher_open);
    let draft = NewSessionDraft { command: Some("/review ".into()), resume_in: Some("/code/site".into()), ..Default::default() };
    desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(draft))));
    assert_eq!(desk.typed(), "/review ");
    desk.rests();
    assert_eq!(desk.asked("conversations").last().unwrap()["cwd"], "/code/site");
}

#[test]
fn a_command_and_a_mention_go_in_the_words() {
    let mut desk = Desk::new(hello(json!({})));
    desk.types("look");
    desk.click("launcher-add-trigger");
    desk.click("launcher-add-mention");
    assert_eq!(desk.typed(), "look @");
    desk.click("launcher-add-trigger");
    desk.click("launcher-add-command");
    assert_eq!(desk.typed(), "/look @");
}

#[test]
fn branches_to_clean_are_told_from_three_on() {
    let mut desk = Desk::new(hello(json!({})));
    desk.hears(repo(json!({ "merged": 2 })));
    assert!(!desk.shows("launcher-tidy"));
    desk.hears(repo(json!({ "merged": 3 })));
    desk.click("launcher-tidy");
    assert_eq!(desk.rt.state.state.desk.ui().branches_for, Some(("/code/app".into(), None)));
}

#[test]
fn a_section_is_told_and_left() {
    let mut greeting = hello(json!({}));
    greeting["preferences"]["listSections"] = json!({ "sections": [{ "id": "s", "name": "Later" }], "placed": {} });
    let mut desk = Desk::new(greeting);
    desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft { section: Some("s".into()), ..Default::default() }))));
    assert!(desk.says("In the Later section, File it nowhere"));
    desk.click("launcher-section");
    assert!(!desk.shows("launcher-section") && desk.rt.state.state.desk.ui().new_session_section.is_none());
}

#[test]
fn a_narrow_launcher_has_its_folder_in_the_box_and_stays_inside() {
    let mut desk = Desk::sized(hello(json!({})), (420.0, 700.0));
    desk.hears(repo(json!({})));
    desk.hears(old());
    assert!(!desk.shows("launcher-where") && desk.shows("launcher-folder-trigger"));
    for key in ["launcher-box", "launcher-send", "launcher-tune-trigger", "launcher-resume-c0", "launcher-find-box"] {
        let [x, _, w, _] = desk.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
        assert!(x >= 0.0 && x + w <= 420.0, "{key} is from {x} to {}", x + w);
    }
}

#[test]
fn a_conversation_loses_the_name_of_its_session() {
    let titled = |name: &str, title: &str| heading(&Conversation { name: Some(name.into()), title: title.into(), ..Default::default() }).to_owned();
    assert_eq!(titled("Ada", "Ada · Checkout"), "Checkout");
    assert_eq!(titled("Ada", "Adaptive layout"), "Adaptive layout");
    assert_eq!(titled("", " · x"), " · x");
}

#[test]
fn a_conversation_that_starts_with_a_link_is_told_by_its_words_then_its_site() {
    assert_eq!(without_link("https://www.example.com/p/a1?b=c what is this"), ("what is this", Some("example.com")));
    assert_eq!(without_link("https://example.com/p/a1"), ("example.com", None));
    assert_eq!(without_link("see https://example.com"), ("see https://example.com", None));
}

#[test]
fn a_machine_was_last_there_at_a_time_and_a_day() {
    // 22 December 2026, 14:32
    let (at, day) = (1_797_949_920_000, 86_400_000);
    let told = |later, locale, format| last_there(LocalTime::at_offset(at, 0), LocalTime::at_offset(at + later, 0), locale, &format);
    assert_eq!(told(0, Locale::Fr, TimeFormat::Auto), "14:32");
    assert_eq!(told(0, Locale::En, TimeFormat::Auto), "02:32 PM");
    assert_eq!(told(0, Locale::En, TimeFormat::H24), "14:32");
    assert_eq!(told(day, Locale::Fr, TimeFormat::H12), "22/12 02:32 PM");
    assert_eq!(told(day, Locale::En, TimeFormat::H24), "12/22 14:32");
}

/// A picture of a few points, as a file of a folder of its own.
fn shot(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("snowkite-launcher-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("shot.png");
    std::fs::write(&file, ClipboardImage::from_rgba(2, 2, &[255; 16]).unwrap().png()).unwrap();
    file
}

impl Desk {
    /// The thumbnails waiting, once `count` of them are ready: a picture is read on a thread of its own.
    fn pictures(&mut self, count: usize) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            self.frame();
            let there = self.rt.elements().iter().filter(|one| !one.exiting && one.key.as_deref().is_some_and(|key| key.starts_with("file-off-"))).count();
            if there == count {
                return;
            }
            assert!(std::time::Instant::now() < end, "{there} pictures, not {count}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The lines of the list over the field.
    fn offered(&self) -> Vec<String> {
        fn walk(node: &Value, lines: &mut Vec<String>) {
            if node["role"] == "list-box-option" && node["name"].as_str().is_some_and(|name| name.starts_with(['@', '/'])) {
                lines.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, lines));
        }
        let mut lines = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), &mut lines);
        lines
    }

    fn drop_on_field(&mut self, file: &std::path::Path) {
        let field = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("launcher-field")).expect("the field").path;
        let at = self.rt.find(&field);
        self.rt.drop_files(vec![file.to_owned()], at);
        self.frame();
    }
}

#[test]
fn a_picture_alone_starts_a_session_and_stays_when_it_cannot_leave() {
    let file = shot("alone");
    let mut desk = Desk::new(hello(json!({})));
    desk.drop_on_field(&file);
    desk.pictures(1);
    desk.up.store(false, Ordering::SeqCst);
    desk.act(|app, tx| app.hear(News::Gone, tx));
    desk.click("launcher-send");
    desk.pictures(1);
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(hello(json!({})));
    desk.sent.try_iter().count();
    desk.click("launcher-send");
    let create = desk.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).find(|value| value["t"] == "create").expect("a session asked");
    assert_eq!(create["options"]["images"].as_array().map(Vec::len), Some(1), "{create}");
    desk.pictures(0);
    // the start is refused: what left with it is there again
    desk.hears(json!({ "t": "toast", "kind": "error", "text": "refused" }));
    desk.pictures(1);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn a_picture_is_pasted_in_the_launcher_and_its_plus_attaches_files() {
    let mut desk = Desk::new(hello(json!({})));
    desk.click("launcher-field");
    desk.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_rgba(2, 2, &[255; 16]).unwrap()));
    desk.pictures(1);
    desk.click("launcher-add-trigger");
    desk.click("launcher-add-files");
    assert!(desk.rt.file_dialog_multiple());
}

#[test]
fn what_is_attached_for_a_machine_goes_once_its_session_shows() {
    let file = shot("machine");
    let mut desk = Desk::new(hello(json!({ "machines": studio("online") })));
    desk.hears(json!({ "t": "machine", "id": M, "sessions": [], "hello": { "roots": ["/srv/app"], "claude": { "found": true }, "preferences": { "language": "en", "permissionMode": "auto" } } }));
    desk.act(|app, tx| super::choose_machine(app, M, tx));
    desk.drop_on_field(&file);
    desk.pictures(1);
    desk.sent.try_iter().count();
    desk.click("launcher-send");
    let create = desk.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).find(|value| value["t"] == "create").expect("a session asked");
    assert_eq!((create["machine"].as_str(), create["options"]["images"].as_array().map(Vec::len)), (Some(M), Some(1)), "{create}");
    desk.pictures(1);
    let reference = create["options"]["ref"].clone();
    let theirs = session(&format!("{M}_s9"), json!({ "machine": M, "ref": reference }));
    desk.hears(json!({ "t": "session", "session": theirs }));
    desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(None)));
    desk.pictures(0);
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn the_launchers_field_offers_sessions_commands_and_paths() {
    let mut desk = Desk::new(hello(json!({ "sessions": [session("a", json!({ "title": "Export" }))], "commands": [{ "name": "review" }] })));
    desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(None)));
    desk.types("@Exp");
    assert_eq!(desk.offered().len(), 1, "{:?}", desk.offered());
    desk.key(Key::Enter);
    assert_eq!(desk.rt.state.new_session.edit.text, "@Export ");
    desk.types("/rev");
    assert_eq!(desk.offered().len(), 1, "{:?}", desk.offered());
    desk.key(Key::Enter);
    assert_eq!(desk.rt.state.new_session.edit.text, "@Export /review ");
    desk.types("@ma");
    desk.sent.try_iter().count();
    desk.rests();
    let asked = desk.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).unwrap()).find(|value| value["t"] == "findPaths").expect("paths asked");
    assert_eq!((asked["cwd"].as_str(), asked["query"].as_str()), (Some("/code/app"), Some("ma")), "{asked}");
}

#[test]
fn a_file_on_its_way_when_the_computer_changes_goes_to_the_new_one_too() {
    let notes = shot("moved").with_file_name("notes.txt");
    std::fs::write(&notes, "made up").unwrap();
    let (link, uploads, answers) = takes_uploads("200 OK");
    let mut desk = Desk::new(hello(json!({ "machines": studio("online") })));
    desk.hears(json!({ "t": "machine", "id": M, "sessions": [], "hello": { "roots": ["/srv/app"], "claude": { "found": true } } }));
    desk.rt.state.link = Some(link);
    desk.drop_on_field(&notes);
    let (here, _) = uploads.recv_timeout(std::time::Duration::from_secs(10)).expect("sent to this computer");
    desk.act(|app, tx| super::choose_machine(app, M, tx));
    answers.store(true, Ordering::SeqCst);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let there = loop {
        desk.frame();
        if let Ok((there, _)) = uploads.try_recv() {
            break there;
        }
        assert!(std::time::Instant::now() < end, "never sent to the machine");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(there.contains(M) && !here.contains(M), "{here} then {there}");
    std::fs::remove_dir_all(notes.parent().unwrap()).unwrap();
}

fn quote(desk: &mut Desk, words: &'static str) {
    desk.act(move |app, tx| {
        let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.quote(LAUNCHER_DRAFT, words, Some("Ana"), effects));
        app.apply(effects, tx);
    });
}

#[test]
fn a_quote_goes_after_the_words_and_is_a_message_alone() {
    let mut desk = Desk::new(hello(json!({})));
    quote(&mut desk, "it breaks here");
    assert!(desk.says(t().session.message.unquote));
    desk.types("fix this");
    desk.click("launcher-send");
    let created = desk.created()["options"]["text"].as_str().expect("words").to_owned();
    assert!(created.starts_with("fix this\n\n") && created.ends_with("> it breaks here"), "{created}");
    assert!(!desk.says(t().session.message.unquote), "it left");
    // the start is refused: nothing of it is lost
    desk.hears(json!({ "t": "toast", "kind": "error", "text": "refused" }));
    assert_eq!(desk.typed(), created);

    let mut desk = Desk::new(hello(json!({})));
    quote(&mut desk, "alone");
    desk.click("launcher-send");
    assert!(desk.created()["options"]["text"].as_str().expect("words").ends_with("> alone"));
}

#[test]
fn a_request_for_the_machine_already_picked_keeps_what_was_chosen_there() {
    let mut desk = Desk::new(hello(json!({ "machines": studio("online") })));
    desk.hears(json!({ "t": "machine", "id": M, "sessions": [], "hello": { "roots": ["/srv/app"], "claude": { "found": true }, "preferences": { "language": "en", "permissionMode": "auto" } } }));
    let ask = |desk: &mut Desk, machine: Option<&str>, folder: Option<&str>| {
        let draft = NewSessionDraft { machine: machine.map(str::to_owned), folder: folder.map(str::to_owned), ..Default::default() };
        desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(draft))));
    };
    ask(&mut desk, Some(M), None);
    assert_eq!(super::computer(&desk.rt.state).as_deref(), Some(M), "a machine alone is a request too");
    let tuned = || Tuned::Change(TuneChange { model: Some("haiku".into()), ..TuneChange::default() });
    desk.act(|app, _| {
        tune(app, tuned());
        app.new_session.chosen.resume = Some("c0".into());
    });
    ask(&mut desk, Some(M), None);
    let chosen = &desk.rt.state.new_session.chosen;
    assert_eq!((chosen.settings.model.as_str(), chosen.resume.as_deref()), ("haiku", Some("c0")));
    ask(&mut desk, Some(M), Some("/srv/other"));
    let chosen = &desk.rt.state.new_session.chosen;
    assert_eq!((chosen.settings.model.as_str(), chosen.folder.1.as_str()), ("haiku", "/srv/other"));
    // a request without one leaves the computer picked
    ask(&mut desk, None, None);
    assert_eq!(super::computer(&desk.rt.state).as_deref(), Some(M));
    ask(&mut desk, None, Some("/code/site"));
    assert_eq!(super::computer(&desk.rt.state), None, "a folder of this computer");
}

#[test]
fn the_launcher_offers_the_tools_of_what_it_would_start_on() {
    let mut desk = Desk::new(hello(json!({ "machines": studio("online"), "sessions": [session("a", json!({}))] })));
    desk.hears(json!({ "t": "machine", "id": M, "sessions": [], "hello": { "roots": ["/srv/app"], "claude": { "found": true } } }));
    let server = json!({ "name": "linear", "kind": "remote", "tool": "linear", "accounts": { "": { "status": "connected" } } });
    desk.hears(json!({ "t": "tools", "state": { "servers": [server], "connected": [] } }));
    desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(None)));
    desk.types("@lin");
    assert_eq!(desk.offered().len(), 1, "{:?}", desk.offered());
    desk.key(Key::Enter);
    assert_eq!(desk.typed(), "@Linear ");
    assert!(desk.shows(&format!("mark-logo-{LAUNCHER_DRAFT}-0")));
    // it does not know those of another computer
    desk.act(|app, tx| super::choose_machine(app, M, tx));
    assert!(!desk.shows(&format!("mark-logo-{LAUNCHER_DRAFT}-0")));
}

#[test]
fn the_list_never_covers_what_is_typed() {
    let sessions: Vec<Value> = (0..8).map(|at| session(&format!("s{at}"), json!({}))).collect();
    for height in [520.0, 640.0, 760.0, 1100.0] {
        let mut desk = Desk::sized(hello(json!({ "sessions": sessions })), (900.0, height));
        desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(None)));
        desk.types("@");
        assert_eq!(desk.offered().len(), 8);
        let [_, top, _, tall] = desk.rt.presented(&format!("offers-{LAUNCHER_DRAFT}")).expect("the list").0;
        let [_, y, _, h] = desk.rt.presented("launcher-field").expect("the field").0;
        assert!(tall > 40.0 && top >= 0.0 && top + tall <= height, "{height}: from {top}, {tall} tall");
        assert!(top + tall <= y || top >= y + h, "{height}: the list is from {top} to {}, the field from {y} to {}", top + tall, y + h);
    }
}

#[test]
fn where_it_works_is_chosen_from_the_keyboard() {
    for width in [1000.0, 560.0] {
        let mut desk = Desk::sized(hello(json!({})), (width, 900.0));
        desk.hears(repo(json!({ "branch": "feature/checkout-with-saved-cards-and-addresses-for-returning-customers", "dirty": 3 })));
        desk.click("launcher-place-trigger");
        let at = |desk: &Desk| desk.rt.presented_focus_key().map(str::to_owned);
        assert_eq!(at(&desk).as_deref(), Some("launcher-place-here"));
        assert!(!desk.shows("launcher-place-start"));
        desk.key(Key::Down);
        desk.key(Key::Enter);
        desk.key(Key::Down);
        assert_eq!(at(&desk).as_deref(), Some("launcher-place-start"), "{width}");
        desk.key(Key::Right);
        assert_eq!(desk.asked("startPoints").len(), 1);
        desk.key(Key::Escape);
        assert_eq!(at(&desk).as_deref(), Some("launcher-place-start"));
        desk.key(Key::Escape);
        assert_eq!(at(&desk).as_deref(), Some("launcher-place-trigger"));
        assert!(!desk.shows("launcher-place-panel"));
        let [x, _, wide, _] = desk.rt.presented("launcher-place-trigger").expect("the button").0;
        assert!(x + wide <= width, "{width}");
    }
}

#[test]
fn enter_starts_a_session_or_breaks_the_line_as_the_settings_say() {
    let mut greeting = hello(json!({}));
    greeting["preferences"]["sendKey"] = json!("mod");
    for mods in [Mods::CMD, Mods { ctrl: true, ..Mods::NONE }] {
        let mut desk = Desk::new(greeting.clone());
        desk.types("one");
        desk.key(Key::Enter);
        desk.key(Key::Text("2".into()));
        assert!(desk.asked("create").is_empty());
        assert_eq!(desk.typed(), "one\n2");
        desk.rt.key(KeyEvent { key: Key::Enter, mods });
        desk.frame();
        assert_eq!(desk.created()["options"]["text"], "one\n2", "{mods:?}");
    }
}

#[test]
fn a_narrow_launcher_keeps_its_choices_to_their_icons_as_the_page() {
    let agents = json!({ "t": "agents", "agents": [{ "id": "a", "name": "Scout", "role": "Reviewer", "model": "haiku" }] });
    let widths = |size: f32| {
        let mut desk = Desk::sized(hello(json!({})), (size, 900.0));
        desk.hears(agents.clone());
        desk.frame();
        let width = |key: &str| desk.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0[2];
        [width("launcher-who-trigger"), width("launcher-folder-trigger"), width("launcher-tune-trigger"), width("launcher-find-box")]
    };
    let (wide, narrow) = (widths(1000.0), widths(520.0));
    assert_eq!((narrow[0], narrow[3]), (28.0, 28.0), "the person and the search are their icons: {narrow:?}");
    assert!(narrow[1] < wide[1], "the folder has no chevron: {narrow:?} {wide:?}");
    assert!(narrow[2] < wide[2] - 30.0, "the model alone, without the permissions: {narrow:?} {wide:?}");
    // a press opens the search, which then takes its words
    let mut desk = Desk::sized(hello(json!({})), (520.0, 900.0));
    desk.click("launcher-find-box");
    assert!(desk.rt.presented("launcher-find-box").expect("the search").0[2] > 200.0);
}

/// The first run: the folders are chosen after the launcher asked what there is in them.
#[test]
fn folders_allowed_later_are_asked_for_again() {
    let mut desk = Desk::new(hello(json!({ "roots": [] })));
    desk.rests();
    desk.asked("directories");
    desk.hears(json!({ "t": "preferences", "preferences": { "language": "en", "permissionMode": "auto" }, "roots": ["/code/app"] }));
    desk.rests();
    assert_eq!(desk.asked("directories"), [json!({ "t": "directories" })]);
}

#[test]
fn a_request_for_a_ticket_starts_a_session_that_keeps_it_unless_it_is_taken_off() {
    let ticket = || snowkite_core::protocol::Ticket { key: "PROJ-3".into(), title: "Round".into(), url: "https://a.b/PROJ-3".into() };
    let ask = |desk: &mut Desk| {
        let draft = NewSessionDraft { command: Some("Fix it".into()), ticket: Some(ticket()), ..Default::default() };
        desk.act(|app, tx| app.act(tx, |desk| desk.open_new_session(Some(draft))));
    };
    let mut desk = Desk::new(hello(json!({})));
    ask(&mut desk);
    assert!(desk.shows("launcher-ticket"));
    desk.key(Key::Enter);
    assert_eq!(desk.asked("create").last().unwrap()["options"]["ticket"]["key"], "PROJ-3");
    let mut desk = Desk::new(hello(json!({})));
    ask(&mut desk);
    desk.click("launcher-ticket");
    assert!(!desk.shows("launcher-ticket"));
    desk.key(Key::Enter);
    assert!(desk.asked("create").last().unwrap()["options"].get("ticket").is_none());
}

#[test]
fn a_conversation_of_another_folder_is_taken_up_in_its_own() {
    let mut desk = Desk::new(hello(json!({})));
    desk.hears(old());
    desk.rests();
    desk.asked("");
    desk.click("launcher-resume-where-all");
    desk.rests();
    assert_eq!(desk.asked("conversations"), [json!({ "t": "conversations", "cwd": "/code/app", "everywhere": true })]);
    let there = json!({ "id": "far", "title": "Talk far", "updatedAt": 1000, "cwd": "/code/site" });
    desk.hears(json!({ "t": "conversations", "cwd": "/code/app", "everywhere": true, "conversations": [there] }));
    desk.click("launcher-resume-far");
    desk.key(Key::Enter);
    let options = desk.created()["options"].clone();
    assert_eq!((&options["cwd"], &options["resumeId"]), (&json!("/code/site"), &json!("far")));
}

/// These sessions side by side in the whole window, the first on the left, and the keyboard in the thread of `a`.
fn beside(ids: &[&str]) -> Desk {
    words::follow(Some("en"));
    let (outbox, up, sent) = Outbox::kept();
    let (_, news) = unbounded();
    let mut rt = crate::app(Snowkite::new(outbox, news, None, None)).headless_runtime((1720.0, 900.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    rt.window_focus(true);
    let mut desk = Desk { rt, sent, up };
    desk.hears(hello(json!({ "sessions": ids.iter().map(|id| session(id, json!({}))).collect::<Vec<_>>() })));
    for id in ids.iter().rev() {
        desk.act(|app, tx| app.show_beside(id, tx));
    }
    desk.rests();
    desk.click("s-a/feed");
    assert_eq!(desk.rt.state.state.opened(), Some("a"));
    desk
}

/// N, then these words and Enter: the server is asked, and has not answered yet.
fn asked_by_keys(desk: &mut Desk) {
    desk.key(Key::Text("n".into()));
    desk.rests();
    assert!(desk.shows("launcher"));
    for letter in "go".chars() {
        desk.key(Key::Text(letter.to_string()));
    }
    desk.key(Key::Enter);
    desk.created();
}

#[test]
fn a_session_started_from_the_keyboard_has_it_once_it_opens() {
    for ids in [&["a"][..], &["a", "b"]] {
        let mut desk = beside(ids);
        asked_by_keys(&mut desk);
        desk.hears(json!({ "t": "session", "session": session("new", json!({ "lastSeq": 3 })) }));
        desk.rests();
        assert!(!desk.shows("launcher") && desk.shows("s-new"), "{ids:?}");
        assert_eq!(desk.rt.state.state.opened(), Some("new"), "{ids:?}");
        assert!(desk.asked("seen").iter().any(|seen| seen["sessionId"] == "new"), "{ids:?}: it is seen");
        // out of the field, a shortcut is about it
        desk.act(|_, tx| tx.blur());
        desk.key(Key::Text("t".into()));
        assert_eq!(desk.rt.state.shortcuts.tag.as_deref(), Some("new"), "{ids:?}");
    }
}

#[test]
fn escape_in_the_launcher_gives_the_keyboard_back() {
    let mut desk = beside(&["a", "b"]);
    desk.key(Key::Text("n".into()));
    desk.rests();
    assert!(desk.shows("launcher"));
    desk.key(Key::Escape);
    desk.rests();
    assert!(!desk.shows("launcher"));
    assert_eq!(desk.rt.state.state.opened(), Some("a"));
}

#[test]
fn a_session_that_opens_late_leaves_the_keyboard_where_the_user_went() {
    let mut desk = beside(&["a"]);
    asked_by_keys(&mut desk);
    desk.click("s-a/composer/scroll/message");
    desk.hears(json!({ "t": "session", "session": session("new", json!({})) }));
    desk.key(Key::Text("x".into()));
    assert_eq!(desk.rt.state.message_box.text("a"), "x");
    assert_eq!(desk.rt.state.message_box.text("new"), "");
}

#[test]
fn a_session_started_on_a_machine_from_the_keyboard_has_it_once_it_opens() {
    let mut desk = beside(&["a"]);
    desk.hears(json!({ "t": "machines", "machines": studio("online") }));
    desk.hears(json!({ "t": "machine", "id": M, "sessions": [], "hello": { "roots": ["/srv/app"], "claude": { "found": true } } }));
    desk.act(|app, tx| super::choose_machine(app, M, tx));
    desk.click("s-a/feed");
    desk.key(Key::Text("n".into()));
    desk.rests();
    for letter in "go".chars() {
        desk.key(Key::Text(letter.to_string()));
    }
    desk.key(Key::Enter);
    let reference = desk.created()["options"]["ref"].clone();
    let id = format!("{M}_new");
    desk.hears(json!({ "t": "session", "session": session(&id, json!({ "machine": M, "ref": reference })) }));
    desk.rests();
    assert!(!desk.shows("launcher"));
    assert_eq!(desk.rt.state.state.opened(), Some(id.as_str()));
}

#[test]
fn a_word_longer_than_the_line_wraps_and_the_field_grows_to_its_most() {
    let pasted = |words: &str| {
        let mut desk = Desk::new(hello(json!({})));
        desk.click("launcher-field");
        desk.rt.paste(words);
        desk.frame();
        desk
    };
    let shown = |desk: &Desk, key: &str| desk.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
    let height = |words: &str| shown(&pasted(words), "launcher-box")[3];
    // twelve lines of 24, in a window tall enough to give them
    let lines = pasted(&"x\n".repeat(40));
    assert_eq!(shown(&lines, "scroll")[3], 12.0 * 24.0);
    let most = shown(&lines, "launcher-box")[3];
    let word = "x".repeat(2000);
    assert_eq!(height(&word), most);
    // the field has scrolled to its end, where the caret is: the last line is in what shows
    let desk = pasted(&word);
    let [words, seen] = ["launcher-field", "scroll"].map(|key| shown(&desk, key));
    assert!(words[3] > seen[3], "{words:?} in {seen:?}");
    assert!((words[1] + words[3] - seen[1] - seen[3]).abs() < 1.0, "{words:?} in {seen:?}");
}
