//! The page with real clicks and keys, what it asks of the server, and what it says of each answer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::clipboard::{self, MemoryClipboard};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::AddonsPage;
use snowkite_core::words::{self, t};

use crate::{Snowkite, app};

const LINK: &str = "https://auth.example.com/authorize?state=made-up-state";

struct Desk {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
    clipboard: MemoryClipboard,
}

fn account(id: &str, name: &str) -> Value {
    json!({ "id": id, "name": name, "loggedIn": true, "claude": { "loggedIn": true } })
}

fn connection(id: &str, label: &str, status: &str) -> Value {
    json!({ "id": id, "label": label, "status": status })
}

fn with(mut value: Value, key: &str, extra: Value) -> Value {
    value[key] = extra;
    value
}

impl Desk {
    /// The page just opened, with one account and an agent, and no tool.
    fn new() -> Self {
        Self::wide(1440.0, &json!({}))
    }

    fn wide(width: f32, preferences: &Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let mut rt = app(Snowkite::new(outbox, inbox, None, None)).headless_runtime((width, 1400.0), Env { system_dark: true, scale: 1.0 });
        let clipboard = clipboard::memory();
        rt.use_clipboard(&clipboard);
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, up, sent, clipboard };
        desk.hello(preferences);
        desk.hears(&json!({ "t": "accounts", "accounts": [account("", "")] }));
        desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Tools))));
        desk.frame();
        desk
    }

    fn hello(&mut self, preferences: &Value) {
        let mut all = json!({ "language": "en", "reduceMotion": true, "codexWorker": true });
        all.as_object_mut().unwrap().extend(preferences.as_object().unwrap().clone());
        self.hears(&json!({
            "t": "hello", "sessions": [], "preferences": all, "roots": ["/w"], "onboarded": true,
            "claude": { "found": true, "version": "2" }, "workerStatus": { "codex": "ready" }
        }));
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.frame();
    }

    fn tools(&mut self, state: &Value) {
        self.hears(&json!({ "t": "tools", "state": state }));
    }

    /// The tools the app is signed in to: `atlassian` with these connections.
    fn jira(&mut self, connections: &[Value]) {
        self.tools(&json!({ "servers": [], "working": [], "connected": [{ "name": "atlassian", "tool": "atlassian", "connections": connections }] }));
    }

    fn server(&mut self, server: &Value) {
        self.tools(&json!({ "servers": [server], "connected": [], "working": [] }));
    }

    fn gone(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.frame();
    }

    fn frame(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting).unwrap_or_else(|| panic!("{key} is not drawn")).rect
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.rect(key);
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.frame();
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.frame();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.rt.update(|_, tx| tx.focus(key, true));
        self.frame();
    }

    fn focused(&self) -> String {
        self.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key).unwrap_or_default()
    }

    /// Everything asked of the server since the last time.
    fn said(&self) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str(&text).expect("a message")).collect()
    }

    /// The same without what the other places ask for.
    fn asked(&self) -> Vec<Value> {
        const OURS: [&str; 13] = [
            "tools",
            "forges",
            "addTool",
            "addServer",
            "addCommand",
            "importServer",
            "removeServer",
            "connection",
            "nameConnection",
            "serverLogin",
            "serverLoginCancel",
            "serverLogout",
            "preferences",
        ];
        self.said().into_iter().filter(|one| OURS.iter().any(|ours| one["t"] == *ours)).collect()
    }

    fn written(&self) -> Vec<String> {
        self.rt.elements().into_iter().filter(|one| !one.exiting).filter_map(|one| one.text).collect()
    }

    fn says(&self, words: &str) -> bool {
        self.written().iter().any(|one| one.contains(words))
    }

    /// The role and the name of everything a screen reader finds.
    fn read_out(&self) -> Vec<(String, String)> {
        fn walk(node: &Value, all: &mut Vec<(String, String)>) {
            all.push((node["role"].as_str().unwrap_or_default().to_owned(), node["name"].as_str().unwrap_or_default().to_owned()));
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, all));
        }
        let mut all = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), &mut all);
        all
    }

    fn named(&self, role: &str, name: &str) -> bool {
        self.read_out().iter().any(|one| one.0 == role && one.1 == name)
    }
}

#[test]
fn the_page_asks_for_the_tools_when_it_opens_and_when_the_server_is_back() {
    let mut desk = Desk::new();
    let both = [json!({ "t": "tools" }), json!({ "t": "forges" })];
    // the field that was there before the page asked for their list
    let mut asked = desk.asked();
    assert_eq!(asked.remove(0), json!({ "t": "tools", "list": true }));
    assert_eq!(asked, both);
    desk.tools(&json!({ "servers": [], "connected": [], "working": [] }));
    assert!(desk.asked().is_empty(), "once");
    desk.gone();
    assert!(desk.asked().is_empty());
    desk.up.store(true, Ordering::SeqCst);
    desk.hello(&json!({}));
    assert_eq!(desk.asked(), both, "what changed meanwhile");
    desk.hears(&json!({ "t": "accounts", "accounts": [account("", ""), account("work", "Work")] }));
    assert_eq!(desk.asked(), both, "an account more is an account to look at");
}

