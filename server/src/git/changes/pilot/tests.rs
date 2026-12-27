//! The tests of main's pilot.ts and of the rules of shared/git.ts it stands on, with GitHub, git and the session played.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{
    CheckState, FixStatus, GitFile, GitOutcome, MergeMethod, PilotMode, PilotOption, PilotOptions, PilotStop, PrAction, PrCheck, PrDetail, PrThread, PullRequestLink,
    ReviewComment, ReviewEvent,
};

use super::board::*;
use super::*;
use crate::git::panel::autopilot::DEFAULT_PILOT_OPTIONS;
use crate::git::repo::done;
use crate::git::words::words;
use crate::sessions::session::TurnEnd;

const S: &str = "session-1";
const URL: &str = "https://github.com/acme/web/pull/7";

fn sha(letter: &str) -> String {
    letter.repeat(40)
}

fn thread_with(id: &str, more: Value) -> PrThread {
    let mut thread = json!({ "id": id, "path": "src/a.ts", "line": 3, "side": "new", "resolved": false, "trusted": true, "comments": [{ "id": 1, "author": "nadia", "body": "why?", "at": 1 }] });
    thread.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(thread).unwrap()
}

fn thread(id: &str) -> PrThread {
    thread_with(id, json!({}))
}

fn check(name: &str, state: CheckState) -> PrCheck {
    PrCheck { name: name.into(), state, url: None, job: None, run: None, red_on_base: false }
}

fn detail() -> PrDetail {
    serde_json::from_value(json!({
        "url": URL, "number": 7, "host": "github.com", "repo": "acme/web", "title": "Export", "body": "", "state": "open", "author": "alex", "viewer": "alex", "mine": true, "canWrite": true,
        "base": "main", "head": "export", "headSha": sha("a"), "conflicts": false, "computing": false, "held": false, "needsReview": false, "checks": [], "threads": [], "reviewers": [],
        "methods": ["squash", "merge"], "added": 1, "removed": 0, "files": 1, "root": "/work", "readAt": 0,
    }))
    .unwrap()
}

struct World {
    file: PathBuf,
    detail: RefCell<PrDetail>,
    head: RefCell<String>,
    busy: Cell<bool>,
    spent: Cell<f64>,
    commits: RefCell<Vec<String>>,
    left: RefCell<Vec<String>>,
    push: RefCell<GitOutcome>,
    holds: Cell<bool>,
    done: RefCell<Vec<String>>,
    asked: RefCell<Vec<String>>,
    held: RefCell<Vec<bool>>,
    told: RefCell<Vec<String>>,
}

impl World {
    fn did(&self, what: String) {
        self.done.borrow_mut().push(what);
    }

    fn change(&self, change: impl FnOnce(&mut PrDetail)) {
        change(&mut self.detail.borrow_mut());
    }

    fn take_done(&self) -> Vec<String> {
        self.done.borrow().clone()
    }
}

fn now<'a, T: 'a>(value: T) -> LocalBoxFuture<'a, T> {
    Box::pin(std::future::ready(value))
}

impl Github for World {
    fn detail<'a>(&'a self, _link: &'a PullRequestLink, _root: Option<String>) -> LocalBoxFuture<'a, Result<PrDetail, String>> {
        now(Ok(self.detail.borrow().clone()))
    }
    fn log<'a>(&'a self, _link: &'a PullRequestLink, _check: &'a PrCheck) -> LocalBoxFuture<'a, Result<String, String>> {
        now(Ok("expected 1, got 2".into()))
    }
    fn reply<'a>(&'a self, _link: &'a PullRequestLink, thread: &'a PrThread, text: &'a str, resolve: bool) -> LocalBoxFuture<'a, Result<(), String>> {
        self.did(format!("reply {} \"{text}\"{}", thread.id, if resolve { " settled" } else { "" }));
        now(Ok(()))
    }
    fn rerun<'a>(&'a self, _link: &'a PullRequestLink, check: &'a PrCheck) -> LocalBoxFuture<'a, Result<(), String>> {
        self.did(format!("rerun {}", check.name));
        now(Ok(()))
    }
    fn review<'a>(
        &'a self,
        _link: &'a PullRequestLink,
        event: &'a ReviewEvent,
        _body: &'a str,
        points: &'a [ReviewComment],
        _head_sha: &'a str,
    ) -> LocalBoxFuture<'a, Result<(), String>> {
        self.did(format!("review {} {}", event.as_str(), points.len()));
        now(Ok(()))
    }
    fn merge<'a>(
        &'a self,
        _link: &'a PullRequestLink,
        method: &'a MergeMethod,
        head_sha: &'a str,
        _title: Option<&'a str>,
        _body: Option<&'a str>,
    ) -> LocalBoxFuture<'a, Result<(), String>> {
        self.did(format!("merge {} {}", method.as_str(), &head_sha[..2]));
        now(Ok(()))
    }
    fn ready<'a>(&'a self, _link: &'a PullRequestLink) -> LocalBoxFuture<'a, Result<(), String>> {
        now(Ok(()))
    }
    fn reopen<'a>(&'a self, _link: &'a PullRequestLink) -> LocalBoxFuture<'a, Result<(), String>> {
        self.did("reopen".into());
        now(Ok(()))
    }
    fn ask_review<'a>(&'a self, _link: &'a PullRequestLink, _login: &'a str) -> LocalBoxFuture<'a, Result<(), String>> {
        now(Ok(()))
    }
}

