//! The four sections with real clicks and keys, and what they ask of the server.

mod qr_reader;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use atrium_core::net::link::{News, Outbox, news};
use atrium_core::state::desk::SettingsSection;
use atrium_core::words::{self, t};
use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};

use super::entries::parse_block;
use super::{clock, devices as links_devices, machines as links_machines};
use crate::screens::settings::main::Settings;
use crate::{Atrium, Place};

/// The settings as the window shows them.
fn body(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    col().w_full().h_full().children(app.state.desk.ui().settings_open.then(|| Settings::view(app, cx)))
}

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Atrium>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

impl Desk {
    fn new(size: (f32, f32), section: SettingsSection, hello: Value) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let mut spec = AppSpec::<Atrium>::without_init("Links", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Atrium::new(outbox, inbox, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut desk = Self { rt, up, sent };
        desk.hears(&hello);
        desk.open(Some(section));
        desk.said();
        desk
    }

    fn at(section: SettingsSection) -> Self {
        Self::new((1440.0, 4000.0), section, hello(json!({})))
    }

    fn open(&mut self, section: Option<SettingsSection>) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(section.is_some(), section, None)));
        self.draw();
    }

    fn hears(&mut self, message: &Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    /// Long enough for the settings to be saved.
    fn saves(&mut self) {
        for _ in 0..20 {
            self.rt.frame(0.1);
        }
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

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        }
        self.draw();
    }

    fn pastes(&mut self, words: &str) {
        self.rt.paste(words);
        self.draw();
    }

    /// Empties the field that has the keyboard.
    fn empties(&mut self) {
        for _ in 0..60 {
            self.rt.key(KeyEvent { key: Key::Backspace, mods: Mods::default() });
        }
        self.draw();
    }

    /// What was sent since the last time, but what the window asks by itself.
    fn said(&self) -> Vec<Value> {
        let said = self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("a message"));
        said.filter(|one| !["directories", "seen", "folderInfo", "conversations", "suggestRoots", "terminals"].contains(&one["t"].as_str().unwrap_or_default())).collect()
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn reads(&self, words: &str) -> bool {
        self.tree().contains(json!(words).to_string().trim_matches('"'))
    }
}

fn hello(more: Value) -> Value {
    let mut hello =
        json!({ "t": "hello", "sessions": [], "preferences": { "phoneAccess": true, "roots": ["/work"], "journalFolder": "/work" }, "roots": ["/work"], "onboarded": true });
    for (key, value) in more.as_object().expect("fields") {
        hello[key] = value.clone();
    }
    hello
}

const ONE: &str = "aaaaaaaa";
const TWO: &str = "bbbbbbbb";
const LINK: &str = "https://studio.tail0000aa.ts.net/link#0123456789abcdef.made-up-code-of-an-offer";

fn device(id: &str, name: &str, kind: &str) -> Value {
    json!({ "id": id, "name": name, "kind": kind, "via": "tailscale", "createdAt": 0, "lastSeenAt": clock() - 300_000.0, "lastAddress": "100.90.1.7", "notifications": kind == "mobile" })
}

fn devices(list: &[Value], pairing: Value) -> Value {
    let access = json!({ "tailscale": { "state": "ready", "address": "https://studio.tail0000aa.ts.net" } });
    json!({ "t": "devices", "state": { "devices": list, "pairing": pairing, "max": 5, "access": access } })
}

fn pairing(kind: &str, ms: f64, request: Value) -> Value {
    json!({ "via": "tailscale", "kind": kind, "url": LINK, "expiresAt": clock() + ms, "request": request })
}

fn asks(approved: bool) -> Value {
    let mut request = json!({ "id": "r1", "name": "Safari · iPhone", "code": "418207" });
    if approved {
        request["approved"] = json!(true);
    }
    request
}

