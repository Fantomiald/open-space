//! The paths between the screens: the cases of `src/state/sessions.test.ts` about windows, pages and clicks, and what
//! is found again at the next start.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{AddonsPage, Change as Desk, ModKind, PanelView, Studio, TeamView, View};
use super::{NewSessionDraft, ToastKind};
use crate::protocol::{ClientMessage, InspectView, LogSource, ModEnvValue, PermissionDecision, SessionExtras, SessionOptions, Trust, parse};
use crate::rules::simulator::SIMULATOR_LANE;
use crate::state::layout::Rect;
use crate::state::layout::out::OutTarget;
use crate::state::layout::stack::{Beside, DropSlot};
use crate::state::layout::windows::FreeLayout;
use crate::state::workspace::mods::ModOpening;
use crate::state::{Change, Effects, State, store};

fn hear(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

fn session(id: &str) -> Value {
    json!({ "id": id, "name": id, "title": null, "state": "wait", "cwd": format!("/work/{id}"), "turns": 1, "lastSeq": 5, "stateSince": 1000 })
}

fn with(mut session: Value, key: &str, value: Value) -> Value {
    session[key] = value;
    session
}

fn member(id: &str, member: &str) -> Value {
    with(session(id), "team", json!({ "runId": "run", "teamId": "t", "name": "Team", "member": member }))
}

fn hello(sessions: &[Value]) -> Value {
    json!({ "t": "hello", "sessions": sessions, "preferences": { "language": "fr" }, "onboarded": true })
}

/// A window that heard its server say these sessions.
fn greeted(ids: &[&str]) -> State {
    let mut state = State::default();
    hear(&mut state, hello(&ids.iter().map(|id| session(id)).collect::<Vec<_>>()));
    state
}

fn sent<'a>(effects: &'a Effects, kind: &str) -> Vec<&'a Value> {
    effects.send.iter().filter(|message| message["t"] == kind).collect()
}

/// The keys the window is told to remember anew.
fn kept(effects: &Effects) -> Vec<&str> {
    let keys = effects.changes.iter().filter_map(|change| match change {
        Change::Desk(Desk::Keep(key)) => Some(key.as_str()),
        _ => None,
    });
    keys.collect()
}

/// What a window remembers, as the app keeps it in its file.
#[derive(Default)]
struct File(BTreeMap<String, Value>);

impl File {
    fn write(&mut self, state: &State, effects: &Effects) {
        for key in kept(effects) {
            self.0.insert(key.to_owned(), state.remembered(key));
        }
    }

    fn open(&self) -> State {
        let mut state = State::default();
        state.restore(self.0.clone());
        state
    }
}

/// A window given these values back from its last start.
fn restored<const N: usize>(values: [(&str, Value); N]) -> State {
    let mut state = State::default();
    state.restore(values.into_iter().map(|(key, value)| (key.to_owned(), value)).collect());
    state
}

fn shown(state: &State) -> Vec<&str> {
    state.desk.shown().iter().map(String::as_str).collect()
}

/// The toasts Settings > Logs shows of this window's own.
fn logged(state: &State) -> Vec<String> {
    state.accounts.log_lines().into_iter().filter(|line| line.source == LogSource::Toast).map(|line| line.text).collect()
}

/// ask the server for the conversation of each of them, not only of the one with the keyboard
#[test]
fn a_reload_asks_for_the_log_of_every_window_it_brings_back() {
    let mut state = restored([("layout", json!({ "columns": [["ines"], ["alice"]], "selectedId": "alice" }))]);
    assert!(shown(&state).is_empty(), "nothing is shown before the server says the sessions are there");
    let effects = hear(&mut state, hello(&[session("ines"), session("alice")]));
    assert_eq!((shown(&state), state.opened()), (vec!["ines", "alice"], Some("alice")));
    let mut asked: Vec<&str> = sent(&effects, "log").iter().filter_map(|message| message["sessionId"].as_str()).collect();
    asked.sort_unstable();
    assert_eq!(asked, ["alice", "ines"]);
}

/// keeps the toasts the page raised, not those the server sent and keeps itself
#[test]
fn only_the_windows_own_toasts_are_kept_for_the_logs() {
    let mut state = greeted(&[]);
    hear(&mut state, json!({ "t": "toast", "kind": "error", "text": "read ECONNRESET" }));
    state.act(|desk| desk.toast(ToastKind::Info, "copied"));
    state.tick(1000.0);
    assert_eq!(logged(&state), ["copied"]);
    assert_eq!(state.desk.ui().toasts.len(), 2, "both are on screen");
}

/// empties them when the server says the logs were cleared, not on an empty list alone
#[test]
fn the_windows_toasts_go_when_the_server_cleared_the_logs() {
    let mut state = greeted(&[]);
    state.act(|desk| desk.toast(ToastKind::Info, "copied"));
    state.tick(1000.0);
    hear(&mut state, json!({ "t": "logs", "entries": [] }));
    assert_eq!(logged(&state), ["copied"]);
    hear(&mut state, json!({ "t": "logs", "entries": [], "cleared": true }));
    assert!(logged(&state).is_empty());
}

/// Sessions "lead" and "dev" of one pipeline run, and "other".
fn run() -> State {
    let mut state = State::default();
    hear(&mut state, hello(&[member("lead", "lead"), member("dev", "m1"), session("other")]));
    state
}

/// goes from an agent back to the group conversation in the same window, which stays open
#[test]
fn a_run_goes_from_an_agent_back_to_the_group_in_the_same_window() {
    let mut state = run();
    state.act(|desk| desk.select(Some("lead")));
    state.act(|desk| desk.team_tab("run", "lead", Some("dev"), "lead"));
    assert_eq!(shown(&state), ["dev"]);
    state.act(|desk| desk.team_tab("run", "dev", None, "lead"));
    assert_eq!((shown(&state), state.opened()), (vec!["lead"], Some("lead")));
    assert_eq!(state.desk.ui().team_view("run"), TeamView::Salon);
}

/// shows the pipeline chosen in the list over an enlarged conversation, which goes back to its size
#[test]
fn a_run_chosen_in_the_list_takes_the_enlargement_off() {
    let mut state = run();
    state.act(|desk| desk.select(Some("other")));
    state.act(|desk| desk.show("lead"));
    state.act(|desk| desk.zoom(Some("other")));
    assert_eq!(state.desk.ui().zoomed.as_deref(), Some("other"));
    state.act(|desk| desk.team_tab("run", "lead", None, "lead"));
    assert_eq!((state.desk.ui().zoomed.as_deref(), state.opened()), (None, Some("lead")));
}

/// opens one session alone, closing the others and the enlargement
#[test]
fn one_session_selected_closes_the_others() {
    let mut state = run();
    state.act(|desk| desk.select(Some("other")));
    state.act(|desk| desk.show("lead"));
    state.act(|desk| desk.zoom(Some("other")));
    state.act(|desk| desk.select(Some("lead")));
    assert_eq!((shown(&state), state.opened(), state.desk.ui().zoomed.as_deref()), (vec!["lead"], Some("lead"), None));
}

/// opens a pipeline alone on its group conversation, and brings back a session in its own window
#[test]
fn a_run_shown_alone_is_on_its_group_and_a_session_out_stays_out() {
    let mut state = run();
    state.act(|desk| desk.select(Some("other")));
    state.act(|desk| desk.show("dev"));
    state.act(|desk| desk.team_tab("run", "lead", Some("lead"), "lead"));
    assert_eq!(state.desk.ui().team_view("run"), TeamView::Agent);
    state.act(|desk| desk.show_alone("lead"));
    assert_eq!((shown(&state), state.desk.ui().team_view("run")), (vec!["lead"], TeamView::Salon));

    state.act(|desk| desk.note_out("session:other", true));
    let (_, effects) = state.act(|desk| desk.show_alone("other"));
    assert!(effects.changes.contains(&Change::Desk(Desk::PopOut("session:other".into()))), "{effects:?}");
    assert_eq!(shown(&state), ["lead"]);
}

/// keeps its place beside another window, and its zoom
#[test]
fn a_run_keeps_its_place_and_its_zoom_between_two_conversations() {
    let mut state = run();
    state.act(|desk| desk.select(Some("other")));
    state.act(|desk| desk.show("lead"));
    let place = |state: &State, id: &str| state.desk.ui().columns.concat().iter().position(|other| other == id);
    let before = place(&state, "lead");
    state.act(|desk| desk.zoom(Some("lead")));
    state.act(|desk| desk.team_tab("run", "lead", Some("dev"), "lead"));
    assert_eq!((place(&state, "dev"), state.desk.ui().zoomed.as_deref()), (before, Some("dev")));
    state.act(|desk| desk.team_tab("run", "dev", None, "lead"));
    assert_eq!((place(&state, "lead"), state.desk.ui().zoomed.as_deref()), (before, Some("lead")));
    let mut open = shown(&state);
    open.sort_unstable();
    assert_eq!(open, ["lead", "other"]);
}

