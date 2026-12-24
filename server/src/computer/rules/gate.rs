//! The rules of computer use: what an agent may do on the user's Mac, checked by Atrium before each action against the app
//! really in front and under the point, never only told to the agent. Pure: the reading of the screen (the watcher's) and
//! the time come in. In doubt (an old reading, no app in front, no window under the point) it asks or refuses.
//!
//! ponytail: windows are told apart by their app only, never by their title, so a page of Atrium in a second window of an
//! agreed browser is not seen until it has the focus. The caller keeps to the picture of the front window.

use std::collections::HashSet;

use serde::Deserialize;
use shared::types::{ComputerApp, ComputerReason};

use crate::base::text;

const MAX_AGE_MS: f64 = 500.0;
const MOVED_PX: f64 = 4.0;

// The lists below hold bundle ids in lower case (macOS does not mind the case), each matched from its start.

/// Never, even asked: what asks the user for a password or a permission, and Spotlight, which opens anything.
#[rustfmt::skip]
const NEVER: &[&str] = &[
    "com.apple.securityagent", "com.apple.usernotificationcenter", "com.apple.localauthentication.uiagent", "com.apple.loginwindow",
    "com.apple.spotlight", "com.apple.accessibility.universalaccessauthwarn", "com.apple.coreservices.uiagent",
];
/// The same by their process names, for a window macOS gives no bundle id.
#[rustfmt::skip]
const NEVER_NAMES: &[&str] = &["securityagent", "usernotificationcenter", "coreautha", "loginwindow", "spotlight", "universalaccessauthwarn", "coreservicesuiagent"];

/// Asked at each action: what they hold or can do is too much to agree to once.
#[rustfmt::skip]
const ASKED_EACH_TIME: &[(ComputerReason, &[&str])] = &[
    // password managers, Apple's Keychain Access and Passwords: every account of the user
    (ComputerReason::Passwords, &[
        "com.apple.keychainaccess", "com.apple.passwords", "com.1password.", "com.agilebits.", "com.bitwarden.", "com.dashlane.",
        "com.lastpass.", "org.keepassxc.", "me.proton.pass", "in.sinew.", "com.nordpass.", "com.markmcguill.strongbox", "com.keepersecurity.", "com.hicknhacksoftware.macpass",
    ]),
    // System Settings: the permissions, the accounts, the security of the Mac
    (ComputerReason::System, &["com.apple.systempreferences"]),
    // terminals: any command at all
    (ComputerReason::Terminal, &[
        "com.apple.terminal", "com.googlecode.iterm2", "net.kovidgoyal.kitty", "org.alacritty", "io.alacritty", "com.github.wez.wezterm",
        "dev.warp.", "com.mitchellh.ghostty", "co.zeit.hyper", "org.tabby", "com.raphaelamorim.rio", "dev.commandline.waveterm", "com.termius",
    ]),
    // scripts and automations: they drive the other apps, past these rules
    (ComputerReason::Automation, &["com.apple.scripteditor", "com.apple.automator", "com.apple.shortcuts"]),
    // Atrium itself, installed or run from its code (Electron): an agent could approve its own requests there
    (ComputerReason::Atrium, &["io.github.fantomiald.open-space", "com.github.electron"]),
];

/// The Dock lays a window nobody sees over its whole screen, at this level: clicks go through it, off the Dock's own strip.
const DOCK: &str = "com.apple.dock";
const DOCK_OVERLAY_LAYER: i64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// In the screen's points, from the top left of the main screen, as CGWindowList gives them.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenWindow {
    /// its window number (kCGWindowNumber): what the driver is given to look at it or type in it
    pub id: i64,
    pub pid: i64,
    /// '' when macOS gives the app none
    pub bundle_id: String,
    /// the app's name, never the window's title
    pub owner: String,
    pub layer: i64,
    pub bounds: Bounds,
}

