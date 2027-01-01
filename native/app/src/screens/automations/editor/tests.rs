use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::words::{self, t};

use super::{Editor, TRY};
use crate::screens::automations::board::{self, Editing, Tab};
use crate::{Place, Snowkite};

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(Editor::view, app, cx)
}

struct Page {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

const NIGHTLY: &str = "trigger00001";
const HOOK: &str = "trigger00002";
const CHECKS: &str = "trigger00003";
/// Tall enough for the whole form.
const TALL: (f32, f32) = (1440.0, 5000.0);

fn with(mut value: Value, more: Value) -> Value {
    for (key, each) in more.as_object().expect("an object") {
        value[key] = each.clone();
    }
    value
}

/// What the page saves of an automation, made by its own functions (`parseTriggerInput` of `shared/triggers.ts`).
fn input(name: &str, more: Value) -> Value {
    let off = json!({ "plugins": [], "mcpServers": [], "claudeMd": [], "skills": [], "autoMemoryOff": false });
    with(
        json!({ "name": name, "cwd": "/work", "prompt": "", "kind": "cron", "cron": "0 8 * * 1-5", "enabled": true, "role": "", "model": "sonnet", "effort": "",
            "permissionMode": "acceptEdits", "remote": true, "browser": "", "account": "", "allowedTools": [], "mayStart": [], "launchChoices": false, "team": "",
            "messengers": [], "notifyDone": true, "maxCost": 0.0, "maxMinutes": 0, "catchUp": false, "once": false, "spawned": "close", "restrict": off }),
        more,
    )
}

fn trigger(id: &str, name: &str, more: Value) -> Value {
    with(with(input(name, json!({ "prompt": "Look at the logs" })), json!({ "id": id, "token": "made-up", "createdAt": 1 })), more)
}

fn three() -> Vec<Value> {
    let script = json!({ "command": "npm test", "minutes": 10, "keys": [], "cwd": "", "only": true });
    vec![
        trigger(NIGHTLY, "Nightly", json!({})),
        trigger(HOOK, "Incoming", json!({ "kind": "webhook", "cron": "" })),
        trigger(CHECKS, "Checks", json!({ "prompt": "", "script": script })),
    ]
}

impl Page {
    /// Three automations, their page open and no editor.
    fn new(size: (f32, f32)) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Automation", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut page = Self { rt, up, sent };
        page.hello();
        let team = json!({ "id": "team00000001", "createdAt": 1, "name": "Release", "cwd": "/work", "permissionMode": "auto", "lead": { "name": "Lena" }, "members": [] });
        page.hears(&json!({ "t": "teams", "state": { "teams": [team], "runs": [] } }));
        page.triggers(&three(), json!({}));
        page.rt.update(|app, tx| app.act(tx, |desk| desk.open_automata(true, None, None, false)));
        page.draw();
        page
    }

    fn editing(id: Option<&str>) -> Self {
        let mut page = Self::new(TALL);
        page.edit(id);
        page.said();
        page
    }

    fn edit(&mut self, id: Option<&str>) {
        self.rt.update(|app, _| board::edit(app, Some(Editing { id: id.map(str::to_owned), ..Editing::default() })));
        self.draw();
    }

    /// Shows the other part of the settings.
    fn show(&mut self, tab: Tab) {
        self.rt.update(|app, tx| board::show_tab(app, tab, tx));
        self.draw();
    }

    fn close(&mut self) {
        self.rt.update(|app, _| board::edit(app, None));
        self.draw();
    }

