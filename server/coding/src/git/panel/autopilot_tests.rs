//! server/autopilot.test.ts.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use shared::types::{
    GitAction, GitCommit, GitFile, GitFileStatus, GitFlight, GitRemote, GitRepo, GitState, Num, PilotOption, PilotOptions, PilotStop, PullRequestLink, ReviewEnd, ReviewPoint,
    SessionInfo,
};
use tokio::task::LocalSet;

use super::*;
use crate::claude::TurnEnd;
use crate::git::repo::{done, failed};
use crate::git::worktrees::testing::{Scratch, scratch};

const S: &str = "session-1";
const ROOT: &str = "/work";
const URL: &str = "https://github.com/acme/web/pull/7";

fn file(name: &str, mine: bool) -> GitFile {
    GitFile { path: name.to_owned(), status: GitFileStatus::Modified, added: Num(1.0), removed: Num(0.0), patch: String::new(), binary: false, truncated: false, mine, by: None }
}

#[derive(Default)]
struct World {
    busy: bool,
    spent: f64,
    refuse: Option<String>,
    push: Option<String>,
    auto: bool,
    /// the user writes to the session while the message is being written
    busy_on_suggest: bool,
    repo: Option<GitRepo>,
    points: Vec<ReviewPoint>,
    reviewing: bool,
    session: Option<SessionInfo>,
    done: Vec<String>,
    told: Vec<String>,
    landed: Vec<PilotOptions>,
}

type Shared = Rc<RefCell<World>>;

struct Pilot(Shared);

impl PullRequestPilots for Pilot {
    fn is_auto(&self, _session_id: &str, _url: &str) -> bool {
        self.0.borrow().auto
    }
    fn held(&self, _session_id: &str, _url: &str) -> bool {
        false
    }
    fn engage<'a>(&'a self, _session_id: &'a str, _url: &'a str, options: PilotOptions) -> LocalBoxFuture<'a, Result<(), String>> {
        async move {
            self.0.borrow_mut().landed.push(options);
            Ok(())
        }
        .boxed_local()
    }
    fn halt(&self, _session_id: &str, _url: &str, problem: &str) {
        self.0.borrow_mut().done.push(format!("halt {problem}"));
    }
}

struct Fake(Shared, PathBuf);

