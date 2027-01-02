//! The second half of the old `forges.test.ts`: the watch of the pull requests, with a runner that plays the CLIs (no
//! network).

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{ChecksState, Forge, PullRequestLink, PullRequestState, ReviewState};
use tokio::task::LocalSet;

use super::*;
use crate::git::changes::forges::{Forges, ForgesDeps};
use crate::git::changes::run::CliResult;
use crate::i18n::st;

/// What the fake of gh, gt and git answers; None: it does not know the call.
type Answer = Box<dyn Fn(&str, &[String], Option<&Path>) -> Option<CliResult>>;

fn said(stdout: impl Into<String>) -> Option<CliResult> {
    Some(CliResult { code: 0, stdout: stdout.into(), stderr: String::new(), missing: false })
}

fn failed(code: i32, stderr: &str) -> Option<CliResult> {
    Some(CliResult { code, stdout: String::new(), stderr: stderr.to_owned(), missing: false })
}

const NOT_INSTALLED: CliResult = CliResult { code: -1, stdout: String::new(), stderr: String::new(), missing: true };

struct Runner {
    answer: Answer,
    calls: RefCell<Vec<String>>,
    github: Cell<bool>,
    gitea: Cell<bool>,
    /// while set, the CLIs take this long to answer
    delay: Cell<Duration>,
}

impl ForgesDeps for Runner {
    fn enabled(&self, forge: &Forge) -> bool {
        if *forge == Forge::Github { self.github.get() } else { self.gitea.get() }
    }

    fn run<'a>(&'a self, command: &'a str, args: &'a [String], cwd: Option<&'a Path>) -> LocalBoxFuture<'a, CliResult> {
        Box::pin(async move {
            self.calls.borrow_mut().push(format!("{command} {}", args.join(" ")));
            tokio::time::sleep(self.delay.get()).await;
            (self.answer)(command, args, cwd).unwrap_or_else(|| failed(1, &format!("unknown: {command} {}", args.join(" "))).unwrap())
        })
    }
}

fn runner(answer: Answer) -> Rc<Runner> {
    Rc::new(Runner { answer, calls: RefCell::default(), github: Cell::new(true), gitea: Cell::new(false), delay: Cell::new(Duration::ZERO) })
}

const PR_URL: &str = "https://github.com/acme/app/pull/12";

/// The one pull request of github.com.
struct World {
    pr: RefCell<Value>,
    down: Cell<bool>,
}

impl World {
    fn set(&self, key: &str, value: Value) {
        self.pr.borrow_mut()[key] = value;
    }
}

fn check_run(status: &str, conclusion: &str) -> Value {
    json!([{ "__typename": "CheckRun", "name": "ci", "status": status, "conclusion": conclusion }])
}

/// github.com with one pull request (#12 of acme/app, its checks running), gt not installed, the session's folder on acme/app.
fn github() -> (Rc<World>, Rc<Runner>) {
    let world = Rc::new(World {
        pr: RefCell::new(json!({
            "number": 12, "title": "Add login", "url": PR_URL, "state": "OPEN", "isDraft": false, "reviewDecision": "", "latestReviews": [],
            "statusCheckRollup": check_run("IN_PROGRESS", ""),
        })),
        down: Cell::new(false),
    });
    let seen = world.clone();
    let runner = runner(Box::new(move |command, args, cwd| {
        let first = args.first().map_or("", String::as_str);
        if command == "gt" {
            return Some(NOT_INSTALLED);
        }
        if first == "--version" {
            return said("gh version 2.105.0 (2026-11-17)\nhttps://github.com/cli/cli/releases/tag/v2.105.0\n");
        }
        if command == "gh" && first == "auth" {
            return said(json!({ "hosts": { "github.com": [{ "state": "success", "active": true, "host": "github.com", "login": "octo" }] } }).to_string());
        }
        if command == "git" && args.join(" ") == "remote get-url origin" {
            return if cwd == Some(Path::new("/work/app")) { said("git@github.com:acme/app.git\n") } else { failed(2, "error: No such remote") };
        }
        if command == "gh" && first == "api" {
            let status = seen.pr.borrow()["compared"].clone();
            let there = args.iter().any(|arg| arg == "repos/acme/app/compare/c0ffee...master?per_page=1");
            return if there { said(json!({ "status": status }).to_string()) } else { failed(1, "gh: Not Found (HTTP 404)") };
        }
        if command == "gh" && first == "pr" && args.get(2).is_some_and(|number| number == "12") && args.iter().any(|arg| arg.eq_ignore_ascii_case("acme/app")) {
            return if seen.down.get() { failed(1, "error connecting to api.github.com") } else { said(seen.pr.borrow().to_string()) };
        }
        None
    }));
    (world, runner)
}

