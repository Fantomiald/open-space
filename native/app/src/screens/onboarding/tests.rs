use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::{self, t};

use super::{replay, version};
use crate::testing::inks;
use crate::{Snowkite, app};

/// The whole window, as the program starts it, on news the test gives.
struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

fn with(mut value: Value, more: Value) -> Value {
    for (key, one) in more.as_object().expect("fields") {
        value[key] = one.clone();
    }
    value
}

/// A server on an empty folder, for a user who reduces motion: the opening is left out.
fn hello(more: Value) -> Value {
    let preferences = json!({ "language": "en", "roots": [], "reduceMotion": true, "providerFallbackOrder": ["claude"] });
    with(json!({ "t": "hello", "sessions": [], "roots": [], "claude": { "found": true }, "preferences": preferences, "onboarded": false }), more)
}

fn signed(logged_in: bool) -> Value {
    json!({ "t": "claudeAccount", "account": { "loggedIn": logged_in, "plan": "max" } })
}

const FOUND: &str = r#"{ "t": "rootSuggestions", "suggestions": [{ "path": "/Users/me/code", "projects": 3 }, { "path": "/Users/me/docs", "projects": 0 }] }"#;

/// A folder of the test's own, taken away with it.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("snowkite-first-start-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Desk {
    fn new(folder: Option<&Path>) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut snowkite = Snowkite::new(outbox, news, None, None);
        snowkite.onboarding.tried = true;
        if let Some(folder) = folder {
            snowkite.remember(folder);
        }
        // the opening rings, and a test of the sounds wants none ever asked for
        if !snowkite.state.desk.ui().muted {
            let _ = snowkite.state.act(|desk| desk.toggle_sound());
        }
        let mut rt = app(snowkite).headless_runtime((1200., 900.), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        Self { rt, sent, up }
    }

    /// On an empty folder, everything found and Claude signed in.
    fn ready(folder: Option<&Path>) -> Self {
        let mut desk = Self::new(folder);
        desk.hears(&hello(json!({})));
        desk.hears(&signed(true));
        desk.hears(&serde_json::from_str(FOUND).expect("folders"));
        desk.checked();
        desk
    }

    /// The server has looked at this computer, and each agent has been shown.
    fn checked(&mut self) {
        self.hears(&json!({ "t": "setup", "git": "2.54.0" }));
        self.wait(6.0);
    }

    fn hears(&mut self, value: &Value) {
        let news: Vec<News> = snowkite_core::net::link::news(&value.to_string()).collect();
        assert!(protocol::parse(&value.to_string()).is_some());
        self.rt.update(|app, tx| news.into_iter().for_each(|one| app.hear(one, tx)));
        self.frame();
    }

    fn lost(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.frame();
    }

    fn frame(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn wait(&mut self, seconds: f64) {
        for _ in 0..(seconds * 20.0) as usize {
            self.rt.frame(0.05);
        }
        self.frame();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.frame();
    }

    /// Tab, until what has the keyboard is `key`.
    fn tab_to(&mut self, key: &str) {
        for _ in 0..40 {
            if self.rt.elements().iter().any(|one| one.focused && one.key.as_deref() == Some(key)) {
                return;
            }
            self.key(Key::Tab);
        }
        panic!("Tab never comes to {key}");
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("no {key} in {}", self.rt.accessibility_json())).0;
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.frame();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn says(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(serde_json::to_string(words).expect("words").trim_matches('"'))
    }

    fn sent(&self, kind: &str) -> Vec<Value> {
        self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("json")).filter(|one| one["t"] == kind).collect()
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }
}

const TITLES: [&str; 5] = ["This computer is ready", "Where your agents can work", "Pick your theme", "How your agents work", "Start your first session"];

#[test]
fn an_existing_folder_never_shows_it() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "onboarded": true })));
    assert!(!desk.shows("setup"));
    assert!(desk.sent("checkSetup").is_empty());
}

