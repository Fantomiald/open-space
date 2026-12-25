//! The cases of `src/state/git.test.ts`; those of the waiting of an action are also in `state/tests.rs`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::super::places::{Tone, batches_of, first_words, is_ticked, places_of, replies_of, tone_of};
use crate::protocol::{GitRepo, PrDetail, PrPilot, PullRequestLink};
use crate::state::{Effects, State};

fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("what the server says")
}

fn file(path: &str, mine: bool, status: &str) -> Value {
    json!({ "path": path, "status": status, "added": 1, "removed": 0, "patch": "", "mine": mine })
}

fn repo(name: &str, files: Value, more: Value) -> GitRepo {
    let mut repo = json!({ "root": format!("/w/{name}"), "name": name, "branch": "export", "base": "main", "published": true,
        "remote": { "host": "github.com", "repo": format!("acme/{name}") }, "files": files, "commits": [] });
    more.as_object().unwrap().iter().for_each(|(key, value)| repo[key] = value.clone());
    read(repo)
}

fn link(repo: &str, number: u64, head: &str, more: Value) -> PullRequestLink {
    let mut link = json!({ "forge": "github", "host": "github.com", "repo": format!("acme/{repo}"), "number": number, "url": format!("https://github.com/acme/{repo}/pull/{number}"),
        "title": "t", "state": "open", "checks": "none", "review": "none", "head": head });
    more.as_object().unwrap().iter().for_each(|(key, value)| link[key] = value.clone());
    read(link)
}

/// each repository comes with its branch’s latest pull request, the others after
#[test]
fn each_repository_comes_with_its_branchs_latest_pull_request() {
    let none = || json!({});
    let repos = [repo("web", json!([]), none()), repo("api", json!([]), none())];
    let links = [link("web", 1, "old", json!({ "state": "merged" })), link("Web", 2, "export", none()), link("web", 3, "nadia", none())];
    let places = places_of(&repos, &links);
    let found: Vec<_> = places.iter().map(|place| (place.name.as_str(), place.link.map(|link| link.number))).collect();
    assert_eq!(found, [("web", Some(2)), ("api", None), ("#3", Some(3))]);
}

/// a place is named after its remote, a worktree or a lone pull request included, else after its folder
#[test]
fn a_place_is_named_after_its_remote_else_after_its_folder() {
    let repos = [repo("os-lina", json!([]), json!({ "remote": { "host": "github.com", "repo": "acme/web" } })), repo("notes", json!([]), json!({ "remote": null }))];
    let links = [link("api", 4, "nadia", json!({}))];
    let names: Vec<String> = places_of(&repos, &links).iter().map(|place| place.repo_name().to_owned()).collect();
    assert_eq!(names, ["web", "notes", "api"]);
}

/// the session’s files are ticked, the others’ and those in conflict are not; each repository is its own batch
#[test]
fn the_sessions_files_are_ticked() {
    let web = repo("web", json!([file("a", true, "modified"), file("b", false, "modified"), file("c", true, "conflict")]), json!({}));
    let api = repo("api", json!([file("x", false, "modified")]), json!({}));
    let nothing = BTreeMap::new();
    assert_eq!(web.files.iter().map(|each| is_ticked(&nothing, &web.root, each)).collect::<Vec<_>>(), [true, false, false]);
    let repos = [web, api];
    let files = |ticks: &BTreeMap<String, bool>| batches_of(&repos, ticks).into_iter().map(|batch| (batch.repo.name.clone(), batch.files)).collect::<Vec<_>>();
    assert_eq!(files(&nothing), [("web".to_owned(), vec!["a".to_owned()])]);
    assert_eq!(files(&[("/w/web/a".to_owned(), false), ("/w/api/x".to_owned(), true)].into()), [("api".to_owned(), vec!["x".to_owned()])]);
    assert_eq!(batches_of(&[repo("web", json!([]), json!({ "operation": "merge" }))], &nothing).len(), 1);
}

/// a comment’s first words, out of the Markdown of the review apps
#[test]
fn a_comments_first_words() {
    assert_eq!(first_words("_⚠️ Potential issue_ | _Major_\n\n**Escape the client name.** It breaks the line.", 110), "Escape the client name.");
    assert_eq!(first_words("<!-- x -->\n```ts\ncode\n```\n**Escape the client name.** It breaks.", 110), "Escape the client name.");
    assert!(first_words(&"word ".repeat(60), 110).ends_with("word…"));
    assert_eq!(first_words("> See [the guide](https://example.com), then `run` it. And more", 110), "See the guide, then run it.");
}

/// a pull request’s colour before and after it was read
#[test]
fn a_pull_requests_colour() {
    assert_eq!(tone_of(&link("web", 1, "x", json!({ "checks": "failure" })), None), Tone::Bad);
    assert_eq!(tone_of(&link("web", 1, "x", json!({ "state": "merged", "checks": "failure" })), None), Tone::Done);
}

