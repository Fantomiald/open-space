//! What connects a mod to its service, in the whole window, headless: what the server is asked, and what is shown of
//! each account.

use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};
use serde_json::{Value, json};
use snowkite_core::Part;
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::Click;
use snowkite_core::words;

use crate::{Snowkite, app};

struct Bench {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

fn a_mod(id: &str, more: Value) -> Value {
    let mut one = json!({ "id": id, "name": format!("Mod {id}"), "description": "Made up", "icon": "list", "width": 480, "height": 480, "opened": true,
        "folder": format!("/mods/{id}"), "url": format!("http://{id}.localhost:9/mods/k3y/{id}/"), "version": 1, "connection": "jira",
        "catalog": { "id": "jira", "version": 1 },
        "env": [{ "name": "JIRA_SITE", "label": "Site", "plain": true, "example": "acme.example.com" }, { "name": "JIRA_KEY", "label": "Key", "url": "https://example.com/keys" }] });
    for (key, value) in more.as_object().expect("an object") {
        one[key] = value.clone();
    }
    one
}

fn account(id: &str, label: &str, status: &str) -> Value {
    json!({ "id": id, "label": label, "status": status })
}

fn tools(connections: &[Value]) -> Value {
    json!({ "t": "tools", "state": { "servers": [], "connected": [{ "name": "atlassian", "tool": "atlassian", "connections": connections }] } })
}

impl Bench {
    fn new(mods: Value) -> Self {
        words::follow(Some("en"));
        let (outbox, _, sent) = Outbox::kept();
        let (_, none) = unbounded();
        let rt = app(Snowkite::new(outbox, none, None, None::<Part>)).headless_runtime((1500.0, 1000.0), Env { system_dark: true, scale: 1.0 });
        let mut bench = Self { rt, sent };
        bench.rt.window_focus(true);
        bench.draw();
        bench.hears(&json!({ "t": "hello", "sessions": [], "mods": mods, "preferences": { "language": "en" } }));
        bench.said();
        bench
    }

    fn draw(&mut self) {
        for _ in 0..30 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn with(&mut self, act: impl FnOnce(&mut Snowkite, &mut Tx)) {
        let mut act = Some(act);
        self.rt.update(|app, tx| act.take().into_iter().for_each(|act| act(app, tx)));
        self.draw();
    }

    fn hears(&mut self, value: &Value) {
        self.with(|app, tx| news(&value.to_string()).for_each(|one| app.hear(one, tx)));
    }

    fn act(&mut self, click: impl FnOnce(&mut Click)) {
        self.with(|app, tx| app.act(tx, click));
    }

    fn drawn(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(words)
    }

    fn press(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("{key} is not drawn: {}", self.rt.accessibility_json())).0;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    /// What the server was asked about tools and mods.
    fn said(&mut self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("JSON")).collect::<Vec<_>>();
        all.into_iter()
            .filter(|one| matches!(one["t"].as_str(), Some("tools" | "addTool" | "connection" | "connectMod" | "preferences" | "installMod" | "disconnectMod")))
            .collect()
    }

    fn connecting(&self) -> Option<&str> {
        self.rt.state.state.desk.ui().mod_connecting.as_deref()
    }

    fn dialog(mods: Value, id: &str) -> Self {
        let mut bench = Self::new(mods);
        bench.act(|desk| desk.open_mod_connect(Some(id)));
        bench
    }
}

fn gives(id: &str, connection: &str) -> Value {
    json!({ "t": "connectMod", "id": id, "connection": connection })
}

#[test]
fn the_dialog_says_what_the_mod_may_do_and_signs_in() {
    let mut bench = Bench::dialog(json!([a_mod("a", json!({}))]), "a");
    assert!(bench.says("Connect Jira") && bench.says("The Mod a mod will read your Jira issues"));
    assert_eq!(bench.said(), [json!({ "t": "tools" })], "the accounts are asked for, once");
    // the keyboard is on the one thing to do
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "addTool", "tool": "atlassian" })]);
    bench.hears(&tools(&[json!({ "id": "new", "label": "", "status": "signedOut", "waiting": { "link": "https://example.com/sign-in" } })]));
    assert!(bench.drawn("connect-link-new") && bench.connecting().is_some() && bench.said().is_empty());
    assert!(!bench.says("https://example.com/sign-in"), "the address is copied, never written");
    bench.hears(&tools(&[account("new", "Acme", "connected")]));
    assert_eq!(bench.said(), [gives("a", "new")]);
    assert_eq!(bench.connecting(), None, "done: the dialog closes by itself");
}