#[test]
fn the_whole_first_start_goes_by_keys_alone_back_and_forth() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({})));
    let asked: Vec<Value> = desk.sent.try_iter().map(|one| serde_json::from_str(&one).expect("json")).collect();
    for kind in ["suggestRoots", "checkSetup"] {
        assert_eq!(asked.iter().filter(|one| one["t"] == kind).count(), 1, "{kind}");
    }
    assert!(desk.says("Checking this computer"));
    desk.key(Key::Enter);
    assert!(desk.says("Checking this computer"), "nothing is known yet");
    desk.hears(&signed(true));
    desk.hears(&serde_json::from_str(FOUND).expect("folders"));
    desk.checked();
    for title in &TITLES[..4] {
        assert!(desk.says(title), "{title}");
        desk.key(Key::Enter);
    }
    assert!(desk.says(TITLES[4]));
    for title in TITLES[..4].iter().rev() {
        desk.key(Key::Left);
        assert!(desk.says(title), "{title}");
    }
    for _ in 0..5 {
        desk.key(Key::Enter);
    }
    desk.wait(1.0);
    let done = desk.sent("onboard");
    assert_eq!(done.len(), 1);
    let chosen = &done[0]["preferences"];
    for (key, value) in [
        ("roots", json!(["/Users/me/code"])),
        ("defaultFolder", json!("/Users/me/code")),
        ("model", json!("opus")),
        ("permissionMode", json!("auto")),
        ("isolate", json!("busy")),
        ("defaultProvider", json!("claude")),
        ("language", json!("en")),
        ("notifications", json!(true)),
        ("journalFolder", json!("")),
        ("aquarium", json!(true)),
    ] {
        assert_eq!(chosen[key], value, "{key}");
    }
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en" }, "roots": ["/Users/me/code"], "onboarded": true }));
    assert!(!desk.shows("setup"));
}

#[test]
fn a_control_reached_with_tab_answers_to_enter() {
    let mut desk = Desk::ready(None);
    desk.key(Key::Enter);
    desk.tab_to("setup-back");
    desk.key(Key::Enter);
    assert!(desk.says(TITLES[0]));
}

#[test]
fn with_nothing_installed_it_says_how_and_looks_again() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "claude": { "found": false } })));
    desk.checked();
    assert!(desk.says("Install your first agent"));
    desk.sent("checkSetup");
    desk.key(Key::Enter);
    assert_eq!(desk.sent("checkSetup").len(), 1, "Enter looks again");
    assert!(desk.says("Checking this computer"));
    desk.checked();
    // how to install one is under its tile, to be copied
    desk.click("setup-agent-codex");
    assert!(desk.says("npm install -g @openai/codex"));
    let clipboard = rune::clipboard::memory();
    desk.rt.use_clipboard(&clipboard);
    desk.click("setup-copy");
    assert_eq!(clipboard.text(), Some("npm install -g @openai/codex".to_owned().into()));
    desk.tab_to("setup-without");
    desk.key(Key::Enter);
    assert!(desk.says(TITLES[1]));
}

#[test]
fn with_claude_signed_out_it_signs_in() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({})));
    desk.hears(&signed(false));
    desk.checked();
    assert!(desk.says("Sign in to Claude Code"));
    desk.click("setup-sign-in");
    assert_eq!(desk.sent("claudeLogin").len(), 1);
    desk.hears(&signed(true));
    assert!(desk.says(TITLES[0]));
}

#[test]
fn the_arrows_go_from_one_ready_agent_to_the_other() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "workerStatus": { "codex": "ready" } })));
    desk.hears(&signed(true));
    desk.checked();
    assert!(desk.says("Which agent do you use by default?"));
    desk.key(Key::Right);
    assert!(desk.says("With Codex, Snowkite hides what only Claude Code has"));
    desk.key(Key::Left);
    assert!(!desk.says("With Codex, Snowkite hides what only Claude Code has"));
}

#[test]
fn closed_in_the_middle_it_comes_back_at_the_same_step_with_what_was_chosen() {
    let folder = Folder::new("middle");
    let mut desk = Desk::ready(Some(&folder.0));
    desk.key(Key::Enter);
    desk.click("setup-folder-1");
    desk.click("setup-home-1");
    desk.key(Key::Enter);
    desk.key(Key::Enter);
    desk.click("setup-mode-manual");
    assert!(desk.says(TITLES[3]));
    desk.rt.state.flush();
    drop(desk);

    let mut desk = Desk::ready(Some(&folder.0));
    assert!(desk.says(TITLES[3]), "the step it was closed on");
    for _ in 0..2 {
        desk.key(Key::Enter);
    }
    desk.wait(1.0);
    let done = &desk.sent("onboard")[0]["preferences"];
    assert_eq!((&done["permissionMode"], &done["defaultFolder"], &done["roots"]), (&json!("manual"), &json!("/Users/me/docs"), &json!(["/Users/me/code", "/Users/me/docs"])));
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en" }, "roots": [], "onboarded": true }));
    assert!(!desk.shows("setup") && !desk.shows("news-dialog"), "neither the news of a version just installed");
    desk.rt.state.flush();
    drop(desk);

    let mut desk = Desk::new(Some(&folder.0));
    desk.hears(&hello(json!({ "onboarded": true })));
    assert!(!desk.shows("setup") && !desk.shows("news-dialog"));
}

