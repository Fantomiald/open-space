use std::collections::HashSet;

use shared::types::{ComputerApp, ComputerReason};

use super::gate::{
    Bounds, ComputerAction, Front, GateContext, Point, Reading, Refusal, ScreenElement, ScreenWindow, Verdict, has_secure_field, is_atrium, judge, leaves_the_app, owner_at,
    taken_back,
};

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

fn bounds(x: f64, y: f64, width: f64, height: f64) -> Bounds {
    Bounds { x, y, width, height }
}

fn window_of(of: &ComputerApp, pid: i64) -> ScreenWindow {
    ScreenWindow { id: pid, pid, bundle_id: of.bundle_id.clone(), owner: of.name.clone(), layer: 0, bounds: bounds(100.0, 100.0, 600.0, 400.0) }
}
fn layered(of: &ComputerApp, pid: i64, layer: i64, area: Bounds) -> ScreenWindow {
    ScreenWindow { layer, bounds: area, ..window_of(of, pid) }
}
/// the Dock covers the whole screen with a window nobody sees, on top of everything
fn overlay() -> ScreenWindow {
    layered(&app("com.apple.dock", "Dock"), 2, 20, bounds(0.0, 0.0, 1800.0, 1169.0))
}

/// `front` in front with one window, under the Dock's overlay
fn reading_of(front: &ComputerApp) -> Reading {
    Reading {
        at: NOW - 100.0,
        pointer: Point { x: 0.0, y: 0.0 },
        front: Some(Front { pid: 10, bundle_id: front.bundle_id.clone(), name: front.name.clone() }),
        windows: vec![overlay(), window_of(front, 10)],
        usable: vec![bounds(0.0, 39.0, 1800.0, 1050.0)],
        secure: false,
    }
}
fn reading() -> Reading {
    reading_of(&edit())
}
fn with_windows(front: &ComputerApp, windows: Vec<ScreenWindow>) -> Reading {
    Reading { windows, ..reading_of(front) }
}

const INSIDE: Point = Point { x: 300.0, y: 300.0 };
fn click() -> ComputerAction {
    ComputerAction::Click { at: INSIDE }
}
fn click_at(x: f64, y: f64) -> ComputerAction {
    ComputerAction::Click { at: Point { x, y } }
}
fn scroll() -> ComputerAction {
    ComputerAction::Scroll { at: INSIDE }
}
fn open(of: ComputerApp) -> ComputerAction {
    ComputerAction::Open { app: of }
}
fn press(keys: &[&str]) -> ComputerAction {
    ComputerAction::Press { keys: keys.iter().map(|&key| key.to_owned()).collect() }
}
fn all_actions() -> Vec<ComputerAction> {
    vec![open(edit()), ComputerAction::Look, click(), ComputerAction::Type, press(&["Return"]), scroll()]
}

fn context() -> GateContext {
    GateContext { now: NOW, plan_mode: false, atrium_in_front: false, card_waiting: false, allowed_once: None }
}
fn allowed(once: &ComputerApp) -> GateContext {
    GateContext { allowed_once: Some(once.clone()), ..context() }
}
fn agreed(apps: &[&ComputerApp]) -> HashSet<String> {
    apps.iter().map(|each| each.bundle_id.clone()).collect()
}
/// the verdict with TextEdit agreed to
fn verdict_in(action: &ComputerAction, on: &Reading, context: &GateContext) -> Verdict {
    judge(Some(on), action, &agreed(&[&edit()]), context)
}
fn verdict(action: &ComputerAction, on: &Reading) -> Verdict {
    verdict_in(action, on, &context())
}

fn refuse(why: Refusal) -> Verdict {
    Verdict::Refuse { why, app: None }
}
fn ask(of: &ComputerApp, once: bool, reason: ComputerReason) -> Verdict {
    Verdict::Ask { app: of.clone(), once, reason }
}

// --- the agreed app in front

/// lets every action through
#[test]
fn lets_every_action_through() {
    for action in all_actions() {
        assert_eq!(verdict(&action, &reading()), Verdict::Allow, "{action:?}");
    }
}

