//! The page with real clicks and keys, what it asks of the server, and what it says of each answer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{A11yAuditRule, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::{AddonsPage, Click};
use snowkite_core::words::{self, t};

use super::clock;
use crate::screens::shared::media::testing::{PNG, Server};
use crate::{Snowkite, app};

const MINUTE: f64 = 60_000.0;
const DAY: f64 = 24.0 * 60.0 * MINUTE;

struct Desk {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn with(mut value: Value, more: &Value) -> Value {
    for (key, given) in more.as_object().expect("an object") {
        value[key] = given.clone();
    }
    value
}

/// A mod made long ago, already opened.
fn a_mod(id: &str, more: &Value) -> Value {
    let made = json!({ "id": id, "name": id, "description": format!("What {id} shows"), "icon": "chart", "width": 608, "height": 300, "opened": true,
        "folder": format!("/mods/{id}"), "url": format!("http://{id}.localhost:9/mods/k3y/{id}/"), "version": 1, "addedAt": 1000.0 });
    with(made, more)
}

/// One asked for `ago` milliseconds ago.
fn made(id: &str, request: &str, ago: f64, more: &Value) -> Value {
    let at = clock() - ago;
    with(a_mod(id, &json!({ "draft": true, "description": "", "addedAt": at, "making": { "request": request, "at": at, "written": false } })), more)
}

/// The session of the agent that makes `id`.
fn agent(id: &str, state: &str, more: &Value) -> Value {
    with(json!({ "id": format!("s-{id}"), "name": "Ada", "state": state, "cwd": format!("/mods/{id}"), "createdAt": 1.0, "hidden": true }), more)
}

fn entry(id: &str, name: &str) -> Value {
    json!({ "id": id, "version": 2, "icon": "list", "width": 900, "height": 600, "refresh": 0, "connection": null, "env": [],
        "name": { "fr": format!("{name} en français"), "en": name }, "description": { "fr": "Par état", "en": "By state" } })
}

impl Desk {
    fn new(hello: &Value) -> Self {
        Self::sized(1440.0, hello, None)
    }

    fn sized(width: f32, hello: &Value, server: Option<&Server>) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let rt = app(Snowkite::new(outbox, inbox, server.map(Server::link), None)).headless_runtime((width, 1400.0), Env { system_dark: true, scale: 1.0 });
        let mut desk = Self { rt, up, sent };
        desk.rt.window_focus(true);
        desk.rt.frame(0.0);
        desk.hello(hello);
        desk.act(|desk| desk.open_addons(Some(AddonsPage::Mods)));
        desk
    }

    fn hello(&mut self, more: &Value) {
        let base = json!({ "t": "hello", "sessions": [], "mods": [], "roots": ["/w"], "onboarded": true, "claude": { "found": true, "version": "2" },
            "preferences": { "language": "en", "reduceMotion": true } });
        self.hears(&with(base, more));
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.frame();
    }

    fn mods(&mut self, mods: &[Value]) {
        self.hears(&json!({ "t": "mods", "mods": mods }));
    }

    fn act(&mut self, click: impl FnOnce(&mut Click)) {
        let mut click = Some(click);
        self.rt.update(|app, tx| {
            if let Some(click) = click.take() {
                app.act(tx, click);
            }
        });
        self.frame();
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

    fn point(&mut self, key: &str) -> (f32, f32) {
        let [x, y, w, h] = self.rect(key);
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.frame();
        (x + w / 2.0, y + h / 2.0)
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.point(key);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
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

    /// What the page asked of the server since the last time.
    fn asked(&self) -> Vec<Value> {
        const OURS: [&str; 9] = ["createMod", "deleteMod", "installMod", "updateMod", "configureMod", "close", "preferences", "tools", "forges"];
        let said = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a message"));
        said.filter(|one| OURS.iter().any(|ours| one["t"] == *ours)).collect()
    }

    fn written(&self) -> Vec<String> {
        self.rt.elements().into_iter().filter(|one| !one.exiting).filter_map(|one| one.text).collect()
    }

    fn says(&self, words: &str) -> bool {
        self.written().iter().any(|one| one.contains(words))
    }

    /// The names a screen reader finds under `role`, in their order.
    fn named(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, all: &mut Vec<String>) {
            if node["role"] == role {
                all.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, all));
        }
        let mut all = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), role, &mut all);
        all
    }

    /// The mods of the page that are made, in their order.
    fn order(&self) -> Vec<String> {
        self.named("button").iter().filter_map(|name| name.strip_prefix("Open ")).map(str::to_owned).collect()
    }

    fn audited(&self) {
        let unnamed: Vec<_> = self.rt.a11y_audit().into_iter().filter(|issue| issue.rule == A11yAuditRule::UnnamedControl).collect();
        assert!(unnamed.is_empty(), "{unnamed:#?}");
    }
}