#[test]
fn a_phone_is_not_added_before_the_access_works_and_the_missing_step_is_shown() {
    let mut desk = Desk::new((1440.0, 4000.0), SettingsSection::Devices, hello(json!({ "preferences": { "roots": ["/work"], "journalFolder": "/work" } })));
    let words = &t().settings.devices;
    desk.click("devices-add");
    assert!(desk.said().is_empty() || !desk.there("devices-notice"), "an unknown maximum is said, nothing is sent");
    desk.hears(&json!({ "t": "devices", "state": { "devices": [], "pairing": null, "max": 5, "access": { "tailscale": { "state": "off" } } } }));
    desk.click("devices-add");
    assert_eq!(desk.said(), Vec::<Value>::new());
    assert!(desk.reads(words.missing_step));
    // the keyboard is on what sets it right
    desk.key(Key::Enter);
    desk.saves();
    assert_eq!(desk.said(), [json!({ "t": "preferences", "preferences": { "phoneAccess": true } })]);
    assert!(desk.reads(&(words.waiting)(words.reasons.starting)), "wanted, and not there yet");
    desk.hears(&json!({ "t": "preferences", "preferences": { "phoneAccess": true }, "roots": [], "onboarded": true }));
    desk.hears(&devices(&[], Value::Null));
    assert!(!desk.reads(words.missing_step), "the step is done, its notice goes");
    desk.click("devices-add");
    assert_eq!(desk.said(), [json!({ "t": "deviceOffer", "via": "tailscale", "kind": "mobile" })]);
    desk.click("devices-add-computer");
    assert_eq!(desk.said(), [json!({ "t": "deviceOffer", "via": "tailscale", "kind": "computer" })]);
}

#[test]
fn what_keeps_tailscale_from_working_is_said_and_can_be_tried_again() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let access = json!({ "tailscale": { "state": "waiting", "reason": "httpsOff", "detail": "serve: no" } });
    desk.hears(&json!({ "t": "devices", "state": { "devices": [], "pairing": null, "max": 5, "access": access } }));
    let words = &t().settings.devices;
    assert!(desk.reads(&(words.waiting)(words.reasons.https_off)) && desk.reads(words.fixes.https_off[1]) && desk.reads(&(words.reason)("serve: no")));
    desk.click("access-retry");
    assert_eq!(desk.said(), [json!({ "t": "accessRetry" })]);
}

#[test]
fn a_full_house_is_said() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let five: Vec<Value> = (0..5).map(|at| device(&format!("device0{at}"), "A phone", "mobile")).collect();
    desk.hears(&devices(&five, Value::Null));
    desk.click("devices-add");
    assert_eq!(desk.said(), Vec::<Value>::new());
    assert!(desk.reads(&(t().settings.devices.full)(5.0)));
}

#[test]
fn the_link_of_a_pairing_is_written_only_when_asked_for() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.devices;
    desk.hears(&devices(&[], pairing("mobile", 100_000.0, Value::Null)));
    assert!(desk.reads(words.qr_label) && !desk.reads("made-up-code"));
    desk.click("pairing-link");
    assert!(desk.reads("made-up-code"));
    desk.click("pairing-link");
    assert!(!desk.reads("made-up-code"));
    desk.click("pairing-link");
    // another offer: its link is hidden again
    let mut next = pairing("mobile", 100_000.0, Value::Null);
    next["url"] = json!(format!("{LINK}-2"));
    desk.hears(&devices(&[], next));
    assert!(!desk.reads("made-up-code"));
    desk.click("pairing-cancel");
    assert_eq!(desk.said(), [json!({ "t": "deviceOfferCancel" })]);
    // a computer has no camera: its address is there to be copied
    desk.hears(&devices(&[], pairing("computer", 100_000.0, Value::Null)));
    assert!(desk.reads("made-up-code") && !desk.reads(words.qr_label));
}