    fn hello(&mut self) {
        let preferences = json!({ "defaultFolder": "/work", "model": "sonnet", "permissionMode": "acceptEdits", "timeFormat": "24h" });
        self.hears(&json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": preferences }));
    }

    fn triggers(&mut self, triggers: &[Value], more: Value) {
        self.hears(&json!({ "t": "triggers", "state": with(json!({ "triggers": triggers, "runs": [], "hookBase": "http://127.0.0.1:1/hooks" }), more) }));
    }

    fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    /// The server is there again, with these automations.
    fn back(&mut self, triggers: &[Value]) {
        self.up.store(true, Ordering::SeqCst);
        self.hello();
        self.triggers(triggers, json!({}));
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    /// The time an editor waits before it saves.
    fn wait(&mut self) {
        self.rt.frame(0.6);
        self.draw();
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn click(&mut self, key: &str) {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("{key} is not drawn")).rect;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    /// Types in a field, at the end of what it has.
    fn types(&mut self, key: &str, words: &str) {
        self.click(key);
        self.rt.key(KeyEvent { key: Key::Down, mods: Mods { cmd: true, ..Mods::default() } });
        for letter in words.chars() {
            let key = if letter == '\n' { Key::Enter } else { Key::Text(letter.to_string()) };
            self.rt.key(KeyEvent { key, mods: Mods::default() });
        }
        self.draw();
    }

    /// Picks one of a list.
    fn picks(&mut self, list: &str, option: &str) {
        self.click(&format!("{list}-trigger"));
        self.click(&format!("{list}-option-{option}"));
    }

    /// What was sent since the last time, but the questions asked by itself.
    fn said(&self) -> Vec<Value> {
        let said = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("a message"));
        said.filter(|one| !["directories", "agentRoles", "seen", "preferences"].contains(&one["t"].as_str().unwrap_or_default())).collect()
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn toasts(&self) -> String {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect::<Vec<_>>().join("\n")
    }
}

#[test]
fn one_of_each_kind_is_saved_as_the_page_saves_it() {
    let mut page = Page::editing(None);
    page.types("auto-name", "Nightly");
    page.types("auto-prompt", "Read the logs");
    page.picks("auto-frequency", "days");
    for day in [2, 4, 5] {
        page.click(&format!("auto-day-{day}"));
    }
    page.picks("auto-hour", "9");
    page.picks("auto-minute", "30");
    page.click("auto-create");
    let nightly = input("Nightly", json!({ "prompt": "Read the logs", "cron": "30 9 * * 1,3" }));
    assert_eq!(page.said(), [json!({ "t": "saveTrigger", "trigger": nightly })]);

    let mut page = Page::editing(None);
    page.types("auto-name", "Incoming");
    page.types("auto-prompt", "Read it");
    page.click("auto-kind-webhook");
    assert!(page.tree().contains(t().automata.triggers.hook_after_create));
    page.click("auto-create");
    let hook = input("Incoming", json!({ "prompt": "Read it", "kind": "webhook", "cron": "" }));
    assert_eq!(page.said(), [json!({ "t": "saveTrigger", "trigger": hook })]);

    let mut page = Page::editing(None);
    page.types("auto-name", "Checks");
    page.picks("auto-launches", ":script");
    assert!(!page.there("auto-prompt") && !page.there("auto-model-trigger"), "a script alone has no session to set up");
    page.types("auto-script-command", "npm test");
    page.types("auto-script-keys", "GITHUB_TOKEN\n");
    page.click("auto-create");
    let checks = input("Checks", json!({ "script": { "command": "npm test", "minutes": 10, "keys": ["GITHUB_TOKEN"], "cwd": "", "only": true } }));
    assert_eq!(page.said(), [json!({ "t": "saveTrigger", "trigger": checks })]);

    let mut page = Page::editing(None);
    page.types("auto-name", "Release");
    page.picks("auto-launches", "team00000001");
    page.types("auto-prompt", "Ship it");
    page.show(Tab::Advanced);
    page.click("auto-condition");
    page.types("auto-script-command", "git diff --quiet");
    page.click("auto-give");
    page.click("auto-create");
    let script = json!({ "command": "git diff --quiet", "minutes": 10, "keys": [], "cwd": "/work", "give": true });
    let release = input("Release", json!({ "prompt": "Ship it", "team": "team00000001", "script": script }));
    assert_eq!(page.said(), [json!({ "t": "saveTrigger", "trigger": release })]);
}

#[test]
fn what_is_wrong_is_said_in_place_and_what_was_typed_stays() {
    let errors = &t().automata.triggers.errors;
    let mut page = Page::editing(None);
    let errors = if words::language() == "en" { &t().automata.triggers.errors } else { errors };
    page.types("auto-prompt", "Read the logs");
    page.click("auto-create");
    assert!(page.said().is_empty() && page.tree().contains(errors.name));
    page.types("auto-name", "Nightly");
    assert!(!page.tree().contains(errors.name), "said until it changes");

    page.picks("auto-frequency", "custom");
    page.types("auto-cron", " x");
    assert!(page.tree().contains(t().automata.triggers.fields.schedule_hint));
    page.click("auto-create");
    assert!(page.said().is_empty() && page.tree().contains(errors.cron));
    page.picks("auto-frequency", "daily");

    // the server alone knows that the folder is gone
    page.click("auto-create");
    assert_eq!(page.said().len(), 1);
    page.click("auto-create");
    assert!(page.said().is_empty(), "asked once");
    page.hears(&json!({ "t": "triggerError", "error": "folder" }));
    assert!(page.tree().contains(errors.folder));
    let draft = &page.rt.state.editor.draft().expect("the draft").input;
    assert_eq!((draft.name.as_str(), draft.prompt.as_str()), ("Nightly", "Read the logs"));
    page.click("auto-create");
    assert_eq!(page.said().len(), 1, "it can be asked again");
}

#[test]
fn a_change_is_saved_by_itself_and_one_refused_is_not_said_saved() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.types("auto-name", " run");
    assert!(page.said().is_empty(), "not while it is typed");
    page.wait();
    let saved = page.said();
    assert_eq!((saved.len(), &saved[0]["id"], &saved[0]["trigger"]["name"]), (1, &json!(NIGHTLY), &json!("Nightly run")));

    page.hears(&json!({ "t": "triggerError", "error": "folder" }));
    assert!(page.tree().contains(t().automata.triggers.errors.folder) && !page.tree().contains(t().common.save.saved));
    page.close();
    assert!(page.toasts().contains(t().session.explorer.unsaved));
    page.edit(Some(NIGHTLY));
    assert_eq!(page.rt.state.editor.draft().expect("kept").input.name, "Nightly run");
}

#[test]
fn the_tools_its_runs_start_without_are_saved_and_taken_back() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.show(Tab::Advanced);
    page.types("auto-tools-off", "Workflow\nCronCreate");
    page.wait();
    assert_eq!(page.said()[0]["trigger"]["restrict"]["tools"], json!(["Workflow", "CronCreate"]));
    assert!(page.tree().contains(&(t().automata.board.editor.off)(2.0)), "counted: {}", page.tree());
    page.click("auto-tools-off");
    page.rt.key(KeyEvent { key: Key::Text("a".into()), mods: Mods { cmd: true, ..Mods::default() } });
    page.key(Key::Backspace);
    page.wait();
    let saved = page.said();
    assert_eq!((saved.len(), saved[0]["trigger"]["restrict"].get("tools")), (1, None));
}

#[test]
fn a_change_that_cannot_be_saved_yet_is_kept() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.cut();
    page.types("auto-name", "!");
    page.wait();
    assert!(page.said().is_empty() && page.tree().contains(t().settings.no_server));
    page.close();
    assert!(page.toasts().contains(t().session.explorer.unsaved));