/// asks a session on Claude, never one on an agent: no refusal toast answers what the user did not do
#[test]
fn a_view_of_claude_code_is_only_asked_of_a_session_on_claude() {
    let mut state = State::default();
    hear(&mut state, hello(&[session("claude1"), with(session("agent1"), "provider", json!("custom"))]));
    let (asked, effects) = state.act(|desk| desk.inspect("claude1", InspectView::Context));
    assert_eq!((asked, sent(&effects, "inspect").len()), (true, 1));
    for view in [InspectView::Context, InspectView::Usage] {
        let (asked, effects) = state.act(|desk| desk.inspect("agent1", view.clone()));
        assert_eq!((asked, effects.send.len()), (false, 0));
    }
    state.act(|desk| desk.show("agent1"));
    let (_, effects) = state.act(|desk| desk.show_panel(PanelView::Inspect(InspectView::Context)));
    assert!(sent(&effects, "inspect").is_empty());
    assert!(state.desk.ui().toasts.is_empty());
}

/// is not awaited when the request could not be sent
#[test]
fn a_session_is_not_awaited_when_its_request_could_not_leave() {
    let mut state = greeted(&["r1"]);
    state.lost();
    let (_, effects) = state.act(|desk| desk.duplicate("r1"));
    assert!(effects.send.is_empty() && !state.desk.ui().awaiting_new);
    assert_eq!(state.desk.ui().toasts.len(), 1, "and it says why");
}

/// is no longer awaited after an error from the server, or a reconnection
#[test]
fn a_session_is_no_longer_awaited_after_an_error_or_a_reconnection() {
    let mut state = greeted(&["r1"]);
    state.act(|desk| desk.duplicate("r1"));
    assert!(state.desk.ui().awaiting_new);
    hear(&mut state, json!({ "t": "toast", "kind": "error", "text": "refused" }));
    assert!(!state.desk.ui().awaiting_new);
    state.act(|desk| desk.duplicate("r1"));
    hear(&mut state, hello(&[session("r1")]));
    assert!(!state.desk.ui().awaiting_new);
}

/// is the selected session’s only while nothing lies over it
#[test]
fn escape_is_the_sessions_only_while_nothing_lies_over_it() {
    let reaches = |act: fn(&mut super::Click)| {
        let mut state = greeted(&["a"]);
        state.act(act);
        state.desk.ui().escape_reaches_sessions()
    };
    assert!(reaches(|_| {}));
    assert!(!reaches(|desk| desk.set_view(View::Dashboards)));
    assert!(!reaches(|desk| desk.open_automata(true, None, None, false)));
    assert!(!reaches(|desk| desk.open_teams(true, None)));
    assert!(!reaches(|desk| desk.open_recap(true)));
    assert!(!reaches(|desk| desk.open_addons(Some(AddonsPage::Tools))));
    assert!(!reaches(|desk| desk.open_mod_page(Some("m"))));
    assert!(!reaches(|desk| desk.open_settings(true, None, None)));
}

/// ends with no result when it could not be sent, rather than searching for ever
#[test]
fn a_search_that_cannot_leave_ends_with_no_result() {
    let mut state = State::default();
    state.act(|desk| desk.search_threads("deploy"));
    let results = state.desk.ui().search_results.as_ref().expect("an answer");
    assert_eq!((results.query.as_str(), results.hits.len()), ("deploy", 0));
}

#[test]
fn only_the_answer_to_the_latest_search_is_kept() {
    let mut state = greeted(&["a"]);
    let (_, first) = state.act(|desk| desk.search_threads("dep"));
    let (_, second) = state.act(|desk| desk.search_threads("deploy"));
    let id = |effects: &Effects| effects.send[0]["id"].clone();
    hear(&mut state, json!({ "t": "searchResults", "id": id(&first), "query": "dep", "hits": [] }));
    assert!(state.desk.ui().search_results.is_none());
    hear(&mut state, json!({ "t": "searchResults", "id": id(&second), "query": "deploy", "hits": [] }));
    assert_eq!(state.desk.ui().search_results.as_ref().expect("an answer").query, "deploy");
}

#[test]
fn closing_and_opening_again_gives_back_what_was_there() {
    let mut file = File::default();
    let mut state = file.open();
    let sessions = [session("a"), session("b"), session("c")];
    let effects = hear(&mut state, hello(&sessions));
    file.write(&state, &effects);
    assert_eq!(state.opened(), Some("a"), "a first start shows a session");

    let clicks: [fn(&mut super::Click); 9] = [
        |desk| desk.show("a"),
        |desk| desk.show("b"),
        |desk| desk.place_window("c", Rect { left: 0.1, top: 0.2, width: 0.4, height: 0.5 }),
        |desk| desk.focus("a"),
        |desk| desk.set_project("/work/a"),
        |desk| desk.open_automata(false, None, None, false),
        |desk| desk.open_mod("clock"),
        |desk| desk.open_mod_page(Some("board")),
        |desk| desk.open_pip("b", 1),
    ];
    for click in clicks {
        let (_, effects) = state.act(click);
        file.write(&state, &effects);
    }
    let (_, effects) = state.act(|desk| desk.resize_grid(Some(super::GridSizes { columns: vec![0.3, 0.7], rows: vec![vec![1.0], vec![1.0]] })));
    file.write(&state, &effects);
    let effects = state.mark_seen("b", true);
    file.write(&state, &effects);
    let effects = state.write_draft("a", "half typed");
    file.write(&state, &effects);
    let (_, effects) = state.act(|desk| desk.toggle_sound());
    file.write(&state, &effects);

    let mut again = file.open();
    let effects = hear(&mut again, hello(&sessions));
    file.write(&again, &effects);
    let (then, now) = (state.desk.ui(), again.desk.ui());
    assert_eq!((&now.columns, &now.free, &now.grid_sizes), (&then.columns, &then.free, &then.grid_sizes));
    assert_eq!((again.opened(), shown(&again)), (state.opened(), shown(&state)));
    assert_eq!((now.view, now.project.as_str(), now.muted), (View::Focus, "/work/a", true));
    assert_eq!((&now.open_mods, now.mod_page.as_deref(), now.pip.as_ref().map(|pip| (pip.session_id.as_str(), pip.lane))), (&then.open_mods, Some("board"), Some(("b", 1))));
    assert_eq!(again.store.seen(), state.store.seen());
    assert_eq!(again.store.drafts().read("a"), "half typed");
}

#[test]
fn the_view_left_and_an_emptied_window_come_back_as_they_were() {
    let mut file = File::default();
    let mut state = file.open();
    let effects = hear(&mut state, hello(&[session("a")]));
    file.write(&state, &effects);
    let (_, effects) = state.act(|desk| desk.close("a"));
    file.write(&state, &effects);
    let (_, effects) = state.act(|desk| desk.set_view(View::Dashboards));
    file.write(&state, &effects);
    let mut again = file.open();
    hear(&mut again, hello(&[session("a")]));
    assert_eq!((shown(&again).len(), again.opened(), again.desk.ui().view), (0, None, View::Dashboards), "all closed stays all closed");
}

#[test]
fn a_session_gone_while_closed_leaves_no_empty_window() {
    let saved = json!({ "columns": [["a"], ["gone", "b"], ["mod:clock"]], "selectedId": "gone" });
    let windows = json!({ "version": 3, "free": { "boxes": { "lost": { "left": 0.0, "top": 0.0, "width": 0.5, "height": 0.5 } }, "order": ["lost"] }, "sizes": null });
    let mut state = restored([("layout", saved), ("windows", windows), ("mods-open", json!(["clock"])), ("pip", json!({ "sessionId": "gone", "lane": 1 }))]);
    let effects = hear(&mut state, hello(&[session("a"), session("b")]));
    assert_eq!(state.desk.ui().columns, [vec!["a".to_owned()], vec!["b".to_owned()], vec!["mod:clock".to_owned()]]);
    assert_eq!((state.desk.ui().free.clone(), state.opened()), (FreeLayout::default(), Some("a")));
    assert!(state.desk.ui().pip.is_none());
    assert!(["layout", "windows", "pip"].iter().all(|key| kept(&effects).contains(key)), "{:?}", kept(&effects));
}

#[test]
fn a_window_that_floats_alone_comes_back() {
    let mut state = greeted(&["a"]);
    let rect = Rect { left: 0.1, top: 0.1, width: 0.5, height: 0.5 };
    let (_, effects) = state.act(|desk| desk.place_window("a", rect));
    let mut file = File::default();
    file.write(&state, &effects);
    let mut again = file.open();
    hear(&mut again, hello(&[session("a")]));
    assert_eq!((again.desk.ui().free.boxes.get("a"), shown(&again), again.opened()), (Some(&rect), vec!["a"], Some("a")));
}

/// The page's own values: a window taken out reads them and never writes them.
const PAGE_ONLY: [&str; 7] = ["layout", "windows", "seen", "mods-open", "pip", "view", "project"];