#[test]
fn a_tool_is_connected_waited_for_and_cancelled() {
    let mut desk = Desk::new();
    desk.asked();
    desk.click("tool-atlassian-add");
    assert_eq!(desk.asked(), [json!({ "t": "addTool", "tool": "atlassian" })]);
    assert!(desk.there("tool-panel"), "its panel opens");

    let waiting = |link: Value| with(connection("c1", "", "signedOut"), "waiting", json!({ "link": link }));
    desk.jira(&[waiting(Value::Null)]);
    let words = &t().addons.panel;
    assert!(desk.says(words.waiting) && !desk.says(words.not_opened), "no address yet");
    desk.jira(&[waiting(json!(LINK))]);
    assert!(desk.says(words.not_opened));
    desk.click("link-c1");
    assert_eq!(desk.clipboard.text().as_deref().map(String::as_str), Some(LINK));
    let tree = desk.rt.accessibility_json().to_string();
    assert!(!tree.contains("made-up-state") && !desk.says("made-up-state"), "the address is copied, never shown");

    desk.click("panel-connect");
    assert!(desk.asked().is_empty(), "nothing more while it waits");
    desk.click("panel-cancel");
    assert_eq!(desk.asked(), [json!({ "t": "connection", "id": "c1", "do": "cancel" })]);

    desk.jira(&[connection("c1", "", "connected")]);
    assert!(desk.says(t().addons.tools.states.on) && desk.says(words.used_by));
}

#[test]
fn a_sign_in_that_failed_says_why_and_is_tried_again() {
    let mut desk = Desk::new();
    let title = "Jira and Confluence";
    desk.jira(&[connection("c1", "", "signedOut")]);
    desk.asked();
    desk.click("tool-atlassian-act");
    assert_eq!(desk.asked(), [json!({ "t": "connection", "id": "c1", "do": "login" })], "from its tile, the panel opens with it");
    let words = &t().addons.panel;
    let problem = |problem: &str| with(connection("c1", "", "signedOut"), "problem", json!(problem));
    for (word, said) in [
        ("timedOut", (words.connection_problems.timed_out)()),
        ("refused", (words.connection_problems.refused)()),
        ("unknownApp", (words.connection_problems.unknown_app)(title)),
        ("keyNeeded", (words.connection_problems.key_needed)(title)),
        ("unreachable", (words.connection_problems.unreachable)(title)),
    ] {
        desk.jira(&[problem(word)]);
        assert!(desk.says(&said), "{word}: {:?}", desk.written());
        assert!(desk.says(words.try_again));
    }
    desk.jira(&[with(problem("elsewhere"), "place", json!("login.example.com"))]);
    assert!(desk.says(&(words.signs_elsewhere)(title, "login.example.com")));
    assert!(desk.says(&(words.go_there)("login.example.com")), "the user agrees to it by the button");
    desk.click("panel-connect");
    assert_eq!(desk.asked(), [json!({ "t": "connection", "id": "c1", "do": "login" })]);
    desk.jira(&[connection("c1", "", "failed")]);
    desk.click("panel-retry");
    assert_eq!(desk.asked(), [json!({ "t": "tools", "again": true })]);
}

#[test]
fn two_connections_of_a_tool_go_to_two_accounts() {
    let mut desk = Desk::new();
    desk.hears(&json!({ "t": "accounts", "accounts": [account("", ""), account("work", "Work")] }));
    desk.jira(&[connection("c1", "Acme", "connected")]);
    desk.click("tool-atlassian");
    desk.asked();
    desk.click("panel-another");
    assert_eq!(desk.asked(), [json!({ "t": "addTool", "tool": "atlassian" })]);
    desk.jira(&[connection("c1", "Acme", "connected"), connection("c2", "", "connected")]);
    let words = &t().addons.panel;
    assert!(desk.says(words.who_opens) && desk.says(&(words.unnamed)(2.0)));
    assert!(desk.says(&(t().addons.tools.states.connections)(2.0)));
    // the main account, Work, then Codex
    desk.click("use-1-trigger");
    desk.click("use-1-option-c2");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "toolUses": { "work": { "atlassian": "c2" } } } })]);
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "codexWorker": true, "toolUses": { "work": { "atlassian": "c2" } } } }));
    desk.click("use-2-trigger");
    desk.click("use-2-option-off");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "toolUses": { "work": { "atlassian": "c2" }, "agent:codex": { "atlassian": "off" } } } })]);
}

#[test]
fn one_connection_is_turned_off_for_an_agent() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "Acme", "connected")]);
    desk.click("tool-atlassian");
    desk.asked();
    desk.click("use-1");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "toolUses": { "agent:codex": { "atlassian": "off" } } } })]);
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "codexWorker": true, "toolUses": { "agent:codex": { "atlassian": "off" } } } }));
    desk.click("use-1");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "toolUses": {} } })]);
}

