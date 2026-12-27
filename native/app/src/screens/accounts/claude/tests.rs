use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, Tx, col, row};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::words::{self, t};

use super::{AccountField, account_field, panel, relays, several, switcher};
use crate::screens::accounts::agents::signed_in;
use crate::theme::sizes;
use crate::{Snowkite, frame};

const KEY: &str = "sk-made-up-0123456789";

/// The rail's button at the bottom left, and the settings beside it, as the window has them.
fn screen(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let rail = col().w(48.0).h_full().justify_end().items_center().pb(12.0).child(switcher(app, cx));
    let body = col()
        .w_full()
        .pl(if cx.window_width() > 640.0 { 320.0 } else { 0.0 })
        .pr(if cx.window_width() > 960.0 { 272.0 } else { 0.0 })
        .child(panel(app, cx))
        .child(signed_in(app, cx));
    row().w_full().h_full().child(rail).child(col().grow(1.0).min_w(0.0).h_full().scroll(ScrollSpec::default()).child(body))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    frame(screen, app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

fn with(mut value: Value, more: &Value) -> Value {
    for (key, one) in more.as_object().expect("fields") {
        value[key] = one.clone();
    }
    value
}

fn main_account() -> Value {
    json!({ "id": "", "name": "", "loggedIn": true, "email": "me@example.com", "plan": "max", "color": "orange",
        "quota": { "fiveHour": 0.42, "resetsAt": null, "windows": [{ "name": "five_hour", "utilization": 0.42, "resetsAt": null }, { "name": "seven_day", "utilization": 0.93, "resetsAt": null }] } })
}

fn work() -> Value {
    json!({ "id": "work", "name": "Work", "loggedIn": true, "email": "work@example.com", "plan": "pro", "color": "green", "quota": null })
}

fn paid() -> Value {
    json!({ "id": "deep", "name": "Cheap", "loggedIn": true, "quota": null, "spent": 12.5,
        "api": { "provider": "deepseek", "url": "https://api.deepseek.com/anthropic", "region": "", "models": { "opus": "deepseek-v4-pro", "sonnet": "deepseek-flash", "haiku": "deepseek-flash" }, "budget": 25 } })
}

impl Bench {
    fn new(accounts: &[Value], preferences: &Value) -> Self {
        Self::sized(accounts, preferences, (1200.0, 1400.0))
    }

    fn sized(accounts: &[Value], preferences: &Value, size: (f32, f32)) -> Self {
        let preferences = with(json!({ "language": "en", "accountFallback": true }), preferences);
        words::follow(preferences["language"].as_str());
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Accounts", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, sent };
        bench.hears(&json!({ "t": "hello", "sessions": [], "claude": { "found": true }, "preferences": preferences }));
        bench.accounts(accounts);
        bench.said();
        bench
    }

    fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.draw();
    }

    fn accounts(&mut self, accounts: &[Value]) {
        self.hears(&json!({ "t": "accounts", "accounts": accounts }));
    }

    /// The server is there again, with what it said before.
    fn back(&mut self) {
        self.hears(&json!({ "t": "hello", "sessions": [], "claude": { "found": true }, "preferences": { "language": "en" } }));
        self.said();
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn act(&mut self, act: impl FnOnce(&mut Snowkite, &mut Tx)) {
        self.rt.update(act);
        self.draw();
    }

    /// "Add an account" is pressed in the settings.
    fn adds(&mut self) {
        self.act(|app, _| app.settings.adding = true);
    }

    fn there(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn at(&self, key: &str) -> (f32, f32) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("no {key} in {}", self.rt.accessibility_json())).0;
        (x + w / 2.0, y + h / 2.0)
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn drag(&mut self, key: &str, onto: &str) {
        self.drag_to(key, onto, 0.5);
    }

    /// Lets it go at `part` of the height of the other.
    fn drag_to(&mut self, key: &str, onto: &str, part: f32) {
        let (x, y) = self.at(key);
        let [_, top, _, height] = self.rt.presented(onto).expect("a target").0;
        let to = top + height * part;
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        for part in [0.3, 0.6, 1.0] {
            self.rt.pointer_move(x, y + (to - y) * part);
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.pointer_up(x, to);
        self.draw();
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.press(key, Mods::default());
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    /// What was typed in a field takes the place of what it had.
    fn writes(&mut self, key: &str, words: &str) {
        self.click(key);
        let all = if cfg!(target_os = "macos") { Mods { cmd: true, ..Mods::default() } } else { Mods { ctrl: true, ..Mods::default() } };
        self.press(Key::Text("a".into()), all);
        if words.is_empty() {
            self.key(Key::Backspace);
        }
        self.types(words);
    }

    fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.act(move |_, tx| tx.focus(key, true));
    }

    fn focused(&self) -> Option<&str> {
        self.rt.presented_focus_key()
    }

    fn said(&mut self) -> Vec<Value> {
        self.sent.try_iter().map(|one| serde_json::from_str(&one).expect("a message")).collect()
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn reads(&self, words: &str) -> bool {
        self.tree().contains(words)
    }

    /// The rows whose key starts so, from top to bottom.
    fn order(&self, start: &str) -> Vec<String> {
        let mut found: Vec<_> = self.rt.elements().into_iter().filter(|one| !one.exiting && one.key.as_deref().is_some_and(|key| key.starts_with(start))).collect();
        found.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        found.into_iter().filter_map(|one| one.key).filter(|key| !["-name", "-amount"].iter().any(|end| key.ends_with(end))).map(|key| key[start.len()..].to_owned()).collect()
    }
}

/// Signed in as far as Claude Code knows, but Claude refuses it.
fn refused(account: Value) -> Value {
    with(account, &json!({ "expired": true }))
}

fn preferences(said: &[Value]) -> Vec<&Value> {
    said.iter().filter(|one| one["t"] == "preferences").map(|one| &one["preferences"]).collect()
}

// the switch in the header

#[test]
fn the_switch_is_there_only_with_a_choice_to_make() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    assert!(!bench.there("account-switcher"));
    assert!(!several(&bench.rt.state));
    bench.accounts(&[main_account(), work()]);
    assert!(bench.there("account-switcher"));
    assert!(several(&bench.rt.state));
    bench.accounts(&[main_account()]);
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready" } }));
    assert!(bench.there("account-switcher"), "an agent is a choice too");
}

#[test]
fn the_switch_changes_the_account_of_new_sessions() {
    let mut bench = Bench::new(&[main_account(), work(), paid()], &json!({}));
    assert!(bench.reads("Account for new sessions: Main account · 5 h 42 % · week 93 %"));
    bench.click("account-switcher");
    assert!(bench.there("accounts-usage-menu"));
    assert_eq!(bench.order("usage-row-"), ["main", "work", "deep"], "the one in use first");
    assert!(bench.reads("$12.50 this month of $25.00"), "{}", bench.tree());
    bench.click("usage-row-work");
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "defaultAccount": "work" } })]);
    assert!(!bench.there("accounts-usage-menu"));
}