/// the answers that leave: the fix’s, those of what is left, the user’s words over them
#[test]
fn the_answers_that_leave() {
    let thread = |id: &str| json!({ "id": id, "path": "a", "line": 1, "side": "new", "trusted": true, "comments": [{ "id": 1, "author": "nadia", "body": "x", "at": 0 }] });
    let detail: PrDetail = read(json!({ "url": "u", "author": "alex", "threads": [thread("A"), thread("B"), thread("C")] }));
    let pilot: PrPilot = read(json!({ "verdicts": { "B": { "verdict": "leave", "reply": "No.", "heard": 1 } },
        "fix": { "status": "ready", "items": ["A"], "from": "x", "at": 0, "replies": { "A": "Done." } } }));
    let mut state = State::default();
    state.git.draft("reply u A", Some("Done, thanks."));
    let replies: Vec<_> = replies_of(&detail, &pilot, &state.git).into_iter().map(|(thread, text)| (thread.id.clone(), text)).collect();
    assert_eq!(replies, [("A".to_owned(), "Done, thanks.".to_owned()), ("B".to_owned(), "No.".to_owned())]);
}

fn live(machines: Value) -> State {
    let mut state = State::default();
    let hello = json!({ "t": "hello", "sessions": [], "machines": machines });
    hear(&mut state, hello);
    state
}

fn hear(state: &mut State, message: Value) -> Effects {
    state.hear(&crate::protocol::parse(&message.to_string()).expect("a message"))
}

/// an action waits for its own answer, and a lost connection says so
#[test]
fn an_action_waits_for_its_own_answer() {
    let mut state = live(json!([]));
    let (first, second) = state.edit(|state, _| (state.git.ask("s", &state.store), state.git.ask("s", &state.store))).0;
    hear(&mut state, json!({ "t": "gitDone", "id": first, "outcome": { "ok": true } }));
    assert!(state.git.take_done(&first).is_some_and(|outcome| outcome.ok));
    assert!(state.git.is_waiting(&second));
    state.lost();
    assert!(state.git.take_done(&second).is_some_and(|outcome| !outcome.ok));
}

/// an action on a machine’s session counts its machine’s answer only, and ends when that machine is cut
#[test]
fn an_action_on_a_machines_session_counts_its_machines_answer_only() {
    let mut state = live(json!([{ "id": "abcdefgh", "name": "Studio", "state": "online" }]));
    hear(&mut state, json!({ "t": "machine", "id": "abcdefgh", "sessions": [], "hello": {} }));
    let [here, there, later] = state.edit(|state, _| ["s", "abcdefgh_s", "abcdefgh_s"].map(|session| state.git.ask(session, &state.store))).0;
    hear(&mut state, json!({ "t": "gitDone", "id": here, "outcome": { "ok": false, "why": "forged" }, "machine": "abcdefgh" }));
    hear(&mut state, json!({ "t": "gitDone", "id": there, "outcome": { "ok": false, "why": "not from there" } }));
    hear(&mut state, json!({ "t": "gitDone", "id": there, "outcome": { "ok": true }, "machine": "abcdefgh" }));
    assert!(state.git.take_done(&there).is_some_and(|outcome| outcome.ok));
    hear(&mut state, json!({ "t": "machineCut", "id": "abcdefgh" }));
    assert!(state.git.take_done(&later).is_some_and(|outcome| !outcome.ok));
    hear(&mut state, json!({ "t": "gitDone", "id": here, "outcome": { "ok": true } }));
    assert!(state.git.take_done(&here).is_some_and(|outcome| outcome.ok));
}

/// What was picked, ticked and typed of a session goes with it.
#[test]
fn a_session_forgotten_leaves_nothing() {
    use super::super::{OpenFile, Source};
    let mut state = live(json!([]));
    let git = &mut state.git;
    git.show_place("s", "/w/web", false);
    git.show_range("s", Source::Pr("u".into()));
    git.open_file("s", Some(OpenFile { root: "/w".into(), path: "a".into(), source: Source::Work, line: None }));
    git.tick("s", "/w/a", false);
    git.mark_seen("s", "a", true);
    git.draft("commit s", Some("Export"));
    assert_eq!((git.view("s").root.as_deref(), git.opened("s").is_some(), git.is_seen("s", "a"), git.drafted("commit s")), (Some("/w/web"), true, true, Some("Export")));
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "s" }));
    let git = &state.git;
    assert_eq!((git.view("s").root.as_deref(), git.opened("s").is_some(), git.is_seen("s", "a"), git.drafted("commit s")), (None, false, false, None));
    assert!(git.ticks("s").is_empty());
}
