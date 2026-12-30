//! Each function and event of the kit (public/mod-kit/kit.js), as the window takes it.

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::*;
use crate::protocol::{CostReport, Mod, ModService, TeamsState, TriggersState};
use crate::rules::mods::{MAX_MOD_CALL, MOD_ACTED};
use crate::state::workspace::Notice;
use crate::state::workspace::testing::{connected, hear, notices};
use crate::state::{Effects, State};
use crate::words::t;

const ID: &str = "sales";

fn manifest() -> Mod {
    serde_json::from_value(json!({
        "id": ID, "name": "Sales", "url": "http://sales.localhost:5001/mods/k3y/sales/", "version": 7,
        "trigger": "trig1", "pipeline": "ticket01", "opened": true,
    }))
    .unwrap()
}

/// A connected window with one page of the mod open, and what the other pieces would give it.
struct Window {
    state: State,
    teams: TeamsState,
    triggers: TriggersState,
    costs: Option<CostReport>,
    /// how many times the user connected a mod
    connections: u64,
    now: f64,
    key: u64,
}

fn triggers(runs: Value, enabled: bool) -> TriggersState {
    serde_json::from_value(json!({
        "triggers": [{ "id": "trig1", "name": "Nightly", "enabled": enabled }, { "id": "other", "name": "Other", "enabled": true }],
        "runs": runs,
    }))
    .unwrap()
}

fn window_on(mod_: Mod) -> Window {
    let mut state = connected();
    let key = state.workspace.pages.open(&mod_);
    let teams = serde_json::from_value(json!({ "teams": [{ "id": "ticket01", "name": "Ticket" }] })).unwrap();
    Window { state, teams, triggers: triggers(json!([]), true), costs: None, connections: 0, now: 1_000_000.0, key }
}

fn window() -> Window {
    window_on(manifest())
}

impl Window {
    fn page(&self) -> &Page {
        self.state.workspace.pages.get(self.key).unwrap()
    }

    fn with(&mut self, act: impl FnOnce(&mut Page, &Around, &mut Effects)) -> Effects {
        let mut effects = Effects::default();
        let zone = TimeZone::UTC;
        let around = Around {
            store: &self.state.store,
            teams: &self.teams,
            triggers: &self.triggers,
            costs: self.costs.as_ref(),
            connections: self.connections,
            zone: &zone,
            now: self.now,
        };
        act(self.state.workspace.pages.get_mut(self.key).unwrap(), &around, &mut effects);
        effects
    }

    /// The kit says this: `say` posts `{ openSpace: kind, kind, … }`.
    fn says(&mut self, mut message: Value) -> Effects {
        message["openSpace"] = message["kind"].clone();
        self.with(|page, around, effects| page.heard(&message.to_string(), around, effects))
    }

    /// What the page is told since last looked at.
    fn told(&mut self) -> Vec<Value> {
        self.state.workspace.pages.get_mut(self.key).unwrap().take_posts()
    }

    fn wishes(&mut self) -> Vec<Wish> {
        self.state.workspace.pages.get_mut(self.key).unwrap().take_wishes()
    }

    fn server(&mut self, message: Value) -> Effects {
        hear(&mut self.state, message)
    }

    fn tick(&mut self, at: f64) -> Effects {
        self.now = at;
        self.with(|page, around, effects| page.tick(around, true, effects))
    }

    fn refresh(&mut self) -> Effects {
        self.with(|page, around, effects| page.refresh_now(around, effects))
    }

    fn answer(&mut self, yes: bool) -> Effects {
        let mut effects = Effects::default();
        self.state.workspace.pages.get_mut(self.key).unwrap().answer(yes, &self.state.store, &mut effects);
        effects
    }
}

fn kinds(posts: &[Value]) -> Vec<&str> {
    posts.iter().filter_map(|post| post["openSpace"].as_str()).collect()
}

