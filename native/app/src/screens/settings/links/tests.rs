//! The four sections with real clicks and keys, and what they ask of the server.

mod qr_reader;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::{self, t};

use super::clock;
use super::entries::parse_block;
use super::tiles::{last_there, sessions};
use crate::screens::settings::main::Settings;
use crate::{Place, Snowkite};

/// The settings as the window shows them; what other programs and bots go through on its own, wherever its groups are.
fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let ui = app.state.desk.ui();
    if ui.settings_open && ui.settings_section == SettingsSection::Connections {
        let groups = ["bots", "access", "forges"].map(|which| super::section(app, which, cx));
        return col().w_full().h_full().children(groups);
    }
    col().w_full().h_full().children(app.state.desk.ui().settings_open.then(|| Settings::view(app, cx)))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

impl Desk {
    fn new(size: (f32, f32), section: SettingsSection, hello: Value) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Links", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, inbox, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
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

fn off() -> Value {
    json!({ "t": "devices", "state": { "devices": [], "pairing": null, "max": 5, "access": { "tailscale": { "state": "off" } } } })
}

fn offered(kind: &str) -> Value {
    json!({ "t": "deviceOffer", "via": "tailscale", "kind": kind })
}

#[test]
fn a_phone_is_linked_in_three_steps() {
    let mut desk = Desk::new((1440.0, 4000.0), SettingsSection::Devices, hello(json!({ "preferences": { "roots": ["/work"], "journalFolder": "/work" } })));
    let words = &t().settings.devices;
    desk.hears(&off());
    desk.click("ghost-phone-link");
    assert!(desk.reads(words.steps.access) && desk.said().is_empty(), "no code before the access works");
    // the keyboard is on what turns it on
    desk.key(Key::Enter);
    desk.saves();
    assert_eq!(desk.said(), [json!({ "t": "preferences", "preferences": { "phoneAccess": true } })]);
    assert!(desk.there("link-access-state") && desk.reads(words.reasons.starting), "wanted, and not there yet");
    desk.hears(&json!({ "t": "preferences", "preferences": { "phoneAccess": true }, "roots": [], "onboarded": true }));
    desk.hears(&devices(&[], Value::Null));
    assert_eq!(desk.said(), [offered("mobile")], "the code is asked for as soon as it can be, once");
    assert!(desk.reads(words.preparing));
    desk.hears(&devices(&[], Value::Null));
    assert!(desk.said().is_empty());
    desk.hears(&devices(&[], pairing("mobile", 100_000.0, Value::Null)));
    assert!(desk.reads(words.qr_label) && desk.reads("Expires in 1:"));

    desk.hears(&devices(&[], pairing("mobile", 100_000.0, asks(false))));
    assert!(desk.reads(&(words.asks)("Safari · iPhone")) && desk.reads("418 207") && !desk.reads(words.qr_label));
    desk.click("pairing-allow");
    assert_eq!(desk.said(), [json!({ "t": "deviceDecide", "requestId": "r1", "allow": true })]);
    desk.hears(&devices(&[], pairing("mobile", 100_000.0, asks(true))));
    assert!(desk.reads(words.connecting) && !desk.there("pairing-allow") && !desk.there("link-back"));
    desk.hears(&devices(&[device(ONE, "Safari · iPhone", "mobile")], Value::Null));
    assert!(desk.reads(&(words.linked)("Safari · iPhone")) && desk.reads(words.goals.phone.done));
    // the keyboard is on what closes it
    desk.key(Key::Enter);
    assert!(!desk.there("link-dialog") && !desk.there("ghost-phone") && desk.there(&format!("device-{ONE}")));
    assert!(desk.said().is_empty());
}

#[test]
fn a_phone_refused_or_too_late_gets_a_new_code() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.devices;
    desk.hears(&devices(&[], Value::Null));
    desk.click("ghost-phone-link");
    desk.hears(&devices(&[], pairing("mobile", 100_000.0, asks(false))));
    desk.said();
    // the keyboard is never on the button that lets it in
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "t": "deviceDecide", "requestId": "r1", "allow": false })]);
    desk.hears(&devices(&[], Value::Null));
    assert!(desk.reads(words.ended) && desk.said().is_empty(), "no other code by itself");
    desk.click("link-again");
    assert_eq!(desk.said(), [offered("mobile")]);

    desk.hears(&devices(&[], pairing("mobile", 1_200.0, Value::Null)));
    desk.click("pairing-link");
    assert!(desk.reads("made-up-code"));
    std::thread::sleep(std::time::Duration::from_millis(1_300));
    assert!(desk.rt.next_wake().is_some(), "it wakes by itself");
    desk.draw();
    assert!(desk.reads(words.ended) && !desk.reads("made-up-code") && !desk.reads(words.qr_label), "its time is over, and the server says nothing");
}

#[test]
fn what_keeps_tailscale_from_working_is_said_and_can_be_tried_again() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let access = json!({ "tailscale": { "state": "waiting", "reason": "httpsOff", "detail": "serve: no" } });
    desk.hears(&json!({ "t": "devices", "state": { "devices": [], "pairing": null, "max": 5, "access": access } }));
    let words = &t().settings.devices;
    assert!(desk.reads(words.reasons.https_off) && desk.reads(words.fixes.https_off[1]) && desk.reads(&(words.reason)("serve: no")));
    assert!(desk.reads(words.here.states.waiting));
    desk.click("access-retry");
    desk.click("ghost-phone-link");
    // the same in the window that links
    desk.click("link-access-retry");
    assert_eq!(desk.said(), [json!({ "t": "accessRetry" }), json!({ "t": "accessRetry" })]);
}

