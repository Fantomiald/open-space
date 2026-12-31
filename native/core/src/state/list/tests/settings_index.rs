//! src/state/settings-index.test.ts.

use serde_json::json;

use super::read;
use crate::protocol::DeviceScope;
use crate::state::list::settings_index::SettingsSection::{self, About, Devices, General, Office, Usage};
use crate::state::list::settings_index::*;

/// What `device_scope` (server/src/devices/linked/device_scope.rs) gives a linked phone with every permission but full access: of its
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

/// are every section with full access, as on the computer, and its notifications row is still shown
#[test]
fn a_phone_with_full_access_shows_every_section() {
    let full = full();
    assert_eq!(shown(Some(&full)), shown(None));
    assert_eq!(shown(None), SettingsSection::ALL);
    assert!(row_shown(Some(&full), "pushPhone"));
    assert!(!row_shown(None, "pushPhone"));
}

/// is found by the words of another computer to drive
#[test]
fn the_devices_are_found_by_the_words_of_another_computer() {
    let entries = setting_entries(None, true, false);
    let devices = entries.iter().find(|entry| entry.section == Devices).expect("the devices");
    assert!(["ssh", "server", "vps"].iter().any(|word| devices.words.to_lowercase().contains(word)), "{}", devices.words);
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
    // the lid of a Mac and the terminal of Windows are on their own system only
    assert!(of("lidAwake", &entries).is_some() && of("terminal", &entries).is_none());
    let windows = setting_entries(None, false, true);
    assert!(of("lidAwake", &windows).is_none() && of("appIcon", &windows).is_none() && of("terminal", &windows).is_some());
    // the sections without rows come first
    assert_eq!(entries.iter().take(5).map(|entry| entry.row).collect::<Vec<_>>(), ["devices", "keys", "usage", "shortcuts", "logs"]);
}

/// fits on one line of the page, in both languages
#[test]
fn what_a_setting_says_of_itself_fits_on_one_line() {
    for language in ["fr", "en"] {
        crate::words::follow(Some(language));
        for entry in setting_entries(None, true, true).iter().skip(5) {
            let hint = entry.words.trim_end_matches(&config_label(entry.row).map_or_else(String::new, |label| format!("{label} /config"))).trim();
            assert!(crate::rules::js::len(hint) <= 100, "{language} {}: {hint}", entry.row);
        }
    }
}

/// The app's own rows are found: the window is the app. A linked phone has neither.
#[test]
fn quitting_and_updating_are_found_on_the_computer_alone() {
    let has = |scope: Option<&DeviceScope>, row: &str| setting_entries(scope, true, false).iter().any(|entry| entry.row == row);
    for row in ["confirmQuit", "notch", "notchOpens", "notchSize", "autoUpdate", "appIcon"] {
        assert!(has(None, row) && !has(Some(&everything()), row), "{row}");
    }
}

/// Rows a search leads to, each in its section.
const NEW: [(&str, SettingsSection); 34] = [
    ("sessionLayout", Office),
    ("tabsBySection", Office),
    ("quietTabs", Office),
    ("restoreTabs", Office),
    ("nextAfterAnswer", General),
    ("keepCheckpoints", SettingsSection::Sessions),
    ("resumeWork", SettingsSection::Sessions),
    ("shareMemory", SettingsSection::Memory),
    ("computerApps", SettingsSection::Browser),
    ("gitSuggest", SettingsSection::Git),
    ("gitStyle", SettingsSection::Git),
    ("gitRule", SettingsSection::Git),
    ("gitReview", SettingsSection::Git),
    ("gitPullRule", SettingsSection::Git),
    ("gitMerge", SettingsSection::Git),
    ("sendKey", General),
    ("notifyAsks", General),
    ("notifyDone", General),
    ("notifyErrors", General),
    ("keepAwake", General),
    ("lidAwake", General),
    ("confirmQuit", General),
    ("threadSize", Office),
    ("threadWidth", Office),
    ("gitModel", SettingsSection::Git),
    ("gitDraft", SettingsSection::Git),
    ("branchPrefix", SettingsSection::Worktrees),
    ("worktreesFolder", SettingsSection::Worktrees),
    ("cleanCaches", SettingsSection::Worktrees),
    ("cleanWorktreesDays", SettingsSection::Worktrees),
    ("projectScripts", SettingsSection::Worktrees),
    ("autoUpdate", About),
    ("checkup", About),
    ("tailscaleTrust", Devices),
];

