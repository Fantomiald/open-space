//! The cases of `src/state/git-steps.test.ts`.

use serde_json::{Value, json};

use super::super::PrEntry;
use super::super::places::Place;
use super::super::steps::{Flow, Step, flow_of, last_actions};
use crate::protocol::{GitRepo, GitState, Logged, PrDetail, PrPilot, PullRequestLink};
use crate::rules::git::CONFLICT;

fn with(mut value: Value, more: Value) -> Value {
    for (key, given) in more.as_object().expect("an object") {
        value[key] = given.clone();
    }
    value
}

fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("what the server says")
}

fn file() -> Value {
    json!({ "path": "a.ts", "status": "modified", "added": 1, "removed": 0, "patch": "", "mine": true })
}

fn repo(given: Value) -> GitRepo {
    let commit = json!({ "sha": "a", "subject": "Export", "author": "", "at": 0, "pushed": true });
    let repo = json!({ "root": "/w", "name": "w", "branch": "export", "base": "main", "onBase": false, "behind": 0, "unpushed": 0, "published": true,
        "remote": { "host": "github.com", "repo": "acme/web" }, "files": [], "more": 0, "commits": [commit] });
    read(with(repo, given))
}

fn options() -> Value {
    json!({ "review": true, "checks": true, "comments": true, "conflicts": true, "merge": false })
}

fn said(flow: &Flow) -> (Step, String, bool) {
    // the name of the status alone, as the page's `kind`
    let kind = format!("{:?}", flow.status);
    (flow.step, kind.split(|c: char| !c.is_alphanumeric()).next().unwrap_or_default().to_owned(), flow.driving)
}

fn local(given: Value, around: Value) -> (Step, String, bool) {
    let repo = repo(given);
    let place = Place { key: "/w", name: "w".into(), repo: Some(&repo), link: None };
    said(&flow_of(&read::<GitState>(around), &place, None))
}

fn online(given: Value, pilot: Value, here: Value) -> (Step, String, bool) {
    let detail = json!({ "url": "u", "number": 7, "host": "github.com", "repo": "acme/web", "title": "t", "body": "", "state": "open", "author": "alex", "viewer": "alex",
        "mine": true, "canWrite": true, "base": "main", "head": "export", "headSha": "a", "conflicts": false, "computing": false, "held": false, "needsReview": false, "checks": [],
        "threads": [], "reviewers": [], "methods": ["squash"], "added": 1, "removed": 0, "files": 1, "root": "/w", "readAt": 0 });
    let detail: PrDetail = read(with(detail, given));
    let link = json!({ "forge": "github", "host": "github.com", "repo": "acme/web", "number": 7, "url": "u", "title": "t", "checks": "none", "review": "none", "head": "export" });
    let link: PullRequestLink = read(with(link, json!({ "state": detail.state })));
    let pilot: PrPilot = read(with(json!({ "mode": "manual", "options": options() }), pilot));
    let repo = repo(here);
    let place = Place { key: "/w", name: "w".into(), repo: Some(&repo), link: Some(&link) };
    said(&flow_of(&GitState::default(), &place, Some(&PrEntry { detail: Some(detail), pilot, error: None })))
}

fn at(step: Step, status: &str, driving: bool) -> (Step, String, bool) {
    (step, status.to_owned(), driving)
}

/// before the pull request: the files, the push, the review, then opening it
#[test]
fn before_the_pull_request() {
    let none = || json!({});
    assert_eq!(local(json!({ "files": [file()] }), none()), at(Step::Changes, "Files", false));
    assert_eq!(local(json!({ "unpushed": 1 }), none()), at(Step::Changes, "Unpushed", false));
    assert_eq!(local(none(), none()), at(Step::Review, "Review", false));
    assert_eq!(local(none(), json!({ "points": [{ "id": "p", "path": "", "line": null, "text": "x" }] })), at(Step::Review, "Found", false));
    assert_eq!(local(json!({ "reviewed": "skipped" }), none()), at(Step::Pull, "Pull", false));
    assert_eq!(local(json!({ "onBase": true, "commits": [] }), none()), at(Step::Changes, "Nothing", false));
    let flight = json!({ "options": options(), "attempts": 0, "costUsd": 0 });
    assert_eq!(local(json!({ "files": [file()], "flight": flight }), none()), at(Step::Changes, "Files", true));
    let stopped = with(flight, json!({ "stopped": "attempts" }));
    assert_eq!(local(json!({ "files": [file()], "flight": stopped }), none()), at(Step::Changes, "Stopped", false));
}