#[test]
fn a_connection_is_renamed_from_the_keyboard() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "Acme", "connected"), connection("c2", "", "signedOut")]);
    desk.click("tool-atlassian");
    desk.asked();
    desk.focus("connection-c1-rename");
    desk.key(Key::Enter);
    assert_eq!(desk.focused(), "connection-name");
    desk.types("Nova");
    desk.key(Key::Enter);
    assert_eq!(desk.asked(), [json!({ "t": "nameConnection", "id": "c1", "label": "Nova" })], "what was there is typed over");
    assert_eq!(desk.focused(), "connection-c1-rename");

    desk.key(Key::Enter);
    desk.types("lost");
    desk.key(Key::Escape);
    assert!(desk.asked().is_empty() && !desk.there("connection-name") && desk.there("tool-panel"), "Escape leaves the name, not the panel");

    desk.key(Key::Enter);
    desk.types(&"x".repeat(50));
    desk.key(Key::Enter);
    assert_eq!(desk.asked()[0]["label"], "x".repeat(40));

    desk.gone();
    desk.click("connection-c1-rename");
    desk.types("Kept");
    desk.key(Key::Enter);
    assert!(desk.there("connection-name"), "what cannot leave stays in its field");
}

#[test]
fn a_connection_is_left_and_signed_in_to() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "Acme", "connected"), connection("c2", "", "signedOut")]);
    desk.click("tool-atlassian");
    desk.asked();
    desk.click("connection-c2-connect");
    desk.click("connection-c1-forget");
    assert_eq!(desk.asked(), [json!({ "t": "connection", "id": "c2", "do": "login" }), json!({ "t": "connection", "id": "c1", "do": "remove" })]);
    desk.jira(&[connection("c1", "Acme", "connected"), with(connection("c2", "", "signedOut"), "waiting", json!({ "link": LINK }))]);
    assert!(desk.says(t().addons.panel.other_browser) && !desk.there("panel-another"), "one sign-in at a time");
    desk.click("connection-c2-cancel");
    assert_eq!(desk.asked(), [json!({ "t": "connection", "id": "c2", "do": "cancel" })]);
}

#[test]
fn a_server_of_the_users_own_is_added_by_its_address() {
    let mut desk = Desk::new();
    desk.server(&json!({ "name": "notes", "kind": "remote", "tool": null, "accounts": { "": { "status": "connected" } } }));
    desk.asked();
    let words = &t().addons.server;
    desk.click("tools-add");
    assert_eq!(desk.focused(), "server-name");
    for (name, why) in [("", words.bad_name), ("é", words.bad_name), ("playwright", words.reserved), ("notes", words.taken)] {
        desk.rt.update(|app, _| app.tools_page.adding.as_mut().unwrap().name.replace_text(name));
        desk.click("server-add");
        assert!(desk.says(why), "{name}");
    }
    assert!(desk.says(words.bad_url), "no address at all");
    desk.rt.update(|app, _| app.tools_page.adding.as_mut().unwrap().name.replace_text(""));
    desk.focus("server-name");
    desk.types("my tool");
    desk.key(Key::Tab);
    assert_eq!(desk.focused(), "server-way-address");
    desk.key(Key::Tab);
    assert_eq!(desk.focused(), "server-url");
    for wrong in ["mcp.example.com", "https://me:key@mcp.example.com/mcp"] {
        desk.rt.update(|app, _| app.tools_page.adding.as_mut().unwrap().url.replace_text(wrong));
        desk.key(Key::Enter);
        assert!(desk.says(words.bad_url), "{wrong}");
    }
    assert!(desk.asked().is_empty());
    desk.rt.update(|app, _| app.tools_page.adding.as_mut().unwrap().url.replace_text("https://mcp.example.com/mcp"));
    desk.gone();
    desk.key(Key::Enter);
    assert!(desk.there("server-url") && desk.asked().is_empty(), "the server is not there: what was typed stays");
    desk.up.store(true, Ordering::SeqCst);
    desk.hello(&json!({}));
    desk.asked();
    desk.click("server-add");
    assert_eq!(desk.asked(), [json!({ "t": "addServer", "name": "my-tool", "url": "https://mcp.example.com/mcp" })]);
    assert!(!desk.there("server-url"));

    desk.tools(&json!({ "servers": [], "connected": [], "working": ["my-tool"] }));
    assert!(desk.there("tool-panel") && desk.says(t().addons.tools.states.installing));
    let unreachable = with(connection("c9", "", "signedOut"), "problem", json!("unreachable"));
    desk.tools(&json!({ "servers": [], "working": [], "connected": [{ "name": "my-tool", "tool": null, "connections": [unreachable] }] }));
    assert!(desk.says(&(t().addons.panel.connection_problems.unreachable)("my-tool")), "a wrong address is said");
}

