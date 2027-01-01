//! The other agents with real clicks and keys: their rows and sheet, the catalogue, the library's page.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, col};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::words::{self, t};

use super::{catalog, library, open_catalog, signed_in};
use crate::screens::accounts::claude::panel;
use crate::screens::pipelines::page::PipelinesPage;
use crate::{Place, Snowkite};

fn settings(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(|app, cx| col().w_full().h_full().px(40.0).scroll(ScrollSpec::default()).child(panel(app, cx)).child(signed_in(app, cx)), app, cx)
}

fn role(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(|app, cx| library(app, "designer", cx), app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
}

fn goose(command: &str) -> Value {
    json!({ "id": "acp-goose", "name": "goose", "command": command, "on": true, "model": "" })
}

fn library_of(name: &str, prompt: &str, modified: bool) -> Value {
    let agent = |id: &str, name: &str, prompt: &str, preset: bool, modified: bool| json!({ "id": id, "name": name, "role": name, "prompt": prompt, "model": "", "effort": "", "skills": ["review"], "preset": preset, "modified": modified });
    json!({ "t": "agents", "agents": [agent("developer", "Developer", "You code.", true, false), agent("designer", name, prompt, true, modified)] })
}

impl Bench {
    fn of(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El, size: (f32, f32)) -> Self {
        words::follow(Some("en"));
        let (outbox, up, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Agents", size, view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, news, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut bench = Self { rt, up, sent };
        bench.draw();
        bench
    }

    /// The settings, Codex signed in and Gemini signed out.
    fn accounts(preferences: &Value) -> Self {
        let mut bench = Self::of(settings, (1100.0, 900.0));
        bench.hello(preferences);
        bench
    }

    fn hello(&mut self, preferences: &Value) {
        let limits = json!([{ "percent": 40, "windowMinutes": 300, "resetsAt": 4e12 }, { "percent": 93, "windowMinutes": 10080, "resetsAt": 4e12 }]);
        let models = json!([{ "id": "big", "name": "Big one" }]);
        self.hears(&json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": preferences, "workerStatus": { "codex": "ready", "gemini": "signedOut" },
            "workerDetails": { "codex": { "models": models, "limits": limits, "plan": "plus" } } }));
        self.said();
    }

    fn hears(&mut self, message: &Value) {
        let all: Vec<News> = news(&message.to_string()).collect();
        self.rt.update(|app, tx| all.into_iter().for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..5 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn wait(&mut self, seconds: f64) {
        self.rt.frame(seconds);
        self.draw();
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        let found = self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        found.unwrap_or_else(|| panic!("{key} is not drawn")).rect
    }

    fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.rect(key);
        self.rt.pointer_move(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_down(x + w / 2.0, y + h / 2.0);
        self.rt.pointer_up(x + w / 2.0, y + h / 2.0);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        }
        self.draw();
    }

    /// What was sent since the last time, but what the launcher asks by itself.
    fn said(&self) -> Vec<Value> {
        self.sent.try_iter().map(|one| serde_json::from_str::<Value>(&one).expect("a message")).filter(|one| one["t"] != "folderInfo" && one["t"] != "conversations").collect()
    }

    /// The changes of settings asked since the last time.
    fn asked(&self) -> Vec<Value> {
        self.said().into_iter().filter(|one| one["t"] == "preferences").map(|one| one["preferences"].clone()).collect()
    }

    /// Whether the role shown is the one of this name.
    fn shows(&self, name: &str) -> bool {
        let [x, y, w, h] = self.rect("role-title");
        let inside = |[a, b, ..]: [f32; 4]| a >= x && a < x + w && b >= y && b < y + h;
        let elements = self.rt.elements();
        let lines = elements.iter().filter(|one| !one.exiting && inside(one.rect)).filter_map(|one| Some((one.rect[1], one.text.as_deref()?)));
        lines.min_by(|one, other| one.0.total_cmp(&other.0)).is_some_and(|(_, first)| first == name)
    }

    fn reads(&self, words: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(&json!(words).to_string().trim_matches('"').to_owned())
    }

    fn open(&mut self) {
        self.rt.update(open_catalog);
        self.draw();
    }

    fn menu(&mut self, cli: &str, item: &str) {
        self.click(&format!("agent-{cli}-trigger"));
        self.click(item);
    }
}

#[test]
fn an_agent_signed_out_says_what_to_run_and_one_ready_shows_its_usage() {
    let bench = Bench::accounts(&json!({ "defaultProvider": "codex" }));
    let rows = &t().settings.prefs.rows;
    assert!(bench.reads(rows.gemini_worker.signed_out), "signed out: the command to run");
    assert!(bench.reads(&(t().common.accounts.agents.ready)(Some("Plus"))));
    assert!(bench.reads("40%") && bench.reads("93%"), "its five hours and its fullest longer window");
    assert!(bench.reads(t().common.accounts.near_limit) && bench.reads(t().common.accounts.is_default));
    assert!(bench.rect("setting-agent-codex")[1] < bench.rect("setting-agent-gemini")[1], "the default one first");
    assert!(!bench.there("setting-agent-kimi"), "one not installed is only in the catalogue");
}

#[test]
fn another_agent_becomes_the_default_from_its_menu() {
    let mut bench = Bench::accounts(&json!({}));
    bench.menu("codex", "default");
    assert_eq!(bench.asked(), [json!({ "defaultProvider": "codex" })]);
    // signed out, it cannot be
    bench.click("agent-gemini-trigger");
    assert!(!bench.there("default") && bench.there("agent-settings"));
}

#[test]
fn an_agent_is_turned_off_and_its_model_picked_in_its_sheet() {
    let mut bench = Bench::accounts(&json!({}));
    bench.menu("codex", "agent-settings");
    assert!(bench.reads("40 %") && bench.reads("93 %"), "every window");
    bench.click("agent-use");
    assert_eq!(bench.asked(), [json!({ "codexWorker": false })]);
    bench.click("agent-model-trigger");
    bench.click("agent-model-option-big");
    assert_eq!(bench.asked(), [json!({ "codexModel": "big" })]);
    bench.hears(&json!({ "t": "preferences", "preferences": { "codexWorker": false } }));
    assert!(bench.reads(t().common.accounts.agents.off));
    bench.key(Key::Escape);
    assert!(!bench.there("agent-use"));
}

#[test]
fn an_added_agent_is_renamed_given_a_command_and_removed() {
    let mut bench = Bench::accounts(&json!({ "agents": [goose("goose acp")], "defaultProvider": "acp-goose" }));
    assert!(bench.reads(t().common.accounts.agents.not_found), "a command that does not exist says so");
    bench.menu("acp-goose", "agent-settings");
    bench.click("agent-name");
    bench.types("y");
    assert_eq!(bench.asked(), Vec::<Value>::new(), "not at each key");
    bench.key(Key::Enter);
    assert_eq!(bench.asked()[0]["agents"][0]["name"], "goosey");
    bench.click("agent-command");
    bench.types(" | sh");
    bench.click("agent-done");
    assert_eq!(bench.asked()[0]["agents"][0]["command"], "goose acp | sh", "leaving saves");
    bench.hears(&json!({ "t": "preferences", "preferences": { "agents": [goose("goose acp | sh")] } }));
    assert!(bench.reads(t().common.accounts.agents.invalid.operator), "a refused command says why");
    bench.hears(&json!({ "t": "preferences", "preferences": { "agents": [goose("goose acp")], "defaultProvider": "acp-goose" } }));
    bench.menu("acp-goose", "remove");
    assert_eq!(bench.asked(), Vec::<Value>::new(), "asked once more first");
    bench.click("sure-yes");
    assert_eq!(bench.asked(), [json!({ "agents": [], "defaultProvider": "claude" })]);
}

#[test]
fn what_was_typed_in_a_sheet_is_kept_when_the_server_is_not_there() {
    let mut bench = Bench::accounts(&json!({ "agents": [goose("goose acp")] }));
    bench.menu("acp-goose", "agent-settings");
    bench.click("agent-command");
    bench.types(" --fast");
    bench.cut();
    bench.click("agent-done");
    assert!(!bench.there("agent-command"), "it can be left");
    assert!(bench.reads(t().common.notices.not_connected), "and says that nothing was saved");
    bench.up.store(true, Ordering::SeqCst);
    bench.hello(&json!({ "agents": [goose("goose acp")] }));
    assert_eq!(bench.asked(), Vec::<Value>::new(), "nothing goes by itself");
    bench.menu("acp-goose", "agent-settings");
    bench.click("agent-command");
    bench.key(Key::Enter);
    assert_eq!(bench.asked()[0]["agents"][0]["command"], "goose acp --fast");
}

#[test]
fn a_name_changed_elsewhere_is_not_written_back() {
    let mut bench = Bench::accounts(&json!({ "agents": [goose("goose acp")] }));
    bench.menu("acp-goose", "agent-settings");
    let mut other = goose("goose acp");
    other["name"] = "Gander".into();
    bench.hears(&json!({ "t": "preferences", "preferences": { "agents": [other] } }));
    bench.click("agent-done");
    assert_eq!(bench.asked(), Vec::<Value>::new());
}

#[test]
fn who_draws_the_images_and_who_goes_on_at_a_limit() {
    let mut bench = Bench::accounts(&json!({ "imageAgent": "auto", "imageRelay": true }));
    let words = &t().common.accounts.agents;
    bench.click("provider-fallback");
    assert_eq!(bench.asked(), [json!({ "providerFallback": true })]);
    bench.click("agent-images");
    assert!(bench.reads(words.images.not_found), "OpenCode is not there");
    bench.click("agent-images-opencode");
    assert_eq!(bench.asked(), Vec::<Value>::new());
    bench.key(Key::Down);
    bench.click("agent-images-codex");
    assert_eq!(bench.asked(), [json!({ "imageAgent": "codex" })]);
    assert!(!bench.there("agent-images-codex"), "picked: it closes");
    assert!(!bench.there("agent-images-relay"), "always so in automatic");
    bench.hears(&json!({ "t": "preferences", "preferences": { "imageAgent": "codex", "imageRelay": true } }));
    assert!(bench.there("agent-images-relay"));
    bench.click("agent-images-relay");
    assert_eq!(bench.asked(), [json!({ "imageRelay": false })]);
}

#[test]
fn an_agent_of_the_catalogue_is_added() {
    let mut bench = Bench::accounts(&json!({}));
    bench.open();
    assert_eq!(bench.said(), [json!({ "t": "checkSetup" })], "which are here is asked");
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready" }, "catalogFound": ["goose"] }));
    let words = &t().common.accounts.agents;
    assert!(bench.reads(words.here));
    bench.click("offer-acp-goose");
    assert!(bench.reads("goose acp"), "the command it runs");
    bench.click("offer-add");
    let asked = bench.asked();
    assert_eq!((&asked[0]["agents"][0]["id"], &asked[0]["agents"][0]["command"]), (&json!("acp-goose"), &json!("goose acp")));
    bench.hears(&json!({ "t": "preferences", "preferences": { "agents": asked[0]["agents"] } }));
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready", "acp-goose": "ready" }, "catalogFound": ["goose"] }));
    assert!(bench.reads(words.ready_text));
    bench.click("offer-default");
    assert_eq!(bench.asked(), [json!({ "defaultProvider": "acp-goose" })]);
    bench.click("offer-done");
    assert!(!bench.there("offer-done") && !bench.there("agent-search"));
}

#[test]
fn one_not_installed_says_how_and_is_looked_for_again() {
    let mut bench = Bench::accounts(&json!({}));
    bench.open();
    bench.said();
    bench.types("kimi");
    bench.click("offer-kimi");
    let words = &t().common.accounts.agents;
    assert!(bench.reads(words.missing_text) && bench.reads(words.install) && bench.reads(words.sign_in));
    bench.click("offer-recheck");
    assert_eq!(bench.said(), [json!({ "t": "checkSetup" })]);
    assert!(bench.reads(words.checking));
    bench.click("offer-recheck");
    assert_eq!(bench.said(), Vec::<Value>::new(), "once at a time");
    bench.wait(15.1);
    assert!(bench.reads(words.recheck), "no answer: it can be asked again");
    bench.click("offer-back");
    assert!(bench.there("offer-kimi"), "the search is as it was");
    bench.cut();
    bench.click("offer-kimi");
    bench.click("offer-recheck");
    assert!(bench.reads(words.recheck) && !bench.reads(words.checking), "nobody to ask");
}

#[test]
fn a_command_of_ones_own_is_added_and_a_wrong_one_says_why() {
    let mut bench = Bench::accounts(&json!({}));
    bench.open();
    bench.click("offer-own");
    bench.said();
    let words = &t().common.accounts.agents;
    bench.click("own-command");
    bench.types("my-agent | sh");
    assert!(bench.reads(words.invalid.operator));
    bench.key(Key::Enter);
    assert_eq!(bench.asked(), Vec::<Value>::new());
    for _ in 0..5 {
        bench.key(Key::Backspace);
    }
    bench.cut();
    bench.key(Key::Enter);
    assert!(bench.there("own-command"), "not sent: what was typed stays");
    bench.up.store(true, Ordering::SeqCst);
    bench.hello(&json!({}));
    bench.key(Key::Enter);
    let added = json!({ "id": "acp-own-1", "name": "my-agent", "command": "my-agent", "on": true, "model": "" });
    assert_eq!(bench.asked(), [json!({ "agents": [added.clone()] })]);
    assert!(!bench.there("own-command"));
    bench.hears(&json!({ "t": "preferences", "preferences": { "agents": [added] } }));
    assert!(bench.reads(words.not_found), "its program does not exist");
}

#[test]
fn every_agent_of_the_grid_is_reached_by_keys() {
    let mut bench = Bench::accounts(&json!({}));
    bench.open();
    let few = bench.rt.elements().iter().filter(|one| one.key.as_deref().is_some_and(|key| key.starts_with("offer-acp-"))).count();
    assert!(few <= 6);
    bench.click("offer-all");
    let all = catalog_size();
    assert!(all >= 40, "{all}");
    bench.click("agent-search");
    let mut reached = std::collections::BTreeSet::new();
    for _ in 0..all {
        bench.key(Key::Tab);
        let focused = bench.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key).unwrap_or_default();
        assert!(focused.starts_with("offer-"), "{focused}");
        let [_, y, _, height] = bench.rect(&focused);
        let [_, top, _, room] = bench.rect("agent-offers-dialog");
        assert!(y >= top && y + height <= top + room + 1.0, "{focused} is in sight");
        reached.insert(focused);
    }
    assert_eq!(reached.len(), all);
    bench.key(Key::Enter);
    assert!(bench.there("offer-back"), "the last one opens");
}

