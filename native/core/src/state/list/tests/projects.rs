//! src/state/projects.test.ts, and the folders offered for a new session (src/state/logic.test.ts).

use std::collections::{BTreeMap, HashSet};

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{Session, TeamRun};
use crate::state::list::folders::match_folders;
use crate::state::list::projects::*;
use crate::state::list::queue::Seen;

fn session(id: &str, cwd: &str, more: Value) -> Session {
    read(with(json!({ "id": id, "cwd": cwd, "state": "wait", "turns": 0, "createdAt": 0 }), more))
}

fn of(sessions: &[Session], runs: Value) -> Vec<Project> {
    let runs: Vec<TeamRun> = read(runs);
    projects_of(sessions, &Seen::new(), &runs, |_| None)
}

fn names(projects: &[Project]) -> Vec<&str> {
    projects.iter().map(|project| project.name.as_str()).collect()
}

fn counts(projects: &[Project]) -> Vec<(&str, usize)> {
    projects.iter().map(|project| (project.name.as_str(), project.count)).collect()
}

/// leaves out the sessions of a pipeline run that ended
#[test]
fn leaves_out_the_sessions_of_a_pipeline_run_that_ended() {
    let all = [session("a", "/code/app", json!({})), session("m", "/code/tool", json!({ "team": { "runId": "r1", "member": "x" } }))];
    assert_eq!(names(&of(&all, json!([{ "id": "r1", "ended": true }]))), ["app"]);
    assert_eq!(names(&of(&all, json!([{ "id": "r1" }]))), ["app", "tool"]);
}

/// leaves out a trigger run that is in no room
#[test]
fn leaves_out_a_trigger_run_that_is_in_no_room() {
    let all = [session("a", "/code/app", json!({})), session("t", "/code/app", json!({ "state": "done", "trigger": { "id": "nightly" } }))];
    assert_eq!(counts(&of(&all, json!([]))), [("app", 1)]);
}

/// counts a session on a branch of its own in the folder it was asked for
#[test]
fn counts_a_session_on_a_branch_in_the_folder_it_was_asked_for() {
    let branch = session("b", "/code/app/.claude/worktrees/x", json!({ "worktree": { "home": "/code/app" } }));
    assert_eq!(project_of(&branch), "/code/app");
    assert_eq!(counts(&of(&[session("a", "/code/app", json!({})), branch], json!([]))), [("app", 2)]);
}

/// counts a session in a worktree made outside Snowkite in its main checkout
#[test]
fn counts_a_session_in_an_outside_worktree_in_its_main_checkout() {
    let outside = session("c", "/code/app-feature", json!({ "checkout": "/code/app" }));
    assert_eq!(project_of(&outside), "/code/app");
    assert_eq!(counts(&of(&[session("a", "/code/app", json!({})), outside], json!([]))), [("app", 2)]);
}

/// sorts by name, tells same-named folders apart and flags the one waiting for the user
#[test]
fn sorts_by_name_and_tells_same_named_folders_apart() {
    let all = [session("a", "/web/app", json!({})), session("b", "/mobile/app", json!({ "state": "perm", "permissions": [{}] })), session("c", "/code/blog", json!({}))];
    let found = of(&all, json!([]));
    assert_eq!(found.iter().map(|project| (project.name.as_str(), project.waiting)).collect::<Vec<_>>(), [("blog", false), ("mobile/app", true), ("web/app", false)]);
}

/// keeps every session in sight with no project picked, or only one project there
#[test]
fn keeps_every_session_in_sight_with_no_project_picked() {
    let one = session("a", "/code/app", json!({}));
    assert_eq!(active_project(&of(std::slice::from_ref(&one), json!([])), "/code/app"), "");
    assert_eq!(active_project(&of(&[one.clone(), session("b", "/code/blog", json!({}))], json!([])), "/code/gone"), "");
    assert!(in_project(&one, ""));
    assert!(!in_project(&one, "/code/blog"));
}

#[test]
fn a_project_on_a_machine_says_which_and_is_not_the_one_of_the_same_path_here() {
    let all = [session("a", "/code/app", json!({})), session("abcd1234_s", "/code/app", json!({ "machine": "abcd1234" }))];
    let machines = BTreeMap::from([("abcd1234".to_owned(), "Studio".to_owned())]);
    let found = projects_of(&all, &Seen::new(), &[], |id| machines.get(id).map(String::as_str));
    let folders: HashSet<&str> = found.iter().map(|project| project.folder.as_str()).collect();
    assert_eq!(folders, HashSet::from(["/code/app", "abcd1234:/code/app"]));
    assert_eq!(names(&found), ["app", "app · Studio"]);
}

fn directories() -> Vec<String> {
    ["/Users/max/Projects", "/Users/max/Projects/api", "/Users/max/Projects/my-api", "/Users/max/apiary", "/Users/max/Notes"].map(str::to_owned).to_vec()
}

/// offers every folder when nothing is typed, and those holding the text otherwise, the ones named by it first
#[test]
fn offers_every_folder_when_nothing_is_typed_else_those_holding_it() {
    let all = directories();
    assert_eq!(match_folders(&all, "  ", 50), all.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(match_folders(&all, "API", 50), ["/Users/max/Projects/api", "/Users/max/apiary", "/Users/max/Projects/my-api"]);
    assert!(match_folders(&all, "nothing", 50).is_empty());
    assert_eq!(match_folders(&all, "", 2).len(), 2);
}

/// reads a path typed with "~" or in full the same way
#[test]
fn reads_a_path_typed_with_a_tilde_or_in_full_the_same_way() {
    assert_eq!(match_folders(&directories(), "~/Projects/a", 50), ["/Users/max/Projects/api"]);
    assert_eq!(match_folders(&directories(), "/Users/max/Projects/a", 50), ["/Users/max/Projects/api"]);
}
