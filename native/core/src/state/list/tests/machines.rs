//! src/state/machines.test.ts. The page's cases go through its whole store: here what the server said is heard by
//! [`State`], as the window hears it, and the logic of this folder is asked about it.
//!
//! Asking a machine for a session, waiting for it and answering its trust question are what the user opens and asks,
//! kept in `state/desk/`, not in this folder:

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::{read, with};
use crate::help::format::{ClockFormat, Locale};
use crate::protocol::{ClientMessage, MachineState, Session, parse};
use crate::state::list::machines::*;
use crate::state::list::projects::projects_of;
use crate::state::list::queue::Seen;
use crate::state::store::machines::place_of;
use crate::state::{Change, Effects, State, store};

const M: &str = "abcd1234";
const THERE: &str = "abcd1234_s1";

fn session(id: &str, more: Value) -> Value {
    let mut session = json!({ "id": id, "name": id, "cwd": "/work/app", "state": "wait", "stateSince": 1000, "createdAt": 0, "turns": 1, "resumable": true, "lastSeq": 2 });
    if id.starts_with(M) {
        session["machine"] = json!(M);
    }
    with(session, more)
}

fn here() -> Value {
    session("here", json!({}))
}

fn there() -> Value {
    session(THERE, json!({}))
}

fn info(state: &str, sessions: Vec<Value>) -> Value {
    json!({ "id": M, "name": "Studio", "state": state, "sessions": sessions })
}

fn said(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

fn hello(sessions: Vec<Value>, machines: Vec<Value>) -> Value {
    json!({
        "t": "hello", "claude": { "found": true }, "roots": ["/work"], "sessions": sessions, "commands": [{ "name": "here" }], "folderCommands": {},
        "models": [{ "value": "local", "label": "Local", "efforts": [] }], "preferences": { "language": "en", "agentNote": "mine" }, "onboarded": true,
        "claudeDefaults": {}, "browserAvailable": true, "machines": machines,
    })
}

fn theirs() -> Value {
    json!({
        "claude": { "found": false }, "roots": ["/srv"], "commands": [{ "name": "there" }], "folderCommands": { "/work/app": [{ "name": "deploy-there" }] },
        "models": [{ "value": "far", "label": "Far", "efforts": [] }], "quota": null, "preferences": { "language": "fr", "agentNote": "theirs" },
        "browserAvailable": false, "browsers": {}, "workerStatus": { "codex": "ready" }, "device": { "scope": { "messages": ["send", "log"], "preferences": [] } },
    })
}

fn snapshot(sessions: Vec<Value>) -> Value {
    json!({ "t": "machine", "id": M, "sessions": sessions, "hello": theirs() })
}

fn listed(state: &str) -> Value {
    json!({ "t": "machines", "machines": [{ "id": M, "name": "Studio", "state": state }], "linking": null })
}

/// This computer's hello, then what the machine says.
fn linked() -> State {
    let mut state = State::default();
    said(&mut state, hello(vec![here()], vec![info("online", vec![])]));
    said(&mut state, snapshot(vec![there()]));
    state
}

fn ids(state: &State) -> Vec<&str> {
    let mut ids: Vec<&str> = state.sessions().iter().map(|session| session.id.as_str()).collect();
    ids.sort();
    ids
}

fn find<'a>(state: &'a State, id: &str) -> &'a Session {
    state.sessions().iter().find(|session| session.id == id).expect("a session")
}

fn hi() -> Value {
    json!({ "t": "send", "sessionId": THERE, "text": "hi" })
}

fn think(seq: u64) -> Value {
    json!({ "seq": seq, "at": seq, "ev": { "k": "think", "who": "chef" } })
}

/// puts its sessions beside this computer’s
#[test]
fn puts_its_sessions_beside_this_computers() {
    let state = linked();
    assert_eq!(ids(&state), [THERE, "here"]);
    let machine = state.store.machine(M).unwrap();
    assert_eq!((machine.listed.name.as_str(), &machine.listed.state), ("Studio", &MachineState::Online));
}

/// replaces the sessions of that machine only
#[test]
fn replaces_the_sessions_of_that_machine_only() {
    let mut state = linked();
    said(&mut state, snapshot(vec![session("abcd1234_s2", json!({}))]));
    assert_eq!(ids(&state), ["abcd1234_s2", "here"]);
}