impl AutopilotDeps for Fake {
    fn file(&self) -> PathBuf {
        self.1.clone()
    }
    fn state<'a>(&'a self, _session_id: &'a str) -> LocalBoxFuture<'a, GitState> {
        async move {
            let world = self.0.borrow();
            GitState { repos: world.repo.clone().into_iter().collect(), outside: Vec::new(), points: world.points.clone(), reviewing: world.reviewing, fixing: false }
        }
        .boxed_local()
    }
    fn act<'a>(&'a self, _session_id: &'a str, action: GitAction) -> LocalBoxFuture<'a, GitOutcome> {
        async move {
            let mut world = self.0.borrow_mut();
            match action {
                GitAction::Suggest { r#for, .. } => {
                    if world.busy_on_suggest {
                        world.busy = true;
                    }
                    if r#for == SuggestFor::Commit {
                        GitOutcome { text: Some("Export invoices".to_owned()), ..done() }
                    } else {
                        GitOutcome { title: Some("Export invoices".to_owned()), text: Some("Why.".to_owned()), ..done() }
                    }
                }
                GitAction::Commit { files, branch, message, .. } => {
                    if let Some(why) = world.refuse.clone() {
                        world.done.push("refused".to_owned());
                        return GitOutcome { refused: Some(RefusedStep::Commit), ..failed(why) };
                    }
                    let on = branch.as_ref().map(|branch| format!(" on {branch}")).unwrap_or_default();
                    world.done.push(format!("commit {}{on}", files.join(",")));
                    let repo = world.repo.as_mut().unwrap();
                    repo.files.retain(|each| !files.contains(&each.path));
                    repo.commits = vec![GitCommit { sha: "a".to_owned(), subject: message, author: String::new(), at: Num(0.0), pushed: true }];
                    if let Some(branch) = branch {
                        (repo.branch, repo.on_base) = (Some(branch), false);
                    }
                    match world.push.clone() {
                        Some(why) => GitOutcome { refused: Some(RefusedStep::Push), ..failed(why) },
                        None => done(),
                    }
                }
                GitAction::Review { by } => {
                    world.done.push(format!("review by {}", by.as_deref().unwrap_or("itself")));
                    (world.busy, world.reviewing) = (true, true);
                    done()
                }
                GitAction::FixPoints { .. } => {
                    world.done.push("fixPoints".to_owned());
                    world.busy = true;
                    done()
                }
                GitAction::Repair { .. } => {
                    world.done.push("repair".to_owned());
                    world.busy = true;
                    done()
                }
                GitAction::Open { title, .. } => {
                    world.done.push(format!("open {title}"));
                    GitOutcome { url: Some(URL.to_owned()), ..done() }
                }
                _ => {
                    world.done.push("push".to_owned());
                    done()
                }
            }
        }
        .boxed_local()
    }
    fn session(&self, _session_id: &str) -> Option<SessionInfo> {
        self.0.borrow().session.clone()
    }
    fn busy(&self, _session_id: &str) -> bool {
        self.0.borrow().busy
    }
    fn spent(&self, _session_id: &str) -> f64 {
        self.0.borrow().spent
    }
    fn reviewer(&self, _session: &SessionInfo) -> Option<String> {
        Some("codex".to_owned())
    }
    fn reviews(&self) -> bool {
        true
    }
    fn pilots(&self) -> Option<Rc<dyn PullRequestPilots>> {
        Some(Rc::new(Pilot(self.0.clone())))
    }
    fn notify(&self, _session_id: &str, text: &str) {
        self.0.borrow_mut().told.push(text.to_owned());
    }
    fn stale(&self, _session_id: &str) {}
    fn log(&self, message: &str) {
        panic!("{message}");
    }
}

struct Lab {
    _folder: Scratch,
    file: PathBuf,
    world: Shared,
    autopilot: Rc<Autopilot>,
}

impl Lab {
    /// A repository with one file of the session's and one that is not; `change` says what else.
    fn new(change: impl FnOnce(&mut GitRepo)) -> Self {
        let mut repo = GitRepo {
            root: ROOT.to_owned(),
            name: "work".to_owned(),
            branch: Some("main".to_owned()),
            base: Some("main".to_owned()),
            on_base: true,
            behind: Num(0.0),
            unpushed: Num(0.0),
            published: false,
            remote: Some(GitRemote { host: "github.com".to_owned(), repo: "acme/web".to_owned(), path: None, forge: None }),
            operation: None,
            files: vec![file("a.ts", true), file("b.ts", false)],
            more: Num(0.0),
            commits: Vec::new(),
            reviewed: None,
            flight: None,
            options: None,
        };
        change(&mut repo);
        let folder = scratch();
        let path = folder.path.join("autopilots.json");
        let session = crate::git::panel::tests::session(S, &folder.path);
        let world = Rc::new(RefCell::new(World { repo: Some(repo), session: Some(session), ..World::default() }));
        let autopilot = Rc::new(Autopilot::new(Rc::new(Fake(world.clone(), path.clone()))));
        Self { _folder: folder, file: path, world, autopilot }
    }

    fn on_a_branch() -> Self {
        Self::new(|repo| (repo.branch, repo.on_base) = (Some("export".to_owned()), false))
    }

    fn done(&self) -> Vec<String> {
        self.world.borrow().done.clone()
    }

    fn flight(&self) -> Option<GitFlight> {
        self.autopilot.of(S, ROOT)
    }

    async fn start(&self) {
        self.autopilot.fly(S, ROOT, true);
        self.settle().await;
    }