#[test]
fn what_cannot_be_linked_now_says_why() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let five: Vec<Value> = (0..5).map(|at| device(&format!("device0{at}"), "A laptop", "computer")).collect();
    desk.hears(&devices(&five, Value::Null));
    desk.hears(&machines(&[machine(ONE, "online")], Value::Null));
    assert!(!desk.there("ghost-phone"), "once one is linked, the button says it");
    desk.click("devices-link");
    assert!(desk.reads(&(t().settings.devices.full)(5.0)) && desk.reads(&(t().settings.machines.one)("Workshop")));
    for goal in ["link-phone", "link-drive", "link-share"] {
        desk.click(goal);
    }
    assert!(desk.said().is_empty() && !desk.there("link-steps"));
}

#[test]
fn the_link_of_a_pairing_is_written_only_when_asked_for() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.devices;
    desk.hears(&devices(&[device(TWO, "A laptop", "computer")], Value::Null));
    desk.click("devices-link");
    desk.click("link-phone");
    desk.hears(&devices(&[], pairing("mobile", 100_000.0, Value::Null)));
    assert!(desk.reads(words.qr_label) && !desk.reads("made-up-code"));
    desk.click("pairing-link");
    assert!(desk.reads("made-up-code") && !desk.there("pairing-link"));
    // another offer: its link is hidden again
    let mut next = pairing("mobile", 100_000.0, Value::Null);
    next["url"] = json!(format!("{LINK}-2"));
    desk.hears(&devices(&[], next));
    assert!(!desk.reads("made-up-code"));
    desk.said();
    desk.click("link-back");
    assert_eq!(desk.said(), [json!({ "t": "deviceOfferCancel" })]);
    desk.hears(&devices(&[], Value::Null));
    // a computer has no camera: its address is there to be copied, with what it opens
    desk.click("link-share");
    assert_eq!(desk.said(), [offered("computer")]);
    desk.hears(&devices(&[], pairing("computer", 100_000.0, Value::Null)));
    assert!(desk.reads("made-up-code") && desk.reads(words.may) && !desk.reads(words.qr_label));
    desk.key(Key::Escape);
    assert_eq!(desk.said(), [json!({ "t": "deviceOfferCancel" })]);
    assert!(!desk.there("link-dialog"));
}

#[test]
fn a_server_that_goes_in_the_middle_ends_the_code_and_says_so() {
    words::follow(Some("en"));
    let words = &t().settings.devices;
    for shown in [true, false] {
        let mut desk = Desk::at(SettingsSection::Devices);
        desk.hears(&devices(&[], Value::Null));
        desk.click("ghost-phone-link");
        if shown {
            desk.hears(&devices(&[], pairing("mobile", 100_000.0, Value::Null)));
            desk.click("pairing-link");
        }
        desk.said();
        desk.cut();
        assert!(!desk.reads("made-up-code") && !desk.reads(words.qr_label), "the offer lives in the server");
        desk.hears(&hello(json!({})));
        desk.hears(&devices(&[], Value::Null));
        assert!(desk.reads(words.ended) && desk.said().is_empty(), "no other code by itself");
    }
}

#[test]
fn a_link_under_way_is_there_again_with_the_settings() {
    let mut desk = Desk::at(SettingsSection::Devices);
    desk.open(None);
    desk.hears(&devices(&[], pairing("computer", 100_000.0, asks(false))));
    desk.open(Some(SettingsSection::Devices));
    assert!(desk.reads("418 207") && desk.reads(t().settings.devices.goals.share.title));
    let mut other = Desk::at(SettingsSection::Devices);
    other.open(None);
    other.hears(&machines(&[], json!({ "code": "418207" })));
    other.open(Some(SettingsSection::Devices));
    assert!(other.reads("418 207") && other.reads(t().settings.devices.goals.drive.title));
}

/// Opens the menu of a tile, then what it says.
fn asked(desk: &mut Desk, tile: &str, what: &str) {
    desk.click(&format!("{tile}-more-trigger"));
    desk.click(what);
}

#[test]
fn a_device_is_renamed_and_removed_from_its_menu() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.devices;
    let two = [device(ONE, "Old phone", "mobile"), device(TWO, "Laptop", "computer")];
    let phone = format!("device-{ONE}");
    desk.hears(&devices(&two, Value::Null));
    asked(&mut desk, &phone, "device-rename");
    desk.empties();
    desk.key(Key::Enter);
    assert!(desk.said().is_empty(), "a device has a name");
    desk.types(&"é".repeat(45));
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "t": "deviceRename", "id": ONE, "name": "é".repeat(40) })]);
    assert!(!desk.there("device-name"));

    asked(&mut desk, &phone, "device-remove");
    assert!(desk.reads(&(words.revoke_ask)("Old phone")) && desk.reads(words.revoke_text));
    // the keyboard is on the button that does nothing
    desk.key(Key::Enter);
    assert!(desk.said().is_empty() && !desk.there("device-ask-yes"));
    asked(&mut desk, &phone, "device-remove");
    desk.click("device-ask-yes");
    assert_eq!(desk.said(), [json!({ "t": "deviceRevoke", "id": ONE })]);

    desk.click("devices-all");
    assert!(desk.reads(&(words.revoke_all_ask)(2.0)));
    desk.click("device-ask-yes");
    assert_eq!(desk.said(), [json!({ "t": "deviceRevokeAll" })]);

    // removed elsewhere meanwhile: there is nothing left to ask
    asked(&mut desk, &phone, "device-remove");
    desk.hears(&devices(&two[1..], Value::Null));
    assert!(!desk.there("device-ask-yes"));
}