/// The app in front, and its process.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Front {
    pub pid: i64,
    pub bundle_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Reading {
    /// when it was read, in ms
    pub at: f64,
    pub pointer: Point,
    /// null when no app is in front; a line that leaves it out is no reading (serde would read it as null without this)
    #[serde(deserialize_with = "Option::deserialize")]
    pub front: Option<Front>,
    /// the windows on screen, front to back
    pub windows: Vec<ScreenWindow>,
    /// each screen without its menu bar and its Dock: NSScreen.visibleFrame, with y = main screen's height - origin.y - height
    pub usable: Vec<Bounds>,
    /// a password field has the focus (IsSecureEventInputEnabled)
    pub secure: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ComputerAction {
    Open {
        app: ComputerApp,
    },
    Look,
    Type,
    /// one chord only, as the driver reads it ('cmd+shift+t', 'Return'): what it changes is judged before the next one
    Press {
        keys: Vec<String>,
    },
    /// `at` in the screen's points
    Click {
        at: Point,
    },
    Scroll {
        at: Point,
    },
}

#[derive(Debug, Clone)]
pub struct GateContext {
    pub now: f64,
    pub plan_mode: bool,
    /// a page of Atrium open on this computer (never a phone's) has the focus
    pub atrium_in_front: bool,
    /// a card waits, for this session or another
    pub card_waiting: bool,
    /// The app the user just allowed for this one action, on a card with `once`. Their click left Atrium in front: bring the
    /// app back before judging the action again.
    pub allowed_once: Option<ComputerApp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Stale,
    CardWaiting,
    NoApp,
    SystemWindow,
    PlanMode,
    Password,
    Shortcut,
    Sequence,
    Floating,
    NoTarget,
    Covered,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allow,
    Ask {
        app: ComputerApp,
        once: bool,
        reason: ComputerReason,
    },
    /// `app`: whose panel is in the way, for `Floating`
    Refuse {
        why: Refusal,
        app: Option<ComputerApp>,
    },
}

/// An element of the driver's list, as far as the gate reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenElement {
    pub ax_role: Option<String>,
    pub role_description: Option<String>,
}

fn listed(bundle_id: &str, ids: &[&str]) -> bool {
    let lower = bundle_id.to_lowercase();
    ids.iter().any(|id| lower.starts_with(id))
}

fn is_never(bundle_id: &str, name: &str) -> bool {
    listed(bundle_id, NEVER) || NEVER_NAMES.contains(&name.to_lowercase().as_str())
}

fn group_of(bundle_id: &str) -> Option<ComputerReason> {
    if bundle_id.is_empty() {
        return Some(ComputerReason::Unidentified);
    }
    ASKED_EACH_TIME.iter().find(|(_, ids)| listed(bundle_id, ids)).map(|(reason, _)| reason.clone())
}

fn holds(area: &Bounds, point: Point) -> bool {
    point.x >= area.x && point.x < area.x + area.width && point.y >= area.y && point.y < area.y + area.height
}

pub fn overlap(a: &Bounds, b: &Bounds) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// macOS's menu bar, one a screen.
fn is_menu_bar(window: &ScreenWindow) -> bool {
    window.bundle_id.is_empty() && window.owner == "Window Server" && window.layer == 24
}

fn within(area: &Bounds, bounds: &Bounds) -> bool {
    bounds.x >= area.x && bounds.y >= area.y && bounds.x + bounds.width <= area.x + area.width && bounds.y + bounds.height <= area.y + area.height
}

/// Off the menu bars and the Dock: an icon up there is not a window on screen. The usable areas are not enough to tell:
/// that of a second screen holds its menu bar.
fn in_sight(reading: &Reading, window: &ScreenWindow) -> bool {
    reading.usable.iter().any(|area| overlap(area, &window.bounds)) && !reading.windows.iter().any(|each| is_menu_bar(each) && within(&each.bounds, &window.bounds))
}

fn same_app(window: &ScreenWindow, front: &Front) -> bool {
    if !window.bundle_id.is_empty() && !front.bundle_id.is_empty() { window.bundle_id == front.bundle_id } else { window.pid == front.pid }
}

