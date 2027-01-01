//! The rules of computer use: what an agent may do on the user's Mac, checked by Snowkite before each action against the app
//! it opened and the screen as the watcher reads it, never only told to the agent. Pure: the reading of the screen and the
//! time come in. In doubt (an old reading, no app, a password field that cannot be told) it asks or refuses.

use std::collections::HashSet;

use serde::Deserialize;
use shared::types::{ComputerApp, ComputerReason};

use crate::base::text;

const MAX_AGE_MS: f64 = 500.0;
/// the user is at it while they touched the mouse or the keyboard less than this ago
const USER_MS: f64 = 2000.0;

// The lists below hold bundle ids in lower case (macOS does not mind the case), each matched from its start.

/// Never, even asked: what asks the user for a password or a permission, and Spotlight, which opens anything.
#[rustfmt::skip]
const NEVER: &[&str] = &[
    "com.apple.securityagent", "com.apple.usernotificationcenter", "com.apple.localauthentication.uiagent", "com.apple.loginwindow",
    "com.apple.spotlight", "com.apple.accessibility.universalaccessauthwarn", "com.apple.coreservices.uiagent",
];

/// Asked at each action, until the user agrees to one of them for the session: never for good.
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
    // editors and coding agents: a terminal or a task of theirs runs any command
    (ComputerReason::Code, &[
        "com.microsoft.vscode", "com.vscodium", "com.todesktop.230313mzl4w4u92", "com.exafunction.windsurf", "com.google.antigravity", "dev.kiro.",
        "com.trae.", "dev.zed.", "com.apple.dt.xcode", "com.jetbrains.", "com.google.android.studio", "com.sublimetext.", "com.panic.nova",
        "org.vim.macvim", "org.gnu.emacs", "com.openai.codex", "com.anthropic.claudefordesktop",
    ]),
    // scripts and automations: they drive the other apps, past these rules
    (ComputerReason::Automation, &[
        "com.apple.scripteditor", "com.apple.automator", "com.apple.shortcuts", "com.raycast.", "com.runningwithcrayons.alfred", "org.hammerspoon.",
        "com.stairways.keyboardmaestro", "com.hegenberg.bettertouchtool",
    ]),
    // Snowkite itself, installed or run from its code (Electron): an agent could approve its own requests there
    (ComputerReason::Snowkite, &["io.github.fantomiald.open-space", "com.github.electron"]),
];

const FINDER: &str = "com.apple.finder";
/// A web browser: the user's accounts are open in it, so it is never agreed to for good.
#[rustfmt::skip]
const BROWSERS: &[&str] = &[
    "com.google.chrome", "org.chromium.", "com.apple.safari", "org.mozilla.", "com.microsoft.edgemac", "com.brave.", "company.thebrowser.",
    "com.operasoftware.", "com.vivaldi.", "app.zen-browser.", "com.kagi.", "com.duckduckgo.",
];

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
    /// null when no app is in front; a line that leaves it out is no reading (serde would read it as null without this)
    #[serde(deserialize_with = "Option::deserialize")]
    pub front: Option<Front>,
    /// the windows on screen, front to back
    pub windows: Vec<ScreenWindow>,
    /// a password field has the focus (IsSecureEventInputEnabled)
    pub secure: bool,
    /// how long since the user last touched the mouse or the keyboard, in ms
    #[serde(rename = "idleMs")]
    pub idle_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ComputerAction {
    Open {
        app: ComputerApp,
    },
    Look,
    Type,
    Set,
    Click,
    Scroll,
    /// one chord only, as the driver reads it ('cmd+shift+t', 'Return'): what it changes is judged before the next one
    Press {
        keys: Vec<String>,
    },
}

#[derive(Debug, Clone)]
pub struct GateContext {
    pub now: f64,
    pub plan_mode: bool,
    /// a page of Snowkite is in the window the agent uses, or may be: one is open in a web browser of this computer and this
    /// is a browser
    pub shows_snowkite: bool,
    /// a card waits, for this session or another
    pub card_waiting: bool,
    /// the app the user just allowed for this one action, on a card with `once`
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
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allow,
    Ask { app: ComputerApp, once: bool, reason: ComputerReason },
    Refuse { why: Refusal },
}

/// An element of the driver's list, as far as the gate reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScreenElement {
    pub role: String,
    pub subrole: String,
}

fn listed(bundle_id: &str, ids: &[&str]) -> bool {
    let lower = bundle_id.to_lowercase();
    ids.iter().any(|id| lower.starts_with(id))
}

pub fn is_browser(bundle_id: &str) -> bool {
    listed(bundle_id, BROWSERS)
}

pub fn overlap(a: &Bounds, b: &Bounds) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// Whether the user is using this app right now: the agent waits until they pause or leave it.
pub fn user_is_in(reading: Option<&Reading>, app: Option<&ComputerApp>) -> bool {
    let (Some(reading), Some(app)) = (reading, app) else { return false };
    reading.front.as_ref().is_some_and(|front| front.bundle_id == app.bundle_id) && reading.idle_ms < USER_MS
}

/// Whether an app that asks at each action may be agreed to for the session. Never one that holds the passwords, nor
/// Snowkite, where an agent would answer its own requests and those of the other sessions.
pub fn for_session(reason: &ComputerReason) -> bool {
    matches!(reason, ComputerReason::Code | ComputerReason::Terminal | ComputerReason::System | ComputerReason::Automation)
}