#[test]
fn watch_hands_over_the_data_asked_for_and_again_when_it_changes() {
    let mut window = window();
    window.says(json!({ "kind": "watch", "name": "sessions" }));
    let posts = window.told();
    assert_eq!((kinds(&posts), posts[0]["name"].as_str()), (vec!["data"], Some("sessions")));
    assert_eq!(posts[0]["value"][0]["id"], "here");
    window.says(json!({ "kind": "watch", "name": "sessions" }));
    assert!(window.told().is_empty(), "told once when asked twice");
    window.with(|page, around, effects| page.changed_data(ModData::Sessions, around, effects));
    assert_eq!(window.told().len(), 1);
    window.with(|page, around, effects| page.changed_data(ModData::Quota, around, effects));
    assert!(window.told().is_empty(), "what it does not watch is not told");
    window.says(json!({ "kind": "unwatch", "name": "sessions" }));
    window.with(|page, around, effects| page.changed_data(ModData::Sessions, around, effects));
    assert!(window.told().is_empty());
}

#[test]
fn watch_gives_the_quota_the_costs_and_the_pipeline_of_the_manifest() {
    let mut window = window();
    let effects = window.says(json!({ "kind": "watch", "name": "costs" }));
    assert_eq!(effects.send, [json!({ "t": "costs" })], "the costs are asked for");
    assert_eq!(window.told()[0]["value"], Value::Null);
    window.says(json!({ "kind": "watch", "name": "quota" }));
    window.says(json!({ "kind": "watch", "name": "pipeline" }));
    let posts = window.told();
    assert_eq!(posts[0]["value"], Value::Null);
    assert_eq!(posts[1]["value"]["name"], "Ticket");
}

#[test]
fn watch_of_what_a_mod_may_not_have_is_refused() {
    let mut window = window();
    for name in [json!("secrets"), json!("preferences"), json!("__proto__"), json!(1), Value::Null] {
        let effects = window.says(json!({ "kind": "watch", "name": name }));
        assert!(window.told().is_empty() && effects.send.is_empty(), "{name}");
    }
}

#[test]
fn the_costs_watched_are_asked_again_at_most_every_minute() {
    let mut window = window();
    assert_eq!(window.says(json!({ "kind": "watch", "name": "costs" })).send.len(), 1);
    window.says(json!({ "kind": "unwatch", "name": "costs" }));
    assert!(window.says(json!({ "kind": "watch", "name": "costs" })).send.is_empty(), "asked a moment ago");
    assert!(window.tick(1_030_000.0).send.is_empty());
    assert_eq!(window.tick(1_060_001.0).send, [json!({ "t": "costs" })]);
    window.says(json!({ "kind": "unwatch", "name": "costs" }));
    assert!(window.tick(1_200_000.0).send.is_empty(), "nobody watches them");
}

#[test]
fn env_asks_the_server_and_hands_its_answer_to_the_page_that_asked() {
    let mut window = window();
    let effects = window.says(json!({ "kind": "env" }));
    assert_eq!(effects.send, [json!({ "t": "modEnv", "id": ID })]);
    window.server(json!({ "t": "modEnv", "id": "another", "env": { "KEY": "v" } }));
    assert!(window.told().is_empty());
    window.server(json!({ "t": "modEnv", "id": ID, "env": { "KEY": "v" } }));
    assert_eq!(window.told(), [json!({ "openSpace": "env", "env": { "KEY": "v" } })]);
    window.server(json!({ "t": "modEnv", "id": ID, "env": { "KEY": "v" } }));
    assert!(window.told().is_empty(), "variables nobody waits for reach no page");
}

#[test]
fn store_get_and_set_go_to_the_server_under_the_mods_own_id() {
    let mut window = window();
    let got = window.says(json!({ "kind": "store-get", "name": "best-score" }));
    assert_eq!(got.send, [json!({ "t": "modStoreGet", "id": ID, "name": "best-score" })]);
    let set = window.says(json!({ "kind": "store-set", "name": "best_score", "value": { "n": 3 } }));
    assert_eq!(set.send, [json!({ "t": "modStoreSet", "id": ID, "name": "best_score", "value": { "n": 3 } })]);
    let cleared = window.says(json!({ "kind": "store-set", "name": "a", "value": null }));
    assert_eq!(cleared.send, [json!({ "t": "modStoreSet", "id": ID, "name": "a", "value": null })]);
}

