//! The cases of `src/state/session-tabs.test.ts`, `saved-tabs.test.ts` and `out-tabs.test.ts`.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::super::{Change as Desk, PanelView, View};
use super::*;
use crate::protocol::{PermissionDecision, parse};
use crate::state::layout::Rect;
use crate::state::layout::out::OutTarget;
use crate::state::{Change, store};

const DAY: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
const M: &str = "ab12cd34";
const FIVE: [&str; 5] = ["a", "b", "c", "d", "e"];

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn hear(state: &mut State, message: Value) -> Effects {
    state.hear(&parse(&message.to_string()).expect("a message"))
}

fn session(id: &str) -> Value {
    json!({ "id": id, "name": id, "title": null, "state": "wait", "cwd": format!("/work/{id}"), "turns": 1, "lastSeq": 5, "stateSince": 1000, "resumable": true })
}

fn with(mut session: Value, more: Value) -> Value {
    for (key, value) in more.as_object().expect("fields") {
        session[key] = value.clone();
    }
    session
}

fn member(id: &str, member: &str) -> Value {
    with(session(id), json!({ "team": { "runId": "run", "teamId": "t", "name": "Team", "member": member } }))
}

fn asking(id: &str, asks: usize) -> Value {
    let permissions: Vec<Value> = (0..asks).map(|at| json!({ "requestId": format!("{id}{at}"), "tool": "Bash" })).collect();
    with(session(id), json!({ "state": "perm", "permissions": permissions }))
}

fn says(state: &mut State, session: Value) -> Effects {
    hear(state, json!({ "t": "session", "session": session }))
}

fn preferences(more: Value) -> Value {
    with(json!({ "language": "fr", "sessionLayout": "tabs", "restoreTabs": true, "quietTabs": 0, "nextAfterAnswer": false }), more)
}

fn hello(sessions: &[Value], preferences: Value) -> Value {
    json!({ "t": "hello", "sessions": sessions, "preferences": preferences, "onboarded": true })
}

fn settings(state: &mut State, more: Value) -> Effects {
    hear(state, json!({ "t": "preferences", "preferences": preferences(more), "roots": [], "onboarded": true }))
}

fn runs(state: &mut State, runs: Value) -> Effects {
    hear(state, json!({ "t": "teams", "state": { "teams": [], "runs": runs } }))
}

fn run_of(members: Value, ended: bool) -> Value {
    json!([{ "id": "run", "teamId": "t", "teamName": "Team", "at": 0, "task": "", "members": members, "leadSessionId": "d", "ended": ended }])
}

fn kept_from_last_start(state: &mut State, values: &[(&str, Value)]) {
    state.restore(values.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect());
}

/// A window 1600 wide on these sessions, all read, in tabs, nothing shown.
fn window_on(sessions: &[Value]) -> State {
    let mut state = State::default();
    let seen: BTreeMap<String, u64> = sessions.iter().filter_map(|session| Some((session["id"].as_str()?.to_owned(), 5))).collect();
    kept_from_last_start(&mut state, &[("layout", Value::Null), ("seen", json!(seen))]);
    hear(&mut state, hello(sessions, preferences(json!({}))));
    state.act(|desk| desk.resized(1600.0));
    state.desk.clock = Some(100.0 * DAY);
    state
}

fn window() -> State {
    window_on(&FIVE.map(session))
}

/// Seven sessions: more than the six windows there is room for.
fn window_of_seven() -> State {
    window_on(&["a", "b", "c", "d", "e", "f", "g"].map(session))
}

fn open(state: &mut State, ids: &[&str]) {
    for id in ids {
        state.act(|desk| desk.open_tab(id, true));
    }
}

fn show(state: &mut State, id: &str) {
    state.show(id);
}

fn toggle(state: &mut State, ids: &[&str]) {
    for id in ids {
        state.act(|desk| desk.toggle_open(id));
    }
}

fn close(state: &mut State, id: &str) {
    state.close(id);
}

fn shown(state: &State) -> (Vec<String>, Option<&str>) {
    (state.desk.shown().to_vec(), state.desk.focused())
}

fn showing(open: &[&str], focused: Option<&'static str>) -> (Vec<String>, Option<&'static str>) {
    (words(open), focused)
}

fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort_unstable();
    ids
}

fn groups(state: &State) -> Vec<Vec<String>> {
    state.desk.tabs().groups.clone()
}

fn grouped(groups: &[&[&str]]) -> Vec<Vec<String>> {
    groups.iter().map(|group| words(group)).collect()
}

fn closed(state: &State) -> Vec<String> {
    state.desk.tabs().closed.clone()
}

/// Every tab there is, open or closed.
fn all(state: &State) -> Vec<String> {
    sorted(groups(state).concat().into_iter().chain(closed(state)).collect())
}

fn draft(state: &mut State, id: &str, words: &str) {
    state.write_draft(id, words);
}

/// Only what waits since long ago is left.
fn visited(state: &mut State, visits: &[(&str, f64)]) {
    state.desk.tabs.visited = visits.iter().map(|(id, ago)| ((*id).to_owned(), 100.0 * DAY - ago * DAY)).collect();
}

fn quiet_after(state: &mut State, days: u64) {
    settings(state, json!({ "quietTabs": days }));
}

fn answer(state: &mut State, session: &str, request: &str, now: f64) -> bool {
    state.act(|desk| desk.answer_permission(session, request, PermissionDecision::Allow, now)).0
}

fn went_on(effects: &Effects) -> Option<&str> {
    effects.changes.iter().find_map(|change| match change {
        Change::Desk(Desk::WentOn(id)) => Some(id.as_str()),
        _ => None,
    })
}

/// a click opens a tab in the same window, which the next click replaces
#[test]
fn a_click_opens_a_tab_which_the_next_click_replaces() {
    let mut state = window();
    show(&mut state, "a");
    state.act(|desk| desk.keep_tab("a"));
    show(&mut state, "b");
    show(&mut state, "c");
    assert_eq!(groups(&state), grouped(&[&["a", "c"]]));
    assert_eq!(shown(&state), showing(&["c"], Some("c")));
}

/// the very first click is replaced too
#[test]
fn the_very_first_click_is_replaced_too() {
    let mut state = window();
    show(&mut state, "a");
    show(&mut state, "b");
    assert_eq!(groups(&state), grouped(&[&["b"]]));
}

