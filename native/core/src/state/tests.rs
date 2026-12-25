//! Several sessions shown at once: each has its own log, rows and text being written.

use serde_json::{Value, json};

use super::{Change, Effects, State, desk, git, rewind, simulator, thread, tools, workspace};
use crate::protocol::{AndroidSupport, GitRange, SimulatorSupport, parse};

fn hear(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

fn session(id: &str) -> Value {
    json!({ "id": id, "name": id, "title": null, "state": "wait" })
}

fn say(text: &str) -> Value {
    json!({ "k": "say", "who": "chef", "text": text })
}

fn log(state: &mut State, id: &str, text: &str) -> Effects {
    hear(state, json!({ "t": "log", "sessionId": id, "events": [{ "seq": 1, "ev": say(text) }] }))
}

fn ask(id: &str, after: u64) -> Value {
    json!({ "t": "log", "sessionId": id, "after": after })
}

/// Sessions "a", "b" and "c", with "a" and "b" shown side by side and their logs received.
fn two() -> State {
    let mut state = State::default();
    hear(&mut state, json!({ "t": "hello", "sessions": [session("a"), session("b"), session("c")] }));
    assert_eq!(state.show_beside("b").send, [ask("b", 0)]);
    log(&mut state, "a", "of a");
    log(&mut state, "b", "of b");
    state
}

#[test]
fn two_sessions_side_by_side_each_keep_their_own() {
    let mut state = two();
    // the newest opens first, as in the page
    assert_eq!(state.desk.shown(), ["b", "a"]);
    assert_eq!(state.opened(), Some("b"));
    assert_eq!((state.said("a"), state.said("b")), (vec!["of a"], vec!["of b"]));
    let effects = hear(&mut state, json!({ "t": "partial", "sessionId": "a", "who": "chef", "text": "going on" }));
    assert_eq!(effects.changes, [Change::Store(super::store::Change::Writing("a".into()))]);
    assert_eq!((state.writing("a"), state.writing("b")), (Some("going on"), None));
    let effects = hear(&mut state, json!({ "t": "ev", "sessionId": "b", "seq": 2, "ev": say("more") }));
    assert!(effects.changes.contains(&Change::Thread(thread::Change::Rows("b".into(), 1))), "{effects:?}");
    assert_eq!((state.rows("a").len(), state.rows("b").len()), (1, 2));
}

#[test]
fn a_session_shown_again_beside_is_only_focused() {
    let mut state = two();
    let effects = state.show_beside("a");
    assert_eq!((state.desk.shown(), state.opened()), (&["b".to_owned(), "a".to_owned()][..], Some("a")));
    assert_eq!(effects, Effects { changes: vec![Change::Desk(desk::Change::Shown), Change::Desk(desk::Change::Keep("layout".into()))], send: vec![] });
    assert_eq!(state.show("b").send, Vec::<Value>::new(), "it was there: nothing is asked again");
    assert_eq!(state.opened(), Some("b"));
}

#[test]
fn a_session_no_longer_shown_keeps_its_log_for_a_while() {
    let mut state = two();
    state.close("b");
    assert_eq!((state.opened(), state.rows("b").len(), state.rows("a").len()), (Some("a"), 1, 1));
    // it is still held: going back to it asks for nothing
    assert_eq!(state.show_beside("b").send, Vec::<Value>::new());
    // beside them while there is room
    assert_eq!(state.show("c").send, [ask("c", 0)]);
    assert_eq!(state.desk.shown(), ["c", "b", "a"]);
    assert_eq!(state.rows("b").len(), 1);
}

#[test]
fn a_server_that_comes_back_is_asked_for_every_log_shown() {
    let mut state = two();
    state.lost();
    let effects = hear(&mut state, json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
    assert_eq!(effects.send.len(), 2);
    assert!(effects.send.contains(&ask("a", 1)) && effects.send.contains(&ask("b", 1)), "{:?}", effects.send);
}

#[test]
fn a_session_removed_leaves_the_other_on_screen_with_the_keyboard() {
    let mut state = two();
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "b" }));
    assert_eq!((state.desk.shown(), state.opened()), (&["a".to_owned()][..], Some("a")));
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!((state.desk.shown().len(), state.opened()), (0, None));
}