#[test]
fn escape_closes_what_is_over_first() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "Acme", "connected"), connection("c2", "Nova", "connected")]);
    desk.click("tools-add");
    assert!(desk.there("server-url"));
    desk.key(Key::Escape);
    desk.key(Key::Escape);
    assert!(!desk.there("server-url") && desk.there("tools-page"));
    desk.click("tool-atlassian");
    desk.click("use-0-trigger");
    desk.key(Key::Escape);
    assert!(!desk.there("use-0-option-c2") && desk.there("tool-panel"));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_palette(Some(""))));
    desk.frame();
    desk.key(Key::Escape);
    assert!(desk.there("tool-panel"), "it closed the palette");
    desk.key(Key::Escape);
    assert!(!desk.there("tool-panel") && desk.there("tools-page"));
}

#[test]
fn a_tool_only_claude_has_says_so() {
    let mut desk = Desk::new();
    desk.asked();
    desk.click("tool-figma");
    let words = &t().addons.panel;
    assert!(desk.says(&(words.only_claude)("Figma")));
    desk.click("panel-connect");
    assert_eq!(desk.asked(), [json!({ "t": "addTool", "tool": "figma", "account": "" })], "on the only account there is");
    desk.hears(&json!({ "t": "hello", "sessions": [], "preferences": { "language": "en" }, "roots": ["/w"], "onboarded": true, "claude": { "found": false } }));
    desk.asked();
    assert!(desk.says(&(words.no_claude)("Figma")));
    desk.click("panel-connect");
    desk.click("tool-figma-add");
    assert!(desk.asked().is_empty(), "it cannot be asked for");
}

#[test]
fn a_search_finds_a_tool_and_offers_to_add_the_one_it_does_not() {
    let mut desk = Desk::new();
    desk.key(Key::Text("/".into()));
    assert_eq!(desk.focused(), "tools-search");
    desk.types("lin");
    assert!(desk.there("tool-linear") && !desk.there("tool-atlassian"));
    desk.types(" /x");
    assert!(desk.says(&(t().addons.tools.none)("lin /x")) && desk.says(t().addons.tools.none_text), "a / typed is a letter");
    desk.click("tools-none-add");
    assert_eq!(desk.rt.state.tools_page.adding.as_ref().map(|adding| adding.name.text.clone()).as_deref(), Some("lin-x"));
}

#[test]
fn a_tool_is_uninstalled_once_confirmed() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "", "connected")]);
    desk.click("tool-atlassian");
    desk.asked();
    desk.focus("panel-remove");
    desk.key(Key::Enter);
    assert!(desk.says(t().common.sure.uninstall_yes) && desk.asked().is_empty());
    desk.click("sure-no");
    assert!(!desk.says(t().common.sure.uninstall_yes));
    desk.focus("panel-remove");
    desk.key(Key::Enter);
    desk.key(Key::Enter);
    assert_eq!(desk.asked(), [json!({ "t": "removeServer", "name": "atlassian" })]);
    desk.tools(
        &json!({ "servers": [], "working": ["atlassian"], "connected": [{ "name": "atlassian", "tool": "atlassian", "connections": [connection("c1", "", "connected")] }] }),
    );
    assert!(desk.named("status", t().addons.panel.remove), "it is being removed");
    desk.tools(&json!({ "servers": [], "connected": [], "working": [] }));
    assert!(desk.there("tool-panel"), "a tool of the catalogue is offered again");

    let own = json!({ "name": "mine", "kind": "remote", "tool": null, "accounts": { "": { "status": "connected" } } });
    desk.server(&own);
    desk.click("tool-server:mine");
    desk.tools(&json!({ "servers": [], "connected": [], "working": [] }));
    assert!(!desk.there("tool-panel"), "one of the user's own leaves with its panel");
}

#[test]
fn github_goes_through_gh_one_step_after_the_other() {
    let mut desk = Desk::new();
    desk.asked();
    let words = &t().addons.panel.github;
    desk.click("tool-github");
    assert!(desk.says(words.note));
    desk.click("panel-connect");
    let on = json!({ "forges": { "github": true } });
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": on })]);
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "forges": { "github": true, "gitea": true } } }));
    let gh = |extra: Value| json!({ "t": "forges", "forges": [with(with(json!({ "forge": "github", "cli": "gh" }), "version", extra["version"].clone()), "accounts", extra["accounts"].clone())] });
    desk.hears(&gh(json!({ "accounts": [] })));
    assert!(desk.says(words.install) && desk.says(words.other_install));
    desk.click("panel-command");
    assert_eq!(desk.clipboard.text().as_deref().map(String::as_str), Some(if cfg!(windows) { "winget install --id GitHub.cli" } else { "brew install gh" }));
    desk.hears(&gh(json!({ "version": "2", "accounts": [] })));
    assert!(desk.says(words.sign_in) && desk.says("gh auth login"));
    desk.click("panel-retry");
    assert_eq!(desk.asked(), [json!({ "t": "forges" })]);
    desk.hears(&gh(json!({ "version": "2", "accounts": [{ "host": "github.com", "user": "lea" }] })));
    assert!(desk.says(&(words.r#as)("lea")));
    desk.click("panel-remove");
    desk.click("sure-yes");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "forges": { "github": false, "gitea": true } } })], "the other forge stays as it was");
}