/// The window a click at this point would reach, or none: the first one holding it, past the Dock's overlay. None in the
/// menu bar, on the Dock or off the screens, where the windows do not tell who gets the click.
pub fn owner_at(reading: &Reading, point: Point) -> Option<&ScreenWindow> {
    if !reading.usable.iter().any(|area| holds(area, point)) {
        return None;
    }
    reading.windows.iter().find(|each| holds(&each.bounds, point) && !(each.bundle_id == DOCK && each.layer == DOCK_OVERLAY_LAYER))
}

/// Atrium's own app, installed or run from its code.
pub fn is_atrium(bundle_id: &str) -> bool {
    group_of(bundle_id) == Some(ComputerReason::Atrium)
}

fn refuse(why: Refusal) -> Verdict {
    Verdict::Refuse { why, app: None }
}

/// What stops an action whatever app it is for.
fn blocked(reading: &Reading, action: &ComputerAction, context: &GateContext) -> Option<Refusal> {
    if context.card_waiting {
        return Some(Refusal::CardWaiting);
    }
    let Some(front) = reading.front.as_ref().filter(|front| !front.name.is_empty() || !front.bundle_id.is_empty()) else {
        return Some(Refusal::NoApp);
    };
    if is_never(&front.bundle_id, &front.name) || reading.windows.iter().any(|each| is_never(&each.bundle_id, &each.owner) && in_sight(reading, each)) {
        return Some(Refusal::SystemWindow);
    }
    let clicks = matches!(action, ComputerAction::Click { .. } | ComputerAction::Scroll { .. });
    if context.plan_mode && *action != ComputerAction::Look {
        return Some(Refusal::PlanMode);
    }
    // Only a click or a scroll in the app in front goes on: the rest would reach the field, picture it or take its focus away
    if reading.secure && !clicks {
        return Some(Refusal::Password);
    }
    match action {
        ComputerAction::Press { keys } if leaves_the_app(keys) => Some(Refusal::Shortcut),
        // a chord may move to another tab, field or app: the next one is judged on a new reading
        ComputerAction::Press { keys } if keys.len() > 1 => Some(Refusal::Sequence),
        _ => None,
    }
}

/// What macOS lays over the screen without taking the keys. Anything else that floats may take them: a launcher does, and never comes in front.
#[rustfmt::skip]
const KEYLESS: &[&str] = &[
    "com.apple.notificationcenterui", "com.apple.windowmanager", "com.apple.osduihelper", "com.apple.screencaptureui",
    "com.apple.textinputmenuagent", "com.apple.textinputui.xpc.cursoruiviewservice",
    // the save panel of the app in front: the keys are for it
    "com.apple.appkit.xpc.openandsavepanelservice",
    // its window can be kept on top, and its pages say themselves when they have the focus
    "io.github.fantomiald.open-space",
];

fn takes_no_keys(window: &ScreenWindow) -> bool {
    let bundle_id = window.bundle_id.to_lowercase();
    if bundle_id == DOCK {
        return window.layer == DOCK_OVERLAY_LAYER;
    }
    // macOS asks every input method for this word in its bundle id
    listed(&bundle_id, KEYLESS) || bundle_id.contains(".inputmethod.") || (bundle_id.is_empty() && window.owner == "Window Server")
}

/// The window of another app that may take the keys although `front` is in front: one that floats, or an ordinary one laid
/// over its window.
///
/// ponytail: a harmless panel of an app (a recorder's bar) cannot be told from a launcher's by the list of windows, so the
/// user is asked to close it. Who has the keys is only known through Accessibility, should this refuse too much.
fn panel_over<'a>(reading: &'a Reading, front: &Front) -> Option<&'a ScreenWindow> {
    let main = reading.windows.iter().position(|each| each.layer == 0 && same_app(each, front));
    let covers_main = |index: usize, window: &ScreenWindow| main.is_some_and(|main| index < main && overlap(&window.bounds, &reading.windows[main].bounds));
    reading
        .windows
        .iter()
        .enumerate()
        .find(|&(index, each)| {
            let above = each.layer > 0 || (each.layer == 0 && covers_main(index, each));
            above && !same_app(each, front) && !takes_no_keys(each) && in_sight(reading, each)
        })
        .map(|(_, window)| window)
}