    // it is sent once the server said what it has, and not before
    page.up.store(true, Ordering::SeqCst);
    page.hello();
    page.wait();
    assert_eq!(page.said(), [] as [Value; 0]);
    page.triggers(&three(), json!({}));
    page.wait();
    let saved = page.said();
    assert_eq!((saved.len(), &saved[0]["trigger"]["name"]), (1, &json!("Nightly!")));
    let mut now = three();
    now[0]["name"] = json!("Nightly!");
    page.triggers(&now, json!({}));
    assert!(page.rt.state.editor.drafts.is_empty(), "saved: nothing is left of it");
}

#[test]
fn a_change_left_half_way_is_sent_as_the_editor_closes() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.types("auto-name", "!");
    page.close();
    assert_eq!(page.said()[0]["trigger"]["name"], "Nightly!");
    page.hears(&json!({ "t": "triggerError", "error": "folder" }));
    assert!(page.toasts().contains(t().session.explorer.unsaved), "refused once closed: it is said");
    page.edit(Some(NIGHTLY));
    assert_eq!(page.rt.state.editor.draft().expect("kept").input.name, "Nightly!");
}

#[test]
fn a_version_saved_elsewhere_takes_the_place_of_the_draft_but_a_pause_does_not() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.types("auto-name", "!");
    let mut now = three();
    now[0]["enabled"] = json!(false);
    page.triggers(&now, json!({}));
    page.wait();
    let saved = page.said();
    assert_eq!((&saved[0]["trigger"]["name"], &saved[0]["trigger"]["enabled"]), (&json!("Nightly!"), &json!(false)));
    now[0]["name"] = json!("Nightly!");
    page.triggers(&now, json!({}));

    page.types("auto-name", "?");
    now[0]["prompt"] = json!("Written by a session");
    page.triggers(&now, json!({}));
    let draft = &page.rt.state.editor.draft().expect("the draft").input;
    assert_eq!((draft.name.as_str(), draft.prompt.as_str()), ("Nightly!", "Written by a session"));
    assert!(page.toasts().contains(t().session.explorer.unsaved));
    page.wait();
    assert!(page.said().is_empty(), "nothing is written over it");
}

