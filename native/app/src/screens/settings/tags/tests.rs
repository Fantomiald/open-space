//! The rules and the user's own tags in a window, with real clicks and keys, and what the server is told.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, col, row};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::{self, t};

use crate::screens::sessions::Sessions;
use crate::screens::settings::main::{Settings, look};
use crate::theme::{sizes, tags};
use crate::{Place, Snowkite};

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    // in the settings, which close and scroll
    let page = |app: &Snowkite, cx: &mut Cx<Snowkite>| {
        let page = col().key("page").w_full().h_full().scroll(ScrollSpec::default());
        if app.state.desk.ui().settings_open {
            // each in its block
            let block = |inside: El| col().w_full().px(look::BLOCK_SIDE).py(14.0).child(inside);
            let (rules, saved) = (block(super::rules(app, cx)), block(super::saved(app, cx)));
            page.child(col().w_full().gap(24.0).children(super::new_rule_button(app)).child(rules).child(super::new_tag_buttons(app)).child(saved))
        } else {
            page
        }
    };
    crate::frame(page, app, cx)
}

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

fn session(id: &str, title: &str, repo: Option<&str>, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": id, "title": title, "state": "wait", "cwd": "/Users/me/code", "createdAt": 1 });
    if let Some(repo) = repo {
        session["repo"] = json!({ "root": repo, "main": repo, "branch": "main" });
    }
    for (key, value) in more.as_object().expect("fields") {
        session[key] = value.clone();
    }
    session
}

const API: &str = "/Users/me/code/acme-api";
const WEB: &str = "/Users/me/code/acme-web";

fn sessions() -> Value {
    let request = json!([{ "number": 12, "state": "open", "review": "none", "base": "main", "head": "PROJ-3-login" }]);
    json!([
        session("ada", "PROJ-3 login", Some(API), json!({ "tags": ["Acme"], "pullRequests": request })),
        session("bob", "Colours", Some(WEB), json!({ "tags": ["Acme", "Zeta"] })),
        session("cy", "A chat", None, json!({ "tags": ["zeta"] })),
        session("lead", "A run", Some(API), json!({ "team": { "id": "r", "name": "Run" } })),
    ])
}

fn rule(id: &str, when: Value, actions: Value) -> Value {
    json!({ "id": id, "on": true, "when": when, "actions": actions })
}

fn two_rules() -> Value {
    json!({ "rules": [
        rule("one", json!([{ "kind": "text", "text": "PROJ-", "fields": ["title"] }]), json!([{ "kind": "add", "value": "Acme" }])),
        rule("two", json!([{ "kind": "repo", "repos": ["~/code"] }]), json!([{ "kind": "section", "value": "Work" }, { "kind": "remove", "value": "acme" }])),
    ] })
}

fn settings(rules: Value, tags: Value) -> Value {
    let more = json!({ "roots": ["/Users/me/code"], "journalFolder": "/Users/me/notes", "automataFolder": "", "hooksAddress": "" });
    let mut settings = json!({ "language": "en", "tagRules": rules, "savedTags": tags, "listSections": { "sections": [{ "id": "s", "name": "Work" }], "placed": {} } });
    settings.as_object_mut().expect("settings").extend(more.as_object().expect("settings").clone());
    settings
}

impl Desk {
    fn new(rules: Value, tags: Value) -> Self {
        Self::sized(settings(rules, tags), (1100.0, 1600.0))
    }

    fn sized(preferences: Value, size: (f32, f32)) -> Self {
        Self::drawn(view, preferences, size)
    }