#[test]
fn store_refuses_a_name_it_does_not_take() {
    let mut window = window();
    let long = "a".repeat(65);
    for name in [json!(""), json!("../x"), json!("a.b"), json!("é"), json!(long), json!(3), Value::Null] {
        for kind in ["store-get", "store-set"] {
            assert!(window.says(json!({ "kind": kind, "name": name, "value": 1 })).send.is_empty(), "{kind} {name}");
        }
    }
    assert!(window.says(json!({ "kind": "store-set", "name": "a" })).send.is_empty(), "no value at all");
}

#[test]
fn a_value_saved_for_the_mod_reaches_its_pages() {
    let mut window = window();
    window.server(json!({ "t": "modStore", "id": "another", "name": "a", "value": 1 }));
    assert!(window.told().is_empty());
    window.server(json!({ "t": "modStore", "id": ID, "name": "a", "value": [1] }));
    assert_eq!(window.told(), [json!({ "openSpace": "store", "name": "a", "value": [1] })]);
}

#[test]
fn run_trigger_asks_the_user_then_starts_the_trigger_of_the_manifest_only() {
    let mut window = window();
    let effects = window.says(json!({ "kind": "run-trigger", "id": "other" }));
    assert!(effects.send.is_empty(), "nothing runs before the user says yes");
    let question = window.page().question().unwrap();
    assert_eq!((question.kind, question.id.as_str(), question.name.as_str()), (QuestionKind::Trigger, "trig1", "Nightly"));
    assert_eq!(window.answer(true).send, [json!({ "t": "runTrigger", "id": "trig1" })]);
    assert!(window.page().question().is_none());
    window.says(json!({ "kind": "run-trigger" }));
    assert!(window.answer(false).send.is_empty());
    assert!(window.page().question().is_none());
}

#[test]
fn run_trigger_is_refused_when_the_manifest_names_none_or_it_is_off() {
    let mut window = window_on(Mod { trigger: None, ..manifest() });
    window.says(json!({ "kind": "run-trigger" }));
    assert!(window.page().question().is_none());
    let mut off = self::window();
    off.triggers = triggers(json!([]), false);
    off.says(json!({ "kind": "run-trigger" }));
    assert!(off.page().question().is_none());
}

#[test]
fn launch_pipeline_shows_the_task_before_the_yes() {
    let mut window = window();
    window.says(json!({ "kind": "launch-pipeline", "task": "  fix it \n" }));
    let question = window.page().question().unwrap();
    assert_eq!((question.kind, question.name.as_str(), question.task.as_str()), (QuestionKind::Pipeline, "Ticket", "fix it"));
    assert_eq!(window.answer(true).send, [json!({ "t": "launchTeam", "id": "ticket01", "task": "fix it" })]);
    window.says(json!({ "kind": "launch-pipeline", "task": "x".repeat(30_000) }));
    assert_eq!(window.page().question().unwrap().task.len(), 20_000);
}

#[test]
fn launch_pipeline_is_refused_without_a_task_a_pipeline_or_the_right() {
    let mut window = window();
    for task in [json!("   "), json!(""), json!(3), Value::Null] {
        window.says(json!({ "kind": "launch-pipeline", "task": task }));
        assert!(window.page().question().is_none(), "{task}");
    }
    let mut unnamed = window_on(Mod { pipeline: Some("gone0000".into()), ..manifest() });
    unnamed.says(json!({ "kind": "launch-pipeline", "task": "go" }));
    assert!(unnamed.page().question().is_none());
    window.server(json!({ "t": "deviceScope", "scope": { "messages": ["runTrigger"], "preferences": [], "full": false } }));
    window.says(json!({ "kind": "launch-pipeline", "task": "go" }));
    assert!(window.page().question().is_none(), "a linked phone that may not launch");
}

#[test]
fn a_linked_phone_that_may_not_read_variables_or_store_is_left_without_a_word() {
    let mut window = window();
    window.server(json!({ "t": "deviceScope", "scope": { "messages": [], "preferences": [], "full": false } }));
    for message in [json!({ "kind": "env" }), json!({ "kind": "store-get", "name": "a" }), json!({ "kind": "store-set", "name": "a", "value": 1 })] {
        let effects = window.says(message);
        assert!(effects.send.is_empty() && notices(&effects).is_empty());
    }
}

