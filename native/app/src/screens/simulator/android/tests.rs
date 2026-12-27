//! An Android device in the panel: what main's page says and does with one (`src/command/SimulatorView.tsx`,
//! `SimulatorSettings.tsx`), on a server that is made up.

use rune::Key;
use serde_json::{Value, json};
use snowkite_core::words::t;

use crate::screens::simulator::eyes::tests::{Desk, device};

fn pixel(more: Value) -> Value {
    let mut pixel = json!({ "udid": "avd:Pixel_9", "name": "Pixel 9", "version": "Android 16", "platform": "android", "size": { "width": 1080, "height": 2400 } });
    pixel.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
    device(pixel)
}

/// The panel of a session without a device, on a computer that has this.
fn without(ios: &str, android: &str, kind: Option<&str>) -> Desk {
    let mut desk = Desk::new(None, device(json!({})));
    let app =
        kind.map(|kind| json!({ "a": { "apps": [{ "id": "x", "name": "Notes", "kind": kind }], "chosen": "x", "phase": "idle", "configuration": "Debug", "bundleId": null } }));
    desk.says(json!({
        "t": "hello", "simulatorSupport": ios, "androidSupport": android, "iosFolders": ["/w"], "simulatorApps": app.unwrap_or(json!({})),
        "sessions": [{ "id": "a", "name": "Ada", "title": null, "state": "wait", "cwd": "/w" }]
    }));
    desk.said();
    desk
}

fn enter(desk: &mut Desk, key: &str) {
    let to = key.to_owned();
    desk.rt.update(move |_, tx| tx.focus(to, true));
    desk.settled();
    desk.key(Key::Enter);
}

#[test]
fn what_android_lacks_is_said_where_apple_s_cannot_be_and_looked_for_again() {
    let words = &t().session.simulator;
    let (sdk, emulator) = (&words.android.no_sdk, &words.android.no_emulator);
    for (ios, kind) in [("notMac", None), ("intel", Some("expo")), ("ready", Some("gradle")), ("noXcode", Some("gradle"))] {
        for (android, title, text) in [("noSdk", sdk.title, sdk.text), ("noEmulator", emulator.title, emulator.text)] {
            let mut desk = without(ios, android, kind);
            assert!(desk.reads(title) && desk.reads(text), "{ios} {android} {kind:?}: {}", desk.tree());
            assert_eq!(desk.there("simulator-android-studio"), android == "noSdk", "only the whole of it is downloaded from its page");
            assert_eq!(desk.unnamed(), [""; 0]);
            enter(&mut desk, "simulator-check");
            assert_eq!(desk.said(), [json!({ "kind": "check" })]);
            // installed meanwhile: the devices to pick from take its place
            desk.says(json!({ "t": "androidSupport", "support": "ready" }));
            assert!(!desk.reads(title) && desk.there("simulator-choose"), "{ios} {android} {kind:?}");
        }
    }
}

#[test]
fn with_android_alone_its_devices_are_picked_as_on_a_mac() {
    let words = &t().session.simulator;
    let mut desk = without("notMac", "ready", None);
    let found = |name: &str, more: Value| {
        let mut found = json!({ "udid": format!("avd:{name}"), "name": name, "version": "Android 16", "platform": "android", "family": "iphone", "booted": false, "sessionId": null, "last": false });
        found.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        found
    };
    desk.says(json!({ "t": "simulatorDevices", "devices": [] }));
    enter(&mut desk, "simulator-choose");
    assert!(desk.reads(words.no_emulators_text) && !desk.reads(words.no_devices_text));
    let image = "system-images;android-36;default;arm64-v8a";
    desk.says(json!({ "t": "simulatorDevices", "devices": [found("Empty", json!({ "broken": image })), found("Tab", json!({ "booted": true, "family": "ipad" })), found("Pixel", json!({}))] }));
    assert!(!desk.there("simulator-platform"), "one system: nothing to choose between");
    // which image to install, and one that was started elsewhere
    assert!(desk.reads(words.broken) && desk.reads(words.broken_hint) && desk.reads(image) && desk.reads(words.outside), "{}", desk.tree());
    desk.said();
    desk.tap("simulator-device-avd:Empty");
    assert_eq!(desk.said(), [] as [Value; 0], "one that cannot start is not started");
    enter(&mut desk, "simulator-device-avd:Pixel");
    assert_eq!(desk.said()[0], json!({ "kind": "start", "udid": "avd:Pixel" }));
}

