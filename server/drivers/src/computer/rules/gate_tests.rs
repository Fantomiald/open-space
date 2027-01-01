//! Carried over from main's `computer-gate.test.ts`, its titles in the comments.

use std::collections::HashSet;

use shared::types::{ComputerApp, ComputerReason};

use super::gate::{ComputerAction, Front, GateContext, Reading, Refusal, ScreenElement, Verdict, driver_keys, has_secure_field, judge, leaves_the_app, user_is_in};

const NOW: f64 = 100_000.0;

fn app(bundle_id: &str, name: &str) -> ComputerApp {
    ComputerApp { bundle_id: bundle_id.into(), name: name.into() }
}
fn edit() -> ComputerApp {
    app("com.apple.TextEdit", "TextEdit")
}
fn figma() -> ComputerApp {
    app("com.figma.Desktop", "Figma")
}
fn chrome() -> ComputerApp {
    app("com.google.Chrome", "Google Chrome")
}
fn terminal() -> ComputerApp {
    app("com.apple.Terminal", "Terminal")
}

fn front(of: &ComputerApp) -> Option<Front> {
    Some(Front { pid: 10, bundle_id: of.bundle_id.clone(), name: of.name.clone() })
}
fn reading() -> Reading {
    Reading { at: NOW - 100.0, front: front(&figma()), windows: Vec::new(), secure: false, idle_ms: 60_000.0 }
}

fn press(keys: &[&str]) -> ComputerAction {
    ComputerAction::Press { keys: keys.iter().map(|&key| key.to_owned()).collect() }
}
fn all_actions() -> Vec<ComputerAction> {
    use ComputerAction as A;
    vec![A::Open { app: edit() }, A::Look, A::Click, A::Type, A::Set, press(&["Return"]), A::Scroll]
}

fn context() -> GateContext {
    GateContext { now: NOW, plan_mode: false, shows_snowkite: false, card_waiting: false, allowed_once: None }
}
fn allowed(once: &ComputerApp) -> GateContext {
    GateContext { allowed_once: Some(once.clone()), ..context() }
}
fn agreed(apps: &[ComputerApp]) -> HashSet<String> {
    apps.iter().map(|each| each.bundle_id.clone()).collect()
}
/// the verdict for the app the agent uses, on this reading, with these apps agreed to
fn judged(used: Option<&ComputerApp>, action: &ComputerAction, on: Option<&Reading>, apps: &[ComputerApp], context: &GateContext) -> Verdict {
    judge(on, used, action, &agreed(apps), context)
}
/// TextEdit used and agreed to, the user in Figma
fn verdict(action: &ComputerAction, on: &Reading, context: &GateContext) -> Verdict {
    judged(Some(&edit()), action, Some(on), &[edit()], context)
}

fn refuse(why: Refusal) -> Verdict {
    Verdict::Refuse { why }
}
fn ask(of: &ComputerApp, once: bool, reason: ComputerReason) -> Verdict {
    Verdict::Ask { app: of.clone(), once, reason }
}

// --- the app the agent uses

/// lets every action through once agreed, whatever the user has in front
#[test]
fn lets_every_action_through_once_agreed() {
    for other in [figma(), edit(), terminal(), app("com.apple.Spotlight", "Spotlight")] {
        for action in all_actions() {
            assert_eq!(verdict(&action, &Reading { front: front(&other), ..reading() }, &context()), Verdict::Allow, "{} {action:?}", other.name);
        }
    }
}

/// asks for an app not agreed yet, before every action
#[test]
fn asks_for_an_app_not_agreed_yet() {
    for action in all_actions() {
        assert_eq!(judged(Some(&edit()), &action, Some(&reading()), &[], &context()), ask(&edit(), false, ComputerReason::New), "{action:?}");
    }
    assert_eq!(verdict(&ComputerAction::Open { app: figma() }, &reading(), &context()), ask(&figma(), false, ComputerReason::New));
}

/// refuses to act before an app was opened, or in one it cannot name
#[test]
fn refuses_to_act_before_an_app_was_opened() {
    for action in [ComputerAction::Type, ComputerAction::Look] {
        assert_eq!(judged(None, &action, Some(&reading()), &[edit()], &context()), refuse(Refusal::NoApp));
    }
    assert_eq!(verdict(&ComputerAction::Open { app: app("", "Mystery") }, &reading(), &context()), refuse(Refusal::NoApp));
}