// ---- describing one

#[test]
fn a_mod_is_described_and_made_beside_the_others() {
    let mut desk = Desk::new(&json!({}));
    desk.asked();
    desk.click("mod-describe");
    desk.types(" A clock ");
    desk.key(Key::Enter);
    assert_eq!(desk.asked(), [json!({ "t": "createMod", "text": "A clock", "background": true })]);
    assert!(!desk.says("A clock"), "the field is ready for the next one");
    desk.types("Rain");
    desk.click("mod-describe-send");
    assert_eq!(desk.asked()[0]["text"], "Rain", "two at once");
    assert_eq!(desk.rt.state.state.desk.ui().addons, Some(AddonsPage::Mods), "the page stays");
}

#[test]
fn nothing_is_asked_without_words_and_what_cannot_leave_stays() {
    let mut desk = Desk::new(&json!({}));
    desk.asked();
    desk.click("mod-describe");
    desk.types("  ");
    desk.key(Key::Enter);
    desk.click("mod-describe-send");
    assert!(desk.asked().is_empty());
    desk.click("mod-describe");
    desk.types("Rain");
    desk.gone();
    desk.key(Key::Enter);
    assert!(desk.says("Rain") && desk.says(t().common.notices.not_connected), "{:?}", desk.written());
}

#[test]
fn what_is_described_is_cut_where_the_server_would() {
    let mut desk = Desk::new(&json!({}));
    desk.asked();
    desk.click("mod-describe");
    desk.key(Key::Text("é".repeat(2005)));
    desk.key(Key::Enter);
    assert_eq!(desk.asked()[0]["text"].as_str().map(|text| text.chars().count()), Some(2000));
}

#[test]
fn a_phone_is_told_where_mods_are_made_and_shown_no_field() {
    let scope =
        json!({ "device": { "id": "phone", "name": "Phone", "scope": { "messages": ["modSeen"], "preferences": [], "full": false } }, "modCatalog": [entry("kanban", "Tasks")] });
    let mut desk = Desk::new(&scope);
    let words = &t().addons.mods;
    assert!(!desk.there("mod-describe") && desk.says(words.from_computer));
    assert!(desk.says(words.ready) && desk.says("By state") && !desk.there("mod-offered-kanban-install"), "what there is, to install from the computer");
    desk.mods(&[a_mod("clock", &json!({})), a_mod("rain", &json!({}))]);
    desk.point("mod-own-clock");
    assert!(!desk.there("mod-own-clock-settings") && !desk.there("mod-own-clock-remove") && !desk.there("mods-sort-trigger"));
}

// ---- being made