/// asks for an app not agreed yet, before every action
#[test]
fn asks_for_an_app_not_agreed_yet() {
    for action in all_actions() {
        assert_eq!(judge(Some(&reading()), &action, &HashSet::new(), &context()), ask(&edit(), false, ComputerReason::New), "{action:?}");
    }
}

/// asks for another app that came in front, even with the agreed window under the point
#[test]
fn asks_for_another_app_that_came_in_front() {
    let on = with_windows(&figma(), vec![overlay(), window_of(&edit(), 11), window_of(&figma(), 10)]);
    assert_eq!(verdict(&click(), &on), ask(&figma(), false, ComputerReason::New));
    assert_eq!(verdict(&ComputerAction::Type, &reading_of(&figma())), ask(&figma(), false, ComputerReason::New));
}

/// opens an agreed app whatever is in front, and asks for one not agreed
#[test]
fn opens_an_agreed_app_whatever_is_in_front() {
    assert_eq!(verdict(&open(edit()), &reading_of(&figma())), Verdict::Allow);
    assert_eq!(verdict(&open(figma()), &reading()), ask(&figma(), false, ComputerReason::New));
}

/// refuses to open an app it cannot name
#[test]
fn refuses_to_open_an_app_it_cannot_name() {
    assert_eq!(verdict(&open(app("", "Mystery")), &reading()), refuse(Refusal::NoApp));
}

// --- the point of a click or a scroll

fn covered(by: &ComputerApp) -> Reading {
    with_windows(&edit(), vec![overlay(), layered(by, 11, 3, bounds(250.0, 250.0, 100.0, 100.0)), window_of(&edit(), 10)])
}

/// asks for the app whose window covers it, while the agreed app stays in front
#[test]
fn asks_for_the_app_whose_window_covers_the_point() {
    for action in [click(), scroll()] {
        assert_eq!(verdict(&action, &covered(&figma())), ask(&figma(), false, ComputerReason::New), "{action:?}");
    }
}

/// refuses when agreeing would not help: the app above is agreed, or asks at each action
#[test]
fn refuses_when_agreeing_would_not_help() {
    let both = agreed(&[&edit(), &figma()]);
    assert_eq!(judge(Some(&covered(&figma())), &click(), &both, &context()), refuse(Refusal::Covered));
    assert_eq!(verdict(&click(), &covered(&app("io.github.fantomiald.open-space", "Atrium"))), refuse(Refusal::Covered));
    assert_eq!(verdict(&click(), &covered(&app("", "Overlay"))), refuse(Refusal::Covered));
}

/// allows a second window of the app in front
#[test]
fn allows_a_second_window_of_the_app_in_front() {
    let on = with_windows(&edit(), vec![overlay(), layered(&edit(), 10, 101, bounds(100.0, 100.0, 600.0, 400.0)), window_of(&edit(), 10)]);
    assert_eq!(verdict(&click(), &on), Verdict::Allow);
}

/// tells two apps without a bundle id apart by their process
#[test]
fn tells_two_apps_without_a_bundle_id_apart_by_their_process() {
    let bare = app("", "Tool");
    let on = with_windows(&bare, vec![window_of(&app("", "Other"), 11), window_of(&bare, 10)]);
    assert_eq!(verdict_in(&click(), &on, &allowed(&bare)), refuse(Refusal::Covered));
    assert_eq!(verdict_in(&click(), &reading_of(&bare), &allowed(&bare)), Verdict::Allow);
}

/// refuses a point with no window under it
#[test]
fn refuses_a_point_with_no_window_under_it() {
    assert_eq!(verdict(&click_at(900.0, 900.0), &reading()), refuse(Refusal::NoTarget));
    assert_eq!(verdict(&click(), &with_windows(&edit(), Vec::new())), refuse(Refusal::NoTarget));
    assert_eq!(verdict(&click_at(f64::NAN, 300.0), &reading()), refuse(Refusal::NoTarget));
}