#[test]
fn what_is_done_in_a_window_taken_out_writes_none_of_the_pages_values() {
    let mut state = greeted(&["a", "b"]);
    state.act(|desk| desk.show("a"));
    state.act(|desk| desk.show("b"));
    let (_, effects) = state.act(|desk| desk.note_out("session:b", true));
    assert_eq!(shown(&state), ["a"], "it leaves the main window");
    assert_eq!(state.desk.held(), ["a", "b"], "its log is still held: its own window draws it");
    assert!(kept(&effects).contains(&"layout"));

    // what its own window does: it asks for a panel, takes the keyboard, is zoomed, moved, raised
    let clicks: [fn(&mut super::Click); 7] = [
        |desk| desk.set_panel("b", PanelView::Files),
        |desk| desk.focus("b"),
        |desk| desk.zoom(Some("b")),
        |desk| desk.close("b"),
        |desk| desk.raise_window("b"),
        |desk| desk.show_lane("b", 1),
        |desk| desk.open_search(true, ""),
    ];
    for click in clicks {
        let (_, effects) = state.act(click);
        assert!(kept(&effects).iter().all(|key| !PAGE_ONLY.contains(key)), "{:?}", kept(&effects));
    }
    assert_eq!((shown(&state), state.opened()), (vec!["a"], Some("a")));
    assert_eq!(state.desk.ui().panel("b"), PanelView::Files);
}

#[test]
fn a_window_put_back_takes_its_place_again() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.show("a"));
    let (_, effects) = state.act(|desk| desk.pop_out(&OutTarget::Session { session_id: "a".into() }));
    assert_eq!(effects.changes, [Change::Desk(Desk::PopOut("session:a".into()))]);
    assert_eq!(shown(&state), ["a"], "it leaves only once its window is there");
    state.act(|desk| desk.note_out("session:a", true));
    assert!(shown(&state).is_empty() && state.opened().is_none());
    state.act(|desk| desk.put_back(&OutTarget::Session { session_id: "a".into() }));
    assert_eq!((shown(&state), state.opened(), state.desk.ui().out.len()), (vec!["a"], Some("a"), 0));
}

#[test]
fn a_session_opens_beside_while_there_is_room_then_in_place_of_the_one_in_use() {
    let mut state = greeted(&["a", "b", "c", "d", "e"]);
    state.act(|desk| desk.resized(1200.0));
    for id in ["a", "b", "c", "d"] {
        state.act(|desk| desk.show(id));
    }
    assert_eq!(shown(&state).len(), 4, "two columns of two");
    state.act(|desk| desk.show("e"));
    assert_eq!((shown(&state).len(), shown(&state).contains(&"d"), state.opened()), (4, false, Some("e")));

    // the window made narrower: the oldest close
    state.act(|desk| desk.resized(600.0));
    assert_eq!(shown(&state).len(), 2);
    assert!(state.opened().is_some_and(|id| shown(&state).contains(&id)));
}

#[test]
fn a_session_toggled_is_added_beside_then_taken_out() {
    let mut state = greeted(&["a", "b"]);
    state.act(|desk| desk.toggle_open("a"));
    state.act(|desk| desk.toggle_open("b"));
    assert_eq!(shown(&state).len(), 2);
    state.act(|desk| desk.toggle_open("b"));
    assert_eq!((shown(&state), state.opened()), (vec!["a"], Some("a")));
    state.act(|desk| desk.toggle_open("a"));
    assert_eq!(shown(&state), ["a"], "the last one stays");
}

#[test]
fn each_window_keeps_the_tab_it_was_left_on_when_that_is_worth_it() {
    let mut state = greeted(&["a", "b"]);
    state.act(|desk| desk.show("a"));
    state.act(|desk| desk.show_panel(PanelView::Files));
    state.act(|desk| desk.show("b"));
    assert_eq!((state.desk.ui().panel("a"), state.desk.ui().panel("b")), (PanelView::Files, PanelView::Thread));
    state.act(|desk| desk.show_panel(PanelView::Flow));
    state.act(|desk| desk.focus("a"));
    assert_eq!((state.desk.ui().panel("a"), state.desk.ui().panel("b")), (PanelView::Files, PanelView::Thread));
}

/// brings a window back after a reload, once the machine says its sessions
#[test]
fn the_windows_of_a_machine_wait_for_it() {
    let machine = |state: &str| json!({ "t": "machines", "machines": [{ "id": "ab12cd34", "name": "Studio", "state": state }] });
    let theirs = json!({ "t": "machine", "id": "ab12cd34", "sessions": [session("ab12cd34_s")], "hello": {} });
    let mut state = restored([("layout", json!({ "columns": [["ab12cd34_s"]], "selectedId": "ab12cd34_s" }))]);
    let mut greeting = hello(&[session("a")]);
    greeting["machines"] = json!([{ "id": "ab12cd34", "name": "Studio", "state": "connecting" }]);
    let effects = hear(&mut state, greeting);
    assert!(shown(&state).is_empty(), "not there yet: no empty window");
    assert_eq!(state.remembered("awaited"), json!({ "ab12cd34_s": null }));
    assert!(kept(&effects).contains(&"awaited"));

    hear(&mut state, theirs.clone());
    assert_eq!((shown(&state), state.opened()), (vec!["ab12cd34_s"], Some("ab12cd34_s")));
    assert_eq!(state.remembered("awaited"), json!({}));

    // closed to this computer for now: its window waits again, then comes back
    hear(&mut state, machine("revoked"));
    assert!(shown(&state).is_empty());
    assert_eq!(state.remembered("awaited"), json!({ "ab12cd34_s": null }));
    hear(&mut state, machine("online"));
    hear(&mut state, theirs);
    assert_eq!(shown(&state), ["ab12cd34_s"]);

    hear(&mut state, json!({ "t": "machines", "machines": [] }));
    assert!(shown(&state).is_empty());
    assert_eq!(state.remembered("awaited"), json!({}), "removed: nothing waits for it");
}

#[test]
fn a_message_is_refused_out_loud_and_nothing_leaves() {
    let send = |session_id: &str, text: &str| ClientMessage::Send { session_id: session_id.into(), text: text.into(), images: None, files: None, when: None };
    let toast = |state: &State| state.desk.ui().toasts.last().map(|toast| toast.text.clone()).unwrap_or_default();
    let words = &crate::words::t().common.notices;

    let mut state = State::default();
    let (left, effects) = state.act(|desk| desk.send(&send("a", "hello")));
    assert_eq!((left, effects.send.len(), toast(&state).as_str()), (false, 0, words.not_connected));

    let mut state = greeted(&["a"]);
    let (left, _) = state.act(|desk| desk.send(&send("a", &"x".repeat(500_001))));
    assert_eq!((left, toast(&state)), (false, (words.too_long)(500_000.0)));
    let (left, effects) = state.act(|desk| desk.send(&send("a", "hello")));
    assert_eq!((left, sent(&effects, "send").len()), (true, 1));

    let mut greeting = hello(&[session("a")]);
    greeting["machines"] = json!([{ "id": "ab12cd34", "name": "Studio", "state": "offline", "sessions": [session("ab12cd34_s")] }]);
    hear(&mut state, greeting);
    let (left, _) = state.act(|desk| desk.send(&send("ab12cd34_s", "hello")));
    assert_eq!((left, toast(&state)), (false, (words.machine_offline)("Studio")));

    let mut greeting = hello(&[session("a")]);
    greeting["device"] = json!({ "id": "d", "name": "Phone", "scope": { "messages": ["send"], "preferences": [], "full": false } });
    hear(&mut state, greeting);
    let (left, _) = state.act(|desk| desk.send(&ClientMessage::Forget { session_id: "a".into(), branch: None }));
    assert_eq!((left, toast(&state).as_str()), (false, words.not_from_phone));
}

#[test]
fn a_double_click_does_not_answer_the_next_request() {
    let mut state = greeted(&["a"]);
    let mut answer = |request: &str, now: f64| state.act(|desk| desk.answer_permission("a", request, PermissionDecision::Deny, now));
    assert!(answer("1", 10_000.0).0);
    let (left, effects) = answer("2", 10_399.0);
    assert!(!left && effects.send.is_empty());
    assert!(!state.act(|desk| desk.answer_questions("a", "2", BTreeMap::new(), 10_300.0)).0, "one guard for both");
    assert!(state.act(|desk| desk.answer_questions("a", "2", BTreeMap::new(), 10_400.0)).0);
}

fn options(cwd: &str) -> SessionOptions {
    SessionOptions { cwd: cwd.into(), extras: SessionExtras::default() }
}

#[test]
fn the_session_asked_for_opens_when_it_shows() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.show("a"));
    state.act(|desk| desk.open_new_session(Some(Default::default())));
    assert!(state.desk.ui().launcher_open, "beside the open one");
    let (left, _) = state.act(|desk| desk.create(options("/work/new"), None));
    assert!(left);
    state.act(|desk| desk.set_project("/work/a"));
    hear(&mut state, json!({ "t": "session", "session": session("new") }));
    assert_eq!((state.opened(), shown(&state).len(), state.desk.ui().launcher_open), (Some("new"), 2, false));
    assert_eq!(state.desk.ui().project, "/work/new", "the filter follows it");
    hear(&mut state, json!({ "t": "session", "session": session("another") }));
    assert_eq!(state.opened(), Some("new"), "only the one asked for");
}