#[test]
fn the_switch_goes_to_an_agent_and_back_to_claude() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({ "defaultProvider": "codex" }));
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready", "gemini": "signedOut" } }));
    assert!(bench.reads("Account for new sessions: Codex"));
    bench.click("account-switcher");
    assert_eq!(bench.order("usage-row-"), ["agent-codex", "main", "work", "agent-gemini"], "the one in use first, who is signed out last");
    bench.click("usage-row-agent-gemini");
    assert!(bench.said().is_empty() && bench.there("accounts-usage-menu"), "signed out: no choice");
    bench.click("usage-row-work");
    assert_eq!(preferences(&bench.said()), [&json!({ "defaultAccount": "work", "defaultProvider": "claude" })]);
    bench.click("account-switcher");
    bench.click("usage-row-agent-codex");
    assert_eq!(preferences(&bench.said()), [&json!({ "defaultProvider": "codex" })]);
}

#[test]
fn the_menu_works_from_the_keyboard() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({}));
    bench.focus("account-switcher");
    bench.key(Key::Enter);
    assert_eq!(bench.focused(), Some("usage-row-main"));
    bench.key(Key::Down);
    assert_eq!(bench.focused(), Some("usage-row-work"));
    assert!(bench.there("accounts-usage-card"), "what the row has no room for");
    bench.key(Key::End);
    assert_eq!(bench.focused(), Some("usage-manage"));
    bench.key(Key::Down);
    assert_eq!(bench.focused(), Some("usage-row-main"), "around");
    bench.key(Key::Escape);
    assert!(!bench.there("accounts-usage-menu"));
    assert_eq!(bench.focused(), Some("account-switcher"));
    bench.key(Key::Enter);
    bench.key(Key::Up);
    bench.key(Key::Enter);
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.settings_open && !ui.usage_open);
}

#[test]
fn a_press_elsewhere_closes_the_menu() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({}));
    bench.click("account-switcher");
    bench.rt.pointer_down(1190.0, 1390.0);
    bench.rt.pointer_up(1190.0, 1390.0);
    bench.draw();
    assert!(!bench.there("accounts-usage-menu"));
    bench.click("account-switcher");
    bench.click("account-switcher");
    assert!(!bench.there("accounts-usage-menu"), "its own button closes it");
}

fn an_amount_fits(language: &str) {
    let long = with(
        paid(),
        &json!({ "name": "An account with quite a long name", "spent": 1234.56, "uncounted": ["qwen3-coder"], "api": with(paid()["api"].clone(), &json!({ "budget": 100_000 })) }),
    );
    for width in [1440.0, 900.0] {
        let mut bench = Bench::sized(&[main_account(), work(), long.clone()], &json!({ "language": language, "defaultAccount": "deep" }), (width, 900.0));
        let inside = |bench: &Bench, inner: &str, outer: &str| {
            let ([x, _, w, _], [ox, _, ow, _]) = (bench.rt.presented(inner).expect(inner).0, bench.rt.presented(outer).expect(outer).0);
            assert!(w > 0.0 && x >= ox - 0.5 && x + w <= ox + ow + 0.5, "{inner} in {outer}, {language} {width}");
        };
        inside(&bench, "account-deep-usage", "account-deep");
        bench.click("account-switcher");
        for part in ["name", "amount"] {
            inside(&bench, &format!("usage-row-deep-{part}"), "usage-row-deep");
        }
        let ([x, _, w, _], [amount, ..]) = (bench.rt.presented("usage-row-deep-name").expect("a name").0, bench.rt.presented("usage-row-deep-amount").expect("an amount").0);
        assert!(w >= 80.0 && x + w <= amount, "the amount leaves the name its room");
        assert!(bench.reads(t().common.accounts.some_uncounted));
    }
}

