//! src/state/settings-index.test.ts.

use serde_json::json;

use super::read;
use crate::protocol::DeviceScope;
use crate::state::list::settings_index::SettingsSection::{self, About, General, Machines, Office, Usage};
use crate::state::list::settings_index::*;

/// What `deviceScope` (server/device-scope.ts) gives a linked phone with every permission but full access: of its
/// messages, those the settings ask about.
fn everything() -> DeviceScope {
    let preferences = [
        "timeFormat",
        "timestamps",
        "turnDuration",
        "detailedActions",
        "windowStyle",
        "customStyles",
        "customStyleId",
        "styleOverrides",
        "threadFont",
        "terminalThread",
        "listSections",
        "favoriteNotes",
    ];
    read(json!({ "messages": ["costs", "pushSubscribe", "runTrigger", "preferences"], "preferences": preferences }))
}

fn full() -> DeviceScope {
    read(json!({ "messages": [], "preferences": [], "full": true }))
}

fn shown(scope: Option<&DeviceScope>) -> Vec<SettingsSection> {
    sections_shown(scope, &SettingsSection::ALL)
}

/// are General, Appearance (its window style and thread font), Usage and About only, whatever the computer allows it
#[test]
fn a_linked_phone_shows_general_appearance_usage_and_about() {
    assert_eq!(shown(Some(&everything())), [General, Office, Usage, About]);
}

/// are every section with full access, as on the computer but Machines, and its notifications row is still shown
#[test]
fn a_phone_with_full_access_shows_every_section_but_machines() {
    let full = full();
    let mut computer = shown(None);
    computer.retain(|&section| section != Machines);
    assert_eq!(shown(Some(&full)), computer);
    assert!(row_shown(Some(&full), "pushPhone"));
    assert!(!row_shown(None, "pushPhone"));
}

/// is on a browser of this computer, found by the search there, and on no phone: the server takes these messages from none
#[test]
fn the_machines_section_is_on_the_computer_only() {
    let full = full();
    let found = |scope| {
        setting_entries(scope, true, false)
            .iter()
            .any(|entry| entry.section == Machines && ["ssh", "server", "vps", "serveur"].iter().any(|word| entry.words.to_lowercase().contains(word)))
    };
    assert!(shown(None).contains(&Machines));
    assert!(found(None));
    assert!(!shown(Some(&full)).contains(&Machines));
    assert!(!found(Some(&full)));
}

/// is a row of Sessions, shown where the setting may be changed
#[test]
fn the_number_of_live_sessions_is_a_row_of_sessions() {
    assert_eq!(section_of("maxLive"), Some(SettingsSection::Sessions));
    assert!(row_shown(None, "maxLive"));
    assert!(!row_shown(Some(&everything()), "maxLive"));
}

fn kept(text: &str, before: Option<u64>, current: Option<u64>) -> Option<u64> {
    typed_number(text, Bounds { min: 3, max: 40, fallback: 12 }, before, current)
}

/// is the number typed when it is a whole one within bounds
#[test]
fn keeps_the_number_typed_within_bounds() {
    assert_eq!(["3", "20", "40"].map(|text| kept(text, Some(12), Some(12))), [Some(3), Some(20), Some(40)]);
}

/// is the value before the typing for anything else, so the 4 of 41 is taken back
#[test]
fn takes_back_what_is_not_a_number_within_bounds() {
    for text in ["", "2", "41", "3.5", "-5", "1e1", "x", "+5", "99999999999999999999999"] {
        assert_eq!(kept(text, Some(20), Some(4)), Some(20), "{text}");
    }
}

/// stays absent when nothing was set and nothing was kept meanwhile, else goes back to the default
#[test]
fn stays_absent_when_nothing_was_set() {
    assert_eq!(kept("2", None, None), None);
    assert_eq!(kept("41", None, Some(4)), Some(12));
}

#[test]
fn every_row_has_its_words_and_those_of_claude_code_are_found_by_config() {
    let entries = setting_entries(None, true, false);
    assert!(entries.iter().all(|entry| !entry.label.is_empty() && !entry.section_label.is_empty()));
    let of = |row: &str, entries: &[SettingEntry]| entries.iter().find(|entry| entry.row == row).cloned();
    assert!(of("thinking", &entries).unwrap().words.ends_with("Thinking mode /config"));
    // the Mac's Dock and the terminal of Windows are on their own system only
    assert!(of("dockApp", &entries).is_some() && of("terminal", &entries).is_none());
    let windows = setting_entries(None, false, true);
    assert!(of("dockApp", &windows).is_none() && of("terminal", &windows).is_some());
    // the sections without rows come first
    assert_eq!(entries.iter().take(6).map(|entry| entry.row).collect::<Vec<_>>(), ["devices", "machines", "keys", "usage", "shortcuts", "logs"]);
}