#[test]
fn two_mods_made_at_once_each_say_how_far_they_are() {
    let mut desk = Desk::new(&json!({}));
    let working = agent("sales", "work", &json!({ "lastMessage": "\nReading the sales\nThen more" }));
    desk.hears(&json!({ "t": "session", "session": working }));
    let earlier = |id: &str, took: f64| a_mod(id, &json!({ "madeIn": took }));
    let sales = made("sales", "My sales by app", 125_000.0, &json!({ "description": "Sales" }));
    desk.mods(&[earlier("a", 4.0 * MINUTE), sales, made("clock", "A clock", 5000.0, &json!({}))]);
    let words = &t().addons.mods.making;
    assert!(desk.says("My sales by app") && desk.says("Reading the sales") && !desk.says("Then more"));
    assert!(desk.written().iter().any(|line| line.starts_with("2 min 0") && line.ends_with(&(words.usual)("4 min"))), "{:?}", desk.written());
    assert!(desk.says("A clock") && desk.says(words.doing[0]), "its agent is about to start");
    assert!(desk.there("making-sales-follow") && !desk.there("making-clock-follow"), "nobody to follow yet");
    assert!(desk.rect("making-clock")[1] < desk.rect("making-sales")[1], "the last one asked for first");
    assert_eq!(desk.order(), ["a"], "shown once");
    let steps = desk.named("list-item");
    assert_eq!(steps.iter().filter(|name| *name == words.steps[1]).count(), 2, "{steps:?}");
    desk.audited();
    desk.click("making-sales-follow");
    assert_eq!(desk.rt.state.state.opened(), Some("s-sales"));
}

#[test]
fn one_that_waits_for_an_answer_says_its_question() {
    let mut desk = Desk::new(&json!({}));
    let question = json!([{ "requestId": "r", "tool": "AskUserQuestion", "questions": [{ "question": "Which shop?" }] }]);
    let since = clock() - 61_000.0;
    desk.hears(&json!({ "t": "session", "session": agent("sales", "perm", &json!({ "permissions": question, "stateSince": since, "lastMessage": "Reading" })) }));
    desk.mods(&[made("sales", "My sales", 5.0 * MINUTE, &json!({}))]);
    let words = &t().addons.mods.making;
    assert!(desk.says("Which shop?") && !desk.says("Reading"));
    assert!(desk.written().iter().any(|line| line.starts_with("Paused for 1 min 0")), "{:?}", desk.written());
    assert!(desk.named("button").iter().any(|name| name == words.reply));
}

#[test]
fn one_whose_agent_failed_says_so_and_is_cancelled_once_confirmed() {
    let mut desk = Desk::new(&json!({}));
    desk.hears(&json!({ "t": "session", "session": agent("sales", "error", &json!({ "lastMessage": "It broke" })) }));
    desk.mods(&[made("sales", "My sales", 5.0 * MINUTE, &json!({})), a_mod("clock", &json!({}))]);
    let words = &t().addons.mods;
    assert!(desk.says(words.making.stopped) && !desk.says("It broke"));
    assert!(desk.named("button").iter().any(|name| name == words.describe.see));
    desk.asked();
    desk.click("making-sales-cancel");
    assert!(desk.asked().is_empty() && desk.says(t().common.sure.making), "asked first");
    desk.click("sure-no");
    assert!(!desk.says(t().common.sure.making) && desk.asked().is_empty());
    desk.focus("making-sales-cancel");
    desk.key(Key::Enter);
    assert_eq!(desk.focused(), "sure-yes", "Enter does it");
    desk.key(Key::Enter);
    assert_eq!(desk.asked(), [json!({ "t": "close", "sessionId": "s-sales" }), json!({ "t": "deleteMod", "id": "sales" })]);
}

#[test]
fn a_mod_that_cannot_be_cancelled_goes_on() {
    let mut desk = Desk::new(&json!({}));
    desk.mods(&[made("sales", "My sales", 1000.0, &json!({}))]);
    desk.gone();
    desk.asked();
    desk.click("making-sales-cancel");
    desk.click("sure-yes");
    assert!(desk.asked().is_empty() && desk.there("making-sales") && desk.says(t().common.notices.not_connected));
}

