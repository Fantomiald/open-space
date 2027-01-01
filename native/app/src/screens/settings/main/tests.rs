//! The settings in a window of their own, with real clicks and keys, and what they ask of the server.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::t;

use super::Settings;
use crate::{Place, Snowkite};

/// Where the page says which rows there are, and what each one changes.
const INDEX: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/state/settings-index.ts"));

/// Tall enough for a whole section: nothing has to be scrolled to be clicked.
const TALL: (f32, f32) = (1440.0, 3200.0);

fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let shown = app.state.desk.ui().settings_open;
    col().w_full().h_full().children(shown.then(|| Settings::view(app, cx)))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

fn preferences() -> Value {
    // a text: too many for `json!`
    let all = r#"{
        "language": "en", "timeFormat": "auto", "reduceMotion": false, "windowStyle": "classic", "threadFont": "ui", "terminalThread": false, "aquarium": true, "banner": "aquarium", "bannerPlace": "bottom", "appIcon": "dark",
        "notifications": false, "terminalMode": "external", "timestamps": false, "turnDuration": false, "detailedActions": false, "copyOnSelect": false,
        "maxLive": 12, "model": "opus", "effort": "", "permissionMode": "auto", "remoteByDefault": false, "agentNote": "", "absenceRecap": false, "pipelineNews": false,
        "isolate": "busy", "accountsBrowser": "shared", "keptSites": [], "autoPip": false, "agentCursor": false,
        "cacheTimer": true, "cacheTtl": "auto", "cacheLead": 0, "cacheCostLimit": 0.5, "cacheCostStyle": "usd",
        "tagRules": { "rules": [] }, "savedTags": [{ "name": "bug", "hint": "" }], "autoTag": true, "autoTagFallback": "suggest", "autoTagRule": "", "sectionsByTag": false, "tagColors": false,
        "claude": {}, "promptSuggestions": false, "idleCompact": 0,
        "roots": ["/Users/me/code", "/Users/me/work"], "defaultFolder": "/Users/me/code", "journalFolder": "/Users/me/Journal", "automataFolder": "",
        "automataPaused": false, "runPermissionMinutes": 0, "hooksAddress": "", "tailscaleTrust": false,
        "sessionLayout": "tabs", "tabsBySection": false, "quietTabs": 0, "restoreTabs": false, "nextAfterAnswer": false, "keepCheckpoints": false, "resumeWork": false, "shareMemory": false,
        "gitSuggest": false, "gitStyle": "repo", "gitRule": "", "gitReview": false, "gitPullRule": "", "gitMerge": "",
        "sendKey": "enter", "notifyAsks": false, "notifyDone": false, "notifyErrors": false, "keepAwake": false, "lidAwake": false, "confirmQuit": false, "notch": true, "notchOpens": "asks", "notchSize": "medium", "autoUpdate": false,
        "threadSize": "medium", "threadWidth": "full", "gitModel": "haiku", "gitDraft": false, "branchPrefix": "os/", "worktreesFolder": "", "cleanCaches": false, "cleanWorktreesDays": 0,
        "projectScripts": {}, "wallpaper": "dots", "wallpapers": [], "wallpaperVersion": "auto", "panelOpacity": 80
    }"#;
    serde_json::from_str(all).expect("settings")
}

fn hello(more: Value) -> Value {
    let mut hello = json!({
        "t": "hello", "sessions": [], "preferences": preferences(), "roots": ["/Users/me/code"], "onboarded": true,
        "claude": { "found": true, "version": "2.1.0", "path": "/Users/me/.local/bin/claude" },
        "claudeDefaults": { "current": { "alwaysThinkingEnabled": true }, "outputStyles": ["default", "Concise"] },
    });
    for (key, value) in more.as_object().expect("fields") {
        hello[key] = value.clone();
    }
    hello
}

impl Desk {
    fn new(size: (f32, f32), more: Value) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, inbox, None, None), view, size, Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, sent, up };
        desk.hears(&hello(more));
        desk
    }

    fn at(section: SettingsSection) -> Self {
        let mut desk = Self::new(TALL, json!({}));
        desk.open(section, None);
        desk.asked();
        desk
    }

    fn open(&mut self, section: SettingsSection, row: Option<&str>) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(section), row)));
        self.frame();
    }

    fn close(&mut self) {
        self.rt.update(super::close);
        self.frame();
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.frame();
    }

    /// The server is gone.
    fn gone(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.frame();
    }

    fn frame(&mut self) {
        for _ in 0..3 {
            self.rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
            });
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn wait(&mut self, seconds: f64) {
        for _ in 0..(seconds * 10.0).ceil() as usize {
            self.rt.frame(0.1);
            self.rt.update(|app, tx| {
                crate::poll(app, 1.0, tx);
            });
        }
        self.frame();
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    /// Opens a list and picks one.
    fn pick(&mut self, key: &str, id: &str) {
        self.click(&format!("{key}-trigger"));
        self.click(&format!("{key}-option-{id}"));
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.frame();
    }

    fn types(&mut self, key: &str, words: &str) {
        self.click(key);
        self.key(Key::Text(words.to_owned()), Mods::default());
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    fn heard(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn asked(&self) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str(&text).expect("a sent message")).collect()
    }

    /// The settings sent, all of them together.
    fn changes(&mut self) -> Vec<Value> {
        self.wait(0.7);
        self.saved()
    }

    /// The same, without waiting for them. The other screens ask for things of their own, when they want.
    fn saved(&self) -> Vec<Value> {
        self.asked().into_iter().filter(|message| message["t"] == "preferences").map(|message| message["preferences"].clone()).collect()
    }

    fn toasts(&self) -> Vec<String> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect()
    }
}

/// The rows of a table of the page's index, each with what the page writes for it.
fn table(name: &str) -> BTreeMap<String, String> {
    let index = INDEX;
    let from = index.find(&format!("const {name}:")).unwrap_or_else(|| panic!("no {name} in the page's index"));
    let text = &index[from..];
    let text = &text[text.find("= {").expect("a table") + 3..text.find("\n};").expect("its end")];
    let mut found = BTreeMap::new();
    for entry in text.split(',').filter(|entry| !entry.contains("...(")) {
        let entry = entry.lines().filter(|line| !line.trim().starts_with("//")).collect::<Vec<_>>().join(" ");
        if let Some((row, value)) = entry.trim().split_once(':')
            && row.trim().bytes().all(|b| b.is_ascii_alphanumeric())
        {
            found.insert(row.trim().to_owned(), value.trim().to_owned());
        }
    }
    // the rows of each agent Snowkite comes with are made by a loop there
    if text.contains("BUILT_IN_CLIS") {
        for cli in ["codex", "gemini", "kimi", "opencode"] {
            for end in ["Worker", "Model"] {
                found.insert(format!("{cli}{end}"), if name == "ROWS" { "'accounts'".to_owned() } else { format!("{{ set: '{cli}{end}' }}") });
            }
        }
    }
    found
}

/// The rows of the page a window of a computer has no use for, each with its reason.
fn not_here(row: &str) -> Option<&'static str> {
    match row {
        "pushPhone" => Some("only a linked phone shows it"),
        "dockApp" => Some("the page's advice to install the app: the app itself never shows it"),
        "account" => Some("found by the page's search, drawn by none of its sections"),
        "computerApps" | "lidAwake" | "appIcon" if !cfg!(target_os = "macos") => Some("only a Mac has its apps, its lid and its Dock"),
        "tailscaleTrust" => Some("in Devices, drawn by its own screen (settings::links)"),
        "claude" | "checkup" => Some("the programs, drawn by their own screen (settings::programs)"),
        "terminal" if !cfg!(windows) => Some("only Windows has terminals to choose from"),
        _ => None,
    }
}