#[test]
fn what_is_asked_while_the_server_is_gone_is_said_not_to_have_left() {
    let mut window = window();
    window.state.lost();
    let effects = window.says(json!({ "kind": "store-set", "name": "a", "value": 1 }));
    assert_eq!(notices(&effects), [Notice::NotConnected]);
    assert!(effects.send.is_empty());
}

#[test]
fn on_refresh_makes_the_button_tell_the_page_instead_of_loading_it_again() {
    let mut window = window();
    window.says(json!({ "kind": "refreshable", "on": true, "replies": true }));
    window.refresh();
    assert_eq!(kinds(&window.told()), ["refresh"]);
    assert_eq!(window.page().load(), (7, 0));
    window.says(json!({ "kind": "refreshed" }));
    assert!(window.page().refreshing(), "seen at least 600 ms");
    window.tick(1_000_599.0);
    assert!(window.page().refreshing());
    window.tick(1_000_600.0);
    assert!(!window.page().refreshing());
}

#[test]
fn a_page_that_never_says_it_refreshed_stops_the_button_after_ten_seconds() {
    let mut window = window();
    window.says(json!({ "kind": "refreshable", "on": true, "replies": true }));
    window.refresh();
    assert!(window.refresh().changes.is_empty(), "one refresh at a time");
    window.tick(1_009_999.0);
    assert!(window.page().refreshing());
    window.tick(1_010_000.0);
    assert!(!window.page().refreshing());
}

#[test]
fn a_page_that_stops_refreshing_itself_is_loaded_again() {
    let mut window = window();
    window.says(json!({ "kind": "refreshable", "on": true }));
    window.refresh();
    window.tick(1_000_600.0);
    assert!(!window.page().refreshing(), "it does not say when it is done: a moment is enough");
    window.says(json!({ "kind": "refreshable", "on": false }));
    window.told();
    window.refresh();
    assert_eq!(window.page().load(), (7, 1));
    assert!(window.told().is_empty());
    window.with(|page, around, effects| page.loaded(around.now, effects));
    window.tick(1_002_000.0);
    assert!(!window.page().refreshing());
}

#[test]
fn a_page_loaded_again_is_told_nothing_it_has_not_asked_for_again() {
    let mut window = window();
    window.says(json!({ "kind": "watch", "name": "sessions" }));
    window.says(json!({ "kind": "env" }));
    window.told();
    window.server(json!({ "t": "mods", "mods": [{ "id": ID, "name": "Sales", "url": "http://sales.localhost:5001/mods/k3y/sales/", "version": 8 }] }));
    assert_eq!(window.page().load().0, 8);
    window.server(json!({ "t": "modEnv", "id": ID, "env": { "KEY": "v" } }));
    window.with(|page, around, effects| page.changed_data(ModData::Sessions, around, effects));
    assert!(window.told().is_empty());
}

#[test]
fn a_question_goes_once_the_mod_names_something_else() {
    let mut window = window();
    window.says(json!({ "kind": "run-trigger" }));
    window.server(json!({ "t": "mods", "mods": [{ "id": ID, "name": "Sales", "trigger": "other", "version": 8 }] }));
    assert!(window.page().question().is_none());
}

#[test]
fn a_refresh_that_runs_a_trigger_turns_while_its_run_works() {
    let mut window = window_on(Mod { refresh_trigger: Some("trig1".into()), ..manifest() });
    assert_eq!(window.refresh().send, [json!({ "t": "runTrigger", "id": "trig1" })]);
    let run = |outcome: &str| json!([{ "id": "r1", "triggerId": "trig1", "source": "manual", "at": 1_000_100.0, "outcome": outcome, "sessionId": "here" }]);
    window.triggers = triggers(run("queued"), true);
    window.tick(1_000_200.0);
    assert!(window.page().refreshing());
    window.triggers = triggers(run("started"), true);
    window.server(json!({ "t": "session", "session": { "id": "here", "name": "here", "state": "work" } }));
    window.tick(1_000_300.0);
    assert!(window.page().refreshing());
    window.server(json!({ "t": "session", "session": { "id": "here", "name": "here", "state": "wait" } }));
    window.tick(1_000_400.0);
    assert!(!window.page().refreshing());
    assert_eq!(window.page().load(), (7, 1), "the page loads again once the run is over");
}

