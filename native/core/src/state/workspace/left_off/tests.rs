use serde_json::json;

use super::*;
use crate::state::State;
use crate::state::workspace::testing::{connected, hear};

#[test]
fn a_tool_opened_again_is_the_last_one_and_one_closed_is_gone() {
    let mut left = LeftOff::default();
    for tool in ["files", "changes", "files"] {
        left.open_tool("a", tool);
    }
    assert_eq!(left.tools("a"), ["changes", "files"]);
    left.close_tool("a", "files");
    left.close_tool("b", "files");
    assert_eq!(left.tools("a"), ["changes"]);
    assert!(left.tools("b").is_empty());
}

/// what was left off in a session is kept while its tab can open again, and forgotten with the session
#[test]
fn what_was_left_off_is_kept_once_its_window_is_closed_and_goes_with_the_session() {
    let mut state = connected();
    hear(&mut state, json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "state": "wait", "turns": 1, "cwd": "/w" }] }));
    state.show("a");
    let left = &mut state.workspace.left_off;
    left.open_tool("a", "files");
    left.begin_answers("a", Begun { request: "r".into(), step: 1, ..Begun::default() });
    for key in ["a", "run:r1"] {
        left.leave_place(key, Place { entry: Some("1".into()), top: 10.0, ..Place::default() });
    }
    let kept = |state: &State| {
        let left = &state.workspace.left_off;
        [left.place("a").is_some(), !left.tools("a").is_empty(), left.answers("a").is_some()]
    };
    state.act(|desk| desk.close("a"));
    assert_eq!(kept(&state), [true; 3]);
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "a" }));
    assert_eq!(kept(&state), [false; 3]);
    assert!(state.workspace.left_off.place("run:r1").is_some());
    hear(&mut state, json!({ "t": "teams", "state": { "teams": [], "runs": [] } }));
    assert!(state.workspace.left_off.place("run:r1").is_none());
}