#[test]
fn every_row_of_the_page_is_shown_where_the_page_shows_it() {
    let rows = table("ROWS");
    assert!(rows.len() > 70, "the page's index was not read whole: {rows:?}");
    let mut desk = Desk::new(TALL, json!({}));
    for (row, section) in rows {
        let section = section.trim_matches('\'');
        if not_here(&row).is_some() {
            continue;
        }
        let at = super::Listed::ALL.into_iter().find(|one| one.key() == section).unwrap_or_else(|| panic!("no section {section}"));
        if section == "accounts" {
            // drawn by the accounts' own screen; a search finds them and leads there
            let entries = snowkite_core::state::list::settings_index::setting_entries(None, false, false);
            let label = entries.iter().find(|entry| entry.row == row).unwrap_or_else(|| panic!("{row} is not searched")).label;
            desk.open(SettingsSection::General, None);
            desk.rt.update(|app, _| app.settings.fields.query.replace_text(label));
            desk.frame();
            assert!(desk.shows(&format!("setting-found-{row}")), "{row} is not found");
            continue;
        }
        if section == "about" && row != "autoUpdate" {
            // the top of the section says it, and a search has its row
            let entries = snowkite_core::state::list::settings_index::setting_entries(None, false, false);
            let label = entries.iter().find(|entry| entry.row == row).unwrap_or_else(|| panic!("{row} is not searched")).label;
            desk.rt.update(|app, _| app.settings.fields.query.replace_text(label));
            desk.frame();
            assert!(desk.shows(&format!("setting-{row}")), "{row} is not found");
            continue;
        }
        desk.open(super::desked(at), Some(&row));
        assert!(desk.shows(&format!("setting-{row}")), "{row} is not shown in {section}");
        assert!(desk.rt.state.settings.lit.as_ref().is_some_and(|(lit, _)| *lit == row), "{row} is not lit");
    }
}

/// What to do on each row, and what it must become. A row left out of here fails the test.
fn do_on(desk: &mut Desk, row: &str) -> Option<Value> {
    let switch = format!("{row}-switch");
    if desk.shows(&switch) && row != "sound" {
        desk.click(&switch);
        return Some(match row {
            "thinking" => json!({ "alwaysThinkingEnabled": false }),
            "autoCompact" => json!({ "autoCompactEnabled": false }),
            "autoContinue" => json!({ "autoContinueAtUsageLimit": false }),
            "autoModeInPlan" => json!({ "useAutoModeDuringPlan": false }),
            "workflows" => json!({ "enableWorkflows": false }),
            "ultracodeKeyword" => json!({ "workflowKeywordTriggerEnabled": false }),
            "artifacts" => json!({ "enableArtifact": false }),
            "cacheTimer" | "autoTag" | "aquarium" => json!(false),
            _ => json!(true),
        });
    }
    let choices = [
        ("timeFormat", "12h", json!("12h")),
        ("terminalMode", "internal", json!("internal")),
        ("notchOpens", "all", json!("all")),
        ("notchSize", "large", json!("large")),
        ("effort", "high", json!("high")),
        ("permissions", "plan", json!("plan")),
        ("accountsBrowser", "chrome", json!("chrome")),
        ("cacheTtl", "1h", json!("1h")),
        ("cacheCostStyle", "times", json!("times")),
        ("autoTagFallback", "none", json!("none")),
        ("windowStyle", "nord", json!("nord")),
        ("wallpaper", "halo", json!("halo")),
        ("wallpaperVersion", "dark", json!("dark")),
        ("sessionLayout", "windows", json!("windows")),
        ("quietTabs", "7", json!(7)),
        ("gitStyle", "short", json!("short")),
        ("gitMerge", "squash", json!("squash")),
        ("sendKey", "mod", json!("mod")),
        ("threadSize", "large", json!("large")),
        ("threadWidth", "narrow", json!("narrow")),
        ("bannerPlace", "top", json!("top")),
        ("gitModel", "opus", json!("opus")),
        ("cleanWorktreesDays", "14", json!(14)),
    ];
    if let Some((_, id, value)) = choices.iter().find(|(id, ..)| *id == row) {
        desk.click(&if row == "windowStyle" { format!("style-{id}") } else { format!("{row}-{id}") });
        return Some(value.clone());
    }
    let lists = [
        ("language", "fr", json!("fr")),
        ("threadFont", "mono", json!("mono")),
        ("model", "sonnet", json!("sonnet")),
        ("isolate", "never", json!("never")),
        ("cacheLead", "5", json!(5)),
        ("cacheCostLimit", "0.25", json!(0.25)),
        ("outputStyle", "Concise", json!({ "outputStyle": "Concise" })),
        ("idleCompact", "60", json!(60)),
        ("workflowSize", "large", json!({ "workflowSizeGuideline": "large" })),
        ("inbound", "hold", json!({ "crossSessionInbound": "hold" })),
        ("defaultFolder", "/Users/me/work", json!("/Users/me/work")),
        ("runPermissionMinutes", "30", json!(30)),
    ];
    if let Some((_, id, value)) = lists.iter().find(|(id, ..)| *id == row) {
        desk.pick(row, id);
        return Some(value.clone());
    }
    let typed = [
        ("agentNote", "Be brief", json!("Be brief")),
        ("autoTagRule", "By project", json!("By project")),
        ("keptSites", "example.com", json!(["example.com"])),
        ("responseLanguage", "french", json!({ "language": "french" })),
        ("hooksAddress", "https://hooks.example.com", json!("https://hooks.example.com")),
        ("journalFolder", "/2027", json!("~/Journal/2027")),
        ("automataFolder", "~/Runs", json!("~/Runs")),
        ("gitRule", "Start with the ticket", json!("Start with the ticket")),
        ("gitPullRule", "Say how to test it", json!("Say how to test it")),
        ("branchPrefix", "me", json!("os/me")),
        ("worktreesFolder", "~/trees", json!("~/trees")),
    ];
    if let Some((_, words, value)) = typed.iter().find(|(id, ..)| *id == row) {
        desk.click(&format!("{row}-field"));
        desk.key(Key::End, Mods::default());
        desk.key(Key::Text((*words).to_owned()), Mods::default());
        return Some(value.clone());
    }
    match row {
        // Windows only: the server says which terminals the computer has
        "terminal" => {
            desk.hears(&json!({ "t": "terminals", "choices": [{ "id": "cmd", "name": "Command Prompt" }, { "id": "powershell", "name": "PowerShell" }] }));
            desk.pick(row, "powershell");
            Some(json!("powershell"))
        }
        "maxLive" => {
            desk.click("maxLive-field");
            desk.key(Key::Up, Mods::default());
            Some(json!(13))
        }
        "panelOpacity" => {
            desk.click("panel-opacity");
            Some(json!(50))
        }
        "roots" => {
            desk.click("folder-/Users/me/work");
            Some(json!(["/Users/me/code"]))
        }
        _ => None,
    }
}

#[test]
fn each_row_sends_the_setting_the_page_sends_and_nothing_else() {
    let sections = table("ROWS");
    let mut tried = 0;
    let mut desk = Desk::at(SettingsSection::General);
    desk.hears(&json!({ "t": "terminalTabs", "available": true, "tabs": [] }));
    for (row, need) in table("ROW_NEEDS") {
        let section = sections[&row].trim_matches('\'').to_owned();
        let Some(set) = need.strip_prefix("{ set: '").and_then(|set| set.strip_suffix("' }")).or((need == "CLAUDE").then_some("claude")) else { continue };
        // drawn by another screen, which changes it; the lid goes on its own, below
        if not_here(&row).is_some() || section == "accounts" || ["tagRules", "savedTags", "projectScripts", "lidAwake"].contains(&row.as_str()) {
            continue;
        }
        let at = super::Listed::ALL.into_iter().find(|one| one.key() == section).expect("a section");
        // each from the same settings: the server says them again
        desk.close();
        desk.hears(
            &json!({ "t": "preferences", "preferences": preferences(), "roots": ["/Users/me/code"], "onboarded": true, "claudeDefaults": hello(json!({}))["claudeDefaults"] }),
        );
        desk.open(super::desked(at), None);
        desk.asked();
        let value = do_on(&mut desk, &row).unwrap_or_else(|| panic!("nothing was done on {row}"));
        assert_eq!(desk.changes(), [json!({ set: value })], "{row}");
        tried += 1;
    }
    // the page's index says of this one that it is for a computer, not what it changes
    desk.open(SettingsSection::General, None);
    do_on(&mut desk, "terminalMode");
    assert_eq!(desk.changes(), [json!({ "terminalMode": "internal" })]);
    for (row, value) in [("notchOpens", json!("all")), ("notchSize", json!("large")), ("notch", json!(false))] {
        desk.open(SettingsSection::General, None);
        do_on(&mut desk, row);
        assert_eq!(desk.changes(), [json!({ row: value })]);
    }
    for (section, row) in [(SettingsSection::General, "confirmQuit"), (SettingsSection::About, "autoUpdate")] {
        desk.open(section, None);
        do_on(&mut desk, row);
        assert_eq!(desk.changes(), [json!({ row: true })]);
    }
    assert!(tried > 67, "only {tried} rows were tried");
}