    fn drawn(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El, preferences: Value, size: (f32, f32)) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Tags", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        words::follow(Some("en"));
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, sent, up };
        desk.hears(json!({ "t": "hello", "sessions": sessions(), "roots": ["/Users/me/code"], "preferences": preferences }));
        desk.opens(true);
        desk
    }

    fn opens(&mut self, open: bool) {
        self.act(|app, tx| app.act(tx, |desk| desk.open_settings(open, Some(SettingsSection::Tags), None)));
    }

    fn hears(&mut self, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        self.act(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    }

    fn told(&mut self, rules: Value, tags: Value) {
        self.hears(json!({ "t": "preferences", "preferences": settings(rules, tags) }));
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

    /// Time enough for what was changed to be sent, the window asleep in between.
    fn rests(&mut self) {
        for _ in 0..8 {
            self.rt.frame(0.1);
        }
        self.frame();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.elements().into_iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn click(&mut self, key: &str) {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("no {key} in {}", self.rt.accessibility_json())).rect;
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
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    /// What is in the field is replaced.
    fn writes(&mut self, field: &str, words: &str) {
        self.click(field);
        self.rt.key(KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, ..Mods::default() } });
        self.frame();
        self.types(words);
    }

    fn focused(&self) -> &str {
        self.rt.presented_focus_key().unwrap_or_default()
    }

    /// Which of the twelve colours is drawn in each element of this key, as a dot or as the words of a tag, in their order.
    fn hues(&self, key: &str) -> Vec<usize> {
        let theme = &self.rt.state.look.theme;
        let all = self.rt.elements();
        let within: Vec<_> = all.iter().filter(|one| one.key.as_deref() == Some(key) && !one.exiting).map(|one| one.path.clone()).collect();
        let drawn = all.iter().filter(|one| within.iter().any(|path| one.path.starts_with(path.as_str())));
        drawn.filter_map(|one| (0..12).find(|hue| one.fill == theme.tag_swatch(*hue) || one.text_color == Some(theme.tag_ink(*hue).0))).collect()
    }

    /// The names of the choices of the menu that are ticked.
    fn ticked(&self) -> Vec<String> {
        fn walk(node: &Value, all: &mut Vec<String>) {
            if node["role"] == "menu-item-radio" && node["states"].as_array().is_some_and(|states| states.contains(&json!("checked"))) {
                all.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, all));
        }
        let mut all = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), &mut all);
        all
    }

    fn picks(&mut self, select: &str, option: &str) {
        self.click(&format!("{select}-trigger"));
        self.click(&format!("{select}-option-{option}"));
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(serde_json::to_string(words).expect("words").trim_matches('"'))
    }

    /// What the server was asked since the last call, but what every window says by itself.
    fn asked(&mut self) -> Vec<Value> {
        self.rests();
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a sent message"));
        all.filter(|message| ["preferences", "renameTag"].contains(&message["t"].as_str().unwrap_or_default())).collect()
    }

    /// The settings sent, once.
    fn saved(&mut self) -> Value {
        let mut all = self.asked();
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)["preferences"].take()
    }

    fn goes(&mut self) {
        self.up.store(false, Ordering::Relaxed);
        self.act(|app, tx| app.hear(News::Gone, tx));
    }

    fn toasts(&self) -> Vec<&str> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.as_str()).collect()
    }
}

/// The ids of the rules sent, in their order.
fn ids(saved: &Value) -> Vec<&str> {
    saved["tagRules"]["rules"].as_array().expect("rules").iter().map(|rule| rule["id"].as_str().expect("an id")).collect()
}

#[test]
fn a_rule_is_made_and_saved_as_the_page_saves_it() {
    let mut desk = Desk::new(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "" }]));
    desk.click("rules-new");
    desk.click(&format!("rule-repo-0-{API}"));
    desk.click("rule-add-condition");
    desk.picks("rule-when-1", "text");
    desk.click("rule-text-1");
    desk.types("PROJ-");
    desk.click("rule-field-1-message");
    // nothing to do yet: it cannot be saved
    desk.click("rule-save");
    assert!(desk.shows("rule-save"));
    desk.picks("rule-value-0", "Work");
    desk.click("rule-add-action");
    desk.picks("rule-value-1", "__new");
    desk.types("Login");
    desk.key(Key::Enter);
    desk.click("rule-save");
    assert!(!desk.shows("rule-save"));
    let saved = desk.saved();
    let id = ids(&saved)[0].to_owned();
    assert!(!id.is_empty());
    let when = json!([{ "kind": "repo", "repos": [API] }, { "kind": "text", "text": "PROJ-", "fields": ["title", "branch"] }]);
    let made = rule(&id, when, json!([{ "kind": "section", "value": "Work" }, { "kind": "add", "value": "Login" }]));
    // a tag met for the first time joins the user's own
    assert_eq!(saved, json!({ "tagRules": { "rules": [made] }, "savedTags": [{ "name": "Acme", "hint": "" }, { "name": "Login", "hint": "" }] }));
}