#[test]
fn a_name_that_cannot_leave_stays_in_its_field() {
    let mut desk = Desk::at(SettingsSection::Devices);
    desk.hears(&devices(&[device(ONE, "Phone", "mobile")], Value::Null));
    asked(&mut desk, &format!("device-{ONE}"), "device-rename");
    desk.types(" two");
    desk.cut();
    desk.click("device-save");
    assert!(desk.there("device-name") && desk.reads("Phone two"));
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
    desk.hears(&machines(&[machine(TWO, "online")], Value::Null));
    assert!(desk.there("ghost-phone") && !desk.there("ghost-computer") && !desk.there("may-full") && !desk.there(&format!("machine-{TWO}")));
    // one thing to link: it is not asked which
    assert!(!desk.there("devices-link"), "the tile alone, while nothing is linked");
    desk.click("ghost-phone-link");
    assert!(desk.there("link-steps") && !desk.there("link-goals") && !desk.there("link-back"));
    assert_eq!(desk.said(), [offered("mobile")]);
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

/// What the machine says to this window, with its sessions.
fn spoke(id: &str, sessions: &[Value]) -> Value {
    json!({ "t": "machine", "id": id, "sessions": sessions, "hello": {} })
}

fn session(id: &str, machine: Option<&str>, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": id, "cwd": "/work", "state": "wait", "stateSince": 1000, "createdAt": 0, "turns": 1, "resumable": true, "lastSeq": 2 });
    if let Some(machine) = machine {
        session["machine"] = json!(machine);
    }
    for (key, value) in more.as_object().expect("fields") {
        session[key] = value.clone();
    }
    session
}

#[test]
fn a_computer_is_linked_by_its_address_and_the_digits_of_both_sides() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.machines;
    desk.click("ghost-computer-link");
    assert!(desk.reads(words.steps.open) && desk.reads("~/snowkite/current/snowkite-server machine link"));
    // the keyboard is in the field
    desk.key(Key::Enter);
    assert!(desk.said().is_empty());
    desk.pastes(" https://workshop.ts.net/computer#made-up ");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "t": "machineLink", "address": "https://workshop.ts.net/computer#made-up" })]);
    desk.hears(&machines(&[], json!({ "code": null })));
    assert!(desk.reads(words.reaching));
    desk.click("machine-link");
    assert!(desk.said().is_empty(), "once is enough");
    desk.hears(&machines(&[], json!({ "code": "418207" })));
    assert!(desk.reads("418 207") && desk.reads(words.compare) && desk.reads(words.allow_there));
    desk.hears(&machines(&[], json!({ "code": null, "error": "Refused there." })));
    assert!(desk.reads("Refused there.") && desk.reads("made-up"), "the address is still there to try again");
    desk.click("machine-link");
    desk.hears(&machines(&[], json!({ "code": null })));
    desk.hears(&machines(&[], Value::Null));
    assert!(desk.reads(words.stopped), "a link that ends with no word is said");
    desk.click("machine-link");
    desk.hears(&machines(&[], json!({ "code": null })));
    desk.said();
    desk.click("link-back");
    assert_eq!(desk.said(), [json!({ "t": "machineLinkCancel" })]);
    desk.hears(&machines(&[], Value::Null));
    desk.click("link-drive");
    assert!(!desk.reads(words.stopped), "the user called it off");
    assert_eq!(desk.rt.state.links.open.link.address(), "");
    desk.pastes("https://workshop.ts.net/computer#made-up");
    desk.hears(&machines(&[], json!({ "code": "418207" })));
    desk.hears(&machines(&[machine(ONE, "online")], Value::Null));
    assert!(desk.reads(&(t().settings.devices.linked)("Workshop")));
    assert_eq!(desk.rt.state.links.open.link.address(), "", "the address was good once");
    desk.said();
    // the keyboard is on the session to start there
    desk.key(Key::Enter);
    let ui = desk.rt.state.state.desk.ui();
    assert!(!ui.settings_open);
    assert_eq!(ui.new_session.as_ref().and_then(|draft| draft.machine.as_deref()), Some(ONE));
}

#[test]
fn a_computer_being_linked_when_the_server_goes_is_told_as_stopped() {
    let mut desk = Desk::at(SettingsSection::Devices);
    desk.click("ghost-computer-link");
    desk.pastes("https://workshop.ts.net/computer#made-up");
    desk.hears(&machines(&[], json!({ "code": "418207" })));
    desk.cut();
    assert!(desk.reads(t().settings.machines.stopped) && !desk.reads("418 207"));
    assert!(desk.reads("made-up"), "the address is still there to try again");
    // the server was still at it: what it says holds
    desk.hears(&hello(json!({})));
    desk.hears(&machines(&[], json!({ "code": "418207" })));
    assert!(desk.reads("418 207"));
}

#[test]
fn an_address_the_server_would_drop_is_said() {
    let mut desk = Desk::at(SettingsSection::Devices);
    desk.click("ghost-computer-link");
    desk.pastes(&"a".repeat(501));
    desk.key(Key::Enter);
    assert!(desk.said().is_empty());
    let toasts = &desk.rt.state.state.desk.ui().toasts;
    assert_eq!(toasts.last().map(|toast| toast.text.clone()), Some((t().common.notices.too_long)(500.0)));
}

#[test]
fn a_machine_is_tried_again_renamed_and_removed() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.machines;
    let tile = format!("machine-{ONE}");
    desk.hears(&machines(&[machine(ONE, "offline")], Value::Null));
    assert!(desk.reads("Snowkite 1.2.3") && !desk.there("ghost-computer"));
    desk.click(&format!("{tile}-retry"));
    asked(&mut desk, &tile, "device-rename");
    desk.types(" 2");
    desk.click("device-save");
    asked(&mut desk, &tile, "device-remove");
    assert!(desk.reads(&(words.remove_ask)("Workshop")) && desk.reads(words.remove_text));
    assert!(desk.reads(&(words.revoke_there)("Workshop")), "it cannot hear it: it is to be revoked there");
    assert_eq!(desk.said().len(), 2, "nothing is removed before the answer");
    desk.click("device-ask-yes");
    assert_eq!(desk.said(), [json!({ "t": "machineRemove", "id": ONE })]);
    // one that no longer knows this computer leaves its place to the next
    desk.hears(&machines(&[machine(ONE, "revoked")], Value::Null));
    assert!(desk.reads(words.revoked) && !desk.there(&format!("{tile}-retry")));
    desk.click("devices-link");
    desk.click("link-drive");
    assert!(desk.there("machine-address"));
}