#[test]
fn a_new_one_is_kept_until_it_is_created_or_given_up() {
    let mut page = Page::editing(None);
    page.types("auto-name", "Mine");
    page.close();
    page.edit(None);
    assert_eq!(page.rt.state.editor.draft().expect("kept").input.name, "Mine");
    page.click("auto-cancel");
    page.edit(None);
    assert_eq!(page.rt.state.editor.draft().expect("a new one").input.name, "");

    // cut after it was asked: the server made it, or not
    page.types("auto-name", "Mine");
    page.types("auto-prompt", "Go");
    page.click("auto-create");
    page.cut();
    page.back(&three());
    assert_eq!(page.rt.state.editor.draft().expect("not made").input.name, "Mine");
    page.said();
    page.click("auto-create");
    assert_eq!(page.said().len(), 1);
    let mut four = three();
    four.push(trigger("trigger00004", "Mine", json!({})));
    page.triggers(&four, json!({}));
    assert!(page.rt.state.editor.drafts.is_empty());
}

#[test]
fn the_value_of_a_key_is_gone_once_saved() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.show(Tab::Advanced);
    page.types("auto-key-name-0", "GITHUB_TOKEN");
    page.types("auto-key-value-0", "made-up-value");
    assert!(!page.tree().contains("made-up-value"), "never read out");
    page.click("auto-keys-save");
    assert_eq!(page.said(), [json!({ "t": "triggerKeys", "id": NIGHTLY, "entries": [{ "name": "GITHUB_TOKEN", "value": "made-up-value" }] })]);
    page.triggers(&three(), json!({ "keys": { NIGHTLY: ["GITHUB_TOKEN"] } }));
    assert!(page.there("auto-key-held-GITHUB_TOKEN"));
    assert!(page.rt.state.editor.ui.keys.len() == 1 && !page.there("auto-key-remove-0"), "one empty row is left");
    page.click("auto-key-forget-GITHUB_TOKEN");
    assert!(page.said().is_empty(), "it asks first");
    page.click("sure-yes");
    assert_eq!(page.said(), [json!({ "t": "forgetTriggerKey", "id": NIGHTLY, "name": "GITHUB_TOKEN" })]);

    page.cut();
    page.types("auto-key-name-0", "OTHER");
    page.types("auto-key-value-0", "x");
    page.click("auto-keys-save");
    assert!(page.said().is_empty() && !page.toasts().is_empty());
    assert!(page.there("auto-key-value-0") && page.tree().contains("OTHER"), "not sent: the row stays");
}

/// The keys of the vault: two for everywhere, one of them unreadable, one of the project of the automations, and one of
/// another.
fn vault(storage: &str) -> Value {
    let key = |id: &str, name: &str, scope: &str, more: Value| with(json!({ "id": id, "name": name, "scope": scope, "usedIn": [] }), more);
    let keys = [
        key("k1", "SHOP_KEY", "all", json!({})),
        key("k2", "WORK_KEY", "project", json!({ "owner": "/work" })),
        key("k3", "OTHER_KEY", "project", json!({ "owner": "/elsewhere" })),
        key("k4", "SHUT_KEY", "all", json!({ "unreadable": true })),
    ];
    json!({ "t": "keys", "state": { "storage": storage, "keys": keys } })
}

fn linked(name: &str, scope: &str, more: Value) -> Value {
    with(json!({ "name": name, "scope": scope }), more)
}