#[test]
fn a_page_written_already_is_shown_small_and_only_looked_at() {
    let mut desk = Desk::new(&json!({}));
    desk.hears(&json!({ "t": "session", "session": agent("sales", "work", &json!({})) }));
    let making = json!({ "request": "My sales", "at": clock(), "written": true });
    desk.mods(&[made("sales", "My sales", 0.0, &json!({ "making": making }))]);
    let [_, _, width, height] = desk.rect("mod-page-sales");
    assert_eq!((width.round(), height.round()), (303.0, 184.0), "the frame of the card");
    let tree = desk.rt.accessibility_json().to_string();
    assert!(!tree.contains("mod-page-sales"), "nothing there for the keyboard nor a screen reader");
}

#[test]
fn the_time_of_a_mod_being_made_goes_on_by_itself() {
    let mut desk = Desk::new(&json!({}));
    desk.mods(&[made("sales", "My sales", 1000.0, &json!({}))]);
    let first = desk.written();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    desk.frame();
    assert_ne!(desk.written(), first);
}

// ---- yours

#[test]
fn mods_are_sorted_as_asked_with_the_new_ones_first() {
    let now = clock();
    let of = |id: &str, name: &str, at: f64| a_mod(id, &json!({ "name": name, "addedAt": at }));
    let mods = json!([of("a", "Zebra", now - 9.0 * DAY), of("b", "Avis", now - 5.0 * DAY), of("c", "Mail", now - 1000.0)]);
    let mut desk = Desk::new(&json!({ "mods": mods }));
    assert_eq!(desk.order(), ["Mail", "Avis", "Zebra"]);
    desk.asked();
    desk.click("mods-sort-trigger");
    desk.click("mods-sort-option-oldest");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "modSort": "oldest" } })]);
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "reduceMotion": true, "modSort": "oldest" } }));
    assert_eq!(desk.order(), ["Mail", "Zebra", "Avis"]);
}

#[test]
fn a_mod_of_yours_is_opened_set_and_deleted_once_confirmed() {
    let mods = json!([a_mod("clock", &json!({ "unread": true })), a_mod("rain", &json!({}))]);
    let mut desk = Desk::new(&json!({ "mods": mods }));
    assert!(!desk.there("mod-own-clock-remove"), "its controls come with the pointer");
    assert_eq!(desk.named("image").iter().filter(|name| *name == t().mods.unread).count(), 1);
    desk.asked();
    desk.point("mod-own-clock");
    desk.click("mod-own-clock-remove");
    assert!(desk.asked().is_empty(), "asked first");
    desk.click("sure-yes");
    assert_eq!(desk.asked(), [json!({ "t": "deleteMod", "id": "clock" })]);
    desk.click("mod-own-rain");
    assert_eq!(desk.rt.state.state.desk.ui().mod_page.as_deref(), Some("rain"), "as a page until chosen otherwise");
}

#[test]
fn the_keyboard_reaches_what_the_pointer_shows() {
    let mut desk = Desk::new(&json!({ "mods": [a_mod("clock", &json!({}))] }));
    desk.focus("mod-own-clock");
    desk.key(Key::Tab);
    assert_eq!(desk.focused(), "mod-own-clock-settings");
    desk.key(Key::Tab);
    assert_eq!(desk.focused(), "mod-own-clock-remove");
    desk.key(Key::Enter);
    assert_eq!(desk.focused(), "sure-yes");
    desk.audited();
}

#[test]
fn an_unfinished_mod_says_whether_its_agent_is_still_at_it() {
    let mut desk = Desk::new(&json!({}));
    let old = json!({ "draft": true, "description": "" });
    desk.mods(&[a_mod("clock", &old), a_mod("rain", &old)]);
    desk.hears(&json!({ "t": "session", "session": agent("clock", "work", &json!({})) }));
    let words = &t().addons.mods;
    assert!(desk.says(words.building) && desk.says(words.unfinished));
}