#[test]
fn an_android_device_has_its_own_buttons_on_the_bar() {
    let words = &t().session.simulator;
    let mut desk = Desk::new(None, pixel(json!({})));
    for (key, name, kind) in
        [("simulator-android-back", words.go_back, "back"), ("simulator-home", words.home, "home"), ("simulator-recents", words.settings.buttons.app_switcher, "appSwitcher")]
    {
        assert_eq!(desk.node(key).unwrap_or_else(|| panic!("{key}: {}", desk.tree()))["name"], name);
        enter(&mut desk, key);
        assert_eq!(desk.said(), [json!({ "kind": kind })]);
    }
    let left = |desk: &Desk, key: &str| desk.rt.presented(key).expect("on the bar").0[0];
    assert!(left(&desk, "simulator-android-back") < left(&desk, "simulator-home") && left(&desk, "simulator-home") < left(&desk, "simulator-recents"));
    // on the bar, so not in the menu too
    desk.tap("simulator-more-a-trigger");
    assert!(desk.there("simulator-lock") && !desk.there("simulator-apps"));
    desk.key(Key::Escape);
    // an iPhone has no Back, and its open apps are in its menu
    desk.device(json!({}));
    assert!(!desk.there("simulator-android-back") && !desk.there("simulator-recents"));
    desk.tap("simulator-more-a-trigger");
    assert!(desk.there("simulator-apps"));
}

#[test]
fn in_a_narrow_panel_the_open_apps_go_to_the_menu() {
    let mut desk = Desk::new(None, pixel(json!({})));
    desk.rt.set_viewport((480.0, 1000.0), 1.0);
    desk.settled();
    desk.settled();
    let [_, _, width, _] = desk.rt.presented("simulator-a").expect("the panel").0;
    assert!(width <= 416.0, "{width}");
    assert!(desk.there("simulator-android-back") && !desk.there("simulator-recents"));
    desk.tap("simulator-more-a-trigger");
    desk.tap("simulator-apps");
    assert_eq!(desk.said(), [json!({ "kind": "appSwitcher" })]);
}

#[test]
fn a_device_not_started_here_is_left_on() {
    let words = &t().session.simulator;
    let mut desk = Desk::new(None, pixel(json!({ "owned": false })));
    desk.tap("simulator-more-a-trigger");
    assert_eq!(desk.node("simulator-stop").expect("in the menu")["name"], words.release);
}

#[test]
fn it_starts_and_fails_in_its_own_words() {
    let words = &t().session.simulator;
    let mut desk = Desk::new(None, pixel(json!({ "phase": "starting", "step": "boot", "size": null })));
    assert!(desk.reads(words.android.boot) && desk.reads(words.android.starts_text) && !desk.reads(words.starts_text));
    for reason in ["timeout", "boot", "picture", "off"] {
        desk.says(json!({ "t": "simulator", "sessionId": "a", "simulator": pixel(json!({ "phase": "failed", "size": null, "failure": { "reason": reason, "detail": "" } })) }));
        assert!(desk.reads(words.android.failed_text.get(reason).unwrap()), "{reason}: {}", desk.tree());
    }
}

/// The picture of the screen in its frame: its width and height, and whether it is turned.
#[test]
fn a_picture_that_comes_upright_is_not_turned_again() {
    let mut desk = Desk::new(None, pixel(json!({ "orientation": "landscape_left" })));
    let sides = |desk: &Desk| {
        let [_, _, w, h] = desk.rt.presented("picture").expect("the picture").0;
        (w > h, desk.rt.presented("simulator-panel-a-stage").map(|stage| stage.0[2] > stage.0[3]).expect("the screen"))
    };
    assert_eq!(sides(&desk), (true, true), "as wide as its screen");
    desk.device(json!({ "orientation": "landscape_left" }));
    assert!(sides(&desk).1, "an iPhone's is upright, and turned in its frame");
}

#[test]
fn an_iphone_and_an_android_phone_run_side_by_side() {
    let words = &t().session.simulator;
    let mut desk = Desk::new(None, device(json!({})));
    desk.says(json!({ "t": "simulator", "sessionId": "a.1", "simulator": pixel(json!({})) }));
    assert!(desk.reads(&(words.several.count)(2.0)));
    // the bars are about the one named, and only it has a Back
    assert!(!desk.there("simulator-android-back"));
    enter(&mut desk, "simulator-name-a.1");
    enter(&mut desk, "simulator-android-back");
    assert_eq!(desk.said(), [json!({ "kind": "back" })]);
    enter(&mut desk, "simulator-name-a");
    assert!(!desk.there("simulator-android-back"));
}