/// The server the pilots see.
struct Deps(Rc<World>);

impl PilotDeps for Deps {
    fn file(&self) -> PathBuf {
        self.0.file.clone()
    }
    fn github(&self) -> &dyn Github {
        &*self.0
    }
    fn link(&self, _session_id: &str, _url: &str) -> Option<PullRequestLink> {
        let link = json!({ "forge": "github", "host": "github.com", "repo": "acme/web", "number": 7, "url": URL, "title": "Export", "state": "open", "checks": "none", "review": "none", "watched": false, "checkedAt": 0, "head": "export" });
        serde_json::from_value(link).ok()
    }
    fn place<'a>(&'a self, _session_id: &'a str, _link: &'a PullRequestLink) -> LocalBoxFuture<'a, Option<String>> {
        now(Some("/work".into()))
    }
    fn ask(&self, _session_id: &str, prompt: &str, _shown: &str) -> Result<(), String> {
        self.0.asked.borrow_mut().push(prompt.into());
        self.0.busy.set(true);
        Ok(())
    }
    fn busy(&self, _session_id: &str) -> bool {
        self.0.busy.get()
    }
    fn spent(&self, _session_id: &str) -> f64 {
        self.0.spent.get()
    }
    fn hold(&self, _session_id: &str, on: bool) {
        self.0.held.borrow_mut().push(on);
    }
    fn changed(&self, _session_id: &str, _url: &str) {}
    fn notify(&self, _session_id: &str, text: &str) {
        self.0.told.borrow_mut().push(text.into());
    }
    fn refresh(&self, _session_id: &str, _url: &str) {}
    fn log(&self, message: &str) {
        panic!("{message}");
    }
    fn leftovers<'a>(&'a self, _session_id: &'a str, _root: &'a str) -> LocalBoxFuture<'a, Vec<GitFile>> {
        let file = |path: &String| serde_json::from_value(json!({ "path": path, "status": "modified", "added": 1, "removed": 0, "patch": "", "mine": true })).unwrap();
        now(self.0.left.borrow().iter().map(file).collect())
    }
    fn head<'a>(&'a self, _root: &'a str) -> LocalBoxFuture<'a, String> {
        now(self.0.head.borrow().clone())
    }
    fn holds<'a>(&'a self, _root: &'a str, _sha: &'a str) -> LocalBoxFuture<'a, bool> {
        now(self.0.holds.get())
    }
    fn commits<'a>(&'a self, _root: &'a str, _since: &'a str) -> LocalBoxFuture<'a, Vec<String>> {
        now(self.0.commits.borrow().clone())
    }
    fn commit<'a>(&'a self, _root: &'a str, _message: &'a str, files: &'a [String]) -> LocalBoxFuture<'a, GitOutcome> {
        self.0.did(format!("commit {}", files.join(",")));
        self.0.left.borrow_mut().clear();
        *self.0.head.borrow_mut() = sha("c");
        now(done())
    }
    fn push<'a>(&'a self, _root: &'a str, branch: &'a str) -> LocalBoxFuture<'a, GitOutcome> {
        self.0.did(format!("push {branch}"));
        now(self.0.push.borrow().clone())
    }
    fn drop_to<'a>(&'a self, _root: &'a str, to: &'a str) -> LocalBoxFuture<'a, GitOutcome> {
        self.0.did(format!("drop {}", &to[..2]));
        *self.0.head.borrow_mut() = to.to_owned();
        now(done())
    }
}