#[test]
fn a_folder_that_needs_trust_asks_then_asks_again() {
    let mut state = greeted(&[]);
    state.act(|desk| desk.create(options("/work/x"), None));
    hear(&mut state, json!({ "t": "trustNeeded", "cwd": "/work/x", "code": { "hooks": ["a"] } }));
    assert_eq!(state.desk.ui().trust.as_ref().expect("a question").cwd, "/work/x");
    let effects = state.answer_trust(Some(crate::protocol::Trust::Folder));
    assert_eq!(sent(&effects, "create")[0]["options"]["trust"], "folder");
    assert!(state.desk.ui().trust.is_none() && state.desk.ui().awaiting_new);

    hear(&mut state, json!({ "t": "trustNeeded", "cwd": "/work/x", "code": {} }));
    let effects = state.answer_trust(None);
    assert!(effects.send.is_empty() && !state.desk.ui().awaiting_new);
}

#[test]
fn a_session_asked_of_a_machine_that_went_is_told_as_maybe_started() {
    let mut greeting = hello(&[]);
    greeting["machines"] = json!([{ "id": "ab12cd34", "name": "Studio", "state": "online" }]);
    let mut state = State::default();
    hear(&mut state, greeting.clone());
    hear(&mut state, json!({ "t": "machine", "id": "ab12cd34", "sessions": [], "hello": {} }));
    let (left, effects) = state.act(|desk| desk.create(options("/work/x"), Some("ab12cd34".into())));
    assert!(left && effects.send[0]["options"]["ref"].is_string());
    assert!(state.desk.ui().machine_start.is_some());
    // the connection went with the request: what was typed stays, and it says so
    state.lost();
    hear(&mut state, greeting);
    assert!(state.desk.ui().machine_start.is_none());
    let words = (crate::words::t().composer.launcher.may_not_have_started)("Studio");
    assert_eq!(state.desk.ui().toasts.last().map(|toast| &toast.text), Some(&words));
}

#[test]
fn the_session_a_machine_tells_back_opens() {
    let mut greeting = hello(&[]);
    greeting["machines"] = json!([{ "id": "ab12cd34", "name": "Studio", "state": "online" }]);
    let mut state = State::default();
    hear(&mut state, greeting);
    hear(&mut state, json!({ "t": "machine", "id": "ab12cd34", "sessions": [], "hello": {} }));
    let (_, effects) = state.act(|desk| desk.create(options("/work/x"), Some("ab12cd34".into())));
    let asked = effects.send[0]["options"]["ref"].clone();
    let theirs = with(with(session("ab12cd34_s"), "machine", json!("ab12cd34")), "ref", asked);
    let effects = hear(&mut state, json!({ "t": "session", "session": theirs }));
    assert!(effects.changes.contains(&Change::Desk(Desk::Started)), "{effects:?}");
    assert_eq!((state.opened(), state.desk.ui().machine_start.is_none()), (Some("ab12cd34_s"), true));
}

#[test]
fn toasts_go_by_themselves_the_same_words_once_and_four_at_most() {
    let mut state = State::default();
    for text in ["one", "two", "one"] {
        state.act(|desk| desk.toast(ToastKind::Info, text));
    }
    state.act(|desk| desk.toast(ToastKind::Error, "broken"));
    let said = |state: &State| state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect::<Vec<_>>();
    assert_eq!(said(&state), ["two", "one", "broken"]);
    state.tick(1000.0);
    state.tick(5499.0);
    assert_eq!(said(&state).len(), 3);
    state.tick(5500.0);
    assert_eq!(said(&state), ["broken"], "an error stays longer");
    state.tick(9000.0);
    assert!(said(&state).is_empty());
    for text in ["1", "2", "3", "4", "5"] {
        state.act(|desk| desk.toast(ToastKind::Info, text));
    }
    assert_eq!(said(&state), ["2", "3", "4", "5"]);
    let first = state.desk.ui().toasts[0].id;
    state.act(|desk| desk.dismiss_toast(first));
    assert_eq!(said(&state), ["3", "4", "5"]);
}

#[test]
fn a_pipeline_launched_shows_its_lead_and_one_refused_reopens_its_page() {
    let mut state = run();
    state.act(|desk| desk.open_teams(true, Some("t")));
    let (left, _) = state.launch_team("t", "do it", None);
    assert!(left && !state.desk.ui().teams_open);
    hear(&mut state, json!({ "t": "teamError", "error": "no lead" }));
    assert_eq!((state.desk.ui().teams_open, state.desk.ui().team_id.as_deref(), state.teams.team_error()), (true, Some("t"), Some("no lead")));

    state.act(|desk| desk.open_new_session(Some(NewSessionDraft::default())));
    state.launch_team("t", "do it", None);
    assert!(state.desk.ui().launcher_open, "until its run is there");
    let launched = json!({ "id": "new", "teamId": "t", "teamName": "Team", "leadSessionId": "lead", "members": [] });
    hear(&mut state, json!({ "t": "teams", "state": { "teams": [], "runs": [launched] } }));
    assert_eq!((state.opened(), state.desk.ui().launcher_open), (Some("lead"), false));
}

#[test]
fn what_a_pipeline_writer_ends_with_is_said() {
    let mut state = greeted(&["a"]);
    let (asked, _) = state.edit(|state, effects| state.teams.describe_team(&state.store, "", "a release", options("/work"), effects));
    assert!(asked);
    let writer = with(with(session("w"), "hidden", json!(true)), "state", json!("done"));
    hear(&mut state, json!({ "t": "session", "session": writer }));
    let words = &crate::words::t().teams.describe;
    assert_eq!(state.desk.ui().toasts.last().map(|toast| (toast.kind, toast.text.as_str())), Some((ToastKind::Info, words.unchanged)));

    // a folder that was not trusted after all: nobody is writing any more
    state.edit(|state, effects| state.teams.describe_team(&state.store, "t", "a release", options("/work"), effects));
    state.act(|desk| desk.create(options("/work"), None));
    hear(&mut state, json!({ "t": "trustNeeded", "cwd": "/work", "code": {} }));
    state.answer_trust(None);
    let (again, _) = state.edit(|state, effects| state.teams.describe_team(&state.store, "t", "again", options("/work"), effects));
    assert!(again);
}

#[test]
fn an_automation_asked_for_goes_again_once_its_folder_is_trusted() {
    let mut state = greeted(&["a"]);
    let (asked, _) = state.describe_team(crate::state::teams::NEW_AUTOMATION, "every morning", options("/work"));
    assert!(asked);
    hear(&mut state, json!({ "t": "trustNeeded", "cwd": "/work", "code": {} }));
    let again = state.answer_trust(Some(Trust::Folder)).send;
    assert_eq!((&again[0]["options"]["background"], &again[0]["options"]["trust"]), (&json!("automation"), &json!("folder")));
}

#[test]
fn what_was_put_off_comes_back() {
    let mut file = File::default();
    let mut state = file.open();
    hear(&mut state, hello(&[with(session("a"), "pending", json!([{ "id": "1", "text": "push", "since": 1 }]))]));
    let (_, effects) = state.edit(|state, effects| state.list.put_off(&state.store.sessions()[0], effects));
    assert_eq!(kept(&effects), ["pendingLater"]);
    file.write(&state, &effects);
    let mut again = file.open();
    assert_eq!(again.list.later(), state.list.later());
    assert!(!again.list.later().is_empty());
    hear(&mut again, hello(&[]));
}

#[test]
fn a_tester_that_goes_to_a_page_floats_until_dismissed() {
    let mut state = State::default();
    let working = with(session("a"), "state", json!("work"));
    hear(&mut state, hello(&[working]));
    let page = |url: &str, lane: u64| json!({ "t": "browser", "sessionId": "a", "lane": lane, "browser": { "tabs": [{ "id": "1", "url": url, "title": "" }], "active": "1" } });
    hear(&mut state, page("https://example.com/", 0));
    assert!(state.desk.ui().pip.is_none(), "the session's own browser only lights its globe");
    hear(&mut state, page("https://example.com/", 1));
    assert_eq!(state.desk.ui().pip.as_ref().map(|pip| pip.lane), Some(1));
    state.act(|desk| desk.dismiss_pip());
    hear(&mut state, page("https://example.com/next", 1));
    assert!(state.desk.ui().pip.is_none(), "closed by the user: not while its turn goes on");
    state.act(|desk| desk.open_pip("a", 1));
    hear(&mut state, json!({ "t": "browser", "sessionId": "a", "lane": 1, "browser": null }));
    assert!(state.desk.ui().pip.is_none(), "nothing left to float");
}