/// refuses a point in the menu bar, on the Dock or off the screen, whatever window is there
#[test]
fn refuses_a_point_in_the_menu_bar_on_the_dock_or_off_the_screen() {
    let on = with_windows(&edit(), vec![overlay(), layered(&edit(), 10, 0, bounds(0.0, 0.0, 4000.0, 1169.0))]);
    for (x, y) in [(300.0, 10.0), (300.0, 1140.0), (2000.0, 300.0)] {
        assert_eq!(verdict(&click_at(x, y), &on), refuse(Refusal::NoTarget), "{x},{y}");
    }
}

/// refuses a point the Dock holds above its overlay level (Mission Control, a stack)
#[test]
fn refuses_a_point_the_dock_holds_above_its_overlay_level() {
    let on = with_windows(&edit(), vec![ScreenWindow { layer: 18, ..overlay() }, window_of(&edit(), 10)]);
    assert!(matches!(verdict(&click(), &on), Verdict::Ask { .. }));
}

// --- ownerAt

/// gives the first window holding the point, front to back, past the overlay of the Dock
#[test]
fn gives_the_first_window_holding_the_point() {
    let on = reading();
    assert_eq!(owner_at(&on, INSIDE).map(|each| each.owner.as_str()), Some("TextEdit"));
    assert_eq!(owner_at(&on, Point { x: 699.0, y: 499.0 }).map(|each| each.owner.as_str()), Some("TextEdit"));
    assert_eq!(owner_at(&on, Point { x: 700.0, y: 499.0 }), None);
}

// --- apps that ask at each action, agreed or not

/// ${reason}: a card at each action, for this action only
#[test]
fn a_card_at_each_action_for_this_action_only() {
    let same = |ids: &[&str]| ids.iter().map(|id| app(id, id)).collect::<Vec<_>>();
    #[rustfmt::skip]
    let each = [
        (
            ComputerReason::Passwords,
            same(&[
                "com.apple.keychainaccess", "com.apple.Passwords", "com.apple.Passwords.MenuBarExtra", "com.1password.1password", "com.agilebits.onepassword7",
                "com.bitwarden.desktop", "com.dashlane.dashlanephonefinal", "com.lastpass.LastPass", "org.keepassxc.keepassxc", "me.proton.pass.electron",
                "in.sinew.Enpass-Desktop", "com.nordpass.macos", "com.markmcguill.strongbox.mac", "com.keepersecurity.passwordmanager", "com.hicknhacksoftware.MacPass",
            ]),
        ),
        (ComputerReason::System, same(&["com.apple.systempreferences"])),
        (
            ComputerReason::Terminal,
            same(&[
                "com.apple.Terminal", "com.googlecode.iterm2", "net.kovidgoyal.kitty", "org.alacritty", "io.alacritty", "com.github.wez.wezterm",
                "dev.warp.Warp-Stable", "com.mitchellh.ghostty", "co.zeit.hyper", "org.tabby", "com.raphaelamorim.rio", "dev.commandline.waveterm", "com.termius-dmg.mac",
            ]),
        ),
        (ComputerReason::Automation, same(&["com.apple.ScriptEditor2", "com.apple.Automator", "com.apple.shortcuts"])),
        (ComputerReason::Atrium, same(&["io.github.fantomiald.open-space", "com.github.Electron"])),
        (ComputerReason::Unidentified, vec![app("", "Some tool")]),
    ];
    for (reason, apps) in each {
        for protected in apps {
            let agreed = agreed(&[&protected]);
            let card = ask(&protected, true, reason.clone());
            for action in [click(), ComputerAction::Type, press(&["Return"]), ComputerAction::Look] {
                assert_eq!(judge(Some(&reading_of(&protected)), &action, &agreed, &context()), card, "{} {action:?}", protected.name);
            }
            if !protected.bundle_id.is_empty() {
                assert_eq!(judge(Some(&reading()), &open(protected.clone()), &agreed, &context()), card);
            }
        }
    }
}

/// lets the one action the user allowed through, and nothing else
#[test]
fn lets_the_one_action_the_user_allowed_through() {
    let terminal = app("com.apple.Terminal", "Terminal");
    assert_eq!(verdict_in(&ComputerAction::Type, &reading_of(&terminal), &allowed(&terminal)), Verdict::Allow);
    assert_eq!(verdict_in(&open(terminal.clone()), &reading(), &allowed(&terminal)), Verdict::Allow);
    let settings = app("com.apple.systempreferences", "System Settings");
    assert_eq!(verdict_in(&ComputerAction::Type, &reading_of(&settings), &allowed(&terminal)), ask(&settings, true, ComputerReason::System));
}