#[test]
fn a_rule_is_tried_on_the_sessions_there_while_it_is_written() {
    let mut desk = Desk::new(two_rules(), json!([{ "name": "Acme", "hint": "" }]));
    let words = &t().settings.rules;
    assert!(desk.says(&(words.hits)(1.0)) && desk.says(&(words.hits)(2.0)), "each rule says how many it touches");
    desk.hears(json!({ "t": "session", "session": session("dan", "New here", Some(WEB), json!({})) }));
    assert!(desk.says(&(words.hits)(3.0)), "and one more once there is one more");
    desk.click("rules-template-ticket");
    desk.writes("rule-text-0", "proj");
    desk.picks("rule-value-0", "Acme");
    assert!(desk.shows("try-ada") && !desk.shows("try-bob") && !desk.shows("try-lead"), "not the agents of a pipeline");
    assert!(desk.says("acme-api · PR #12 → main"));
    desk.writes("rule-text-0", "nowhere");
    assert!(desk.says(words.preview.none) && desk.says(words.preview.none_hint), "a rule that matches nothing says so");
}

#[test]
fn a_rule_is_moved_turned_off_changed_and_removed() {
    let mut desk = Desk::new(two_rules(), json!([]));
    assert!(!desk.shows("rule-one-up"), "the first is the highest");
    desk.click("rule-two-up");
    assert_eq!(ids(&desk.saved()), ["two", "one"]);
    desk.click("rule-two-on");
    assert_eq!(desk.saved()["tagRules"]["rules"][0]["on"], json!(false));
    desk.click("rule-one-edit");
    desk.writes("rule-text-0", "ABC-");
    desk.click("rule-save");
    let saved = desk.saved();
    assert_eq!((ids(&saved), &saved["tagRules"]["rules"][1]["when"][0]["text"]), (vec!["two", "one"], &json!("ABC-")));
    desk.click("rule-one-remove");
    assert!(desk.asked().is_empty(), "it is asked first");
    desk.click("sure-yes");
    assert_eq!(ids(&desk.saved()), ["two"]);
}

#[test]
fn a_rule_aims_at_a_branch_by_its_name_and_production_at_none() {
    let mut desk = Desk::new(two_rules(), json!([]));
    desk.click("rule-one-edit");
    desk.picks("rule-when-0", "pr");
    desk.picks("rule-pr-0", "merged");
    desk.picks("rule-target-0", "__new");
    desk.click("rule-save");
    assert!(desk.shows("rule-save") && desk.asked().is_empty(), "the branch is still to be named");
    desk.writes("rule-branch-0", "dev");
    desk.click("rule-save");
    assert_eq!(desk.saved()["tagRules"]["rules"][0]["when"], json!([{ "kind": "pr", "state": "merged", "target": "dev" }]));
    desk.click("rule-one-edit");
    assert!(desk.shows("rule-branch-0"), "found again as it was written");
    desk.picks("rule-pr-0", "shipped");
    assert!(!desk.shows("rule-target-0-trigger") && !desk.shows("rule-branch-0"));
    desk.click("rule-save");
    assert_eq!(desk.saved()["tagRules"]["rules"][0]["when"][0]["state"], json!("shipped"));
}

#[test]
fn escape_leaves_the_text_first_then_the_rule_as_it_was() {
    let mut desk = Desk::new(two_rules(), json!([]));
    desk.click("rule-one");
    desk.writes("rule-text-0", "x");
    desk.key(Key::Escape);
    assert!(desk.shows("rule-save"));
    desk.key(Key::Escape);
    assert!(!desk.shows("rule-save") && desk.shows("rule-one"));
    assert!(desk.asked().is_empty());
}

