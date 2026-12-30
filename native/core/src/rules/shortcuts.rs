//! The keyboard shortcuts the user can change (shared/shortcuts.ts). A combo is kept as a canonical string: `Mod+`,
//! `Alt+`, `Shift+`, in this order and each optional, then a key. `Mod` is Command on a Mac, Control elsewhere; the key is
//! one printable character in lower case (`+` included) or a name of NAMED_KEYS.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;

use super::js::{self, SPACES};

/// An action a combo can be given to, by its word in the settings (`Preferences.shortcuts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    Search,
    OpenFile,
    SearchFiles,
    Settings,
    Usage,
    Terminal,
    ThreadSearch,
    NewSession,
    QuickSession,
    TagSession,
    NextWaiting,
    LastTab,
    Dictate,
    WindowLeft,
    WindowRight,
    WindowZoom,
    NextSession,
    PreviousSession,
    PreviousAsk,
    NextAsk,
    FocusMessage,
    RenameSession,
    PinSession,
    RestSession,
    CloseSession,
    Changes,
    Files,
    Browser,
}

impl ShortcutAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::OpenFile => "openFile",
            Self::SearchFiles => "searchFiles",
            Self::Settings => "settings",
            Self::Usage => "usage",
            Self::Terminal => "terminal",
            Self::ThreadSearch => "threadSearch",
            Self::NewSession => "newSession",
            Self::QuickSession => "quickSession",
            Self::TagSession => "tagSession",
            Self::NextWaiting => "nextWaiting",
            Self::LastTab => "lastTab",
            Self::Dictate => "dictate",
            Self::WindowLeft => "windowLeft",
            Self::WindowRight => "windowRight",
            Self::WindowZoom => "windowZoom",
            Self::NextSession => "nextSession",
            Self::PreviousSession => "previousSession",
            Self::PreviousAsk => "previousAsk",
            Self::NextAsk => "nextAsk",
            Self::FocusMessage => "focusMessage",
            Self::RenameSession => "renameSession",
            Self::PinSession => "pinSession",
            Self::RestSession => "restSession",
            Self::CloseSession => "closeSession",
            Self::Changes => "changes",
            Self::Files => "files",
            Self::Browser => "browser",
        }
    }
}

/// How the modifiers are written on a computer.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyNames {
    pub r#mod: String,
    pub alt: String,
    pub shift: String,
    pub mac: bool,
}

pub const SHORTCUT_ACTIONS: [ShortcutAction; 28] = {
    use ShortcutAction::*;
    [
        Search,
        OpenFile,
        SearchFiles,
        Settings,
        Usage,
        Terminal,
        ThreadSearch,
        NewSession,
        QuickSession,
        TagSession,
        NextWaiting,
        LastTab,
        Dictate,
        WindowLeft,
        WindowRight,
        WindowZoom,
        NextSession,
        PreviousSession,
        PreviousAsk,
        NextAsk,
        FocusMessage,
        RenameSession,
        PinSession,
        RestSession,
        CloseSession,
        Changes,
        Files,
        Browser,
    ]
};

/// The combo of each action of SHORTCUT_ACTIONS, in its order, until the user changes it.
const DEFAULTS: [&str; 28] = [
    "Mod+k",
    "Mod+p",
    "Mod+Shift+f",
    "Mod+,",
    "Mod+Shift+u",
    "Mod+Alt+t",
    "Mod+f",
    "n",
    "Shift+n",
    "t",
    "Mod+j",
    "Mod+Alt+ArrowDown",
    "Mod+d",
    "Mod+Alt+ArrowLeft",
    "Mod+Alt+ArrowRight",
    "Mod+Alt+ArrowUp",
    "Mod+Shift+j",
    "Mod+Shift+l",
    "Mod+Shift+ArrowUp",
    "Mod+Shift+ArrowDown",
    "Mod+i",
    "F2",
    "Mod+Shift+p",
    "Mod+Shift+y",
    "Mod+Alt+w",
    "Mod+Shift+g",
    "Mod+Shift+e",
    "Mod+Shift+b",
];

pub fn default_shortcuts() -> BTreeMap<String, String> {
    SHORTCUT_ACTIONS.iter().zip(DEFAULTS).map(|(action, combo)| (action.as_str().to_owned(), combo.to_owned())).collect()
}