/// still checks the point of an action the user allowed once
#[test]
fn still_checks_the_point_of_an_action_allowed_once() {
    let terminal = app("com.apple.Terminal", "Terminal");
    let on = with_windows(&terminal, vec![overlay(), window_of(&figma(), 11), window_of(&terminal, 10)]);
    assert_eq!(verdict_in(&click(), &on, &allowed(&terminal)), ask(&figma(), false, ComputerReason::New));
    assert_eq!(verdict_in(&press(&["cmd+tab"]), &reading_of(&terminal), &allowed(&terminal)), refuse(Refusal::Shortcut));
}

/// takes the app in front for Atrium while a page of Atrium says it is in front
#[test]
fn takes_the_app_in_front_for_atrium_while_a_page_says_so() {
    let chrome = app("com.google.Chrome", "Google Chrome");
    let agreed = agreed(&[&chrome]);
    let page = GateContext { atrium_in_front: true, ..context() };
    assert_eq!(judge(Some(&reading_of(&chrome)), &click(), &agreed, &context()), Verdict::Allow);
    assert_eq!(judge(Some(&reading_of(&chrome)), &click(), &agreed, &page), ask(&chrome, true, ComputerReason::Atrium));
    assert_eq!(verdict_in(&open(edit()), &reading_of(&chrome), &page), Verdict::Allow);
}

// --- a panel over the app in front

/// The windows of a real Mac with two screens (macOS 27.2), front to back: the menu bars, the Dock, two apps, the widgets.
/// macOS counts the menu bar of the second screen in its usable area.
fn real_mac(above: Option<ScreenWindow>) -> Reading {
    let server = app("", "Window Server");
    let mut windows = vec![
        layered(&server, 1, 24, bounds(1800.0, 0.0, 1920.0, 30.0)),
        layered(&server, 1, 24, bounds(0.0, 0.0, 1800.0, 39.0)),
        layered(&app("com.apple.dock", "Dock"), 2, 20, bounds(1800.0, 0.0, 1920.0, 1080.0)),
    ];
    windows.extend(above);
    windows.extend([
        layered(&edit(), 10, 0, bounds(2013.0, 77.0, 603.0, 505.0)),
        layered(&app("com.apple.Terminal", "Terminal"), 31, 0, bounds(1836.0, 86.0, 573.0, 887.0)),
        layered(&figma(), 32, 0, bounds(0.0, 39.0, 1800.0, 1068.0)),
        layered(&app("com.apple.notificationcenterui", "Notification Centre"), 3, -2_147_483_601, bounds(8.0, 47.0, 180.0, 180.0)),
    ]);
    Reading { usable: vec![bounds(0.0, 39.0, 1800.0, 1130.0), bounds(1800.0, 0.0, 1920.0, 1018.0)], windows, ..reading() }
}
fn over_edit() -> Bounds {
    bounds(2100.0, 200.0, 400.0, 300.0)
}
fn floating(of: &ComputerApp) -> Verdict {
    Verdict::Refuse { why: Refusal::Floating, app: Some(of.clone()) }
}
fn launcher() -> ComputerApp {
    app("com.example.launcher", "Launcher")
}

/// refuses to type or press, whatever app it is of, and names it
#[test]
fn refuses_to_type_or_press_under_a_panel() {
    for panel in [launcher(), app("com.1password.1password", "1Password"), app("com.googlecode.iterm2", "iTerm2"), app("", "Some tool")] {
        for layer in [3, 8, 25, 101] {
            let on = real_mac(Some(layered(&panel, 30, layer, over_edit())));
            for action in [ComputerAction::Type, press(&["Return"])] {
                assert_eq!(verdict(&action, &on), floating(&panel), "{} {layer} {action:?}", panel.name);
            }
        }
    }
}