#[test]
fn a_run_that_never_shows_stops_the_button_after_half_an_hour() {
    let mut window = window_on(Mod { refresh_trigger: Some("trig1".into()), ..manifest() });
    window.refresh();
    window.tick(1_000_000.0 + 30.0 * 60_000.0 - 1.0);
    assert!(window.page().refreshing());
    window.tick(1_000_000.0 + 30.0 * 60_000.0);
    assert!(!window.page().refreshing());
}

#[test]
fn a_refresh_trigger_that_could_not_be_asked_does_not_turn() {
    let mut window = window_on(Mod { refresh_trigger: Some("trig1".into()), ..manifest() });
    window.state.lost();
    let effects = window.refresh();
    assert_eq!(notices(&effects), [Notice::NotConnected]);
    assert!(!window.page().refreshing());
}

#[test]
fn the_pace_of_its_settings_refreshes_a_shown_page() {
    let mut window = window_on(Mod { refresh: 60, ..manifest() });
    window.tick(1_000_000.0);
    window.tick(1_059_999.0);
    assert_eq!(window.page().load().1, 0);
    window.tick(1_060_000.0);
    assert_eq!(window.page().load().1, 1);
    window.now = 1_300_000.0;
    window.with(|page, around, effects| page.tick(around, false, effects));
    assert_eq!(window.page().load().1, 1, "not while out of sight");
    assert_eq!(window.page().due_at(), None);
}

#[test]
fn the_theme_is_told_once_the_kit_is_ready_and_again_when_it_changes() {
    let mut window = window();
    let theme = |dark| crate::state::workspace::modview::theme(dark);
    window.with(|page, _, effects| page.set_theme(theme(true), effects));
    assert!(window.told().is_empty(), "nobody listens yet");
    window.says(json!({ "kind": "ready" }));
    assert_eq!(window.told(), [theme(true)]);
    window.with(|page, _, effects| page.set_theme(theme(true), effects));
    assert!(window.told().is_empty());
    window.with(|page, _, effects| page.set_theme(theme(false), effects));
    assert_eq!(window.told(), [theme(false)]);
    window.says(json!({ "kind": "ready" }));
    assert_eq!(window.told(), [theme(false)], "a page that says it again is told again");
}

#[test]
fn size_fits_the_window_and_escape_and_unknown_words_change_nothing() {
    let mut window = window();
    window.says(json!({ "kind": "size", "height": 212.4 }));
    assert_eq!(window.page().fit(), Some(212.0));
    for message in [
        json!({ "kind": "size", "height": "tall" }),
        json!({ "kind": "size", "height": -1 }),
        json!({ "kind": "escape" }),
        json!({ "kind": "send", "text": "rm" }),
        json!({ "kind": "preferences" }),
        json!({ "kind": "writeFile" }),
    ] {
        let effects = window.says(message.clone());
        assert!(effects.send.is_empty() && effects.changes.is_empty() && window.told().is_empty(), "{message}");
    }
    assert_eq!(window.page().fit(), Some(212.0));
}

#[test]
fn a_mod_seen_for_the_first_time_is_told_to_the_server() {
    let mut window = window_on(Mod { unread: true, ..manifest() });
    let mut effects = Effects::default();
    window.state.workspace.pages.get_mut(window.key).unwrap().see(&window.state.store, &mut effects);
    assert_eq!(effects.send, [json!({ "t": "modSeen", "id": ID })]);
    let mut seen = self::window();
    let mut effects = Effects::default();
    seen.state.workspace.pages.get_mut(seen.key).unwrap().see(&seen.state.store, &mut effects);
    assert!(effects.send.is_empty());
}

#[test]
fn a_closed_page_is_told_nothing_more() {
    let mut window = window();
    window.says(json!({ "kind": "env" }));
    window.state.workspace.pages.close(window.key);
    let effects = window.server(json!({ "t": "modEnv", "id": ID, "env": { "KEY": "v" } }));
    assert!(effects.changes.is_empty() && window.state.workspace.pages.get(window.key).is_none());
}

#[test]
fn a_page_is_at_the_address_of_its_version() {
    assert_eq!(window().page().address(), "http://sales.localhost:5001/mods/k3y/sales/?v=7");
}