/// The card to show before acting on this app, or none when it may be acted on.
fn card_for(app: &ComputerApp, agreed: &HashSet<String>, context: &GateContext, opening: bool) -> Option<Verdict> {
    if context.allowed_once.as_ref().is_some_and(|once| once.bundle_id == app.bundle_id) {
        return None;
    }
    let protected_as = if context.shows_snowkite && !opening {
        Some(ComputerReason::Snowkite)
    } else {
        ASKED_EACH_TIME.iter().find(|(_, ids)| listed(&app.bundle_id, ids)).map(|(reason, _)| reason.clone())
    };
    let ask = |once, reason| Some(Verdict::Ask { app: app.clone(), once, reason });
    match protected_as {
        Some(reason) if agreed.contains(&app.bundle_id) && for_session(&reason) => None,
        Some(reason) => ask(true, reason),
        None if agreed.contains(&app.bundle_id) => None,
        None => ask(false, if app.bundle_id.to_lowercase() == FINDER { ComputerReason::Files } else { ComputerReason::New }),
    }
}

/// What stops an action in this app, agreed or not.
fn blocked(reading: &Reading, app: &ComputerApp, action: &ComputerAction, context: &GateContext) -> Option<Refusal> {
    if context.card_waiting {
        return Some(Refusal::CardWaiting);
    }
    if app.bundle_id.is_empty() {
        return Some(Refusal::NoApp);
    }
    if listed(&app.bundle_id, NEVER) {
        return Some(Refusal::SystemWindow);
    }
    if context.plan_mode && *action != ComputerAction::Look {
        return Some(Refusal::PlanMode);
    }
    // a password field, in the app in front: this one, or one that cannot be told
    let in_front = reading.front.as_ref().is_none_or(|front| front.bundle_id.is_empty() || front.bundle_id == app.bundle_id);
    if in_front && reading.secure && !matches!(action, ComputerAction::Open { .. }) {
        return Some(Refusal::Password);
    }
    match action {
        ComputerAction::Press { keys } if leaves_the_app(keys) => Some(Refusal::Shortcut),
        // a chord may move to another tab, field or app: the next one is judged on a new reading
        ComputerAction::Press { keys } if keys.len() > 1 => Some(Refusal::Sequence),
        _ => None,
    }
}

fn refuse(why: Refusal) -> Verdict {
    Verdict::Refuse { why }
}

/// `app` is the one the session opened: the driver acts in it alone, wherever its window is.
pub fn judge(reading: Option<&Reading>, app: Option<&ComputerApp>, action: &ComputerAction, agreed: &HashSet<String>, context: &GateContext) -> Verdict {
    // an age that is no number is in no range
    let Some(reading) = reading.filter(|reading| (0.0..MAX_AGE_MS).contains(&(context.now - reading.at))) else {
        return refuse(Refusal::Stale);
    };
    let target = match action {
        ComputerAction::Open { app } => Some(app),
        _ => app,
    };
    let Some(target) = target else { return refuse(Refusal::NoApp) };
    if let Some(why) = blocked(reading, target, action, context) {
        return refuse(why);
    }
    card_for(target, agreed, context, matches!(action, ComputerAction::Open { .. })).unwrap_or(Verdict::Allow)
}

// A chord: modifiers then one key, joined by '+', any case.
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

/// The key of a chord, under the name the lists give it, and its modifiers (None for a word that is none).
fn parts_of(chord: &str) -> (String, Vec<Option<&'static str>>) {
    let mut parts: Vec<String> = chord.split('+').map(|part| text::trim(part).to_lowercase()).collect();
    let last = parts.pop().unwrap_or_default();
    let key = ALIASES.iter().find(|(alias, _)| *alias == last).map_or(last.as_str(), |(_, key)| key).to_owned();
    (key, parts.iter().map(|part| modifier(part)).collect())
}

/// A chord judged already, as the keys the driver names: the modifiers, then the key.
pub fn driver_keys(chord: &str) -> Vec<String> {
    let (key, mods) = parts_of(chord);
    // the driver knows a sign by itself, not by its name
    let sign = ALIASES.iter().rev().find(|(alias, name)| alias.chars().count() == 1 && *name == key).map(|(alias, _)| (*alias).to_owned());
    mods.into_iter().flatten().map(str::to_owned).chain([sign.unwrap_or(key)]).collect()
}

fn chord_leaves(chord: &str) -> bool {
    let (key, held) = parts_of(chord);
    let key = key.as_str();
    let mods: Option<HashSet<&str>> = held.iter().copied().collect();
    // what cannot be read is refused; fn is macOS's own modifier (Quick Note, Control Center, the desktop)
    let Some(mods) = mods else { return true };
    if !is_key(key) || mods.len() != held.len() || mods.contains("fn") {
        return true;
    }
    LEAVING.iter().any(|(held, keys)| keys.contains(&key) && held.iter().all(|each| mods.contains(each)))
}

/// Whether pressing these chords, one after the other, could leave the app. No chord at all could.
pub fn leaves_the_app<S: AsRef<str>>(keys: &[S]) -> bool {
    keys.is_empty() || keys.iter().any(|chord| chord_leaves(chord.as_ref()))
}

/// Whether a window holds a password field. Without the list, yes: its picture is withheld.
pub fn has_secure_field(elements: Option<&[&ScreenElement]>) -> bool {
    elements.is_none_or(|elements| elements.iter().any(|each| each.role == "AXSecureTextField" || each.subrole == "AXSecureTextField"))
}