/// refuses with the panel on the other screen: the keys go to it from there too
#[test]
fn refuses_with_the_panel_on_the_other_screen() {
    let on = real_mac(Some(layered(&launcher(), 30, 8, bounds(500.0, 300.0, 750.0, 470.0))));
    assert_eq!(verdict(&ComputerAction::Type, &on), floating(&launcher()));
}

/// refuses with a panel at the level of ordinary windows, laid over the window in front
#[test]
fn refuses_with_an_ordinary_window_laid_over_the_one_in_front() {
    let on = real_mac(Some(layered(&launcher(), 30, 0, over_edit())));
    assert_eq!(verdict(&ComputerAction::Type, &on), floating(&launcher()));
}

/// refuses while the Dock shows more than its strip (Mission Control, a stack)
#[test]
fn refuses_while_the_dock_shows_more_than_its_strip() {
    let dock = app("com.apple.dock", "Dock");
    let on = real_mac(Some(layered(&dock, 2, 18, over_edit())));
    assert_eq!(verdict(&ComputerAction::Type, &on), floating(&dock));
}

/// types with the ordinary windows of other apps behind or on another screen
#[test]
fn types_with_the_windows_of_other_apps_behind_or_elsewhere() {
    assert_eq!(verdict(&ComputerAction::Type, &real_mac(None)), Verdict::Allow);
    let elsewhere = layered(&figma(), 30, 0, bounds(0.0, 39.0, 1700.0, 1000.0));
    assert_eq!(verdict(&ComputerAction::Type, &real_mac(Some(elsewhere))), Verdict::Allow);
}

/// types with what takes no key: icons of the menu bar, notifications, input methods, the capture bar, the save panel, Atrium
#[test]
fn types_with_what_takes_no_key() {
    #[rustfmt::skip]
    let harmless = [
        (launcher(), 25, bounds(3000.0, 0.0, 30.0, 30.0)),
        (app("com.apple.notificationcenterui", "Notification Centre"), 21, over_edit()),
        (app("com.apple.inputmethod.Kotoeri.RomajiTyping", "Japanese"), 2_147_483_625, over_edit()),
        (app("org.example.inputmethod.Pinyin", "Pinyin"), 101, over_edit()),
        (app("com.apple.TextInputUI.xpc.CursorUIViewService", "CursorUIViewService"), 101, over_edit()),
        (app("com.apple.TextInputMenuAgent", "TextInputMenuAgent"), 101, over_edit()),
        (app("com.apple.screencaptureui", "Screenshot"), 101, over_edit()),
        (app("com.apple.WindowManager", "WindowManager"), 5, over_edit()),
        (app("com.apple.appkit.xpc.openAndSavePanelService", "Open and Save Panel Service"), 0, over_edit()),
        (app("", "Window Server"), 101, over_edit()),
        (app("io.github.fantomiald.open-space", "Atrium"), 3, over_edit()),
    ];
    for (of, layer, area) in harmless {
        let on = real_mac(Some(layered(&of, 30, layer, area)));
        assert_eq!(verdict(&ComputerAction::Type, &on), Verdict::Allow, "{}", of.name);
    }
}

/// tells an icon in the menu bar of any screen from what hangs below the bar
#[test]
fn tells_an_icon_in_the_menu_bar_from_what_hangs_below() {
    let icon = |of: &ComputerApp, y, height| real_mac(Some(layered(of, 30, 25, bounds(3000.0, y, 30.0, height))));
    let spotlight = app("com.apple.Spotlight", "Spotlight");
    for each in [launcher(), app("com.apple.controlcenter", "Control Center"), spotlight.clone()] {
        assert_eq!(verdict(&ComputerAction::Type, &icon(&each, 0.0, 30.0)), Verdict::Allow, "{}", each.name);
    }
    assert_eq!(verdict(&ComputerAction::Type, &icon(&launcher(), 30.0, 300.0)), floating(&launcher()));
    assert_eq!(verdict(&ComputerAction::Type, &icon(&launcher(), 0.0, 300.0)), floating(&launcher()));
    assert_eq!(verdict(&ComputerAction::Type, &icon(&spotlight, 10.0, 60.0)), refuse(Refusal::SystemWindow));
}