/// writing in a session keeps its tab, and in a pipeline too
#[test]
fn writing_in_a_session_keeps_its_tab() {
    let mut state = window();
    says(&mut state, member("a", "lead"));
    show(&mut state, "a");
    state.act(|desk| desk.keep_tab("run:run"));
    show(&mut state, "b");
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]));
    // and what is written in its field does the same
    draft(&mut state, "b", "  ");
    show(&mut state, "c");
    assert_eq!(groups(&state), grouped(&[&["a", "c"]]));
    draft(&mut state, "c", "half typed");
    show(&mut state, "d");
    assert_eq!(groups(&state), grouped(&[&["a", "c", "d"]]));
}

/// a session open already is gone to, in whichever window it is
#[test]
fn a_session_open_already_is_gone_to() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    toggle(&mut state, &["c"]);
    assert_eq!(sorted(shown(&state).0), words(&["b", "c"]));
    show(&mut state, "a");
    assert_eq!(sorted(shown(&state).0), words(&["a", "c"]));
    assert_eq!(groups(&state), grouped(&[&["a", "b"], &["c"]]));
    assert_eq!(state.opened(), Some("a"));
}

/// going to a tab leaves the new session being asked for
#[test]
fn going_to_a_tab_leaves_the_new_session_being_asked_for() {
    let mut state = window();
    open(&mut state, &["a"]);
    state.act(|desk| desk.open_new_session(Some(Default::default())));
    assert!(state.desk.ui().launcher_open);
    show(&mut state, "a");
    assert!(!state.desk.ui().launcher_open);
}

/// a tab closed gives way to the next, then to none
#[test]
fn a_tab_closed_gives_way_to_the_next_then_to_none() {
    let mut state = window();
    open(&mut state, &["a", "b", "c"]);
    show(&mut state, "b");
    close(&mut state, "b");
    assert_eq!(shown(&state), showing(&["c"], Some("c")));
    close(&mut state, "c");
    assert_eq!(shown(&state), showing(&["a"], Some("a")));
    close(&mut state, "a");
    assert_eq!(shown(&state), showing(&[], None));
    assert_eq!(closed(&state), words(&["a", "c", "b"]));
}

/// a tab not shown closes without moving anything
#[test]
fn a_tab_not_shown_closes_without_moving_anything() {
    let mut state = window();
    open(&mut state, &["a", "b", "c"]);
    let columns = state.desk.ui().columns.clone();
    close(&mut state, "a");
    assert_eq!(state.desk.ui().columns, columns);
    assert_eq!(groups(&state), grouped(&[&["b", "c"]]));
}

/// closing a window keeps its tabs in the other one
#[test]
fn closing_a_window_keeps_its_tabs_in_the_other_one() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    toggle(&mut state, &["c"]);
    state.act(|desk| desk.close_window("c"));
    assert_eq!(groups(&state), grouped(&[&["a", "b", "c"]]));
    assert_eq!(shown(&state), showing(&["b"], Some("b")));
}

/// a tab carried to the other window is shown there, and its own shows the next
#[test]
fn a_tab_carried_to_the_other_window_is_shown_there() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    toggle(&mut state, &["c"]);
    state.act(|desk| desk.move_tab("b", "c", None));
    assert_eq!(groups(&state), grouped(&[&["a"], &["c", "b"]]));
    assert_eq!(sorted(shown(&state).0), words(&["a", "b"]));
    state.act(|desk| desk.move_tab("a", "b", Some("c")));
    assert_eq!(groups(&state), grouped(&[&["a", "c", "b"]]));
    assert_eq!(shown(&state), showing(&["a"], Some("a")));
}

/// goes back to the view a session had
#[test]
fn a_tab_gone_back_to_has_the_view_it_had() {
    let mut state = window();
    open(&mut state, &["a"]);
    state.act(|desk| desk.show_panel(PanelView::Files));
    open(&mut state, &["b"]);
    assert_eq!(state.desk.ui().panel("b"), PanelView::Thread);
    show(&mut state, "a");
    assert_eq!(state.desk.ui().panel("a"), PanelView::Files);
}

/// shows an agent of a pipeline in the tab of its run
#[test]
fn an_agent_of_a_pipeline_shows_in_the_tab_of_its_run() {
    let mut state = window_on(&[session("a"), member("d", "lead"), member("e", "m1")]);
    runs(&mut state, run_of(json!([]), false));
    open(&mut state, &["a", "d"]);
    state.act(|desk| desk.team_tab("run", "d", Some("e"), "d"));
    assert_eq!(groups(&state), grouped(&[&["a", "e"]]));
    show(&mut state, "a");
    show(&mut state, "d");
    assert_eq!((groups(&state), shown(&state).0), (grouped(&[&["a", "e"]]), words(&["e"])));
}

/// the windows open become tabs, and tabs become windows while they fit
#[test]
fn windows_become_tabs_and_tabs_become_windows_while_they_fit() {
    let mut state = window();
    settings(&mut state, json!({ "sessionLayout": "windows" }));
    for id in ["a", "b", "c"] {
        show(&mut state, id);
    }
    assert_eq!(shown(&state).0.len(), 3);
    settings(&mut state, json!({}));
    assert_eq!(shown(&state), showing(&["c"], Some("c")));
    assert_eq!(sorted(groups(&state)[0].clone()), words(&["a", "b", "c"]));
    open(&mut state, &["d"]);
    settings(&mut state, json!({ "sessionLayout": "windows" }));
    assert_eq!(shown(&state).0.len(), 3);
    assert_eq!(state.opened(), Some("d"));
    assert!(!state.desk.tabs().on);
}

/// a reload brings the tabs back, without the sessions that are gone
#[test]
fn a_reconnection_brings_the_tabs_back_without_the_sessions_gone() {
    let mut state = window();
    open(&mut state, &["a", "b", "c"]);
    hear(&mut state, hello(&["a", "b"].map(session), preferences(json!({}))));
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]));
    assert_eq!(shown(&state).0.len(), 1);
}

/// a session removed takes its tab with it, shown or not
#[test]
fn a_session_removed_takes_its_tab_with_it() {
    let mut state = window();
    open(&mut state, &["a", "b", "c"]);
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "c" }));
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!((groups(&state), closed(&state), shown(&state).0), (grouped(&[&["b"]]), vec![], words(&["b"])));
}

/// closes the quiet tabs, not those at work nor with a message being written
#[test]
fn the_quiet_tabs_close_but_those_at_work_or_written_to() {
    let mut state = window();
    open(&mut state, &FIVE);
    draft(&mut state, "b", "not sent");
    says(&mut state, with(session("c"), json!({ "state": "work" })));
    quiet_after(&mut state, 7);
    visited(&mut state, &[("a", 8.0), ("b", 8.0), ("c", 8.0), ("d", 1.0), ("e", 8.0)]);
    state.close_quiet_tabs();
    assert_eq!(groups(&state), grouped(&[&["b", "c", "d", "e"]]));
}

