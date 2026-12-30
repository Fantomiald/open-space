//! The keyboard shortcuts the user can change (shared/shortcuts.ts). A combo is kept as a canonical string: `Mod+`,
//! `Alt+`, `Shift+`, in this order and each optional, then a key. `Mod` is Command on a Mac, Control elsewhere; the key is
//! one printable character in lower case (`+` included) or a name of NAMED_KEYS.

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;

use super::js::{self, SPACES};
use crate::types::{Record, ShortcutAction};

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

pub fn default_shortcuts() -> Record<String> {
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

/// One printable character.
fn is_char(key: &str) -> bool {
    static PRINTABLE: LazyLock<Regex> = LazyLock::new(|| js::regex(&format!(r"^[^\p{{C}}{SPACES}]$")));
    PRINTABLE.is_match(key).unwrap_or(false)
}

/// The key of a combo, without its modifiers.
fn key_of(combo: &str) -> &str {
    ["Mod+", "Alt+", "Shift+"].iter().fold(combo, |key, prefix| key.strip_prefix(prefix).filter(|rest| !rest.is_empty()).unwrap_or(key))
}

/// A combo read from a file or the page, as stored, or None when it is not one.
pub fn parse_combo(raw: &str) -> Option<&str> {
    if js::len(raw) > 30 {
        return None;
    }
    let key = key_of(raw);
    (named(key).is_some() || (is_char(key) && key == key.to_lowercase())).then_some(raw)
}

fn is_reserved(combo: &str) -> bool {
    key_of(combo) == "Escape" || RESERVED.contains(&combo)
}

/// The user's own combos from the settings file, those that are valid and free to take.
pub fn parse_shortcuts(raw: &Value) -> Record<String> {
    let mut found: Record<String> = SHORTCUT_ACTIONS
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
pub fn resolve_shortcuts(overrides: &Record<String>) -> Record<String> {
    let mut all = default_shortcuts();
    for (action, combo) in overrides.iter() {
        all.insert(action.to_owned(), combo.clone());
    }
    let defaults = default_shortcuts();
    for late in LATECOMERS.iter().map(ShortcutAction::as_str) {
        let taken = defaults.get(late).is_some_and(|wanted| all.iter().any(|(action, combo)| action != late && combo == wanted));
        if overrides.get(late).is_none_or(String::is_empty) && taken {
            all.insert(late.to_owned(), String::new());
        }
    }
    all
}

/// Why a combo cannot be given to an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutProblem {
    /// the page keeps it
    Reserved,
    /// another action has it
    Taken(ShortcutAction),
}

pub fn shortcut_problem(action: &ShortcutAction, combo: &str, current: &Record<String>) -> Option<ShortcutProblem> {
    if is_reserved(combo) {
        return Some(ShortcutProblem::Reserved);
    }
    let taken = SHORTCUT_ACTIONS.iter().find(|other| *other != action && current.get(other.as_str()).is_some_and(|own| own == combo));
    taken.map(|other| ShortcutProblem::Taken(other.clone()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn parsed(raw: Value) -> Value {
        serde_json::to_value(parse_shortcuts(&raw)).expect("shortcuts")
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
        let current = resolve_shortcuts(&Record::default());
        for combo in ["Escape", "Mod+Shift+Escape", "Shift+Tab", "Alt+3", "Mod+c", "Mod+v", "Mod+z"] {
            assert_eq!(shortcut_problem(&ShortcutAction::Search, combo, &current), Some(ShortcutProblem::Reserved), "{combo}");
        }
    }

    /// refuses a named key alone that scrolls the page or moves in the menus, not Tab or a function key
    #[test]
    fn refuses_a_named_key_alone() {
        let current = resolve_shortcuts(&Record::default());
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
        let current = resolve_shortcuts(&Record::default());
        assert_eq!(shortcut_problem(&ShortcutAction::Search, "Mod+f", &current), Some(ShortcutProblem::Taken(ShortcutAction::ThreadSearch)));
    }

    /// lets an action take its own combo again, or a free one
    #[test]
    fn lets_an_action_take_its_own_combo() {
        let current = resolve_shortcuts(&Record::default());
        assert_eq!(shortcut_problem(&ShortcutAction::ThreadSearch, "Mod+f", &current), None);
        assert_eq!(shortcut_problem(&ShortcutAction::Search, "Mod+o", &current), None);
    }

    /// a combo given to another action before the next session had it stays there (shared/shortcuts.test.ts on main)
    #[test]
    fn leaves_a_combo_where_the_user_put_it() {
        let taken = parse_shortcuts(&json!({ "search": "Mod+j" }));
        assert_eq!(taken.get("search").map(String::as_str), Some("Mod+j"));
        assert_eq!(resolve_shortcuts(&taken).get("search").map(String::as_str), Some("Mod+j"));
        assert_eq!(resolve_shortcuts(&taken).get("nextWaiting").map(String::as_str), Some(""));
        assert_eq!(resolve_shortcuts(&Record::default()).get("nextWaiting").map(String::as_str), Some("Mod+j"));
        assert_eq!(resolve_shortcuts(&Record::default()).get("lastTab").map(String::as_str), Some("Mod+Alt+ArrowDown"));
    }
}