#[test]
fn an_amount_fits_everywhere_in_english() {
    an_amount_fits("en");
}

#[test]
#[ignore = "the language is one for all the tests of a process: run by the next one, alone"]
fn alone_in_french() {
    an_amount_fits("fr");
}

#[test]
fn an_amount_fits_everywhere_in_french() {
    let mut alone = std::process::Command::new(std::env::current_exe().expect("the tests"));
    let ended = alone.args(["--ignored", "--exact", "screens::accounts::claude::tests::alone_in_french"]).output().expect("a run");
    let said = String::from_utf8_lossy(&ended.stdout);
    assert!(ended.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&ended.stderr));
}

// the settings

#[test]
fn the_accounts_are_listed_with_what_they_used() {
    let out = with(work(), &json!({ "id": "out", "name": "Old", "loggedIn": false, "email": null }));
    let mut bench = Bench::new(&[paid(), main_account(), out, work()], &json!({ "defaultAccount": "work" }));
    bench.hears(&json!({ "t": "session", "session": { "id": "a", "name": "a", "account": "work", "state": "wait", "cwd": "/code/app", "createdAt": 1 } }));
    let rows: Vec<String> = bench.order("account-").into_iter().filter(|key| ["main", "work", "deep", "out"].contains(&key.as_str())).collect();
    assert_eq!(rows, ["work", "main", "out", "deep"], "the default one first, the others in the order they take over, a key last");
    for said in [
        "Pro plan · work@example.com · 1 session",
        "Max plan · me@example.com",
        "Not signed in",
        "API key · pay as you go",
        "Almost at the limit",
        "No usage yet",
        "$12.50",
        "of $25.00",
    ] {
        assert!(bench.reads(said), "{said}");
    }
}

#[test]
fn an_account_is_renamed_coloured_and_made_the_default() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({}));
    bench.click("account-work-more");
    bench.click("account-work-color-violet");
    assert_eq!(bench.said(), [json!({ "t": "accountColor", "id": "work", "color": "violet" })]);
    bench.click("account-work-default");
    assert_eq!(bench.said(), [json!({ "t": "preferences", "preferences": { "defaultAccount": "work", "defaultProvider": "claude" } })]);
    bench.click("account-work-more");
    bench.click("account-work-rename");
    assert_eq!(bench.focused(), Some("account-rename"));
    bench.writes("account-rename", "Office");
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "renameAccount", "id": "work", "name": "Office" })]);
    bench.click("account-main-more");
    bench.click("account-main-rename");
    bench.types("Me");
    bench.key(Key::Escape);
    assert!(bench.said().is_empty() && !bench.there("account-rename"), "Escape gives it up");
}

#[test]
fn a_name_that_cannot_leave_stays_in_its_field() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({}));
    bench.click("account-work-more");
    bench.click("account-work-rename");
    bench.writes("account-rename", "Office");
    bench.act(|app, tx| app.hear(News::Gone, tx));
    bench.key(Key::Enter);
    assert!(bench.there("account-rename"), "nothing is lost");
    assert_eq!(bench.rt.state.claude.rename_text(), "Office");
    bench.back();
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "renameAccount", "id": "work", "name": "Office" })]);
}

#[test]
fn an_account_is_removed_only_once_confirmed() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({}));
    bench.click("account-work-more");
    bench.click("account-work-remove");
    assert!(bench.said().is_empty() && bench.reads("Yes, remove"));
    bench.key(Key::Escape);
    bench.click("account-work-more");
    assert!(!bench.reads("Yes, remove"), "asked again");
    bench.click("account-work-remove");
    bench.click("account-work-remove");
    assert_eq!(bench.said(), [json!({ "t": "removeAccount", "id": "work" })]);
    bench.click("account-main-more");
    assert!(!bench.there("account-main-remove"), "the main one stays");
}

#[test]
fn a_menu_goes_with_its_account() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({}));
    bench.click("account-work-more");
    bench.accounts(&[main_account()]);
    assert!(!bench.there("account-work-menu"));
    bench.accounts(&[main_account(), work()]);
    assert!(!bench.there("account-work-menu"), "nothing opens by itself");
}

#[test]
fn another_email_waits_for_a_yes() {
    let moved = with(work(), &json!({ "pinnedEmail": "before@example.com" }));
    let mut bench = Bench::new(&[main_account(), moved], &json!({}));
    assert!(bench.reads("Signed in as work@example.com instead of before@example.com"));
    bench.click("account-work-confirm");
    assert_eq!(bench.said(), [json!({ "t": "confirmAccount", "id": "work" })]);
}

// a sign-in, from start to end

#[test]
fn a_subscription_is_added_signed_in_and_signed_out() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    bench.adds();
    assert!(bench.reads("Add an account or an agent"));
    bench.click("add-subscription");
    assert_eq!(bench.focused(), Some("account-name"));
    bench.key(Key::Enter);
    assert!(bench.said().is_empty(), "no name yet");
    bench.types("Work");
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "addAccount", "name": "Work" })]);
    assert!(!bench.there("account-name"));

    let out = with(work(), &json!({ "loggedIn": false, "email": null, "plan": null }));
    bench.accounts(&[main_account(), with(out.clone(), &json!({ "busy": "login" }))]);
    assert!(bench.reads("Signing in in the browser"));
    bench.click("account-work-more");
    bench.click("account-work-remove");
    assert!(bench.said().is_empty(), "it waits for the browser");
    bench.click("account-work-login");
    assert_eq!(bench.said(), [json!({ "t": "accountLogin", "id": "work" })], "the page may have been closed");
    bench.key(Key::Escape);
    // given up, or refused in the browser
    bench.accounts(&[main_account(), with(out, &json!({ "failed": "Login was cancelled" }))]);
    assert!(bench.reads("Login was cancelled") && bench.reads("Not signed in"));
    bench.click("account-work-more");
    bench.click("account-work-login");
    assert_eq!(bench.said(), [json!({ "t": "accountLogin", "id": "work" })]);
    bench.accounts(&[main_account(), work()]);
    assert!(bench.reads("Pro plan · work@example.com") && !bench.reads("Login was cancelled"));
}