/// The window's clock is what looks for them: once the server has spoken, when the setting changes, then every hour.
#[test]
fn the_quiet_tabs_are_looked_for_by_the_clock() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    visited(&mut state, &[("a", 8.0)]);
    state.tick(1000.0);
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]), "the setting is off");
    quiet_after(&mut state, 7);
    state.tick(2000.0);
    assert_eq!(groups(&state), grouped(&[&["b"]]));
    open(&mut state, &["a"]);
    show(&mut state, "b");
    visited(&mut state, &[("a", 8.0)]);
    state.tick(3000.0);
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]), "not before an hour");
    state.tick(2000.0 + 60.0 * 60.0 * 1000.0);
    assert_eq!(groups(&state), grouped(&[&["b"]]));
}

/// on a narrow screen the tabs wait: the way back closes the session, not its tab
#[test]
fn a_narrow_window_leaves_the_tabs_waiting() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    state.act(|desk| desk.resized(900.0));
    close(&mut state, "b");
    assert_eq!(shown(&state), showing(&[], None));
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]));
    state.act(|desk| desk.resized(1600.0));
    show(&mut state, "c");
    assert_eq!(sorted(groups(&state).concat()), words(&["a", "b", "c"]));
    assert_eq!(shown(&state), showing(&["c"], Some("c")));
}

/// goes to the sessions that wait one after the other, and says when none does
#[test]
fn goes_to_the_sessions_that_wait_one_after_the_other() {
    let mut state = window();
    open(&mut state, &["a"]);
    assert!(!state.show_next_waiting(true).0);
    says(&mut state, with(asking("b", 1), json!({ "stateSince": 1 })));
    says(&mut state, with(asking("c", 1), json!({ "stateSince": 2 })));
    assert!(state.show_next_waiting(true).0);
    let first = state.opened().map(str::to_owned).expect("shown");
    state.show_next_waiting(true);
    assert_eq!(sorted(vec![first.clone(), state.opened().expect("shown").to_owned()]), words(&["b", "c"]));
    state.show_next_waiting(true);
    assert_eq!(state.opened(), Some(first.as_str()));
}

/// a session removed elsewhere during a cut gives its window to another tab, docked or floating
#[test]
fn a_session_removed_during_a_cut_gives_its_window_to_another_tab() {
    for floating in [false, true] {
        let mut state = window();
        open(&mut state, &["a", "b", "c"]);
        if floating {
            state.act(|desk| desk.place_window("c", Rect { left: 0.1, top: 0.1, width: 0.5, height: 0.5 }));
        }
        hear(&mut state, hello(&["a", "b"].map(session), preferences(json!({}))));
        assert_eq!(groups(&state), grouped(&[&["a", "b"]]), "floating: {floating}");
        let open = shown(&state).0;
        assert_eq!((open.len(), state.opened()), (1, open.first().map(String::as_str)), "floating: {floating}");
    }
}

/// the tab shown opens in a new window on the right, its own showing the next, even when it floats
#[test]
fn the_tab_shown_opens_in_a_new_window_on_the_right() {
    let mut state = window();
    open(&mut state, &["a", "b", "c"]);
    toggle(&mut state, &["c"]);
    assert_eq!((state.desk.ui().columns.clone(), groups(&state)), (grouped(&[&["b"], &["c"]]), grouped(&[&["a", "b"], &["c"]])));
    state.act(|desk| desk.place_window("b", Rect { left: 0.1, top: 0.1, width: 0.5, height: 0.5 }));
    toggle(&mut state, &["b"]);
    assert_eq!(state.desk.ui().free.boxes.keys().collect::<Vec<_>>(), ["a"]);
    assert!(state.desk.ui().columns.concat().contains(&"b".to_owned()));
}

/// a page made wide again shows the last tab, and a session keeps its place before the docked mods
#[test]
fn a_window_made_wide_again_shows_the_last_tab() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    state.act(|desk| desk.resized(900.0));
    close(&mut state, "b");
    state.act(|desk| desk.resized(1600.0));
    assert_eq!(shown(&state), showing(&["b"], Some("b")));
    state.act(|desk| desk.arrange(grouped(&[&["mod:x"], &["mod:y"], &["b"]]), None));
    // wide enough for tabs, and for one column only
    state.act(|desk| desk.resized(961.0));
    state.act(|desk| desk.resized(1600.0));
    assert_eq!(shown(&state), showing(&["b"], Some("b")));
}

/// a new session asked for from the dashboards leaves the tabs
#[test]
fn a_new_session_from_the_dashboards_leaves_the_tabs() {
    let mut state = window();
    open(&mut state, &["a"]);
    state.act(|desk| desk.set_view(View::Dashboards));
    state.act(|desk| desk.open_new_session(Some(Default::default())));
    assert_eq!((state.desk.ui().view, groups(&state), state.desk.ui().launcher_open), (View::Focus, grouped(&[&["a"]]), true));
}

/// going to windows and back keeps the tabs that had no room among the closed ones
#[test]
fn going_to_windows_and_back_loses_no_tab() {
    let mut state = window();
    open(&mut state, &FIVE);
    settings(&mut state, json!({ "sessionLayout": "windows" }));
    settings(&mut state, json!({}));
    assert_eq!(all(&state), words(&FIVE));
}

/// a closed tab opens again where it was
#[test]
fn a_closed_tab_opens_again_where_it_was() {
    let mut state = window();
    open(&mut state, &["a", "b", "c", "d"]);
    close(&mut state, "b");
    open(&mut state, &["b"]);
    assert_eq!(groups(&state), grouped(&[&["a", "b", "c", "d"]]));
}

/// the tab of a pipeline stays when the agent it shows goes
#[test]
fn the_tab_of_a_pipeline_stays_when_its_agent_goes() {
    let mut state = window_on(&[session("a"), member("d", "lead"), member("e", "m1")]);
    open(&mut state, &["a", "e"]);
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "e" }));
    assert_eq!((groups(&state), shown(&state).0), (grouped(&[&["a", "d"]]), words(&["d"])));
}

/// a session with something left to the user is not calm
#[test]
fn a_session_with_something_left_to_the_user_is_not_calm() {
    let mut state = window();
    assert!(state.is_calm("a"));
    says(&mut state, with(session("a"), json!({ "pending": [{ "id": "a1", "text": "decide", "since": 1 }] })));
    assert!(!state.is_calm("a"));
    draft(&mut state, "b", "half typed");
    assert!(!state.is_calm("b"));
}