#[cfg(target_os = "macos")]
#[test]
fn the_icon_of_the_app_is_chosen_by_its_picture() {
    let mut desk = Desk::at(SettingsSection::Office);
    desk.click("app-icon-midnight");
    assert_eq!(desk.changes(), [json!({ "appIcon": "midnight" })]);
    desk.click("app-icon-dark");
    assert_eq!(desk.changes(), [json!({ "appIcon": "dark" })]);
}

#[test]
fn a_scene_is_chosen_by_its_picture_three_to_a_line_and_its_place_goes_with_it() {
    let mut desk = Desk::at(SettingsSection::Office);
    let at = |desk: &Desk, id: &str| desk.rt.presented(&format!("banner-{id}")).unwrap_or_else(|| panic!("no {id}")).0;
    let [aquarium, train, kite] = ["aquarium", "train", "kite"].map(|id| at(&desk, id));
    assert!(aquarium[1] == train[1] && train[1] == kite[1] && aquarium[0] < train[0] && train[0] < kite[0]);
    desk.click("banner-train");
    assert_eq!(desk.changes(), [json!({ "banner": "train" })]);
    desk.click("aquarium-switch");
    assert_eq!(desk.changes(), [json!({ "aquarium": false })]);
    assert!(!desk.shows("banner-kite") && !desk.shows("setting-bannerPlace"));
    desk.click("aquarium-switch");
    assert_eq!(desk.changes(), [json!({ "aquarium": true })]);
    assert!(desk.shows("banner-kite") && desk.shows("setting-bannerPlace"));
}

#[test]
fn a_mod_made_for_the_banner_is_offered_with_the_scenes() {
    let of = |id: &str, more: Value| {
        let mut of = json!({ "id": id, "name": id, "icon": "heart", "url": "http://demo.localhost:1/", "version": 1, "draft": false });
        more.as_object().expect("fields").iter().for_each(|(key, value)| of[key] = value.clone());
        of
    };
    let mods = json!([of("bows", json!({ "banner": true })), of("half", json!({ "banner": true, "draft": true })), of("costs", json!({}))]);
    let mut desk = Desk::new(TALL, json!({ "mods": mods }));
    desk.open(SettingsSection::Office, None);
    desk.asked();
    assert!(desk.shows("banner-mod-bows") && !desk.shows("banner-mod-half") && !desk.shows("banner-mod-costs"));
    assert_eq!(desk.rt.native_views().len(), 1, "its page is its picture");
    desk.rt.update(|app, tx| super::banner_pressed(app, "half", tx));
    desk.frame();
    assert!(desk.changes().is_empty(), "one not made yet is not shown");
    desk.rt.update(|app, tx| super::banner_pressed(app, "bows", tx));
    desk.frame();
    assert_eq!(desk.changes(), [json!({ "bannerMod": "bows" })]);
    desk.click("banner-train");
    assert_eq!(desk.changes(), [json!({ "banner": "train", "bannerMod": "" })]);
}

#[test]
fn a_banner_is_asked_for_followed_then_shown_from_the_settings() {
    let of_mods = |desk: &Desk| -> Vec<Value> { desk.asked().into_iter().filter(|message| message["t"].as_str().is_some_and(|kind| kind.ends_with("Mod"))).collect() };
    let mut desk = Desk::at(SettingsSection::Office);
    desk.click("banner-new");
    assert!(desk.shows("studio-dialog") && desk.shows("studio-request"));
    desk.click("studio-request-idea");
    desk.click("studio-request-send");
    let idea = snowkite_core::words::t().settings.banner_studio.ideas[0];
    assert_eq!(of_mods(&desk), [json!({ "t": "createMod", "text": idea, "background": true, "banner": true })]);
    desk.hears(&json!({ "t": "modCreated", "id": "sea", "sessionId": "s" }));
    let sea = |draft: bool| {
        let at = super::studio::clock();
        let mut of = json!({ "id": "sea", "name": "Sea", "icon": "image", "url": "http://sea.localhost:1/", "version": 1, "folder": "/mods/sea", "banner": true, "draft": draft });
        if draft {
            of["making"] = json!({ "request": idea, "at": at, "written": false });
        }
        json!({ "t": "mods", "mods": [of] })
    };
    desk.hears(&sea(true));
    assert!(desk.shows("studio-stop") && desk.shows("studio-background"));
    desk.click("studio-background");
    assert!(!desk.shows("studio-dialog") && desk.shows("banner-making-sea"));
    desk.click("banner-making-sea");
    desk.hears(&sea(false));
    assert!(desk.shows("studio-change") && !desk.shows("banner-making-sea"));
    assert_eq!(desk.rt.native_views().len(), 1, "the banner is drawn over the dialog, not under it");
    desk.click("studio-show");
    assert!(!desk.shows("studio-dialog"));
    assert_eq!(desk.changes(), [json!({ "bannerMod": "sea" })]);
    desk.click("banner-edit-sea");
    desk.click("studio-remove");
    assert!(of_mods(&desk).is_empty(), "asked once more first");
    desk.click("sure-yes");
    assert_eq!(of_mods(&desk), [json!({ "t": "deleteMod", "id": "sea" })]);
}