#[test]
fn a_session_rings_when_it_starts_waiting_and_counts_as_seen_when_looked_at() {
    let mut state = greeted(&["a", "b"]);
    state.act(|desk| desk.show("a"));
    let done = |id: &str, seq: u64| json!({ "t": "session", "session": with(session(id), "lastSeq", json!(seq)) });
    let work = |id: &str| json!({ "t": "session", "session": with(session(id), "state", json!("work")) });
    hear(&mut state, work("b"));
    let effects = hear(&mut state, done("b", 9));
    assert!(effects.changes.contains(&Change::Desk(Desk::Chime { blocked: false })), "{effects:?}");
    // the one with the keyboard is seen as it speaks
    let effects = hear(&mut state, done("a", 9));
    assert_eq!(state.store.seen().get("a"), Some(&9));
    assert!(effects.changes.contains(&Change::Store(store::Change::Seen)) && kept(&effects).contains(&"seen"));
    // unless the window is behind: it waits for the user to come back
    state.presence(false, true);
    hear(&mut state, done("a", 12));
    assert_eq!(state.store.seen().get("a"), Some(&9));
    let effects = state.presence(true, true);
    assert_eq!((state.store.seen().get("a"), sent(&effects, "seen").len()), (Some(&12), 1));
    let effects = hear(&mut state, json!({ "t": "session", "session": with(session("b"), "state", json!("error")) }));
    assert!(effects.changes.contains(&Change::Desk(Desk::ErrorChime)), "{effects:?}");
    state.act(|desk| desk.toggle_sound());
    hear(&mut state, work("b"));
    let effects = hear(&mut state, done("b", 30));
    assert!(!effects.changes.iter().any(|change| matches!(change, Change::Desk(Desk::Chime { .. }))));
    // turned on again: a sample; then a session that asks rings twice
    let (_, effects) = state.act(|desk| desk.toggle_sound());
    assert!(effects.changes.contains(&Change::Desk(Desk::Chime { blocked: false })), "{effects:?}");
    let effects = hear(&mut state, json!({ "t": "session", "session": with(session("b"), "state", json!("perm")) }));
    assert!(effects.changes.contains(&Change::Desk(Desk::Chime { blocked: true })), "{effects:?}");
}

#[test]
fn only_the_news_the_user_wants_makes_a_sound() {
    let turn = |id: &str, seq: u64| json!({ "t": "session", "session": with(session(id), "lastSeq", json!(seq)) });
    let to = |id: &str, state: &str| json!({ "t": "session", "session": with(session(id), "state", json!(state)) });
    let question = json!({ "t": "session", "session": with(with(session("b"), "state", json!("perm")), "permissions", json!([{ "requestId": "r", "toolName": "AskUserQuestion", "input": {}, "questions": [] }])) });
    // what is turned off, then whether a finished turn, a question, a permission and an error are heard
    for (off, wanted) in [("notifyDone", [false, true, true, true]), ("notifyAsks", [true, false, false, true]), ("notifyErrors", [true, true, true, false])] {
        let mut state = greeted(&["a", "b"]);
        state.act(|desk| desk.show("a"));
        hear(&mut state, json!({ "t": "preferences", "preferences": { (off): false } }));
        let news = [turn("b", 9), question.clone(), to("b", "perm"), to("b", "error")];
        let heard = news.map(|news| {
            hear(&mut state, to("b", "work"));
            hear(&mut state, news).changes.iter().any(|change| matches!(change, Change::Desk(Desk::Chime { .. } | Desk::ErrorChime)))
        });
        assert_eq!(heard, wanted, "without {off}");
    }
}

#[test]
fn a_mod_asked_for_opens_once_made() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.create_mod("a clock", false));
    hear(&mut state, json!({ "t": "modCreated", "id": "clock", "sessionId": "s" }));
    assert_eq!(state.desk.ui().open_mods, ["clock"]);
    assert!(state.desk.ui().columns.concat().contains(&"mod:clock".to_owned()));
}

#[test]
fn a_window_moved_and_docked_again_is_remembered() {
    let mut state = greeted(&["a", "b"]);
    state.act(|desk| desk.show("a"));
    state.act(|desk| desk.show("b"));
    let (_, effects) = state.act(|desk| desk.move_window("b", DropSlot { column: 1, row: 1, side: None }));
    assert!(kept(&effects).contains(&"layout"));
    assert_eq!(state.desk.ui().columns.len(), 1);
    state.act(|desk| desk.place_window("b", Rect { left: 0.0, top: 0.0, width: 0.5, height: 0.5 }));
    assert_eq!(state.desk.ui().columns.concat(), ["a"]);
    let (docked, _) = state.act(|desk| desk.dock_window("b", Some(DropSlot { column: 0, row: 0, side: Some(Beside::Before) })));
    assert!(docked && state.desk.ui().free.boxes.is_empty());
    assert_eq!(state.desk.ui().columns.concat(), ["b", "a"]);
}

#[test]
fn a_screen_remembers_what_is_its_own() {
    let mut file = File::default();
    let mut state = file.open();
    let (_, effects) = state.act(|desk| desk.keep("listWidth", json!(420)));
    assert_eq!(kept(&effects), ["listWidth"]);
    file.write(&state, &effects);
    let (_, effects) = state.act(|desk| {
        desk.keep("listWidth", json!(420));
        desk.keep("layout", json!("not the screen's"));
    });
    assert!(effects.changes.is_empty(), "the same again, or a key of the desk's: nothing");
    assert_eq!(file.open().desk.kept("listWidth"), Some(&json!(420)));
}

#[test]
fn what_could_not_be_done_beside_a_conversation_is_said() {
    let words = &crate::words::t().common.notices;
    let said = |state: &State| state.desk.ui().toasts.last().map(|toast| toast.text.clone()).unwrap_or_default();
    let mut state = State::default();
    let (_, effects) = state.edit(|state, effects| state.workspace.tabs.open_tab("a", None, None, &state.store, effects));
    assert!(effects.changes.contains(&Change::Desk(Desk::Toasts)), "{effects:?}");
    assert_eq!(said(&state), words.not_connected);
}

#[test]
fn a_mod_opens_the_way_the_user_chose_for_it() {
    let clock = json!({ "id": "clock", "name": "Clock", "url": "http://clock.localhost:1/", "width": 300 });
    let mut greeting = hello(&[session("a")]);
    greeting["mods"] = json!([clock]);
    let mut state = State::default();
    hear(&mut state, greeting);
    state.act(|desk| desk.toggle_mod("clock", 1200.0));
    assert_eq!(state.desk.ui().mod_page.as_deref(), Some("clock"), "a page until the user chose otherwise");
    state.act(|desk| desk.toggle_mod("clock", 1200.0));
    assert_eq!((state.desk.ui().mod_page.as_deref(), state.desk.ui().open_mods.len()), (None, 0));

    let (_, effects) = state.act(|desk| desk.open_mod_as("clock", ModOpening::Floating, 1200.0));
    assert!(["mod-opening:clock", "mod-placement:clock"].iter().all(|key| kept(&effects).contains(key)), "{:?}", kept(&effects));
    assert_eq!((state.desk.ui().open_mods.len(), state.desk.ui().columns.concat()), (1, vec!["a".to_owned()]), "floating, not docked");
    assert_eq!(state.desk.kept("mod-placement:clock").map(|placement| &placement["left"]), Some(&json!(876.0)));
    state.act(|desk| desk.toggle_mod("clock", 1200.0));
    state.act(|desk| desk.toggle_mod("clock", 1200.0));
    assert_eq!(state.desk.ui().mod_page, None, "and floating again the next time");
    state.act(|desk| desk.open_mod_as("clock", ModOpening::Beside, 1200.0));
    assert!(state.desk.ui().columns.concat().contains(&"mod:clock".to_owned()));
}

#[test]
fn the_terminals_height_comes_back() {
    let mut file = File::default();
    let mut state = file.open();
    let (_, effects) = state.edit(|state, effects| state.workspace.tabs.set_height(333.0, effects));
    assert_eq!(kept(&effects), ["terminalHeight"]);
    file.write(&state, &effects);
    assert_eq!(file.open().workspace.tabs.height(), 333.0);
}

#[test]
fn a_height_nobody_chose_is_not_written() {
    let mut state = greeted(&["a"]);
    let effects = hear(&mut state, json!({ "t": "terminalTabs", "available": true, "tabs": [] }));
    assert!(kept(&effects).is_empty(), "{:?}", kept(&effects));
}

/// taken by the rules' screen once: opened again later, it finds nothing to fill
#[test]
fn a_rule_made_from_a_session_is_taken_once() {
    let mut state = State::default();
    hear(&mut state, hello(&[with(session("ada"), "tags", json!(["Acme"]))]));
    state.act(|desk| desk.make_rule("ada"));
    let (draft, _) = state.act(|desk| desk.take_rule_draft());
    assert_eq!(draft.expect("a draft").tags, ["Acme"]);
    let (draft, _) = state.act(|desk| desk.take_rule_draft());
    assert_eq!(draft, None);
}