/// a session read whose sub-agents or commands go on, or that the usage limit pauses, is not calm
#[test]
fn a_session_with_work_under_it_is_not_calm() {
    let busy = [json!({ "subagents": [{ "id": "s" }] }), json!({ "background": [{ "id": "b", "kind": "shell" }] }), json!({ "pausedUntil": 4_000_000_000_000_u64 })];
    for more in busy {
        let mut state = window();
        says(&mut state, with(session("a"), more.clone()));
        assert!(!state.is_calm("a"), "{more}");
    }
}

/// a pipeline is calm only when all its agents are, and nothing of it waits for the user
#[test]
fn a_pipeline_is_calm_only_when_all_its_agents_are() {
    let calm = |agent: Value, step: &str, ended: bool| {
        let mut state = window_on(&[member("d", "lead"), member("e", "m1")]);
        says(&mut state, with(member("e", "m1"), agent));
        runs(&mut state, run_of(json!([{ "memberId": "m1", "step": step, "sessionId": "e" }]), ended));
        state.is_calm("d")
    };
    let permissions = json!([{ "requestId": "r", "tool": "Bash" }]);
    assert!(calm(json!({}), "done", false));
    assert!(calm(json!({ "lastSeq": 9 }), "done", false), "what an agent handed in is read in the group conversation");
    assert!(!calm(json!({ "state": "perm", "permissions": permissions }), "done", false));
    assert!(!calm(json!({ "state": "work" }), "done", false));
    assert!(!calm(json!({ "background": [{ "id": "b", "kind": "shell" }] }), "done", false));
    assert!(!calm(json!({}), "blocked", false));
    assert!(!calm(json!({ "state": "work" }), "done", true));
    assert!(calm(json!({}), "done", true));
}

/// a tab shown for days, then left, is not one left alone for days
#[test]
fn a_tab_shown_for_days_then_left_is_not_quiet() {
    let mut state = window();
    quiet_after(&mut state, 1);
    open(&mut state, &["a", "b"]);
    state.desk.clock = Some(102.0 * DAY);
    show(&mut state, "a");
    state.close_quiet_tabs();
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]));
    state.act(|desk| desk.show_last_tab());
    assert_eq!(state.opened(), Some("b"));
    state.desk.clock = Some(104.0 * DAY);
    state.close_quiet_tabs();
    assert_eq!(groups(&state), grouped(&[&["b"]]));
}

/// answering a session keeps its tab
#[test]
fn answering_a_session_keeps_its_tab() {
    let mut state = window();
    show(&mut state, "a");
    assert!(answer(&mut state, "a", "r", 1000.0));
    show(&mut state, "b");
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]));
    assert!(state.act(|desk| desk.answer_questions("b", "r", BTreeMap::new(), 2000.0)).0);
    show(&mut state, "c");
    assert_eq!(groups(&state), grouped(&[&["a", "b", "c"]]));
}

fn left(id: &str, since: u64) -> Value {
    with(session(id), json!({ "pending": [{ "id": format!("{id}1"), "text": "decide", "since": since }] }))
}

/// the next session waiting comes before those with something left to finish, which follow one another
#[test]
fn the_next_waiting_comes_before_what_is_left_to_finish() {
    let mut state = window();
    says(&mut state, left("b", 2));
    says(&mut state, left("c", 1));
    says(&mut state, with(left("d", 0), json!({ "state": "work" })));
    open(&mut state, &["a"]);
    let turns: Vec<String> = (0..3)
        .map(|_| {
            state.show_next_waiting(true);
            state.opened().unwrap_or_default().to_owned()
        })
        .collect();
    assert_eq!(turns, words(&["c", "b", "c"]));
    says(&mut state, asking("e", 1));
    state.show_next_waiting(true);
    assert_eq!(state.opened(), Some("e"));
    show(&mut state, "a");
    says(&mut state, session("e"));
    assert!(!state.show_next_waiting(false).0);
}

/// goes back to the tab shown before, and back again
#[test]
fn goes_back_to_the_tab_shown_before_and_back_again() {
    let mut state = window();
    open(&mut state, &["a", "b", "c"]);
    let back: Vec<String> = (0..2)
        .map(|_| {
            state.act(|desk| desk.show_last_tab());
            state.opened().unwrap_or_default().to_owned()
        })
        .collect();
    assert_eq!(back, words(&["b", "c"]));
    state.act(|desk| desk.close_tabs(&words(&["a", "b"])));
    assert!(!state.act(|desk| desk.show_last_tab()).0);
}

/// goes on to the next session waiting once one is answered, only when the settings say so and it asks nothing more
#[test]
fn goes_on_to_the_next_waiting_once_answered_when_the_settings_say_so() {
    let mut state = window();
    says(&mut state, asking("a", 1));
    says(&mut state, asking("b", 2));
    let turn = |state: &mut State, id: &str, now: f64| {
        show(state, id);
        answer(state, id, &format!("{id}0"), now);
        state.go_on(now + 1000.0, false)
    };
    let effects = turn(&mut state, "a", 1000.0);
    assert_eq!((state.opened(), went_on(&effects)), (Some("a"), None));
    settings(&mut state, json!({ "nextAfterAnswer": true }));
    show(&mut state, "a");
    answer(&mut state, "a", "a0", 3000.0);
    assert_eq!(state.desk.go_on_at(), Some(3500.0));
    state.go_on(3499.0, false);
    assert_eq!(state.opened(), Some("a"), "the answer stays in sight for a moment");
    let effects = state.go_on(3500.0, false);
    assert_eq!((state.opened(), went_on(&effects)), (Some("b"), Some("b")), "the window gives it the keyboard and says its name");
    assert_eq!(state.desk.go_on_at(), None);
    let effects = turn(&mut state, "b", 5000.0);
    assert_eq!((state.opened(), went_on(&effects)), (Some("b"), None), "it asks something more");
}

/// does not go on while the user types, nor over a page opened meanwhile
#[test]
fn does_not_go_on_over_what_the_user_does() {
    let turn = |meanwhile: fn(&mut State), typing: bool| {
        let mut state = window();
        settings(&mut state, json!({ "nextAfterAnswer": true }));
        says(&mut state, asking("a", 1));
        says(&mut state, asking("b", 1));
        show(&mut state, "a");
        answer(&mut state, "a", "a0", 1000.0);
        meanwhile(&mut state);
        state.go_on(2000.0, typing);
        state.opened().unwrap_or_default().to_owned()
    };
    assert_eq!(turn(|_| (), true), "a");
    assert_eq!(turn(|_| (), false), "b");
    assert_eq!(turn(|state| drop(state.act(|desk| desk.open_automata(true, None, None, false))), false), "a");
    // gone elsewhere meanwhile: nothing comes over it
    assert_eq!(turn(|state| drop(state.show("c")), false), "c");
}