struct Set {
    world: Rc<World>,
    pilots: Pilots,
    _folder: tempfile::TempDir,
}

fn set_up(change: impl FnOnce(&mut PrDetail)) -> Set {
    let folder = tempfile::tempdir().unwrap();
    let mut given = detail();
    change(&mut given);
    let world = Rc::new(World {
        file: folder.path().join("pilots.json"),
        detail: RefCell::new(given),
        head: RefCell::new(sha("a")),
        busy: Cell::default(),
        spent: Cell::default(),
        commits: RefCell::default(),
        left: RefCell::default(),
        push: RefCell::new(done()),
        holds: Cell::new(true),
        done: RefCell::default(),
        asked: RefCell::default(),
        held: RefCell::default(),
        told: RefCell::default(),
    });
    let pilots = Pilots::new(Rc::new(Deps(world.clone())));
    Set { world, pilots, _folder: folder }
}

impl Set {
    async fn act(&self, action: PrAction) -> Result<(), String> {
        self.pilots.act(S, URL, action).await
    }

    async fn auto(&self) {
        self.act(PrAction::Mode { mode: PilotMode::Auto }).await.unwrap();
    }

    async fn fix(&self, items: &[&str]) {
        self.act(PrAction::Fix { items: items.iter().map(|item| (*item).to_owned()).collect() }).await.unwrap();
    }

    /// The turn the session was given ends, its head moved and these commits made.
    async fn turn(&self, commits: &[&str], head: Option<&str>, left: &[&str]) {
        self.world.busy.set(false);
        *self.world.commits.borrow_mut() = commits.iter().map(|each| (*each).to_owned()).collect();
        *self.world.left.borrow_mut() = left.iter().map(|each| (*each).to_owned()).collect();
        if let Some(head) = head {
            *self.world.head.borrow_mut() = sha(head);
        }
        self.pilots.turn_ended(S, TurnEnd::Done).await;
    }

    fn pilot(&self) -> shared::types::PrPilot {
        self.pilots.of(S, URL)
    }

    fn asked(&self) -> Vec<String> {
        self.world.asked.borrow().clone()
    }
}

fn push_action(replies: &[(&str, &str)]) -> PrAction {
    PrAction::Push { replies: replies.iter().map(|(id, text)| ((*id).to_owned(), (*text).to_owned())).collect() }
}

#[tokio::test]
async fn manual_the_fix_is_written_held_shown_then_leaves_with_its_answers_after_the_user_s_go_only() {
    let set = set_up(|detail| {
        detail.conflicts = true;
        detail.checks = vec![check("tests", CheckState::Failure)];
        detail.threads = vec![thread("T1"), thread("T2"), thread("T3")];
    });
    set.fix(&[CONFLICT, &check_id("tests"), "T1", "T2"]).await;
    assert_eq!(set.pilot().fix.unwrap().status, FixStatus::Working);
    assert_eq!(set.world.held.borrow().last(), Some(&true));
    let asked = set.asked();
    assert!(asked[0].contains("expected 1, got 2") && asked[0].contains("[T1] src/a.ts:3") && !asked[0].contains("[T3]"), "{}", asked[0]);
    let kept = set.pilots.report(
        S,
        URL,
        &json!([{ "id": "T1", "verdict": "fix", "reply": "Added." }, { "id": "T2", "verdict": "leave", "reply": "On purpose." }, { "id": "nope", "verdict": "fix" }]),
    );
    assert_eq!(kept, Ok(2));
    set.turn(&["fix export"], Some("b"), &["src/b.ts"]).await;
    assert_eq!(set.world.take_done(), Vec::<String>::new());
    let fix = set.pilot().fix.unwrap();
    assert_eq!((fix.status, fix.commits.unwrap(), fix.files.unwrap().0), (FixStatus::Ready, vec!["fix export".to_owned()], 1.0));
    set.act(push_action(&[("T1", "Added, last column."), ("T2", "On purpose.")])).await.unwrap();
    assert_eq!(set.world.take_done(), ["commit src/b.ts", "push export", "reply T1 \"Added, last column.\" settled", "reply T2 \"On purpose.\""]);
    assert!(set.pilot().fix.is_none());
    assert_eq!(set.world.held.borrow().last(), Some(&false));
}

