//! About and its programs in a window, with real clicks and keys, and what the server is asked.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::{self, t};

use crate::Snowkite;
use crate::theme::sizes;

type View = fn(&Snowkite, &mut Cx<Snowkite>) -> El;

/// A section of the settings, alone in its window.
pub struct Desk {
    pub rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
    section: SettingsSection,
}

pub fn page(app: &Snowkite, body: impl FnOnce() -> Vec<El>) -> El {
    let page = col().key("page").w_full().h_full().scroll(ScrollSpec::default());
    if app.state.desk.ui().settings_open { page.child(col().w_full().padding(24.0).gap(24.0).children(body())) } else { page }
}

impl Desk {
    /// `hello`: what the server says first, on top of the settings.
    pub fn new(view: View, section: SettingsSection, preferences: Value, hello: Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, unheard) = unbounded();
        let size = (1100.0, 1400.0);
        let mut spec = AppSpec::<Snowkite>::without_init("Settings", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        words::follow(Some("en"));
        let mut rt = spec.with_state(Snowkite::new(outbox, unheard, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, sent, up, section };
        desk.hears(with(json!({ "t": "hello", "sessions": [], "roots": ["/Users/me/code"], "preferences": settings(preferences) }), hello));
        desk.opens(true);
        desk
    }

    pub fn opens(&mut self, open: bool) {
        let section = self.section;
        self.act(|app, tx| app.act(tx, |desk| desk.open_settings(open, Some(section), None)));
    }

    /// As the link gives it: the message for the state, then its text for the places.
    pub fn hears(&mut self, value: Value) {
        self.act(|app, tx| news(&value.to_string()).for_each(|one| app.hear(one, tx)));
    }

    pub fn act(&mut self, click: impl FnOnce(&mut Snowkite, &mut rune::Tx)) {
        self.rt.update(click);
        self.frame();
    }

    pub fn frame(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    pub fn shows(&self, key: &str) -> bool {
        self.rt.elements().into_iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    pub fn click(&mut self, key: &str) {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("no {key} in {}", self.rt.accessibility_json())).rect;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    pub fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.frame();
    }

    pub fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    /// Tab until the control named `name` has the keyboard.
    pub fn tabs_to(&mut self, name: &str) {
        for _ in 0..200 {
            self.key(Key::Tab);
            if self.nodes().iter().any(|node| node["name"] == name && node["states"].as_array().is_some_and(|states| states.contains(&json!("focused")))) {
                return;
            }
        }
        panic!("Tab never reaches {name}: {}", self.rt.accessibility_json());
    }

    /// Every node of the accessibility tree.
    pub fn nodes(&self) -> Vec<Value> {
        fn walk(node: &Value, all: &mut Vec<Value>) {
            all.push(node.clone());
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, all));
        }
        let mut all = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), &mut all);
        all
    }

    pub fn names(&self, role: &str) -> Vec<String> {
        self.nodes().iter().filter(|node| node["role"] == role).map(|node| node["name"].as_str().unwrap_or_default().to_owned()).collect()
    }

    pub fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(serde_json::to_string(words).expect("words").trim_matches('"'))
    }

    /// What the server was asked since the last call, of these kinds, once what was changed had time to leave.
    pub fn asked(&mut self, kinds: &[&str]) -> Vec<Value> {
        for _ in 0..8 {
            self.rt.frame(0.1);
        }
        self.frame();
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a sent message"));
        all.filter(|message| kinds.contains(&message["t"].as_str().unwrap_or_default())).collect()
    }

    /// The settings sent, the last ones.
    pub fn saved(&mut self) -> Value {
        self.asked(&["preferences"]).pop().map(|mut message| message["preferences"].take()).unwrap_or_default()
    }

    pub fn goes(&mut self) {
        self.up.store(false, Ordering::Relaxed);
        self.act(|app, tx| app.hear(News::Gone, tx));
    }

    pub fn comes_back(&mut self, preferences: Value) {
        self.up.store(true, Ordering::Relaxed);
        self.hears(json!({ "t": "hello", "sessions": [], "roots": ["/Users/me/code"], "preferences": settings(preferences) }));
    }

    pub fn toasts(&self) -> Vec<&str> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.as_str()).collect()
    }
}