#[test]
fn an_account_already_there_is_picked_and_one_signed_out_signs_in_first() {
    let mut bench = Bench::dialog(json!([a_mod("a", json!({ "uses": "one", "connected": true }))]), "a");
    bench.hears(&tools(&[account("one", "Acme", "connected"), account("two", "", "connected"), account("old", "Old", "signedOut")]));
    bench.said();
    assert!(bench.says("Acme") && bench.says("Old"));
    bench.press("connect-account-old");
    assert_eq!(bench.said(), [json!({ "t": "connection", "id": "old", "do": "login" })]);
    let waits = json!({ "id": "old", "label": "Old", "status": "signedOut", "waiting": {} });
    bench.hears(&tools(&[account("one", "Acme", "connected"), account("two", "", "connected"), waits]));
    // given up: once signed in from elsewhere, nothing is given
    bench.press("connect-cancel-old");
    assert_eq!(bench.said(), [json!({ "t": "connection", "id": "old", "do": "cancel" })]);
    bench.hears(&tools(&[account("one", "Acme", "connected"), account("two", "", "connected"), account("old", "Old", "connected")]));
    assert!(bench.said().is_empty() && bench.connecting().is_some());
    bench.press("connect-account-two");
    assert_eq!(bench.said(), [gives("a", "two")]);
    assert_eq!(bench.connecting(), None);
}

#[test]
fn a_sign_in_that_fails_says_why_and_the_dialog_stays() {
    let mut bench = Bench::dialog(json!([a_mod("a", json!({}))]), "a");
    bench.press("connect-add");
    bench.hears(&tools(&[json!({ "id": "new", "label": "", "status": "signedOut", "waiting": {} })]));
    bench.said();
    bench.hears(&tools(&[json!({ "id": "new", "label": "", "status": "signedOut", "problem": "refused" })]));
    assert!(bench.says(&(words::t().addons.panel.connection_problems.refused)()));
    assert!(bench.said().is_empty() && bench.connecting().is_some());
}

#[test]
fn what_is_given_while_the_server_is_gone_stays_to_be_given_again() {
    let mut bench = Bench::dialog(json!([a_mod("a", json!({}))]), "a");
    bench.hears(&tools(&[account("one", "Acme", "connected")]));
    bench.with(|app, tx| app.hear(News::Gone, tx));
    bench.said();
    bench.press("connect-account-one");
    assert!(bench.said().is_empty() && bench.connecting().is_some(), "not sent, and not closed as if it was");
    bench.hears(&json!({ "t": "hello", "sessions": [], "mods": [a_mod("a", json!({}))], "preferences": { "language": "en" } }));
    assert_eq!(bench.said(), [json!({ "t": "tools" })], "nothing is given by itself");
}

#[test]
fn keys_are_typed_hidden_and_go_only_to_the_server() {
    let mut bench = Bench::dialog(json!([a_mod("a", json!({ "envSet": ["JIRA_SITE"] }))]), "a");
    bench.press("connect-key");
    assert!(bench.says("Already saved") && bench.says("Where to find it"));
    // the first field has the keyboard
    bench.rt.key(KeyEvent { key: Key::Text("acme".into()), mods: Mods::default() });
    bench.draw();
    assert!(bench.says("acme"));
    bench.key(Key::Backspace);
    (0..3).for_each(|_| bench.key(Key::Backspace));
    // what was given before is kept
    bench.press("connect-submit");
    assert!(bench.said().iter().all(|one| one["t"] != "connectMod"), "a key is missing");
    bench.press("connect-field-JIRA_KEY");
    bench.rt.key(KeyEvent { key: Key::Text(" made-up ".into()), mods: Mods::default() });
    bench.draw();
    assert!(!bench.says("made-up"), "a key is not read out");
    bench.key(Key::Enter);
    assert_eq!(bench.said().last(), Some(&json!({ "t": "connectMod", "id": "a", "env": [{ "name": "JIRA_KEY", "value": "made-up" }] })));
    assert_eq!(bench.connecting(), None);
    // opened again, nothing of it is left
    bench.act(|desk| desk.open_mod_connect(Some("a")));
    assert!(bench.drawn("connect-key") && bench.rt.state.mod_connect.picks.values().all(|pick| pick.values.is_empty()));
}