#[test]
fn a_server_that_goes_as_it_ends_brings_the_last_step_back() {
    let mut desk = Desk::ready(None);
    for _ in 0..4 {
        desk.key(Key::Enter);
    }
    desk.lost();
    desk.key(Key::Enter);
    desk.wait(1.0);
    assert!(desk.shows("setup-next") && desk.says(TITLES[4]), "nothing left: it is still to be sent");
    assert!(desk.shows("setup-toast"), "and it is said why");

    // sent, and lost before the server answered
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello(json!({})));
    desk.key(Key::Enter);
    desk.wait(1.0);
    assert_eq!(desk.sent("onboard").len(), 1);
    desk.lost();
    desk.wait(0.5);
    assert!(desk.shows("setup-next") && desk.says(TITLES[4]));
}

#[test]
fn a_server_lost_while_it_looks_is_asked_again_and_one_that_never_answers_is_not_waited_for() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({})));
    desk.sent("checkSetup");
    desk.lost();
    desk.up.store(true, Ordering::SeqCst);
    desk.hears(&hello(json!({})));
    assert_eq!(desk.sent("checkSetup").len(), 1);
    desk.hears(&signed(true));
    desk.wait(30.0);
    assert!(desk.says(TITLES[0]));
}

#[test]
fn at_least_one_folder_is_chosen() {
    let mut desk = Desk::ready(None);
    desk.key(Key::Enter);
    desk.click("setup-folder-0");
    assert!(desk.says("Pick at least one folder to continue."));
    desk.key(Key::Enter);
    assert!(desk.says(TITLES[1]));
}

#[test]
fn a_folder_is_picked_or_typed_when_the_picker_does_not_open() {
    let mut desk = Desk::ready(None);
    desk.key(Key::Enter);
    let folder = Folder::new("picked");
    desk.click("setup-add");
    desk.rt.resolve_file_dialog(Some(folder.0.clone())).expect("the picker");
    desk.frame();
    assert!(desk.says(&folder.0.display().to_string()));

    desk.rt.update(super::setup::unpicked);
    desk.frame();
    assert!(desk.says("The folder picker would not open. Type the full path."));
    desk.click("setup-path");
    desk.types("code");
    desk.key(Key::Enter);
    assert!(desk.shows("setup-path"), "not a full path");
    for _ in 0..4 {
        desk.key(Key::Backspace);
    }
    let typed = Folder::new("typed");
    desk.types(&format!("{}/", typed.0.display()));
    desk.key(Key::Enter);
    assert!(!desk.shows("setup-path") && desk.says(&typed.0.display().to_string()) && desk.says(TITLES[1]));
}

#[test]
fn a_typed_path_that_is_no_folder_stays_in_the_field_and_is_said() {
    let line = "There is no folder at this path.";
    let mut desk = Desk::ready(None);
    desk.key(Key::Enter);
    let folder = Folder::new("missing");
    let file = folder.0.join("file");
    std::fs::write(&file, "").expect("a file");
    desk.rt.update(super::setup::unpicked);
    desk.frame();
    for wrong in [folder.0.join("nowhere"), file] {
        let wrong = wrong.display().to_string();
        desk.rt.update(|app, _| app.onboarding.setup.path.clear());
        desk.click("setup-path");
        desk.types(&wrong);
        desk.key(Key::Enter);
        assert!(desk.shows("setup-path") && desk.says(line), "{wrong}");
        let mut kept = None;
        desk.rt.update(|app, _| kept = Some((app.onboarding.setup.path.text.clone(), app.onboarding.setup.draft.clone().expect("a draft").added)));
        assert_eq!(kept, Some((wrong, vec![])));
    }
    desk.key(Key::Escape);
    assert!(!desk.shows("setup-path") && !desk.says(line), "left with the field");
    desk.rt.update(super::setup::unpicked);
    desk.frame();
    desk.click("setup-path");
    desk.types("/nowhere/at/all");
    desk.key(Key::Enter);
    assert!(desk.says(line));
    desk.rt.update(|app, _| app.onboarding.setup.path.clear());
    desk.types(&folder.0.display().to_string());
    desk.key(Key::Enter);
    assert!(!desk.shows("setup-path") && !desk.says(line));
}