#[test]
fn a_saved_key_is_linked_and_taken_back() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.show(Tab::Advanced);
    let fields = &t().automata.triggers.fields;
    page.hears(&vault("keychain"));
    let held = json!({ NIGHTLY: ["WORK_KEY"] });
    page.triggers(&three(), json!({ "projects": { NIGHTLY: "/work" }, "keys": held }));
    page.click("auto-keys-pick");
    assert!(page.tree().contains(fields.pick_hint) && page.tree().contains(fields.pick_close));
    assert!(page.there("auto-saved-key-k1") && page.there("auto-saved-key-k2"));
    assert!(!page.there("auto-saved-key-k3"), "of another project");
    assert!(!page.there("auto-saved-key-k4"), "it cannot be read");
    assert!(page.tree().contains(&format!("WORK_KEY work, {}", fields.pick_replaces)));

    // from the keyboard: the first one is after the button
    page.key(Key::Tab);
    page.key(Key::Enter);
    assert_eq!(page.said(), [json!({ "t": "linkTriggerKeys", "id": NIGHTLY, "keys": ["k1"] })]);
    let links = json!({ NIGHTLY: [linked("SHOP_KEY", "all", json!({}))] });
    page.triggers(&three(), json!({ "projects": { NIGHTLY: "/work" }, "keys": held, "links": links }));
    assert!(page.there("auto-key-link-SHOP_KEY") && page.there("auto-key-held-WORK_KEY"));
    assert!(page.tree().contains(t().settings.keys.everywhere) && page.tree().contains(&(fields.unlink)("SHOP_KEY")));
    page.key(Key::Enter);
    let back = json!({ "t": "forgetTriggerKey", "id": NIGHTLY, "name": "SHOP_KEY" });
    assert_eq!(page.said(), std::slice::from_ref(&back), "pressed again, it takes it back");
    page.click("auto-key-forget-SHOP_KEY");
    assert_eq!(page.said(), [back]);

    page.cut();
    page.click("auto-saved-key-k2");
    assert!(page.said().is_empty() && !page.toasts().is_empty(), "not sent: it is said");
}

#[test]
fn a_linked_key_that_no_longer_works_says_why() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.show(Tab::Advanced);
    let fields = &t().automata.triggers.fields;
    let links = [
        linked("SHOP_KEY", "all", json!({ "problem": "gone" })),
        linked("SHUT_KEY", "all", json!({ "problem": "unreadable" })),
        linked("OTHER_KEY", "project", json!({ "project": "/elsewhere", "problem": "otherProject" })),
        linked("WORK_KEY", "project", json!({ "project": "/work" })),
    ];
    page.triggers(&three(), json!({ "links": { NIGHTLY: links } }));
    let tree = page.tree();
    for why in [fields.link_problems.gone, fields.link_problems.unreadable, fields.link_problems.other_project] {
        assert!(tree.contains(why), "{why}");
    }
    assert!(tree.contains(&(fields.link_broken)(&["SHOP_KEY", "SHUT_KEY", "OTHER_KEY"].map(str::to_owned))), "the one that works is not named");
    page.triggers(&three(), json!({ "links": { NIGHTLY: [linked("WORK_KEY", "project", json!({ "project": "/work" }))] } }));
    assert!(!page.there("auto-keys-broken") && page.there("auto-key-link-WORK_KEY"));
}

#[test]
fn a_saved_key_is_chosen_only_where_the_vault_lasts() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.show(Tab::Advanced);
    assert!(!page.there("auto-keys-pick"), "the keys are not said yet");
    page.hears(&vault("memory"));
    assert!(!page.there("auto-keys-pick"));
    page.hears(&vault("keychain"));
    page.click("auto-keys-pick");
    page.hears(&vault("memory"));
    assert!(!page.there("auto-keys-pick") && !page.there("auto-saved-key-k1"), "nor is a list left open");

    page.hears(&json!({ "t": "keys", "state": { "storage": "keychain", "keys": [] } }));
    assert!(page.tree().contains(t().automata.triggers.fields.pick_none));
    page.click("auto-keys-manage");
    let ui = page.rt.state.state.desk.ui();
    assert!(ui.settings_open && !ui.automata_open);
}

#[test]
fn a_script_alone_has_its_keys_and_no_session_to_set_up() {
    let mut page = Page::editing(Some(CHECKS));
    page.show(Tab::Advanced);
    page.triggers(&three(), json!({ "keys": { CHECKS: ["PASTED"] }, "links": { CHECKS: [linked("SHOP_KEY", "all", json!({}))] } }));
    assert!(page.there("auto-key-link-SHOP_KEY") && page.there("auto-key-held-PASTED"));
    for row in ["setting-role", "setting-rules", "setting-max-cost", "setting-plugins-off", "setting-condition"] {
        assert!(!page.there(row), "{row}");
    }
}

/// What a webhook call may choose is only of the agents of a pipeline.
#[test]
fn a_call_may_choose_only_for_a_pipeline() {
    let mut page = Page::editing(Some(HOOK));
    page.show(Tab::Advanced);
    assert!(!page.there("auto-launch-choices"));
    page.show(Tab::Settings);
    page.picks("auto-launches", "team00000001");
    page.show(Tab::Advanced);
    page.click("auto-launch-choices");
    page.wait();
    assert_eq!(page.said().pop().expect("a save")["trigger"]["launchChoices"], json!(true));
}