#[test]
fn a_server_of_claude_code_by_account() {
    let mut desk = Desk::new();
    desk.hears(&json!({ "t": "accounts", "accounts": [account("", ""), account("work", "Work")] }));
    let accounts = json!({ "": { "status": "connected" }, "work": { "status": "signedOut", "problem": "timedOut" } });
    desk.server(&json!({ "name": "my-linear", "kind": "remote", "tool": "linear", "accounts": accounts }));
    desk.click("tool-linear");
    desk.asked();
    let words = &t().addons.panel;
    assert!(desk.says(&(words.claude_has_it)("Linear")) && desk.says(&format!("Work: {}", words.problems.timed_out)));
    assert!(desk.says(&(t().addons.tools.states.some)(1.0, 2.0)));
    desk.click("panel-everyone");
    desk.click("account-1-connect");
    desk.click("account-0-logout");
    desk.click("account-1");
    assert_eq!(
        desk.asked(),
        [
            json!({ "t": "addTool", "tool": "linear" }),
            json!({ "t": "serverLogin", "name": "my-linear", "account": "work" }),
            json!({ "t": "serverLogout", "name": "my-linear", "account": "" }),
            json!({ "t": "preferences", "preferences": { "hiddenServers": { "work": ["my-linear"] } } }),
        ]
    );
    let accounts = json!({ "": { "status": "failed" }, "work": { "status": "signedOut", "busy": "login" } });
    desk.server(&json!({ "name": "my-linear", "kind": "remote", "tool": "linear", "accounts": accounts }));
    desk.click("account-1-cancel");
    desk.click("account-0-retry");
    assert_eq!(desk.asked(), [json!({ "t": "serverLoginCancel", "name": "my-linear", "account": "work" }), json!({ "t": "tools", "again": true })]);
}

#[test]
fn a_command_of_this_computer_and_a_server_with_a_key_have_nothing_to_sign_in_to() {
    let mut desk = Desk::new();
    let words = &t().addons.panel;
    desk.server(&json!({ "name": "mine", "kind": "local", "tool": null, "accounts": { "": { "status": null } } }));
    assert!(desk.says(t().addons.tools.own_local));
    desk.click("tool-server:mine");
    assert!(desk.says(words.local) && desk.says(words.claude_only) && !desk.there("panel-connect"));
    desk.server(&json!({ "name": "mine", "kind": "remote", "keyed": true, "tool": null, "accounts": { "": { "status": "connected" } } }));
    assert!(desk.says(words.keyed) && !desk.there("panel-logout"));
    desk.asked();
    desk.server(&json!({ "name": "mine", "kind": "remote", "tool": null, "accounts": { "": { "status": "signedOut" } } }));
    assert!(desk.says(&(words.private)("mine")));
    desk.click("panel-connect");
    desk.server(&json!({ "name": "mine", "kind": "remote", "tool": null, "accounts": { "": { "status": "connected" } } }));
    desk.click("panel-logout");
    assert_eq!(desk.asked(), [json!({ "t": "serverLogin", "name": "mine", "account": "" }), json!({ "t": "serverLogout", "name": "mine", "account": "" })]);
}