/// The rows of the page's index, in its order.
fn page_rows() -> Vec<String> {
    let index = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/state/settings-index.ts"));
    let from = index.find("export const ROWS").expect("the page's rows");
    let table = &index[from..from + index[from..].find("\n};").expect("their end")];
    let mut rows = vec![];
    for entry in table[table.find("= {").expect("a table") + 3..].split([',', '\n']) {
        if let Some((row, _)) = entry.trim().split_once(": '")
            && row.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            rows.push(row.to_owned());
        }
    }
    rows
}

#[test]
fn the_index_has_every_row_of_the_page() {
    let rows = page_rows();
    assert!(rows.len() > 70, "the page's index was not read whole: {rows:?}");
    let sections = |rows: &[String]| rows.iter().map(|row| section_of(row).unwrap_or_else(|| panic!("no {row}"))).collect::<Vec<_>>();
    sections(&rows);
    // found in the page's own order
    let entries = setting_entries(None, true, true);
    let at = |row: &String| entries.iter().position(|entry| entry.row == row);
    let order: Vec<usize> = rows.iter().filter_map(at).collect();
    assert!(order.is_sorted(), "{order:?}");
}

#[test]
fn the_new_rows_are_found_by_their_words_in_both_languages() {
    for (language, words) in [
        (
            "en",
            [
                "side by side",
                "group tabs",
                "quiet",
                "bring tabs back",
                "in a row",
                "checkpoint",
                "resume interrupted",
                "memory between agents",
                "always allowed",
                "commit message",
                "style of",
                "rule for commits",
                "review before",
                "rule for pull",
                "default merge",
                "send a message",
                "waits for you",
                "is done",
                "failed",
                "keep the computer awake",
                "lid closed",
                "confirm before quitting",
                "text size",
                "thread width",
                "writing model",
                "as a draft",
                "branch prefix",
                "location",
                "caches",
                "finished worktrees",
                "scripts",
                "automatic updates",
                "tools",
                "tailscale",
            ],
        ),
        (
            "fr",
            [
                "côte à côte",
                "onglets par section",
                "onglets calmes",
                "retrouver les onglets",
                "enchaîner",
                "point de retour",
                "travail coupé",
                "mémoire entre les agents",
                "toujours autorisées",
                "message de commit",
                "style des",
                "pour les commits",
                "relire avant",
                "pour les pull",
                "fusion par",
                "envoyer un message",
                "attend",
                "a fini",
                "planté",
                "éveillé",
                "capot",
                "avant de quitter",
                "taille du texte",
                "largeur du fil",
                "modèle de rédaction",
                "brouillon",
                "préfixe",
                "emplacement",
                "caches",
                "worktrees finis",
                "scripts",
                "mises à jour automatiques",
                "outils",
                "tailscale",
            ],
        ),
    ] {
        crate::words::follow(Some(language));
        let entries = setting_entries(None, true, false);
        for ((row, section), typed) in NEW.into_iter().zip(words) {
            let entry = entries.iter().find(|entry| entry.row == row).unwrap_or_else(|| panic!("{row} is not searched"));
            assert_eq!(entry.section, section, "{row}");
            let text = format!("{} {} {}", entry.label, entry.section_label, entry.words);
            assert!(crate::rules::search::matches_all(&text, typed), "{language} {typed}: {text}");
        }
    }
}

#[test]
fn the_apps_of_the_mac_are_on_a_mac_only_and_never_for_a_limited_phone() {
    let has = |scope: Option<&DeviceScope>, mac: bool, windows: bool| setting_entries(scope, mac, windows).iter().any(|entry| entry.row == "computerApps");
    assert!(has(None, true, false));
    assert!(!has(None, false, false) && !has(None, false, true));
    assert!(!has(Some(&everything()), true, false));
}