/// Nobody has to choose an agent: a new one works on the one the user works with.
#[test]
fn a_new_one_works_on_the_usual_agent() {
    let mut page = Page::new(TALL);
    page.hears(
        &json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": { "defaultProvider": "codex", "model": "sonnet" }, "workerStatus": { "codex": "ready" } }),
    );
    page.edit(None);
    let input = &page.rt.state.editor.draft().expect("a draft").input;
    assert_eq!((input.provider.as_deref(), input.model.as_str(), input.remote), (Some("codex"), "", false));
}

#[test]
fn an_automation_wears_its_light_but_a_script_does_not() {
    let light = |id: &str| format!("auto-light-{id}");
    let mut page = Page::editing(Some(NIGHTLY));
    assert!(page.there(&light(NIGHTLY)));
    page.edit(Some(CHECKS));
    assert!(!page.there(&light(CHECKS)));
}

#[test]
fn a_webhook_shows_its_address_and_is_tried() {
    let mut page = Page::editing(Some(HOOK));
    assert!(page.tree().contains("http://127.0.0.1:1/hooks/trigger00002/made-up"));
    page.click("auto-test");
    assert_eq!(page.said(), [json!({ "t": "runTrigger", "id": HOOK, "test": true, "body": "{ \"test\": true }" })]);
    page.click("auto-hook-public");
    assert!(page.rt.state.state.desk.ui().settings_open && !page.rt.state.state.desk.ui().automata_open);

    let mut page = Page::new((1440.0, 700.0));
    page.rt.update(|app, _| board::edit(app, Some(Editing { id: Some(HOOK.to_owned()), test: true, ..Editing::default() })));
    page.wait();
    let [_, y, ..] = page.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(TRY)).expect("the body").rect;
    assert!((0.0..700.0).contains(&y), "brought into view, at {y}");
}

#[test]
fn rules_and_what_it_may_start_are_picked_or_typed() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.show(Tab::Advanced);
    page.click("auto-preset-push");
    page.types("auto-rules", "\nEdit");
    page.click(&format!("auto-may-start-{HOOK}"));
    page.wait();
    let saved = page.said().pop().expect("a save");
    assert_eq!((&saved["trigger"]["allowedTools"], &saved["trigger"]["mayStart"]), (&json!(["Bash(git push *)", "Edit"]), &json!([HOOK])));
    page.click("auto-preset-push");
    page.types("auto-rules", "\nRead");
    page.wait();
    assert_eq!(page.said().pop().expect("a save")["trigger"]["allowedTools"], json!(["Edit", "Read"]), "the field says what the shortcut took");

    // an arrow in a number
    page.click("auto-max-minutes");
    page.key(Key::Up);
    page.key(Key::Up);
    page.wait();
    assert_eq!(page.said().pop().expect("a save")["trigger"]["maxMinutes"], 10);
}

#[test]
fn a_version_is_put_back_and_a_deletion_asked_twice() {
    let mut page = Page::editing(Some(NIGHTLY));
    page.show(Tab::Advanced);
    let old = input("Nightly", json!({ "prompt": "The first words" }));
    page.triggers(&three(), json!({ "history": { NIGHTLY: [{ "at": 5, "by": { "kind": "session", "name": "Ada" }, "input": old }] } }));
    assert!(page.tree().contains("Ada") && !page.tree().contains("The first words"));
    page.click("auto-previous-5");
    assert!(page.tree().contains("The first words"));
    page.click("auto-restore-5");
    assert_eq!(page.said(), [json!({ "t": "restoreTrigger", "id": NIGHTLY, "at": 5 })]);

    page.click("auto-more-trigger");
    page.click("auto-delete");
    assert!(page.said().is_empty());
    page.click("sure-yes");
    assert_eq!(page.said(), [json!({ "t": "deleteTrigger", "id": NIGHTLY })]);
    page.triggers(&three()[1..], json!({}));
    assert!(page.toasts().is_empty() && !page.there("auto-panel"));
}

/// The next starts are said under the schedule, and what is wrong is brought into view.
#[test]
fn the_next_starts_and_what_is_wrong_are_in_sight() {
    let mut page = Page::new((1440.0, 700.0));
    page.edit(None);
    assert!(page.tree().contains(t().automata.board.editor.nexts));
    page.rt.update(|_, tx| tx.scroll_to_instant("auto-settings-body", 0.0, 100_000.0));
    page.draw();
    page.click("auto-create");
    page.draw();
    let [_, y, ..] = page.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("auto-problem")).expect("why").rect;
    assert!((0.0..700.0).contains(&y), "at {y}");
}