struct Harness {
    clock: Cell<f64>,
    sessions: RefCell<Vec<Linked>>,
    woken: RefCell<Vec<String>>,
    told: RefCell<Vec<String>>,
    /// a computer and phones to show the news on, and what they were shown
    screen: Cell<bool>,
    shown: RefCell<Vec<String>>,
    /// a pilot drives the pull request alone, and how often it was asked to
    driven: Cell<bool>,
    drives: Cell<u32>,
    /// a rule waits for the merged ones to be in production
    shipping: Cell<bool>,
}

impl PullRequestsDeps for Harness {
    fn sessions(&self) -> Vec<Linked> {
        self.sessions.borrow().clone()
    }

    fn set_links(&self, session_id: &str, links: Vec<PullRequestLink>) {
        self.sessions.borrow_mut().iter_mut().find(|each| each.id == session_id).unwrap().pull_requests = links;
    }

    fn wake(&self, _session_id: &str, text: &str) -> Result<(), String> {
        self.woken.borrow_mut().push(text.to_owned());
        Ok(())
    }

    fn notify(&self, _session_id: &str, text: &str) {
        self.told.borrow_mut().push(text.to_owned());
    }

    fn log(&self, _message: &str) {}

    fn now(&self) -> f64 {
        self.clock.get()
    }

    fn driven(&self, _session_id: &str, _url: &str) -> bool {
        self.driven.get()
    }

    fn drive<'a>(&'a self, _session_id: &'a str, _url: &'a str) -> LocalBoxFuture<'a, Result<(), String>> {
        self.drives.set(self.drives.get() + 1);
        Box::pin(std::future::ready(Ok(())))
    }

    fn follows_shipped(&self) -> bool {
        self.shipping.get()
    }

    fn shows(&self) -> bool {
        self.screen.get()
    }

    fn show(&self, _session_id: &str, text: &str) {
        self.shown.borrow_mut().push(text.to_owned());
    }
}

impl Harness {
    fn links(&self) -> Vec<PullRequestLink> {
        self.sessions.borrow()[0].pull_requests.clone()
    }

    fn pass(&self, milliseconds: f64) {
        self.clock.set(self.clock.get() + milliseconds);
    }

    fn close(&self, closed: bool) {
        self.sessions.borrow_mut()[0].closed = closed;
    }
}

fn harness(runner: &Rc<Runner>) -> (Rc<Harness>, Rc<PullRequests>) {
    let session = Linked { id: "s1".to_owned(), name: "Ada".to_owned(), cwd: "/work/app".to_owned(), closed: false, pull_requests: Vec::new() };
    let harness = Rc::new(Harness {
        clock: Cell::new(1_000.0),
        sessions: RefCell::new(vec![session]),
        woken: RefCell::default(),
        told: RefCell::default(),
        screen: Cell::default(),
        shown: RefCell::default(),
        driven: Cell::default(),
        drives: Cell::default(),
        shipping: Cell::default(),
    });
    let forges = Rc::new(Forges::new(runner.clone()));
    let pull_requests = Rc::new(PullRequests::new(forges, harness.clone()));
    (harness, pull_requests)
}

fn url(address: &str) -> Asked {
    Asked::Url(address.to_owned())
}

/// The server's one thread.
async fn local<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(test).await
}

fn link(state: &str, checks: &str, review: &str) -> PullRequestLink {
    serde_json::from_value(json!({
        "forge": "github", "host": "github.com", "repo": "acme/app", "number": 12, "url": PR_URL, "title": "t",
        "state": state, "checks": checks, "review": review, "watched": true, "checkedAt": 0,
    }))
    .unwrap()
}