#[test]
fn the_code_leaves_the_screen_when_it_ends_whoever_says_so() {
    let words = &t().settings.devices;
    let open = |ms: f64| {
        let mut desk = Desk::at(SettingsSection::Devices);
        desk.hears(&devices(&[], pairing("mobile", ms, Value::Null)));
        desk.click("pairing-link");
        assert!(desk.reads("made-up-code") && desk.there("pairing"));
        desk
    };
    let gone = |desk: &Desk| !desk.reads("made-up-code") && !desk.there("pairing") && !desk.reads(words.qr_label);

    let mut told = open(100_000.0);
    told.hears(&devices(&[], Value::Null));
    assert!(gone(&told), "the server says it is over");

    let mut cut = open(100_000.0);
    cut.cut();
    assert!(gone(&cut), "the offer lives in the server");

    let mut late = open(1_500.0);
    std::thread::sleep(std::time::Duration::from_millis(1_600));
    assert!(late.rt.next_wake().is_some(), "it wakes by itself");
    late.draw();
    assert!(gone(&late), "its time is over, and the server says nothing");
}

#[test]
fn who_asks_is_shown_with_the_digits_to_compare() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.devices;
    desk.hears(&devices(&[], pairing("mobile", 100_000.0, asks(false))));
    assert!(desk.reads(&(words.asks)("Safari · iPhone")) && desk.reads("418 207") && !desk.reads(words.qr_label));
    desk.click("pairing-refuse");
    desk.click("pairing-allow");
    let decided = |allow: bool| json!({ "t": "deviceDecide", "requestId": "r1", "allow": allow });
    assert_eq!(desk.said(), [decided(false), decided(true)]);
    desk.hears(&devices(&[], pairing("mobile", 100_000.0, asks(true))));
    assert!(desk.reads(words.linking) && !desk.there("pairing-allow") && !desk.reads("418 207"));
}

#[test]
fn a_device_is_renamed_and_revoked() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.devices;
    desk.hears(&devices(&[device(ONE, "Old phone", "mobile"), device(TWO, "Laptop", "computer")], Value::Null));
    desk.click(&format!("device-{ONE}-rename"));
    desk.empties();
    desk.key(Key::Enter);
    assert_eq!(desk.said(), Vec::<Value>::new(), "a device has a name");
    desk.types(&"é".repeat(45));
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "t": "deviceRename", "id": ONE, "name": "é".repeat(40) })]);
    assert!(!desk.there(&format!("device-{ONE}-name")));

    desk.click(&format!("device-{ONE}-revoke"));
    assert!(desk.reads(&(words.revoke_ask)("Old phone")));
    // the keyboard is on the button that does nothing
    desk.key(Key::Enter);
    assert_eq!(desk.said(), Vec::<Value>::new());
    desk.click(&format!("device-{ONE}-revoke"));
    desk.click(&format!("device-{ONE}-yes"));
    assert_eq!(desk.said(), [json!({ "t": "deviceRevoke", "id": ONE })]);

    desk.click("devices-all");
    assert!(desk.reads(&(words.revoke_all_ask)(2.0)));
    desk.click("devices-all-yes");
    assert_eq!(desk.said(), [json!({ "t": "deviceRevokeAll" })]);
}

#[test]
fn a_name_that_cannot_leave_stays_in_its_field() {
    let mut desk = Desk::at(SettingsSection::Devices);
    desk.hears(&devices(&[device(ONE, "Phone", "mobile")], Value::Null));
    desk.click(&format!("device-{ONE}-rename"));
    desk.types(" two");
    desk.cut();
    desk.click(&format!("device-{ONE}-save"));
    assert!(desk.there(&format!("device-{ONE}-name")) && desk.reads("Phone two"));
}

#[test]
fn two_permissions_switched_in_a_row_both_count_and_nothing_else_is_sent() {
    let mut desk = Desk::at(SettingsSection::Devices);
    desk.click("may-files");
    desk.click("may-branches");
    desk.saves();
    let permissions = json!({ "notes": true, "files": true, "branches": true, "triggers": false, "preferences": false, "full": false });
    assert_eq!(desk.said(), [json!({ "t": "preferences", "preferences": { "devicePermissions": permissions } })]);
}