// src/state/machines.test.ts: what the window asked for and waits on.

const M: &str = "abcd1234";

fn theirs(id: &str) -> Value {
    with(session(&format!("{M}_{id}")), "machine", json!(M))
}

fn asked_for(id: &str, reference: &str) -> Value {
    json!({ "t": "session", "session": with(theirs(id), "ref", json!(reference)) })
}

/// This computer's hello, with what it says of the machine and the sessions it has of it.
fn linked_hello(sessions: &[Value]) -> Value {
    let mut greeting = hello(&[session("here")]);
    greeting["machines"] = json!([{ "id": M, "name": "Studio", "state": "online", "sessions": sessions }]);
    greeting
}

fn snapshot(sessions: &[Value]) -> Value {
    json!({ "t": "machine", "id": M, "sessions": sessions, "hello": {} })
}

/// A window with the machine linked, which asked it for a session: the state and the id it gave the request.
fn asked() -> (State, String) {
    let mut state = State::default();
    hear(&mut state, linked_hello(&[]));
    hear(&mut state, snapshot(&[theirs("s1")]));
    let (left, effects) = state.act(|desk| desk.create(options("/srv/app"), Some(M.into())));
    assert!(left);
    let reference = sent(&effects, "create")[0]["options"]["ref"].as_str().expect("an id").to_owned();
    (state, reference)
}

fn waiting(state: &State) -> bool {
    state.desk.ui().machine_start.as_ref().is_some_and(|start| start.machine == M)
}

fn trust_needed(machine: Option<&str>) -> Value {
    let mut message = json!({ "t": "trustNeeded", "cwd": "/srv/app", "code": { "hooks": ["SessionStart"] } });
    if let Some(machine) = machine {
        message["machine"] = json!(machine);
    }
    message
}

/// names the machine, and waits until the session it asked for shows there
#[test]
fn a_session_of_a_machine_is_waited_for_until_that_one_shows() {
    let (mut state, reference) = asked();
    assert!(waiting(&state));
    hear(&mut state, json!({ "t": "session", "session": session("mine") }));
    hear(&mut state, json!({ "t": "session", "session": theirs("s8") }));
    hear(&mut state, asked_for("s7", "another-page"));
    assert!(waiting(&state), "someone else's session is not the one asked for");
    hear(&mut state, asked_for("s9", &reference));
    assert!(!waiting(&state));
    assert_eq!(state.opened(), Some("abcd1234_s9"));
}

/// waits on through an error about anything else, of that machine or of this computer
#[test]
fn another_error_does_not_end_the_wait_for_a_machine() {
    let (mut state, reference) = asked();
    hear(&mut state, json!({ "t": "toast", "kind": "error", "text": "no such file", "machine": M }));
    hear(&mut state, json!({ "t": "toast", "kind": "error", "text": "read ECONNRESET" }));
    assert!(waiting(&state));
    hear(&mut state, asked_for("s9", &reference));
    assert_eq!(state.opened(), Some("abcd1234_s9"));
}

/// waits no more once its request is refused, by the machine or by this computer
#[test]
fn a_refused_request_ends_the_wait_for_a_machine() {
    for machine in [Some(M), None] {
        let (mut state, reference) = asked();
        let mut toast = json!({ "t": "toast", "kind": "error", "text": "no such folder", "ref": reference });
        if let Some(machine) = machine {
            toast["machine"] = json!(machine);
        }
        hear(&mut state, toast);
        assert!(!waiting(&state), "{machine:?}");
        assert_ne!(state.opened(), Some("abcd1234_s9"));
    }
}

/// is not taken for another the machine says once the link is back
#[test]
fn another_session_told_again_by_the_machine_is_not_the_one_asked_for() {
    let (mut state, reference) = asked();
    hear(&mut state, snapshot(&[theirs("s1"), theirs("s8")]));
    assert!(waiting(&state));
    hear(&mut state, snapshot(&[theirs("s1"), theirs("s8"), with(theirs("s9"), "ref", json!(reference))]));
    assert!(!waiting(&state));
    assert_eq!(state.opened(), Some("abcd1234_s9"));
}

/// says it may not have started when this computer’s server is found again without it
#[test]
fn a_server_found_again_without_the_session_says_it_may_not_have_started() {
    let (mut state, _) = asked();
    hear(&mut state, linked_hello(&[theirs("s8")]));
    assert!(!waiting(&state));
    let words = (crate::words::t().composer.launcher.may_not_have_started)("Studio");
    assert_eq!(state.desk.ui().toasts.last().map(|toast| &toast.text), Some(&words));
}

/// opens it when this computer’s server, found again, already has it
#[test]
fn a_server_found_again_with_the_session_opens_it() {
    let (mut state, reference) = asked();
    hear(&mut state, linked_hello(&[with(theirs("s9"), "ref", json!(reference))]));
    assert!(!waiting(&state));
    assert_eq!(state.opened(), Some("abcd1234_s9"));
    assert!(state.desk.ui().toasts.is_empty());
}

/// waits no more once the machine cannot be worked with
#[test]
fn a_machine_that_cannot_be_worked_with_ends_the_wait() {
    let (mut state, _) = asked();
    hear(&mut state, json!({ "t": "machines", "machines": [{ "id": M, "name": "Studio", "state": "older" }] }));
    assert!(!waiting(&state));
    assert_ne!(state.opened(), Some("abcd1234_s9"));
}

/// asks before trusting a folder of the machine, and sends the answer there
#[test]
fn a_folder_of_a_machine_is_asked_about_and_answered_there() {
    let (mut state, _) = asked();
    hear(&mut state, trust_needed(Some(M)));
    assert_eq!(state.desk.ui().trust.as_ref().expect("a question").machine.as_deref(), Some(M));
    let effects = state.answer_trust(Some(crate::protocol::Trust::Folder));
    let create = sent(&effects, "create")[0].clone();
    assert_eq!((create["machine"].as_str(), create["options"]["trust"].as_str()), (Some(M), Some("folder")));
    hear(&mut state, asked_for("s9", create["options"]["ref"].as_str().expect("an id")));
    assert_eq!(state.opened(), Some("abcd1234_s9"));
}

/// waits no more once the trust is refused
#[test]
fn a_refused_trust_ends_the_wait_for_a_machine() {
    let (mut state, _) = asked();
    hear(&mut state, trust_needed(Some(M)));
    let effects = state.answer_trust(None);
    assert!(effects.send.is_empty() && !waiting(&state));
}

/// keeps waiting while a session is started on this computer, whose own trust is asked here
#[test]
fn a_session_started_here_leaves_the_wait_for_a_machine() {
    let (mut state, reference) = asked();
    state.act(|desk| desk.create(options("/srv/app"), None));
    hear(&mut state, trust_needed(None));
    assert_eq!(state.desk.ui().trust.as_ref().expect("a question").machine, None);
    let effects = state.answer_trust(Some(crate::protocol::Trust::Folder));
    assert!(sent(&effects, "create")[0].get("machine").is_none(), "{:?}", effects.send);
    hear(&mut state, asked_for("s9", &reference));
    assert_eq!(state.opened(), Some("abcd1234_s9"));
}

/// takes no question of trust from a machine nothing was asked of
#[test]
fn a_machine_nothing_was_asked_of_asks_no_trust() {
    let mut state = State::default();
    hear(&mut state, linked_hello(&[]));
    state.act(|desk| desk.create(options("/srv/app"), None));
    hear(&mut state, trust_needed(Some(M)));
    assert!(state.desk.ui().trust.is_none());
}

/// when a session just asked for is opened: one of the other computer appearing meanwhile is not it
#[test]
fn a_session_of_the_other_computer_is_not_the_one_just_asked_for() {
    let mut state = State::default();
    hear(&mut state, linked_hello(&[]));
    hear(&mut state, snapshot(&[theirs("s1")]));
    state.act(|desk| desk.create(options("/work/app"), None));
    let opened = state.opened().map(str::to_owned);
    hear(&mut state, json!({ "t": "session", "session": theirs("new") }));
    assert_eq!(state.opened(), opened.as_deref());
    hear(&mut state, json!({ "t": "session", "session": session("new") }));
    assert_eq!(state.opened(), Some("new"));
    state.act(|desk| desk.duplicate("abcd1234_s1"));
    hear(&mut state, json!({ "t": "session", "session": session("other") }));
    hear(&mut state, json!({ "t": "session", "session": theirs("copy") }));
    assert_eq!(state.opened(), Some("abcd1234_copy"));
}