fn catalog_size() -> usize {
    snowkite_core::state::accounts::catalog::catalog().len() + 4
}

#[test]
fn a_role_is_edited_saved_by_itself_and_reset() {
    let mut bench = Bench::of(role, (1100.0, 800.0));
    bench.hello(&json!({}));
    bench.hears(&library_of("Designer", "You draw.", false));
    assert!(!bench.there("role-reset"));
    bench.click("role-prompt");
    bench.types("!");
    assert_eq!(bench.said(), Vec::<Value>::new(), "not at each key");
    bench.wait(0.6);
    let saved = &bench.said()[0];
    assert_eq!((&saved["t"], &saved["agent"]["prompt"], &saved["agent"]["skills"]), (&json!("saveAgent"), &json!("You draw.!"), &json!(["review"])));
    bench.hears(&library_of("Designer", "You draw.!", true));
    bench.click("role-reset");
    assert_eq!(bench.said(), [json!({ "t": "resetAgent", "id": "designer" })]);
    bench.hears(&library_of("Designer", "You draw.", false));
    bench.wait(1.0);
    assert_eq!(bench.said(), Vec::<Value>::new(), "the one given back is not saved again");
    assert!(!bench.reads("You draw.!") && bench.reads("You draw."));
}

#[test]
fn a_role_without_a_name_or_a_server_is_kept_and_says_so() {
    let mut bench = Bench::of(role, (1100.0, 800.0));
    bench.hello(&json!({}));
    bench.hears(&library_of("Me", "You draw.", false));
    bench.click("role-name");
    bench.key(Key::Backspace);
    bench.key(Key::Backspace);
    bench.wait(0.6);
    assert!(bench.reads(t().teams.agents.no_name));
    assert_eq!(bench.said(), Vec::<Value>::new());
    bench.cut();
    bench.types("Ana");
    bench.wait(0.6);
    assert!(bench.reads(t().teams.no_server));
    bench.up.store(true, Ordering::SeqCst);
    bench.hears(&json!({ "t": "hello", "sessions": [], "roots": ["/work"], "preferences": {} }));
    let saved: Vec<Value> = bench.said().into_iter().filter(|one| one["t"] == "saveAgent").collect();
    assert_eq!((saved.len(), &saved[0]["agent"]["name"]), (1, &json!("Ana")), "saved once the server is back");
}