#[test]
fn a_linked_device_neither_links_a_computer_nor_changes_what_devices_may_do() {
    let device = json!({ "device": { "id": ONE, "name": "Phone", "scope": { "messages": [], "preferences": [], "full": true }, "push": null } });
    let mut desk = Desk::new((1440.0, 4000.0), SettingsSection::Devices, hello(device));
    desk.hears(&devices(&[], Value::Null));
    assert!(desk.there("devices-add") && !desk.there("devices-add-computer") && !desk.there("may-full"));
}

#[test]
fn the_notifications_say_as_much_as_chosen() {
    let mut desk = Desk::at(SettingsSection::Devices);
    desk.click("push-detail-full");
    desk.saves();
    assert_eq!(desk.said(), [json!({ "t": "preferences", "preferences": { "pushDetail": "full" } })]);
    assert!(desk.reads(t().settings.devices.push_detail.examples.full));
}

fn machine(id: &str, state: &str) -> Value {
    json!({ "id": id, "name": "Workshop", "address": "https://workshop.tail0000aa.ts.net", "state": state, "version": "1.2.3", "seenAt": 0, "sessions": [] })
}

fn machines(list: &[Value], linking: Value) -> Value {
    json!({ "t": "machines", "machines": list, "linking": linking })
}

#[test]
fn a_machine_is_linked_by_its_address_and_the_digits_of_both_sides() {
    let mut desk = Desk::at(SettingsSection::Machines);
    let words = &t().settings.machines;
    desk.click("machine-address");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), Vec::<Value>::new());
    desk.pastes(" https://workshop.ts.net/computer#made-up ");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "t": "machineLink", "address": "https://workshop.ts.net/computer#made-up" })]);
    desk.hears(&machines(&[], json!({ "code": null })));
    assert!(desk.reads(words.reaching));
    desk.hears(&machines(&[], json!({ "code": "418207" })));
    assert!(desk.reads("418 207") && desk.reads(words.compare));
    desk.hears(&machines(&[], json!({ "code": null, "error": "Refused there." })));
    assert!(desk.reads("Refused there.") && desk.reads("made-up"), "the address is still there to try again");
    desk.click("machine-link");
    desk.hears(&machines(&[], json!({ "code": null })));
    desk.hears(&machines(&[], Value::Null));
    assert!(desk.reads(words.stopped), "a link that ends with no word is said");
    desk.click("machine-link");
    desk.hears(&machines(&[], json!({ "code": null })));
    desk.click("machine-cancel");
    desk.hears(&machines(&[], Value::Null));
    assert!(!desk.reads(words.stopped), "the user called it off");
    desk.hears(&machines(&[machine(ONE, "online")], Value::Null));
    assert!(desk.reads(&(words.one)("Workshop")) && !desk.there("machine-address"));
    assert_eq!(desk.rt.state.links.open.machines.address(), "", "the address was good once");
}

#[test]
fn an_address_the_server_would_drop_is_said() {
    let mut desk = Desk::at(SettingsSection::Machines);
    desk.click("machine-address");
    desk.pastes(&"a".repeat(501));
    desk.key(Key::Enter);
    assert_eq!(desk.said(), Vec::<Value>::new());
    assert!(desk.reads(&(t().common.notices.too_long)(500.0)));
}