#[test]
fn a_server_takes_the_picture_the_user_gives_it() {
    let mut desk = Desk::new();
    desk.server(&json!({ "name": "mine", "kind": "remote", "tool": null, "accounts": { "": { "status": "connected" } } }));
    desk.click("tool-server:mine");
    desk.asked();
    let folder = std::env::temp_dir().join(format!("snowkite-tools-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (good, bad) = (folder.join("logo.png"), folder.join("notes.png"));
    std::fs::write(&good, rune::Pixels::from_rgba(2, 2, vec![200; 16]).to_png().unwrap()).unwrap();
    std::fs::write(&bad, "no picture").unwrap();
    let picks = |desk: &mut Desk, file: Option<&std::path::Path>, settled: fn(&Desk) -> bool| {
        desk.click("logo-change");
        desk.rt.resolve_file_dialog(file.map(std::path::Path::to_path_buf)).unwrap();
        let since = std::time::Instant::now();
        while !settled(desk) && since.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(5));
            desk.frame();
        }
    };
    let unreadable = t().addons.panel.logo.unreadable;
    picks(&mut desk, Some(&bad), |desk| desk.says(t().addons.panel.logo.unreadable));
    assert!(desk.says(unreadable) && desk.asked().is_empty());
    picks(&mut desk, None, |_| true);
    assert!(desk.says(unreadable), "nothing chosen changes nothing");
    picks(&mut desk, Some(&good), |desk| !desk.says(t().addons.panel.logo.unreadable));
    let sent = desk.asked();
    let picture = sent[0]["preferences"]["toolLogos"]["mine"].as_str().expect("a picture").to_owned();
    assert!(picture.starts_with("data:image/png;base64,"));
    assert!(!desk.there("logo-reset"), "nothing chosen, nothing to take away");
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "toolLogos": { "mine": picture, "other": picture } } }));
    desk.click("logo-reset");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "toolLogos": { "other": picture } } })]);
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "toolLogos": { "other": picture } } }));
    assert!(!desk.there("logo-reset"), "the plain mark is back");

    // another panel is open before the file is read: what went wrong is not said of its server
    let two = ["mine", "yours"].map(|name| json!({ "name": name, "kind": "local", "tool": null, "accounts": { "": { "status": null } } }));
    desk.tools(&json!({ "servers": two, "connected": [], "working": [] }));
    desk.click("logo-change");
    desk.rt.resolve_file_dialog(Some(bad)).unwrap();
    desk.rt.update(|app, _| super::open_panel(app, "server:yours"));
    let since = std::time::Instant::now();
    while desk.rt.state.tools_page.logo.reads() && since.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        desk.frame();
    }
    assert!(!desk.rt.state.tools_page.logo.reads() && !desk.says(unreadable));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_tool_snowkite_knows_keeps_its_own_logo() {
    let mut desk = Desk::wide(1440.0, &json!({ "toolLogos": { "shop": "data:image/png;base64,iVBORw0KGgo=", "notes": "data:image/png;base64,iVBORw0KGgo=" } }));
    let server = |name: &str, logo: &str| json!({ "name": name, "kind": "remote", "tool": null, "logo": logo, "accounts": { "": { "status": "connected" } } });
    desk.server(&server("shop", "stripe"));
    desk.click("tool-server:shop");
    assert!(desk.there("tool-panel") && !desk.there("logo-change") && !desk.there("logo-reset"));
    let known = json!({ "name": "notes", "tool": null, "logo": "notion", "connections": [connection("c1", "", "connected")] });
    desk.tools(&json!({ "servers": [], "working": [], "connected": [known] }));
    desk.click("tool-server:notes");
    assert!(desk.there("tool-panel") && !desk.there("logo-change") && !desk.there("logo-reset"));
}

#[test]
fn the_pencil_and_the_cross_are_reached_from_the_keyboard() {
    let mut desk = Desk::wide(1440.0, &json!({ "toolLogos": { "mine": "data:image/png;base64,iVBORw0KGgo=" } }));
    desk.server(&json!({ "name": "mine", "kind": "local", "tool": null, "accounts": { "": { "status": null } } }));
    desk.click("tool-server:mine");
    desk.asked();
    let words = &t().addons.panel.logo;
    assert!(desk.named("button", words.change) && desk.named("button", words.reset));
    desk.focus("panel-remove");
    desk.key(Key::Tab);
    assert_eq!(desk.focused(), "logo-change");
    desk.key(Key::Enter);
    desk.rt.resolve_file_dialog(None).expect("it asks for a file");
    desk.key(Key::Tab);
    assert_eq!(desk.focused(), "logo-reset");
    desk.key(Key::Enter);
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "toolLogos": {} } })]);
}

#[test]
fn a_request_opens_a_new_session_ready_to_send() {
    let mut desk = Desk::new();
    desk.click("tool-linear");
    assert!(desk.says(t().addons.panel.asks) && !desk.there("ask-0"), "not before it is there");
    desk.server(&json!({ "name": "linear", "kind": "remote", "tool": "linear", "accounts": { "": { "status": "connected" } } }));
    assert!(desk.says(t().addons.panel.launch));
    desk.click("ask-0");
    assert!(desk.rt.state.state.desk.ui().addons.is_none());
    let asked = snowkite_core::rules::tools::TOOLS.iter().find(|tool| tool.id == "linear").unwrap().asks.en[0];
    assert_eq!(desk.rt.state.state.store.drafts().read(snowkite_core::state::store::drafts::LAUNCHER_DRAFT), asked);
}

#[test]
fn a_request_says_which_agent_has_the_tool_when_the_usual_one_does_not() {
    let mut desk = Desk::wide(1440.0, &json!({ "defaultProvider": "codex" }));
    desk.server(&json!({ "name": "linear", "kind": "remote", "tool": "linear", "accounts": { "": { "status": "connected" } } }));
    desk.click("tool-linear");
    assert!(desk.says(&(t().addons.panel.pick_runner)("Claude")));
}

#[test]
fn everything_is_named_and_reached_from_the_keyboard() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "Acme", "connected"), connection("c2", "Nova", "connected")]);
    desk.focus("tools-ask");
    let mut met = vec![];
    for _ in 0..20 {
        desk.key(Key::Tab);
        met.push(desk.focused());
    }
    for key in ["map-atlassian", "map-next", "tool-atlassian", "tool-github", "tool-github-add"] {
        assert!(met.iter().any(|one| one == key), "{key} in {met:?}");
    }
    desk.focus("tool-atlassian");
    desk.key(Key::Enter);
    assert!(desk.there("tool-panel"));
    let words = &t().addons;
    for (role, name) in [
        ("region", words.tools_title.to_owned()),
        ("search-input", words.tools.search.to_owned()),
        ("button", (words.panel.rename)("Acme")),
        ("button", (words.panel.forget)("Nova")),
        ("button", words.panel.remove.to_owned()),
        ("button", words.close.to_owned()),
        ("combo-box", (words.panel.opens)("Codex")),
    ] {
        assert!(desk.named(role, &name), "{role} {name}: {:?}", desk.read_out());
    }
    let mute: Vec<_> =
        desk.read_out().into_iter().filter(|one| ["button", "link", "switch", "combo-box", "text-input", "search-input"].contains(&one.0.as_str()) && one.1.is_empty()).collect();
    assert!(mute.is_empty(), "{mute:?}");
}