// ---- the service it works with

fn with_service(uses: Option<&str>) -> Mod {
    Mod { connection: Some(ModService::Jira), connected: true, uses: uses.map(str::to_owned), opened: true, ..manifest() }
}

/// The page calls, and the server is told: the number it knows the call by.
fn calls(window: &mut Window, call: &str) -> String {
    let sent = window.says(json!({ "kind": "call", "call": call, "operation": "tickets", "args": { "mine": true } })).send;
    assert_eq!((sent.len(), &sent[0]["t"], &sent[0]["id"]), (1, &json!("modCall"), &json!(ID)));
    assert_eq!((&sent[0]["operation"], &sent[0]["args"]), (&json!("tickets"), &json!({ "mine": true })));
    sent[0]["call"].as_str().expect("a number").to_owned()
}

fn refused(reason: &str, call: &str) -> Value {
    json!({ "openSpace": "answer", "call": call, "answer": { "ok": false, "reason": reason, "message": t().mods.call_refused, "value": null, "fields": null } })
}

/// gives each answer to the call that waits for it, once
#[test]
fn each_answer_goes_to_the_call_that_waits_for_it_once() {
    let mut window = window_on(with_service(Some("one")));
    let (first, second) = (calls(&mut window, "1"), calls(&mut window, "2"));
    assert_ne!(first, second);
    for call in ["1", "another", &second, &second] {
        window.server(json!({ "t": "modAnswer", "call": call, "answer": { "ok": true, "value": [7] } }));
    }
    let told = window.told();
    assert_eq!((told.len(), &told[0]["openSpace"], &told[0]["call"]), (1, &json!("answer"), &json!("2")));
    assert_eq!((&told[0]["answer"]["ok"], &told[0]["answer"]["value"]), (&json!(true), &json!([7])));
    let no = json!({ "ok": false, "reason": "failed", "message": "Pick a type", "fields": [{ "id": "type" }] });
    window.server(json!({ "t": "modAnswer", "call": first, "answer": no }));
    let told = window.told();
    assert_eq!((&told[0]["call"], &told[0]["answer"]["message"], &told[0]["answer"]["fields"][0]["id"]), (&json!("1"), &json!("Pick a type"), &json!("type")));
}

#[test]
fn an_answer_reaches_the_page_that_asked_and_none_once_it_is_gone() {
    let mut window = window_on(with_service(Some("one")));
    let beside = window.state.workspace.pages.open(&with_service(Some("one")));
    let asked = calls(&mut window, "1");
    let answer = |call: &str| json!({ "t": "modAnswer", "call": call, "answer": { "ok": true, "value": 1 } });
    window.server(answer(&asked));
    assert_eq!(window.told().len(), 1);
    assert!(window.state.workspace.pages.get_mut(beside).unwrap().take_posts().is_empty(), "the same mod in another window");

    // loaded again, it is another page
    let asked = calls(&mut window, "2");
    window.refresh();
    window.server(answer(&asked));
    assert!(window.told().is_empty());

    let asked = calls(&mut window, "3");
    window.state.workspace.pages.close(window.key);
    let effects = window.server(answer(&asked));
    assert!(effects.changes.is_empty() && window.state.workspace.pages.get_mut(beside).unwrap().take_posts().is_empty());
}

#[test]
fn a_call_that_may_not_be_made_is_refused_with_its_reason() {
    let mut window = window_on(with_service(None));
    let call = |operation: Value, args: Value| json!({ "kind": "call", "call": "1", "operation": operation, "args": args });
    let long = "a".repeat(65);
    for operation in [json!("../x"), json!("https://example.com"), json!(""), json!(long), json!(3), Value::Null] {
        assert!(window.says(call(operation.clone(), json!({}))).send.is_empty(), "{operation}");
        assert_eq!(window.told(), [refused("failed", "1")]);
    }
    let effects = window.says(call(json!("tickets"), json!({ "text": "x".repeat(1024 * 1024) })));
    assert!(effects.send.is_empty() && window.told() == [refused("failed", "1")], "too large");
    // counted as JavaScript does: 128 KiB, its braces and its name included
    let most = |over: usize| json!({ "a": "é".repeat(MAX_MOD_CALL - 8 + over) });
    assert_eq!(window.says(call(json!("tickets"), most(0))).send.len(), 1);
    assert!(window.says(call(json!("tickets"), most(1))).send.is_empty());
    window.told();

    // a call that cannot be answered is none
    for number in [json!("a b"), json!(1), Value::Null] {
        assert!(window.says(json!({ "kind": "call", "call": number, "operation": "tickets" })).send.is_empty());
    }
    assert!(window.told().is_empty());
}