#[test]
fn a_theme_of_vs_code_becomes_a_style_of_ones_own_and_another_file_is_refused() {
    let folder = std::env::temp_dir().join(format!("snowkite-theme-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let written = |name: &str, text: &str| {
        let path = folder.join(name);
        std::fs::write(&path, text).expect("written");
        path
    };
    let mut desk = Desk::at(SettingsSection::Office);
    assert!(desk.shows("style-import"));
    let wrong = written("package.json", r#"{"name":"x"}"#);
    desk.rt.update(|app, tx| super::style::bring(app, &wrong, tx));
    desk.frame();
    assert!(desk.shows("style-trouble"));
    let ink = written("Ink-color-theme.json", r##"{"colors":{"editor.background":"#1b1d2a","editor.foreground":"#d8dcec",}}"##);
    desk.rt.update(|app, tx| super::style::bring(app, &ink, tx));
    desk.frame();
    assert!(!desk.shows("style-trouble"));
    let changes = desk.changes();
    assert_eq!((&changes[0]["windowStyle"], &changes[0]["customStyles"][0]["name"]), (&json!("custom"), &json!("Ink")));
    assert_eq!(changes[0]["customStyles"][0]["colors"]["surface"], json!("#1b1d2a"));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_change_is_saved_a_moment_after_the_last_one() {
    let mut desk = Desk::at(SettingsSection::Office);
    desk.click("timestamps-switch");
    desk.click("turnDuration-switch");
    assert_eq!(desk.saved(), Vec::<Value>::new(), "not at each click");
    assert!(desk.heard().contains(t().common.save.pending));
    assert_eq!(desk.changes(), [json!({ "timestamps": true, "turnDuration": true })]);
    assert!(desk.heard().contains(t().common.save.saved));
}

#[test]
fn closing_the_settings_saves_what_was_waiting() {
    let mut desk = Desk::at(SettingsSection::Office);
    desk.click("timestamps-switch");
    desk.close();
    assert_eq!(desk.saved(), [json!({ "timestamps": true })]);
    assert!(desk.rt.state.settings.draft.as_ref().is_none_or(super::Draft::is_saved));
}

#[test]
fn a_wrong_value_is_kept_with_its_reason_until_it_is_right() {
    let mut desk = Desk::at(SettingsSection::Connections);
    desk.types("hooksAddress-field", "hooks");
    assert_eq!(desk.changes(), Vec::<Value>::new());
    let why = t().settings.dialog.hooks_address_invalid;
    assert!(desk.heard().contains(why), "the reason is not said");
    // closed on it: said again, and still there
    desk.close();
    assert_eq!(desk.toasts(), [why]);
    // the toast stays on screen for a while with the same words: only the field's own are looked for below
    desk.rt.update(|app, tx| {
        let id = app.state.desk.ui().toasts[0].id;
        app.act(tx, |desk| desk.dismiss_toast(id));
    });
    desk.open(SettingsSection::Connections, None);
    assert!(desk.heard().contains(why), "the field no longer says why");
    assert_eq!(desk.rt.state.settings.fields.hooks_address.text, "hooks");
    for _ in 0.."hooks".len() {
        desk.click("hooksAddress-field");
        desk.key(Key::End, Mods::default());
        desk.key(Key::Backspace, Mods::default());
    }
    assert_eq!(desk.changes(), Vec::<Value>::new(), "back to what it was: nothing to send");
    assert!(!desk.heard().contains(why));
}

/// The server keeps its own value, and says so with a notice of its own.
#[test]
fn a_value_the_server_refused_comes_back() {
    let mut desk = Desk::at(SettingsSection::Office);
    desk.click("timestamps-switch");
    assert_eq!(desk.changes(), [json!({ "timestamps": true })]);
    desk.hears(&json!({ "t": "toast", "kind": "error", "text": "Not that one" }));
    desk.hears(&json!({ "t": "preferences", "preferences": preferences(), "roots": ["/Users/me/code"], "onboarded": true, "claudeDefaults": {} }));
    assert_eq!(super::draft(&desk.rt.state).and_then(|now| now.timestamps), Some(false));
    assert_eq!(desk.toasts(), ["Not that one"]);
    assert_eq!(desk.changes(), Vec::<Value>::new());
}

#[test]
fn without_the_server_a_change_waits_and_leaves_once_it_is_back() {
    let mut desk = Desk::at(SettingsSection::Office);
    desk.gone();
    desk.click("timestamps-switch");
    assert_eq!(desk.changes(), Vec::<Value>::new());
    assert!(desk.heard().contains(t().settings.no_server));
    desk.close();
    assert_eq!(desk.toasts(), [t().settings.no_server], "said once");
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello(json!({})));
    assert_eq!(desk.changes(), [json!({ "timestamps": true })]);
    assert!(desk.rt.state.settings.draft.is_none());
}

#[test]
fn a_setting_changed_elsewhere_is_shown_and_not_sent_back() {
    let mut desk = Desk::at(SettingsSection::Sessions);
    let mut told = preferences();
    told["maxLive"] = json!(5);
    told["agentNote"] = json!("From another window");
    desk.hears(&json!({ "t": "preferences", "preferences": told, "roots": ["/Users/me/code"], "onboarded": true, "claudeDefaults": {} }));
    assert_eq!(desk.rt.state.settings.fields.agent_note.text, "From another window");
    assert_eq!(super::draft(&desk.rt.state).and_then(|now| now.max_live), Some(5));
    assert_eq!(desk.changes(), Vec::<Value>::new());
}

#[test]
fn what_the_environment_fixes_is_shown_fixed() {
    let mut desk = Desk::new(TALL, json!({ "rootsLocked": true, "roots": ["/srv/projects"] }));
    desk.hears(&json!({ "t": "places", "live": 4, "max": 6, "shared": 4, "locked": true, "memory": 8_589_934_592_u64, "waiting": [{ "title": "Later", "since": 1 }] }));
    desk.open(SettingsSection::Folders, None);
    let said = desk.heard();
    assert!(said.contains("OFFICE_ROOTS") && said.contains("/srv/projects"), "the folders are not said to be fixed");
    for never in ["folder-other", "folder-browse", "folder-add", "folders"] {
        assert!(!desk.shows(never), "{never}");
    }
    desk.open(SettingsSection::Sessions, None);
    let words = &t().settings.prefs.rows.max_live;
    let said = desk.heard();
    assert!(said.contains(words.locked) && said.contains(&(words.waiting)("Later")), "the number is not said to be fixed");
    assert!(!desk.shows("maxLive-heavy"), "six fit in half of eight gigabytes");
    desk.click("maxLive-field");
    desk.key(Key::Up, Mods::default());
    assert_eq!(desk.changes(), Vec::<Value>::new());
}

#[test]
fn too_many_sessions_for_the_memory_are_warned_of() {
    let mut desk = Desk::at(SettingsSection::Sessions);
    desk.hears(&json!({ "t": "places", "live": 0, "max": 12, "shared": 10, "locked": false, "memory": 8_589_934_592_u64, "waiting": [] }));
    assert!(desk.shows("maxLive-heavy"));
}

#[test]
fn a_search_shows_its_rows_and_says_when_there_are_none() {
    let mut desk = Desk::at(SettingsSection::About);
    desk.key(Key::Command('f'), Mods { cmd: true, ..Mods::default() });
    for letter in "agent".chars() {
        desk.key(Key::Text(letter.to_string()), Mods::default());
    }
    assert!(desk.shows("setting-agentNote") && desk.shows("setting-agentCursor"));
    assert!(!desk.shows("setting-timestamps") && !desk.shows("setting-version"));
    // it works from there
    desk.click("agentCursor-switch");
    assert_eq!(desk.changes(), [json!({ "agentCursor": true })]);
    // a section without rows is found by its name, and opened
    desk.rt.update(|app, _| app.settings.fields.query.replace_text(t().settings.prefs.sections.logs));
    desk.frame();
    desk.click("settings-open-logs");
    assert_eq!(desk.rt.state.state.desk.ui().settings_section, SettingsSection::Logs);
    assert_eq!(desk.rt.state.settings.fields.query.text, "");
    desk.rt.update(|app, _| app.settings.fields.query.replace_text("zzz"));
    desk.frame();
    assert!(desk.shows("settings-none"));
}

#[test]
fn escape_leaves_a_field_then_the_settings() {
    let mut desk = Desk::at(SettingsSection::Sessions);
    let escape = |desk: &mut Desk| desk.key(Key::Escape, Mods::default());
    desk.types("agentNote-field", "a");
    escape(&mut desk);
    assert!(desk.rt.state.state.desk.ui().settings_open, "the field first");
    desk.click("settings-search");
    desk.key(Key::Text("a".into()), Mods::default());
    escape(&mut desk);
    assert!(desk.rt.state.state.desk.ui().settings_open && desk.rt.state.settings.fields.query.text.is_empty(), "then the search");
    escape(&mut desk);
    assert!(!desk.rt.state.state.desk.ui().settings_open);
}

#[test]
fn opened_on_a_row_it_is_in_sight_and_lit_for_a_moment() {
    let mut desk = Desk::new((1440.0, 700.0), json!({}));
    desk.open(SettingsSection::Claude, Some("cacheCostStyle"));
    let [_, y, _, h] = desk.rt.presented("setting-cacheCostStyle").expect("the row").0;
    assert!(y > 0.0 && y + h < 700.0, "the row is at {y}");
    assert!(desk.rt.state.settings.lit.is_some());
    desk.wait(1.0);
    assert!(desk.rt.state.settings.lit.is_none());
    // another section starts at its top
    desk.click("settings-to-sessions");
    let [_, y, ..] = desk.rt.presented("setting-model").expect("the first row").0;
    assert!((0.0..400.0).contains(&y), "the first row is at {y}");
}

#[test]
fn the_styles_are_listed_by_shade_and_their_colours_open_on_demand() {
    let mut desk = Desk::new((1440.0, 1800.0), json!({}));
    desk.open(SettingsSection::Office, None);
    assert!(desk.shows("style-nord") && !desk.shows("style-latte") && !desk.shows("color-bg"));
    desk.click("style-shades-light");
    assert!(!desk.shows("style-nord") && desk.shows("style-latte"));
    desk.click("style-colors");
    assert!(desk.shows("color-bg") && desk.shows("style-duplicate"));
    desk.click("style-colors");
    assert!(!desk.shows("color-bg"));
}

#[test]
fn a_choice_leaves_the_page_where_it_was_scrolled() {
    let mut desk = Desk::new((1440.0, 900.0), json!({}));
    desk.open(SettingsSection::Office, None);
    let top = |desk: &Desk| desk.rt.presented("styles").expect("the styles").0[1];
    let start = top(&desk);
    let mut moved = vec![];
    let mut tried = |desk: &mut Desk, what: &str, act: &dyn Fn(&mut Desk)| {
        desk.rt.update(|_, tx| tx.scroll_to_instant(super::frame::SCROLLER, 0.0, 180.0));
        desk.frame();
        let before = top(desk);
        assert!(before < start - 100.0, "{what}: not scrolled");
        act(desk);
        desk.wait(0.8);
        if (top(desk) - before).abs() > 1.0 {
            moved.push(format!("{what}: {before} to {}", top(desk)));
        }
    };
    let opacity = |of: u64| {
        move |desk: &mut Desk| {
            desk.rt.update(|app, tx| super::style::restyle(app, tx, |now| now.panel_opacity = Some(of)));
            desk.frame();
        }
    };
    tried(&mut desk, "a dark style", &|desk| desk.click("style-nord"));
    tried(&mut desk, "a light style", &|desk| {
        desk.click("style-shades-light");
        desk.click("style-latte");
    });
    tried(&mut desk, "a wallpaper", &|desk| desk.click("wallpaper-halo"));
    tried(&mut desk, "another style", &|desk| {
        desk.click("style-shades-dark");
        desk.click("style-dracula");
    });
    tried(&mut desk, "less opaque", &opacity(80));
    tried(&mut desk, "less still", &opacity(40));
    tried(&mut desk, "opaque", &opacity(100));
    tried(&mut desk, "see-through again", &opacity(60));
    tried(&mut desk, "the picture is there", &|desk| {
        desk.rt.update(|app, _| app.look.wear_a_test_wallpaper());
        desk.frame();
        assert!(desk.shows("wallpaper"));
    });
    tried(&mut desk, "no wallpaper", &|desk| desk.click("wallpaper-none"));
    assert!(moved.is_empty(), "{moved:#?}");
}

#[test]
fn a_tab_under_the_title_leads_to_its_group() {
    let mut desk = Desk::new((1440.0, 700.0), json!({}));
    desk.open(SettingsSection::Claude, None);
    desk.click("contents-workflows");
    assert_eq!(desk.rt.state.settings.group, Some("workflows"), "the tab pressed is the one shown");
    assert!(desk.shows("contents-workflows"), "the tabs stay over what scrolls");
    let [_, y, ..] = desk.rt.presented("group-workflows").expect("the group").0;
    assert!((0.0..200.0).contains(&y), "the group is at {y}");
    // another section starts at its top
    desk.click("settings-to-git");
    assert_eq!(desk.rt.state.settings.group, None);
    let [_, y, ..] = desk.rt.presented("group-commits").expect("the first group").0;
    assert!(y > 100.0, "the first group is at {y}");
}

#[test]
fn a_narrow_window_shows_the_menu_then_the_section() {
    let mut desk = Desk::new((420.0, 800.0), json!({}));
    desk.open(SettingsSection::General, None);
    assert!(desk.shows("settings-to-claude") && !desk.shows("setting-language"));
    desk.click("settings-to-claude");
    assert!(desk.shows("setting-thinking") && !desk.shows("settings-to-claude"));
    desk.click("settings-back");
    assert!(desk.shows("settings-to-claude"));
    desk.key(Key::Escape, Mods::default());
    assert!(!desk.rt.state.state.desk.ui().settings_open);
}

#[test]
fn claude_codes_own_value_is_not_written_and_can_be_gone_back_to() {
    let mut desk = Desk::at(SettingsSection::Claude);
    assert!(!desk.shows("thinking-inherit"));
    desk.click("thinking-switch");
    assert_eq!(desk.changes(), [json!({ "claude": { "alwaysThinkingEnabled": false } })]);
    desk.click("thinking-inherit");
    assert_eq!(desk.changes(), [json!({ "claude": {} })]);
}

#[test]
fn a_first_picture_makes_the_panels_see_through() {
    let mut desk = Desk::at(SettingsSection::Office);
    let mut told = preferences();
    (told["wallpaper"], told["panelOpacity"]) = (json!(""), json!(100));
    desk.hears(&json!({ "t": "preferences", "preferences": told, "roots": ["/Users/me/code"], "onboarded": true }));
    assert!(!desk.shows("setting-wallpaperVersion"));
    desk.click("wallpaper-haze");
    assert_eq!(desk.changes(), [json!({ "wallpaper": "haze", "panelOpacity": 60 })]);
    assert!(desk.shows("setting-wallpaperVersion"));
    let look = desk.rt.state.look.choice();
    assert_eq!((look.wallpaper.id.as_str(), look.wallpaper.opacity), ("haze", 0.6));
    desk.click("wallpaper-none");
    assert_eq!(desk.changes(), [json!({ "wallpaper": "" })]);
    assert!(!desk.shows("setting-wallpaperVersion"));
}

#[test]
fn a_picture_of_the_users_has_one_version_and_is_taken_away() {
    let own = "0123456789abcdef.png";
    let mut desk = Desk::at(SettingsSection::Office);
    let mut told = preferences();
    told["wallpaper"] = json!(own);
    told["wallpapers"] = json!([{ "id": own, "name": "Sea" }]);
    desk.hears(&json!({ "t": "preferences", "preferences": told, "roots": ["/Users/me/code"], "onboarded": true }));
    assert!(!desk.shows("setting-wallpaperVersion"));
    desk.click(&format!("wallpaper-remove-{own}"));
    assert_eq!(desk.changes(), Vec::<Value>::new(), "asked once more first");
    desk.click("sure-yes");
    assert_eq!(desk.changes(), [json!({ "wallpaper": "", "wallpapers": [] })]);
}

#[test]
fn a_style_is_shown_at_once_and_its_colours_changed() {
    let mut desk = Desk::at(SettingsSection::Office);
    desk.click("style-nord");
    assert_eq!(desk.rt.state.look.choice().name, "nord");
    assert_eq!(desk.changes(), [json!({ "windowStyle": "nord" })]);
    // one of the user's own, from the colours shown
    desk.click("style-new");
    let sent = desk.changes();
    let own = &sent[0]["customStyles"][0];
    assert_eq!((sent.len(), &sent[0]["windowStyle"], &own["colors"]["bg"]), (1, &json!("custom"), &json!("#20242c")));
    assert_eq!(sent[0]["customStyleId"], own["id"]);
    desk.click("color-accent");
    assert!(desk.shows("color-accent-picker-content"));
    let [x, y, w, _] = desk.rt.presented("square").expect("the colours").0;
    desk.rt.pointer_down(x + w - 1.0, y + 1.0);
    desk.rt.pointer_up(x + w - 1.0, y + 1.0);
    desk.frame();
    let sent = desk.changes();
    let accent = sent[0]["customStyles"][0]["colors"]["accent"].as_str().expect("a colour").to_owned();
    assert_ne!(accent, "#88c0d0");
    desk.key(Key::Escape, Mods::default());
    assert!(!desk.shows("color-accent-picker-content") && desk.rt.state.state.desk.ui().settings_open, "Escape closes the colour alone");
    desk.click("style-remove");
    assert_eq!(desk.changes(), Vec::<Value>::new(), "asked once more first");
    desk.click("sure-yes");
    let sent = desk.changes();
    assert_eq!((&sent[0]["customStyles"], &sent[0]["windowStyle"]), (&json!([]), &json!("classic")));
}

#[test]
fn the_logs_are_asked_while_they_are_shown() {
    let kinds = |desk: &Desk| {
        let kinds = desk.asked().into_iter().map(|message| message["t"].as_str().unwrap_or_default().to_owned());
        kinds.filter(|kind| kind.ends_with("Logs")).collect::<Vec<_>>()
    };
    let mut desk = Desk::at(SettingsSection::General);
    desk.click("settings-to-logs");
    assert_eq!(kinds(&desk), ["getLogs"]);
    desk.hears(&json!({ "t": "logs", "entries": [{ "at": 1_797_984_000_000_u64, "level": "error", "source": "server", "text": "It broke" }] }));
    assert!(desk.heard().contains("It broke") && desk.shows("logs-copy"));
    desk.click("logs-clear");
    assert_eq!(kinds(&desk), Vec::<String>::new(), "asked once more first");
    desk.click("sure-yes");
    assert_eq!(kinds(&desk), ["clearLogs"]);
    assert!(!desk.heard().contains("It broke"));
    // another connection knows nothing of it
    desk.gone();
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello(json!({})));
    assert_eq!(kinds(&desk), ["getLogs"]);
    desk.click("settings-to-general");
    assert_eq!(kinds(&desk), ["stopLogs"]);
}

#[test]
fn the_notes_the_agents_share_are_read_corrected_and_deleted() {
    let asked = |desk: &Desk| {
        let all = desk.asked().into_iter();
        all.filter(|message| message["t"].as_str().is_some_and(|kind| kind.to_lowercase().contains("memory"))).collect::<Vec<_>>()
    };
    let project = "/Users/me/work/app";
    let mut desk = Desk::at(SettingsSection::General);
    desk.click("settings-to-memory");
    assert_eq!(asked(&desk), [json!({ "t": "memory" })]);
    let note = |name: &str, title: &str, agent: &str| json!({ "name": name, "title": title, "description": "By its PID", "agent": agent, "at": 1_797_984_000_000_u64 });
    let list = json!({ "t": "memory", "projects": [project, "/Users/me/work/site"], "project": project, "notes": [note("stop.md", "Stop a program", "codex"), note("tone.md", "Tone", "claude")] });
    desk.hears(&list);
    assert!(desk.heard().contains("Stop a program") && desk.heard().contains("Tone"));

    desk.types("memory-search", "ton");
    assert!(!desk.shows("memory-stop.md") && desk.shows("memory-tone.md"));
    desk.rt.update(|app, _| app.settings.memory.clear_search());
    desk.frame();
    desk.click("memory-stop.md");
    assert_eq!(asked(&desk), [json!({ "t": "memoryNote", "project": project, "name": "stop.md" })]);
    desk.hears(&json!({ "t": "memoryNote", "project": project, "name": "stop.md", "text": "Never pkill." }));
    assert!(desk.heard().contains("Never pkill."));

    desk.click("memory-edit");
    desk.types("memory-text", " Nor kill.");
    desk.click("memory-save");
    assert_eq!(asked(&desk), [json!({ "t": "saveMemoryNote", "project": project, "name": "stop.md", "text": "Never pkill. Nor kill." })]);
    desk.click("memory-remove");
    assert_eq!(asked(&desk), Vec::<Value>::new(), "asked once more first");
    desk.click("sure-yes");
    assert_eq!(asked(&desk), [json!({ "t": "deleteMemoryNote", "project": project, "name": "stop.md" })]);

    // another connection is asked again
    desk.gone();
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello(json!({})));
    assert_eq!(asked(&desk), [json!({ "t": "memory" })]);
    desk.hears(&json!({ "t": "memory", "projects": [], "project": null, "notes": [] }));
    assert!(desk.heard().contains(t().settings.memory.empty_title));
}

#[test]
fn a_folder_typed_in_full_is_added_once() {
    let mut desk = Desk::at(SettingsSection::Folders);
    desk.hears(&json!({ "t": "rootSuggestions", "suggestions": [{ "path": "/Users/me/code", "projects": 3 }, { "path": "/Users/me/docs", "projects": -1 }] }));
    desk.types("folder-other", "/srv/one/");
    desk.key(Key::Enter, Mods::default());
    assert_eq!(desk.changes(), [json!({ "roots": ["/Users/me/code", "/Users/me/work", "/srv/one"] })]);
    // without a folder nothing is saved, and it says so
    for folder in ["/Users/me/code", "/Users/me/work", "/srv/one"] {
        desk.click(&format!("folder-{folder}"));
    }
    assert_eq!(desk.changes(), Vec::<Value>::new());
    assert!(desk.heard().contains(t().settings.dialog.no_folder));
}

#[test]
fn the_sound_is_this_windows_own() {
    let mut desk = Desk::at(SettingsSection::General);
    let muted = desk.rt.state.state.desk.ui().muted;
    desk.click("sound-switch");
    assert_ne!(desk.rt.state.state.desk.ui().muted, muted);
    assert_eq!(desk.changes(), Vec::<Value>::new());
}

#[test]
fn a_linked_device_has_its_own_rows_only() {
    let device = json!({ "id": "phone", "name": "Phone", "scope": { "messages": ["preferences"], "preferences": ["language", "windowStyle"], "full": false } });
    let mut desk = Desk::new(TALL, json!({ "device": device }));
    desk.open(SettingsSection::Keys, None);
    assert_eq!(desk.rt.state.state.desk.ui().settings_section, SettingsSection::General, "a section it has not gives way to the first");
    assert!(desk.shows("setting-language") && !desk.shows("setting-timeFormat") && !desk.shows("settings-to-keys"));
}

/// The preferences with some changed, as a window that starts again is told them.
fn restarted(section: SettingsSection, changed: &Value) -> Desk {
    let mut all = preferences();
    for (key, value) in changed.as_object().expect("settings") {
        all[key] = value.clone();
    }
    let mut desk = Desk::new(TALL, json!({ "preferences": all }));
    desk.open(section, None);
    desk
}

/// The node of the accessibility tree that has this name and role.
fn node<'a>(tree: &'a Value, role: &str, name: &str) -> Option<&'a Value> {
    if tree["role"] == role && tree["name"] == name { Some(tree) } else { tree["children"].as_array()?.iter().find_map(|child| node(child, role, name)) }
}