/// on the pull request: what waits for the user, whoever drives
#[test]
fn on_the_pull_request() {
    let (none, auto) = (|| json!({}), || json!({ "mode": "auto" }));
    let red = || json!({ "checks": [{ "name": "t", "state": "failure" }] });
    assert_eq!(online(red(), none(), none()), at(Step::Feedback, "Red", false));
    assert_eq!(online(red(), auto(), none()), at(Step::Feedback, "Red", true));
    assert_eq!(online(json!({ "conflicts": true }), none(), none()), at(Step::Feedback, "Conflict", false));
    let asks = json!({ "mode": "auto", "verdicts": { CONFLICT: { "verdict": "ask", "heard": 0 } } });
    assert_eq!(online(json!({ "conflicts": true }), asks, none()), at(Step::Feedback, "Decide", false));
    assert_eq!(online(json!({ "moved": true }), auto(), none()), at(Step::Feedback, "Moved", false));
    let waits = json!({ "needsReview": true, "reviewers": [{ "login": "lea", "state": "pending" }] });
    assert_eq!(online(waits, auto(), none()), at(Step::Feedback, "Waiting", true));
    assert_eq!(online(none(), auto(), none()), at(Step::Merge, "Ready", false));
    assert_eq!(online(json!({ "state": "closed" }), none(), none()), at(Step::Feedback, "Closed", false));
}

/// work done since shows first on a calm pull request, and starts over once it is merged
#[test]
fn work_done_since_shows_first() {
    let none = || json!({});
    let files = || json!({ "files": [file()] });
    assert_eq!(online(none(), none(), files()), at(Step::Changes, "Files", false));
    assert_eq!(online(json!({ "conflicts": true }), none(), files()), at(Step::Feedback, "Conflict", false));
    assert_eq!(online(json!({ "state": "merged" }), none(), none()), at(Step::Merge, "Merged", false));
    assert_eq!(online(json!({ "state": "merged" }), none(), files()), at(Step::Changes, "Files", false));
}

/// the last actions of the turn under way only
#[test]
fn the_last_actions_of_the_turn_under_way_only() {
    let act = |seq: u64, id: &str, who: &str| json!({ "seq": seq, "at": 0, "ev": { "k": "act", "who": who, "id": id, "tool": "Read", "detail": id } });
    let events: Vec<Logged> = read(json!([
        act(1, "old", "chef"),
        { "seq": 2, "at": 0, "ev": { "k": "end", "ok": true, "ms": 1 } },
        act(3, "a", "chef"),
        act(4, "helper", "x"),
        act(5, "b", "chef")
    ]));
    let last: Vec<_> = last_actions(events.iter()).into_iter().map(|(_, detail)| detail).collect();
    assert_eq!(last, ["a", "b"]);
}

/// The steps shown are those the forge has: no feedback nor merge without GitHub, nothing past the review without a remote.
#[test]
fn a_place_without_github_has_fewer_steps() {
    let count = |remote: Value, forge: Option<&str>| {
        let repo = repo(json!({ "remote": remote }));
        let link: Option<PullRequestLink> = forge.map(|forge| read(json!({ "forge": forge, "state": "open", "head": "export" })));
        flow_of(&GitState::default(), &Place { key: "/w", name: "w".into(), repo: Some(&repo), link: link.as_ref() }, None).steps.len()
    };
    let remote = || json!({ "host": "github.com", "repo": "acme/web" });
    assert_eq!((count(Value::Null, None), count(remote(), Some("gitea")), count(remote(), None), count(remote(), Some("github"))), (2, 3, 5, 5));
}