fn with(mut value: Value, more: Value) -> Value {
    value.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
    value
}

pub fn settings(more: Value) -> Value {
    with(json!({ "language": "en", "roots": ["/Users/me/code"], "journalFolder": "/Users/me/notes", "automataFolder": "", "hooksAddress": "" }), more)
}

fn about(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let page = |app: &Snowkite, cx: &mut Cx<Snowkite>| page(app, || vec![super::hero(app, None, cx), super::agents(app, cx), super::tools(app, cx), super::more(app)]);
    crate::frame(page, app, cx)
}

const CHECK: [&str; 1] = ["checkSetup"];
const UPDATES: [&str; 2] = ["updateAgent", "updateClaude"];

/// Claude Code ready, Codex and Gemini too, Kimi signed out, no OpenCode.
fn four() -> Desk {
    let mut desk = Desk::new(
        about,
        SettingsSection::About,
        json!({ "forges": { "github": true } }),
        json!({ "claude": { "found": true, "version": "2.1.0" }, "workerStatus": { "kimi": "signedOut", "codex": "ready", "gemini": "ready" } }),
    );
    desk.hears(json!({ "t": "claudeAccount", "account": { "loggedIn": true } }));
    desk.hears(programs());
    desk
}

fn programs() -> Value {
    let agents = json!({ "codex": { "version": "1.2.0", "updates": true }, "gemini": { "version": "0.9.1", "updates": false }, "kimi": { "version": "3.0.0", "updates": true } });
    json!({ "t": "setup", "git": "2.54.0", "agents": agents })
}

fn update(cli: &str, update: Value) -> Value {
    json!({ "t": "agentUpdate", "cli": cli, "update": update })
}

/// The label of the button that updates `name`.
fn updates(name: &str) -> String {
    format!("{}: {name}", t().settings.prefs.rows.checkup.update)
}

/// The words of each tile, in their order.
fn tiles(desk: &Desk) -> Vec<String> {
    fn words(node: &Value) -> String {
        let own = (node["children"].as_array().is_none_or(Vec::is_empty)).then(|| node["name"].as_str().unwrap_or_default().to_owned());
        own.into_iter().chain(node["children"].as_array().into_iter().flatten().map(words)).filter(|said| !said.is_empty()).collect::<Vec<_>>().join(" ")
    }
    desk.nodes().iter().filter(|node| node["role"] == "list-item").map(words).collect()
}

#[test]
fn each_agent_says_its_version_or_what_it_lacks_the_ready_ones_first() {
    let desk = four();
    let said = tiles(&desk);
    let names: Vec<&str> = ["Claude Code", "Codex", "Gemini CLI", "Kimi Code"].into_iter().filter(|name| said.iter().any(|tile| tile.contains(name))).collect();
    assert!(said[0].starts_with("Claude Code 2.1.0"), "{said:?}");
    assert!(said[1].contains("1.2.0") && said[1].contains(&updates("Codex")), "{said:?} {names:?}");
    // Snowkite does not know its update command
    assert!(said[2].contains("0.9.1") && !said[2].contains(t().settings.prefs.rows.checkup.update), "{said:?}");
    assert!(said[3].contains(t().settings.prefs.rows.checkup.signed_out) && said[3].contains(t().common.accounts.login) && !said[3].contains("3.0.0"), "{said:?}");
    assert!(!desk.shows("program-opencode"), "one that is not there is left out");
    assert!(said[4].contains("2.54.0"), "{said:?}");
}