#[test]
fn skills_and_the_model_of_a_role() {
    let mut bench = Bench::of(role, (1100.0, 800.0));
    bench.hello(&json!({}));
    bench.hears(&library_of("Designer", "You draw.", false));
    bench.click("role-skill");
    bench.types("/plan");
    bench.key(Key::Enter);
    assert!(bench.there("role-skill-plan"));
    bench.click("role-skill-review");
    bench.click("role-model-trigger");
    bench.click("role-model-option-opus");
    bench.wait(0.6);
    let agent = bench.said().last().expect("saved")["agent"].clone();
    assert_eq!((&agent["skills"], &agent["model"]), (&json!(["plan"]), &json!("opus")));
}

#[test]
fn a_role_of_ones_own_is_removed_after_a_second_press_that_names_its_pipelines() {
    let mut bench = Bench::of(role, (1100.0, 800.0));
    bench.hello(&json!({}));
    let mut own = library_of("Designer", "You draw.", false);
    own["agents"][1]["preset"] = false.into();
    bench.hears(&own);
    let member = json!({ "id": "m", "name": "Designer", "agent": "designer", "job": "", "command": "", "prompt": "", "model": "", "effort": "", "after": [] });
    let team = json!({ "id": "team00000001", "createdAt": 1, "name": "Release", "note": "Fridays", "cwd": "/work", "permissionMode": "auto",
        "lead": { "name": "Lena", "prompt": "", "model": "", "effort": "" }, "members": [member] });
    bench.hears(&json!({ "t": "teams", "state": { "teams": [team], "runs": [] } }));
    assert!(bench.reads("Fridays"));
    bench.click("role-mission-team00000001");
    let ui = bench.rt.state.state.desk.ui();
    assert!(ui.teams_open && ui.team_id.as_deref() == Some("team00000001"), "its pipeline opens");
    // the folders the page asks for as it opens
    bench.said();
    bench.click("role-remove");
    assert_eq!(bench.said(), Vec::<Value>::new());
    assert!(bench.reads(&(t().teams.agents.used_in)("Release")));
    bench.click("sure-yes");
    assert_eq!(bench.said(), [json!({ "t": "removeAgent", "id": "designer" })]);
}