#[test]
fn the_account_of_this_computer_signs_in_and_out() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    bench.hears(&json!({ "t": "claudeAccount", "account": { "loggedIn": true, "email": "me@example.com" } }));
    bench.click("account-main-more");
    bench.click("account-main-logout");
    assert!(bench.said().is_empty() && bench.reads("Log out of Claude Code?"));
    bench.key(Key::Escape);
    assert!(!bench.reads("Log out of Claude Code?") && bench.said().is_empty());
    bench.click("account-main-more");
    bench.click("account-main-logout");
    assert_eq!(bench.focused(), Some("logout-go"));
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "claudeLogout" })]);
    bench.accounts(&[with(main_account(), &json!({ "loggedIn": false }))]);
    bench.hears(&json!({ "t": "claudeAccount", "account": { "loggedIn": false } }));
    bench.click("account-main-more");
    assert!(!bench.there("account-main-logout"));
    bench.click("account-main-login");
    assert_eq!(bench.said(), [json!({ "t": "claudeLogin" })]);
    bench.hears(&json!({ "t": "claudeAccount", "account": { "loggedIn": false, "busy": "login" } }));
    bench.click("account-main-more");
    assert!(bench.reads("Waiting for the browser"));
    bench.click("account-main-login");
    assert!(bench.said().is_empty());
}

#[test]
fn an_account_claude_refuses_says_it_in_the_settings_with_its_button() {
    for width in [970.0, 1200.0] {
        let mut bench = Bench::sized(&[refused(main_account()), refused(work())], &json!({}), (width, 1400.0));
        bench.hears(&json!({ "t": "claudeAccount", "account": { "loggedIn": true, "email": "me@example.com" } }));
        assert!(bench.reads("work@example.com · Claude refuses its sign-in: sign in again"), "{}", bench.tree());
        assert!(!bench.reads("Pro plan") && !bench.reads("Almost at the limit") && !bench.reads("No usage yet"), "the button is there instead");
        let ([x, _, w, _], [more, ..]) = (bench.rt.presented("account-work-sign-in").expect("its button").0, bench.rt.presented("account-work-more").expect("its menu").0);
        assert!(w < 200.0 && (x + w <= more), "the button is as wide as its words: {x} {w} {more}");
        bench.focus("account-work-sign-in");
        bench.key(Key::Enter);
        assert_eq!(bench.said(), [json!({ "t": "accountLogin", "id": "work" })]);
        bench.click("account-main-sign-in");
        assert_eq!(bench.said(), [json!({ "t": "claudeLogin" })], "the account of this computer has its own sign-in");
        // the browser's page was closed: the button opens it again
        bench.accounts(&[refused(main_account()), with(refused(work()), &json!({ "busy": "login" }))]);
        assert!(!bench.rt.find_all_by_role("button", "Open the page again").is_empty(), "{}", bench.tree());
        bench.click("account-work-sign-in");
        assert_eq!(bench.said(), [json!({ "t": "accountLogin", "id": "work" })]);
        bench.accounts(&[main_account(), work()]);
        assert!(!bench.there("account-work-sign-in") && !bench.there("account-main-sign-in"));
        assert!(bench.reads("Pro plan · work@example.com") && bench.reads("42 %"));
    }
}

#[test]
fn an_account_never_signed_in_has_the_button_too_and_a_key_has_none() {
    let out = with(work(), &json!({ "loggedIn": false, "email": null }));
    let bench = Bench::new(&[main_account(), out, with(paid(), &json!({ "loggedIn": false }))], &json!({}));
    assert!(!bench.rt.find_all_by_role("button", "Sign in").is_empty(), "{}", bench.tree());
    assert!(!bench.there("account-deep-sign-in") && !bench.there("account-main-sign-in"));
}

#[test]
fn an_account_claude_refuses_is_no_choice_anywhere() {
    let mut bench = Bench::new(&[main_account(), refused(work())], &json!({}));
    bench.click("account-switcher");
    assert!(bench.reads("Work · Signed out"), "{}", bench.tree());
    bench.click("usage-row-work");
    assert!(bench.said().is_empty() && bench.there("accounts-usage-menu"), "greyed");
    bench.key(Key::Escape);
    bench.click("automata-account-trigger");
    assert!(bench.reads("Work, Signed out"), "{}", bench.tree());
    bench.click("automata-account-item-work");
    assert!(bench.said().is_empty() && bench.there("automata-account-menu"), "greyed");
    bench.key(Key::Escape);
    // the one in use says it on its button
    bench.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "defaultAccount": "work", "automataAccount": "work" } }));
    assert!(bench.reads("Account for new sessions: Work · Signed out"), "{}", bench.tree());
    assert!(bench.reads(": Work · Signed out") && bench.there("automata-account-trigger"));
}