#[test]
fn the_page_follows_its_width() {
    let columns = |desk: &Desk| {
        let line = desk.rect("tool-linear")[1];
        let keys = ["linear", "atlassian", "github", "gitlab", "vercel", "supabase", "cloudflare"];
        let mut most = 0;
        for key in keys.iter().filter(|key| desk.there(&format!("tool-{key}"))) {
            let top = desk.rect(&format!("tool-{key}"))[1];
            most = most.max(keys.iter().filter(|key| desk.there(&format!("tool-{key}")) && (desk.rect(&format!("tool-{key}"))[1] - top).abs() < 1.0).count());
        }
        assert!(line > 0.0);
        most
    };
    let mut wide = Desk::new();
    assert_eq!(columns(&wide), 3);
    let left = |key: &str| wide.rect(key)[0];
    assert!((left("tool-stripe") - left("tool-figma")).abs() < 1.0, "a line that is not full keeps the columns of the others");
    wide.click("tool-linear");
    assert!((wide.rect("addons-panel")[2] - 600.0).abs() <= 2.0, "{:?}", wide.rect("addons-panel"));
    assert_eq!(columns(&wide), 3, "the page stays as it is under it");
    let mut small = Desk::wide(640.0, &json!({}));
    assert_eq!((columns(&small), columns(&Desk::wide(480.0, &json!({})))), (2, 1));
    assert!(wide.there("map-next") && !small.there("map-next"), "the map has no room");
    small.click("tool-linear");
    assert!(small.rect("addons-panel")[2] < 640.0);
    small.click("panel-close");
    assert!(!small.there("tool-panel") && small.there("tools-search"));
}

#[test]
fn the_field_leads_to_a_tool_a_server_to_add_or_a_search() {
    let mut desk = Desk::new();
    let asks = |desk: &mut Desk, words: &str| {
        desk.click("tools-ask");
        desk.types(words);
        desk.key(Key::Enter);
    };
    asks(&mut desk, "Connect Stripe");
    assert!(desk.there("tool-panel") && desk.says("Stripe"));
    desk.click("panel-close");
    asks(&mut desk, "https://mcp.example.com/mcp");
    assert!(!desk.there("tool-panel") && desk.there("server-url"));
    let adding = |desk: &Desk| desk.rt.state.tools_page.adding.as_ref().map(|adding| (adding.name.text.clone(), adding.url.text.clone()));
    assert_eq!(adding(&desk), Some(("example".to_owned(), "https://mcp.example.com/mcp".to_owned())));
    desk.click("server-close");
    asks(&mut desk, "npx @playwright/mcp@latest");
    assert!(desk.there("server-command") && adding(&desk).is_some_and(|(name, _)| name == "playwright"));
    desk.click("server-close");
    asks(&mut desk, "Trello");
    assert!(desk.says(&(t().addons.tools.none)("Trello")) && !desk.there("tool-stripe"));
}

#[test]
fn a_tool_is_taken_from_every_agent_and_given_back_from_its_line() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "", "connected")]);
    desk.asked();
    desk.click("tool-atlassian-use");
    let uses = desk.asked().remove(0)["preferences"]["toolUses"].take();
    let runners = uses.as_object().expect("by who uses it");
    assert!(!runners.is_empty() && runners.values().all(|tools| tools.as_object().is_some_and(|tools| tools.values().all(|use_| use_ == "off"))), "{uses}");
}

#[test]
fn only_those_that_answer_or_of_one_kind_are_shown() {
    let mut desk = Desk::new();
    desk.jira(&[connection("c1", "", "connected")]);
    desk.click("tools-kind-product");
    assert!(desk.there("tool-stripe") && !desk.there("tool-vercel") && desk.there("tool-atlassian"));
    desk.click("tools-filter-on");
    assert!(desk.there("tool-atlassian") && !desk.there("tool-stripe"));
    desk.jira(&[connection("c1", "", "signedOut")]);
    assert!(!desk.there("tool-atlassian") && desk.says(t().addons.tools.none_on) && desk.there("tool-stripe"));
}

