use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use rune::Key;
use serde_json::{Value, json};
use snowkite_core::words::t;

use crate::screens::simulator::eyes::tests::{Desk, device};
use crate::testing::takes_uploads;

fn settings(more: Value) -> Value {
    let mut settings = json!({
        "appearance": "light", "contrast": false, "textSize": "large", "place": null, "bundleId": "com.example.notes",
        "permissions": { "photos": "granted", "location": "denied", "camera": "ask" }
    });
    settings.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
    json!({ "t": "simulatorSettings", "sessionId": "a", "settings": settings })
}

fn read() -> Value {
    json!({ "kind": "read", "bundleId": "com.example.notes" })
}

/// The settings of the device, as it answered them.
fn open(more: Value) -> Desk {
    let mut desk = Desk::new(None, device(json!({})));
    desk.tap("simulator-settings-a");
    assert_eq!(desk.said(), [read()]);
    assert!(desk.reads(t().session.simulator.settings.reading));
    desk.says(settings(more));
    desk
}

fn chosen(desk: &Desk, key: &str) -> bool {
    let node = desk.node(key).unwrap_or_else(|| panic!("{key} is there: {}", desk.tree()));
    node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "checked"))
}

fn off(desk: &Desk, key: &str) -> bool {
    let node = desk.node(key).unwrap_or_else(|| panic!("{key} is there: {}", desk.tree()));
    node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "disabled"))
}

#[test]
fn each_setting_is_sent_at_once_and_shows_what_the_device_answers() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({}));
    for group in [words.display, words.simulate, words.data, &(words.title)("iPhone 18")] {
        assert!(desk.reads(group), "{group}");
    }
    assert!(chosen(&desk, "simulator-appearance-light") && !chosen(&desk, "simulator-contrast"));
    desk.tap("simulator-appearance-dark");
    desk.tap("simulator-contrast");
    assert_eq!(desk.said(), [json!({ "kind": "appearance", "value": "dark" }), json!({ "kind": "contrast", "on": true })]);
    assert!(chosen(&desk, "simulator-appearance-light") && !chosen(&desk, "simulator-contrast"), "not what was clicked");
    desk.says(settings(json!({ "appearance": "dark" })));
    assert!(chosen(&desk, "simulator-appearance-dark") && !chosen(&desk, "simulator-contrast"), "one was taken, not the other");
    assert_eq!(desk.unnamed(), [""; 0]);
}

#[test]
fn what_a_device_has_no_setting_for_is_said() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({ "appearance": null, "contrast": null, "textSize": null, "permissions": null }));
    assert_eq!(desk.tree().to_string().matches(&format!("\"{}\"", words.unavailable)).count(), 4);
    for key in ["simulator-appearance-dark", "simulator-contrast", "simulator-permissions"] {
        assert!(off(&desk, key), "{key}");
        desk.tap(key);
    }
    assert!(desk.said().is_empty());
}

#[test]
fn the_size_of_the_text_waits_for_the_slider_to_rest() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({}));
    assert!(desk.reads(words.sizes[3]));
    let [x, y, w, h] = desk.rt.presented("simulator-text-size").unwrap().0;
    desk.rt.pointer_down(x + w * 0.6, y + h / 2.0);
    desk.rt.frame(0.1);
    desk.rt.pointer_move(x + w - 1.0, y + h / 2.0);
    desk.rt.frame(0.1);
    assert!(desk.said().is_empty(), "each step redraws the whole of iOS");
    desk.rt.pointer_up(x + w - 1.0, y + h / 2.0);
    desk.settled();
    assert!(desk.reads(words.sizes[11]), "it follows the finger");
    // an answer to something else does not take it back
    desk.says(settings(json!({ "contrast": true })));
    assert!(desk.reads(words.sizes[11]) && desk.said().is_empty());
    desk.wait(0.3);
    assert_eq!(desk.said(), [json!({ "kind": "textSize", "value": "accessibility-extra-extra-extra-large" })]);
    desk.says(settings(json!({ "textSize": "small" })));
    assert!(desk.reads(words.sizes[1]) && !desk.reads(words.sizes[11]), "what the device took");
    // by the keyboard, and left before it rested
    desk.key(Key::Right);
    assert!(desk.said().is_empty() && desk.reads(words.sizes[2]));
    desk.tap("simulator-settings-a");
    assert_eq!(desk.said(), [json!({ "kind": "textSize", "value": "medium" })], "not lost");
}