#[test]
fn a_machine_cut_then_back_keeps_its_sessions_and_says_since_when() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let words = &t().settings.machines;
    let theirs = session(&format!("{ONE}_s1"), Some(ONE), json!({}));
    desk.hears(&machines(&[machine(ONE, "online")], Value::Null));
    desk.hears(&spoke(ONE, std::slice::from_ref(&theirs)));
    assert!(desk.reads(words.states.online) && desk.reads("Snowkite 1.2.3 · 1 session"));
    desk.hears(&machines(&[machine(ONE, "offline")], Value::Null));
    let since = (words.offline_since)("");
    assert!(desk.reads(since.trim_end()) && desk.reads("Snowkite 1.2.3 · 1 session"));
    desk.hears(&spoke(ONE, &[theirs]));
    assert!(desk.reads(words.states.online) && !desk.reads(since.trim_end()));
}

/// A screen shows the first five sessions of its own computer, as the list has them.
#[test]
fn a_screen_shows_where_the_first_sessions_of_its_computer_are() {
    use snowkite_core::state::list::status::Status;
    let mut desk = Desk::at(SettingsSection::Devices);
    let mut own: Vec<Value> = (0..5).map(|at| session(&format!("s{at}"), None, json!({ "createdAt": at }))).collect();
    own.push(session("asks", None, json!({ "state": "work", "permissions": [{ "id": "p", "tool": "Bash", "input": {} }] })));
    desk.hears(&hello(json!({ "sessions": own })));
    desk.hears(&machines(&[machine(ONE, "online")], Value::Null));
    desk.hears(&spoke(ONE, &[session(&format!("{ONE}_s1"), Some(ONE), json!({ "state": "work" }))]));
    let (count, rows) = sessions(&desk.rt.state, None);
    assert_eq!((count, rows.len(), rows[0]), (6, 5, Some(Status::Permission)));
    assert_eq!(sessions(&desk.rt.state, Some(ONE)), (1, vec![Some(Status::Working)]));
}

/// The page with nothing linked, then with six: nothing is under another, nor out of the window.
#[test]
fn the_tiles_hold_in_the_window_with_none_and_with_six() {
    for width in [1440.0, 900.0, 480.0] {
        let mut desk = Desk::new((width, 6000.0), SettingsSection::Devices, hello(json!({})));
        desk.hears(&devices(&[], Value::Null));
        let place = |desk: &Desk, key: &str| desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect;
        let check = |desk: &Desk, keys: &[String]| {
            let all: Vec<[f32; 4]> = keys.iter().map(|key| place(desk, key)).collect();
            for (at, [x, y, w, h]) in all.iter().enumerate() {
                assert!(*x >= 0.0 && x + w <= width + 0.5 && *w >= 200.0 && *h >= 168.0, "{} at {width}: {:?}", keys[at], all[at]);
                for [x2, y2, w2, h2] in &all[at + 1..] {
                    assert!(x + w <= x2 + 0.5 || x2 + w2 <= x + 0.5 || y + h <= y2 + 0.5 || y2 + h2 <= y + 0.5, "{} at {width}", keys[at]);
                }
            }
        };
        check(&desk, &["device-here", "ghost-phone", "ghost-computer"].map(str::to_owned));
        let five: Vec<Value> = (0..5).map(|at| device(&format!("device0{at}"), "A phone with quite a long name for a tile", "mobile")).collect();
        desk.hears(&devices(&five, Value::Null));
        desk.hears(&machines(&[machine(ONE, "older")], Value::Null));
        let keys = (0..5).map(|at| format!("device-device0{at}")).chain(["device-here".to_owned(), format!("machine-{ONE}")]);
        check(&desk, &keys.collect::<Vec<_>>());
        assert!(!desk.there("ghost-phone") && !desk.there("ghost-computer"));
    }
}

#[test]
fn the_tiles_fill_their_lines_and_are_as_high_as_each_other() {
    for (width, linked, across) in [(1440.0, 0, 3), (1440.0, 2, 4), (1100.0, 2, 2), (1100.0, 1, 2)] {
        let mut desk = Desk::new((width, 6000.0), SettingsSection::Devices, hello(json!({})));
        let phones: Vec<Value> = (0..linked).map(|at| device(&format!("device0{at}"), "A phone", "mobile")).collect();
        desk.hears(&devices(&phones, Value::Null));
        desk.hears(&machines(&if linked > 1 { vec![machine(ONE, "older")] } else { vec![] }, Value::Null));
        desk.rt.elements();
        let place = |key: &str| desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect;
        let mut keys = vec!["device-here".to_owned()];
        keys.extend((0..linked).map(|at| format!("device-device0{at}")));
        if linked > 1 {
            keys.push(format!("machine-{ONE}"));
        }
        if linked == 0 {
            keys.extend(["ghost-computer", "ghost-phone"].map(str::to_owned));
        }
        let all: Vec<[f32; 4]> = keys.iter().map(|key| place(key)).collect();
        assert_eq!(all.iter().filter(|one| (one[1] - all[0][1]).abs() < 0.5).count(), across, "{width} {linked}: {all:?}");
        for [_, top, wide, high] in &all {
            let beside = all.iter().filter(|one| (one[1] - top).abs() < 0.5);
            assert!(beside.clone().count() == across && beside.clone().all(|one| (one[3] - high).abs() < 1.0 && (one[2] - wide).abs() < 1.0), "{width} {linked}: {all:?}");
        }
    }
}