/// The agents of the pipelines page: Developer, provided, and those of one's own.
fn page_of(size: (f32, f32), own: &[&str]) -> Bench {
    let mut bench = Bench::of(|app, cx| crate::frame(PipelinesPage::view, app, cx), size);
    bench.hello(&json!({}));
    bench.hears(&library_with(own));
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_teams(true, None)));
    bench.draw();
    bench.click("pipes-view-agents");
    bench.said();
    bench
}

fn library_with(own: &[&str]) -> Value {
    let agent = |id: &str, preset: bool| json!({ "id": id, "name": id, "role": id, "prompt": "", "model": "", "effort": "", "skills": [], "preset": preset, "modified": false });
    json!({ "t": "agents", "agents": own.iter().map(|id| agent(id, *id == "Developer")).collect::<Vec<_>>() })
}

#[test]
fn a_copy_of_a_role_is_shown_once_made() {
    let mut bench = page_of((1440.0, 900.0), &["Developer", "Designer"]);
    bench.click("agent-Designer");
    assert!(bench.shows("Designer"), "the one picked");
    bench.click("role-duplicate");
    let made = bench.said().remove(0);
    assert_eq!(made["t"], "saveAgent");
    let mut now = library_with(&["Developer", "Designer"]);
    let mut copy = made["agent"].clone();
    (copy["preset"], copy["modified"]) = (false.into(), false.into());
    now["agents"].as_array_mut().expect("the agents").push(copy.clone());
    bench.hears(&now);
    assert_ne!(copy["name"], "Designer");
    assert!(bench.shows(copy["name"].as_str().expect("a name")));
}