#[test]
fn claude_code_that_is_missing_stays_with_the_command_that_installs_it() {
    let desk = Desk::new(about, SettingsSection::About, json!({}), json!({ "claude": { "found": false } }));
    let said = tiles(&desk);
    assert!(said[0].contains(t().settings.prefs.rows.checkup.missing) && said[0].contains("npm install -g @anthropic-ai/claude-code"), "{said:?}");
    assert!(desk.shows("program-claude-copy"));
}

#[test]
fn claude_code_is_ready_with_any_of_its_accounts() {
    let mut desk = Desk::new(about, SettingsSection::About, json!({}), json!({ "claude": { "found": true, "version": "2.1.0" } }));
    assert!(desk.shows("program-claude-login"));
    desk.hears(json!({ "t": "accounts", "accounts": [{ "id": "work", "name": "Work", "loggedIn": true }] }));
    assert!(!desk.shows("program-claude-login") && tiles(&desk)[0].contains("2.1.0"));
}

#[test]
fn an_agent_signed_out_leads_to_the_accounts() {
    let mut desk = four();
    desk.click("program-kimi-login");
    assert_eq!(desk.rt.state.state.desk.ui().settings_section, SettingsSection::Accounts);
}

#[test]
fn an_update_is_asked_followed_and_tried_again_from_the_keyboard() {
    let mut desk = four();
    desk.tabs_to(&updates("Codex"));
    desk.key(Key::Enter);
    assert_eq!(desk.asked(&UPDATES), [json!({ "t": "updateAgent", "cli": "codex" })]);
    let words = &t().settings.prefs;
    desk.hears(update("codex", json!({ "state": "checking" })));
    assert!(tiles(&desk)[1].contains(words.rows.checkup.updating) && !desk.shows("program-codex-update"));
    desk.hears(update("codex", json!({ "state": "failed", "text": "no network" })));
    assert!(desk.says(&(words.update.failed)("no network")), "its reason");
    let shown = desk.rt.elements().into_iter().any(|one| one.text.as_deref() == Some(words.update.retry));
    assert!(shown, "Try again");
    desk.tabs_to(&updates("Codex"));
    desk.key(Key::Enter);
    assert_eq!(desk.asked(&UPDATES).len(), 1);
    desk.hears(update("codex", json!({ "state": "updated", "from": "1.2.0", "version": "1.3.0" })));
    let said = &tiles(&desk)[1];
    assert!(said.contains("1.3.0") && said.contains(words.update.updated) && !desk.shows("program-codex-update"), "{said}");
    desk.hears(json!({ "t": "claudeUpdate", "update": { "state": "upToDate", "version": "2.1.0" } }));
    assert!(tiles(&desk)[0].contains(words.update.up_to_date));
}

#[test]
fn every_program_has_the_same_line_installed_or_not() {
    let mut desk = four();
    desk.hears(json!({ "t": "setup", "git": "2.54.0", "agents": {} }));
    desk.hears(json!({ "t": "forges", "forges": [{ "forge": "github", "version": null, "accounts": [] }] }));
    desk.frame();
    let line = |id: &str| desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(&format!("program-{id}"))).expect("a line").rect;
    let [claude, kimi, git, gh] = ["claude", "kimi", "git", "gh"].map(line);
    assert!(desk.shows("program-gh-copy") && !desk.shows("program-git-copy"));
    for other in [kimi, git, gh] {
        assert!((other[2] - claude[2]).abs() < 0.5 && (other[3] - claude[3]).abs() < 0.5, "{claude:?} {other:?}");
    }
}