#[test]
fn a_machine_is_tried_again_renamed_and_removed() {
    let mut desk = Desk::at(SettingsSection::Machines);
    let words = &t().settings.machines;
    desk.hears(&machines(&[machine(ONE, "offline")], Value::Null));
    assert!(desk.reads("Atrium 1.2.3"));
    desk.click(&format!("machine-{ONE}-retry"));
    desk.click(&format!("machine-{ONE}-rename"));
    desk.types(" 2");
    desk.click(&format!("machine-{ONE}-save"));
    desk.click(&format!("machine-{ONE}-remove"));
    assert!(desk.reads(&(words.revoke_there)("Workshop")), "it cannot hear it: it is to be revoked there");
    desk.click(&format!("machine-{ONE}-yes"));
    let id = |kind: &str| json!({ "t": kind, "id": ONE });
    assert_eq!(desk.said(), [id("machineRetry"), json!({ "t": "machineRename", "id": ONE, "name": "Workshop 2" }), id("machineRemove")]);
    // one that no longer knows this computer leaves its place to the next
    desk.hears(&machines(&[machine(ONE, "revoked")], Value::Null));
    assert!(desk.there("machine-address") && !desk.there(&format!("machine-{ONE}-retry")));
}

/// The language itself is one for all the tests: here it is given.
#[test]
fn dates_and_times_are_written_as_the_language_does() {
    use atrium_core::help::format::Locale::{En, Fr};
    use atrium_core::protocol::TimeFormat;
    use rune::time::LocalTime;

    let at = |ms: f64| LocalTime::at_offset(ms as i64, 0);
    let (afternoon, hour) = (1_797_343_500_000.0, 3_600_000.0);
    assert_eq!([Fr, En].map(|locale| links_devices::date(at(afternoon), locale)), ["15/12/2026", "12/15/2026"]);
    let there = |now: f64, locale, format| links_machines::last_there(at(afternoon), at(now), locale, &format);
    assert_eq!(there(afternoon + hour, Fr, TimeFormat::Auto), "14:05");
    assert_eq!(there(afternoon + hour, En, TimeFormat::Auto), "02:05 PM");
    assert_eq!(there(afternoon + 24.0 * hour, Fr, TimeFormat::H12), "15/12 02:05 PM");
    assert_eq!(there(afternoon + 24.0 * hour, En, TimeFormat::H24), "12/15 14:05");
}

#[test]
fn the_machines_are_in_the_order_of_the_server() {
    let mut desk = Desk::at(SettingsSection::Machines);
    let named = |id: &str, name: &str| {
        let mut machine = machine(id, "revoked");
        machine["name"] = json!(name);
        machine
    };
    desk.hears(&machines(&[named(TWO, "First one"), named(ONE, "Second one")], Value::Null));
    let tree = desk.tree();
    assert!(tree.find("First one") < tree.find("Second one") && tree.contains("Second one"));
}

const TOKEN: &str = "123456789:AAH-made-up-token-of-a-bot-000000";

fn bot(id: &str, more: Value) -> Value {
    let mut bot = json!({ "id": id, "kind": "telegram", "name": "Home", "username": "home_bot", "linked": true, "linkCode": null, "allSessions": true, "markRelayed": false, "model": "", "problem": null });
    for (key, value) in more.as_object().expect("fields") {
        bot[key] = value.clone();
    }
    bot
}

fn triggers(bots: &[Value], mcp: Value) -> Value {
    json!({ "t": "triggers", "state": { "triggers": [], "runs": [], "messengers": bots, "keys": {}, "hookBase": "", "externalMcp": mcp } })
}

#[test]
fn a_bot_with_a_bad_token_says_why_and_a_good_one_is_sent_and_forgotten() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    desk.click("bot-token");
    desk.pastes("not a token");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), Vec::<Value>::new());
    assert!(desk.reads(words.errors.token));
    assert!(!desk.reads("not a token"), "what is typed there is read by nobody");
    desk.empties();
    assert!(!desk.reads(words.errors.token));
    desk.pastes(TOKEN);
    desk.click("bot-name");
    desk.types("Mine");
    desk.click("bot-save");
    let messenger = json!({ "name": "Mine", "token": TOKEN, "allSessions": false, "markRelayed": false, "model": "" });
    assert_eq!(desk.said(), [json!({ "t": "saveMessenger", "messenger": messenger })]);
    assert!(!desk.reads(TOKEN));
    desk.hears(&triggers(&[bot(ONE, json!({ "linked": false, "linkCode": "abcd1234" }))], Value::Null));
    assert_eq!(desk.rt.state.links.open.bots.typed(), "", "the token is not kept");
    assert!(desk.reads(words.link_title) && !desk.reads("abcd1234"));
    desk.click(&format!("bot-{ONE}-hand"));
    assert!(desk.reads("/start abcd1234"));
}