/// types with a panel of the app in front itself
#[test]
fn types_with_a_panel_of_the_app_in_front() {
    let on = real_mac(Some(layered(&edit(), 10, 3, over_edit())));
    assert_eq!(verdict(&ComputerAction::Type, &on), Verdict::Allow);
}

/// still looks, opens and clicks beside the panel
#[test]
fn still_looks_opens_and_clicks_beside_the_panel() {
    let on = real_mac(Some(layered(&launcher(), 30, 8, bounds(500.0, 300.0, 750.0, 470.0))));
    for action in [ComputerAction::Look, open(edit()), click_at(2100.0, 200.0)] {
        assert_eq!(verdict(&action, &on), Verdict::Allow, "{action:?}");
    }
}

// --- what is never done, even asked

const SYSTEM: [(&str, &str); 7] = [
    ("com.apple.SecurityAgent", "SecurityAgent"),
    ("com.apple.UserNotificationCenter", "UserNotificationCenter"),
    ("com.apple.LocalAuthentication.UIAgent", "coreautha"),
    ("com.apple.loginwindow", "loginwindow"),
    ("com.apple.Spotlight", "Spotlight"),
    ("com.apple.accessibility.universalAccessAuthWarn", "universalAccessAuthWarn"),
    ("com.apple.coreservices.uiagent", "CoreServicesUIAgent"),
];

/// refuses every action while one of macOS’s security windows or Spotlight is on screen
#[test]
fn refuses_every_action_while_a_security_window_is_on_screen() {
    for (bundle_id, owner) in SYSTEM {
        for id in [bundle_id, ""] {
            let window = ScreenWindow { layer: 1000, ..window_of(&app(id, owner), 40) };
            let on = with_windows(&edit(), vec![window, window_of(&edit(), 10)]);
            for action in all_actions() {
                assert_eq!(verdict(&action, &on), refuse(Refusal::SystemWindow), "{owner} {id} {action:?}");
            }
        }
    }
}

/// refuses when one of them is in front, or is the app to open
#[test]
fn refuses_when_one_of_them_is_in_front_or_to_be_opened() {
    for (bundle_id, name) in SYSTEM {
        let forbidden = app(bundle_id, name);
        assert_eq!(verdict_in(&ComputerAction::Type, &reading_of(&forbidden), &allowed(&forbidden)), refuse(Refusal::SystemWindow), "{name}");
        assert_eq!(verdict_in(&open(forbidden.clone()), &reading(), &allowed(&forbidden)), refuse(Refusal::SystemWindow), "{name}");
    }
}

/// is not stopped by the icon of Spotlight in the menu bar
#[test]
fn is_not_stopped_by_the_icon_of_spotlight() {
    let icon = layered(&app("com.apple.Spotlight", "Spotlight"), 40, 25, bounds(1600.0, 0.0, 30.0, 39.0));
    assert_eq!(verdict(&ComputerAction::Type, &with_windows(&edit(), vec![icon, window_of(&edit(), 10)])), Verdict::Allow);
}

// --- in doubt

fn every(on: Option<&Reading>, context: &GateContext) -> Vec<Verdict> {
    all_actions().iter().map(|action| judge(on, action, &agreed(&[&edit()]), context)).collect()
}
fn all(why: Refusal) -> Vec<Verdict> {
    all_actions().iter().map(|_| refuse(why)).collect()
}

/// refuses on a reading of 500 ms or more, from the future, or none
#[test]
fn refuses_on_an_old_or_future_reading_or_none() {
    let at = |at| Reading { at, ..reading() };
    assert_eq!(verdict(&ComputerAction::Type, &at(NOW - 499.0)), Verdict::Allow);
    for stale in [NOW - 500.0, NOW + 1000.0, f64::NAN] {
        assert_eq!(every(Some(&at(stale)), &context()), all(Refusal::Stale), "{stale}");
    }
    assert_eq!(every(None, &context()), all(Refusal::Stale));
}