#[test]
fn the_menu_of_an_account_signs_it_in_again_at_any_time() {
    let mut bench = Bench::new(&[main_account(), refused(work())], &json!({}));
    bench.click("account-work-more");
    assert!(!bench.there("account-work-default"), "it cannot be the default one");
    bench.click("account-work-login");
    assert_eq!(bench.said(), [json!({ "t": "accountLogin", "id": "work" })]);
    bench.accounts(&[main_account(), work()]);
    bench.click("account-work-more");
    assert!(bench.there("account-work-default") && bench.reads("Sign in again"), "signed in, it can sign in as another");
    bench.key(Key::Escape);
    bench.accounts(&[refused(main_account()), work()]);
    bench.hears(&json!({ "t": "claudeAccount", "account": { "loggedIn": true, "email": "me@example.com" } }));
    bench.click("account-main-more");
    assert!(!bench.rt.find_all_by_role("menuitem", "Log in").is_empty(), "not to switch: {}", bench.tree());
}

#[test]
fn a_session_of_another_computer_is_not_counted_on_an_account_of_this_one() {
    let mut bench = Bench::new(&[main_account(), work()], &json!({}));
    for (id, machine) in [("a", Value::Null), ("m:b", json!("m"))] {
        bench.hears(&json!({ "t": "session", "session": { "id": id, "name": id, "account": "work", "machine": machine, "state": "wait", "cwd": "/code/app", "createdAt": 1 } }));
    }
    assert!(bench.reads("work@example.com · 1 session"), "{}", bench.tree());
}

// a key account

#[test]
fn a_key_account_is_made_and_changed_without_its_key_shown() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    bench.adds();
    bench.click("add-api");
    bench.click("add-provider-deepseek");
    assert_eq!(bench.focused(), Some("account-key"));
    bench.click("account-submit");
    assert!(bench.said().is_empty(), "no key yet");
    bench.click("account-key");
    bench.types(KEY);
    assert!(!bench.reads(KEY), "what is typed is hidden");
    bench.writes("account-budget", "25.505");
    bench.click("account-submit");
    let said = bench.said();
    let api = json!({ "provider": "deepseek", "url": "https://api.deepseek.com/anthropic", "region": "", "models": { "opus": "deepseek-v4-pro", "sonnet": "deepseek-flash", "haiku": "deepseek-flash" }, "budget": 25.51 });
    assert_eq!(said, [json!({ "t": "addApiAccount", "name": "DeepSeek", "api": api, "key": KEY })]);
    assert_eq!(bench.rt.state.claude.key_text(), "", "it is kept nowhere");

    bench.accounts(&[main_account(), paid()]);
    bench.click("account-deep-more");
    bench.click("account-deep-edit");
    assert!(bench.reads("Edit Cheap"));
    assert_eq!(bench.rt.state.claude.key_text(), "");
    assert!(!bench.reads(KEY));
    bench.writes("account-budget", "");
    bench.click("account-submit");
    let said = bench.said();
    assert_eq!(said[0]["api"]["budget"], 0.0);
    assert_eq!((&said[0]["t"], &said[0]["id"], said[0].get("key")), (&json!("updateApiAccount"), &json!("deep"), None), "the key it has stays");
    bench.click("account-deep-more");
    bench.click("account-deep-edit");
    bench.click("account-key");
    bench.types(KEY);
    bench.click("account-submit");
    assert_eq!(bench.said()[0]["key"], KEY);
}

#[test]
fn what_was_typed_stays_when_it_cannot_leave() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    bench.adds();
    bench.click("add-api");
    bench.click("add-provider-anthropic");
    bench.types(KEY);
    bench.act(|app, tx| app.hear(News::Gone, tx));
    bench.click("account-submit");
    assert!(bench.there("account-key"));
    assert_eq!(bench.rt.state.claude.key_text(), KEY);
    assert!(!bench.rt.state.state.desk.ui().toasts.is_empty(), "and it is said");
    bench.back();
    bench.click("account-submit");
    assert_eq!(bench.said()[0]["key"], KEY);
    bench.adds();
    bench.click("add-api");
    bench.click("add-provider-anthropic");
    assert_eq!(bench.rt.state.claude.key_text(), "", "the next one starts empty");
}

#[test]
fn a_model_of_this_computer_needs_a_name_and_no_key() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    bench.adds();
    bench.click("add-api");
    bench.click("add-provider-ollama");
    assert!(!bench.there("account-key") && !bench.there("account-budget"));
    bench.click("account-submit");
    assert!(bench.said().is_empty());
    bench.click("account-model-opus");
    bench.types("qwen3-coder");
    bench.click("account-submit");
    let said = bench.said();
    assert_eq!(said[0]["api"]["models"], json!({ "opus": "qwen3-coder", "sonnet": "qwen3-coder", "haiku": "qwen3-coder" }));
    assert_eq!(said[0]["name"], "Ollama (on this computer)");
}