/// says what the Finder can do, and asks for it once
#[test]
fn says_what_the_finder_can_do() {
    let finder = app("com.apple.finder", "Finder");
    assert_eq!(judged(Some(&finder), &ComputerAction::Click, Some(&reading()), &[edit()], &context()), ask(&finder, false, ComputerReason::Files));
    assert_eq!(judged(Some(&finder), &ComputerAction::Click, Some(&reading()), std::slice::from_ref(&finder), &context()), Verdict::Allow);
}

// --- apps that ask at each action, agreed or not

/// passwords, system, terminal, code, automation, snowkite: a card at each action, until agreed for the session; passwords and snowkite always
#[test]
fn asks_at_each_action_for_what_holds_too_much() {
    let groups: [(ComputerReason, &str); 6] = [
        (
            ComputerReason::Passwords,
            "com.apple.keychainaccess com.apple.Passwords com.apple.Passwords.MenuBarExtra com.1password.1password com.agilebits.onepassword7 com.bitwarden.desktop com.dashlane.dashlanephonefinal com.lastpass.LastPass org.keepassxc.keepassxc me.proton.pass.electron in.sinew.Enpass-Desktop com.nordpass.macos com.markmcguill.strongbox.mac com.keepersecurity.passwordmanager com.hicknhacksoftware.MacPass",
        ),
        (ComputerReason::System, "com.apple.systempreferences"),
        (
            ComputerReason::Terminal,
            "com.apple.Terminal com.googlecode.iterm2 net.kovidgoyal.kitty org.alacritty io.alacritty com.github.wez.wezterm dev.warp.Warp-Stable com.mitchellh.ghostty co.zeit.hyper org.tabby com.raphaelamorim.rio dev.commandline.waveterm com.termius-dmg.mac",
        ),
        (ComputerReason::Code, "com.microsoft.VSCode com.microsoft.VSCodeInsiders com.todesktop.230313mzl4w4u92 dev.zed.Zed com.apple.dt.Xcode com.jetbrains.WebStorm"),
        (ComputerReason::Automation, "com.apple.ScriptEditor2 com.apple.Automator com.apple.shortcuts com.raycast.macos com.runningwithcrayons.Alfred"),
        (ComputerReason::Snowkite, "io.github.fantomiald.open-space com.github.Electron"),
    ];
    for (reason, ids) in groups {
        for id in ids.split_whitespace() {
            let used = app(id, id);
            let each_time = matches!(reason, ComputerReason::Passwords | ComputerReason::Snowkite);
            let agreed = if each_time { ask(&used, true, reason.clone()) } else { Verdict::Allow };
            for action in [ComputerAction::Click, ComputerAction::Type, press(&["Return"]), ComputerAction::Look, ComputerAction::Open { app: used.clone() }] {
                assert_eq!(judged(Some(&used), &action, Some(&reading()), &[edit()], &context()), ask(&used, true, reason.clone()), "{id} {action:?}");
                assert_eq!(judged(Some(&used), &action, Some(&reading()), std::slice::from_ref(&used), &context()), agreed, "{id} {action:?}");
            }
        }
    }
}

/// lets the one action the user allowed through, and nothing else
#[test]
fn lets_the_one_action_allowed_through() {
    let typed = |used: &ComputerApp, action: &ComputerAction| judged(Some(used), action, Some(&reading()), &[edit()], &allowed(&terminal()));
    assert_eq!(typed(&terminal(), &ComputerAction::Type), Verdict::Allow);
    assert_eq!(typed(&terminal(), &press(&["cmd+tab"])), refuse(Refusal::Shortcut));
    let settings = app("com.apple.systempreferences", "System Settings");
    assert_eq!(typed(&settings, &ComputerAction::Type), ask(&settings, true, ComputerReason::System));
}

/// takes a window that shows Snowkite for Snowkite, but to open another app
#[test]
fn takes_a_window_that_shows_snowkite_for_snowkite() {
    let shows = GateContext { shows_snowkite: true, ..context() };
    let in_chrome = |action: &ComputerAction, context: &GateContext| judged(Some(&chrome()), action, Some(&reading()), &[edit(), chrome()], context);
    assert_eq!(in_chrome(&ComputerAction::Click, &context()), Verdict::Allow);
    assert_eq!(in_chrome(&ComputerAction::Click, &shows), ask(&chrome(), true, ComputerReason::Snowkite));
    assert_eq!(in_chrome(&ComputerAction::Open { app: edit() }, &shows), Verdict::Allow);
}

// --- what is never done, even asked