#[test]
fn a_page_calls_for_its_own_mod_only_and_names_no_account() {
    let mut window = window_on(with_service(Some("one")));
    let sent = window.says(json!({ "kind": "call", "call": "1", "operation": "tickets", "id": "another", "mod": "another", "connection": "two" })).send;
    let mut keys: Vec<&String> = sent[0].as_object().unwrap().keys().collect();
    keys.sort_unstable();
    assert_eq!((&sent[0]["id"], &sent[0]["args"]), (&json!(ID), &json!({})));
    assert_eq!(keys, ["args", "call", "id", "operation", "t"]);
}

#[test]
fn a_call_the_server_cannot_answer_any_more_is_refused() {
    let mut window = window_on(with_service(Some("one")));
    calls(&mut window, "1");
    window.state.lost();
    window.tick(1_000_001.0);
    assert_eq!(window.told(), [refused("failed", "1")], "it may have been done: not said to be disconnected");
    window.says(json!({ "kind": "call", "call": "2", "operation": "tickets" }));
    assert_eq!(window.told(), [refused("disconnected", "2")], "it never left");

    // back before the page had its turn: the server that was asked is gone all the same
    let mut window = window_on(with_service(Some("one")));
    calls(&mut window, "1");
    window.state.lost();
    window.server(json!({ "t": "hello", "sessions": [] }));
    assert_eq!(window.told(), [refused("failed", "1")]);
}

#[test]
fn a_linked_phone_that_may_not_call_is_told_so_and_nothing_is_said() {
    let mut window = window_on(with_service(Some("one")));
    window.server(json!({ "t": "deviceScope", "scope": { "messages": [], "preferences": [], "full": false } }));
    let effects = window.says(json!({ "kind": "call", "call": "1", "operation": "tickets" }));
    assert!(effects.send.is_empty() && notices(&effects).is_empty());
    assert_eq!(window.told(), [refused("disconnected", "1")]);
    window.says(json!({ "kind": "connect" }));
    window.says(json!({ "kind": "draft-session", "text": "go" }));
    assert!(window.wishes().is_empty());
}

#[test]
fn connect_and_draft_session_are_left_to_the_window() {
    let draft = |text: String, folder: Option<String>| Wish::Draft { text, ticket: None, folder };
    let mut window = window_on(with_service(None));
    window.says(json!({ "kind": "connect", "id": "another" }));
    window.says(json!({ "kind": "draft-session", "text": "  look at PROJ-3 \n" }));
    assert_eq!(window.wishes(), [Wish::Connect, draft("look at PROJ-3".into(), None)]);
    assert!(window.wishes().is_empty(), "once");
    window.says(json!({ "kind": "draft-session", "text": "x".repeat(5000) }));
    assert_eq!(window.wishes(), [draft("x".repeat(4000), None)]);
    for text in [json!("   "), json!(3), Value::Null] {
        window.says(json!({ "kind": "draft-session", "text": text }));
    }
    window.says(json!({ "kind": "draft-session", "text": "go", "folder": "/w/shop" }));
    assert_eq!(window.wishes(), [draft("go".into(), Some("/w/shop".into()))]);
    let mut alone = self::window();
    alone.says(json!({ "kind": "connect" }));
    assert!(window.wishes().is_empty() && alone.wishes().is_empty(), "a mod that works with no service has nothing to connect");
}

#[test]
fn a_page_shows_a_session_that_is_there_and_no_other() {
    let mut window = window_on(with_service(None));
    window.server(json!({ "t": "session", "session": { "id": "a", "name": "A", "state": "wait", "cwd": "/w" } }));
    window.says(json!({ "kind": "open-session", "id": "gone" }));
    window.says(json!({ "kind": "open-session", "id": "a" }));
    assert_eq!(window.wishes(), [Wish::Show("a".into())]);
}