#[test]
fn an_address_of_ones_own_is_checked_and_back_leads_back() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    bench.adds();
    bench.click("add-api");
    bench.click("add-provider-custom");
    bench.types(KEY);
    bench.click("account-url");
    bench.types("http://example.com");
    bench.click("account-submit");
    assert!(bench.said().is_empty(), "not in the clear");
    bench.writes("account-url", "https://llm.example.org/v1/");
    bench.click("account-submit");
    assert_eq!(bench.said()[0]["api"]["url"], "https://llm.example.org/v1");
    bench.adds();
    bench.click("add-api");
    bench.click("add-provider-bedrock");
    bench.click("account-back");
    assert!(bench.there("add-provider-bedrock"));
    bench.click("account-back");
    assert!(bench.there("add-subscription"));
}

// who takes over

fn relaying() -> Bench {
    relaying_with(&json!({}))
}

fn relaying_with(more: &Value) -> Bench {
    let mut bench = Bench::new(&[main_account(), work(), paid()], &with(json!({ "providerFallbackOrder": ["claude", "account:work", "codex"] }), more));
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready", "gemini": "signedOut" } }));
    bench
}

fn order_of(said: &[Value]) -> Vec<String> {
    let order = preferences(said)[0]["providerFallbackOrder"].as_array().expect("an order").clone();
    order.iter().filter_map(Value::as_str).filter(|one| ["account:work", "codex", "gemini", "account:deep"].contains(one)).map(str::to_owned).collect()
}

/// The rows from top to bottom, accounts and agents.
fn listed(bench: &Bench) -> Vec<String> {
    let mut rows: Vec<_> = bench.rt.elements().into_iter().filter(|one| !one.exiting && one.role == "listitem").collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter().filter_map(|one| one.key).collect()
}

fn rank(bench: &Bench, row: &str) -> Option<String> {
    let key = format!("{row}-rank");
    bench.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(&key)).and_then(|one| one.text).filter(|text| !text.is_empty())
}

const ROWS: [&str; 5] = ["account-main", "account-work", "setting-agent-codex", "setting-agent-gemini", "account-deep"];

#[test]
fn accounts_and_agents_are_one_list_in_the_order_they_take_over() {
    let bench = relaying();
    assert_eq!(listed(&bench), ROWS);
    let ranks: Vec<_> = ROWS.iter().map(|row| rank(&bench, row)).collect();
    assert_eq!(ranks, [Some("1"), Some("2"), Some("3"), Some("4"), None].map(|rank| rank.map(str::to_owned)), "a key takes over once turned on");
    assert!(bench.reads("At the limit, the next one with Relay on takes over. Drag a row to change the order."));
    for name in ["Main account", "Work", "Codex", "Gemini", "Cheap"] {
        assert_eq!(bench.rt.find_all_by_role("switch", &format!("{name} takes over")).len(), 1, "{name}");
    }
}

#[test]
fn one_account_alone_has_no_rank_nor_switch() {
    let mut bench = Bench::new(&[main_account()], &json!({}));
    assert_eq!(listed(&bench), ["account-main"]);
    assert!(rank(&bench, "account-main").is_none() && !bench.there("relay-claude-use") && !bench.reads("takes over"), "{}", bench.tree());
    bench.click("account-main-more");
    assert!(!bench.there("account-main-up") && !bench.there("account-main-down"));
    bench.key(Key::Escape);
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready" } }));
    assert_eq!(rank(&bench, "account-main").as_deref(), Some("1"), "an agent can take over too");
}

#[test]
fn the_default_one_stays_first_wherever_it_is_in_the_order() {
    let mut bench = relaying_with(&json!({ "defaultProvider": "codex" }));
    assert_eq!(listed(&bench)[0], "setting-agent-codex");
    assert_eq!(rank(&bench, "setting-agent-codex").as_deref(), Some("1"));
    bench.click("agent-codex-trigger");
    assert!(!bench.there("up") && !bench.there("down"), "it does not move");
    bench.key(Key::Escape);
    bench.drag("setting-agent-codex", "account-work");
    assert!(bench.said().is_empty());
}

#[test]
fn the_order_is_the_same_dragged_or_from_the_menu() {
    let mut bench = relaying();
    bench.click("agent-codex-trigger");
    bench.click("up");
    let by_menu = bench.said();
    assert_eq!(order_of(&by_menu), ["codex", "account:work", "gemini"]);
    // onto the top half of the one above
    bench.drag_to("setting-agent-codex", "account-work", 0.25);
    assert_eq!(bench.said(), by_menu);
    // onto the bottom half of the first: just after it, nothing goes above
    bench.drag_to("setting-agent-codex", "account-main", 0.1);
    assert_eq!(bench.said(), by_menu);
    bench.click("account-work-more");
    assert!(bench.rt.find_all_by_role("menuitem", "Move up").len() == 1, "{}", bench.tree());
    bench.click("account-work-up");
    assert!(bench.said().is_empty(), "already the first after the default one");
    bench.click("account-work-down");
    assert_eq!(order_of(&bench.said()), ["codex", "account:work", "gemini"]);
    bench.drag_to("account-work", "setting-agent-gemini", 0.75);
    assert_eq!(order_of(&bench.said()), ["codex", "gemini", "account:work"]);
    bench.drag_to("account-work", "setting-agent-codex", 0.25);
    assert!(bench.said().is_empty(), "where it was");
}