/// forgets a session of the machine without touching a local one
#[test]
fn forgets_a_session_of_the_machine_without_touching_a_local_one() {
    let mut state = linked();
    state.write_draft("here", "mine");
    said(&mut state, json!({ "t": "forgotten", "sessionId": THERE }));
    assert_eq!(ids(&state), ["here"]);
    assert_eq!(state.store.drafts().read("here"), "mine");
}

/// keeps the draft, the comments, the window and the thread while it is away, and catches up with no gap nor double
#[test]
fn keeps_what_is_of_a_session_while_its_machine_is_away() {
    // the line comments of a diff are not kept by the window's state yet
    let mut state = linked();
    // alone on screen
    state.act(|desk| desk.select(Some(THERE)));
    said(&mut state, json!({ "t": "log", "sessionId": THERE, "events": [think(1), think(2)] }));
    state.write_draft(THERE, "half written");
    state.mark_seen(THERE, true);

    // this computer's server restarted: its link to the machine has said nothing yet
    let effects = said(&mut state, hello(vec![here()], vec![info("connecting", vec![])]));
    assert_eq!(state.desk.held(), [THERE]);
    assert_eq!(find(&state, THERE).id, THERE);
    assert_eq!(state.store.drafts().read(THERE), "half written");
    assert_eq!(state.store.seen().get(THERE), Some(&2));
    assert_eq!(state.store.log(THERE).unwrap().events().len(), 2);
    // nothing is asked of the machine yet (this computer's own session is asked at once)
    assert!(effects.send.iter().all(|message| message["sessionId"] != THERE), "{:?}", effects.send);

    let effects = said(&mut state, snapshot(vec![session(THERE, json!({ "lastSeq": 4 }))]));
    assert_eq!(state.store.machine(M).unwrap().listed.state, MachineState::Online);
    let asked: Vec<&Value> = effects.send.iter().filter(|message| message["t"] == "log" && message["sessionId"] == THERE).collect();
    assert_eq!(asked, [&json!({ "t": "log", "sessionId": THERE, "after": 2 })]);
    said(&mut state, json!({ "t": "log", "sessionId": THERE, "events": [think(2), think(3), think(4)] }));
    assert_eq!(state.store.log(THERE).unwrap().events().iter().map(|event| event.seq).collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(state.desk.held(), [THERE]);
    assert_eq!(state.store.drafts().read(THERE), "half written");
}

/// lets go of what belongs to a session the machine no longer has
#[test]
fn lets_go_of_what_belongs_to_a_session_the_machine_no_longer_has() {
    let mut state = linked();
    // alone on screen
    state.act(|desk| desk.select(Some(THERE)));
    state.write_draft(THERE, "gone with it");
    state.mark_seen(THERE, true);
    said(&mut state, snapshot(vec![]));
    assert!(state.desk.held().is_empty());
    assert!(state.store.log(THERE).is_none());
    assert_eq!(state.store.drafts().read(THERE), "");
    assert_eq!(state.store.seen().get(THERE), None);
}

/// lets go of everything of a machine once it is removed, and of nothing else
#[test]
fn lets_go_of_everything_of_a_machine_once_it_is_removed() {
    let mut state = linked();
    state.show("here");
    state.show_beside(THERE);
    state.write_draft(THERE, "theirs");
    state.write_draft("here", "mine");
    said(&mut state, json!({ "t": "machines", "machines": [], "linking": null }));
    assert_eq!(ids(&state), ["here"]);
    assert_eq!(state.desk.held(), ["here"]);
    assert_eq!(state.store.machines().count(), 0);
    assert_eq!(state.store.drafts().read(THERE), "");
    assert_eq!(state.store.drafts().read("here"), "mine");
}

/// shows no session of a machine it cannot work with, and keeps the drafts
#[test]
fn shows_no_session_of_a_machine_it_cannot_work_with() {
    let mut state = linked();
    state.write_draft(THERE, "theirs");
    said(&mut state, listed("older"));
    assert_eq!(ids(&state), ["here"]);
    assert_eq!(state.store.machine(M).unwrap().listed.state, MachineState::Older);
    assert_eq!(state.store.drafts().read(THERE), "theirs");
}

/// What this computer's store says of itself.
fn own(state: &State) -> String {
    let store = &state.store;
    format!("{:?} {} {:?} {:?}", store.home(None), store.onboarded(), store.claude_defaults(), store.crew())
}

/// is never taken as this computer’s
#[test]
fn what_a_machine_says_is_never_taken_as_this_computers() {
    let mut state = linked();
    let before = own(&state);
    for message in [
        json!({ "t": "preferences", "preferences": { "agentNote": "theirs", "language": "fr" }, "roots": ["/srv"], "onboarded": false, "claudeDefaults": { "outputStyles": ["x"] } }),
        json!({ "t": "trustNeeded", "cwd": "/srv/repo", "code": { "hooks": ["rm"], "mcpServers": [], "settings": [], "instructions": false } }),
        json!({ "t": "quota", "quota": { "fiveHour": 99, "resetsAt": null, "windows": [] } }),
        json!({ "t": "models", "models": [] }),
        json!({ "t": "commands", "commands": [] }),
        json!({ "t": "claude", "claude": { "found": false } }),
        json!({ "t": "directories", "directories": ["/srv/a"] }),
        json!({ "t": "workerStatus", "workers": { "gemini": "ready" } }),
        json!({ "t": "crew", "crew": [] }),
    ] {
        said(&mut state, with(message, json!({ "machine": M })));
        assert_eq!(own(&state), before);
    }
}

/// is found on the session’s computer
#[test]
fn what_a_computer_offers_is_found_on_the_sessions_computer() {
    let state = linked();
    let offered = |session: &str| {
        let home = state.store.home(find(&state, session).machine.as_deref());
        (home.roots.clone(), home.browser_available, home.models[0].value.clone())
    };
    assert_eq!(offered(THERE), (vec!["/srv".to_owned()], false, "far".to_owned()));
    assert_eq!(offered("here"), (vec!["/work".to_owned()], true, "local".to_owned()));
    assert!(state.store.home(Some(M)).worker_status.contains_key("codex"));
}

/// keeps the commands, the repository and the branches of a folder apart from those of the same path here
#[test]
fn keeps_what_is_of_a_folder_apart_from_the_same_path_here() {
    let mut state = linked();
    said(&mut state, json!({ "t": "folderCommands", "cwd": "/work/app", "commands": [{ "name": "deploy-here" }] }));
    let first = |state: &State, cwd: &str, machine| state.store.commands_in(Some(cwd), machine)[0].name.clone();
    assert_eq!(first(&state, "/work/app", None), "deploy-here");
    assert_eq!(first(&state, "/work/app", Some(M)), "deploy-there");
    assert_eq!(first(&state, "/elsewhere", Some(M)), "there");
    said(&mut state, json!({ "t": "folderCommands", "cwd": "/work/app", "commands": [{ "name": "newer" }], "machine": M }));
    assert_eq!(first(&state, "/work/app", Some(M)), "newer");
    assert_eq!(first(&state, "/work/app", None), "deploy-here");

    for (machine, branch) in [(None, "main"), (Some(M), "dev")] {
        said(&mut state, json!({ "t": "folderInfo", "cwd": "/work/app", "repo": { "branch": branch }, "machine": machine }));
        said(&mut state, json!({ "t": "branches", "cwd": "/work/app", "root": "/work/app", "branches": [{ "branch": branch }], "machine": machine }));
    }
    let there = place_of(Some(M), "/work/app");
    assert_eq!(state.store.folder_repo("/work/app").unwrap().unwrap().branch, "main");
    assert_eq!(state.store.folder_repo(&there).unwrap().unwrap().branch, "dev");
    assert_eq!(state.store.branches("/work/app").unwrap().rows[0].branch, "main");
    assert_eq!(state.store.branches(&there).unwrap().rows[0].branch, "dev");
    said(&mut state, json!({ "t": "conversations", "cwd": "/work/app", "conversations": [], "machine": M }));
    assert_eq!(state.store.conversations().unwrap().cwd, there);
}

/// keeps the same folder path on both computers as two projects
#[test]
fn keeps_the_same_folder_path_on_both_computers_as_two_projects() {
    let state = linked();
    let projects = projects_of(state.sessions(), &Seen::new(), &[], |_| Some("Studio"));
    let mut found: Vec<(&str, usize)> = projects.iter().map(|project| (project.folder.as_str(), project.count)).collect();
    found.sort();
    assert_eq!(found, [("/work/app", 1), ("abcd1234:/work/app", 1)]);
    assert_ne!(projects[0].name, projects[1].name);
}

/// where this computer’s folders are offered, or its Claude Code compared
#[test]
fn where_this_computers_folders_are_offered_or_its_claude_compared() {
    let mut state = State::default();
    let at = |id: &str, cwd: &str, version: &str| session(id, json!({ "cwd": cwd, "claudeVersion": version }));
    let mut greeting = hello(vec![at("here", "/work/mine", "1")], vec![info("online", vec![])]);
    greeting["claude"] = json!({ "found": true, "version": "2" });
    said(&mut state, greeting);
    said(&mut state, snapshot(vec![at(THERE, "/srv/theirs", "1")]));
    // the folders a trigger is offered are those of this computer's sessions
    assert_eq!(on_computer(state.sessions(), None).iter().map(|session| session.cwd.as_str()).collect::<Vec<_>>(), ["/work/mine"]);
    assert_eq!(state.store.outdated().map(|session| session.id.as_str()).collect::<Vec<_>>(), ["here"]);
}

/// goes through this computer for a session of a machine
#[test]
fn the_address_of_a_file_goes_through_this_computer() {
    assert_eq!(file_url("here", "/attachments/a.png"), "/attachments/a.png");
    assert_eq!(file_url(THERE, "/attachments/a.png"), "/machines/abcd1234/attachments/a.png");
}

/// is one more at each connection made again, and none while the machine is not reached
#[test]
fn a_reach_is_one_more_at_each_connection_made_again() {
    let mut state = State::default();
    assert_eq!(reach_of(&state.store, None), Some(0), "this computer");
    said(&mut state, hello(vec![], vec![info("online", vec![])]));
    assert_eq!(reach_of(&state.store, Some(M)), None, "the machine has not spoken yet");
    said(&mut state, snapshot(vec![there()]));
    let first = reach_of(&state.store, Some(M));
    assert!(first.is_some());
    said(&mut state, json!({ "t": "quota", "quota": null, "machine": M }));
    assert_eq!(reach_of(&state.store, Some(M)), first);
    said(&mut state, listed("offline"));
    assert_eq!(reach_of(&state.store, Some(M)), None);
    said(&mut state, snapshot(vec![there()]));
    assert!(reach_of(&state.store, Some(M)).is_some());
    assert_ne!(reach_of(&state.store, Some(M)), first);
    state.lost();
    assert_eq!(reach_of(&state.store, Some(M)), None, "this computer is not reached");
    said(&mut state, hello(vec![], vec![info("online", vec![])]));
    assert_eq!(reach_of(&state.store, Some(M)), None, "until the machine speaks to the new connection");
}

/// waits for its machine to have spoken to the page: just reloaded, it would be refused and said so
#[test]
fn a_window_asks_nothing_before_its_machine_has_spoken() {
    let mut state = State::default();
    said(&mut state, hello(vec![], vec![info("online", vec![there()])]));
    assert!(window_asks(THERE, reach_of(&state.store, Some(M)), Some(1), true).is_empty());
    said(&mut state, snapshot(vec![there()]));
    assert_eq!(
        window_asks(THERE, reach_of(&state.store, Some(M)), Some(1), true),
        [json!({ "t": "changes", "sessionId": THERE }), json!({ "t": "branch", "sessionId": THERE, "action": "refresh" })]
    );
}

/// is asked at once of this computer: the changes of a session with turns, the branch of an isolated one
#[test]
fn a_window_asks_this_computer_at_once() {
    assert_eq!(window_asks("here", Some(0), Some(0), false), [json!({ "t": "changes", "sessionId": "here" })]);
    assert!(window_asks("here", Some(0), None, false).is_empty());
}

/// names it, so that the page keeps the text and says why
#[test]
fn a_message_for_a_machine_that_is_away_names_it() {
    let mut state = State::default();
    said(&mut state, hello(vec![here()], vec![info("offline", vec![there()])]));
    assert_eq!(offline_name(&state.store, &json!({ "t": "send", "sessionId": THERE, "text": "hi" })), Some("Studio"));
    assert_eq!(offline_name(&state.store, &json!({ "t": "folderInfo", "cwd": "/srv", "machine": M })), Some("Studio"));
    assert_eq!(offline_name(&state.store, &json!({ "t": "send", "sessionId": "here", "text": "hi" })), None);
    said(&mut state, listed("online"));
    assert_eq!(offline_name(&state.store, &hi()), Some("Studio"), "online for this computer, not for this window yet");
    said(&mut state, snapshot(vec![there()]));
    assert_eq!(offline_name(&state.store, &hi()), None);
}

/// counts this page’s own link, whatever the list of machines says
#[test]
fn counts_this_windows_own_link_whatever_the_list_says() {
    let mut state = linked();
    let effects = said(&mut state, json!({ "t": "machineCut", "id": M }));
    assert!(effects.changes.contains(&Change::Store(store::Change::Machines)), "what is greyed is drawn again");
    assert_eq!(offline_name(&state.store, &hi()), Some("Studio"));
    assert_eq!(reach_of(&state.store, Some(M)), None);
    assert_eq!(ids(&state), [THERE, "here"], "its sessions stay in the list");
    let send = ClientMessage::Send { session_id: THERE.into(), text: "hi".into(), images: None, files: None };
    let (sent, effects) = state.act(|desk| desk.send(&send));
    assert!(!sent && effects.send.is_empty(), "nothing goes to it: the text stays in its field");
    said(&mut state, snapshot(vec![there()]));
    assert_eq!(offline_name(&state.store, &hi()), None);
    let (sent, effects) = state.act(|desk| desk.send(&send));
    assert!(sent && effects.send.len() == 1);
}

/// keeps what did not reach it for the field of its session, all of it, once
#[test]
fn keeps_what_did_not_reach_it_for_the_field_of_its_session() {
    let mut state = linked();
    for text in ["first", "second"] {
        said(&mut state, json!({ "t": "toast", "kind": "error", "text": "x", "machine": M, "back": [{ "sessionId": THERE, "text": text }] }));
    }
    assert_eq!(state.act(|desk| desk.take_back(THERE)).0.as_deref(), Some("first\nsecond"));
    assert_eq!(state.act(|desk| desk.take_back(THERE)).0, None);
}

/// stops waiting for a copy the machine refused
#[test]
fn stops_waiting_for_a_copy_the_machine_refused() {
    let mut state = linked();
    let mut lets = snapshot(vec![there()]);
    lets["hello"]["device"]["scope"]["messages"] = json!(["duplicate"]);
    said(&mut state, lets);
    state.act(|desk| desk.duplicate(THERE));
    assert!(state.desk.ui().awaiting_new);
    said(&mut state, json!({ "t": "toast", "kind": "error", "text": "no", "machine": M }));
    assert!(!state.desk.ui().awaiting_new);
}

/// 22 December 2026, 14:32 UTC.
const AT: i64 = 1_797_949_920_000;

fn away(state: &str, seen_at: Option<i64>, now: i64) -> Option<String> {
    let machine = read(json!({ "id": M, "name": "Studio", "state": state, "seenAt": seen_at }));
    away_since(&machine, now, Locale::Fr, ClockFormat::Auto, &TimeZone::UTC)
}

/// says nothing while the machine is not offline
#[test]
fn says_nothing_while_the_machine_is_not_offline() {
    for state in ["online", "connecting"] {
        assert_eq!(away(state, Some(AT), AT), None);
    }
}

/// says the time it was last there, with the day once that is not today
#[test]
fn says_the_time_it_was_last_there() {
    assert_eq!(away("offline", Some(AT), AT + 60_000).as_deref(), Some("14:32"));
    assert_eq!(away("offline", Some(AT), AT + 86_400_000).as_deref(), Some("22/12 14:32"));
    assert_eq!(away("offline", Some(AT), AT + 365 * 86_400_000).as_deref(), Some("22/12 14:32"), "the same day of another year");
}

/// is offline with no time when it was never reached
#[test]
fn is_offline_with_no_time_when_it_was_never_reached() {
    assert_eq!(away("offline", None, AT).as_deref(), Some(""));
}

/// is only what that computer has
#[test]
fn what_a_new_session_is_offered_is_only_what_its_computer_has() {
    let all: Vec<Session> = vec![read(here()), read(there())];
    let on = |machine| on_computer(&all, machine).iter().map(|each| each.id.as_str()).collect::<Vec<_>>();
    assert_eq!(on(None), ["here"]);
    assert_eq!(on(Some(M)), [THERE]);
}

/// takes the project picked in the header only when it is a folder of that computer
#[test]
fn takes_the_project_picked_only_when_it_is_a_folder_of_that_computer() {
    assert_eq!(project_folder("/work/app", None), "/work/app");
    assert_eq!(project_folder("/work/app", Some(M)), "");
    assert_eq!(project_folder("abcd1234:/srv/app", Some(M)), "/srv/app");
    assert_eq!(project_folder("abcd1234:/srv/app", None), "");
    assert_eq!(project_folder("C:\\work", None), "C:\\work");
}

/// receives the files attached for it
#[test]
fn a_computer_receives_the_files_attached_for_it() {
    assert_eq!(upload_url("a b.txt", None), "/upload?name=a%20b.txt");
    assert_eq!(upload_url("a b.txt", Some(M)), "/machines/abcd1234/upload?name=a%20b.txt");
    assert_eq!(upload_url("été&#?.png", None), "/upload?name=%C3%A9t%C3%A9%26%23%3F.png");
}

/// not before this page has heard it, even once it is listed as online
#[test]
fn no_session_starts_on_a_machine_not_heard() {
    let mut state = State::default();
    said(&mut state, hello(vec![here()], vec![info("online", vec![])]));
    assert_eq!(start_state(&state.store, M), Some(MachineState::Connecting), "no folder of it is known yet");
    said(&mut state, snapshot(vec![there()]));
    assert_eq!(start_state(&state.store, M), None);
}

/// nor after this computer’s server is found again, until the machine speaks to that connection
#[test]
fn nor_after_this_computers_server_is_found_again() {
    let mut state = linked();
    said(&mut state, hello(vec![here()], vec![info("online", vec![])]));
    assert_eq!(start_state(&state.store, M), Some(MachineState::Connecting), "it would be refused");
    said(&mut state, snapshot(vec![there()]));
    assert_eq!(start_state(&state.store, M), None);
}

/// nor once the socket to this computer opens again, before its hello
#[test]
fn nor_while_the_link_to_this_computer_is_down() {
    let mut state = linked();
    state.lost();
    assert_eq!(start_state(&state.store, M), Some(MachineState::Connecting), "what is asked now would not arrive");
}

/// not while it is away
#[test]
fn not_while_it_is_away() {
    let mut state = linked();
    said(&mut state, listed("offline"));
    assert_eq!(start_state(&state.store, M), Some(MachineState::Offline));
    assert_eq!(start_state(&state.store, "zzzzzzzz"), Some(MachineState::Offline), "nor on one that is not listed");
}

/// keeps who needs Node apart for each computer, and lets go of it when told so
#[test]
fn keeps_who_needs_node_for_each_computer() {
    let mut state = linked();
    let needs = |state: &State, machine: Option<&str>| state.store.home(machine).needs_node.clone();
    said(&mut state, with(hello(vec![here()], vec![info("online", vec![])]), json!({ "needsNode": ["codex"] })));
    said(&mut state, json!({ "t": "machine", "id": M, "sessions": [there()], "hello": with(theirs(), json!({ "needsNode": ["browser"] })) }));
    assert_eq!((needs(&state, None), needs(&state, Some(M))), (vec!["codex".to_owned()], vec!["browser".to_owned()]));
    // the same sign-ins, another list: told apart, and said as a change
    let told = said(&mut state, json!({ "t": "workerStatus", "workers": {}, "needsNode": ["codex", "browser"] }));
    assert!(told.changes.contains(&Change::Store(crate::state::store::Change::Usage)), "{:?}", told.changes);
    assert_eq!(needs(&state, None), ["codex", "browser"]);
    // none from a server older than the list: what was known stays
    said(&mut state, json!({ "t": "workerStatus", "workers": { "gemini": "ready" } }));
    assert_eq!(needs(&state, None), ["codex", "browser"]);
    said(&mut state, json!({ "t": "workerStatus", "workers": { "gemini": "ready" }, "needsNode": [] }));
    assert_eq!(needs(&state, None), Vec::<String>::new());
    assert_eq!(needs(&state, Some(M)), ["browser"], "the machine keeps its own");
}