#[test]
fn a_bot_that_cannot_be_sent_says_so_and_keeps_what_was_typed() {
    let mut desk = Desk::at(SettingsSection::Connections);
    desk.click("bot-token");
    desk.pastes(TOKEN);
    desk.cut();
    desk.click("bot-save");
    assert!(desk.reads(t().settings.no_server));
    assert_eq!(desk.rt.state.links.open.bots.typed(), TOKEN);
}

#[test]
fn a_token_telegram_refuses_is_replaced_in_place() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    desk.hears(&triggers(&[bot(ONE, json!({ "problem": "token" }))], Value::Null));
    assert!(desk.reads(words.problems.token) && desk.reads(words.problem));
    desk.click(&format!("bot-{ONE}-token"));
    desk.pastes("12345:short");
    desk.click(&format!("bot-{ONE}-replace"));
    assert!(desk.reads(words.errors.token));
    desk.click(&format!("bot-{ONE}-token"));
    desk.empties();
    desk.pastes(TOKEN);
    desk.key(Key::Enter);
    let sent = desk.said();
    assert_eq!((sent.len(), &sent[0]["id"], &sent[0]["messenger"]["token"], &sent[0]["messenger"]["name"]), (1, &json!(ONE), &json!(TOKEN), &json!("Home")));
    assert!(!desk.reads(TOKEN) && !desk.reads("12345:short"));
}

#[test]
fn a_bot_is_changed_tested_and_deleted_once_confirmed() {
    let mut desk = Desk::at(SettingsSection::Connections);
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    desk.click(&format!("bot-{ONE}-relayed"));
    desk.click(&format!("bot-{ONE}-name"));
    desk.types(" 2");
    desk.click(&format!("bot-{ONE}-test"));
    desk.click(&format!("bot-{ONE}-relink"));
    desk.click(&format!("bot-{ONE}-model-trigger"));
    desk.click(&format!("bot-{ONE}-model-option-opus"));
    let changed = |name: &str, relayed: bool, model: &str| json!({ "t": "saveMessenger", "id": ONE, "messenger": { "name": name, "allSessions": true, "markRelayed": relayed, "model": model } });
    let id = |kind: &str| json!({ "t": kind, "id": ONE });
    assert_eq!(desk.said(), [changed("Home", true, ""), changed("Home 2", false, ""), id("testMessenger"), id("relinkMessenger"), changed("Home", false, "opus")]);
    desk.click(&format!("bot-{ONE}-remove"));
    desk.key(Key::Enter);
    assert_eq!(desk.said(), Vec::<Value>::new(), "the keyboard is on the button that keeps it");
    desk.click(&format!("bot-{ONE}-remove"));
    desk.click(&format!("bot-{ONE}-yes"));
    assert_eq!(desk.said(), [id("deleteMessenger")]);
}

#[test]
fn a_forge_says_where_it_stands_once_it_is_on() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.forges;
    assert!(desk.reads(words.checking));
    let github = json!({ "forge": "github", "cli": "gh", "version": "2.60.0", "accounts": [{ "user": "sam", "host": "github.com" }] });
    desk.hears(&json!({ "t": "forges", "forges": [github, { "forge": "gitea", "cli": "gt", "accounts": [] }] }));
    let account = (words.account)("sam", "github.com");
    assert!(desk.reads(&(words.installed)("gh", "2.60.0")) && desk.reads(words.not_installed) && !desk.reads(&account));
    desk.click("forge-github");
    desk.saves();
    desk.click("forges-refresh");
    assert_eq!(desk.said(), [json!({ "t": "preferences", "preferences": { "forges": { "github": true } } }), json!({ "t": "forges" })]);
    assert!(desk.reads(&account));
}