#[test]
fn all_are_updated_at_once_only_when_two_or_more_wait() {
    let mut desk = four();
    desk.click("programs-update-all");
    // signed out or not, as the page
    let agent = |cli: &str| json!({ "t": "updateAgent", "cli": cli });
    assert_eq!(desk.asked(&UPDATES), [json!({ "t": "updateClaude" }), agent("codex"), agent("kimi")]);
    desk.hears(update("codex", json!({ "state": "checking" })));
    assert!(desk.shows("programs-update-all"), "two are left");
    desk.hears(update("kimi", json!({ "state": "upToDate", "version": "3.0.0" })));
    assert!(!desk.shows("programs-update-all"), "one is left");
    desk.hears(update("codex", json!({ "state": "failed", "text": "no" })));
    assert!(desk.shows("programs-update-all"), "one that failed waits again");
}

#[test]
fn an_update_asked_with_no_server_is_refused_with_a_word() {
    let mut desk = four();
    desk.goes();
    desk.click("program-codex-update");
    assert_eq!(desk.toasts().len(), 1);
    assert!(desk.asked(&UPDATES).is_empty());
}

#[test]
fn the_computer_is_asked_when_about_opens_and_the_button_waits_for_the_answer() {
    let mut desk = Desk::new(about, SettingsSection::About, json!({}), json!({}));
    let words = &t().settings.prefs.rows.checkup;
    assert_eq!(desk.asked(&CHECK).len(), 1);
    assert!(desk.names("button").contains(&words.checking.to_owned()));
    desk.click("programs-check");
    assert!(desk.asked(&CHECK).is_empty(), "already under way");
    desk.hears(programs());
    assert!(desk.names("button").contains(&words.again.to_owned()));
    desk.tabs_to(words.again);
    desk.key(Key::Enter);
    assert_eq!(desk.asked(&CHECK).len(), 1);
    assert!(desk.names("button").contains(&words.checking.to_owned()));
    // the same answer is an answer
    desk.hears(programs());
    assert!(desk.names("button").contains(&words.again.to_owned()));
    // opened again, asked again
    desk.opens(false);
    desk.opens(true);
    assert_eq!(desk.asked(&CHECK).len(), 1);
}

#[test]
fn a_check_the_server_left_without_an_answer_does_not_wait_for_ever() {
    let mut desk = Desk::new(about, SettingsSection::About, json!({}), json!({}));
    let words = &t().settings.prefs.rows.checkup;
    desk.asked(&CHECK);
    desk.goes();
    assert!(desk.names("button").contains(&words.again.to_owned()));
    desk.click("programs-check");
    assert_eq!(desk.toasts().len(), 1);
    assert!(desk.names("button").contains(&words.again.to_owned()));
    desk.comes_back(json!({}));
    assert_eq!(desk.asked(&CHECK).len(), 1, "the server that is back is asked");
    desk.hears(programs());
    assert!(desk.names("button").contains(&words.again.to_owned()));
}

#[test]
fn git_and_gh_give_the_command_that_sets_them_right() {
    let mut desk = Desk::new(about, SettingsSection::About, json!({}), json!({}));
    let words = &t().settings.prefs.rows.checkup;
    let github = |desk: &mut Desk, version: Value, accounts: Value| {
        desk.hears(json!({ "t": "forges", "forges": [{ "forge": "github", "version": version, "accounts": accounts }] }));
    };
    let said = tiles(&desk);
    assert!(said[1].contains(words.checking) && said[2].contains(words.checking), "{said:?}");
    desk.hears(json!({ "t": "setup", "git": null, "agents": {} }));
    github(&mut desk, Value::Null, json!([]));
    let (git, gh) = if cfg!(windows) { ("winget install Git.Git", "winget install --id GitHub.cli") } else { ("xcode-select --install", "brew install gh") };
    let said = tiles(&desk);
    assert!(said[1].contains(git) && said[2].contains(gh), "{said:?}");
    assert!(desk.shows("program-git-copy") && desk.shows("program-gh-copy"));
    github(&mut desk, json!("2.80.0 (2026-01-01)"), json!([]));
    assert!(tiles(&desk)[2].contains(words.off));
    desk.tabs_to(words.turn_on);
    desk.key(Key::Enter);
    assert_eq!(desk.saved(), json!({ "forges": { "github": true } }));
    let said = tiles(&desk);
    assert!(said[2].contains(words.signed_out) && said[2].contains("gh auth login"), "{said:?}");
    github(&mut desk, json!("2.80.0 (2026-01-01)"), json!([{ "host": "github.com", "user": "ada" }]));
    let said = tiles(&desk);
    assert!(said[2].contains("2.80.0") && said[2].contains("ada") && !said[2].contains("2026-01-01"), "{said:?}");
}