/// are asked of that machine, and the panel knows whose they are
#[test]
fn the_branches_of_a_machine_are_asked_of_it() {
    let mut state = State::default();
    hear(&mut state, linked_hello(&[]));
    hear(&mut state, snapshot(&[theirs("s1")]));
    let (_, effects) = state.act(|desk| desk.open_branches(Some("/work/app"), Some(M)));
    assert_eq!(state.desk.ui().branches_for, Some(("/work/app".into(), Some(M.into()))));
    assert_eq!(sent(&effects, "branches")[0]["machine"], M);
    let (_, effects) = state.act(|desk| desk.open_branches(Some("/work/app"), None));
    assert_eq!(state.desk.ui().branches_for, Some(("/work/app".into(), None)));
    assert!(sent(&effects, "branches")[0].get("machine").is_none());
    state.act(|desk| desk.open_branches(None, None));
    assert_eq!(state.desk.ui().branches_for, None);
}

/// The page that lies over the sessions.
fn page(state: &State) -> &'static str {
    let ui = state.desk.ui();
    let pages = [
        (ui.mod_page.is_some(), "mod"),
        (ui.view == View::Dashboards, "dashboards"),
        (ui.addons == Some(AddonsPage::Tools), "tools"),
        (ui.addons == Some(AddonsPage::Mods), "mods"),
        (ui.automata_open, "automations"),
        (ui.teams_open, "pipelines"),
        (ui.recap_open, "recap"),
    ];
    let shown: Vec<&str> = pages.iter().filter(|(open, _)| *open).map(|(_, name)| *name).collect();
    assert!(shown.len() < 2, "{shown:?} at once");
    shown.first().copied().unwrap_or("sessions")
}

/// Opens one of the pages by its name, as its button does.
fn turn(desk: &mut super::Click, to: &str) {
    match to {
        "mod" => desk.open_mod_page(Some("clock")),
        "dashboards" => desk.set_view(View::Dashboards),
        "tools" => desk.open_addons(Some(AddonsPage::Tools)),
        "mods" => desk.open_addons(Some(AddonsPage::Mods)),
        "automations" => desk.open_automata(true, None, None, false),
        "pipelines" => desk.open_teams(true, None),
        "recap" => desk.open_recap(true),
        _ => desk.set_view(View::Focus),
    }
}

#[test]
fn each_page_closes_the_one_before() {
    let all = ["mod", "dashboards", "tools", "mods", "automations", "pipelines", "recap", "sessions"];
    for before in all {
        for after in all {
            let mut state = greeted(&["a"]);
            state.act(|desk| turn(desk, before));
            state.act(|desk| turn(desk, after));
            assert_eq!(page(&state), after, "over {before}");
        }
    }
}

#[test]
fn a_session_shown_or_asked_for_closes_the_page_of_the_tools() {
    for act in [
        |desk: &mut super::Click| desk.show("a"),
        |desk: &mut super::Click| desk.show_alone("a"),
        |desk: &mut super::Click| desk.open_new_session(Some(super::NewSessionDraft::default())),
    ] {
        let mut state = greeted(&["a", "b"]);
        state.act(|desk| desk.open_addons(Some(AddonsPage::Tools)));
        state.act(act);
        assert_eq!(page(&state), "sessions");
    }
}

#[test]
fn a_new_session_asked_for_from_the_dashboards_leaves_them_and_the_sessions_open() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.set_view(View::Dashboards));
    state.act(|desk| desk.open_new_session(Some(super::NewSessionDraft::default())));
    assert!(state.desk.ui().launcher_open && state.desk.ui().view == View::Focus);
    assert_eq!(shown(&state), ["a"]);
}

#[test]
fn the_recap_gives_the_page_of_the_mods_back() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.open_addons(Some(AddonsPage::Mods)));
    state.act(|desk| desk.open_recap(true));
    state.act(|desk| desk.open_recap(false));
    assert_eq!(page(&state), "mods");
    state.act(|desk| desk.open_addons(None));
    assert_eq!(page(&state), "sessions");
}

#[test]
fn the_settings_of_a_mod_open_beside_the_page_of_the_mods_or_over_the_dashboards() {
    let settings = |state: &State| state.desk.ui().mod_settings.clone();
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.open_mod_settings(Some("clock")));
    assert_eq!((page(&state), settings(&state).as_deref()), ("mods", Some("clock")), "from anywhere");
    state.act(|desk| desk.open_mod_settings(None));
    assert_eq!((page(&state), settings(&state)), ("mods", None), "closed, the page stays");
    state.act(|desk| desk.open_mod_settings(Some("clock")));
    state.act(|desk| desk.show("a"));
    assert_eq!((page(&state), settings(&state)), ("sessions", None), "left with the page");
    state.act(|desk| desk.set_view(View::Dashboards));
    state.act(|desk| desk.open_mod_settings(Some("clock")));
    assert_eq!((page(&state), settings(&state).as_deref()), ("dashboards", Some("clock")), "a drawer of the dashboards");
}

/// keeps the open session marked as unread until the user goes back to it
#[test]
fn a_session_marked_as_unread_stays_so_until_the_user_goes_to_it() {
    let mut state = greeted(&["mac"]);
    assert_eq!(state.store.seen().get("mac"), Some(&5));
    let marked = with(with(session("mac"), "seenSeq", json!(5)), "unread", json!(true));
    let effects = hear(&mut state, json!({ "t": "session", "session": marked }));
    assert!(sent(&effects, "seen").is_empty());
    assert!(state.mark_seen("mac", true).send.is_empty());
    let ((), effects) = state.act(|desk| desk.focus("mac"));
    assert_eq!(sent(&effects, "seen"), [&json!({ "t": "seen", "sessionId": "mac", "seq": 5 })]);
}

#[test]
fn a_session_marked_as_unread_is_not_seen_by_the_window_that_comes_back_with_it() {
    let mut state = restored([("layout", json!({ "columns": [["a"]], "selectedId": "a" })), ("seen", json!({ "a": 5 }))]);
    let effects = hear(&mut state, hello(&[with(session("a"), "unread", json!(true))]));
    assert_eq!((state.opened(), sent(&effects, "seen").len()), (Some("a"), 0));
}

/// shows an agent in the window taken out, then the group conversation again
#[test]
fn a_window_taken_out_goes_to_an_agent_and_back_to_the_group() {
    let mut state = run();
    state.act(|desk| desk.select(Some("other")));
    state.act(|desk| desk.note_out("session:lead", true));
    let columns = state.desk.ui().columns.clone();
    state.act(|desk| desk.team_tab_alone("run", "lead", Some("dev"), "lead"));
    let ui = state.desk.ui();
    assert_eq!((ui.alone("lead"), ui.team_view("run")), ("dev", TeamView::Agent));
    assert_eq!(state.desk.held(), ["other", "dev"], "the conversation it shows is followed");
    state.act(|desk| desk.team_tab_alone("run", "lead", None, "lead"));
    let ui = state.desk.ui();
    assert_eq!((ui.alone("lead"), ui.team_view("run")), ("lead", TeamView::Salon));
    assert_eq!((&ui.columns, state.opened()), (&columns, Some("other")), "the main window is left as it is");
}

#[test]
fn a_window_taken_out_shows_its_own_session_once_the_agent_is_gone_or_it_was_closed() {
    let on_dev = || {
        let mut state = run();
        state.act(|desk| desk.note_out("session:lead", true));
        state.act(|desk| desk.team_tab_alone("run", "lead", Some("dev"), "lead"));
        state
    };
    let mut state = on_dev();
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "dev" }));
    assert_eq!(state.desk.ui().alone("lead"), "lead");
    let mut state = on_dev();
    state.act(|desk| desk.note_out("session:lead", false));
    assert_eq!(state.desk.ui().alone("lead"), "lead");
    // a window that is not out shows nothing
    state.act(|desk| desk.team_tab_alone("run", "lead", Some("dev"), "lead"));
    assert_eq!(state.desk.ui().alone("lead"), "lead");
}

/// opens the group conversation on its lead, whichever of its agents asked for it
#[test]
fn a_group_opens_on_its_lead_whichever_agent_asked() {
    for ask in [|desk: &mut super::Click| desk.show("dev"), |desk: &mut super::Click| desk.show_alone("dev")] {
        let mut state = run();
        state.act(|desk| desk.select(None));
        state.act(ask);
        assert_eq!(shown(&state), ["lead"]);
    }
}

#[test]
fn a_simulator_floats_goes_back_to_its_tab_and_leaves_with_its_device() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.show_panel(PanelView::Simulator));
    state.act(|desk| desk.open_pip("a", SIMULATOR_LANE));
    assert_eq!(state.desk.ui().panel("a"), PanelView::Thread, "it left its panel");
    state.act(|desk| desk.dock_pip());
    assert_eq!((state.desk.ui().panel("a"), state.desk.ui().lanes.get("a")), (PanelView::Simulator, None));
    state.act(|desk| desk.open_pip("a", SIMULATOR_LANE));
    hear(&mut state, json!({ "t": "simulator", "sessionId": "b", "simulator": null }));
    assert!(state.desk.ui().pip.is_some());
    hear(&mut state, json!({ "t": "simulator", "sessionId": "a", "simulator": null }));
    assert!(state.desk.ui().pip.is_none());
    // it does not outlive the server
    state.act(|desk| desk.open_pip("a", SIMULATOR_LANE));
    let mut told = hello(&[session("a")]);
    told["simulators"] = json!({ "a": {} });
    hear(&mut state, told);
    assert!(state.desk.ui().pip.is_some());
    hear(&mut state, hello(&[session("a")]));
    assert!(state.desk.ui().pip.is_none());
}