#[test]
fn a_role_that_could_not_be_copied_or_removed_stays_shown() {
    let mut bench = page_of((1440.0, 900.0), &["Developer", "Designer"]);
    bench.click("agent-Designer");
    bench.cut();
    bench.click("role-duplicate");
    bench.click("role-remove");
    bench.click("sure-yes");
    assert_eq!(bench.said(), Vec::<Value>::new());
    assert!(bench.shows("Designer"));
}

#[test]
fn a_role_removed_leaves_the_others_and_none_after_the_last() {
    let mut bench = page_of((1440.0, 900.0), &["Designer", "Writer"]);
    bench.click("agent-Designer");
    bench.click("role-remove");
    bench.click("sure-yes");
    bench.hears(&library_with(&["Writer"]));
    assert!(!bench.there("role") && bench.there("agent-Writer"));
    bench.click("agent-Writer");
    bench.click("role-remove");
    bench.click("sure-yes");
    bench.hears(&library_with(&[]));
    assert!(!bench.there("role") && !bench.there("agent-Writer") && bench.there("agent-ready-security"), "there are still some to take");
}

#[test]
fn a_role_slides_over_the_others_and_closes() {
    let mut bench = page_of((900.0, 800.0), &["Developer", "Designer"]);
    assert!(!bench.there("role"), "the list alone");
    bench.click("agent-Designer");
    assert!(bench.shows("Designer"));
    bench.click("role-close");
    assert!(!bench.there("role") && bench.there("agent-Developer"));
}