/// follows one merged elsewhere until main or master has it, and only when a rule waits for it
#[tokio::test]
async fn follows_a_merged_one_to_production() {
    local(async {
        let (world, runner) = github();
        let (harness, pull_requests) = harness(&runner);
        for (key, value) in [("state", json!("MERGED")), ("baseRefName", json!("dev")), ("mergeCommit", json!({ "oid": "c0ffee" })), ("compared", json!("diverged"))] {
            world.set(key, value);
        }
        pull_requests.link("s1", url(PR_URL), false).await.unwrap();
        let compared = || runner.calls.borrow().iter().filter(|call| call.starts_with("gh api")).count();
        harness.pass(SHIPPED_EVERY_MS);
        pull_requests.poll().await;
        assert_eq!(compared(), 0, "no rule waits for it");
        harness.shipping.set(true);
        pull_requests.poll().await;
        assert_eq!((harness.links()[0].shipped, compared()), (None, 2), "main is not there, master does not have it");
        pull_requests.poll().await;
        assert_eq!(compared(), 2, "not at every poll");
        world.set("compared", json!("ahead"));
        harness.pass(SHIPPED_EVERY_MS);
        pull_requests.poll().await;
        assert_eq!((harness.links()[0].shipped, compared()), (Some(true), 4));
        harness.pass(SHIPPED_EVERY_MS);
        pull_requests.poll().await;
        assert_eq!(compared(), 4, "it is there for good");
    })
    .await;
}

/// tells the checks once they finish, a new review, and a merge or a close alone
#[test]
fn tells_the_checks_once_they_finish() {
    use PullRequestNews::{Approved, ChangesRequested, ChecksFailed, ChecksPassed, Closed, Commented, Merged};
    let cases: [([&str; 3], [&str; 3], &[PullRequestNews]); 13] = [
        (["open", "pending", "none"], ["open", "success", "none"], &[ChecksPassed]),
        (["open", "none", "none"], ["open", "failure", "none"], &[ChecksFailed]),
        (["open", "failure", "none"], ["open", "success", "none"], &[ChecksPassed]),
        (["open", "success", "none"], ["open", "pending", "none"], &[]),
        (["open", "success", "none"], ["open", "success", "none"], &[]),
        (["open", "success", "none"], ["open", "success", "approved"], &[Approved]),
        (["open", "success", "approved"], ["open", "success", "changes_requested"], &[ChangesRequested]),
        (["open", "success", "none"], ["open", "success", "commented"], &[Commented]),
        (["open", "success", "approved"], ["open", "success", "none"], &[]),
        (["draft", "pending", "none"], ["open", "failure", "commented"], &[ChecksFailed, Commented]),
        (["open", "pending", "none"], ["merged", "success", "approved"], &[Merged]),
        (["open", "pending", "none"], ["closed", "pending", "none"], &[Closed]),
        (["merged", "success", "none"], ["merged", "success", "approved"], &[]),
    ];
    for (before, after, expected) in cases {
        let of = |[state, checks, review]: [&str; 3]| link(state, checks, review);
        assert_eq!(pull_request_news(&of(before), &of(after)), expected, "{before:?} -> {after:?}");
    }
}

/// reads every version, but the accounts only of the forges that are on
#[tokio::test]
async fn reads_every_version_but_the_accounts_only_of_the_forges_on() {
    let (_, runner) = github();
    runner.github.set(false);
    let forges = Forges::new(runner.clone());
    assert_eq!(forges.status(), [], "none before the first detection ends");
    let found = forges.detect().await;
    assert_eq!(found[0].version.as_deref(), Some("2.105.0 (2026-11-17)"), "without the name of the command");
    assert_eq!(found[0].accounts, []);
    assert_eq!((&found[2].forge, &found[2].version), (&Forge::Gitea, &None), "not installed");
    assert!(!runner.calls.borrow().iter().any(|call| call.contains("auth")), "a forge that is off is not asked who is signed in");
    runner.github.set(true);
    assert_eq!(forges.detect().await[0].accounts[0].user, "octo");
    assert_eq!(forges.status().len(), 3);
}