#[test]
fn the_access_of_other_programs_is_opened_and_given_a_new_address() {
    let mut desk = Desk::at(SettingsSection::Connections);
    desk.click("access-enabled");
    desk.hears(&triggers(&[], json!("http://127.0.0.1:1/mcp/external/made-up")));
    assert!(desk.reads("claude mcp add --transport http open-space http://127.0.0.1:1/mcp/external/made-up"));
    desk.click("access-renew");
    desk.click("access-enabled");
    let set = |enabled: bool| json!({ "t": "externalMcp", "enabled": enabled });
    assert_eq!(desk.said(), [set(true), set(true), set(false)]);
}

fn stored(id: &str, name: &str, scope: &str, owner: Value) -> Value {
    json!({ "id": id, "name": name, "scope": scope, "owner": owner, "usedIn": ["/work/shop"], "lastUsed": { "at": 0, "by": "Fix the cart" } })
}

fn keys(list: &[Value]) -> Value {
    json!({ "t": "keys", "state": { "storage": "keychain", "keys": list } })
}

const VALUE: &str = "made-up-value-0000";

#[test]
fn keys_are_shown_by_name_and_added_without_their_value_ever_being_read() {
    let mut desk = Desk::at(SettingsSection::Keys);
    desk.hears(&keys(&[stored("k1", "SHOP_KEY", "project", json!("/work/shop")), stored("k2", "GONE_KEY", "trigger", json!("nobody"))]));
    let words = &t().settings.keys;
    assert!(desk.reads("SHOP_KEY") && desk.reads("shop") && desk.reads(&(words.trigger)(words.gone)) && desk.reads(words.storage.keychain));
    desk.click("keys-add");
    desk.types("NEW_KEY");
    desk.key(Key::Tab);
    desk.pastes(VALUE);
    assert!(desk.reads("NEW_KEY") && !desk.reads(VALUE));
    assert!(!format!("{:?}", desk.rt.elements()).contains(VALUE), "nor in what is drawn");
    desk.click("key-scope-trigger");
    desk.click("key-scope-option-/work/shop");
    desk.click("key-save");
    assert_eq!(desk.said(), [json!({ "t": "saveKey", "name": "NEW_KEY", "value": VALUE, "scope": { "kind": "project", "path": "/work/shop" } })]);
    assert!(!desk.there("key-form"));
}

#[test]
fn a_key_the_server_would_drop_is_not_lost() {
    let mut desk = Desk::at(SettingsSection::Keys);
    desk.hears(&keys(&[]));
    desk.click("keys-add");
    desk.types("not a name");
    desk.key(Key::Tab);
    desk.pastes(VALUE);
    desk.key(Key::Enter);
    assert!(desk.said().is_empty() && desk.there("key-form"));
    desk.click("entry-1-name");
    desk.empties();
    desk.types("A_NAME");
    desk.cut();
    desk.click("key-save");
    assert!(desk.there("key-form"), "it could not leave: it stays to be sent again");
}

#[test]
fn a_block_of_an_env_file_fills_the_rows_and_a_key_of_several_lines_stays_whole() {
    let mut desk = Desk::at(SettingsSection::Keys);
    desk.hears(&keys(&[]));
    let words = &t().composer.secrets;
    desk.click("keys-add");
    desk.pastes("# mine\nexport ONE_KEY=\"first value\"\n\nTWO_KEY = second\n");
    desk.click("entry-more");
    desk.types("PEM_KEY");
    desk.key(Key::Tab);
    desk.pastes("-----BEGIN-----\r\nmade up\r\n-----END-----\r\n");
    assert!(desk.reads(&(words.lines)(3.0)));
    assert!(!desk.reads("BEGIN") && !desk.reads("first value"));
    // the keyboard is on what saves them
    desk.key(Key::Enter);
    let saved = |name: &str, value: &str| json!({ "t": "saveKey", "name": name, "value": value, "scope": { "kind": "all" } });
    assert_eq!(desk.said(), [saved("ONE_KEY", "first value"), saved("TWO_KEY", "second"), saved("PEM_KEY", "-----BEGIN-----\nmade up\n-----END-----")]);
}