#[test]
fn the_top_of_about_says_the_version_and_leads_to_what_is_new() {
    let mut desk = four();
    let package: Value = serde_json::from_str(include_str!("../../../../../../package.json")).expect("the package");
    assert!(desk.says(package["version"].as_str().expect("a version")) && desk.says(t().settings.prefs.rows.version.tagline));
    assert!(desk.shows("about-intro") && desk.names("link").contains(&"GitHub".to_owned()));
    assert!(desk.shows("update-check"), "always there, whatever is known");
    desk.tabs_to(t().settings.prefs.rows.links.title);
    desk.key(Key::Enter);
    let ui = desk.rt.state.state.desk.ui();
    assert!(ui.whats_new_open && ui.settings_open, "over the settings, there again once it is closed");
}

#[test]
fn the_top_of_about_says_where_the_update_is() {
    let mut desk = four();
    let words = &t().settings.prefs.update;
    for (update, said, button) in [
        (json!({ "state": "checking" }), words.looking.to_owned(), "update-check"),
        (json!({ "state": "downloading", "version": "9.1.0", "percent": 64 }), (words.app_downloading)("9.1.0"), "update-progress"),
        (json!({ "state": "ready", "version": "9.1.0" }), (words.ready_line)("9.1.0"), "update-restart"),
        (json!({ "state": "failed", "text": "network down" }), words.unchecked.to_owned(), "update-check"),
        (json!({ "state": "upToDate" }), words.up_to_date.to_owned(), "update-check"),
    ] {
        desk.hears(json!({ "t": "appUpdate", "update": update }));
        assert!(desk.says(&said) && desk.shows(button), "{said}");
    }
}

#[test]
fn a_linked_device_has_neither_the_tools_nor_the_updates() {
    let mut desk = Desk::new(
        about,
        SettingsSection::About,
        json!({}),
        json!({ "claude": { "found": true, "version": "2.1.0" }, "device": { "id": "d", "name": "Phone", "push": null, "scope": { "messages": ["send"], "preferences": [], "full": false } } }),
    );
    desk.hears(json!({ "t": "claudeAccount", "account": { "loggedIn": true } }));
    desk.hears(json!({ "t": "appUpdate", "update": { "state": "upToDate" } }));
    assert!(tiles(&desk).len() == 1 && !desk.shows("program-claude-update") && !desk.shows("update-check") && !desk.shows("programs-check"));
    assert!(desk.asked(&CHECK).is_empty());
}

#[test]
fn an_agent_without_node_has_its_tile_and_why_with_no_command() {
    let mut desk = four();
    desk.hears(json!({ "t": "workerStatus", "workers": { "kimi": "signedOut", "gemini": "ready" }, "needsNode": ["codex"] }));
    let said = tiles(&desk);
    let codex = said.iter().find(|tile| tile.contains("Codex")).expect("its tile");
    assert!(codex.contains(t().onboarding.check.needs_node), "{codex}");
    assert!(desk.says(&(t().common.accounts.agents.needs_node)("Codex")));
    assert!(!desk.shows("program-codex-copy") && !desk.shows("program-codex-update"));
    desk.hears(json!({ "t": "workerStatus", "workers": { "kimi": "signedOut", "gemini": "ready", "codex": "ready" }, "needsNode": [] }));
    assert!(!desk.says(t().onboarding.check.needs_node));
}