#[test]
fn a_device_with_sizes_of_its_own_has_those_only() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({ "sizes": ["small", "large", "extra-large"], "textSize": "large" }));
    let [x, y, w, h] = desk.rt.presented("simulator-text-size").unwrap().0;
    desk.rt.pointer_down(x + w - 1.0, y + h / 2.0);
    desk.rt.frame(1.0 / 60.0);
    desk.rt.pointer_up(x + w - 1.0, y + h / 2.0);
    desk.wait(0.3);
    assert_eq!(desk.said(), [json!({ "kind": "textSize", "value": "extra-large" })]);
    assert!(desk.reads(words.sizes[4]));
}

#[test]
fn a_place_is_a_city_a_route_or_a_point_and_a_wrong_one_says_so_under_its_field() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({}));
    assert!(desk.reads(&format!("{}: {}", words.place, words.no_place)));
    for (item, place) in [("paris", json!("48.8566,2.3522")), ("City Run", json!("City Run")), ("none", json!(null))] {
        desk.tap("simulator-place-trigger");
        desk.tap(&format!("simulator-place-{item}"));
        assert_eq!(desk.said(), [json!({ "kind": "place", "place": place })]);
        assert!(desk.reads(&format!("{}: {}", words.place, words.no_place)), "until the device says so");
    }
    desk.says(settings(json!({ "place": "35.6762,139.6503" })));
    assert!(desk.reads(&format!("{}: {}", words.place, words.cities.tokyo)));
    desk.tap("simulator-place-trigger");
    assert!(chosen(&desk, "simulator-place-tokyo") && !chosen(&desk, "simulator-place-paris"));
    desk.tap("simulator-place-point");
    // the field has the keyboard
    desk.write("91, 5");
    desk.key(Key::Enter);
    assert!(desk.reads(words.point_wrong) && desk.said().is_empty());
    desk.write("0");
    assert!(!desk.reads(words.point_wrong), "written again");
    for _ in 0..6 {
        desk.key(Key::Backspace);
    }
    desk.write("45.18, 5.72");
    desk.tap("simulator-place-go");
    assert_eq!(desk.said(), [json!({ "kind": "place", "place": "45.18,5.72" })]);
    desk.says(settings(json!({ "place": "45.18,5.72" })));
    assert!(desk.reads(&format!("{}: 45.18,5.72", words.place)));
    desk.tap("simulator-place-field");
    desk.key(Key::Escape);
    assert!(!desk.there("simulator-place-field") && desk.there("simulator-settings-back"));
    // its button has the keyboard again, and the field starts from the point
    desk.key(Key::Enter);
    assert!(desk.there("simulator-place-point"));
    desk.tap("simulator-place-point");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "kind": "place", "place": "45.18,5.72" })]);
}

#[test]
fn a_link_is_opened_once_it_is_whole() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({}));
    desk.tap("simulator-link");
    desk.write("file:///etc/hosts");
    desk.key(Key::Enter);
    assert!(desk.reads(words.link_wrong) && desk.said().is_empty());
    for _ in 0..17 {
        desk.key(Key::Backspace);
    }
    desk.write("myapp://home");
    desk.key(Key::Enter);
    assert_eq!(desk.said(), [json!({ "kind": "open", "url": "myapp://home" })]);
    desk.tap("simulator-link");
    assert!(!desk.there("simulator-link-field"));
}

#[test]
fn a_device_is_erased_only_once_it_is_confirmed_and_when_it_was_started_here() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({}));
    desk.tap("simulator-erase");
    // the way out has the keyboard
    desk.key(Key::Enter);
    assert!(desk.said().is_empty() && desk.there("simulator-erase") && !desk.there("simulator-erase-yes"));
    desk.key(Key::Enter);
    assert!(desk.there("simulator-erase-yes"), "the keyboard is back on it");
    desk.tap("simulator-erase-yes");
    assert_eq!(desk.said(), [json!({ "kind": "erase" })]);
    desk.device(json!({ "owned": false }));
    assert!(off(&desk, "simulator-erase") && desk.reads(words.erase_elsewhere));
    // it starts again, blank: its settings are asked again
    desk.device(json!({ "phase": "starting", "step": "erase" }));
    desk.device(json!({}));
    assert!(!desk.there("simulator-settings-back"));
    desk.tap("simulator-settings-a");
    assert_eq!(desk.said(), [read()]);
    assert!(desk.reads(words.reading));
}