#[test]
fn closing_what_is_not_shown_changes_nothing() {
    let mut state = two();
    assert_eq!(state.close("c"), Effects::default());
    assert_eq!(state.close("nobody"), Effects::default());
}

/// The change a message told, among those of its piece.
fn tells(state: &mut State, message: Value, change: impl Into<Change>) {
    let (kind, change) = (message["t"].clone(), change.into());
    let effects = hear(state, message);
    assert!(effects.changes.contains(&change), "{kind}: {effects:?}");
}

#[test]
fn what_the_server_says_of_git_reaches_its_piece() {
    let mut state = two();
    let of = "a".to_owned();
    tells(&mut state, json!({ "t": "git", "sessionId": "a", "state": { "outside": ["/tmp/x"] } }), git::Change::State(of.clone()));
    assert_eq!(state.git.state("a").map(|state| state.outside.clone()), Some(vec!["/tmp/x".to_owned()]));
    tells(&mut state, json!({ "t": "gitStale", "sessionId": "a" }), git::Change::Stale(of.clone()));
    assert_eq!((state.git.stale("a"), state.git.stale("b")), (1, 0));

    let files = |path: &str| json!([{ "path": path, "status": "modified" }]);
    let commit = GitRange::Commit { sha: "c1".into() };
    tells(
        &mut state,
        json!({ "t": "gitFiles", "sessionId": "a", "root": "/w", "range": { "kind": "commit", "sha": "c1" }, "files": files("a.ts") }),
        git::Change::Files(of.clone()),
    );
    tells(&mut state, json!({ "t": "prFiles", "sessionId": "a", "url": "https://example.com/pull/1", "files": files("b.ts") }), git::Change::Files(of.clone()));
    let path = |files: Option<&[crate::protocol::GitFile]>| files.map(|files| files[0].path.clone());
    assert_eq!(path(state.git.files("a", "/w", &commit)).as_deref(), Some("a.ts"));
    assert_eq!(path(state.git.pr_files("a", "https://example.com/pull/1")).as_deref(), Some("b.ts"));
    assert!(state.git.files("a", "/w", &GitRange::Branch).is_none() && state.git.files("a", "/other", &commit).is_none());

    let pr = |more: Value| {
        let mut message = json!({ "t": "pr", "sessionId": "a", "url": "https://example.com/pull/1" });
        more.as_object().unwrap().iter().for_each(|(key, value)| message[key] = value.clone());
        message
    };
    tells(&mut state, pr(json!({ "detail": { "title": "Totals" } })), git::Change::PullRequest(of.clone()));
    tells(&mut state, pr(json!({ "error": "No network" })), git::Change::PullRequest(of));
    let entry = state.git.pull_request("a", "https://example.com/pull/1").expect("read");
    assert_eq!((entry.detail.as_ref().map(|detail| detail.title.as_str()), entry.error.as_deref()), (Some("Totals"), Some("No network")), "what was read stays");
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    assert!(state.git.state("a").is_none() && state.git.pull_request("a", "https://example.com/pull/1").is_none());
}

#[test]
fn an_action_of_git_ends_once_by_the_computer_asked_or_by_its_connection() {
    let mut state = two();
    let asks = |state: &mut State, session: &str| state.edit(|state, _| state.git.ask(session, &state.store)).0;
    let id = asks(&mut state, "a");
    hear(&mut state, json!({ "t": "gitDone", "id": id, "outcome": { "ok": true }, "machine": "m1" }));
    assert!(state.git.is_waiting(&id), "another computer answers for nobody");
    tells(&mut state, json!({ "t": "gitDone", "id": id, "outcome": { "ok": true } }), git::Change::Done(id.clone()));
    assert!(state.git.take_done(&id).is_some_and(|outcome| outcome.ok) && state.git.take_done(&id).is_none());
    hear(&mut state, json!({ "t": "gitDone", "id": id, "outcome": { "ok": true } }));
    assert!(state.git.take_done(&id).is_none(), "nothing is waited for");

    // gone meanwhile: it is not known to have been done, and that is said
    let id = asks(&mut state, "a");
    let effects = state.lost();
    assert!(effects.changes.contains(&git::Change::Done(id.clone()).into()));
    let outcome = state.git.take_done(&id).expect("an end");
    assert!(!outcome.ok && outcome.why.as_deref() == Some(crate::words::t().git.offline));
}