/// reads a Gitea pull request whose checks still run, though gt exits 8 then
#[tokio::test]
async fn reads_a_gitea_pull_request_whose_checks_still_run() {
    const HOST: &str = "http://10.0.0.5:3000";
    let runner = runner(Box::new(|command, args, _| {
        let first = args.first().map_or("", String::as_str);
        if first == "--version" {
            return if command == "gt" { said("gt version 2.0.0 (2026-11-18)\n") } else { Some(NOT_INSTALLED) };
        }
        if first == "auth" {
            return said(json!([{ "active": true, "host": HOST, "user": "me" }]).to_string());
        }
        let after = |flag: &str| args.iter().position(|arg| arg == flag).and_then(|at| args.get(at + 1)).map(String::as_str);
        if after("--host") != Some(HOST) || after("-R") != Some("team/app") || args.get(2).is_none_or(|number| number != "31") {
            return None;
        }
        match args[1].as_str() {
            "view" => said(json!({ "draft": false, "merged": false, "number": 31, "review_decision": "review_required", "state": "open", "title": "Release", "url": format!("{HOST}/team/app/pulls/31"), "reviews": [] }).to_string()),
            "checks" => Some(CliResult { code: 8, stdout: json!([{ "name": "CI", "state": "pending" }]).to_string(), stderr: String::new(), missing: false }),
            _ => None,
        }
    }));
    runner.github.set(false);
    runner.gitea.set(true);
    let (harness, pull_requests) = harness(&runner);
    local(async { pull_requests.link("s1", url(&format!("{HOST}/team/app/pulls/31")), true).await.unwrap() }).await;
    let links = harness.links();
    assert_eq!(links.len(), 1);
    let found = &links[0];
    assert_eq!(
        (found.forge.clone(), found.host.as_str(), found.repo.as_str(), found.number.0, found.state.clone(), found.checks.clone(), found.review.clone(), found.watched),
        (Forge::Gitea, HOST, "team/app", 31.0, PullRequestState::Open, ChecksState::Pending, ReviewState::None, true)
    );
}

/// never calls a forge that is off, and links nothing
#[tokio::test]
async fn never_calls_a_forge_that_is_off() {
    let (_, runner) = github();
    runner.github.set(false);
    let (harness, pull_requests) = harness(&runner);
    let refused = local(pull_requests.link("s1", url(PR_URL), true)).await;
    assert_eq!(refused, Err((st().forges.off)("github")));
    assert!(!runner.calls.borrow().iter().any(|call| call.starts_with("gh pr")));
    assert_eq!(harness.links(), []);
}

/// links a pull request by its number in the folder’s origin, once whatever the address, watched unless asked not to
#[tokio::test]
async fn links_a_pull_request_by_its_number() {
    let (_, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        let linked = pull_requests.link("s1", Asked::Number(12.0), true).await.unwrap();
        assert_eq!(
            (linked.forge, linked.host.as_str(), linked.repo.as_str(), linked.number.0, linked.url.as_str(), linked.state, linked.checks, linked.watched),
            (Forge::Github, "github.com", "acme/app", 12.0, PR_URL, PullRequestState::Open, ChecksState::Pending, true)
        );
        pull_requests.link("s1", url("https://github.com/Acme/App/pull/12/files"), false).await.unwrap();
    })
    .await;
    assert_eq!(harness.links().len(), 1, "the same pull request");
    assert!(!harness.links()[0].watched);
}

/// links a merged pull request without watching it
#[tokio::test]
async fn links_a_merged_pull_request_without_watching_it() {
    let (world, runner) = github();
    world.set("state", json!("MERGED"));
    let (_harness, pull_requests) = harness(&runner);
    assert!(!local(pull_requests.link("s1", url(PR_URL), true)).await.unwrap().watched);
}

/// does not wake its session for checks that pass nor a merge, tells the user once merged, then stops reading it
#[tokio::test]
async fn does_not_wake_its_session_for_checks_that_pass() {
    let (world, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        pull_requests.poll().await;
        assert_eq!(harness.woken.borrow().len(), 0, "nothing new");

        world.set("statusCheckRollup", check_run("COMPLETED", "SUCCESS"));
        harness.pass(60_000.0);
        pull_requests.poll().await;
        assert_eq!(harness.woken.borrow().len(), 0, "checks that pass cost no turn");
        assert_eq!(harness.told.borrow().len(), 0, "checks that pass are no news for the user");
        assert_eq!(harness.links()[0].checks, ChecksState::Success);
        assert_eq!(harness.links()[0].checked_at.0, harness.clock.get());

        world.set("state", json!("MERGED"));
        pull_requests.poll().await;
        assert_eq!(harness.woken.borrow().len(), 0, "nor a merge");
        assert_eq!(harness.told.borrow().len(), 1);
        assert_eq!(harness.links()[0].state, PullRequestState::Merged);
        assert!(!harness.links()[0].watched);
        let reads = runner.calls.borrow().len();
        pull_requests.poll().await;
        assert_eq!(runner.calls.borrow().len(), reads, "a merged pull request is not read again");
    })
    .await;
}