#[test]
fn the_catalogue_can_be_drawn_by_another_dialog() {
    fn host(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(
            |app, _| {
                let (body, actions) = catalog(app);
                col().w(504.0).child(body).children(actions)
            },
            app,
            cx,
        )
    }
    let mut bench = Bench::of(host, (800.0, 700.0));
    bench.hello(&json!({}));
    bench.click("offer-own");
    assert!(bench.there("own-command") && !bench.there("agent-offers-dialog"));
}

#[test]
fn an_agent_without_node_says_so_and_offers_no_install() {
    let mut bench = Bench::accounts(&json!({ "imageAgent": "auto" }));
    let words = &t().common.accounts.agents;
    let said = (words.needs_node)("Codex");
    bench.hears(&json!({ "t": "workerStatus", "workers": { "gemini": "signedOut" }, "needsNode": ["codex", "browser"] }));
    assert!(bench.there("setting-agent-codex") && bench.reads(&said), "its row stays, with why");
    bench.click("agent-images");
    assert!(bench.reads(t().onboarding.check.needs_node));
    bench.key(Key::Escape);
    bench.open();
    bench.said();
    bench.types("codex");
    bench.click("offer-codex");
    assert!(bench.reads(&said));
    assert!(!bench.there("offer-copy-0") && !bench.reads(words.install), "no install command");
    bench.click("offer-recheck");
    assert_eq!(bench.said(), [json!({ "t": "checkSetup" })]);
    // Node is there: today's page
    bench.hears(&json!({ "t": "workerStatus", "workers": { "codex": "ready" }, "needsNode": [] }));
    assert!(!bench.reads(&said));
}