#[test]
fn two_copies_of_a_mod_are_told_apart_by_their_account_and_one_is_updated() {
    let copy = |id: &str, uses: &str, version: u64| a_mod(id, &json!({ "name": "Tickets", "catalog": { "id": "jira", "version": version }, "connection": "jira", "uses": uses }));
    let catalog = json!([entry("jira", "Tickets")]);
    let mut desk = Desk::new(&json!({ "mods": [copy("jira", "c1", 1), copy("jira-2", "c2", 2)], "modCatalog": catalog }));
    // the field that was there before the page asks for them too
    assert_eq!(desk.asked().last(), Some(&json!({ "t": "tools", "list": true })), "whose account each uses");
    desk.hears(&json!({ "t": "tools", "state": { "servers": [], "working": [], "connected": [{ "name": "atlassian", "tool": "atlassian",
        "connections": [{ "id": "c1", "label": "Acme", "status": "connected" }, { "id": "c2", "label": "", "status": "connected" }] }] } }));
    assert!(desk.says("Acme · What jira shows") && desk.says("Connection 2 · What jira-2 shows"), "{:?}", desk.written());
    assert!(!desk.says(t().addons.mods.ready), "installed already");
    desk.point("mod-own-jira-2");
    assert!(!desk.there("mod-own-jira-2-update"), "the latest");
    desk.point("mod-own-jira");
    desk.click("mod-own-jira-update");
    assert_eq!(desk.asked(), [json!({ "t": "updateMod", "id": "jira" })]);
}

// ---- ready to install

#[test]
fn a_mod_is_installed_with_its_picture_and_shows_among_yours() {
    let server = Server::start(&[("/mod-catalog/kanban/preview.en.webp", PNG)]);
    let mut desk = Desk::sized(1440.0, &json!({ "modCatalog": [entry("kanban", "Tasks"), entry("costs", "Costs")] }), Some(&server));
    assert!(desk.says("Tasks") && desk.says("By state"));
    desk.asked();
    let install = (t().mods.catalog.install_title)("Tasks");
    assert!(desk.named("button").contains(&install));
    desk.click("mod-offered-kanban-install");
    desk.click("mod-offered-kanban-install");
    assert_eq!(desk.asked(), [json!({ "t": "installMod", "entry": "kanban" })], "once");
    for _ in 0..400 {
        if crate::screens::shared::media::testing::pictures_here(&desk.rt.state) == 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        desk.frame();
    }
    let heard = server.heard.lock().unwrap().clone();
    assert!(heard.iter().any(|path| path == "/mod-catalog/kanban/preview.en.webp"), "{heard:?}");
    desk.mods(&[a_mod("kanban", &json!({ "name": "Tasks", "catalog": { "id": "kanban", "version": 2 }, "addedAt": clock(), "opened": false }))]);
    assert_eq!(desk.order(), ["Tasks"]);
    assert!(!desk.there("mod-offered-kanban-install") && desk.there("mod-offered-costs-install"));
    assert!(desk.named("image").iter().any(|name| name == t().addons.mods.fresh));
}

#[test]
fn an_install_that_fails_can_be_asked_again() {
    let mut desk = Desk::new(&json!({ "modCatalog": [entry("kanban", "Tasks")] }));
    desk.click("mod-offered-kanban-install");
    desk.hears(&json!({ "t": "toast", "kind": "error", "text": "No room" }));
    desk.asked();
    desk.click("mod-offered-kanban-install");
    assert_eq!(desk.asked().len(), 1);
}

#[test]
fn the_cards_have_the_columns_the_page_has_room_for() {
    let mods: Vec<Value> = ["a", "b", "c"].iter().map(|id| a_mod(id, &json!({}))).collect();
    for (width, columns) in [(1440.0, 3), (900.0, 3), (460.0, 1)] {
        let desk = Desk::sized(width, &json!({ "mods": mods }), None);
        let mut tops: Vec<i64> = ["a", "b", "c"].iter().map(|id| desk.rect(&format!("mod-own-{id}"))[1] as i64).collect();
        tops.dedup();
        assert_eq!(tops.len(), 3_usize.div_ceil(columns), "at {width}");
    }
}

// ---- its settings, and its icon