#[test]
fn github_goes_through_its_command_once_allowed() {
    let github = json!({ "connection": "github", "env": [], "catalog": null });
    let mut bench = Bench::dialog(json!([a_mod("a", github)]), "a");
    assert!(bench.says("It cannot change anything there."));
    bench.press("connect-allow");
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "forges": { "github": true } } }), gives("a", "gh")]);
}

#[test]
fn gitlab_goes_through_its_own_command() {
    let gitlab = json!({ "connection": "gitlab", "env": [], "catalog": null });
    let mut bench = Bench::dialog(json!([a_mod("a", gitlab)]), "a");
    assert!(bench.says("Goes through your glab command, already signed in on this computer. No token to paste."));
    bench.press("connect-allow");
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "forges": { "gitlab": true } } }), gives("a", "glab")]);
}

#[test]
fn a_mod_with_no_account_yet_asks_for_one_in_place_of_its_page() {
    let mut bench = Bench::new(json!([a_mod("a", json!({}))]));
    bench.act(|desk| desk.open_mod("a"));
    assert!(bench.rt.native_views().is_empty(), "its page has nothing to show");
    assert_eq!(bench.said().len(), 1);
    bench.hears(&tools(&[account("one", "Acme", "connected"), account("two", "Home", "connected")]));
    assert!(bench.says("Which Jira to show?"));
    bench.press("choice-a-account-two");
    assert_eq!(bench.said(), [gives("a", "two")]);
    bench.hears(&json!({ "t": "mods", "mods": [a_mod("a", json!({ "connected": true, "uses": "two" }))] }));
    assert_eq!(bench.rt.native_views().len(), 1, "then its page comes");
}

#[test]
fn a_mod_closed_while_it_signs_in_is_given_nothing() {
    let mut bench = Bench::new(json!([a_mod("a", json!({}))]));
    bench.act(|desk| desk.open_mod("a"));
    bench.press("choice-a-add");
    bench.hears(&tools(&[json!({ "id": "new", "label": "", "status": "signedOut", "waiting": {} })]));
    bench.act(|desk| desk.close_mod("a"));
    bench.said();
    bench.hears(&tools(&[account("new", "Acme", "connected")]));
    assert!(bench.said().is_empty());
}

#[test]
fn two_copies_of_a_mod_show_each_its_own_account() {
    let mut bench = Bench::new(json!([a_mod("a", json!({ "connected": true, "uses": "one" })), a_mod("b", json!({ "connected": true, "uses": "two" }))]));
    bench.act(|desk| desk.open_mod("a"));
    bench.act(|desk| desk.open_mod("b"));
    assert_eq!(bench.said(), [json!({ "t": "tools", "list": true })], "for their names alone");
    let accounts = [account("one", "Acme", "connected"), account("two", "Home", "connected"), account("old", "Old", "signedOut")];
    bench.hears(&tools(&accounts));
    let shown = |bench: &Bench, id: &str| {
        let of = bench.rt.state.state.mods().iter().find(|each| each.id == id).cloned().expect("a mod");
        super::account_name(&bench.rt.state, &of)
    };
    assert_eq!((shown(&bench, "a").as_deref(), shown(&bench, "b").as_deref()), (Some("Acme"), Some("Home")));

    bench.press("mod-a-account-trigger");
    bench.press("mod-account-one");
    assert!(bench.said().is_empty(), "already the one it uses");
    bench.press("mod-a-account-trigger");
    bench.press("mod-account-two");
    assert_eq!(bench.said(), [gives("a", "two")]);
    // one signed out has to sign in, in the dialog
    bench.press("mod-a-account-trigger");
    bench.press("mod-account-old");
    assert_eq!(bench.connecting(), Some("a"));
    bench.key(Key::Escape);
    assert_eq!(bench.connecting(), None);
    bench.press("mod-b-account-trigger");
    bench.press("mod-account-beside");
    assert_eq!(bench.said().last(), Some(&json!({ "t": "installMod", "entry": "jira", "another": true })));
}

#[test]
fn a_linked_phone_connects_nothing() {
    let mut bench = Bench::new(json!([a_mod("a", json!({}))]));
    bench.hears(&json!({ "t": "deviceScope", "scope": { "messages": [], "preferences": [], "full": false } }));
    bench.act(|desk| desk.open_mod("a"));
    assert!(!bench.drawn("choice-a-add"));
    assert_eq!(bench.rt.native_views().len(), 1, "its page says so itself");
}