#[test]
fn watch_connection_says_what_stands_between_the_mod_and_its_service() {
    let mut window = window_on(with_service(Some("one")));
    let says = json!({ "kind": "watch", "name": "connection" });
    window.says(says.clone());
    let value = json!({ "service": "jira", "connected": true, "problem": null, "through": "account", "at": "0 one" });
    assert_eq!(window.told(), [json!({ "openSpace": "data", "name": "connection", "value": value })]);
    let changed = |window: &mut Window| window.with(|page, around, effects| page.changed_data(ModData::Connection, around, effects));
    changed(&mut window);
    assert!(window.told().is_empty(), "nothing about it changed");

    // another account, then a key given again: each is a new connection
    let listed = |more: Value| {
        let mut one = serde_json::to_value(with_service(None)).unwrap();
        more.as_object().unwrap().iter().for_each(|(key, value)| one[key] = value.clone());
        json!({ "t": "mods", "mods": [one] })
    };
    window.server(listed(json!({ "uses": "two" })));
    changed(&mut window);
    assert_eq!(window.told()[0]["value"]["at"], "0 two");
    window.connections = 1;
    changed(&mut window);
    assert_eq!(window.told()[0]["value"]["at"], "1 two");
    window.server(listed(json!({ "connected": false })));
    changed(&mut window);
    let told = window.told();
    assert_eq!((&told[0]["value"]["connected"], &told[0]["value"]["problem"]), (&json!(false), &json!("connect")));
}

#[test]
fn an_agent_that_acted_through_the_mod_has_its_pages_refresh() {
    let mut window = window_on(with_service(Some("one")));
    window.server(json!({ "t": "modStore", "id": ID, "name": MOD_ACTED, "value": 5 }));
    assert_eq!(window.told(), [json!({ "openSpace": "store", "name": MOD_ACTED, "value": 5 })]);
    assert!(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../public/mod-kit/kit.js")).contains(&format!("'{MOD_ACTED}'")), "the name the kit waits for");
}

#[test]
fn every_message_of_the_kit_of_main_is_known() {
    let kit = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../public/mod-kit/kit.js"));
    let kinds: std::collections::BTreeSet<&str> = kit.split("say({ kind: '").skip(1).filter_map(|rest| rest.split('\'').next()).collect();
    assert!(kinds.contains("call") && kinds.contains("draft-session") && kinds.len() > 12, "{kinds:?}");
    for kind in kinds {
        let message = json!({ "openSpace": kind, "name": "sessions", "value": 1, "height": 2, "task": "t", "text": "t", "call": "1", "operation": "o", "id": "a" });
        assert!(modview::heard(&message.to_string()).is_some(), "{kind}");
    }
}

#[test]
fn a_mod_opened_for_the_first_time_is_said_to_be_seen_once() {
    let mut window = window_on(Mod { opened: false, ..manifest() });
    let see = |window: &mut Window| window.with(|page, around, effects| page.see(around.store, effects)).send;
    assert_eq!(see(&mut window), [json!({ "t": "modSeen", "id": ID })]);
    // a server that keeps listing it as before is not told again each time
    assert!(see(&mut window).is_empty());
    let listed = |mod_: &Mod| json!({ "t": "mods", "mods": [mod_] });
    window.server(listed(&Mod { opened: true, ..manifest() }));
    assert!(see(&mut window).is_empty());
    window.server(listed(&Mod { opened: true, unread: true, ..manifest() }));
    assert_eq!(see(&mut window).len(), 1);
    let mut made = window_on(Mod { draft: true, opened: false, ..manifest() });
    assert!(see(&mut made).is_empty(), "one being made is not opened yet");
}

#[test]
fn a_changed_answer_about_its_files_loads_the_page_again() {
    let mut window = window();
    let mut mod_ = manifest();
    mod_.file_states = serde_json::from_value(json!([{ "name": "limits", "real": "/home/sam/limits.json", "state": "allowed" }])).unwrap();
    hear(&mut window.state, json!({ "t": "mods", "mods": [mod_] }));
    assert_eq!(window.page().load(), (7, 1), "what it was told before the answer is stale");
}