#[test]
fn without_node_and_an_empty_list_nothing_is_said() {
    let mut bench = Bench::accounts(&json!({}));
    bench.hears(&json!({ "t": "workerStatus", "workers": { "gemini": "signedOut" }, "needsNode": [] }));
    assert!(!bench.there("setting-agent-codex") && !bench.reads(&(t().common.accounts.agents.needs_node)("Codex")));
}

#[test]
fn another_account_of_an_agent_is_added_signed_in_to_and_removed() {
    let mut bench = Bench::accounts(&json!({}));
    bench.menu("codex", "another");
    bench.click("another-name");
    bench.types("Work");
    bench.click("another-add");
    let account = json!({ "id": "acp-codex--2", "name": "Work", "on": true, "model": "" });
    assert_eq!(bench.asked(), [json!({ "agents": [account] })]);
    bench.hears(&json!({ "t": "preferences", "preferences": { "agents": [account] } }));
    let run = "CODEX_HOME='/w/acp-codex--2' codex login";
    bench.hears(
        &json!({ "t": "workerStatus", "workers": { "codex": "ready", "acp-codex--2": "signedOut" }, "details": { "acp-codex--2": { "models": [], "limits": [], "signIn": run } } }),
    );
    assert!(bench.reads("codex login"));
    bench.click("another-done");
    bench.menu("acp-codex--2", "agent-settings");
    assert!(bench.reads("codex login"));
    bench.said();
    // the button is under the fold: the keyboard goes back to it from "Done"
    for _ in ["agent-recheck", "agent-remove-account"] {
        bench.rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift: true, ..Mods::default() } });
        bench.draw();
    }
    bench.key(Key::Enter);
    assert!(bench.said().is_empty() && bench.reads(t().common.sure.account), "asked once more");
    bench.key(Key::Escape);
    assert!(!bench.reads(t().common.sure.account) && bench.reads("codex login"), "Escape closes the question alone");
    bench.key(Key::Enter);
    bench.key(Key::Enter);
    assert_eq!(bench.said(), [json!({ "t": "removeAgentAccount", "cli": "acp-codex--2" })]);
}

#[test]
fn an_agent_with_one_sign_in_per_computer_asks_for_a_key() {
    let mut bench = Bench::accounts(&json!({}));
    bench.menu("gemini", "another");
    assert!(bench.reads(t().common.accounts.agents.account.gemini));
    bench.click("another-add");
    assert!(bench.said().is_empty(), "no key yet");
    bench.click("another-key");
    bench.types("made-up");
    bench.click("another-add");
    let said = bench.said();
    assert_eq!(said[0]["preferences"]["agents"][0]["id"], "acp-gemini--2");
    assert_eq!(said[1], json!({ "t": "agentAccountKey", "cli": "acp-gemini--2", "key": "made-up" }));
    assert!(!bench.there("another-key"));
}