#[test]
fn the_permissions_of_the_app_are_answered_one_by_one_or_all_asked_again() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({}));
    assert!(desk.reads(&(words.permissions)("Notes")) && desk.reads(&(words.permissions_summary)(1.0, 1.0)));
    desk.tap("simulator-permissions");
    assert!(desk.reads(words.permissions_note) && desk.reads(words.names.photos) && !desk.reads(words.names.contacts), "those it may ask for");
    assert!(chosen(&desk, "simulator-permission-photos-granted") && chosen(&desk, "simulator-permission-location-denied"));
    desk.tap("simulator-permission-photos-denied");
    desk.tap("simulator-permissions-ask");
    assert_eq!(
        desk.said(),
        [
            json!({ "kind": "permission", "bundleId": "com.example.notes", "permission": "photos", "answer": "denied" }),
            json!({ "kind": "askAgain", "bundleId": "com.example.notes" })
        ]
    );
    assert!(chosen(&desk, "simulator-permission-photos-granted"), "until the device says so");
    assert_eq!(desk.unnamed(), [""; 0]);
    desk.tap("simulator-permissions-back");
    desk.key(Key::Enter);
    assert!(desk.there("simulator-permissions-back"), "the keyboard is back on its button");
}

#[test]
fn the_permissions_of_another_app_are_not_those_of_this_one() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({ "bundleId": "com.example.other" }));
    assert!(off(&desk, "simulator-permissions"));
    desk.says(settings(json!({ "permissions": {} })));
    assert!(desk.reads(words.asks_none) && off(&desk, "simulator-permissions"));
    // not built yet
    desk.says(json!({ "t": "simulatorApp", "sessionId": "a", "app": { "apps": [{ "id": "x", "name": "Notes", "kind": "xcode" }], "chosen": "x", "phase": "idle", "configuration": "Debug", "bundleId": null } }));
    assert_eq!(desk.said(), [json!({ "kind": "read" })]);
    assert!(desk.reads(words.no_app) && off(&desk, "simulator-compose"));
}

#[test]
fn a_notification_is_written_under_the_screen_and_sent() {
    let words = &t().session.simulator.settings;
    let mut desk = open(json!({}));
    desk.tap("simulator-compose");
    assert!(desk.there("simulator-panel-a-stage") && desk.reads(&(words.notify_title)("Notes")));
    assert!(off(&desk, "simulator-notify-send"));
    assert_eq!(desk.unnamed(), [""; 0]);
    desk.write("Hi \"you\"");
    desk.key(Key::Tab);
    desk.write("Line");
    desk.key(Key::Enter);
    let payload = "{\n  \"aps\": {\n    \"alert\": {\n      \"title\": \"Hi \\\"you\\\"\",\n      \"body\": \"Line\"\n    },\n    \"sound\": \"default\"\n  }\n}";
    let sent = json!({ "kind": "notify", "bundleId": "com.example.notes", "payload": payload });
    assert_eq!(desk.said(), std::slice::from_ref(&sent));
    // its JSON, whole
    desk.tap("simulator-notify-json");
    desk.tap("simulator-notify-send");
    assert_eq!(desk.said(), [sent]);
    desk.tap("simulator-notify-payload");
    desk.write("x");
    desk.tap("simulator-notify-send");
    assert!(desk.said().is_empty() && desk.reads(words.payload_wrong));
    desk.tap("simulator-notify-json");
    assert!(!desk.reads(words.payload_wrong) && desk.there("simulator-notify-title"));
    // what is typed is there again after a look at the settings
    desk.tap("simulator-settings-a");
    desk.tap("simulator-settings-a");
    assert!(desk.reads("Hi \\\"you\\\"") || desk.reads("Hi \"you\""));
    desk.tap("simulator-notify-close");
    assert!(!desk.there("simulator-notify-title"));
    desk.said();
    desk.key(Key::Enter);
    assert!(desk.there("simulator-settings-back"), "the keyboard is on the button of the settings");
}