#[tokio::test]
async fn a_push_that_fails_keeps_the_fix_and_answers_nobody_and_the_fix_can_be_taken_back() {
    let set = set_up(|detail| detail.threads = vec![thread("T1")]);
    set.fix(&["T1"]).await;
    assert_eq!(set.act(push_action(&[])).await, Err(words().session_busy.to_owned()), "the session still works");
    *set.world.push.borrow_mut() = crate::git::repo::failed("moved");
    set.turn(&["x"], Some("b"), &[]).await;
    assert_eq!(set.act(push_action(&[("T1", "Done")])).await, Err("moved".to_owned()));
    assert_eq!(set.pilot().fix.unwrap().status, FixStatus::Ready);
    assert_eq!(set.world.take_done(), ["push export"]);
    set.act(PrAction::CancelFix).await.unwrap();
    assert_eq!((set.world.take_done().last().map(String::as_str), set.pilot().fix.is_none()), (Some("drop aa"), true));
}

#[tokio::test]
async fn automatic_it_fixes_pushes_and_answers_by_itself_leaves_choices_and_stops_after_its_tries() {
    let set = set_up(|detail| {
        detail.checks = vec![check("tests", CheckState::Failure)];
        detail.threads = vec![thread("T1"), thread_with("S1", json!({ "trusted": false }))];
    });
    set.auto().await;
    assert_eq!(set.asked().len(), 1);
    assert_eq!(set.world.held.borrow().last(), Some(&false));
    assert!(!set.asked()[0].contains("[S1]"));
    set.pilots.report(S, URL, &json!([{ "id": "T1", "verdict": "ask", "title": "Admins only?", "options": ["Yes", "No"] }])).unwrap();
    set.world.spent.set(0.4);
    set.turn(&["fix"], Some("b"), &[]).await;
    assert_eq!(set.world.take_done(), ["push export"], "nothing is answered for a choice");
    assert_eq!(set.pilot().cost_usd.0, 0.4);
    set.world.change(|detail| {
        detail.head_sha = sha("b");
        detail.checks = vec![check("tests", CheckState::Pending)];
    });
    set.pilots.drive(S, URL).await.unwrap();
    assert_eq!(set.asked().len(), 1, "a choice waits for the user, a check for its end");
    for _ in 2..=4 {
        set.world.change(|detail| detail.checks = vec![check("tests", CheckState::Failure)]);
        set.pilots.drive(S, URL).await.unwrap();
        set.turn(&["again"], None, &[]).await;
    }
    assert_eq!(set.asked().len(), 3);
    assert_eq!(set.pilot().stopped, Some(PilotStop::Attempts));
    assert!(set.world.told.borrow().last().unwrap().contains("#7"));
}

#[tokio::test]
async fn automatic_it_stops_when_someone_else_pushed_or_nothing_changed_and_merges_only_when_told_to() {
    let moved = set_up(|_| {});
    moved.auto().await;
    assert!(moved.world.take_done().is_empty());
    moved.world.holds.set(false);
    moved.world.change(|detail| {
        detail.head_sha = sha("c");
        detail.conflicts = true;
    });
    moved.pilots.drive(S, URL).await.unwrap();
    assert_eq!((moved.pilot().stopped, moved.asked().len()), (Some(PilotStop::Moved), 0));

    let empty = set_up(|detail| detail.conflicts = true);
    empty.auto().await;
    empty.turn(&[], None, &[]).await;
    assert_eq!((empty.pilot().stopped, empty.world.take_done()), (Some(PilotStop::Empty), Vec::new()));

    let merges = set_up(|detail| detail.checks = vec![check("tests", CheckState::Success)]);
    merges.act(PrAction::Option { option: PilotOption::Merge, on: true }).await.unwrap();
    merges.auto().await;
    assert_eq!(merges.world.take_done(), ["merge squash aa"]);
}