#[test]
fn no_tile_is_left_alone_on_a_line_of_several() {
    use super::tiles::tile_rows;
    assert_eq!(tile_rows(3, 624.0), Some(vec![3]));
    assert_eq!((tile_rows(4, 624.0), tile_rows(5, 624.0)), (Some(vec![2, 2]), Some(vec![3, 2])));
    assert_eq!((tile_rows(1, 624.0), tile_rows(3, 412.0), tile_rows(3, 330.0)), (None, None, Some(vec![1; 3])));
}

/// The language itself is one for all the tests: here it is given.
#[test]
fn dates_and_times_are_written_as_the_language_does() {
    use rune::time::LocalTime;
    use snowkite_core::help::format::Locale::{En, Fr};
    use snowkite_core::protocol::TimeFormat;

    let at = |ms: f64| LocalTime::at_offset(ms as i64, 0);
    let (afternoon, hour) = (1_797_343_500_000.0, 3_600_000.0);
    let there = |now: f64, locale, format| last_there(at(afternoon), at(now), locale, &format);
    assert_eq!(there(afternoon + hour, Fr, TimeFormat::Auto), "14:05");
    assert_eq!(there(afternoon + hour, En, TimeFormat::Auto), "02:05 PM");
    assert_eq!(there(afternoon + 24.0 * hour, Fr, TimeFormat::H12), "15/12 02:05 PM");
    assert_eq!(there(afternoon + 24.0 * hour, En, TimeFormat::H24), "12/15 14:05");
}

#[test]
fn the_machines_are_in_the_order_of_the_server() {
    let mut desk = Desk::at(SettingsSection::Devices);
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

/// A bot nobody linked yet, as the server says it once Telegram gave its name.
fn to_link(id: &str) -> Value {
    bot(id, json!({ "linked": false, "linkCode": "abcd1234" }))
}

fn saves_token(id: Option<&str>, name: &str) -> Value {
    let messenger = json!({ "kind": "telegram", "name": name, "token": TOKEN, "allSessions": id.is_some(), "markRelayed": false, "model": "" });
    let mut message = json!({ "t": "saveMessenger", "messenger": messenger });
    if let Some(id) = id {
        message["id"] = json!(id);
    }
    message
}

#[test]
fn a_bot_is_linked_from_nothing_in_three_steps() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    let service = &words.services.telegram;
    desk.hears(&triggers(&[], Value::Null));
    assert!(desk.reads(words.invite_title) && desk.reads(words.intro) && !desk.there("bots-add"));
    desk.click("bots-link-telegram");
    assert!(desk.reads(service.create_text) && desk.reads(service.token_hint) && desk.there("bot-father"));
    // the keyboard is in the field
    desk.key(Key::Enter);
    desk.pastes("not a token");
    assert!(!desk.reads("not a token"), "what is typed there is read by nobody");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), Vec::<Value>::new());
    assert!(desk.reads(service.not_token));
    desk.empties();
    assert!(!desk.reads(service.not_token));
    desk.pastes(TOKEN);
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [saves_token(None, "Telegram")]);
    assert!(desk.reads(&(words.checking)("Telegram")));
    desk.click("bot-next");
    assert!(desk.said().is_empty(), "once is enough");

    // Telegram has not said its name yet
    desk.hears(&triggers(&[bot(ONE, json!({ "linked": false, "linkCode": "abcd1234", "username": null }))], Value::Null));
    assert_eq!(desk.rt.state.links.open.bots.typed(), "", "the token is not kept");
    assert!(desk.reads(&(words.checking)("Telegram")) && !desk.there("bot-token") && !desk.reads(words.qr_label));
    desk.hears(&triggers(&[to_link(ONE)], Value::Null));
    assert!(desk.reads(words.qr_label) && desk.reads(words.waiting_phone) && desk.reads(words.scan));
    // the phone never comes: it waits, and the code can be sent by hand
    assert!(!desk.reads("abcd1234"));
    desk.click("bot-by-hand");
    assert!(desk.reads("/start abcd1234") && !desk.there("bot-by-hand"));
    desk.hears(&triggers(&[bot(ONE, json!({ "linked": false, "linkCode": "efgh5678" }))], Value::Null));
    assert!(desk.reads("/start efgh5678") && !desk.reads("abcd1234"), "a code that is over is replaced");

    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    assert!(desk.reads(&(words.done_title)("Telegram")) && desk.reads(words.linked_text));
    desk.click("bot-test");
    assert_eq!(desk.said(), [json!({ "t": "testMessenger", "id": ONE })]);
    desk.click("bot-finish");
    assert!(!desk.there("bot-linking-dialog") && !desk.reads(words.invite_title) && desk.reads("@home_bot") && desk.reads(words.linked));
    assert!(desk.said().is_empty());
}

/// The keys of a new bot of this app typed and sent; what was sent.
fn adds(desk: &mut Desk, kind: &str, keys: &[&str]) -> Value {
    desk.click(&format!("bots-link-{kind}"));
    for key in keys {
        desk.pastes(key);
        desk.key(Key::Enter);
    }
    let said = desk.said();
    assert_eq!(said.len(), 1, "{said:?}");
    said[0].clone()
}