#[test]
fn the_new_rows_show_their_setting_after_a_restart() {
    snowkite_core::words::follow(Some("en"));
    let rows = &t().settings.prefs.rows;
    let on = |desk: &Desk, role: &str, name: &str| {
        let tree: Value = serde_json::from_str(&desk.heard()).expect("a tree");
        let node = node(&tree, role, name).unwrap_or_else(|| panic!("no {role} named {name}"));
        node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "checked" || state == "selected"))
    };
    let desk = restarted(
        SettingsSection::Git,
        &json!({ "gitSuggest": true, "gitStyle": "short", "gitRule": "A rule", "gitReview": true, "gitPullRule": "Another", "gitMerge": "rebase" }),
    );
    assert!(on(&desk, "switch", rows.git_suggest.title) && on(&desk, "switch", rows.git_review.title));
    assert!(on(&desk, "radio-button", rows.git_style.options.short) && on(&desk, "radio-button", t().git.pr.methods.rebase));
    assert!(desk.heard().contains(rows.git_style.hints.short), "the hint is the style's own");
    let fields = &desk.rt.state.settings.fields;
    assert_eq!((fields.git_rule.text.as_str(), fields.git_pull_rule.text.as_str()), ("A rule", "Another"));
    let desk = restarted(SettingsSection::Office, &json!({ "tabsBySection": true, "quietTabs": 1, "restoreTabs": true }));
    assert!(on(&desk, "radio-button", rows.session_layout.options.tabs) && on(&desk, "radio-button", &(rows.quiet_tabs.after)(1.0)));
    assert!(on(&desk, "switch", rows.tabs_by_section.title) && on(&desk, "switch", rows.restore_tabs.title));
    let desk = restarted(SettingsSection::General, &json!({ "nextAfterAnswer": true }));
    assert!(on(&desk, "switch", rows.next_after_answer.title));
    let desk = restarted(SettingsSection::Sessions, &json!({ "keepCheckpoints": null, "resumeWork": null }));
    assert!(on(&desk, "switch", rows.keep_checkpoints.title), "kept unless told not to");
    assert!(on(&desk, "switch", rows.resume_work.title), "resumed unless told not to");
}