/// The keys known by name, with how they are shown (Escape is known only to be refused: it belongs to the dialogs and the
/// interrupt).
const NAMED_KEYS: [(&str, &str); 27] = [
    ("Tab", "tab"),
    ("Enter", "enter"),
    ("Space", "space"),
    ("Backspace", "backspace"),
    ("Delete", "delete"),
    ("Home", "home"),
    ("End", "end"),
    ("PageUp", "pgup"),
    ("PageDown", "pgdn"),
    ("Insert", "insert"),
    ("ArrowUp", "↑"),
    ("ArrowDown", "↓"),
    ("ArrowLeft", "←"),
    ("ArrowRight", "→"),
    ("Escape", "esc"),
    ("F1", "F1"),
    ("F2", "F2"),
    ("F3", "F3"),
    ("F4", "F4"),
    ("F5", "F5"),
    ("F6", "F6"),
    ("F7", "F7"),
    ("F8", "F8"),
    ("F9", "F9"),
    ("F10", "F10"),
    ("F11", "F11"),
    ("F12", "F12"),
];

fn named(key: &str) -> Option<&'static str> {
    NAMED_KEYS.iter().find(|(name, _)| *name == key).map(|(_, shown)| *shown)
}

/// What `e.key` says for a modifier held alone, or a key that does not say which (a dead key, an input method).
const NO_KEY: [&str; 13] = ["Meta", "Control", "Alt", "AltGraph", "Shift", "CapsLock", "OS", "Fn", "Hyper", "Super", "Dead", "Process", "Unidentified"];

/// Taken by the page or the system whatever the user wants: Escape (dialogs, the interrupt), Shift+Tab (the focus),
/// Alt+1…9 (a request in the header's projects), copy, paste, cut, select all and undo; Space and Enter alone press the
/// focused button, and the other named keys alone (arrows, Backspace, Home…) scroll the page and move in the menus.
const RESERVED: [&str; 29] = [
    "Shift+Tab",
    "Space",
    "Enter",
    "Backspace",
    "Delete",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Insert",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Alt+1",
    "Alt+2",
    "Alt+3",
    "Alt+4",
    "Alt+5",
    "Alt+6",
    "Alt+7",
    "Alt+8",
    "Alt+9",
    "Mod+c",
    "Mod+v",
    "Mod+x",
    "Mod+a",
    "Mod+z",
    "Escape",
];

/// What a key press says (a KeyboardEvent).
#[derive(Debug, Clone, Copy)]
pub struct KeyPress<'a> {
    pub key: &'a str,
    pub code: &'a str,
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

/// One printable character.
fn is_char(key: &str) -> bool {
    static PRINTABLE: LazyLock<Regex> = LazyLock::new(|| js::regex(&format!(r"^[^\p{{C}}{SPACES}]$")));
    PRINTABLE.is_match(key).unwrap_or(false)
}

/// The key by its place (KeyT, Digit1), whatever the layout or Option say.
fn key_of_code(code: &str) -> Option<String> {
    let only = |rest: &str, fits: fn(&u8) -> bool| match rest.as_bytes() {
        [one] if fits(one) => Some(char::from(one.to_ascii_lowercase()).to_string()),
        _ => None,
    };
    code.strip_prefix("Key").and_then(|rest| only(rest, u8::is_ascii_uppercase)).or_else(|| code.strip_prefix("Digit").and_then(|rest| only(rest, u8::is_ascii_digit)))
}

/// The combo a keydown makes, or None for a modifier pressed alone or a key that does not say which.
pub fn combo_of(press: &KeyPress) -> Option<String> {
    if NO_KEY.contains(&press.key) && !(press.alt && key_of_code(press.code).is_some()) {
        return None;
    }
    let mut shift = press.shift;
    // Option changes what `e.key` says on a Mac (⌥T types †): with Alt, a plain letter or digit is itself (AZERTY), else
    // the key by its place
    let with_alt = press.alt.then(|| match press.key.as_bytes() {
        [one] if one.is_ascii_alphanumeric() => Some(press.key.to_ascii_lowercase()),
        _ => key_of_code(press.code),
    });
    let key = with_alt.flatten().or_else(|| {
        if press.key == " " {
            Some("Space".to_owned())
        } else if named(press.key).is_some() {
            Some(press.key.to_owned())
        } else if is_char(press.key) {
            let key = press.key.to_lowercase();
            // a sign typed with Shift (`.` on a French keyboard, `?`) is the sign itself: Shift is part of it
            if key == key.to_uppercase() {
                shift = false;
            }
            Some(key)
        } else {
            key_of_code(press.code)
        }
    })?;
    let held = |on: bool, prefix: &'static str| if on { prefix } else { "" };
    Some(format!("{}{}{}{key}", held(press.meta || press.ctrl, "Mod+"), held(press.alt, "Alt+"), held(shift, "Shift+")))
}