#[test]
fn a_discord_bot_is_linked_by_a_code_sent_in_private() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    let service = &words.services.discord;
    desk.click("bots-link-discord");
    assert!(desk.reads(service.create_text) && desk.reads(&(words.link)("Discord")) && !desk.there("bot-app-token"));
    desk.pastes(TOKEN);
    desk.key(Key::Enter);
    assert!(desk.said().is_empty() && desk.reads(service.not_token), "a key of Telegram");
    desk.key(Key::Escape);
    let token = format!("{}.abcdef.{}", "M".repeat(26), "x".repeat(38));
    let messenger = json!({ "kind": "discord", "name": "Discord", "token": token, "allSessions": false, "markRelayed": false, "model": "" });
    assert_eq!(adds(&mut desk, "discord", &[&token]), json!({ "t": "saveMessenger", "messenger": messenger }));
    // one of Telegram added elsewhere meanwhile is not it
    let discord = |more: Value| {
        let mut bot = bot(TWO, json!({ "kind": "discord", "username": "snow", "linked": false, "linkCode": "abcd1234" }));
        bot.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        bot
    };
    desk.hears(&triggers(&[to_link(ONE)], Value::Null));
    assert!(desk.there("bot-token"));
    desk.hears(&triggers(&[to_link(ONE), discord(json!({}))], Value::Null));
    assert!(desk.reads(&(words.checking)("Discord")) && !desk.there("bot-token"));
    desk.hears(&triggers(&[discord(json!({ "install": "https://discord.com/oauth2/authorize?client_id=1", "chat": "https://discord.com/users/2" }))], Value::Null));
    assert!(desk.reads(words.discord_chat) && desk.reads("abcd1234") && desk.there("bot-install") && desk.there("bot-here") && desk.reads(words.waiting_code));
    assert!(!desk.reads("/start") && !desk.reads(words.qr_label));
    desk.hears(&triggers(&[discord(json!({ "linked": true, "linkCode": null }))], Value::Null));
    assert!(desk.reads(&(words.done_title)("Discord")));
}

#[test]
fn a_slack_app_is_given_its_two_keys() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    let (bot_key, app_key) = (format!("xoxb-{}", "1".repeat(40)), format!("xapp-1-A1-{}", "1".repeat(40)));
    // Enter in the first goes to the second
    let said = adds(&mut desk, "slack", &[&bot_key, &app_key]);
    assert_eq!((&said["messenger"]["token"], &said["messenger"]["appToken"]), (&json!(bot_key), &json!(app_key)));
    assert!(!format!("{:?}", desk.rt.elements()).contains("xapp-1"), "neither is drawn");
    let slack = bot(ONE, json!({ "kind": "slack", "linked": false, "linkCode": "abcd1234", "chat": "https://slack.com/app_redirect?app=A1" }));
    desk.hears(&triggers(std::slice::from_ref(&slack), Value::Null));
    assert!(desk.reads(words.slack_chat) && desk.reads("abcd1234") && !desk.there("bot-install"));
    desk.key(Key::Escape);
    asked(&mut desk, &format!("bot-{ONE}"), "bot-remove");
    assert!(desk.reads(words.services.slack.confirm));
}

#[test]
fn a_token_telegram_refuses_is_said_and_replaced() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    let service = &words.services.telegram;
    desk.click("bots-link-telegram");
    desk.pastes(TOKEN);
    desk.key(Key::Enter);
    desk.said();
    let refused = bot(ONE, json!({ "linked": false, "linkCode": "abcd1234", "username": null, "problem": "token" }));
    desk.hears(&triggers(std::slice::from_ref(&refused), Value::Null));
    assert!(desk.reads(service.wrong_token) && desk.there("bot-token") && !desk.reads(&(words.checking)("Telegram")));
    // closed on it: its tile says the same, and what to do
    desk.key(Key::Escape);
    assert!(!desk.there("bot-token") && desk.reads(words.problem) && desk.reads(service.wrong_token) && desk.reads(words.replace_token));
    desk.click(&format!("bot-{ONE}-link"));
    assert!(desk.said().is_empty(), "no phone to forget");
    desk.pastes("12345:short");
    desk.key(Key::Enter);
    assert!(desk.reads(service.not_token) && desk.said().is_empty());
    desk.empties();
    desk.pastes(TOKEN);
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [saves_token(Some(ONE), "Home")]);
    assert!(desk.reads(&(words.checking)("Telegram")));
    // refused again: it is asked again, in an empty field
    desk.hears(&triggers(&[refused], Value::Null));
    assert!(desk.reads(service.wrong_token) && desk.there("bot-token"));
    assert_eq!(desk.rt.state.links.open.bots.typed(), "");
    desk.hears(&triggers(&[to_link(ONE)], Value::Null));
    assert!(desk.reads(words.qr_label) && !desk.there("bot-token"));
}

#[test]
fn a_token_is_never_drawn_read_nor_written() {
    let mut desk = Desk::at(SettingsSection::Connections);
    desk.click("bots-link-telegram");
    desk.pastes(TOKEN);
    let hidden = |desk: &Desk| !desk.reads(TOKEN) && !format!("{:?}", desk.rt.elements()).contains(TOKEN);
    assert!(hidden(&desk), "typed");
    desk.key(Key::Enter);
    assert!(hidden(&desk), "sent");
    let sent = snowkite_core::protocol::MessengerInput { token: Some(snowkite_core::protocol::Secret(TOKEN.to_owned())), ..Default::default() };
    assert!(!format!("{sent:?}").contains(TOKEN), "nor in what a log would have of it");
    // left without a word: nothing of it is there again
    desk.key(Key::Escape);
    desk.click("bots-link-telegram");
    assert_eq!(desk.rt.state.links.open.bots.typed(), "");
}

#[test]
fn a_server_that_goes_while_a_bot_is_linked_says_so_and_keeps_the_token() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    desk.click("bots-link-telegram");
    desk.pastes(TOKEN);
    desk.key(Key::Enter);
    desk.said();
    desk.cut();
    assert!(desk.reads(t().settings.no_server) && !desk.reads(&(words.checking)("Telegram")));
    assert_eq!(desk.rt.state.links.open.bots.typed(), TOKEN);
    desk.key(Key::Enter);
    assert!(desk.reads(t().settings.no_server) && desk.said().is_empty(), "nor can it be sent then");
    // it had it all the same: the bot is there when it comes back, and is not added twice
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello(json!({})));
    assert!(desk.said().iter().all(|one| one["t"] != "saveMessenger"), "nothing is sent by itself");
    desk.hears(&triggers(&[to_link(ONE)], Value::Null));
    assert!(desk.reads(words.qr_label));
    assert_eq!(desk.rt.state.links.open.bots.typed(), "");
}