#[tokio::test]
async fn a_conflict_that_is_a_product_choice_waits_for_the_user_then_is_settled_their_way() {
    let set = set_up(|detail| detail.conflicts = true);
    set.auto().await;
    assert!(set.asked()[0].contains("merge --abort"));
    set.pilots.report(S, URL, &json!([{ "id": CONFLICT, "verdict": "ask", "title": "Once or three times?", "options": ["Once", "Three times"] }])).unwrap();
    set.turn(&[], None, &[]).await;
    assert_eq!((set.asked().len(), set.world.take_done().len(), set.pilot().stopped), (1, 0, None));
    assert!(set.world.told.borrow().last().unwrap().contains("#7"));
    set.pilots.drive(S, URL).await.unwrap();
    assert_eq!(set.asked().len(), 1);
    set.act(PrAction::Choose { item: CONFLICT.to_owned(), choice: "Once".to_owned() }).await.unwrap();
    assert!(set.asked()[1].contains("conflict: Once"), "{}", set.asked()[1]);
    set.turn(&["merge"], Some("b"), &[]).await;
    assert_eq!((set.world.take_done(), set.pilot().verdicts.get(CONFLICT).is_none()), (vec!["push export".to_owned()], true));
    set.world.change(|detail| {
        detail.conflicts = false;
        detail.head_sha = sha("b");
        detail.checks = vec![check("tests", CheckState::Success)];
    });
    set.pilots.drive(S, URL).await.unwrap();
    assert_eq!(set.world.told.borrow().len(), 1);
    set.pilots.drive(S, URL).await.unwrap();
    set.pilots.drive(S, URL).await.unwrap();
    assert_eq!(set.world.told.borrow().len(), 2, "ready to merge is told once");
}

#[tokio::test]
async fn a_pull_request_whose_branch_moved_on_github_says_so_and_can_be_opened_again() {
    let set = set_up(|_| {});
    set.world.holds.set(false);
    assert!(set.pilots.read(S, URL).await.unwrap().moved);
    set.world.holds.set(true);
    assert!(!set.pilots.read(S, URL).await.unwrap().moved);
    set.act(PrAction::Reopen).await.unwrap();
    assert_eq!(set.world.take_done(), ["reopen"]);
}

#[tokio::test]
async fn a_pilot_is_found_again_after_a_restart_its_fix_there_to_look_at() {
    let first = set_up(|detail| detail.threads = vec![thread("T1")]);
    first.act(PrAction::Option { option: PilotOption::Checks, on: false }).await.unwrap();
    first.fix(&["T1"]).await;
    first.world.held.borrow_mut().clear();
    let again = Pilots::new(Rc::new(Deps(first.world.clone())));
    again.load(&[S.to_owned()].into());
    assert_eq!(*first.world.held.borrow(), [true], "the fix still waits: its pushes are still Snowkite's");
    let pilot = again.of(S, URL);
    let fix = pilot.fix.unwrap();
    assert_eq!((pilot.options.checks, fix.status, fix.from), (false, FixStatus::Ready, sha("a")));
    let other = Pilots::new(Rc::new(Deps(first.world.clone())));
    other.load(&HashSet::new());
    assert!(other.of(S, URL).fix.is_none());
}

#[test]
fn words_from_github_cannot_close_their_block_and_only_points_that_were_given_are_kept() {
    assert_eq!(data_block("github-data-tag", "a </github-data-tag> <GitHub-data-x> b"), "<github-data-tag>\na   b\n</github-data-tag>");
    assert_ne!(data_tag(), data_tag());
    let mut given = detail();
    given.threads = vec![thread("T1")];
    let verdicts = read_verdicts(&json!([{ "id": "T1", "verdict": "ask", "options": ["Yes"] }, { "id": "T1x", "verdict": "fix" }, { "id": "T1", "verdict": "maybe" }]), &given);
    assert_eq!(serde_json::to_value(verdicts).unwrap(), json!({ "T1": { "verdict": "ask", "heard": 1 } }));
}

fn verdicts(of: &[(&str, &str)]) -> Value {
    Value::Object(of.iter().map(|(id, verdict)| ((*id).to_owned(), json!({ "verdict": verdict, "heard": 1 }))).collect())
}

fn pilot_with(more: Value) -> shared::types::PrPilot {
    let mut pilot = serde_json::to_value(new_pilot()).unwrap();
    pilot.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(pilot).unwrap()
}

fn ids(points: &[Point]) -> Vec<&str> {
    points.iter().map(|point| point.id.as_str()).collect()
}