    /// Lets what `fly` started go to its end.
    async fn settle(&self) {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    async fn turn(&self, how: TurnEnd) {
        {
            let mut world = self.world.borrow_mut();
            (world.busy, world.reviewing) = (false, false);
        }
        self.autopilot.turn_ended(S, how).await;
    }
}

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

#[test]
fn a_branch_is_named_after_a_message() {
    assert_eq!(branch_from("APP-85 exporter les factures en CSV, à la fin\n\nbody"), "APP-85-exporter-les-factures-en-csv-a");
    assert_eq!(branch_from("✨"), "work");
    assert_eq!(branch_from("Export invoices"), "export-invoices");
}

#[tokio::test]
async fn from_files_on_the_base_to_an_open_pull_request_its_branch_its_review_the_fix_then_its_pilot() {
    local(async {
        let lab = Lab::new(|_| {});
        lab.start().await;
        assert_eq!(lab.done(), ["commit a.ts on export-invoices", "review by codex"]);
        assert_eq!(lab.flight().unwrap().step, Some(FlightStep::Review));
        lab.world.borrow_mut().points = vec![ReviewPoint { id: "p1".to_owned(), path: "a.ts".to_owned(), line: Some(Num(1.0)), text: "Rounded twice".to_owned(), root: None }];
        lab.turn(TurnEnd::Done).await;
        assert_eq!(lab.done().last().unwrap(), "fixPoints");
        {
            let mut world = lab.world.borrow_mut();
            world.points.clear();
            let repo = world.repo.as_mut().unwrap();
            (repo.reviewed, repo.files) = (Some(ReviewEnd::Fixed), vec![file("a.ts", true)]);
        }
        lab.turn(TurnEnd::Done).await;
        assert_eq!(lab.done()[3..], ["commit a.ts".to_owned(), "open Export invoices".to_owned()]);
        assert_eq!(lab.world.borrow().landed.iter().map(|options| options.merge).collect::<Vec<_>>(), [false]);
        assert!(lab.flight().is_none());
    })
    .await;
}

#[tokio::test]
async fn nothing_leaves_while_the_session_works_nor_after_a_turn_the_user_cut_short() {
    local(async {
        let lab = Lab::new(|_| {});
        lab.world.borrow_mut().busy = true;
        lab.start().await;
        assert!(lab.done().is_empty());
        lab.turn(TurnEnd::Interrupted).await;
        lab.autopilot.poll().await;
        assert!(lab.done().is_empty());
        lab.turn(TurnEnd::Done).await;
        assert_eq!(lab.done()[0], "commit a.ts on export-invoices");
    })
    .await;
}

#[tokio::test]
async fn nothing_leaves_when_the_user_takes_the_session_back_while_a_message_is_written() {
    local(async {
        let lab = Lab::new(|_| {});
        lab.world.borrow_mut().busy_on_suggest = true;
        lab.start().await;
        assert!(lab.done().is_empty());
    })
    .await;
}

#[tokio::test]
async fn a_commit_the_repository_refuses_is_repaired_three_times_then_it_stops_and_says_so() {
    local(async {
        let lab = Lab::on_a_branch();
        lab.world.borrow_mut().refuse = Some("lint: unused variable".to_owned());
        lab.start().await;
        for _ in 0..3 {
            lab.turn(TurnEnd::Done).await;
        }
        assert_eq!(lab.done(), ["refused", "repair", "refused", "repair", "refused", "repair", "refused"]);
        assert_eq!(lab.flight().unwrap().stopped, Some(PilotStop::Attempts));
        assert_eq!(lab.world.borrow().told, [(words().told_flight)("work", words().stops.attempts)]);
    })
    .await;
}

#[tokio::test]
async fn the_money_spent_on_what_it_asked_stops_it() {
    local(async {
        let lab = Lab::on_a_branch();
        lab.world.borrow_mut().refuse = Some("lint".to_owned());
        lab.start().await;
        lab.world.borrow_mut().spent = 2.5;
        lab.turn(TurnEnd::Done).await;
        let flight = lab.flight().unwrap();
        assert_eq!((flight.stopped, flight.cost_usd.0), (Some(PilotStop::Budget), 2.5));
    })
    .await;
}

#[tokio::test]
async fn a_push_refused_stops_it_another_s_commits_are_never_written_over() {
    local(async {
        let lab = Lab::on_a_branch();
        lab.world.borrow_mut().push = Some("someone pushed".to_owned());
        lab.start().await;
        let flight = lab.flight().unwrap();
        assert_eq!((flight.stopped, flight.problem.as_deref()), (Some(PilotStop::Failed), Some("someone pushed")));
    })
    .await;
}

#[tokio::test]
async fn without_the_review_it_opens_the_pull_request_at_once_and_without_work_it_waits() {
    local(async {
        let quick = Lab::on_a_branch();
        quick.autopilot.choose(S, ROOT, PilotOption::Review, false);
        quick.start().await;
        assert_eq!(quick.done(), ["commit a.ts", "open Export invoices"]);
        let idle = Lab::new(|repo| repo.files = vec![file("b.ts", false)]);
        idle.start().await;
        assert!(idle.done().is_empty());
        assert_eq!(idle.flight().unwrap().stopped, None);
        idle.autopilot.fly(S, ROOT, false);
        assert!(idle.flight().is_none());
    })
    .await;
}

fn linked() -> PullRequestLink {
    serde_json::from_value(serde_json::json!({ "forge": "github", "host": "github.com", "repo": "acme/web", "number": 7, "url": URL, "title": "", "state": "open", "head": "export", "checks": "none", "review": "none", "watched": false, "checkedAt": 0 })).unwrap()
}

#[tokio::test]
async fn on_a_pull_request_its_pilot_drives_what_the_session_writes_next_is_sent_too_never_by_hand() {
    local(async {
        let lab = Lab::on_a_branch();
        lab.world.borrow_mut().session.as_mut().unwrap().pull_requests = Some(vec![linked()]);
        lab.turn(TurnEnd::Done).await;
        assert!(lab.done().is_empty());
        lab.world.borrow_mut().auto = true;
        lab.turn(TurnEnd::Done).await;
        assert_eq!(lab.done(), ["commit a.ts"]);
    })
    .await;
}

#[tokio::test]
async fn it_is_found_again_after_a_restart_and_waits_when_the_restart_cut_a_turn_it_had_asked_for() {
    local(async {
        let lab = Lab::new(|_| {});
        lab.world.borrow_mut().busy = true;
        lab.start().await;
        let again = Autopilot::new(Rc::new(Fake(lab.world.clone(), lab.file.clone())));
        again.load(&[S.to_owned()].into());
        assert!(again.of(S, ROOT).unwrap().options.review);
        assert!(Autopilot::new(Rc::new(Fake(lab.world.clone(), lab.file.clone()))).of(S, ROOT).is_none());

        // it asked for a review, and the server stopped before the turn ended
        let lab = Lab::new(|_| {});
        lab.start().await;
        assert_eq!(lab.done().len(), 2);
        {
            let mut world = lab.world.borrow_mut();
            (world.busy, world.reviewing) = (false, false);
        }
        let again = Rc::new(Autopilot::new(Rc::new(Fake(lab.world.clone(), lab.file.clone()))));
        again.load(&[S.to_owned()].into());
        again.poll().await;
        assert_eq!(lab.done().len(), 2);
        again.turn_ended(S, TurnEnd::Done).await;
        assert_eq!(lab.done().len(), 3);
        // a session that is gone leaves nothing
        let none = Autopilot::new(Rc::new(Fake(lab.world.clone(), lab.file.clone())));
        none.load(&std::collections::HashSet::new());
        assert!(none.of(S, ROOT).is_none());
    })
    .await;
}