#[test]
fn the_order_changes_from_the_keyboard_alone() {
    let mut bench = relaying();
    bench.focus("account-work-more");
    bench.key(Key::Enter);
    for _ in 0..12 {
        if bench.focused() == Some("account-work-down") {
            break;
        }
        bench.key(Key::Down);
    }
    assert_eq!(bench.focused(), Some("account-work-down"));
    bench.key(Key::Enter);
    assert_eq!(order_of(&bench.said()), ["codex", "account:work", "gemini"]);
    assert_eq!(bench.focused(), Some("account-work-more"));
    bench.focus("relay-codex-use");
    bench.key(Key::Text(" ".into()));
    assert_eq!(preferences(&bench.said()), [&json!({ "relaysOff": ["codex"] })]);
}

#[test]
fn an_order_that_cannot_leave_changes_nothing_and_says_it() {
    let mut bench = relaying();
    bench.act(|app, tx| app.hear(News::Gone, tx));
    bench.drag_to("setting-agent-codex", "account-work", 0.25);
    bench.click("relay-codex-use");
    assert!(!bench.rt.state.state.desk.ui().toasts.is_empty());
    assert_eq!(listed(&bench), ROWS);
    bench.back();
    assert!(bench.said().is_empty(), "nothing goes by itself");
}

#[test]
fn an_account_claude_refuses_keeps_its_place_and_says_it() {
    let mut bench = relaying();
    bench.accounts(&[main_account(), refused(work()), paid()]);
    assert!(bench.there("account-work-sign-in") && bench.there("relay-account:work-use"), "{}", bench.tree());
    assert_eq!(listed(&bench), ROWS);
}

#[test]
fn a_drag_given_up_changes_nothing() {
    let mut bench = relaying();
    let ((x, y), (_, to)) = (bench.at("setting-agent-gemini"), bench.at("account-work"));
    let start = |bench: &mut Bench| {
        bench.rt.pointer_move(x, y);
        bench.rt.pointer_down(x, y);
        for part in [0.3, 0.6, 1.0] {
            bench.rt.pointer_move(x, y + (to - y) * part);
            bench.rt.frame(1.0 / 60.0);
        }
        assert!(bench.rt.state.claude.carries());
    };
    start(&mut bench);
    bench.key(Key::Escape);
    bench.rt.pointer_up(x, to);
    bench.draw();
    assert!(!bench.rt.state.claude.carries());
    start(&mut bench);
    bench.rt.window_focus(false);
    bench.draw();
    bench.rt.pointer_up(x, to);
    bench.rt.window_focus(true);
    bench.draw();
    assert!(!bench.rt.state.claude.carries());
    // gone while it is carried
    start(&mut bench);
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready" } }));
    assert!(!bench.rt.state.claude.carries());
    bench.rt.pointer_up(x, to);
    bench.draw();
    assert!(bench.said().is_empty());
}

#[test]
fn a_paid_account_takes_over_only_once_turned_on() {
    let mut bench = relaying();
    assert!(!bench.there("account-deep-up"));
    bench.click("relay-account:deep-use");
    let said = bench.said();
    assert_eq!(order_of(&said), ["account:work", "codex", "gemini", "account:deep"]);
    assert_eq!(preferences(&said)[0]["relaysOff"], json!([]));
    let kept = with(json!({ "language": "en", "accountFallback": true }), preferences(&said)[0]);
    bench.hears(&json!({ "t": "preferences", "preferences": kept }));
    assert_eq!(rank(&bench, "account-deep").as_deref(), Some("5"));
    bench.click("relay-account:deep-use");
    assert_eq!(preferences(&bench.said()), [&json!({ "relaysOff": ["account:deep"] })]);
}

#[test]
fn one_switched_off_has_no_rank_and_keeps_its_place() {
    let mut bench = relaying();
    bench.click("relay-account:work-use");
    assert_eq!(preferences(&bench.said()), [&json!({ "relaysOff": ["account:work"] })]);
    let mut bench = relaying_with(&json!({ "relaysOff": ["account:work", "gemini"] }));
    assert_eq!(listed(&bench), ROWS);
    assert!(rank(&bench, "account-work").is_none());
    assert_eq!(rank(&bench, "setting-agent-codex").as_deref(), Some("2"), "the next one takes its rank");
    bench.click("relay-account:work-use");
    assert_eq!(preferences(&bench.said()), [&json!({ "relaysOff": ["gemini"] })]);
}

#[test]
fn an_agent_turned_off_everywhere_has_neither_rank_nor_switch() {
    let bench = relaying_with(&json!({ "codexWorker": false }));
    assert!(bench.there("setting-agent-codex") && !bench.there("relay-codex-use"));
    assert!(rank(&bench, "setting-agent-codex").is_none());
}

#[test]
fn the_list_fits_every_width_the_settings_have() {
    let long = with(work(), &json!({ "name": "An account with quite a long name of its own", "quota": main_account()["quota"] }));
    for width in [600.0, 760.0, 970.0, 1440.0] {
        let mut bench = Bench::sized(&[main_account(), long.clone(), paid()], &json!({}), (width, 1400.0));
        bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready" } }));
        for id in ["main", "work", "deep"] {
            let [x, y, w, h] = bench.rt.presented(&format!("account-{id}")).expect("a row").0;
            for part in ["title", "more", "usage"] {
                let [px, py, pw, ph] = bench.rt.presented(&format!("account-{id}-{part}")).unwrap_or_else(|| panic!("{part}")).0;
                assert!(pw > 20.0 && ph > 0.0 && px >= x - 0.5 && px + pw <= x + w + 0.5 && py >= y - 0.5 && py + ph <= y + h + 0.5, "{part} of {id} at {width}");
            }
            let named = |text: &str| bench.rt.elements().into_iter().find(|one| one.text.as_deref() == Some(text)).expect(text).rect;
            assert!(
                named(["Main account", "An account with quite a long name of its own", "Cheap"][["main", "work", "deep"].iter().position(|one| *one == id).expect("one")])[2]
                    > 30.0,
                "the name of {id} at {width}"
            );
            let end = |part: &str| bench.rt.presented(&format!("account-{id}-{part}")).map(|(rect, ..)| rect).expect("a part");
            let ([tx, ty, tw, _], [ux, uy, ..]) = (end("title"), end("usage"));
            assert!(tx + tw <= ux || uy > ty + 20.0, "the name of {id} over what it used at {width}");
        }
    }
}