struct Parts<'a> {
    command: bool,
    alt: bool,
    shift: bool,
    key: &'a str,
}

fn parts_of(combo: &str) -> Parts<'_> {
    let mut key = combo;
    let [command, alt, shift] = ["Mod+", "Alt+", "Shift+"].map(|prefix| match key.strip_prefix(prefix).filter(|rest| !rest.is_empty()) {
        Some(rest) => {
            key = rest;
            true
        }
        None => false,
    });
    Parts { command, alt, shift, key }
}

/// A combo read from a file or the page, as stored, or None when it is not one.
pub fn parse_combo(raw: &str) -> Option<&str> {
    if js::len(raw) > 30 {
        return None;
    }
    let key = parts_of(raw).key;
    (named(key).is_some() || (is_char(key) && key == key.to_lowercase())).then_some(raw)
}

fn is_reserved(combo: &str) -> bool {
    parts_of(combo).key == "Escape" || RESERVED.contains(&combo)
}

/// The user's own combos from the settings file, those that are valid and free to take.
pub fn parse_shortcuts(raw: &Value) -> BTreeMap<String, String> {
    let mut found: BTreeMap<String, String> = SHORTCUT_ACTIONS
        .iter()
        .filter_map(|action| raw.get(action.as_str()).and_then(Value::as_str).and_then(parse_combo).map(|combo| (action.as_str().to_owned(), combo.to_owned())))
        .collect();
    // an override that is reserved or shares its combo with another action goes, the later action first so the earlier
    // keeps it, until none is left
    let mut changed = true;
    while changed {
        changed = false;
        for action in SHORTCUT_ACTIONS.iter().rev() {
            if found.get(action.as_str()).is_some_and(|combo| shortcut_problem(action, combo, &resolve_shortcuts(&found)).is_some()) {
                found.remove(action.as_str());
                changed = true;
            }
        }
    }
    found
}

/// These came after the others: a combo the user had already given elsewhere stays there, and they have none.
const LATECOMERS: [ShortcutAction; 17] = [
    ShortcutAction::NextWaiting,
    ShortcutAction::LastTab,
    ShortcutAction::Dictate,
    ShortcutAction::OpenFile,
    ShortcutAction::SearchFiles,
    ShortcutAction::NextSession,
    ShortcutAction::PreviousSession,
    ShortcutAction::PreviousAsk,
    ShortcutAction::NextAsk,
    ShortcutAction::FocusMessage,
    ShortcutAction::RenameSession,
    ShortcutAction::PinSession,
    ShortcutAction::RestSession,
    ShortcutAction::CloseSession,
    ShortcutAction::Changes,
    ShortcutAction::Files,
    ShortcutAction::Browser,
];

/// Every action's combo: the user's own, the default for the others.
pub fn resolve_shortcuts(overrides: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut all = default_shortcuts();
    for (action, combo) in overrides.iter() {
        all.insert(action.to_owned(), combo.clone());
    }
    for late in LATECOMERS.map(ShortcutAction::as_str) {
        let own = all.get(late);
        if !overrides.contains_key(late) && all.iter().any(|(action, combo)| action != late && Some(combo) == own) {
            all.insert(late.to_owned(), String::new());
        }
    }
    all
}

/// The action a combo does, if any.
pub fn action_of(combo: &str, shortcuts: &BTreeMap<String, String>) -> Option<ShortcutAction> {
    let has = |action: &ShortcutAction, wanted: &str| shortcuts.get(action.as_str()).is_some_and(|own| own == wanted);
    let own = SHORTCUT_ACTIONS.iter().find(|action| has(action, combo)).copied();
    // Mod+Shift+k still opens the search, as long as the search keeps its default
    own.or_else(|| (combo == "Mod+Shift+k" && has(&ShortcutAction::Search, DEFAULTS[0])).then_some(ShortcutAction::Search))
}

/// Why a combo cannot be given to an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// the page keeps it
    Reserved,
    /// another action has it
    Taken(ShortcutAction),
}