/// wakes its session again for checks failing on a new head commit, and for changes asked again in a new review
#[tokio::test]
async fn wakes_its_session_again() {
    let (world, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    let asked = |at: &str| json!([{ "author": { "login": "ana" }, "state": "CHANGES_REQUESTED", "submittedAt": at }]);
    let woken = || harness.woken.borrow().len();
    local(async {
        world.set("headRefOid", json!("aaa111"));
        world.set("statusCheckRollup", check_run("COMPLETED", "FAILURE"));
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        pull_requests.poll().await;
        assert_eq!(woken(), 0, "the same failure is no news");
        world.set("headRefOid", json!("bbb222"));
        pull_requests.poll().await;
        assert_eq!(woken(), 1, "the fix pushed failed too");
        assert_eq!(harness.links()[0].head_sha.as_deref(), Some("bbb222"));
        world.set("reviewDecision", json!("CHANGES_REQUESTED"));
        world.set("latestReviews", asked("2026-12-01T10:00:00Z"));
        pull_requests.poll().await;
        assert_eq!(woken(), 2);
        pull_requests.poll().await;
        assert_eq!(woken(), 2, "the same review is no news");
        world.set("latestReviews", asked("2026-12-01T12:00:00Z"));
        pull_requests.poll().await;
        assert_eq!(woken(), 3, "changes asked again after the fix");
    })
    .await;
    let saved = parse_pull_request_links(&serde_json::to_value(harness.links()).unwrap()).unwrap();
    assert_eq!((saved[0].head_sha.as_deref(), saved[0].changes_at.as_deref()), (Some("bbb222"), Some("2026-12-01T12:00:00Z")), "kept in sessions.json");
}

/// keeps the last state when the forge cannot be read, and tries again later and later
#[tokio::test]
async fn keeps_the_last_state_when_the_forge_cannot_be_read() {
    let (world, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        world.down.set(true);
        pull_requests.poll().await;
        assert_eq!(harness.links()[0].checks, ChecksState::Pending);
        let reads = runner.calls.borrow().len();
        harness.pass(60_000.0);
        pull_requests.poll().await;
        assert_eq!(runner.calls.borrow().len(), reads, "waits longer than a tick after a failure");
        world.down.set(false);
        world.set("statusCheckRollup", check_run("COMPLETED", "FAILURE"));
        harness.pass(2.0 * 60_000.0);
        pull_requests.poll().await;
        assert_eq!(harness.links()[0].checks, ChecksState::Failure);
        assert_eq!(harness.woken.borrow().len(), 1);
    })
    .await;
}

/// does not poll a watched pull request whose forge was turned off
#[tokio::test]
async fn does_not_poll_a_forge_turned_off() {
    let (_, runner) = github();
    let (_harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        runner.github.set(false);
        let reads = runner.calls.borrow().len();
        pull_requests.poll().await;
        assert_eq!(runner.calls.borrow().len(), reads);
    })
    .await;
}

/// reads neither the pull requests no longer watched nor those of a closed session
#[tokio::test]
async fn reads_neither_the_unwatched_nor_those_of_a_closed_session() {
    let (_, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        harness.close(true);
        let reads = runner.calls.borrow().len();
        pull_requests.poll().await;
        harness.close(false);
        assert!(pull_requests.set_watched("s1", PR_URL, false, false).is_some());
        pull_requests.poll().await;
        assert_eq!(runner.calls.borrow().len(), reads);
        assert_eq!(pull_requests.set_watched("s1", "https://github.com/acme/app/pull/99", true, false), None, "not linked");
        pull_requests.set_watched("s1", PR_URL, false, true);
        assert_eq!(harness.links(), [], "unlinked");
    })
    .await;
}

/// keeps the valid ones and drops the others
#[test]
fn keeps_the_valid_ones_and_drops_the_others() {
    let valid = json!({
        "forge": "gitea", "host": "http://10.0.0.5:3000", "repo": "team/app", "number": 31, "url": "http://10.0.0.5:3000/team/app/pulls/31",
        "title": "Release", "state": "open", "checks": "pending", "review": "none", "watched": true, "checkedAt": 5,
    });
    let but = |key: &str, value: Value| {
        let mut other = valid.clone();
        other[key] = value;
        other
    };
    let all = json!([valid, but("forge", json!("bitbucket")), but("number", json!(-1)), but("url", json!("javascript:alert(1)")), but("state", json!("reopened")), "nope"]);
    assert_eq!(serde_json::to_value(parse_pull_request_links(&all)).unwrap(), json!([valid]));
    assert_eq!(parse_pull_request_links(&Value::Null), None);
    assert_eq!(parse_pull_request_links(&json!([but("repo", json!("../etc"))])), None);
}