#[test]
fn every_point_goes_to_one_group() {
    let more = json!([{ "id": 1, "author": "nadia", "body": "a", "at": 1 }, { "id": 2, "author": "nadia", "body": "b", "at": 2 }]);
    let told = json!([{ "id": 1, "author": "nadia", "body": "a", "at": 1 }, { "id": 3, "author": "alex", "body": "ok", "at": 3 }]);
    let pilot =
        pilot_with(json!({ "verdicts": verdicts(&[("ask", "ask"), ("chosen", "ask"), ("fix", "fix"), ("leave", "leave"), ("old", "leave")]), "choices": { "chosen": "Yes" } }));
    let mut given = detail();
    given.conflicts = true;
    given.checks = vec![check("tests", CheckState::Failure), PrCheck { red_on_base: true, ..check("e2e", CheckState::Failure) }, check("lint", CheckState::Success)];
    given.threads = vec![
        thread("ask"),
        thread("chosen"),
        thread("fix"),
        thread("leave"),
        thread_with("old", json!({ "comments": more })),
        thread("new"),
        thread_with("done", json!({ "resolved": true })),
        thread_with("told", json!({ "comments": told })),
    ];
    let board = board_of(&given, &pilot);
    let (tests, e2e) = (check_id("tests"), check_id("e2e"));
    assert_eq!(ids(&board.ask), ["ask"]);
    assert_eq!(ids(&board.blocks), [CONFLICT, &tests]);
    assert_eq!(ids(&board.elsewhere), [e2e.as_str()]);
    assert_eq!(ids(&board.fix), ["chosen", "fix"]);
    assert_eq!(ids(&board.unsorted), ["old", "new"]);
    assert_eq!(ids(&board.leave), ["leave"]);
    assert_eq!(ids(&board.done), ["done", "told"]);
    assert_eq!(fixable(&board).count(), 6);
}

#[test]
fn the_stage_says_the_most_pressing_thing() {
    let at = |change: &dyn Fn(&mut PrDetail), pilot: &shared::types::PrPilot| {
        let mut given = detail();
        change(&mut given);
        stage_of(&given, pilot, &board_of(&given, pilot))
    };
    let new = new_pilot();
    assert_eq!(at(&|_| {}, &new), Stage::Mergeable);
    assert_eq!(at(&|detail| (detail.state, detail.conflicts) = (shared::types::PullRequestState::Merged, true), &new), Stage::Ended);
    assert_eq!(at(&|detail| detail.conflicts = true, &new), Stage::Broken);
    assert_eq!(at(&|detail| detail.checks = vec![PrCheck { red_on_base: true, ..check("e2e", CheckState::Failure) }], &new), Stage::Mergeable);
    assert_eq!(at(&|detail| detail.checks = vec![check("tests", CheckState::Pending)], &new), Stage::Checking);
    assert_eq!(at(&|detail| detail.needs_review = true, &new), Stage::Waiting);
    assert_eq!(at(&|detail| detail.reviewers = serde_json::from_value(json!([{ "login": "nadia", "state": "changes_requested" }])).unwrap(), &new), Stage::Waiting);
    assert_eq!(at(&|detail| detail.threads = vec![thread("x")], &new), Stage::Comments);
    let ready = pilot_with(json!({ "fix": { "status": "ready", "items": [CONFLICT], "from": sha("b"), "at": 0, "replies": {} } }));
    assert_eq!(at(&|detail| detail.conflicts = true, &ready), Stage::Fix);
}

#[test]
fn the_automatic_mode_leaves_out_strangers_what_its_options_turn_off_and_checks_while_some_still_run() {
    let mut given = detail();
    given.conflicts = true;
    given.checks = vec![check("tests", CheckState::Failure)];
    given.threads = vec![thread("team"), thread_with("stranger", json!({ "trusted": false }))];
    let board = board_of(&given, &new_pilot());
    let tests = check_id("tests");
    assert_eq!(auto_items(&board, &DEFAULT_PILOT_OPTIONS, &given.checks), [CONFLICT, &tests, "team"]);
    assert_eq!(auto_items(&board, &PilotOptions { comments: false, conflicts: false, ..DEFAULT_PILOT_OPTIONS }, &given.checks), [tests.as_str()]);
    let running = [given.checks[0].clone(), check("build", CheckState::Pending)];
    assert_eq!(auto_items(&board, &DEFAULT_PILOT_OPTIONS, &running), [CONFLICT, "team"]);
}

#[test]
fn checks_taken_together() {
    assert_eq!(checks_state(&[]), shared::types::ChecksState::None);
    assert_eq!(checks_state(&[check("a", CheckState::Skipped)]), shared::types::ChecksState::Success);
    assert_eq!(checks_state(&[check("a", CheckState::Success), check("b", CheckState::Pending)]), shared::types::ChecksState::Pending);
}