#[test]
fn folders_set_by_the_server_are_only_shown() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "rootsLocked": true, "roots": ["/srv/work"] })));
    desk.hears(&signed(true));
    desk.checked();
    desk.key(Key::Enter);
    assert!(desk.says("The folders are set by OFFICE_ROOTS.") && !desk.shows("setup-add"));
    desk.key(Key::Enter);
    assert!(desk.says(TITLES[2]));
}

#[test]
fn the_opening_plays_first_and_a_key_skips_it() {
    let still = json!({ "language": "en", "roots": [] });
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "preferences": still })));
    assert!(desk.shows("opening") && !desk.shows("setup-next"));
    desk.wait(4.0);
    assert!(desk.shows("opening"));
    desk.wait(2.0);
    assert!(!desk.shows("opening") && desk.shows("setup-next"));

    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "preferences": still })));
    desk.key(Key::Escape);
    desk.wait(0.4);
    assert!(desk.shows("opening"), "it leaves");
    desk.wait(0.5);
    assert!(!desk.shows("opening") && desk.shows("setup-next"));
}

#[test]
fn with_reduced_motion_the_opening_is_left_out_and_short_when_asked_for() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({})));
    assert!(!desk.shows("opening") && desk.shows("setup-next"));

    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "onboarded": true })));
    desk.rt.update(replay);
    desk.frame();
    assert!(desk.shows("opening"));
    desk.wait(2.5);
    assert!(!desk.shows("opening"));
}

#[test]
fn the_news_show_once() {
    let folder = Folder::new("news");
    let started = |folder: &Path| {
        let mut desk = Desk::new(Some(folder));
        desk.hears(&hello(json!({ "onboarded": true })));
        desk
    };
    let mut desk = started(&folder.0);
    assert!(desk.shows("news-dialog") && desk.says("Your agents always in sight") && desk.says("New"));
    // the first is told under the title, its own title naming the picture
    for item in [
        "The notch of your Mac says who is working and who waits for you. Allow, answer or start a session without leaving your app. Without a notch, it is a small pill.",
        "One memory for all your agents",
        "An agent that recruits",
        "Pick your icon",
        "Each column in its own block",
    ] {
        assert!(desk.says(item), "{item}");
    }
    desk.key(Key::Escape);
    assert!(!desk.shows("news-dialog"));
    assert_eq!(desk.rt.state.state.desk.kept("whats-new"), Some(&json!(version())));
    desk.rt.state.flush();
    drop(desk);
    let mut desk = started(&folder.0);
    assert!(!desk.shows("news-dialog"));

    // asked for from the settings, they come back
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_whats_new(true)));
    desk.frame();
    assert!(desk.shows("news-dialog"));
    desk.click("news-history");
    assert!(desk.says("Previous versions") && desk.shows("news-version-2.14") && desk.shows("news-version-2.7"));
    desk.click("news-back");
    // an action closes the news on the place it names, as the page does
    desk.rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.open_settings(false, None, None);
            desk.open_whats_new(true);
        })
    });
    desk.frame();
    // it is under the fold: the dialog keeps its height and scrolls
    let [x, y, ..] = desk.rt.presented("news-action-memory").expect("its button").0;
    desk.rt.wheel(x, y.min(400.0), -400.0);
    (0..40).for_each(|_| desk.frame());
    desk.click("news-action-memory");
    let ui = desk.rt.state.state.desk.ui();
    assert!(!desk.shows("news-dialog") && ui.settings_open && ui.settings_section == SettingsSection::Memory);
}

/// What the page's own code sends at the end of the first start, for the choices of this one.
fn page_sends(given: &Value) -> Value {
    let script = r"
        const { readFileSync } = await import('node:fs');
        const [literal] = /(?<=const preferences: Preferences = )\{[\s\S]*?\n    \}(?=;)/.exec(readFileSync('src/command/Onboarding.tsx', 'utf8'));
        const known = JSON.parse(process.argv[1]);
        for (const file of ['protocol', 'devices', 'push', 'providers', 'cache', 'app-preferences']) Object.assign(known, await import(`./shared/${file}.ts`));
        console.log(JSON.stringify(new Function(...Object.keys(known), `return (${literal})`)(...Object.values(known))));
    ";
    let done = std::process::Command::new("node")
        .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args(["--input-type=module", "-e", script, &given.to_string()])
        .output()
        .expect("Node runs the page's code");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    serde_json::from_slice(&done.stdout).expect("JSON")
}