#[test]
fn a_light_runs_along_the_wires_twice_then_rests() {
    let runs = |desk: &mut Desk, seconds: f64| {
        (0..(seconds * 20.0) as usize).any(|_| {
            desk.rt.frame(0.05);
            desk.rt.state.tools_page.wires.runs()
        })
    };
    let mut desk = Desk::wide(1440.0, &json!({ "reduceMotion": false }));
    assert!(runs(&mut desk, 1.0));
    for _ in 0..110 {
        desk.rt.frame(0.05);
    }
    assert!(!runs(&mut desk, 1.0), "not for ever");
    assert!(!runs(&mut Desk::new(), 1.0), "never with less motion");
}

#[test]
fn the_map_has_three_places_on_each_side_at_the_most() {
    let mut desk = Desk::new();
    assert!(desk.there("map-github") && desk.there("map-sentry") && desk.there("map-next"), "with none, those to connect");
    desk.click("map-sentry");
    assert!(desk.there("tool-panel"));
    desk.click("panel-close");
    let signed = |name: &str| json!({ "name": name, "tool": name, "connections": [connection(name, "", "connected")] });
    desk.tools(&json!({ "servers": [], "working": [], "connected": [signed("linear"), signed("notion"), signed("sentry"), signed("stripe")] }));
    let drawn = ["linear", "notion", "sentry", "stripe", "github"].iter().filter(|key| desk.there(&format!("map-{key}"))).count();
    assert_eq!(drawn, 2);
    assert!(desk.named("button", &(t().addons.tools.others)(2.0)));
    desk.click("map-next");
    assert_eq!(desk.focused(), "tools-search");
}

#[test]
fn leaving_the_page_forgets_what_was_open() {
    let mut desk = Desk::new();
    desk.click("tool-linear");
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Mods))));
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Tools))));
    desk.frame();
    assert!(!desk.there("tool-panel"));
}

#[test]
#[ignore = "started alone by the_page_speaks_french: the language is one for the whole process"]
fn alone_in_french() {
    let mut desk = Desk::wide(1440.0, &json!({ "language": "fr" }));
    words::follow(Some("fr"));
    desk.frame();
    assert!(desk.says("Déploiements et logs"), "{:?}", desk.written());
    desk.focus("tools-search");
    desk.types("deploi");
    assert!(desk.there("tool-vercel") && !desk.there("tool-linear"));
}

#[test]
fn the_page_speaks_french() {
    let ran = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "screens::tools::tests::alone_in_french", "--ignored"]).output().unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(ran.status.success() && said.contains("1 passed"), "{said}");
}

#[test]
fn a_server_is_added_with_its_key_or_by_its_command() {
    let mut desk = Desk::new();
    let words = &t().addons.server;
    let typed = |desk: &mut Desk, field: &str, words: &str| {
        desk.focus(field);
        desk.types(words);
    };
    desk.click("tools-add");
    typed(&mut desk, "server-name", "mine");
    typed(&mut desk, "server-url", "https://mcp.example.com/mcp");
    typed(&mut desk, "server-key", "made-up");
    typed(&mut desk, "server-header", "X: y");
    desk.said();
    desk.click("server-add");
    assert!(desk.says(words.bad_header) && desk.said().iter().all(|one| one["t"] != "addServer"));
    desk.rt.update(|app, _| app.tools_page.adding.as_mut().unwrap().header.replace_text("X-Api-Key"));
    desk.click("server-add");
    let sent = |desk: &Desk, kind: &str| desk.said().into_iter().find(|one| one["t"] == kind).expect("it was asked");
    assert_eq!(sent(&desk, "addServer"), json!({ "t": "addServer", "name": "mine", "url": "https://mcp.example.com/mcp", "key": "made-up", "header": "X-Api-Key" }));
    desk.click("tools-add");
    typed(&mut desk, "server-name", "notes");
    desk.click("server-way-command");
    typed(&mut desk, "server-command", "KEY=made-up npx -y notes");
    desk.click("server-add");
    assert_eq!(sent(&desk, "addCommand"), json!({ "t": "addCommand", "name": "notes", "command": "KEY=made-up npx -y notes" }));
}

#[test]
fn a_server_one_agent_alone_has_is_given_to_all() {
    let mut desk = Desk::new();
    let command = json!({ "id": "a".repeat(16), "label": "", "status": "failed", "way": "command" });
    desk.tools(&json!({ "servers": [], "connected": [{ "name": "mine", "tool": null, "connections": [command] }], "working": [], "found": [{ "from": "codex", "name": "notes", "kind": "local", "tool": null }, { "from": "acp-cursor", "name": "docs", "kind": "remote", "tool": null }] }));
    assert!(desk.says(&(t().addons.tools.found_in)("Codex")) && desk.says(&(t().addons.tools.found_in)("Cursor")));
    desk.said();
    desk.click("found-notes-give");
    assert!(desk.said().contains(&json!({ "t": "importServer", "from": "codex", "name": "notes" })));
    desk.rt.update(|app, _| super::open_panel(app, "server:mine"));
    desk.frame();
    assert!(desk.says(t().addons.panel.own_command));
    desk.click("panel-start-again");
    assert!(desk.said().contains(&json!({ "t": "connection", "id": "a".repeat(16), "do": "login" })));
}