#[test]
fn android_has_neither_routes_nor_notifications() {
    let words = &t().session.simulator.settings;
    let mut desk = Desk::new(None, device(json!({ "platform": "android" })));
    desk.tap("simulator-settings-a");
    desk.says(settings(json!({ "place": "48.8566,2.3522" })));
    assert!(!desk.there("simulator-compose") && desk.reads(words.place_hint_plain));
    desk.tap("simulator-place-trigger");
    assert!(desk.there("simulator-place-tokyo") && !desk.there("simulator-place-City Run") && !desk.there("simulator-place-none"));
    desk.key(Key::Escape);
    desk.tap("simulator-permissions");
    assert!(desk.reads(words.permissions_note_android));
}

fn files(many: usize) -> Vec<PathBuf> {
    let folder = std::env::temp_dir().join(format!("snowkite-media-{}-{many}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    (0..many).map(|at| folder.join(format!("{at}.png"))).inspect(|file| std::fs::write(file, b"picture").unwrap()).collect()
}

fn until(desk: &mut Desk, what: &str, done: impl Fn(&Desk) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done(desk) {
        assert!(Instant::now() < end, "never {what}: {}", desk.tree());
        std::thread::sleep(Duration::from_millis(5));
        desk.rt.frame(1.0 / 60.0);
    }
    desk.settled();
}

#[test]
fn photos_go_to_the_device_even_once_its_settings_are_left() {
    let words = &t().session.simulator.settings;
    // without a picture: this server has none
    let (link, _uploads, answers) = takes_uploads("200 OK");
    let mut desk = Desk::new(Some(link), device(json!({ "size": null })));
    desk.tap("simulator-settings-a");
    desk.says(settings(json!({})));
    desk.said();
    desk.tap("simulator-media");
    let (_, options) = desk.rt.file_dialog().expect("a dialog");
    let taken = options.filters.iter().flat_map(|(_, ends)| ends.clone()).collect::<Vec<_>>();
    assert!(taken.contains(&"heic".to_owned()) && taken.contains(&"vcf".to_owned()));
    desk.rt.resolve_file_dialog_files(Some(files(22))).unwrap();
    desk.settled();
    assert!(desk.reads(&(words.too_many)(20.0, 2.0)));
    assert!(desk.reads(words.adding) && off(&desk, "simulator-media") && desk.said().is_empty());
    desk.tap("simulator-settings-a");
    answers.store(true, Ordering::SeqCst);
    until(&mut desk, "sent", |desk| desk.rt.state.simulator_settings.adding.is_empty());
    assert_eq!(desk.said(), [json!({ "kind": "media", "uploads": vec!["up-1"; 20] })]);
}

#[test]
fn photos_that_do_not_go_say_so() {
    let words = &t().session.simulator.settings;
    let (link, _uploads, answers) = takes_uploads("500 Internal Server Error");
    answers.store(true, Ordering::SeqCst);
    let mut desk = Desk::new(Some(link), device(json!({ "size": null })));
    desk.tap("simulator-settings-a");
    desk.says(settings(json!({})));
    desk.said();
    desk.tap("simulator-media");
    desk.rt.resolve_file_dialog_files(Some(files(1))).unwrap();
    until(&mut desk, "said", |desk| desk.reads(words.media_failed));
    assert!(desk.said().is_empty() && !off(&desk, "simulator-media"));
}

#[test]
fn a_server_that_leaves_is_said_and_the_settings_are_read_again_once_it_is_back() {
    let mut desk = open(json!({}));
    desk.lost();
    desk.tap("simulator-appearance-dark");
    assert!(desk.reads(t().common.notices.not_connected) && desk.said().is_empty());
    assert!(chosen(&desk, "simulator-appearance-light"));
    let [x, y, w, h] = desk.rt.presented("simulator-text-size").unwrap().0;
    desk.rt.pointer_down(x + w - 1.0, y + h / 2.0);
    desk.rt.frame(1.0 / 60.0);
    desk.rt.pointer_up(x + w - 1.0, y + h / 2.0);
    desk.wait(0.3);
    assert!(desk.reads(t().session.simulator.settings.sizes[3]), "it was not taken");
    desk.hello(&device(json!({})));
    assert_eq!(desk.said(), [read()], "and nothing of before");
}