/// refuses a reading without the usable areas: what is on screen cannot be told
#[test]
fn refuses_a_reading_without_the_usable_areas() {
    let on = Reading { usable: Vec::new(), ..reading() };
    assert_eq!(every(Some(&on), &context()), all(Refusal::Stale));
}

/// refuses with no app in front, or an empty one
#[test]
fn refuses_with_no_app_in_front() {
    let none = Reading { front: None, ..reading() };
    let empty = Reading { front: Some(Front { pid: 0, bundle_id: String::new(), name: String::new() }), ..reading() };
    assert_eq!(every(Some(&none), &context()), all(Refusal::NoApp));
    assert_eq!(every(Some(&empty), &context()), all(Refusal::NoApp));
}

/// refuses every action while a card waits, the user’s Allow included
#[test]
fn refuses_every_action_while_a_card_waits() {
    let waiting = GateContext { card_waiting: true, ..context() };
    assert_eq!(every(Some(&reading()), &waiting), all(Refusal::CardWaiting));
    assert_eq!(every(Some(&reading()), &GateContext { allowed_once: Some(edit()), ..waiting }), all(Refusal::CardWaiting));
}

/// only looks in plan mode
#[test]
fn only_looks_in_plan_mode() {
    let plan = GateContext { plan_mode: true, ..context() };
    assert_eq!(verdict_in(&ComputerAction::Look, &reading(), &plan), Verdict::Allow);
    for action in all_actions().into_iter().filter(|each| *each != ComputerAction::Look) {
        assert_eq!(verdict_in(&action, &reading(), &plan), refuse(Refusal::PlanMode), "{action:?}");
    }
}

/// neither opens, types, presses nor looks while a password field has the focus
#[test]
fn does_nothing_but_click_while_a_password_field_has_the_focus() {
    let on = Reading { secure: true, ..reading() };
    for action in [open(edit()), ComputerAction::Type, press(&["Return"]), ComputerAction::Look] {
        assert_eq!(verdict(&action, &on), refuse(Refusal::Password), "{action:?}");
    }
    assert_eq!(verdict(&click(), &on), Verdict::Allow);
}

// --- shortcuts that leave the app

/// are refused in any order and case
#[test]
fn shortcuts_are_refused_in_any_order_and_case() {
    #[rustfmt::skip]
    let forbidden = [
        "cmd+tab", "cmd+shift+tab", "Tab+cmd", "COMMAND+TAB", "shift+Command+Tab", "cmd+space", "alt+cmd+space", "option+space", "ctrl+spacebar", "control+cmd+space",
        "ctrl+up", "ctrl+down", "ctrl+left", "Ctrl+Right", "control+arrow_up", "ctrl+shift+left", "cmd+alt+escape", "option+command+esc", "shift+alt+cmd+esc",
        "cmd+q", "ctrl+cmd+q", "cmd+control+Q", "cmd+shift+q", "alt+shift+cmd+q", "cmd+h", "H+cmd", "alt+command+h", "cmd+shift+3", "shift+cmd+4", "5+cmd+shift",
        "cmd+ctrl+shift+4", "command+shift+6", "f3", "f11", "ctrl+f2", "ctrl+f3", "ctrl+f8", "fn+a", "fn+left",
    ];
    for chord in forbidden {
        // 'Tab+cmd' and '5+cmd+shift' are not chords the driver reads: refused all the same
        assert!(leaves_the_app(&[chord]), "{chord}");
        assert_eq!(verdict(&press(&[chord]), &reading()), refuse(Refusal::Shortcut), "{chord}");
    }
}

/// go one at a time: a longer list is refused, each chord being judged on a reading of its own
#[test]
fn chords_go_one_at_a_time() {
    for keys in [&["cmd+a", "cmd+c"][..], &["ctrl+tab", "Return"], &["tab", "a"], &["w", "h", "o", "Return"]] {
        assert_eq!(verdict(&press(keys), &reading()), refuse(Refusal::Sequence), "{keys:?}");
    }
    assert_eq!(verdict(&press(&["cmd+a", "cmd+tab"]), &reading()), refuse(Refusal::Shortcut));
}