/// goes on from the conversation of a pipeline, once none of its agents asks
#[test]
fn goes_on_from_a_pipeline_once_none_of_its_agents_asks() {
    let turn = |lead: Value| {
        let mut state = window_on(&[session("a"), member("d", "lead"), member("e", "m1")]);
        settings(&mut state, json!({ "nextAfterAnswer": true }));
        says(&mut state, asking("a", 1));
        says(&mut state, with(member("d", "lead"), lead));
        let permissions = json!([{ "requestId": "r", "tool": "Bash" }]);
        says(&mut state, with(member("e", "m1"), json!({ "state": "perm", "permissions": permissions })));
        runs(&mut state, run_of(json!([{ "memberId": "m1", "step": "started", "sessionId": "e" }]), false));
        open(&mut state, &["d"]);
        answer(&mut state, "e", "r", 1000.0);
        state.go_on(2000.0, false);
        state.opened().unwrap_or_default().to_owned()
    };
    assert_eq!(turn(json!({ "state": "perm", "permissions": [{ "requestId": "r", "tool": "Bash" }] })), "d");
    assert_eq!(turn(json!({})), "a");
}

/// going to the next session waiting, or to the last tab, leaves the page that covers the sessions
#[test]
fn going_to_a_session_leaves_the_page_that_covers_them() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    let pages: [fn(&mut State); 3] = [
        |state| drop(state.act(|desk| desk.open_automata(true, None, None, false))),
        |state| drop(state.act(|desk| desk.open_teams(true, None))),
        |state| drop(state.act(|desk| desk.open_recap(true))),
    ];
    for page in pages {
        says(&mut state, asking("b", 1));
        page(&mut state);
        assert!(state.show_next_waiting(true).0, "the one behind the page is not in sight");
        assert_eq!((state.desk.ui().sessions_covered(), state.opened()), (false, Some("b")));
        page(&mut state);
        state.act(|desk| desk.show_last_tab());
        assert_eq!((state.desk.ui().sessions_covered(), state.opened()), (false, Some("a")));
        show(&mut state, "b");
    }
    state.act(|desk| desk.open_automata(true, None, None, false));
    says(&mut state, session("b"));
    assert!(!state.show_next_waiting(true).0);
    assert!(state.desk.ui().automata_open);
}

/// a session put to rest leaves the screen: its window, or its tab even when it does not show
#[test]
fn a_session_put_to_rest_leaves_the_screen() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    state.act(|desk| desk.put_away("a"));
    state.act(|desk| desk.put_away("c"));
    assert_eq!((groups(&state), shown(&state).0, closed(&state)), (grouped(&[&["b"]]), words(&["b"]), words(&["a"])));
}

/// a new session asked for with nothing shown leaves the tabs that wait, and so does closing the last one known
#[test]
fn the_tabs_that_wait_stay_when_nothing_else_is_shown() {
    let (x, y) = (format!("{M}_x"), format!("{M}_y"));
    let mut state = window();
    state.desk.tabs.groups = vec![vec![x.clone(), y.clone()]];
    state.act(|desk| desk.open_new_session(Some(Default::default())));
    assert_eq!(groups(&state), grouped(&[&[&x, &y]]));
    state.desk.tabs.groups = grouped(&[&["a", &x]]);
    state.act(|desk| desk.arrange(grouped(&[&["a"]]), None));
    state.act(|desk| desk.focus("a"));
    close(&mut state, "a");
    assert_eq!((groups(&state), closed(&state), shown(&state).0), (grouped(&[&[&x]]), words(&["a"]), vec![]));
    let mut state = window();
    state.desk.tabs.groups = grouped(&[&["a", "b", &x]]);
    state.act(|desk| desk.arrange(grouped(&[&["a"]]), None));
    state.act(|desk| desk.focus("a"));
    state.act(|desk| desk.clear_desk());
    assert_eq!((groups(&state), closed(&state)), (grouped(&[&[&x]]), words(&["a", "b"])));
}

/// thirty tabs that become windows are all still there, among the closed ones
#[test]
fn thirty_tabs_that_become_windows_are_all_still_there() {
    let many: Vec<String> = (0..30).map(|index| format!("n{index}")).collect();
    let mut state = window_on(&many.iter().map(|id| session(id)).collect::<Vec<_>>());
    for id in &many {
        state.act(|desk| desk.open_tab(id, true));
    }
    settings(&mut state, json!({ "sessionLayout": "windows" }));
    let kept = shown(&state).0.into_iter().chain(closed(&state)).collect();
    assert_eq!(sorted(kept), sorted(many));
}

/// a pipeline has one tab, however another of its agents comes to be shown
#[test]
fn a_pipeline_has_one_tab_however_its_agents_come() {
    let start = || {
        let mut state = window_on(&[session("a"), member("d", "lead"), member("e", "m1")]);
        runs(&mut state, run_of(json!([]), false));
        state
    };
    let of_run = |state: &State| groups(state).concat().into_iter().filter(|id| id == "d" || id == "e").collect::<Vec<_>>();
    let mut state = start();
    open(&mut state, &["e", "a"]);
    state.act(|desk| desk.show_alone("d"));
    assert_eq!((of_run(&state), shown(&state).0), (words(&["d"]), words(&["d"])), "shown alone");
    let mut state = start();
    open(&mut state, &["e", "a"]);
    state.act(|desk| desk.resized(900.0));
    show(&mut state, "d");
    state.act(|desk| desk.resized(1600.0));
    assert_eq!((of_run(&state), state.opened()), (words(&["d"]), Some("d")), "shown while the window was narrow");
    let mut state = start();
    settings(&mut state, json!({ "sessionLayout": "windows" }));
    state.act(|desk| desk.arrange(grouped(&[&["d"], &["e"], &["a"]]), None));
    state.act(|desk| desk.focus("a"));
    settings(&mut state, json!({}));
    assert_eq!(of_run(&state).len(), 1, "both open in windows before");
    assert!(closed(&state).is_empty());
}

/// a layout kept with something else than sessions in it opens the others
#[test]
fn a_layout_kept_with_something_broken_opens_the_others() {
    let mut state = State::default();
    let tabs = json!({ "on": true, "groups": [["a", "b"]] });
    kept_from_last_start(&mut state, &[("layout", json!({ "columns": [[null, "a"], "x", [3]], "selectedId": "a" })), ("tabs", tabs)]);
    hear(&mut state, hello(&FIVE.map(session), preferences(json!({}))));
    assert_eq!(shown(&state), showing(&["a"], Some("a")));
}