#[test]
fn an_action_asked_of_a_machine_ends_when_its_link_is_cut() {
    let mut state = State::default();
    let machine = json!({ "id": "abcd1234", "name": "Studio", "state": "online" });
    hear(&mut state, json!({ "t": "hello", "sessions": [], "machines": [machine] }));
    let there = || json!({ "t": "machine", "id": "abcd1234", "sessions": [session("abcd1234_a")], "hello": {} });
    hear(&mut state, there());
    let ask = |state: &mut State| state.edit(|state, _| state.git.ask("abcd1234_a", &state.store)).0;
    for ends in [json!({ "t": "machineCut", "id": "abcd1234" }), there(), json!({ "t": "machines", "machines": [], "linking": null })] {
        let id = ask(&mut state);
        hear(&mut state, json!({ "t": "gitStale", "sessionId": "a" }));
        assert!(state.git.is_waiting(&id));
        hear(&mut state, ends);
        assert!(state.git.take_done(&id).is_some_and(|outcome| !outcome.ok));
    }
}

#[test]
fn what_the_server_says_of_the_tools_reaches_its_piece() {
    let mut state = two();
    assert!(state.tools.state().is_none(), "not asked for yet");
    tells(&mut state, json!({ "t": "tools", "state": { "working": ["notes"] } }), tools::Change::Told);
    assert_eq!(state.tools.state().unwrap().working, ["notes"]);
}

#[test]
fn what_the_server_says_of_a_rewind_reaches_its_piece() {
    let mut state = two();
    tells(&mut state, json!({ "t": "rewindPreview", "sessionId": "a", "before": 4, "exchanges": 2, "files": ["a.ts"] }), rewind::Change::Preview);
    let preview = state.rewind.preview().unwrap();
    assert_eq!((preview.session.as_str(), preview.before, preview.exchanges, preview.files.clone()), ("a", 4, 2, Some(vec!["a.ts".to_owned()])));
}

#[test]
fn what_the_server_says_of_a_simulator_reaches_its_piece() {
    let mut state = two();
    let of = "a".to_owned();
    assert_eq!((state.simulators.support(), state.simulators.android.support()), (SimulatorSupport::NotMac, AndroidSupport::NoSdk));
    tells(&mut state, json!({ "t": "simulatorSupport", "support": "ready" }), simulator::Change::Support);
    tells(&mut state, json!({ "t": "androidSupport", "support": "noEmulator" }), simulator::Change::Support);
    assert_eq!((state.simulators.support(), state.simulators.android.support()), (SimulatorSupport::Ready, AndroidSupport::NoEmulator));
    tells(&mut state, json!({ "t": "simulatorDevices", "devices": [{ "udid": "one" }] }), simulator::Change::Devices);
    assert_eq!(state.simulators.devices().map(<[_]>::len), Some(1));
    tells(&mut state, json!({ "t": "iosFolders", "folders": ["/w"] }), simulator::Change::Folders);
    assert_eq!(state.simulators.apps.folders(), ["/w"]);

    let device = |phase: &str| json!({ "t": "simulator", "sessionId": "a", "simulator": { "udid": "one", "phase": phase } });
    tells(&mut state, device("live"), simulator::Change::Device(of.clone()));
    tells(&mut state, json!({ "t": "simulatorElements", "sessionId": "a", "udid": "one", "elements": null }), simulator::Change::Elements(of.clone()));
    assert!(state.simulators.elements.of("a").is_some_and(|found| found.udid == "one" && found.elements.is_none()));
    let settings = json!({ "t": "simulatorSettings", "sessionId": "a", "settings": { "contrast": true } });
    tells(&mut state, settings.clone(), simulator::Change::Settings(of.clone()));
    hear(&mut state, device("live"));
    assert_eq!(state.simulators.settings.of("a").and_then(|settings| settings.contrast), Some(true));
    // made blank: its settings are asked again
    tells(&mut state, device("starting"), simulator::Change::Settings(of.clone()));
    assert!(state.simulators.settings.of("a").is_none() && state.simulators.all().contains_key("a"));
    hear(&mut state, json!({ "t": "simulator", "sessionId": "a", "simulator": null }));
    assert!(state.simulators.all().is_empty());
}