#[test]
fn a_rule_made_from_a_session_comes_filled() {
    let status =
        json!({ "on": true, "repos": [], "rows": [rule("st", json!([{ "kind": "pr", "state": "merged", "target": "any" }]), json!([{ "kind": "add", "value": "Zeta" }]))] });
    let mut desk = Desk::new(json!({ "rules": [], "status": status }), json!([{ "name": "Acme", "hint": "" }]));
    for _ in 0..2 {
        // the second time as the first
        desk.opens(false);
        desk.act(|app, tx| app.act(tx, |desk| desk.make_rule("bob")));
        assert!(desk.shows("rule-save"));
        desk.click("rule-cancel");
    }
    desk.opens(false);
    desk.act(|app, tx| app.act(tx, |desk| desk.make_rule("bob")));
    desk.click("rule-save");
    let saved = desk.saved();
    let made = &saved["tagRules"]["rules"][0];
    assert_eq!(made["when"], json!([{ "kind": "repo", "repos": [WEB] }, { "kind": "text", "text": "main", "fields": ["branch"] }]));
    assert_eq!(made["actions"], json!([{ "kind": "add", "value": "Acme" }]), "a tag of the status is not one to add");
    // opened again by hand, or on the rules from the search: nothing is filled
    desk.opens(false);
    desk.opens(true);
    assert!(!desk.shows("rule-save"));
    desk.opens(false);
    desk.act(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Tags), Some("tagRules"))));
    assert!(!desk.shows("rule-save"));
    // the same session again while the rules are shown: a new one all the same
    desk.act(|app, tx| app.act(tx, |desk| desk.make_rule("bob")));
    assert!(desk.shows("rule-save"));
}

#[test]
fn a_tag_renamed_is_renamed_everywhere_the_rules_too() {
    let mut desk = Desk::new(two_rules(), json!([{ "name": "Acme", "hint": "Work" }]));
    desk.writes("tag-name-0", "Globex");
    desk.rests();
    let while_typing = desk.asked();
    assert!(while_typing.iter().all(|message| message["t"] == "preferences"), "{while_typing:?}");
    desk.click("tag-hint-0");
    let asked = desk.asked();
    assert_eq!(asked[0], json!({ "t": "renameTag", "from": "Acme", "to": "Globex" }));
    let rules = &asked[1]["preferences"]["tagRules"]["rules"];
    assert_eq!((&rules[0]["actions"][0]["value"], &rules[1]["actions"][1]["value"], &rules[1]["actions"][0]["value"]), (&json!("Globex"), &json!("Globex"), &json!("Work")));
    assert_eq!(asked.len(), 2, "{asked:?}");
}

#[test]
fn the_tags_are_added_filled_moved_and_removed() {
    let mut desk = Desk::new(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "" }]));
    desk.click("tags-add");
    // the keyboard is in the new one
    desk.types("Bug");
    desk.click("tag-hint-1");
    desk.types("A fix");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Acme", "hint": "" }, { "name": "Bug", "hint": "A fix" }] }));
    desk.click("tag-up-1");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Bug", "hint": "A fix" }, { "name": "Acme", "hint": "" }] }));
    desk.click("tag-remove-0");
    desk.click("sure-yes");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Acme", "hint": "" }] }));
    // used by two sessions, under the first spelling met
    desk.click("tags-usual");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Acme", "hint": "" }, { "name": "Zeta", "hint": "" }] }));
    desk.click("tags-usual");
    assert!(desk.says(t().settings.prefs.rows.saved_tags.usual_none) && desk.asked().is_empty());
}

#[test]
fn no_more_tags_than_the_server_keeps() {
    let tags: Vec<Value> = (0..30).map(|at| json!({ "name": format!("t{at}"), "hint": "" })).collect();
    let mut desk = Desk::new(json!({ "rules": [] }), json!(tags));
    desk.click("tags-add");
    assert!(!desk.shows("tag-name-30") && desk.asked().is_empty());
}

#[test]
fn the_status_of_the_pull_requests_is_added_limited_changed_and_removed() {
    let mut desk = Desk::new(json!({ "rules": [] }), json!([]));
    desk.click("rules-template-status");
    desk.click("rules-template-sections");
    desk.click("rules-template-add");
    let saved = desk.saved();
    let status = &saved["tagRules"]["status"];
    assert_eq!((&status["on"], &status["repos"], status["rows"].as_array().map(Vec::len)), (&json!(true), &json!([]), Some(4)));
    assert_eq!(status["rows"][0]["actions"], json!([{ "kind": "add", "value": "To MEP" }]), "without the sections");
    assert_eq!(saved["savedTags"].as_array().map(Vec::len), Some(4));
    desk.picks("rules-status-scope", WEB);
    assert_eq!(desk.saved()["tagRules"]["status"]["repos"], json!([WEB]));
    desk.click("rules-status-on");
    assert_eq!(desk.saved()["tagRules"]["status"]["on"], json!(false));
    let row = status["rows"][2]["id"].as_str().expect("an id");
    desk.click(&format!("rule-{row}-edit"));
    desk.picks("rule-pr-0", "closed");
    desk.click("rule-save");
    assert_eq!(desk.saved()["tagRules"]["status"]["rows"][2]["when"], json!([{ "kind": "pr", "state": "closed", "target": "any" }]));
    desk.click("rules-status-remove");
    desk.click("sure-yes");
    assert_eq!(desk.saved(), json!({ "tagRules": { "rules": [] } }));
}