/// The card to show before acting on this app, or none when it may be acted on.
fn card_for(bundle_id: &str, name: &str, agreed: &HashSet<String>, context: &GateContext, shows_atrium: bool) -> Option<Verdict> {
    if context.allowed_once.as_ref().is_some_and(|once| once.bundle_id == bundle_id && (!bundle_id.is_empty() || once.name == name)) {
        return None;
    }
    let app = || ComputerApp { bundle_id: bundle_id.to_owned(), name: name.to_owned() };
    let protected_as = if shows_atrium { Some(ComputerReason::Atrium) } else { group_of(bundle_id) };
    match protected_as {
        Some(reason) => Some(Verdict::Ask { app: app(), once: true, reason }),
        None => (!agreed.contains(bundle_id)).then(|| Verdict::Ask { app: app(), once: false, reason: ComputerReason::New }),
    }
}

/// A click or a scroll must reach the app in front: a card for the other one only when agreeing to it would help.
fn judge_point(reading: &Reading, point: Point, front: &Front, agreed: &HashSet<String>) -> Verdict {
    let Some(target) = owner_at(reading, point) else { return refuse(Refusal::NoTarget) };
    if same_app(target, front) {
        return Verdict::Allow;
    }
    if group_of(&target.bundle_id).is_some() || agreed.contains(&target.bundle_id) {
        return refuse(Refusal::Covered);
    }
    Verdict::Ask { app: ComputerApp { bundle_id: target.bundle_id.clone(), name: target.owner.clone() }, once: false, reason: ComputerReason::New }
}

pub fn judge(reading: Option<&Reading>, action: &ComputerAction, agreed: &HashSet<String>, context: &GateContext) -> Verdict {
    // without the usable areas, a window on screen cannot be told from an icon of the menu bar: no reading at all.
    // An age that is no number is in no range.
    let Some(reading) = reading.filter(|reading| !reading.usable.is_empty() && (0.0..MAX_AGE_MS).contains(&(context.now - reading.at))) else {
        return refuse(Refusal::Stale);
    };
    if let Some(why) = blocked(reading, action, context) {
        return refuse(why);
    }
    let front = reading.front.as_ref().expect("blocked refuses a reading with no app in front");
    if matches!(action, ComputerAction::Type | ComputerAction::Press { .. })
        && let Some(panel) = panel_over(reading, front)
    {
        return Verdict::Refuse { why: Refusal::Floating, app: Some(ComputerApp { bundle_id: panel.bundle_id.clone(), name: panel.owner.clone() }) };
    }
    if let ComputerAction::Open { app } = action {
        if is_never(&app.bundle_id, &app.name) {
            return refuse(Refusal::SystemWindow);
        }
        if app.bundle_id.is_empty() {
            return refuse(Refusal::NoApp);
        }
        return card_for(&app.bundle_id, &app.name, agreed, context, false).unwrap_or(Verdict::Allow);
    }
    if let Some(card) = card_for(&front.bundle_id, &front.name, agreed, context, context.atrium_in_front) {
        return card;
    }
    match *action {
        ComputerAction::Click { at } | ComputerAction::Scroll { at } => judge_point(reading, at, front, agreed),
        _ => Verdict::Allow,
    }
}

// A chord as the driver reads it (Peekaboo 4.11.0, KeyboardChord): modifiers then one key, joined by '+', any case.
fn modifier(word: &str) -> Option<&'static str> {
    Some(match word {
        "cmd" | "command" => "cmd",
        "shift" => "shift",
        "option" | "alt" => "alt",
        "ctrl" | "control" => "ctrl",
        "fn" => "fn",
        _ => return None,
    })
}

#[rustfmt::skip]
const ALIASES: &[(&str, &str)] = &[
    ("enter", "return"), ("esc", "escape"), ("backspace", "delete"), ("del", "delete"), ("spacebar", "space"), ("page_up", "pageup"),
    ("page_down", "pagedown"), ("forward_delete", "forwarddelete"), ("arrow_left", "left"), ("arrow_right", "right"), ("arrow_down", "down"),
    ("arrow_up", "up"), ("left_bracket", "leftbracket"), ("[", "leftbracket"), ("right_bracket", "rightbracket"), ("]", "rightbracket"),
    ("=", "equal"), ("-", "minus"), ("'", "quote"), (";", "semicolon"), ("\\", "backslash"), (",", "comma"), ("/", "slash"), (".", "period"),
    ("`", "grave"), ("caps_lock", "capslock"),
];