/// refuses to use or open one of macOS's security programs or Spotlight
#[test]
fn refuses_to_use_or_open_a_security_program() {
    let system = [
        ("com.apple.SecurityAgent", "SecurityAgent"),
        ("com.apple.UserNotificationCenter", "UserNotificationCenter"),
        ("com.apple.LocalAuthentication.UIAgent", "coreautha"),
        ("com.apple.loginwindow", "loginwindow"),
        ("com.apple.Spotlight", "Spotlight"),
        ("com.apple.accessibility.universalAccessAuthWarn", "universalAccessAuthWarn"),
        ("com.apple.coreservices.uiagent", "CoreServicesUIAgent"),
    ];
    for (bundle_id, name) in system {
        let forbidden = app(bundle_id, name);
        assert_eq!(judged(Some(&forbidden), &ComputerAction::Type, Some(&reading()), &[edit()], &allowed(&forbidden)), refuse(Refusal::SystemWindow), "{name}");
        assert_eq!(verdict(&ComputerAction::Open { app: forbidden.clone() }, &reading(), &allowed(&forbidden)), refuse(Refusal::SystemWindow), "{name}");
    }
}

// --- in doubt

fn every(on: Option<&Reading>, context: &GateContext) -> Vec<Verdict> {
    all_actions().iter().map(|action| judged(Some(&edit()), action, on, &[edit()], context)).collect()
}
fn all(why: Refusal) -> Vec<Verdict> {
    all_actions().iter().map(|_| refuse(why)).collect()
}

/// refuses on a reading of 500 ms or more, from the future, or none
#[test]
fn refuses_on_an_old_reading() {
    assert_eq!(verdict(&ComputerAction::Type, &Reading { at: NOW - 499.0, ..reading() }, &context()), Verdict::Allow);
    for at in [NOW - 500.0, NOW + 1000.0, f64::NAN] {
        assert_eq!(every(Some(&Reading { at, ..reading() }), &context()), all(Refusal::Stale), "{at}");
    }
    assert_eq!(every(None, &context()), all(Refusal::Stale));
}

/// refuses every action while a card waits, the user's Allow included
#[test]
fn refuses_every_action_while_a_card_waits() {
    assert_eq!(every(Some(&reading()), &GateContext { card_waiting: true, ..allowed(&edit()) }), all(Refusal::CardWaiting));
}

/// only looks in plan mode
#[test]
fn only_looks_in_plan_mode() {
    for action in all_actions() {
        let expected = if action == ComputerAction::Look { Verdict::Allow } else { refuse(Refusal::PlanMode) };
        assert_eq!(verdict(&action, &reading(), &GateContext { plan_mode: true, ..context() }), expected, "{action:?}");
    }
}

/// does nothing in the app where the user types a password, and is not stopped by one typed elsewhere
#[test]
fn does_nothing_where_the_user_types_a_password() {
    for action in all_actions().into_iter().filter(|action| !matches!(action, ComputerAction::Open { .. })) {
        let secure = |front| Reading { secure: true, front, ..reading() };
        assert_eq!(verdict(&action, &secure(front(&edit())), &context()), refuse(Refusal::Password), "{action:?}");
        assert_eq!(verdict(&action, &secure(None), &context()), refuse(Refusal::Password), "{action:?}");
        assert_eq!(verdict(&action, &secure(front(&figma())), &context()), Verdict::Allow, "{action:?}");
    }
}

// --- the user in the same app

/// is there while they touch the mouse or the keyboard with it in front
#[test]
fn the_user_is_there_while_they_touch_it() {
    let edit = edit();
    let with = |idle_ms, front| Reading { idle_ms, front, ..reading() };
    assert!(user_is_in(Some(&with(100.0, front(&edit))), Some(&edit)));
    assert!(!user_is_in(Some(&with(2000.0, front(&edit))), Some(&edit)));
    assert!(!user_is_in(Some(&with(100.0, front(&figma()))), Some(&edit)));
    assert!(!user_is_in(None, Some(&edit)));
    assert!(!user_is_in(Some(&with(100.0, front(&edit))), None));
}

// --- shortcuts that leave the app