fn with_settings() -> Desk {
    let logo = "github";
    let mut desk = Desk::new(&json!({ "mods": [a_mod("clock", &json!({ "icon": "star" })), a_mod("rain", &json!({ "logo": logo }))] }));
    desk.point("mod-own-clock");
    desk.click("mod-own-clock-settings");
    desk.asked();
    desk
}

#[test]
fn the_settings_open_beside_the_page_and_escape_closes_them() {
    let mut desk = with_settings();
    assert!(desk.there("mod-set-name") && desk.there("mod-describe"), "over the page");
    desk.key(Key::Escape);
    assert!(!desk.there("mod-set-name") && desk.there("mod-describe"));
}

#[test]
fn the_settings_say_where_it_shows_and_change_it_at_once() {
    let mut desk = with_settings();
    desk.click("mod-set-rail");
    assert_eq!(desk.asked(), [json!({ "t": "preferences", "preferences": { "railMods": ["clock"] } })]);
    desk.click("mod-set-floating");
    assert_eq!(desk.rt.state.state.desk.ui().open_mods, ["clock"]);
}

#[test]
fn a_mod_is_asked_for_at_length_in_a_panel() {
    let mut desk = Desk::new(&json!({}));
    desk.asked();
    desk.click("mods-new");
    desk.types("My sales");
    desk.click("mod-new-send");
    assert_eq!(desk.asked(), [json!({ "t": "createMod", "text": "My sales", "background": true })]);
    assert!(!desk.there("mod-wanted"));
}

// ---- what they look like

#[test]
fn the_mods_are_looked_for_by_their_name_and_what_they_show() {
    let mut desk = Desk::new(&json!({ "mods": [a_mod("clock", &json!({})), a_mod("rain", &json!({ "description": "The weather" }))], "modCatalog": [entry("kanban", "Tasks")] }));
    desk.click("mods-search");
    desk.types("weath");
    assert_eq!(desk.order(), ["rain"]);
    assert!(!desk.there("mod-offered-kanban-install"));
    desk.types("zz");
    assert!(desk.says(&(t().addons.mods.none_found)("weathzz")));
}

#[test]
fn an_icon_is_found_by_what_people_call_it() {
    let mut desk = with_settings();
    for (asked, icon) in [("pull request", "pull-request"), ("fusion", "merge"), ("facture", "receipt")] {
        desk.click("mod-icon-search");
        desk.types(asked);
        assert!(desk.there(&format!("mod-icon-{icon}")) && !desk.there("mod-icon-star"), "{asked}");
        desk.key(Key::Escape);
        assert!(desk.there("mod-icon-star") && desk.there("mod-set-name"), "Escape empties the search, the panel stays");
    }
    desk.click("mod-icon-search");
    desk.types("zzzz");
    assert!(desk.says(t().mods.settings_view.icon_none));
}

#[test]
fn an_icon_then_a_logo_are_chosen_with_the_arrows_and_saved() {
    let mut desk = with_settings();
    desk.audited();
    assert!(desk.says(t().mods.settings_view.icons) && desk.says(t().mods.settings_view.logos));
    desk.focus("mod-icon-star");
    desk.key(Key::Right);
    assert_eq!(desk.focused(), "mod-icon-heart");
    desk.key(Key::End);
    assert_eq!(desk.focused(), "mod-icon-logo-zoom");
    desk.key(Key::Right);
    assert_eq!(desk.focused(), "mod-icon-puzzle", "from the last to the first");
    desk.key(Key::Down);
    assert_ne!(desk.focused(), "mod-icon-puzzle");
    desk.click("mod-icon-search");
    desk.types("jira");
    desk.click("mod-icon-logo-atlassian");
    desk.click("mod-set-save");
    let asked = desk.asked();
    assert_eq!((asked.len(), &asked[0]["settings"]["logo"]), (1, &json!("atlassian")));
    assert!(!desk.there("mod-set-name"), "saved, it closes");
    desk.point("mod-own-rain");
    desk.click("mod-own-rain-settings");
    desk.click("mod-icon-search");
    desk.types("bell");
    desk.click("mod-icon-bell");
    desk.click("mod-set-save");
    let settings = desk.asked()[0]["settings"].clone();
    assert_eq!((&settings["icon"], &settings["logo"]), (&json!("bell"), &Value::Null), "an icon takes the logo off");
}