#[test]
fn another_bot_is_not_taken_for_the_one_being_linked() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    desk.click("bots-add");
    desk.click("bots-pick-telegram");
    // added from another window meanwhile
    desk.hears(&triggers(&[bot(ONE, json!({})), to_link(TWO)], Value::Null));
    assert!(desk.there("bot-token") && !desk.reads(words.qr_label));
    desk.key(Key::Escape);
    desk.click(&format!("bot-{TWO}-link"));
    assert!(desk.reads(words.qr_label));
    // deleted elsewhere: there is nothing left to link
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    assert!(!desk.there("bot-linking-dialog"));
}

#[test]
fn a_linked_phone_is_replaced_by_another() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    asked(&mut desk, &format!("bot-{ONE}"), "bot-relink");
    assert_eq!(desk.said(), [json!({ "t": "relinkMessenger", "id": ONE })]);
    assert!(!desk.reads(&(words.done_title)("Telegram")), "the phone of before is not the one waited for");
    desk.hears(&triggers(&[to_link(ONE)], Value::Null));
    assert!(desk.reads(words.qr_label));
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    assert!(desk.reads(&(words.done_title)("Telegram")));
    // the keyboard is on what closes it
    desk.key(Key::Enter);
    assert!(!desk.there("bot-linking-dialog") && desk.said().is_empty());
    // with no server it is said, and nothing is forgotten
    desk.cut();
    asked(&mut desk, &format!("bot-{ONE}"), "bot-relink");
    assert!(!desk.there("bot-linking-dialog") && desk.reads(words.linked));
}

/// Not linked yet, or one of the four reasons Telegram gives: each says what it is and what is left to do.
#[test]
fn each_problem_of_a_bot_has_its_words_and_what_sets_it_right() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    let service = &words.services.telegram;
    let button = format!("bot-{ONE}-link");
    desk.hears(&triggers(&[to_link(ONE)], Value::Null));
    assert!(desk.reads(words.waiting) && desk.reads(words.link_short) && !desk.reads(words.problem));
    let (chat, elsewhere, network) = ((words.problems.chat)("Telegram"), (words.problems.elsewhere)(), (words.problems.network)("Telegram"));
    let problems = [("token", service.wrong_token, Some(words.replace_token)), ("chat", &*chat, Some(words.link_short))];
    for (problem, said, action) in problems.into_iter().chain([("elsewhere", &*elsewhere, None), ("network", &*network, None)]) {
        desk.hears(&triggers(&[bot(ONE, json!({ "problem": problem }))], Value::Null));
        assert!(desk.reads(words.problem) && desk.reads(said), "{problem}");
        assert_eq!((desk.there(&button), action.is_none_or(|action| desk.reads(action))), (action.is_some(), true), "{problem}");
        // what does not work is neither tested nor linked again from the menu
        desk.click(&format!("bot-{ONE}-more-trigger"));
        assert!(desk.there("bot-settings") && desk.there("bot-remove") && !desk.there("bot-test") && !desk.there("bot-relink"), "{problem}");
        desk.key(Key::Escape);
    }
    // the chat refuses it: another phone is waited for, and the reason goes with the answer
    desk.hears(&triggers(&[bot(ONE, json!({ "problem": "chat" }))], Value::Null));
    desk.click(&button);
    assert_eq!(desk.said(), [json!({ "t": "relinkMessenger", "id": ONE })]);
    desk.hears(&triggers(&[bot(ONE, json!({ "linked": false, "linkCode": "abcd1234", "problem": "network" }))], Value::Null));
    assert!(desk.there("bot-linking-dialog") && desk.reads(words.qr_label) && desk.reads(&network));
    // nothing but its words to be on: the keyboard still closes it
    desk.hears(&triggers(&[bot(ONE, json!({ "linked": false, "username": null, "problem": "network" }))], Value::Null));
    desk.key(Key::Escape);
    assert!(!desk.there("bot-linking-dialog"));
}

#[test]
fn ten_bots_at_most() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let many = |count: usize| -> Vec<Value> { (0..count).map(|at| bot(&format!("bot{at:05}"), json!({}))).collect() };
    desk.hears(&triggers(&many(9), Value::Null));
    desk.click("bots-add");
    desk.click("bots-pick-telegram");
    // the tenth came from elsewhere: the server would say nothing
    desk.hears(&triggers(&many(10), Value::Null));
    desk.pastes(TOKEN);
    desk.key(Key::Enter);
    assert!(desk.said().is_empty() && desk.reads(t().automata.connections.errors.too_many));
    desk.key(Key::Escape);
    assert!(!desk.there("bots-add") && desk.there("bot-bot00009"));
}