#[test]
fn a_simulator_closed_does_not_keep_a_testers_page_from_floating() {
    let mut state = State::default();
    hear(&mut state, hello(&[with(session("a"), "state", json!("work"))]));
    state.act(|desk| desk.open_pip("a", SIMULATOR_LANE));
    state.act(|desk| desk.dismiss_pip());
    hear(&mut state, json!({ "t": "browser", "sessionId": "a", "lane": 1, "browser": { "tabs": [{ "id": "1", "url": "https://example.com/", "title": "" }], "active": "1" } }));
    assert_eq!(state.desk.ui().pip.as_ref().map(|pip| pip.lane), Some(1));
}

#[test]
fn the_hidden_list_and_the_tabs_come_back() {
    let mut state = greeted(&["a"]);
    let ((), effects) = state.act(|desk| desk.hide_list(true));
    assert_eq!(effects.changes, [Change::Desk(Desk::List), Change::Desk(Desk::Keep("listHidden".into()))]);
    assert_eq!(state.remembered("listHidden"), json!(true));
    let kept = json!({ "on": true, "groups": [["a"]], "previews": [], "closed": ["b"], "after": { "b": null }, "folded": [], "visited": { "a": 3.0 } });
    let state = restored([("listHidden", json!(true)), ("tabs", kept.clone())]);
    assert!(state.desk.ui().list_hidden && state.desk.tabs().on);
    assert_eq!(state.remembered("tabs"), kept);
    // whatever it holds
    let state = restored([("listHidden", json!("yes")), ("tabs", json!([3]))]);
    assert!(!state.desk.ui().list_hidden && !state.desk.tabs().on);
}

#[test]
fn a_view_that_no_longer_is_opens_on_the_conversation() {
    let mut state =
        restored([("view", json!("agents")), ("layout", json!({ "columns": [["a"]], "selectedId": "a" })), ("panelClosed", json!(false)), ("settingsSection", json!("machines"))]);
    hear(&mut state, hello(&[session("a")]));
    assert_eq!((page(&state), state.desk.ui().panel("a")), ("sessions", PanelView::Thread));
}

fn a_mod(id: &str, entry: Option<&str>) -> Value {
    json!({ "id": id, "name": id, "catalog": entry.map(|entry| json!({ "id": entry, "version": 1 })) })
}

#[test]
fn a_mod_described_on_its_page_is_made_without_opening() {
    let mut state = greeted(&["a"]);
    let (asked, effects) = state.act(|desk| desk.describe_mod("a clock", ModKind::Window));
    assert!(asked);
    assert_eq!(effects.send, [json!({ "t": "createMod", "text": "a clock", "background": true })]);
    hear(&mut state, json!({ "t": "modCreated", "id": "clock", "sessionId": "s" }));
    let ui = state.desk.ui();
    assert_eq!((ui.mods_asked, &ui.open_mods[..], &ui.mods_in_making[..]), (0, &[][..], &["clock".to_owned()][..]));
}

#[test]
fn a_banner_is_followed_where_it_was_asked_then_offered_once_it_is_ready() {
    let mut state = greeted(&["a"]);
    let made = |draft: bool| json!({ "t": "mods", "mods": [{ "id": "sea", "name": "Sea", "banner": true, "draft": draft }] });
    let (_, effects) = state.act(|desk| desk.describe_mod("the sea", ModKind::Banner));
    assert_eq!(effects.send, [json!({ "t": "createMod", "text": "the sea", "background": true, "banner": true })]);
    assert_eq!(state.desk.ui().studio, Some(Studio::Sent));
    hear(&mut state, json!({ "t": "toast", "kind": "error", "text": "No room" }));
    assert_eq!(state.desk.ui().studio, Some(Studio::Ask), "it can be asked for again");
    state.act(|desk| desk.describe_mod("the sea", ModKind::Banner));
    hear(&mut state, json!({ "t": "modCreated", "id": "sea", "sessionId": "s" }));
    assert_eq!(state.desk.ui().studio, Some(Studio::On("sea".to_owned())));
    hear(&mut state, made(true));
    state.act(|desk| desk.open_studio(None));
    hear(&mut state, made(false));
    assert_eq!(state.desk.ui().banner_ready.as_deref(), Some("sea"));
    let (_, effects) = state.act(|desk| desk.change_banner("sea", "more boats", 5.0));
    assert_eq!(effects.send, [json!({ "t": "changeMod", "id": "sea", "text": "more boats" })]);
    state.act(|desk| desk.open_studio(Some(Studio::On("sea".to_owned()))));
    assert_eq!(state.desk.ui().banner_ready, None);
}

#[test]
fn a_mod_installed_for_the_dashboard_is_put_there_and_an_error_ends_the_wait() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.install_mod("weather", true));
    state.act(|desk| desk.install_mod("pulls", false));
    hear(&mut state, json!({ "t": "mods", "mods": [a_mod("m1", Some("weather"))] }));
    let ui = state.desk.ui();
    assert_eq!((ui.made_here.as_deref(), &ui.mods_installing[..]), (Some("m1"), &["pulls".to_owned()][..]));
    hear(&mut state, json!({ "t": "toast", "kind": "error", "text": "No room" }));
    assert!(state.desk.ui().mods_installing.is_empty());
}

#[test]
fn an_install_the_server_was_cut_from_is_not_waited_for() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.install_mod("pulls", false));
    state.lost();
    hear(&mut state, hello(&[session("a")]));
    assert!(state.desk.ui().mods_installing.is_empty(), "it can be asked for again");
}

#[test]
fn one_more_copy_of_a_mod_opens_beside_it() {
    let mut state = greeted(&["a"]);
    hear(&mut state, json!({ "t": "mods", "mods": [a_mod("m1", Some("pulls"))] }));
    state.act(|desk| desk.open_mod_page(Some("m1")));
    let ((), effects) = state.act(|desk| desk.install_beside("m1"));
    assert_eq!(effects.send, [json!({ "t": "installMod", "entry": "pulls", "another": true })]);
    hear(&mut state, json!({ "t": "mods", "mods": [a_mod("m1", Some("pulls")), a_mod("m2", Some("pulls"))] }));
    let ui = state.desk.ui();
    assert_eq!((ui.mod_page.as_deref(), &ui.open_mods[..]), (None, &["m1".to_owned(), "m2".to_owned()][..]));
}

#[test]
fn a_mod_is_connected_with_values_or_an_account_and_each_counts() {
    let mut state = greeted(&["a"]);
    state.act(|desk| desk.open_mod_connect(Some("m1")));
    assert_eq!(state.desk.ui().mod_connecting.as_deref(), Some("m1"));
    let (_, effects) = state.act(|desk| desk.connect_mod("m1", vec![ModEnvValue { name: "TOKEN".into(), value: "made-up".to_owned().into() }]));
    assert_eq!(effects.send, [json!({ "t": "connectMod", "id": "m1", "env": [{ "name": "TOKEN", "value": "made-up" }] })]);
    let (_, effects) = state.act(|desk| desk.give_connection("m1", "c1"));
    assert_eq!(effects.send, [json!({ "t": "connectMod", "id": "m1", "connection": "c1" })]);
    assert_eq!(state.desk.ui().mod_connections, 2);
    state.lost();
    assert!(!state.act(|desk| desk.give_connection("m1", "c1")).0);
    assert_eq!(state.desk.ui().mod_connections, 2, "it did not leave");
}

#[test]
fn what_did_not_reach_a_machine_is_given_back_once() {
    let mut state = greeted(&["a"]);
    let toast = |text: &str| json!({ "t": "toast", "kind": "error", "text": "Not sent", "back": [{ "sessionId": "a", "text": text }] });
    hear(&mut state, toast("one"));
    let effects = hear(&mut state, toast("two"));
    assert!(effects.changes.contains(&Change::Desk(Desk::Returned("a".into()))));
    assert!(!format!("{:?}", state.desk.ui()).contains("two"), "the user's words are in no log");
    assert_eq!(state.act(|desk| desk.take_back("a")).0.as_deref(), Some("one\ntwo"));
    assert_eq!(state.act(|desk| desk.take_back("a")).0, None);
}

#[test]
fn a_fork_is_awaited_as_a_new_session() {
    let mut state = greeted(&["a"]);
    let (sent, effects) = state.act(|desk| desk.fork("a", Some(3)));
    assert!(sent && state.desk.ui().awaiting_new);
    assert_eq!(effects.send, [json!({ "t": "fork", "sessionId": "a", "before": 3 })]);
    hear(&mut state, json!({ "t": "session", "session": session("b") }));
    assert_eq!(state.opened(), Some("b"));
}