#[test]
fn a_picture_of_the_users_own_is_worn_once_it_is_read() {
    let mut desk = with_settings();
    let folder = std::env::temp_dir().join(format!("snowkite-mod-icon-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (good, bad) = (folder.join("logo.png"), folder.join("notes.txt"));
    std::fs::write(&good, PNG).unwrap();
    std::fs::write(&bad, "no picture").unwrap();
    let mut take = |path: &std::path::Path, done: &dyn Fn(&Desk) -> bool| {
        let path = path.to_owned();
        desk.rt.update(|app, _| super::picker::read(app, path, crate::screens::mods::windows::picker));
        for _ in 0..400 {
            desk.frame();
            if done(&desk) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("never read: {:?}", desk.written());
    };
    take(&bad, &|desk| desk.says(t().addons.panel.logo.unreadable));
    take(&good, &|desk| desk.there("mod-icon-own-0"));
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(!desk.says(t().addons.panel.logo.unreadable));
    desk.click("mod-set-save");
    let logo = desk.asked()[0]["settings"]["logo"].clone();
    assert!(logo.as_str().is_some_and(|logo| logo.starts_with("data:image/png;base64,")), "{logo}");
}

// ---- the field, as another page has it

/// The field over the pipeline being written, typed in the request of the mods.
fn described(app: &Snowkite, _: &mut rune::Cx<Snowkite>) -> rune::El {
    let words = super::DescribeWords { title: "Say it", label: None, send: "Send", busy: "Writing", follow: "Follow", asking: "It asks", see: "See" };
    super::describe(
        app,
        "field",
        words,
        app.state.teams.writer(""),
        &app.mods_page.request,
        |app| &mut app.mods_page.request,
        |app, _| app.mods_page.focused = Some("sent".to_owned()),
    )
}

#[test]
fn the_field_follows_who_writes_and_says_when_it_waits_or_gave_up() {
    use crate::screens::shared::media::testing;
    let mut rt = testing::window(None, described);
    let there = |rt: &Runtime<Snowkite>, key: &str| rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting);
    testing::click(&mut rt, "field-send");
    assert_eq!(rt.state.mods_page.focused, None, "nothing to send yet");
    testing::click(&mut rt, "field");
    rt.key(KeyEvent { key: Key::Text("A release".into()), mods: Mods::default() });
    testing::draw(&mut rt);
    testing::click(&mut rt, "field-send");
    assert_eq!(rt.state.mods_page.focused.as_deref(), Some("sent"));

    rt.state.mods_page.request = rune::TextEdit::default();
    let hears = |rt: &mut Runtime<Snowkite>, message: Value| {
        let text = message.to_string();
        rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        testing::draw(rt);
    };
    hears(&mut rt, json!({ "t": "hello", "sessions": [], "preferences": { "language": "en" } }));
    let (asked, _) = rt.state.state.edit(|state, effects| state.teams.describe_team(&state.store, "", "A release", Default::default(), effects));
    assert!(asked);
    testing::draw(&mut rt);
    let tree = rt.accessibility_json().to_string();
    assert!(there(&rt, "field-follow") && tree.contains("A release") && tree.contains("Writing"), "{tree}");

    let writer = |state: &str| json!({ "t": "session", "session": { "id": "w", "name": "Ada", "state": state, "cwd": "/w", "hidden": true } });
    hears(&mut rt, writer("work"));
    hears(&mut rt, writer("perm"));
    assert!(there(&rt, "field-see") && !there(&rt, "field-follow"));
    hears(&mut rt, writer("error"));
    assert!(there(&rt, "field-see") && rt.accessibility_json().to_string().contains("See"), "its answer says why");
    testing::click(&mut rt, "field-see");
    assert_eq!(rt.state.state.opened(), Some("w"));
}