#[test]
fn what_the_server_says_of_an_app_on_a_device_reaches_its_piece() {
    let mut state = two();
    let of = "a".to_owned();
    let app = |app: Value| json!({ "t": "simulatorApp", "sessionId": "a", "app": app });
    tells(&mut state, app(json!({ "phase": "running" })), simulator::Change::App(of.clone()));
    tells(&mut state, json!({ "t": "installedApps", "sessionId": "a", "apps": [{ "bundleId": "com.example.one" }] }), simulator::Change::App(of.clone()));
    let line = |n: u64, text: &str| json!({ "n": n, "at": 0, "level": "info", "text": text });
    let log = |entries: Value, cleared: bool| json!({ "t": "simulatorLog", "sessionId": "a", "entries": entries, "cleared": cleared });
    let said = |state: &State| state.simulators.apps.log("a").iter().map(|line| line.text.0.clone()).collect::<Vec<_>>();
    tells(&mut state, log(json!([line(1, "one"), line(2, "two")]), false), simulator::Change::Log(of));
    hear(&mut state, log(json!([line(1, "ONE"), line(3, "three")]), false));
    assert_eq!(said(&state), ["ONE", "two", "three"], "a line sent again takes its own place");
    hear(&mut state, log(json!([line(4, "four")]), true));
    assert_eq!(said(&state), ["four"]);
    hear(&mut state, app(Value::Null));
    let apps = &state.simulators.apps;
    assert!(apps.of("a").is_none() && apps.installed("a").is_none() && apps.log("a").is_empty());
}

#[test]
fn a_connection_says_the_simulators_and_the_mods_to_install_anew() {
    let mut state = two();
    hear(&mut state, json!({ "t": "simulatorElements", "sessionId": "a", "udid": "one", "elements": [] }));
    let hello = json!({
        "t": "hello", "sessions": [session("a")], "simulators": { "a": { "udid": "one", "phase": "live" } }, "simulatorApps": { "a": {} }, "simulatorSupport": "ready",
        "androidSupport": "ready", "iosFolders": ["/w"], "modCatalog": [{ "id": "weather", "version": 1 }],
    });
    tells(&mut state, hello, workspace::Change::ModCatalog);
    let all = &state.simulators;
    assert!(all.all().contains_key("a") && all.apps.of("a").is_some() && all.elements.of("a").is_none());
    assert_eq!((all.support(), all.android.support(), all.apps.folders()), (SimulatorSupport::Ready, AndroidSupport::Ready, &["/w".to_owned()][..]));
    assert_eq!(state.workspace.making.catalog().iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), ["weather"]);
}

#[test]
fn what_was_quoted_and_left_goes_with_its_session_or_its_run() {
    let mut state = two();
    state.edit(|state, effects| {
        state.thread.quotes.quote("a", "one", None, effects);
        state.thread.quotes.quote("a", "two", Some("Nora"), effects);
        let first = state.thread.quotes.of("a")[0].id;
        state.thread.quotes.unquote("a", first, effects);
        for key in ["a", "b", "run:r1"] {
            state.workspace.left_off.set_tools(key, vec!["changes".into()]);
            state.workspace.left_off.leave_place(key, workspace::left_off::Place { stuck: true, ..Default::default() });
            state.workspace.left_off.begin_answers(key, workspace::left_off::Begun { request: "q".into(), ..Default::default() });
        }
    });
    assert_eq!(state.thread.quotes.of("a").iter().map(|quote| quote.text.as_str()).collect::<Vec<_>>(), ["two"]);
    state.workspace.left_off.forget_answers("b", "another");
    assert!(state.workspace.left_off.answers("b").is_some());
    state.workspace.left_off.forget_answers("b", "q");
    assert!(state.workspace.left_off.answers("b").is_none());

    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    let there = |state: &State| ["a", "b", "run:r1"].map(|key| !state.workspace.left_off.tools(key).is_empty() && state.workspace.left_off.place(key).is_some());
    assert!(state.thread.quotes.of("a").is_empty());
    assert_eq!(there(&state), [false, true, true]);
    hear(&mut state, json!({ "t": "teams", "state": { "teams": [], "runs": [] } }));
    assert_eq!(there(&state), [false, true, false]);
}