#[test]
fn what_is_changed_while_the_server_is_away_is_kept_said_and_sent_when_it_is_back() {
    let mut desk = Desk::new(two_rules(), json!([{ "name": "Acme", "hint": "" }]));
    desk.goes();
    desk.click("rule-two-up");
    desk.writes("tag-name-0", "Globex");
    desk.click("tag-hint-0");
    assert!(desk.asked().is_empty());
    desk.opens(false);
    assert_eq!(desk.toasts(), [t().settings.no_server]);
    // back, with the settings of before
    desk.up.store(true, Ordering::Relaxed);
    desk.hears(json!({ "t": "hello", "sessions": sessions(), "roots": [], "preferences": settings(two_rules(), json!([{ "name": "Acme", "hint": "" }])) }));
    let asked = desk.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[1], json!({ "t": "renameTag", "from": "Acme", "to": "Globex" }));
    let saved = &asked[0]["preferences"];
    assert_eq!((ids(saved), &saved["savedTags"][0]["name"]), (vec!["two", "one"], &json!("Globex")));
    assert_eq!(saved["tagRules"]["rules"][1]["actions"][0]["value"], json!("Globex"));
    assert!(desk.asked().is_empty(), "once");
}

#[test]
fn what_is_changed_elsewhere_is_shown_and_nothing_being_written_is_lost() {
    let mut desk = Desk::new(two_rules(), json!([{ "name": "Acme", "hint": "" }]));
    // the server leaves out a tag without a name: the row stays
    desk.click("tags-add");
    desk.asked();
    desk.told(two_rules(), json!([{ "name": "Acme", "hint": "" }]));
    assert!(desk.shows("tag-name-1"));
    // nothing to lose: it is not asked
    desk.click("tag-remove-1");
    desk.asked();
    desk.click("rule-one");
    desk.writes("rule-text-0", "ABC-");
    let left = json!({ "rules": [two_rules()["rules"][1]] });
    desk.told(left, json!([{ "name": "Other", "hint": "" }]));
    assert!(!desk.shows("rule-one") && desk.shows("rule-two") && desk.says("Other"));
    // the rule being changed was removed meanwhile: it is saved as a new one
    desk.click("rule-save");
    let saved = desk.saved();
    assert_eq!((ids(&saved).len(), &saved["tagRules"]["rules"][1]["when"][0]["text"]), (2, &json!("ABC-")));
}

#[test]
fn every_control_has_a_name_and_fits_whatever_the_width() {
    for width in [1100.0, 700.0, 420.0] {
        let mut desk = Desk::sized(settings(two_rules(), json!([{ "name": "Acme", "hint": "" }])), (width, 2400.0));
        desk.click("rules-template-status");
        desk.click("rules-template-add");
        desk.click("rules-new");
        assert!(desk.says(t().settings.rules.titles.new) && desk.shows("rule-save"));
        // the switches are as large as the page's
        let issues: Vec<_> = desk.rt.a11y_audit().into_iter().filter(|issue| !format!("{issue:?}").contains("SmallTarget")).collect();
        assert!(issues.is_empty(), "{width}: {issues:?}");
        for one in desk.rt.elements() {
            let [x, _, w, _] = one.rect;
            assert!(x >= -0.5 && x + w <= width + 0.5, "{width}: {:?} goes out, {:?}", one.key, one.rect);
        }
    }
}

#[test]
fn a_name_still_being_typed_when_the_settings_close_is_not_lost() {
    let mut desk = Desk::new(two_rules(), json!([{ "name": "Acme", "hint": "" }]));
    desk.click("rule-two-up");
    desk.writes("tag-name-0", "Globex");
    desk.opens(false);
    let asked = desk.asked();
    assert!(asked.contains(&json!({ "t": "renameTag", "from": "Acme", "to": "Globex" })), "{asked:?}");
    let sent = |key: &str| asked.iter().filter_map(|message| message["preferences"].get(key)).next_back().cloned().unwrap_or_default();
    assert_eq!((&sent("savedTags")[0]["name"], &sent("tagRules")["rules"][1]["actions"][0]["value"]), (&json!("Globex"), &json!("Globex")));
}