#[test]
fn a_block_is_read_as_the_page_reads_it() {
    let one = |name: &str, value: &str| Some(vec![(name.to_owned(), value.to_owned())]);
    assert_eq!(parse_block("A=1"), one("A", "1"));
    assert_eq!(parse_block("export A = 'x=y' "), one("A", "x=y"));
    assert_eq!(parse_block("A=\"open"), one("A", "\"open"));
    assert_eq!(parse_block("A=\""), one("A", "\""));
    assert_eq!(parse_block("exported=1"), one("exported", "1"));
    for lone in ["", "# only a comment", "sk-made-up", "1A=2", "A=1\nno name"] {
        assert_eq!(parse_block(lone), None, "{lone}");
    }
}

#[test]
fn a_key_is_replaced_and_deleted() {
    let mut desk = Desk::at(SettingsSection::Keys);
    desk.hears(&keys(&[stored("k1", "SHOP_KEY", "all", Value::Null)]));
    desk.click("key-k1-replace");
    desk.pastes(VALUE);
    desk.key(Key::Enter);
    desk.click("key-k1-remove");
    assert!(desk.reads(&(t().settings.keys.remove_ask)("SHOP_KEY")));
    desk.click("key-k1-yes");
    assert_eq!(desk.said(), [json!({ "t": "replaceKey", "id": "k1", "value": VALUE }), json!({ "t": "deleteKey", "id": "k1" })]);
}

#[test]
fn what_was_typed_goes_when_the_section_is_left() {
    for elsewhere in [None, Some(SettingsSection::About)] {
        let mut desk = Desk::at(SettingsSection::Keys);
        desk.hears(&keys(&[]));
        desk.click("keys-add");
        desk.key(Key::Tab);
        desk.pastes(VALUE);
        desk.open(elsewhere);
        desk.open(Some(SettingsSection::Keys));
        assert!(!desk.there("key-form"));
    }
}

#[test]
fn a_vault_that_does_not_last_takes_no_key() {
    let mut desk = Desk::at(SettingsSection::Keys);
    let words = &t().settings.keys;
    assert!(desk.reads(words.empty_memory) && !desk.there("keys-add"));
    desk.hears(&json!({ "t": "keys", "state": { "storage": "memory", "keys": [], "unreachable": { "triggers": {}, "mods": {} } } }));
    assert!(desk.reads(words.unreachable) && desk.reads(words.empty_session));
}

/// The tables become lists, with the same words and buttons.
#[test]
fn a_narrow_window_has_everything_too() {
    for width in [900.0, 480.0] {
        let mut desk = Desk::new((width, 4000.0), SettingsSection::Devices, hello(json!({})));
        desk.hears(&devices(&[device(ONE, "Phone", "mobile")], Value::Null));
        assert!(desk.reads("Phone") && desk.reads("100.90.1.7") && desk.reads(t().settings.devices.notifications_on));
        desk.click(&format!("device-{ONE}-revoke"));
        desk.click(&format!("device-{ONE}-yes"));
        assert_eq!(desk.said(), [json!({ "t": "deviceRevoke", "id": ONE })]);
        desk.open(Some(SettingsSection::Keys));
        desk.hears(&keys(&[stored("k1", "SHOP_KEY", "all", Value::Null)]));
        assert!(desk.reads("SHOP_KEY"));
        desk.click("key-k1-replace");
        assert!(desk.there("key-form"));
    }
}

#[test]
fn the_qr_code_is_read_as_the_link() {
    let modules = crate::kit::qr::encode(LINK).expect("a code");
    assert_eq!(qr_reader::read(&modules).as_deref(), Some(LINK));
}