pub fn shortcut_problem(action: &ShortcutAction, combo: &str, current: &BTreeMap<String, String>) -> Option<ShortcutProblem> {
    if is_reserved(combo) {
        return Some(ShortcutProblem::Reserved);
    }
    let taken = SHORTCUT_ACTIONS.iter().find(|other| *other != action && current.get(other.as_str()).is_some_and(|own| own == combo));
    taken.map(|other| ShortcutProblem::Taken(*other))
}

/// The user's own combos once `action` gets `combo`: only those that differ from the default are kept.
pub fn with_shortcut(overrides: &BTreeMap<String, String>, action: &ShortcutAction, combo: Option<&str>) -> BTreeMap<String, String> {
    let mut next = overrides.clone();
    match combo.filter(|combo| default_shortcuts().get(action.as_str()).is_none_or(|own| own != combo)) {
        Some(combo) => {
            next.insert(action.as_str().to_owned(), combo.to_owned());
        }
        None => {
            next.remove(action.as_str());
        }
    }
    next
}

/// The keys of a combo as shown, one `<kbd>` each; on a Mac the modifiers come in Apple's order (⌥⇧⌘).
pub fn combo_keys(combo: &str, names: &KeyNames) -> Vec<String> {
    // an action left without a combo
    if combo.is_empty() {
        return vec!["—".to_owned()];
    }
    let parts = parts_of(combo);
    let (command, alt, shift) = ((parts.command, &names.r#mod), (parts.alt, &names.alt), (parts.shift, &names.shift));
    let order = if names.mac { [alt, shift, command] } else { [command, alt, shift] };
    let key = named(parts.key).map_or_else(|| parts.key.to_uppercase(), str::to_owned);
    order.into_iter().filter(|(held, _)| *held).map(|(_, name)| name.clone()).chain([key]).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn dictate_leaves_its_combo_to_the_action_that_had_it() {
        let own = BTreeMap::from([("search".to_owned(), "Mod+d".to_owned())]);
        assert_eq!(resolve_shortcuts(&own)["dictate"], "");
        assert_eq!(resolve_shortcuts(&BTreeMap::new())["dictate"], "Mod+d");
    }

    fn press(key: &str, code: &str, held: &str) -> Option<String> {
        let has = |name| held.split(' ').any(|each| each == name);
        combo_of(&KeyPress { key, code, meta: has("meta"), ctrl: has("ctrl"), alt: has("alt"), shift: has("shift") })
    }

    fn some(combo: &str) -> Option<String> {
        Some(combo.to_owned())
    }

    fn default(action: ShortcutAction) -> Option<String> {
        resolve_shortcuts(&BTreeMap::new()).get(action.as_str()).cloned()
    }

    fn overrides(raw: Value) -> BTreeMap<String, String> {
        serde_json::from_value(raw).expect("shortcuts")
    }

    fn parsed(raw: Value) -> Value {
        serde_json::to_value(parse_shortcuts(&raw)).expect("shortcuts")
    }

    /// fires the default shortcuts as before, on a QWERTY and on a French keyboard
    #[test]
    fn fires_the_default_shortcuts() {
        assert_eq!(press("k", "KeyK", "meta"), default(ShortcutAction::Search));
        assert_eq!(press("k", "KeyK", "ctrl"), default(ShortcutAction::Search), "Control is the modifier off a Mac");
        assert_eq!(press(",", "KeyM", "meta"), default(ShortcutAction::Settings), "the comma of a French keyboard, by what it types");
        assert_eq!(press(".", "Comma", "meta shift"), some("Mod+."), "the dot takes Shift on a French keyboard");
        assert_eq!(press("Tab", "Tab", ""), some("Tab"));
    }

    /// reads the key by its place when Option is held, as Option changes the character on a Mac
    #[test]
    fn reads_the_key_by_its_place_with_option() {
        assert_eq!(press("†", "KeyT", "meta alt"), default(ShortcutAction::Terminal));
        assert_eq!(press("Dead", "KeyN", "alt"), some("Alt+n"));
        assert_eq!(press("¡", "Digit1", "alt"), some("Alt+1"));
        assert_eq!(press("æ", "KeyA", "alt"), some("Alt+a"));
    }

    /// reads the letter typed when Alt is held, as the key is not at the same place on a French keyboard
    #[test]
    fn reads_the_letter_typed_with_alt() {
        assert_eq!(press("a", "KeyQ", "alt"), some("Alt+a"));
    }

    /// keeps Shift with a letter
    #[test]
    fn keeps_shift_with_a_letter() {
        assert_eq!(press("N", "KeyN", "shift"), default(ShortcutAction::QuickSession));
        assert_eq!(press("n", "KeyN", ""), default(ShortcutAction::NewSession));
    }

    /// names the space bar
    #[test]
    fn names_the_space_bar() {
        assert_eq!(press(" ", "Space", "ctrl"), some("Mod+Space"));
    }

    /// makes nothing of a modifier pressed alone or a dead key
    #[test]
    fn makes_nothing_of_a_modifier_alone() {
        for key in ["Meta", "Control", "Alt", "Shift"] {
            let held = match key {
                "Shift" => "shift",
                "Alt" => "alt",
                _ => "",
            };
            assert_eq!(press(key, &format!("{key}Left"), held), None, "{key}");
        }
        assert_eq!(press("Dead", "BracketLeft", ""), None);
    }

    /// reads back every combo a key press makes
    #[test]
    fn reads_back_every_combo() {
        for combo in ["Mod+Alt+Shift+k", "Mod++", "Shift+F5", "Alt+ArrowUp", "g", "Mod+Space"] {
            assert_eq!(parse_combo(combo), Some(combo), "{combo}");
        }
    }

    /// refuses what is not a combo
    #[test]
    fn refuses_what_is_not_a_combo() {
        for junk in ["", "Mod+", "Shift+Mod+k", "Mod+K", "Ctrl+k", "Mod+Shift", "kk", "Mod+toString", "constructor", "Mod+\u{200b}", "Mod+\u{a0}"] {
            assert_eq!(parse_combo(junk), None, "{junk}");
        }
        assert_eq!(parsed(json!({ "search": 7, "settings": null })), json!({}));
    }

    /// keeps the valid combos of known actions only, and none the page keeps for itself
    #[test]
    fn keeps_the_valid_combos_of_known_actions() {
        assert_eq!(parsed(json!({ "search": "Mod+p", "focus": "Mod+K", "hide": "Escape", "settings": "Mod+c", "nope": "Mod+j", "newSession": 3 })), json!({ "search": "Mod+p" }));
        assert_eq!(parsed(json!({ "search": "ArrowUp" })), json!({}));
        assert_eq!(parsed(json!("Mod+p")), json!({}));
        assert_eq!(parsed(json!(["Mod+p"])), json!({}));
    }

    /// drops a combo another action has
    #[test]
    fn drops_a_combo_another_action_has() {
        assert_eq!(parsed(json!({ "search": "n" })), json!({}));
        assert_eq!(parsed(json!({ "search": "Mod+p", "focus": "Mod+p" })), json!({ "search": "Mod+p" }));
        assert_eq!(parsed(json!({ "search": "Mod+p", "settings": "Mod+p" })), json!({ "search": "Mod+p" }), "the earlier action keeps it");
    }

    /// keeps a combo the other action gives up
    #[test]
    fn keeps_a_combo_the_other_gives_up() {
        assert_eq!(parsed(json!({ "search": "n", "newSession": "m" })), json!({ "search": "n", "newSession": "m" }));
    }

    /// refuses the combos the page keeps
    #[test]
    fn refuses_the_combos_the_page_keeps() {
        let current = resolve_shortcuts(&BTreeMap::new());
        for combo in ["Escape", "Mod+Shift+Escape", "Shift+Tab", "Alt+3", "Mod+c", "Mod+v", "Mod+z"] {
            assert_eq!(shortcut_problem(&ShortcutAction::Search, combo, &current), Some(ShortcutProblem::Reserved), "{combo}");
        }
    }

    /// refuses a named key alone that scrolls the page or moves in the menus, not Tab or a function key
    #[test]
    fn refuses_a_named_key_alone() {
        let current = resolve_shortcuts(&BTreeMap::new());
        for key in ["ArrowUp", "ArrowLeft", "Backspace", "Delete", "Home", "End", "PageUp", "PageDown", "Insert"] {
            assert_eq!(shortcut_problem(&ShortcutAction::Search, key, &current), Some(ShortcutProblem::Reserved), "{key}");
        }
        for combo in ["F5", "Mod+ArrowUp", "Shift+Home"] {
            assert_eq!(shortcut_problem(&ShortcutAction::Search, combo, &current), None, "{combo}");
        }
    }

    /// says which action already has the combo
    #[test]
    fn says_which_action_has_the_combo() {
        let current = resolve_shortcuts(&BTreeMap::new());
        assert_eq!(shortcut_problem(&ShortcutAction::Search, "Mod+f", &current), Some(ShortcutProblem::Taken(ShortcutAction::ThreadSearch)));
    }

    /// lets an action take its own combo again, or a free one
    #[test]
    fn lets_an_action_take_its_own_combo() {
        let current = resolve_shortcuts(&BTreeMap::new());
        assert_eq!(shortcut_problem(&ShortcutAction::ThreadSearch, "Mod+f", &current), None);
        assert_eq!(shortcut_problem(&ShortcutAction::Search, "Mod+o", &current), None);
    }

    /// stores only the combos that differ from the default
    #[test]
    fn stores_only_what_differs() {
        let with = |held: Value, combo: Option<&str>| serde_json::to_value(with_shortcut(&overrides(held), &ShortcutAction::Search, combo)).expect("shortcuts");
        assert_eq!(with(json!({ "terminal": "Mod+j" }), Some("Mod+p")), json!({ "terminal": "Mod+j", "search": "Mod+p" }));
        let own = default(ShortcutAction::Search);
        assert_eq!(with(json!({ "search": "Mod+p" }), own.as_deref()), json!({}));
        assert_eq!(with(json!({ "search": "Mod+p" }), None), json!({}));
    }

    /// still opens the search with Shift held, as long as the search keeps its default
    #[test]
    fn still_opens_the_search_with_shift() {
        let resolved = |raw| resolve_shortcuts(&overrides(raw));
        assert_eq!(action_of(&press("K", "KeyK", "meta shift").expect("a combo"), &resolved(json!({}))), Some(ShortcutAction::Search));
        assert_eq!(action_of("Mod+Shift+k", &resolved(json!({ "search": "Mod+p" }))), None, "moved elsewhere, the search leaves it");
        assert_eq!(action_of("Mod+Shift+k", &resolved(json!({ "terminal": "Mod+Shift+k" }))), Some(ShortcutAction::Terminal), "given to another action, it goes there");
    }

    #[test]
    fn shows_the_keys_in_the_order_of_the_computer() {
        let mac = KeyNames { r#mod: "⌘".into(), alt: "⌥".into(), shift: "⇧".into(), mac: true };
        let other = KeyNames { r#mod: "Ctrl".into(), alt: "Alt".into(), shift: "Shift".into(), mac: false };
        assert_eq!(combo_keys("Mod+Alt+Shift+ArrowUp", &mac), ["⌥", "⇧", "⌘", "↑"]);
        assert_eq!(combo_keys("Mod+Alt+Shift+k", &other), ["Ctrl", "Alt", "Shift", "K"]);
        assert_eq!(combo_keys("Mod++", &mac), ["⌘", "+"]);
    }

    /// a combo given to another action before the next session had it stays there
    #[test]
    fn a_combo_given_before_the_next_session_stays_there() {
        assert_eq!(parse_shortcuts(&json!({ "search": "Mod+j" })), overrides(json!({ "search": "Mod+j" })));
        let taken = resolve_shortcuts(&overrides(json!({ "search": "Mod+j" })));
        assert_eq!(action_of("Mod+j", &taken), Some(ShortcutAction::Search));
        assert_eq!(action_of("Mod+j", &resolve_shortcuts(&overrides(json!({})))), Some(ShortcutAction::NextWaiting));
        // the one that lost its default shows as none
        let names = KeyNames { r#mod: "⌘".into(), alt: "⌥".into(), shift: "⇧".into(), mac: true };
        assert_eq!(combo_keys(&taken["nextWaiting"], &names), ["—"]);
    }

    #[test]
    fn has_the_actions_of_main_in_its_order() {
        let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/shortcuts.ts"));
        let listed = source.split("export const SHORTCUT_ACTIONS = [").nth(1).and_then(|rest| rest.split(']').next()).expect("the list");
        let words: Vec<&str> = listed.split(',').map(|word| word.trim().trim_matches('\'')).collect();
        assert_eq!(words, SHORTCUT_ACTIONS.map(ShortcutAction::as_str));
    }
}