/// are found anywhere in a sequence
#[test]
fn shortcuts_are_found_anywhere_in_a_sequence() {
    assert!(leaves_the_app(&["cmd+a", "cmd+c", "cmd+tab"]));
}

// a list that is not one of strings cannot be handed to it here: whoever reads the agent's arguments refuses it
/// include whatever cannot be read as a chord
#[test]
fn shortcuts_include_whatever_cannot_be_read() {
    for chord in ["", " ", "cmd+", "+a", "super+a", "meta+tab", "⌘+tab", "cmd,tab", "cmd tab", "cmd+cmd+a", "cmd+command+a", "mission_control", "constructor", "toString+a"] {
        assert!(leaves_the_app(&[chord]), "{chord:?}");
    }
    assert!(leaves_the_app::<&str>(&[]));
}

/// leave the ordinary ones alone
#[test]
fn shortcuts_leave_the_ordinary_ones_alone() {
    #[rustfmt::skip]
    let ordinary = [
        "Return", "enter", "Tab", "shift+tab", "escape", "space", "shift+space", "up", "alt+left", "cmd+left", "cmd+a", "cmd+c", "cmd+v", "cmd+s", "cmd+z", "cmd+shift+z",
        "h", "q", "ctrl+h", "cmd+w", "cmd+`", "cmd+3", "cmd+shift+t", "ctrl+a", "f5", "delete", "backspace", "forward_delete", "cmd+[", "cmd+=", "page_down", " cmd + b ",
    ];
    for chord in ordinary {
        assert!(!leaves_the_app(&[chord]), "{chord}");
    }
    assert!(!leaves_the_app(&ordinary));
}

// --- hasSecureField

const SECURE_NAME: &str = "champ de texte sécurisé";

fn field(ax_role: Option<&str>, role_description: Option<&str>) -> ScreenElement {
    ScreenElement { ax_role: ax_role.map(str::to_owned), role_description: role_description.map(str::to_owned) }
}

/// finds a password field by its role, or by the name macOS gives one
#[test]
fn finds_a_password_field_by_its_role_or_name() {
    let plain = || field(Some("AXTextField"), Some("champ de texte"));
    let has = |other| has_secure_field(Some(&[plain(), other]), SECURE_NAME);
    assert!(has(field(Some("AXSecureTextField"), None)));
    assert!(has(field(Some("AXTextField"), Some("Champ de texte sécurisé"))));
    assert!(has(field(Some("AXTextField"), Some("secure text field"))));
    assert!(!has(field(None, None)));
    assert!(!has_secure_field(Some(&[]), SECURE_NAME));
}

/// says yes when it cannot tell: no list, or no name of a password field
#[test]
fn says_yes_when_it_cannot_tell() {
    assert!(has_secure_field(None, SECURE_NAME));
    assert!(has_secure_field(Some(&[]), ""));
}

// --- takenBack

const AT: Point = Point { x: 500.0, y: 500.0 };
fn moved_to(x: f64, y: f64) -> bool {
    taken_back(Some(AT), Point { x, y }, false)
}

/// sees a pointer more than 4 px from where the last action left it
#[test]
fn sees_a_pointer_more_than_4_px_away() {
    assert!(!moved_to(503.0, 500.0));
    assert!(!moved_to(500.0, 504.0));
    assert!(moved_to(505.0, 500.0));
    assert!(moved_to(500.0, 495.0));
    assert!(moved_to(504.0, 504.0));
}

/// says nothing while an action is under way, nor before the first one
#[test]
fn says_nothing_during_an_action_nor_before_the_first() {
    let far = Point { x: 900.0, y: 900.0 };
    assert!(!taken_back(Some(AT), far, true));
    assert!(!taken_back(None, far, false));
}

/// counts an unreadable pointer as taken back
#[test]
fn counts_an_unreadable_pointer_as_taken_back() {
    assert!(moved_to(f64::NAN, 500.0));
}

#[test]
fn knows_its_own_app() {
    assert!(is_atrium("io.github.fantomiald.open-space"));
    assert!(is_atrium("com.github.Electron"));
    assert!(!is_atrium("com.apple.TextEdit"));
    assert!(!is_atrium(""));
}