/// a tab with a file waiting, or on its way, is not calm
#[test]
fn a_tab_with_a_file_waiting_is_not_calm() {
    let mut state = window();
    open(&mut state, &FIVE);
    quiet_after(&mut state, 7);
    visited(&mut state, &FIVE.map(|id| (id, 8.0)));
    state.desk.holds_files(BTreeSet::from(["a".to_owned(), "b".to_owned()]));
    state.close_quiet_tabs();
    assert_eq!(groups(&state), grouped(&[&["a", "b", "e"]]));
}

fn machine(state: &str) -> Value {
    json!({ "id": M, "name": "Studio", "state": state })
}

fn theirs(ids: &[&str]) -> Value {
    json!({ "t": "machine", "id": M, "sessions": ids.iter().map(|id| session(id)).collect::<Vec<_>>(), "hello": {} })
}

/// a machine that leaves while its session shows gives the window to another tab, its own waiting where it is
#[test]
fn a_machine_that_leaves_gives_its_window_to_another_tab() {
    let far = format!("{M}_x");
    let shut = |state: &mut State| hear(state, json!({ "t": "machines", "machines": [machine("older")] }));
    let greeted = |ids: &[&str]| {
        let mut state = window_on(&ids.iter().map(|id| session(id)).collect::<Vec<_>>());
        hear(&mut state, json!({ "t": "machines", "machines": [machine("online")] }));
        hear(&mut state, theirs(&[&far]));
        state
    };
    let mut state = greeted(&["a"]);
    open(&mut state, &["a", &far]);
    shut(&mut state);
    assert_eq!((groups(&state), shown(&state)), (grouped(&[&["a", &far]]), showing(&["a"], Some("a"))));
    let mut state = greeted(&[]);
    open(&mut state, &[&far]);
    shut(&mut state);
    assert_eq!((groups(&state), closed(&state), shown(&state).0), (grouped(&[&[&far]]), vec![], vec![]), "the only tab waits too");
    // removed for good: nothing waits
    hear(&mut state, json!({ "t": "machines", "machines": [] }));
    assert!(groups(&state).is_empty());
}

/// a server older than the tabs changes nothing to how this browser shows the sessions
#[test]
fn a_server_older_than_the_tabs_changes_nothing() {
    for on in [true, false] {
        let mut state = State::default();
        let tabs = json!({ "on": on, "groups": if on { json!([["a", "b"]]) } else { json!([]) } });
        kept_from_last_start(&mut state, &[("tabs", tabs)]);
        let before = state.desk.tabs().clone();
        state.act(|desk| desk.apply_layout());
        assert_eq!(*state.desk.tabs(), before);
        hear(&mut state, hello(&[], json!({ "language": "fr" })));
        assert_eq!(state.desk.tabs().on, on);
    }
}

/// several tabs close in one update, the last one still the first to open again, where it was
#[test]
fn several_tabs_close_in_one_update() {
    let mut state = window();
    open(&mut state, &FIVE);
    show(&mut state, "c");
    let (_, effects) = state.act(|desk| desk.close_tabs(&words(&["a", "b", "d", "e"])));
    assert_eq!(effects.changes.iter().filter(|change| matches!(change, Change::Desk(Desk::Tabs))).count(), 1);
    assert_eq!((groups(&state), closed(&state)), (grouped(&[&["c"]]), words(&["e", "d", "b", "a"])));
    open(&mut state, &["b"]);
    assert_eq!(groups(&state), grouped(&[&["b", "c"]]));
}

/// what was left off in a session is kept while its tab can open again, and forgotten with the session
#[test]
fn what_was_left_off_stays_while_the_tab_can_open_again() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    let left_off = &mut state.workspace.left_off;
    left_off.leave_place("a", Default::default());
    left_off.leave_place("run:run", Default::default());
    left_off.set_tools("a", words(&["files"]));
    left_off.begin_answers("a", Default::default());
    let left = |state: &State| {
        let left_off = &state.workspace.left_off;
        (left_off.place("a").is_some(), !left_off.tools("a").is_empty(), left_off.answers("a").is_some())
    };
    close(&mut state, "a");
    assert_eq!(left(&state), (true, true, true));
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!(left(&state), (false, false, false));
    assert!(state.workspace.left_off.place("run:run").is_some());
    runs(&mut state, json!([]));
    assert!(state.workspace.left_off.place("run:run").is_none());
}

/// the answers begun go once they are sent, not when another request of the session is answered
#[test]
fn the_answers_begun_go_with_their_request_only() {
    let mut state = window();
    state.workspace.left_off.begin_answers("a", crate::state::workspace::left_off::Begun { request: "r".into(), ..Default::default() });
    state.workspace.left_off.forget_answers("a", "other");
    assert!(state.workspace.left_off.answers("a").is_some());
    state.workspace.left_off.forget_answers("a", "r");
    assert!(state.workspace.left_off.answers("a").is_none());
}

/// says beforehand whether a tab has room for a window of its own
#[test]
fn says_beforehand_whether_a_tab_has_room_for_a_window() {
    let mut state = window_of_seven();
    open(&mut state, &["a", "g"]);
    assert!(state.act(|desk| desk.has_window_room("a")).0);
    toggle(&mut state, &["b", "c", "d", "e", "f"]);
    assert!(!state.act(|desk| desk.has_window_room("a")).0);
    let open = shown(&state).0.len();
    toggle(&mut state, &["a"]);
    assert_eq!(shown(&state).0.len(), open);
}

/// are kept in the browser as they change
#[test]
fn the_tabs_are_remembered_as_they_change() {
    let mut state = window();
    let (_, effects) = state.act(|desk| desk.open_tab("a", true));
    assert!(effects.changes.contains(&Change::Desk(Desk::Keep("tabs".into()))));
    assert_eq!(state.remembered("tabs")["groups"], json!([["a"]]));
}

/// the page starts with the tabs this browser kept
#[test]
fn the_window_starts_with_the_tabs_it_kept() {
    let saved =
        json!({ "on": true, "groups": [["a", "b"], ["c"]], "previews": ["b"], "closed": ["d"], "after": { "d": "a" }, "folded": ["pro"], "visited": { "a": 1.0, "b": 2.0 } });
    let mut state = State::default();
    kept_from_last_start(&mut state, &[("tabs", saved.clone())]);
    assert_eq!(state.remembered("tabs"), saved);
}