#[test]
fn a_bot_is_set_up_from_its_menu() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let tile = format!("bot-{ONE}");
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    asked(&mut desk, &tile, "bot-test");
    assert_eq!(desk.said(), [json!({ "t": "testMessenger", "id": ONE })]);
    asked(&mut desk, &tile, "bot-settings");
    let changed = |name: &str, all: bool, relayed: bool, model: &str| json!({ "t": "saveMessenger", "id": ONE, "messenger": { "kind": "telegram", "name": name, "allSessions": all, "markRelayed": relayed, "model": model } });
    desk.click("bot-relayed");
    desk.click("bot-all");
    desk.click("bot-model-trigger");
    desk.click("bot-model-option-opus");
    assert_eq!(desk.said(), [changed("Home", true, true, ""), changed("Home", false, false, ""), changed("Home", true, false, "opus")]);
    // a name is saved once, as soon as it is left, and what is changed right after does not take it back
    desk.click("bot-name");
    desk.types(" 2");
    desk.click("bot-all");
    assert_eq!(desk.said(), [changed("Home 2", true, false, ""), changed("Home 2", false, false, "")]);
    desk.click("bot-name");
    desk.types("3");
    desk.key(Key::Escape);
    assert_eq!(desk.said(), [changed("Home 23", true, false, "")], "closed on it: it is saved too");
    assert!(!desk.there("bot-name"));
    // a bot keeps a name
    asked(&mut desk, &tile, "bot-settings");
    desk.click("bot-name");
    desk.empties();
    desk.key(Key::Escape);
    assert!(desk.said().is_empty());
}

#[test]
fn a_bot_is_deleted_once_confirmed() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.connections;
    let tile = format!("bot-{ONE}");
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    asked(&mut desk, &tile, "bot-remove");
    assert!(desk.reads(&(words.confirm_title)("Home")) && desk.reads(words.confirm));
    // the keyboard is on the button that keeps it
    desk.key(Key::Enter);
    assert!(desk.said().is_empty() && !desk.there("device-ask-yes"));
    desk.cut();
    asked(&mut desk, &tile, "bot-remove");
    desk.click("device-ask-yes");
    assert!(desk.there("device-ask-yes"), "it could not leave: it is still asked");
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello(json!({})));
    desk.hears(&triggers(&[bot(ONE, json!({}))], Value::Null));
    desk.said();
    desk.click("device-ask-yes");
    assert_eq!(desk.said(), [json!({ "t": "deleteMessenger", "id": ONE })]);
    desk.hears(&triggers(&[], Value::Null));
    assert!(desk.reads(words.invite_title), "nothing left: it can be linked again");
}

/// One bot takes the whole line, several are tiles; the invitation and they stay in the window.
#[test]
fn the_bots_hold_in_the_window() {
    for width in [1440.0, 900.0, 480.0] {
        let mut desk = Desk::new((width, 6000.0), SettingsSection::Connections, hello(json!({})));
        let place = |desk: &Desk, key: &str| desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect;
        let within = |[x, _, w, h]: [f32; 4]| x >= 0.0 && x + w <= width + 0.5 && w >= 200.0 && h > 150.0;
        assert!(within(place(&desk, "bots-invite")), "{width}");
        let long = bot(ONE, json!({ "name": "A bot with quite a long name for a tile", "problem": "chat" }));
        desk.hears(&triggers(std::slice::from_ref(&long), Value::Null));
        let alone = place(&desk, &format!("bot-{ONE}"));
        assert!(within(alone) && alone[2] > width * 0.8, "{width}: {alone:?}");
        desk.hears(&triggers(&[long, bot(TWO, json!({}))], Value::Null));
        let [one, two] = [ONE, TWO].map(|id| place(&desk, &format!("bot-{id}")));
        assert!(within(one) && within(two) && (one[0] + one[2] <= two[0] + 0.5 || one[1] + one[3] <= two[1] + 0.5), "{width}: {one:?} {two:?}");
    }
}

#[test]
fn the_trust_of_tailscale_is_with_the_remote_access() {
    let mut desk = Desk::at(SettingsSection::Devices);
    let row = &t().settings.prefs.rows.tailscale_trust;
    assert!(desk.reads(row.title) && desk.reads(row.hint));
    desk.click("tailscaleTrust-switch");
    desk.saves();
    assert_eq!(desk.said(), [json!({ "t": "preferences", "preferences": { "tailscaleTrust": true } })]);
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
fn other_programs_reach_snowkite_in_one_of_three_ways() {
    let mut desk = Desk::at(SettingsSection::Connections);
    let words = &t().automata.access;
    let url = "http://127.0.0.1:1/mcp/external/made-up";
    let clipboard = rune::clipboard::memory();
    desk.rt.use_clipboard(&clipboard);
    desk.hears(&triggers(&[], Value::Null));
    assert!(desk.reads(words.title) && desk.reads(words.intro) && !desk.reads(words.connect) && !desk.there("access-renew"));
    desk.click("access-enabled");
    assert_eq!(desk.said(), [json!({ "t": "externalMcp", "enabled": true })]);
    desk.hears(&triggers(&[], json!(url)));
    assert!(desk.reads(words.secret));
    let command = format!("claude mcp add --transport http open-space {url}");
    for (way, value) in [("command", command), ("config", snowkite_core::state::teams::triggers::external_mcp_config(url)), ("url", url.to_owned())] {
        desk.click(&format!("access-way-{way}"));
        assert!(desk.reads(&value), "{way}");
        desk.click(&format!("access-{way}-copy"));
        assert_eq!(clipboard.text().as_deref().map(String::as_str), Some(value.as_str()), "{way}");
    }
    assert!(!desk.reads("claude mcp add"), "one at a time");
    desk.click("access-renew");
    desk.hears(&triggers(&[], json!("http://127.0.0.1:1/mcp/external/another")));
    assert!(desk.reads("/external/another") && !desk.reads("made-up"));
    desk.click("access-enabled");
    let set = |enabled: bool| json!({ "t": "externalMcp", "enabled": enabled });
    assert_eq!(desk.said(), [set(true), set(false)]);
    desk.hears(&triggers(&[], Value::Null));
    assert!(!desk.there("access-renew") && !desk.reads("/external/another"));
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
    assert!(desk.reads(t().settings.keys.remove_ask));
    desk.click("sure-yes");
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
        asked(&mut desk, &format!("device-{ONE}"), "device-remove");
        desk.click("device-ask-yes");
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