#[test]
fn the_rows_of_the_tabs_show_only_with_tabs() {
    let mut desk = restarted(SettingsSection::Office, &json!({ "sessionLayout": "windows" }));
    let tabs = ["setting-tabsBySection", "setting-quietTabs", "setting-restoreTabs"];
    assert!(tabs.iter().all(|row| !desk.shows(row)));
    desk.click("sessionLayout-tabs");
    assert!(tabs.iter().all(|row| desk.shows(row)), "at once");
    assert_eq!(desk.changes(), [json!({ "sessionLayout": "tabs" })]);
    desk.click("sessionLayout-windows");
    assert!(tabs.iter().all(|row| !desk.shows(row)));
}

#[test]
fn a_rule_being_typed_is_not_moved_by_the_server() {
    let mut desk = Desk::at(SettingsSection::Git);
    for (field, key) in [("gitRule-field", "gitRule"), ("gitPullRule-field", "gitPullRule")] {
        desk.types(field, "Ticket first ");
        assert_eq!(desk.changes(), [json!({ key: "Ticket first " })]);
        let mut told = preferences();
        told[key] = json!("Ticket first");
        desk.hears(&json!({ "t": "preferences", "preferences": told, "roots": ["/Users/me/code"], "onboarded": true, "claudeDefaults": {} }));
        assert!(desk.heard().contains("Ticket first "), "the space is still there to go on after");
        desk.key(Key::Escape, Mods::default());
    }
    // no longer than the server keeps
    desk.types("gitRule-field", &"a".repeat(400));
    assert_eq!(desk.changes()[0]["gitRule"].as_str().map(str::len), Some(300));
}