#[test]
fn the_settings_show_the_rules_and_the_tags_each_under_its_own_title() {
    let page = |app: &Snowkite, cx: &mut Cx<Snowkite>| crate::frame(|app, cx| col().w_full().h_full().child(Settings::view(app, cx)), app, cx);
    let desk = Desk::drawn(page, settings(two_rules(), json!([{ "name": "Acme", "hint": "" }])), (1440.0, 3200.0));
    let place = |key: &str| desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect;
    let within = |key: &str, title: &str| {
        let ([_, y, _, h], [_, top, _, height]) = (place(key), place(title));
        assert!(y >= top && y + h <= top + height, "{key} is not under {title}");
    };
    within("rules-templates", "setting-tagRules");
    within("tag-name-0", "setting-savedTags");
    assert_eq!(desk.rt.elements().iter().filter(|one| one.key.as_deref() == Some("tag-name-0")).count(), 1, "drawn once");
}

#[test]
fn a_colour_chosen_is_sent_and_automatic_gives_back_the_one_of_the_name() {
    let mut desk = Desk::new(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "Work" }, { "name": "Zeta", "hint": "" }]));
    let own = tags::name_hue("Acme");
    let other = (own + 3) % 12;
    assert_eq!(desk.hues("tag-hue-0"), [own]);
    assert!(desk.says("Color of Acme"));
    desk.click("tag-hue-0");
    assert_eq!(desk.ticked(), [format!("Color {}", own + 1), "Automatic".to_owned()]);
    desk.click(&format!("tag-hue-0-{other}"));
    assert!(!desk.shows("tag-hue-0-auto"), "picking closes it");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Acme", "hint": "Work", "hue": other }, { "name": "Zeta", "hint": "" }] }));
    assert_eq!((desk.hues("tag-hue-0"), desk.hues("tag-hue-1")), (vec![other], vec![tags::name_hue("Zeta")]));
    desk.click("tag-hue-0");
    assert_eq!(desk.ticked(), [format!("Color {}", other + 1)]);
    desk.click("tag-hue-0-auto");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Acme", "hint": "Work" }, { "name": "Zeta", "hint": "" }] }));
    assert_eq!(desk.hues("tag-hue-0"), [own]);
}

#[test]
fn the_menu_of_the_colours_works_from_the_keyboard_which_goes_back_to_the_dot() {
    let mut desk = Desk::new(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "", "hue": 1 }]));
    desk.act(|_, tx| tx.focus("tag-hue-0", true));
    desk.key(Key::Enter);
    assert_eq!(desk.focused(), "tag-hue-0-1", "on the one it has");
    for (key, there) in [(Key::Right, "2"), (Key::Down, "8"), (Key::Left, "7"), (Key::Up, "1"), (Key::Down, "7"), (Key::Down, "auto"), (Key::Up, "")] {
        desk.key(key);
        let focused = desk.focused();
        assert!(if there.is_empty() { focused != "tag-hue-0-auto" } else { focused == format!("tag-hue-0-{there}") }, "{there}: {focused}");
    }
    desk.key(Key::Escape);
    assert!(!desk.shows("tag-hue-0-auto") && desk.shows("tag-hue-0"), "the settings stay open");
    assert_eq!(desk.focused(), "tag-hue-0");
    assert!(desk.asked().is_empty());
    desk.key(Key::Enter);
    desk.key(Key::Right);
    desk.key(Key::Enter);
    assert_eq!(desk.saved()["savedTags"][0]["hue"], json!(2));
    assert_eq!(desk.focused(), "tag-hue-0");
    // from the menu, a click beside it closes it too
    desk.key(Key::Enter);
    desk.rt.pointer_move(900.0, 1500.0);
    desk.rt.pointer_down(900.0, 1500.0);
    desk.rt.pointer_up(900.0, 1500.0);
    desk.frame();
    assert!(!desk.shows("tag-hue-0-auto") && desk.asked().is_empty());
}