/// are refused in any order and case
#[test]
fn shortcuts_that_leave_are_refused() {
    let forbidden = [
        "cmd+tab",
        "cmd+shift+tab",
        "Tab+cmd",
        "COMMAND+TAB",
        "shift+Command+Tab",
        "cmd+space",
        "alt+cmd+space",
        "option+space",
        "ctrl+spacebar",
        "control+cmd+space",
        "ctrl+up",
        "ctrl+down",
        "ctrl+left",
        "Ctrl+Right",
        "control+arrow_up",
        "ctrl+shift+left",
        "cmd+alt+escape",
        "option+command+esc",
        "shift+alt+cmd+esc",
        "cmd+q",
        "ctrl+cmd+q",
        "cmd+control+Q",
        "cmd+shift+q",
        "alt+shift+cmd+q",
        "cmd+h",
        "H+cmd",
        "alt+command+h",
        "cmd+shift+3",
        "shift+cmd+4",
        "5+cmd+shift",
        "cmd+ctrl+shift+4",
        "command+shift+6",
        "f3",
        "f11",
        "ctrl+f2",
        "ctrl+f3",
        "ctrl+f8",
        "fn+a",
        "fn+left",
    ];
    for chord in forbidden {
        assert!(leaves_the_app(&[chord]), "{chord}");
        assert_eq!(verdict(&press(&[chord]), &reading(), &context()), refuse(Refusal::Shortcut), "{chord}");
    }
}

/// go one at a time: a longer list is refused, each chord being judged on a reading of its own
#[test]
fn chords_go_one_at_a_time() {
    for keys in [&["cmd+a", "cmd+c"][..], &["ctrl+tab", "Return"], &["tab", "a"], &["w", "h", "o", "Return"]] {
        assert_eq!(verdict(&press(keys), &reading(), &context()), refuse(Refusal::Sequence), "{keys:?}");
    }
    assert_eq!(verdict(&press(&["cmd+a", "cmd+tab"]), &reading(), &context()), refuse(Refusal::Shortcut));
}

/// are found anywhere in a sequence
#[test]
fn are_found_anywhere_in_a_sequence() {
    assert!(leaves_the_app(&["cmd+a", "cmd+c", "cmd+tab"]));
}

/// include whatever cannot be read as a chord
#[test]
fn what_cannot_be_read_leaves() {
    for chord in ["", " ", "cmd+", "+a", "super+a", "meta+tab", "⌘+tab", "cmd,tab", "cmd tab", "cmd+cmd+a", "cmd+command+a", "mission_control", "constructor", "toString+a"] {
        assert!(leaves_the_app(&[chord]), "{chord:?}");
    }
    assert!(leaves_the_app::<&str>(&[]));
}

/// leave the ordinary ones alone
#[test]
fn leaves_the_ordinary_ones_alone() {
    let ordinary = [
        "Return",
        "enter",
        "Tab",
        "shift+tab",
        "escape",
        "space",
        "shift+space",
        "up",
        "alt+left",
        "cmd+left",
        "cmd+a",
        "cmd+c",
        "cmd+v",
        "cmd+s",
        "cmd+z",
        "cmd+shift+z",
        "h",
        "q",
        "ctrl+h",
        "cmd+w",
        "cmd+`",
        "cmd+3",
        "cmd+shift+t",
        "ctrl+a",
        "f5",
        "delete",
        "backspace",
        "forward_delete",
        "cmd+[",
        "cmd+=",
        "page_down",
        " cmd + b ",
    ];
    for chord in ordinary {
        assert!(!leaves_the_app(&[chord]), "{chord}");
    }
    assert!(!leaves_the_app(&ordinary));
}

/// names the modifiers and the key as the driver does
#[test]
fn names_the_keys_as_the_driver_does() {
    for (chord, keys) in [
        ("cmd+s", &["cmd", "s"][..]),
        ("Command + Shift+T", &["cmd", "shift", "t"]),
        ("option+left", &["alt", "left"]),
        ("cmd+comma", &["cmd", ","]),
        ("cmd+[", &["cmd", "["]),
        ("Enter", &["return"]),
        ("esc", &["escape"]),
    ] {
        assert_eq!(driver_keys(chord), keys, "{chord}");
    }
}

/// finds a password field by its role, and says yes without a list
#[test]
fn finds_a_password_field_by_its_role() {
    let element = |role: &str, subrole: &str| ScreenElement { role: role.into(), subrole: subrole.into() };
    let found = |list: &[ScreenElement]| has_secure_field(Some(&list.iter().collect::<Vec<_>>()));
    let plain = element("AXTextField", "");
    assert!(found(&[plain.clone(), element("AXTextField", "AXSecureTextField")]));
    assert!(found(&[element("AXSecureTextField", "")]));
    assert!(!found(&[plain]));
    assert!(!found(&[]));
    assert!(has_secure_field(None));
}