/// The keys of the page's own table, group by group: `NAV` or `LAYOUT` of its dialog.
fn listed_by_the_page(name: &str) -> Vec<Vec<String>> {
    let page = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/command/SettingsDialog.tsx"));
    let text = &page[page.find(&format!("const {name}:")).expect("the table")..];
    let text = &text[text.find("= ").expect("a table")..text.find("\n\n").expect("its end")];
    let lines = text.lines().filter(|line| !line.trim().starts_with("//")).collect::<Vec<_>>().join(" ");
    let lines = lines.replace("...(IS_WINDOWS ? ['terminal'] as const : [])", "");
    let quoted = |text: &str| text.split('\'').skip(1).step_by(2).map(str::to_owned).collect::<Vec<_>>();
    // the innermost lists
    lines.split(']').filter_map(|part| part.rsplit_once('[')).map(|(_, inside)| quoted(inside)).filter(|keys| !keys.is_empty()).collect()
}

#[test]
fn the_menu_and_the_rows_are_in_the_order_of_the_page() {
    let mut desk = Desk::at(SettingsSection::General);
    let mut above = 0.0;
    for key in listed_by_the_page("NAV").concat() {
        let top = desk.rt.presented(&format!("settings-to-{key}")).unwrap_or_else(|| panic!("no {key}")).0[1];
        assert!(top > above, "{key} is not where the page has it");
        above = top;
    }
    let mut tried = 0;
    for rows in listed_by_the_page("LAYOUT") {
        let section = snowkite_core::state::list::settings_index::section_of(&rows[0]).expect("a section");
        desk.hears(&hello(json!({})));
        desk.open(super::desked(section), None);
        let mut above = 0.0;
        for row in rows.iter().filter(|row| not_here(row).is_none() && *row != "lidAwake") {
            let top = desk.rt.presented(&format!("setting-{row}")).unwrap_or_else(|| panic!("no {row}")).0[1];
            assert!(top > above, "{row} is not where the page has it");
            above = top;
            tried += 1;
        }
    }
    assert!(tried > 60, "only {tried} rows were looked at");
}

#[test]
fn a_wrong_prefix_or_folder_of_the_worktrees_is_said_and_not_sent() {
    snowkite_core::words::follow(Some("en"));
    let rows = &t().settings.prefs.rows;
    for (field, wrong, title, why) in [
        ("branchPrefix-field", "..", rows.branch_prefix.title, rows.branch_prefix.invalid),
        ("worktreesFolder-field", "trees", rows.worktrees_folder.title, rows.worktrees_folder.invalid),
        ("worktreesFolder-field", "~/", rows.worktrees_folder.title, rows.worktrees_folder.invalid),
    ] {
        let mut desk = Desk::at(SettingsSection::Worktrees);
        desk.click(field);
        desk.key(Key::End, Mods::default());
        desk.key(Key::Text(wrong.into()), Mods::default());
        assert_eq!(desk.changes(), Vec::<Value>::new(), "{wrong}");
        // as the tree writes it: the Windows words hold backslashes, which JSON doubles
        let said = json!(format!("{title}: {why}")).to_string();
        assert!(desk.heard().contains(said.trim_matches('"')), "{wrong}: the reason is not said");
        desk.close();
        assert_eq!(desk.toasts(), [format!("{title}: {why}")]);
    }
}

#[test]
fn the_prefix_shows_the_branch_it_makes_and_takes_no_space() {
    let mut desk = Desk::at(SettingsSection::Worktrees);
    assert!(desk.heard().contains("os/apple-pay"));
    desk.click("branchPrefix-field");
    desk.key(Key::End, Mods::default());
    desk.key(Key::Text("jo/ ".into()), Mods::default());
    assert_eq!(desk.rt.state.settings.fields.branch_prefix.text, "os/jo/");
    assert!(desk.heard().contains("os/jo/apple-pay"));
    assert_eq!(desk.changes(), [json!({ "branchPrefix": "os/jo/" })]);
}

/// The server says the folder in full; it is shown from the home, and not sent back.
#[test]
fn the_folder_of_the_worktrees_is_shown_from_the_home() {
    let mut desk = restarted(SettingsSection::Worktrees, &json!({ "worktreesFolder": "/Users/me/trees" }));
    assert_eq!(desk.rt.state.settings.fields.worktrees_folder.text, "~/trees");
    assert_eq!(desk.changes(), Vec::<Value>::new());
}