#[test]
fn the_first_start_writes_the_same_preferences_as_the_page() {
    let mut desk = Desk::ready(None);
    for _ in 0..5 {
        desk.key(Key::Enter);
    }
    desk.wait(1.0);
    let sent = desk.sent("onboard")[0]["preferences"].clone();
    let folder = "/Users/me/code";
    let page = page_sends(&json!({
        "home": folder, "chosen": [folder], "model": "opus", "askMode": "auto", "isolate": "busy", "agent": "claude", "agentModel": {}, "language": "en",
        "storedPreferences": { "agents": sent["agents"], "providerFallbackOrder": ["claude"] },
    }));
    let (sent, page) = (sent.as_object().unwrap(), page.as_object().unwrap());
    for (key, value) in page {
        let given = sent.get(key).unwrap_or(&Value::Null);
        // a whole number is written 0 or 0.0
        assert!(given == value || given.as_f64().is_some() && given.as_f64() == value.as_f64(), "{key}: {given} here, {value} on the page");
    }
    assert!(sent.iter().all(|(key, value)| value.is_null() || page.contains_key(key)), "{:?}", sent.keys().filter(|key| !page.contains_key(*key)).collect::<Vec<_>>());
}

/// The first start and the opening are a night scene: they have the colours of the classic theme whatever the one chosen.
#[test]
fn the_first_start_keeps_the_classic_colours_on_a_light_theme() {
    let classic = crate::theme::Theme::default().colors;
    let mut desk = Desk::new(None);
    let light = json!({ "language": "en", "roots": [], "reduceMotion": true, "providerFallbackOrder": ["claude"], "windowStyle": "light" });
    desk.hears(&hello(json!({ "preferences": light })));
    desk.hears(&signed(true));
    desk.checked();
    assert!(desk.rt.state.look.theme.light);
    let next = words::t().onboarding.next;
    assert_eq!(inks(&desk.rt, next), [(classic.accent_text, 1.0)]);
    assert_eq!(inks(&desk.rt, words::t().onboarding.label), [(classic.text_muted, 1.0)]);
    let ground = |desk: &Desk| desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("setup")).expect("the first start").fill;
    assert_eq!(ground(&desk), classic.floor);

    desk.rt.update(|app, tx| {
        app.onboarding.setup.draft = None;
        replay(app, tx);
    });
    desk.frame();
    assert_eq!(inks(&desk.rt, words::t().onboarding.intro.skip)[0].0, classic.text_faint);
}

/// An agent that is not there, and a way of asking not chosen: the words are muted, the logo alone is dimmed.
#[test]
fn what_is_not_there_or_not_chosen_is_written_in_the_muted_colour() {
    let mut desk = Desk::ready(None);
    let c = crate::theme::Theme::default().colors;
    assert_eq!(inks(&desk.rt, "Claude Code"), [(c.text, 1.0)]);
    assert_eq!(inks(&desk.rt, "Codex"), [(c.text_muted, 1.0)]);
    let logos = desk.rt.elements().iter().filter(|one| (one.opacity - 0.45).abs() < 0.01).count();
    assert!(logos > 0, "its logo");
    desk.key(Key::Enter);
    desk.key(Key::Enter);
    desk.key(Key::Enter);
    let modes = &words::t().onboarding.work.modes;
    assert_eq!(inks(&desk.rt, modes.auto.title), [(c.text, 1.0)], "the one chosen");
    assert_eq!(inks(&desk.rt, modes.manual.title), [(c.text_muted, 1.0)]);
    assert_eq!(inks(&desk.rt, modes.manual.text), [(c.text_muted, 1.0)]);
}

#[test]
fn an_agent_without_node_says_so_on_its_tile_and_in_its_help() {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "needsNode": ["codex"] })));
    desk.hears(&signed(true));
    desk.checked();
    assert!(desk.says(&format!("Codex, {}", t().onboarding.check.needs_node)));
    desk.click("setup-agent-codex");
    assert!(desk.says(&(t().common.accounts.agents.needs_node)("Codex")));
    assert!(!desk.says("npm install"), "no install command");
}

/// Orca with two projects, VS Code with a theme, and a conversation of Codex.
fn other_apps() -> Value {
    let theme = json!({ "name": "Night Owl", "text": "{ \"colors\": { \"editor.background\": \"#011627\", \"editor.foreground\": \"#d6deeb\", }, }" });
    json!({
        "t": "otherApps",
        "apps": [
            { "id": "orca", "name": "Orca", "projects": ["/Users/me/code/shop", "/Users/me/work/api"] },
            { "id": "vscode", "name": "VS Code", "projects": [], "theme": theme },
        ],
        "conversations": { "claude": 3, "codex": 1 },
        "recent": [
            { "id": "c0", "title": "Somewhere else", "preview": "", "updatedAt": 2, "cwd": "/Users/me/other" },
            { "id": "c1", "title": "Fix the cart", "preview": "", "updatedAt": 1, "cwd": "/Users/me/code/shop", "provider": "codex" },
        ],
    })
}