/// come back at launch as the settings say, and always after a reload
#[test]
fn the_tabs_come_back_at_launch_as_the_settings_say() {
    let settings = || preferences(json!({ "restoreTabs": false }));
    let kept = || {
        let tabs = json!({ "on": true, "groups": [["a", "b", "c"]] });
        [("layout", json!({ "columns": [["c"]], "selectedId": "c" })), ("tabs", tabs)]
    };
    let mut state = State::default();
    kept_from_last_start(&mut state, &kept());
    hear(&mut state, hello(&FIVE.map(session), settings()));
    assert_eq!(groups(&state), grouped(&[&["c"]]), "a launch");
    // the server came back: what is open stays
    open(&mut state, &["a", "b"]);
    hear(&mut state, hello(&FIVE.map(session), settings()));
    assert_eq!(sorted(groups(&state).concat()), words(&["a", "b", "c"]));
}

/// another tab takes the window as it was: enlarged, or floating
#[test]
fn another_tab_takes_the_window_as_it_was() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    toggle(&mut state, &["c"]);
    show(&mut state, "b");
    state.act(|desk| desk.zoom(Some("b")));
    show(&mut state, "a");
    assert_eq!(state.desk.ui().zoomed.as_deref(), Some("a"));
    show(&mut state, "c");
    assert_eq!(state.desk.ui().zoomed, None);
    let rect = Rect { left: 0.1, top: 0.1, width: 0.5, height: 0.5 };
    state.act(|desk| desk.place_window("a", rect));
    show(&mut state, "b");
    assert_eq!(state.desk.ui().free.boxes, BTreeMap::from([("b".to_owned(), rect)]));
}

/// one session alone gathers the tabs of every window
#[test]
fn one_session_alone_gathers_the_tabs_of_every_window() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    toggle(&mut state, &["c"]);
    state.act(|desk| desk.show_alone("d"));
    assert_eq!((groups(&state).len(), sorted(groups(&state).concat()), shown(&state).0), (1, words(&["a", "b", "c", "d"]), words(&["d"])));
}

/// several close at once, the ones shown too
#[test]
fn several_close_at_once_the_ones_shown_too() {
    let mut state = window();
    open(&mut state, &["a", "b", "c", "d"]);
    state.act(|desk| desk.close_tabs(&words(&["d", "c", "a"])));
    assert_eq!((groups(&state), shown(&state)), (grouped(&[&["b"]]), showing(&["b"], Some("b"))));
}

/// closing the tab of another window leaves the keyboard where it is
#[test]
fn closing_the_tab_of_another_window_leaves_the_keyboard() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    toggle(&mut state, &["c"]);
    close(&mut state, "b");
    assert_eq!((state.opened().map(str::to_owned), sorted(shown(&state).0)), (Some("c".to_owned()), words(&["a", "c"])));
}

/// a hidden tab carried to another window is shown there
#[test]
fn a_hidden_tab_carried_to_another_window_is_shown_there() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    toggle(&mut state, &["c"]);
    state.act(|desk| desk.move_tab("a", "c", None));
    assert_eq!(sorted(shown(&state).0), words(&["a", "b"]));
}

/// with no room for one more window, the session opens as a tab
#[test]
fn with_no_room_the_session_opens_as_a_tab() {
    let mut state = window_of_seven();
    open(&mut state, &["a"]);
    toggle(&mut state, &["b", "c", "d", "e", "f"]);
    let open = shown(&state).0.len();
    toggle(&mut state, &["g"]);
    assert_eq!((state.opened(), shown(&state).0.len()), (Some("g"), open));
}

/// the only tab of a window has no other window to go to
#[test]
fn the_only_tab_of_a_window_stays_in_it() {
    let mut state = window();
    open(&mut state, &["a"]);
    toggle(&mut state, &["a"]);
    assert_eq!(shown(&state), showing(&["a"], Some("a")));
}

/// the quiet tabs are left alone while the sessions show in windows
#[test]
fn the_quiet_tabs_are_left_alone_in_windows() {
    let mut state = window();
    settings(&mut state, json!({ "sessionLayout": "windows", "quietTabs": 7 }));
    state.desk.tabs.groups = grouped(&[&["a", "b"]]);
    visited(&mut state, &[("a", 8.0), ("b", 8.0)]);
    state.close_quiet_tabs();
    assert_eq!(groups(&state), grouped(&[&["a", "b"]]));
}

/// a session just started, and a pipeline just launched, get a tab that stays
#[test]
fn what_was_just_started_gets_a_tab_that_stays() {
    let mut state = window();
    open(&mut state, &["a"]);
    toggle(&mut state, &["b"]);
    state.act(|desk| desk.send(&crate::protocol::ClientMessage::Fork { session_id: "a".into(), before: None }));
    state.desk.ui.awaiting_new = true;
    says(&mut state, session("new"));
    assert_eq!((state.opened(), state.desk.tabs().previews.len(), shown(&state).0.len()), (Some("new"), 0, 2));
    says(&mut state, member("d", "lead"));
    state.act(|desk| desk.open_launched("d"));
    assert_eq!((state.opened(), state.desk.tabs().previews.len(), shown(&state).0.len()), (Some("d"), 0, 2));
}

/// the conversations of the tabs seen lately stay in memory
#[test]
fn the_conversations_of_the_tabs_seen_lately_stay_in_memory() {
    let mut state = window();
    open(&mut state, &FIVE);
    show(&mut state, "a");
    show(&mut state, "e");
    assert_eq!(state.desk.logs_kept().len(), 5);
    // held for the screens: only what a window draws
    assert_eq!(state.desk.held(), ["e"]);
    for id in FIVE {
        let effects = state.act(|desk| desk.open_tab(id, true)).1;
        assert!(effects.send.iter().all(|message| message["t"] != "log"), "{id} is asked for again");
    }
}

/// a session that waits is not calm, nor a pipeline with a message being written
#[test]
fn a_session_that_waits_is_not_calm() {
    let mut state = window_on(&[session("b"), member("d", "lead")]);
    says(&mut state, with(session("b"), json!({ "state": "error", "lastSeq": 9 })));
    assert!(!state.is_calm("b"));
    draft(&mut state, "run:run", "for the team");
    assert!(!state.is_calm("d"));
}

/// the tabs of another computer wait for it, all of them, in their order
#[test]
fn the_tabs_of_another_computer_wait_for_it() {
    let far = ["x", "y", "z"].map(|id| format!("{M}_{id}"));
    let far: Vec<&str> = far.iter().map(String::as_str).collect();
    let mut state = State::default();
    kept_from_last_start(&mut state, &[("layout", json!({ "columns": [[far[2]]], "selectedId": far[2] })), ("tabs", json!({ "on": true, "groups": [far] }))]);
    let mut greeting = hello(&[], preferences(json!({})));
    greeting["machines"] = json!([machine("online")]);
    hear(&mut state, greeting);
    assert_eq!((groups(&state), shown(&state).0), (grouped(&[&far]), vec![]));
    hear(&mut state, theirs(&far));
    assert_eq!((groups(&state), shown(&state).0.len()), (grouped(&[&far]), 1));
}