#[test]
#[cfg(target_os = "macos")]
fn the_lid_follows_keep_awake_and_what_the_server_says() {
    let lid = |desk: &Desk| {
        let tree: Value = serde_json::from_str(&desk.heard()).expect("a tree");
        node(&tree, "switch", t().settings.prefs.rows.lid_awake.title).map(|node| node["states"].to_string())
    };
    let mut desk = Desk::at(SettingsSection::General);
    assert_eq!(lid(&desk), None, "nothing to keep awake: no row");
    // a search shows it all the same, but it cannot be turned on
    desk.rt.update(|app, _| app.settings.fields.query.replace_text(t().settings.prefs.rows.lid_awake.title));
    desk.frame();
    assert!(lid(&desk).is_some_and(|states| states.contains("\"disabled\"")));
    desk.click("lidAwake-switch");
    assert_eq!(desk.changes(), Vec::<Value>::new());

    let mut desk = restarted(SettingsSection::General, &json!({ "keepAwake": true }));
    desk.asked();
    desk.click("lidAwake-switch");
    assert_eq!(desk.saved(), [json!({ "lidAwake": true })], "at once: the server asks for the password");
    // refused: the server never says it is on
    desk.wait(1.0);
    assert!(lid(&desk).is_some_and(|states| !states.contains("\"checked\"")));
    // typed: it says so
    let mut told = preferences();
    (told["keepAwake"], told["lidAwake"]) = (json!(true), json!(true));
    desk.hears(&json!({ "t": "preferences", "preferences": told, "roots": ["/Users/me/code"], "onboarded": true, "claudeDefaults": {} }));
    assert!(lid(&desk).is_some_and(|states| states.contains("\"checked\"")));
    // the computer may sleep again: so may it with its lid closed, and the row goes
    desk.click("keepAwake-switch");
    assert_eq!(lid(&desk), None);
    assert_eq!(desk.changes(), [json!({ "keepAwake": false })]);
    // without the server it is said
    let mut desk = restarted(SettingsSection::General, &json!({ "keepAwake": true }));
    desk.gone();
    desk.click("lidAwake-switch");
    assert!(!desk.toasts().is_empty() && lid(&desk).is_some_and(|states| !states.contains("\"checked\"")));
}

#[test]
fn the_rows_that_depend_on_another_show_with_it_or_when_looked_for() {
    let mut desk = restarted(SettingsSection::Claude, &json!({ "cacheTimer": false, "claude": { "enableWorkflows": false } }));
    let under = ["cacheTtl", "cacheLead", "cacheCostLimit", "cacheCostStyle", "ultracodeKeyword", "workflowSize"];
    assert!(under.iter().all(|row| !desk.shows(&format!("setting-{row}"))));
    desk.open(SettingsSection::Claude, Some("cacheLead"));
    assert!(desk.shows("setting-cacheLead") && !desk.shows("setting-cacheTtl"), "the one asked for, alone");
    desk.open(SettingsSection::Claude, None);
    desk.click("cacheTimer-switch");
    desk.click("workflows-switch");
    assert!(under.iter().all(|row| desk.shows(&format!("setting-{row}"))), "at once");
}

#[test]
fn the_new_settings_are_kept_after_a_restart() {
    snowkite_core::words::follow(Some("en"));
    let rows = &t().settings.prefs.rows;
    let changed = json!({
        "sendKey": "mod", "notifyAsks": true, "notifyErrors": true, "keepAwake": true, "confirmQuit": true, "autoUpdate": true, "threadSize": "larger", "threadWidth": "narrow",
        "gitModel": "sonnet", "gitDraft": true, "branchPrefix": "jo/", "worktreesFolder": "/srv/trees", "cleanWorktreesDays": 30
    });
    let on = |desk: &Desk, role: &str, name: &str| {
        let tree: Value = serde_json::from_str(&desk.heard()).expect("a tree");
        let node = node(&tree, role, name).unwrap_or_else(|| panic!("no {role} named {name}"));
        node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "checked" || state == "selected"))
    };
    let mut desk = restarted(SettingsSection::General, &changed);
    for name in [rows.notify_asks.title, rows.notify_errors.title, rows.keep_awake.title, rows.confirm_quit.title] {
        assert!(on(&desk, "switch", name), "{name}");
    }
    assert!(!on(&desk, "switch", rows.notify_done.title) && on(&desk, "radio-button", rows.send_key.options.r#mod));
    desk.open(SettingsSection::Office, None);
    assert!(on(&desk, "radio-button", rows.thread_size.options.larger) && on(&desk, "radio-button", rows.thread_width.options.narrow));
    desk.open(SettingsSection::Git, None);
    assert!(on(&desk, "radio-button", rows.git_model.options.sonnet) && on(&desk, "switch", rows.git_draft.title));
    desk.open(SettingsSection::Worktrees, None);
    assert!(on(&desk, "radio-button", &(rows.clean_worktrees_days.after)(30.0)));
    let fields = &desk.rt.state.settings.fields;
    assert_eq!((fields.branch_prefix.text.as_str(), fields.worktrees_folder.text.as_str()), ("jo/", "/srv/trees"));
    desk.open(SettingsSection::About, None);
    assert!(on(&desk, "switch", rows.auto_update.title));
    assert_eq!(desk.changes(), Vec::<Value>::new(), "shown, not sent back");
}

#[test]
fn the_links_to_the_groups_are_there_when_there_are_several() {
    for (width, section, shown) in
        [(1440.0, SettingsSection::Office, true), (900.0, SettingsSection::Office, true), (1440.0, SettingsSection::Folders, false), (420.0, SettingsSection::Office, true)]
    {
        let mut desk = Desk::new((width, 900.0), json!({}));
        desk.open(section, None);
        assert_eq!(desk.shows("settings-contents"), shown, "{width}");
    }
}

#[test]
fn every_section_opens() {
    let mut desk = Desk::new(TALL, json!({}));
    for section in SettingsSection::ALL {
        desk.open(section, None);
        let name = t().settings.prefs.sections.get(super::listed(section).key()).expect("a name");
        assert!(desk.heard().contains(name), "{name} does not open");
    }
}

#[test]
fn the_devices_count_the_computers_too() {
    let mut desk = Desk::at(SettingsSection::General);
    let name = t().settings.prefs.sections.devices;
    desk.hears(&json!({ "t": "devices", "state": { "devices": [{ "id": "phone", "name": "Phone" }], "max": 10 } }));
    assert!(desk.heard().contains(&format!("{name} 1")));
    desk.hears(&json!({ "t": "machines", "machines": [{ "id": "m1", "name": "Studio", "address": "studio.example.ts.net", "state": "online" }] }));
    assert!(desk.heard().contains(&format!("{name} 2")));
}

#[test]
#[cfg(target_os = "macos")]
fn the_apps_agreed_to_for_good_are_taken_back_one_by_one() {
    snowkite_core::words::follow(Some("en"));
    let words = &t().settings.prefs.rows.computer_apps;
    let mut desk = Desk::at(SettingsSection::Browser);
    assert!(desk.shows("setting-computerApps") && desk.heard().contains(words.none));
    desk.hears(&json!({ "t": "computerApps", "apps": [{ "bundleId": "com.example.notes", "name": "Notes" }, { "bundleId": "com.example.maps", "name": "Maps" }] }));
    assert!(!desk.shows("computerApps-none"));
    assert!(desk.heard().contains(&(words.remove_label)("Notes")) && desk.heard().contains(&(words.remove_label)("Maps")));
    let forgets = |desk: &Desk| desk.asked().into_iter().filter(|message| message["t"] == "computerForget").collect::<Vec<_>>();
    // from the keyboard too
    desk.rt.update(|_, tx| tx.focus("computerApps-remove-com.example.maps", true));
    desk.key(Key::Enter, Mods::default());
    assert_eq!(forgets(&desk), [json!({ "t": "computerForget", "bundleId": "com.example.maps" })]);
    assert!(desk.shows("computerApps-remove-com.example.maps"), "there until the server says it is forgotten");
    desk.hears(&json!({ "t": "computerApps", "apps": [{ "bundleId": "com.example.notes", "name": "Notes" }] }));
    assert!(!desk.shows("computerApps-remove-com.example.maps"));
    // without the server it is said, and nothing changes
    desk.gone();
    desk.click("computerApps-remove-com.example.notes");
    assert_eq!(forgets(&desk), Vec::<Value>::new());
    assert!(!desk.toasts().is_empty() && desk.shows("computerApps-remove-com.example.notes"));
}

#[test]
#[cfg(not(target_os = "macos"))]
fn the_apps_of_the_mac_are_not_offered_elsewhere() {
    let mut desk = Desk::at(SettingsSection::Browser);
    assert!(!desk.shows("setting-computerApps") && !desk.shows("group-computer"));
    desk.rt.update(|app, _| app.settings.fields.query.replace_text(t().settings.prefs.rows.computer_apps.title));
    desk.frame();
    assert!(!desk.shows("setting-computerApps"));
}