#[test]
fn what_happens_at_a_limit_is_chosen() {
    let mut bench = relaying();
    bench.click("account-fallback");
    assert_eq!(preferences(&bench.said()), [&json!({ "accountFallback": false })]);
    bench.click("provider-fallback");
    assert_eq!(preferences(&bench.said()), [&json!({ "providerFallback": true })]);
    bench.click("automata-account-trigger");
    bench.click("automata-account-item-work");
    assert_eq!(preferences(&bench.said()), [&json!({ "automataAccount": "work" })]);
    bench.click("automata-account-trigger");
    bench.click("automata-account-item-main");
    assert_eq!(preferences(&bench.said()), [&json!({ "automataAccount": "main" })], "the main one by its own name");
    bench.click("automata-account-trigger");
    bench.click("automata-account-item-inherit");
    assert_eq!(preferences(&bench.said()), [&json!({ "automataAccount": "" })]);
}

#[test]
fn who_can_take_a_stopped_session_is_the_first_that_is_free() {
    let mut bench = relaying();
    let session = |more: Value| json!({ "t": "session", "session": with(json!({ "id": "a", "name": "a", "state": "wait", "cwd": "/code/app", "createdAt": 1 }), &more) });
    bench.hears(&session(json!({})));
    let of = |bench: &Bench| {
        let stopped: Vec<_> = bench.rt.state.state.sessions().iter().collect();
        relays(&bench.rt.state, &stopped)
    };
    assert_eq!(of(&bench), ["codex"], "gemini is signed out, and it is on claude");
    bench.hears(&session(json!({ "provider": "codex" })));
    assert_eq!(of(&bench), ["claude"]);
    bench.accounts(&[with(main_account(), &json!({ "quota": { "fiveHour": 1.0, "resetsAt": null, "windows": [] } })), work()]);
    assert!(of(&bench).is_empty(), "claude is at its limit too");
}

#[test]
fn one_switched_off_does_not_take_a_stopped_session_back() {
    let mut bench = relaying_with(&json!({ "relaysOff": ["claude"] }));
    let mut of = |account: &str| {
        bench
            .hears(&json!({ "t": "session", "session": { "id": "a", "name": "a", "state": "wait", "cwd": "/code/app", "createdAt": 1, "provider": "codex", "account": account } }));
        relays(&bench.rt.state, &bench.rt.state.state.sessions().iter().collect::<Vec<_>>())
    };
    assert!(of("").is_empty(), "the main account is off");
    assert_eq!(of("work"), ["claude"], "the one it ran on is not");
}

#[test]
fn an_untrusted_session_goes_to_claude_only() {
    let mut bench = relaying();
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready", "gemini": "ready" } }));
    for (untrusted, wanted) in [(false, vec!["claude", "gemini"]), (true, vec!["claude"])] {
        bench.hears(
            &json!({ "t": "session", "session": { "id": "a", "name": "a", "state": "wait", "cwd": "/code/app", "createdAt": 1, "provider": "codex", "untrusted": untrusted } }),
        );
        let stopped: Vec<_> = bench.rt.state.state.sessions().iter().collect();
        assert_eq!(relays(&bench.rt.state, &stopped), wanted);
    }
}

// the menu of accounts other screens show

#[test]
fn two_menus_of_accounts_are_each_their_own() {
    fn two(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let field = |key: &str| AccountField { key: key.into(), value: "work".into(), heading: "Account".into(), ..AccountField::default() };
        let pick = |app: &mut Snowkite, id: &str, tx: &mut Tx| app.act(tx, |desk| desk.set_project(id));
        frame(|_, _| col(), app, cx).child(col().w(300.0).child(account_field(app, field("one"), pick, cx)).child(account_field(app, field("two"), pick, cx)))
    }
    let (outbox, _, _) = Outbox::kept();
    let mut rt = Runtime::new(Snowkite::new(outbox, unbounded().1, None, None), two, (500.0, 500.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let accounts = protocol::parse(&json!({ "t": "accounts", "accounts": [main_account(), work()] }).to_string()).expect("a message");
    rt.update(|app, tx| app.hear(News::Message(Box::new(accounts)), tx));
    let click = |rt: &mut Runtime<Snowkite>, key: &str| {
        rt.click(key);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    };
    rt.frame(1.0 / 60.0);
    click(&mut rt, "two-trigger");
    assert!(rt.presented("two-menu").is_some() && rt.presented("one-menu").is_none());
    click(&mut rt, "two-item-main");
    assert_eq!(rt.state.state.desk.ui().project, "");
    click(&mut rt, "one-trigger");
    click(&mut rt, "one-item-work");
    assert_eq!(rt.state.state.desk.ui().project, "work");
}