/// a closed tab opens again on its conversation
#[test]
fn a_closed_tab_opens_again_on_its_conversation() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    state.act(|desk| desk.show_panel(PanelView::Files));
    close(&mut state, "b");
    open(&mut state, &["b"]);
    assert_eq!(state.desk.ui().panel("b"), PanelView::Thread);
}

/// the session shown is not the next one, itself or through its pipeline
#[test]
fn the_session_in_sight_is_not_the_next_one() {
    let permissions = json!([{ "requestId": "r", "tool": "Bash" }]);
    let waits = json!({ "state": "perm", "permissions": permissions });
    let mut state = window_on(&[asking("a", 1), with(member("d", "lead"), waits), member("e", "m1")]);
    runs(&mut state, run_of(json!([{ "memberId": "m1", "step": "started", "sessionId": "e" }]), false));
    open(&mut state, &["e"]);
    state.show_next_waiting(true);
    assert_eq!(state.opened(), Some("a"));
    runs(&mut state, json!([]));
    hear(&mut state, hello(&[asking("a", 1)], preferences(json!({}))));
    assert!(!state.show_next_waiting(true).0);
}

/// what was put off for later is not gone to
#[test]
fn what_was_put_off_is_not_gone_to() {
    let mut state = window();
    says(&mut state, left("b", 1));
    let later = state.sessions().iter().find(|session| session.id == "b").cloned().expect("known");
    state.list.put_off(&later, &mut Effects::default());
    open(&mut state, &["a"]);
    assert!(!state.show_next_waiting(true).0);
}

/// a window taken out has no tabs, and leaves those of the page it comes from alone
#[test]
fn a_window_taken_out_has_no_tabs() {
    let mut state = window();
    open(&mut state, &["a", "b"]);
    state.act(|desk| desk.note_out("session:b", true));
    assert_eq!((groups(&state), shown(&state).0), (grouped(&[&["a"]]), words(&["a"])));
    let tabs = state.desk.tabs().clone();
    state.act(|desk| desk.set_panel("b", PanelView::Files));
    show(&mut state, "b");
    assert_eq!(*state.desk.tabs(), tabs, "it is brought forward, not opened here");
}

/// What the other places read of the tabs: the sections of a window's bar, and those the user folded.
#[test]
fn the_bar_reads_its_sections_and_keeps_what_is_folded() {
    let mut state = window_on(&[session("a"), with(session("b"), json!({ "tags": ["Pro"] }))]);
    settings(&mut state, json!({ "listSections": { "sections": [{ "id": "pro", "name": "Pro" }], "placed": {} }, "sectionsByTag": true }));
    open(&mut state, &["b", "a"]);
    let group = groups(&state)[0].clone();
    let found: Vec<(String, Vec<String>)> = state.tab_sections(&group).into_iter().map(|section| (section.key, section.ids)).collect();
    assert_eq!(found, [(String::new(), words(&["a"])), ("pro".to_owned(), words(&["b"]))]);
    state.act(|desk| desk.fold_tabs("pro"));
    assert_eq!(state.desk.tabs().folded, words(&["pro"]));
    state.act(|desk| desk.fold_tabs("pro"));
    assert!(state.desk.tabs().folded.is_empty());
}

/// Nothing of the store is touched for a window in windows: its tabs stay as they were remembered.
#[test]
fn in_windows_nothing_of_the_tabs_moves() {
    let mut state = window();
    settings(&mut state, json!({ "sessionLayout": "windows" }));
    let before = state.desk.tabs().clone();
    for id in ["a", "b", "c"] {
        show(&mut state, id);
    }
    close(&mut state, "b");
    state.act(|desk| desk.resized(700.0));
    assert_eq!(*state.desk.tabs(), before);
    assert!(state.store.connection() != store::Connection::Stopped);
    state.act(|desk| desk.note_out("session:a", true));
    state.act(|desk| desk.put_back(&OutTarget::Session { session_id: "a".into() }));
    assert_eq!(*state.desk.tabs(), before);
}

/// The server drops a session before its tab closes: the next one is still the one beside it, as the page has it.
#[test]
fn a_session_removed_gives_way_to_the_tab_beside_it() {
    let mut state = window();
    open(&mut state, &["a", "b", "c", "d"]);
    show(&mut state, "c");
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "c" }));
    assert_eq!(shown(&state), showing(&["d"], Some("d")));
    assert_eq!((groups(&state), closed(&state)), (grouped(&[&["a", "b", "d"]]), vec![]));
}

/// Beside it in the bar: by section, not in the order of opening.
#[test]
fn a_session_removed_gives_way_to_the_tab_beside_it_in_its_section() {
    let tagged = |id: &str| with(session(id), json!({ "tags": ["Pro"] }));
    let mut state = window_on(&[tagged("a"), session("b"), tagged("c"), session("d")]);
    settings(&mut state, json!({ "listSections": { "sections": [{ "id": "pro", "name": "Pro" }], "placed": {} }, "sectionsByTag": true }));
    open(&mut state, &["a", "b", "c", "d"]);
    show(&mut state, "a");
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!(shown(&state), showing(&["c"], Some("c")));
}

/// The same for what a linked computer no longer has, and for a computer removed.
#[test]
fn a_session_gone_with_its_machine_gives_way_to_the_tab_beside_it() {
    let [x, y, z] = ["x", "y", "z"].map(|id| format!("{M}_{id}"));
    let greeted = || {
        let mut state = window_on(&[session("a"), session("b")]);
        hear(&mut state, json!({ "t": "machines", "machines": [machine("online")] }));
        hear(&mut state, theirs(&[&x, &y, &z]));
        state
    };
    let mut state = greeted();
    open(&mut state, &["a", &x, &y, &z]);
    show(&mut state, &y);
    hear(&mut state, theirs(&[&x, &z]));
    assert_eq!((state.opened(), groups(&state)), (Some(z.as_str()), grouped(&[&["a", &x, &z]])), "no longer there");
    let mut state = greeted();
    open(&mut state, &["a", &x, "b"]);
    show(&mut state, &x);
    hear(&mut state, json!({ "t": "machines", "machines": [] }));
    assert_eq!((state.opened(), groups(&state)), (Some("b"), grouped(&[&["a", "b"]])), "the computer removed");
}