#[rustfmt::skip]
const NAMED_KEYS: &[&str] = &[
    "return", "tab", "space", "delete", "escape", "capslock", "clear", "help", "home", "end", "pageup", "pagedown", "forwarddelete",
    "left", "right", "up", "down", "equal", "minus", "rightbracket", "leftbracket", "quote", "semicolon", "backslash", "comma", "slash", "period", "grave",
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
];

fn is_key(word: &str) -> bool {
    NAMED_KEYS.contains(&word) || matches!(word.as_bytes(), [b'a'..=b'z' | b'0'..=b'9'])
}

#[rustfmt::skip]
const CTRL_KEYS: &[&str] = &["left", "right", "up", "down", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12"];

/// macOS's own shortcuts that bring up something else than the app: each holds these modifiers, more or not, and one of these keys.
const LEAVING: &[(&[&str], &[&str])] = &[
    // the app switcher
    (&["cmd"], &["tab"]),
    // Spotlight, the Finder's search, the input menu, the launchers
    (&["cmd"], &["space"]),
    (&["alt"], &["space"]),
    (&["ctrl"], &["space"]),
    // Mission Control and the spaces, the menu bar and the Dock by the keyboard
    (&["ctrl"], CTRL_KEYS),
    // Mission Control and the desktop
    (&[], &["f3", "f11"]),
    // Force Quit
    (&["cmd", "alt"], &["escape"]),
    // hide or quit the app, which brings another one forward; with more modifiers, lock the screen and log out
    (&["cmd"], &["h", "q"]),
    // screen captures
    (&["cmd", "shift"], &["3", "4", "5", "6"]),
];

fn chord_leaves(chord: &str) -> bool {
    let mut parts: Vec<String> = chord.split('+').map(|part| text::trim(part).to_lowercase()).collect();
    let last = parts.pop().unwrap_or_default();
    let key = ALIASES.iter().find(|(alias, _)| *alias == last).map_or(last.as_str(), |(_, key)| key);
    let mods: Option<HashSet<&str>> = parts.iter().map(|part| modifier(part)).collect();
    // what cannot be read is refused; fn is macOS's own modifier (Quick Note, Control Center, the desktop)
    let Some(mods) = mods else { return true };
    if !is_key(key) || mods.len() != parts.len() || mods.contains("fn") {
        return true;
    }
    LEAVING.iter().any(|(held, keys)| keys.contains(&key) && held.iter().all(|each| mods.contains(each)))
}

/// Whether pressing these chords, one after the other, could leave the app. No chord at all could.
pub fn leaves_the_app<S: AsRef<str>>(keys: &[S]) -> bool {
    keys.is_empty() || keys.iter().any(|chord| chord_leaves(chord.as_ref()))
}

/// Whether the driver's element list holds a password field: its role, or `secure_name`, what this Mac calls one (and the
/// English name, for an app running in English). Without the list or the name, yes: the picture is withheld.
pub fn has_secure_field(elements: Option<&[ScreenElement]>, secure_name: &str) -> bool {
    let Some(elements) = elements.filter(|_| !secure_name.is_empty()) else { return true };
    let secure_name = secure_name.to_lowercase();
    elements.iter().any(|each| {
        let described = each.role_description.as_deref().unwrap_or_default().to_lowercase();
        each.ax_role.as_deref() == Some("AXSecureTextField") || described == secure_name || described == "secure text field"
    })
}

/// Whether the user moved the mouse: it is away from where the last action left it, and no action is under way.
pub fn taken_back(expected: Option<Point>, pointer: Point, acting: bool) -> bool {
    let Some(expected) = expected.filter(|_| !acting) else { return false };
    let moved = (pointer.x - expected.x).hypot(pointer.y - expected.y);
    // an unreadable pointer counts as moved
    moved.is_nan() || moved > MOVED_PX
}