fn with_other_apps() -> Desk {
    let mut desk = Desk::new(None);
    desk.hears(&hello(json!({ "workerStatus": { "codex": "ready" } })));
    desk.hears(&signed(true));
    desk.hears(&serde_json::from_str(FOUND).expect("folders"));
    desk.checked();
    desk.hears(&other_apps());
    desk.key(Key::Enter);
    assert!(desk.says("Bring your things along"));
    desk
}

#[test]
fn what_the_other_apps_hold_is_taken_and_a_conversation_goes_on() {
    let mut desk = with_other_apps();
    assert!(desk.says("2 projects") && desk.says("Night Owl theme") && desk.says("4 conversations"));
    desk.key(Key::Enter);
    assert!(desk.says(TITLES[1]));
    desk.key(Key::Enter);
    assert!(desk.says("The one of VS Code is already on.") && desk.shows("setup-look-own"));
    for _ in 0..2 {
        desk.key(Key::Enter);
    }
    assert!(desk.says("Pick up where you left off"));
    assert!(!desk.shows("setup-resume-c0"), "its folder was not chosen");
    desk.click("setup-resume-c1");
    desk.wait(1.0);
    let done = desk.sent("onboard")[0]["preferences"].clone();
    assert_eq!(done["roots"], json!(["/Users/me/code", "/Users/me/work"]), "the folder that holds a project, never the whole home");
    assert_eq!((&done["windowStyle"], &done["customStyles"][0]["name"]), (&json!("custom"), &json!("Night Owl")));
    assert_eq!(done["customStyles"][0]["colors"]["surface"], json!("#011627"));
    desk.hears(&json!({ "t": "preferences", "preferences": done, "roots": ["/Users/me/code"], "onboarded": true }));
    let created = desk.sent("create");
    assert_eq!(created.len(), 1);
    let options = &created[0]["options"];
    assert_eq!((&options["resumeId"], &options["cwd"], &options["provider"]), (&json!("c1"), &json!("/Users/me/code/shop"), &json!("codex")));
}

#[test]
fn what_is_unticked_is_left_where_it_is() {
    let mut desk = with_other_apps();
    for app in ["orca", "vscode", "agents"] {
        desk.click(&format!("setup-app-{app}"));
    }
    assert!(desk.says("Continue without importing"));
    desk.key(Key::Enter);
    desk.click("setup-rest");
    desk.wait(1.0);
    let done = desk.sent("onboard")[0]["preferences"].clone();
    assert_eq!((&done["roots"], &done["windowStyle"]), (&json!(["/Users/me/code"]), &json!("classic")));
}

#[test]
fn the_steps_wear_the_theme_picked() {
    let mut desk = Desk::ready(None);
    desk.key(Key::Enter);
    desk.key(Key::Enter);
    desk.click("setup-look-light");
    let ground = desk.rt.elements().into_iter().find(|one| one.key.as_deref() == Some("setup")).expect("the first start").fill;
    let light = crate::theme::Theme::of("light", &crate::theme::style::built_in("light").unwrap()).colors;
    assert_eq!(ground, light.floor);
}

#[test]
fn only_the_servers_of_the_apps_offered_are_taken() {
    let mut desk = Desk::ready(None);
    let server = |from: &str, name: &str| json!({ "from": from, "name": name, "kind": "local", "tool": null });
    desk.hears(&json!({ "t": "otherApps", "apps": [{ "id": "cursor", "name": "Cursor", "projects": [] }], "conversations": { "claude": 0, "codex": 0 }, "recent": [] }));
    desk.hears(&json!({ "t": "tools", "state": { "servers": [], "connected": [], "working": [], "found": [server("claude", "mail"), server("acp-cursor", "tracker")] } }));
    desk.key(Key::Enter);
    assert!(desk.says("1 MCP server") && !desk.says("mail"));
    desk.key(Key::Enter);
    let taken = desk.sent("importServer");
    assert_eq!(taken.iter().map(|one| one["name"].as_str().unwrap()).collect::<Vec<_>>(), ["tracker"]);
}