/// Cut short: the one who asked leaves while the forge is being read.
#[tokio::test(start_paused = true)]
async fn links_it_although_the_one_who_asked_left() {
    let (_, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    runner.delay.set(Duration::from_secs(5));
    local(async {
        let left = tokio::time::timeout(Duration::from_secs(1), pull_requests.link("s1", url(PR_URL), true)).await;
        assert!(left.is_err());
        assert_eq!(harness.links(), []);
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!(harness.links().len(), 1);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn polls_again_after_a_poll_that_was_dropped() {
    let (world, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        runner.delay.set(Duration::from_secs(5));
        assert!(tokio::time::timeout(Duration::from_secs(1), pull_requests.poll()).await.is_err());
        world.set("state", json!("MERGED"));
        pull_requests.poll().await;
        assert_eq!(harness.links()[0].state, PullRequestState::Merged);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn leaves_alone_a_pull_request_unlinked_while_it_was_read() {
    let (world, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        runner.delay.set(Duration::from_secs(5));
        world.set("statusCheckRollup", check_run("COMPLETED", "FAILURE"));
        let meanwhile = async {
            tokio::time::sleep(Duration::from_secs(1)).await;
            pull_requests.set_watched("s1", PR_URL, false, true);
        };
        tokio::join!(pull_requests.poll(), meanwhile);
        assert_eq!(harness.links(), []);
        assert_eq!(harness.woken.borrow().len(), 0);
    })
    .await;
}

/// tells a conflict with the base once, when it appears
#[test]
fn tells_a_conflict_when_it_appears() {
    let before = link("open", "success", "none");
    let mut after = before.clone();
    after.conflicts = Some(true);
    assert_eq!(pull_request_news(&before, &after), [PullRequestNews::Conflicts]);
    assert_eq!(pull_request_news(&after, &after), []);
    let kept = parse_pull_request_links(&serde_json::to_value([&after]).unwrap()).unwrap();
    assert_eq!(kept[0].conflicts, Some(true), "a restart does not tell it again");
}

/// shows the news of a pull request nobody watches, read every three minutes for that alone
#[tokio::test]
async fn shows_the_news_of_a_pull_request_nobody_watches() {
    let (world, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), false).await.unwrap();
        world.set("statusCheckRollup", check_run("COMPLETED", "FAILURE"));
        world.set("mergeable", json!("CONFLICTING"));
        // nothing to show it on: it is not read
        harness.pass(200_000.0);
        pull_requests.poll().await;
        assert_eq!(harness.links()[0].checks, ChecksState::Pending);
        harness.screen.set(true);
        pull_requests.poll().await;
        assert_eq!((harness.links()[0].checks.clone(), harness.links()[0].conflicts), (ChecksState::Failure, Some(true)));
        let news = &st().forges.news;
        assert_eq!(*harness.shown.borrow(), [(st().forges.shown)(12.0, "acme/app", &[news.checks_failed.to_owned(), news.conflicts.to_owned()])]);
        assert!(harness.woken.borrow().is_empty() && harness.told.borrow().is_empty(), "nobody asked to be woken");
        // not again within three minutes; unknown to GitHub for now, what was known stays
        world.set("mergeable", json!("UNKNOWN"));
        world.set("statusCheckRollup", check_run("COMPLETED", "SUCCESS"));
        harness.pass(100_000.0);
        pull_requests.poll().await;
        assert_eq!(harness.links()[0].checks, ChecksState::Failure);
        // asked for after something was done to it: read at once
        pull_requests.refresh("s1", PR_URL).await.unwrap();
        assert_eq!((harness.links()[0].checks.clone(), harness.links()[0].conflicts), (ChecksState::Success, Some(true)));
    })
    .await;
}

/// leaves a driven pull request to its pilot: read at each pass, nothing else told
#[tokio::test]
async fn leaves_a_driven_pull_request_to_its_pilot() {
    let (world, runner) = github();
    let (harness, pull_requests) = harness(&runner);
    local(async {
        pull_requests.link("s1", url(PR_URL), true).await.unwrap();
        harness.screen.set(true);
        harness.driven.set(true);
        world.set("statusCheckRollup", check_run("COMPLETED", "FAILURE"));
        pull_requests.poll().await;
        assert_eq!((harness.drives.get(), harness.links()[0].checks.clone()), (1, ChecksState::Failure));
        assert!(harness.woken.borrow().is_empty() && harness.shown.borrow().is_empty());
    })
    .await;
}