#[test]
fn a_tag_keeps_its_colour_when_it_is_renamed_or_has_no_name_yet() {
    let mut desk = Desk::new(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "", "hue": 4 }]));
    desk.writes("tag-name-0", "Globex");
    desk.click("tag-hint-0");
    let asked = desk.asked();
    assert_eq!(asked.iter().rfind(|one| one["t"] == "preferences").expect("settings")["preferences"]["savedTags"], json!([{ "name": "Globex", "hint": "", "hue": 4 }]));
    assert_eq!(desk.hues("tag-hue-0"), [4]);
    desk.click("tags-add");
    desk.click("tag-hue-1");
    desk.click("tag-hue-1-9");
    // the server leaves it out until it has a name: the row and its colour stay
    desk.asked();
    desk.told(json!({ "rules": [] }), json!([{ "name": "Globex", "hint": "", "hue": 4 }]));
    assert_eq!(desk.hues("tag-hue-1"), [9]);
    desk.click("tag-name-1");
    desk.types("Bug");
    assert_eq!(desk.saved()["savedTags"][1], json!({ "name": "Bug", "hint": "", "hue": 9 }));
}

#[test]
fn the_tag_wears_its_colour_in_the_rules_the_editor_the_list_and_the_header() {
    let all = |app: &Snowkite, cx: &mut Cx<Snowkite>| {
        let page = |app: &Snowkite, cx: &mut Cx<Snowkite>| {
            let list = col().w(300.0).h_full().child(Sessions::view(app, cx));
            let head = col().key("head").w(900.0).child(crate::screens::rail::session_tags(app, "ada", cx));
            row().w_full().h_full().child(list).child(col().w(1000.0).child(head).child(col().w_full().child(super::rules(app, cx))).child(super::saved(app, cx)))
        };
        crate::frame(page, app, cx)
    };
    let hue = (tags::name_hue("Acme") + 5) % 12;
    let mut desk = Desk::drawn(all, settings(two_rules(), json!([{ "name": "Acme", "hint": "" }])), (1400.0, 2400.0));
    desk.click("rule-one-edit");
    desk.click("tag-hue-0");
    desk.click(&format!("tag-hue-0-{hue}"));
    let saved = desk.saved()["savedTags"].take();
    desk.told(two_rules(), saved);
    let hues = |key: &str| (key.to_owned(), desk.hues(key));
    let (rule, editor, head, list) = (hues("rule-two"), hues("rule-sentence"), hues("head"), hues("ada"));
    for (place, hues) in [rule, editor, head, list] {
        assert!(!hues.is_empty() && hues.iter().all(|one| *one == hue), "{place}: {hues:?}, not {hue}");
    }
}

#[test]
fn a_menu_left_open_never_colours_another_tag_nor_undoes_what_changed_elsewhere() {
    let mut desk = Desk::new(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "" }]));
    desk.click("tag-hue-0");
    desk.told(json!({ "rules": [] }), json!([{ "name": "Other", "hint": "" }, { "name": "Acme", "hint": "" }]));
    assert!(!desk.shows("tag-hue-0-auto"), "it was the menu of another tag");
    desk.click("tag-hue-1");
    desk.click("tag-hue-1-3");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Other", "hint": "" }, { "name": "Acme", "hint": "", "hue": 3 }] }));
    // the keyboard is on the dot, and what is changed elsewhere is followed all the same
    desk.told(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "", "hue": 3 }]));
    desk.click("tag-hue-0");
    desk.click("tag-hue-0-5");
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Acme", "hint": "", "hue": 5 }] }));
    // away, the colour waits for the server
    desk.goes();
    desk.click("tag-hue-0");
    desk.click("tag-hue-0-6");
    assert!(desk.asked().is_empty());
    assert_eq!(desk.hues("tag-hue-0"), [6]);
    desk.up.store(true, Ordering::Relaxed);
    let before = settings(json!({ "rules": [] }), json!([{ "name": "Acme", "hint": "", "hue": 5 }]));
    desk.hears(json!({ "t": "hello", "sessions": sessions(), "roots": [], "preferences": before }));
    assert_eq!(desk.saved(), json!({ "savedTags": [{ "name": "Acme", "hint": "", "hue": 6 }] }));
    assert_eq!(desk.hues("tag-hue-0"), [6]);
}
