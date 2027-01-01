//! The panel over real repositories, with a made-up GitHub, sessions and model.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use shared::types::{GitAction, GitRange, GitStyle, ReviewEnd, SessionInfo};

use super::*;
use crate::base::now_ms;
use crate::claude::TurnEnd;
use crate::git::changes::run::CliResult;
use crate::git::changes::shell_runs::ShellRun;
use crate::git::worktrees::testing::{Scratch, read, scratch, sh, write};

#[derive(Default)]
struct World {
    sessions: Vec<SessionInfo>,
    written: HashMap<String, Vec<String>>,
    runs: HashMap<String, Vec<ShellRun>>,
    /// only these folders and what is in them may be read
    allowed: PathBuf,
    told: Vec<(String, String)>,
    refuses: bool,
    gh: Vec<Vec<String>>,
    /// what `gh pr list` answers
    listed: String,
    linked: Vec<String>,
    reaches: bool,
    answer: Option<String>,
    asked: Vec<(String, String)>,
    writers: Vec<String>,
    stale: Vec<String>,
}

struct Fake(Rc<RefCell<World>>);

impl PanelDeps for Fake {
    fn sessions(&self) -> Vec<SessionInfo> {
        self.0.borrow().sessions.clone()
    }
    fn written<'a>(&'a self, session_id: &'a str) -> LocalBoxFuture<'a, Vec<String>> {
        async move { self.0.borrow().written.get(session_id).cloned().unwrap_or_default() }.boxed_local()
    }
    fn shell_runs<'a>(&'a self, session_id: &'a str) -> LocalBoxFuture<'a, Vec<ShellRun>> {
        async move { self.0.borrow().runs.get(session_id).cloned().unwrap_or_default() }.boxed_local()
    }
    fn allows(&self, folder: &str) -> bool {
        Path::new(folder).starts_with(&self.0.borrow().allowed)
    }
    fn instruct(&self, _session_id: &str, prompt: &str, shown: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        if world.refuses {
            return Err("busy".to_owned());
        }
        world.told.push((prompt.to_owned(), shown.to_owned()));
        Ok(())
    }
    fn reaches(&self, _host: &str) -> bool {
        self.0.borrow().reaches
    }
    fn gh<'a>(&'a self, args: Vec<String>) -> LocalBoxFuture<'a, Result<CliResult, String>> {
        async move {
            let mut world = self.0.borrow_mut();
            let stdout = if args[1] == "create" { "Creating\nhttps://github.com/acme/web/pull/7\n".to_owned() } else { world.listed.clone() };
            world.gh.push(args);
            Ok(CliResult { code: 0, stdout, stderr: String::new(), missing: false })
        }
        .boxed_local()
    }
    fn link<'a>(&'a self, _session_id: &'a str, url: &'a str) -> LocalBoxFuture<'a, Result<(), String>> {
        async move {
            self.0.borrow_mut().linked.push(url.to_owned());
            Ok(())
        }
        .boxed_local()
    }
    fn write<'a>(&'a self, agent: &'a str, system: String, message: String) -> LocalBoxFuture<'a, Option<String>> {
        async move {
            let mut world = self.0.borrow_mut();
            world.asked.push((system, message));
            world.writers.push(agent.to_owned());
            world.answer.clone()
        }
        .boxed_local()
    }
    fn writing(&self) -> Writing {
        Writing { style: GitStyle::Conventional, rule: "no emoji".to_owned(), pull_rule: String::new() }
    }
    fn autopilot(&self) -> Option<Rc<autopilot::Autopilot>> {
        None
    }
    fn stale(&self, session_id: &str) {
        self.0.borrow_mut().stale.push(session_id.to_owned());
    }
    fn log(&self, _message: &str) {}
}

pub(crate) fn session(id: &str, cwd: &Path) -> SessionInfo {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": id, "cwd": cwd.to_string_lossy(), "model": "default", "permissionMode": "default", "createdAt": 0, "lastActivityAt": 0,
        "resumable": false, "state": "done", "stateSince": 0, "subagents": [], "permissions": [], "turns": 0, "command": "", "lastMessage": "", "lastSeq": 0, "activeModel": "",
    }))
    .unwrap()
}

/// A repository on main with a remote on this disk, and a session called "mine" in it.
struct Lab {
    _top: Scratch,
    root: String,
    repo: PathBuf,
    world: Rc<RefCell<World>>,
    panel: Rc<GitPanel>,
}

impl Lab {
    fn file(&self, name: &str) -> String {
        self.repo.join(name).to_string_lossy().into_owned()
    }
    /// The session wrote it, with an editing tool.
    fn wrote(&self, name: &str, text: &str) {
        write(&self.repo.join(name), text);
        let file = self.file(name);
        self.world.borrow_mut().written.entry("mine".to_owned()).or_default().push(file);
    }
    async fn act(&self, action: GitAction) -> GitOutcome {
        self.panel.act("mine", action).await
    }
}

fn lab() -> Lab {
    let top = scratch();
    let remote = top.path.join("remote.git");
    let repo = top.path.join("work").join("web");
    fs::create_dir_all(&remote).unwrap();
    fs::create_dir_all(&repo).unwrap();
    sh(&remote, &["init", "-q", "--bare", "--initial-branch=main"]);
    sh(&repo, &["init", "-q", "--initial-branch=main"]);
    for pair in [["user.name", "T"], ["user.email", "t@localhost"], ["core.autocrlf", "false"]] {
        sh(&repo, &["config", pair[0], pair[1]]);
    }
    sh(&repo, &["remote", "add", "origin", &remote.to_string_lossy()]);
    for file in ["a.txt", "b.txt"] {
        write(&repo.join(file), "one\n");
    }
    sh(&repo, &["add", "-A"]);
    sh(&repo, &["commit", "-qm", "first"]);
    sh(&repo, &["push", "-q", "-u", "origin", "main"]);
    let world = Rc::new(RefCell::new(World { allowed: top.path.join("work"), ..World::default() }));
    world.borrow_mut().sessions.push(session("mine", &repo));
    let panel = Rc::new(GitPanel::new(Rc::new(Fake(world.clone()))));
    Lab { root: repo.to_string_lossy().into_owned(), repo, world, panel, _top: top }
}

/// The address of origin reads as one of GitHub, its pushes still go to the disk.
fn on_github(lab: &Lab) {
    let disk = sh(&lab.repo, &["remote", "get-url", "origin"]);
    sh(&lab.repo, &["remote", "set-url", "--push", "origin", disk.trim()]);
    sh(&lab.repo, &["remote", "set-url", "origin", "git@github.com:acme/web.git"]);
}

#[tokio::test]
async fn it_counts_what_a_session_changed_from_its_shell_never_what_another_one_wrote_itself() {
    let lab = lab();
    let from = now_ms();
    for file in ["a.txt", "b.txt"] {
        write(&lab.repo.join(file), "two\n");
    }
    {
        let mut world = lab.world.borrow_mut();
        world.sessions[0].cwd = lab._top.path.join("work").to_string_lossy().into_owned();
        let theirs = session("theirs", &lab._top.path.join("work"));
        world.sessions.push(theirs);
        world.written.insert("theirs".to_owned(), vec![lab.file("b.txt")]);
        world.runs.insert("mine".to_owned(), vec![crate::git::panel::shell_writes::tests::run(&lab.repo, from, now_ms())]);
    }
    let state = lab.panel.state("mine").await;
    let listed: Vec<Vec<_>> = state.repos.iter().map(|repo| repo.files.iter().map(|file| (file.path.as_str(), file.mine, file.by.as_deref())).collect()).collect();
    assert_eq!(listed, [vec![("a.txt", true, None), ("b.txt", false, Some("theirs"))]]);
}

#[tokio::test]
async fn a_folder_that_is_not_one_of_the_session_s_is_never_read_nor_written() {
    let lab = lab();
    let other = self::lab();
    write(&other.repo.join("a.txt"), "theirs\n");
    let root = other.root.clone();
    let commit = GitAction::Commit { root: root.clone(), message: "x".to_owned(), files: vec!["a.txt".to_owned()], push: false, branch: None };
    for action in
        [commit, GitAction::Push { root: root.clone() }, GitAction::Discard { root: root.clone(), path: "a.txt".to_owned() }, GitAction::Fly { root: root.clone(), on: true }]
    {
        let outcome = lab.act(action).await;
        assert_eq!((outcome.ok, outcome.why.as_deref()), (false, Some(words().not_in_session)));
    }
    assert!(lab.panel.files("mine", &root, &GitRange::Branch).await.is_empty());
    assert_eq!(read(&other.repo.join("a.txt")), "theirs\n");
    // a session that is gone asks nothing
    assert!(lab.panel.state("nobody").await.repos.is_empty());
    assert!(!lab.panel.act("nobody", GitAction::Push { root: lab.root.clone() }).await.ok);
}

#[tokio::test]
async fn a_click_commits_and_pushes_puts_a_file_back_and_gives_it_back() {
    let lab = lab();
    lab.wrote("a.txt", "two\n");
    let discard = lab.act(GitAction::Discard { root: lab.root.clone(), path: "a.txt".to_owned() }).await;
    assert_eq!(read(&lab.repo.join("a.txt")), "one\n");
    assert!(lab.act(GitAction::Restore { root: lab.root.clone(), undo: discard.undo.unwrap() }).await.ok);
    assert_eq!(read(&lab.repo.join("a.txt")), "two\n");
    let commit = GitAction::Commit { root: lab.root.clone(), message: "two".to_owned(), files: vec!["a.txt".to_owned()], push: true, branch: Some("two".to_owned()) };
    assert_eq!(lab.act(commit).await, crate::git::repo::done());
    let state = lab.panel.state("mine").await;
    let repo = &state.repos[0];
    assert_eq!((repo.branch.as_deref(), repo.published, repo.unpushed.0, repo.commits.len()), (Some("two"), true, 0.0, 1));
    assert_eq!(lab.panel.files("mine", &lab.root, &GitRange::Branch).await.len(), 1);
}

#[tokio::test]
async fn a_review_is_asked_its_points_kept_then_fixed_and_the_end_of_the_turn_says_so() {
    let lab = lab();
    lab.wrote("a.txt", "two\n");
    sh(&lab.repo, &["switch", "-qc", "two"]);
    lab.world.borrow_mut().refuses = true;
    assert_eq!(lab.act(GitAction::Review { by: None }).await.why.as_deref(), Some("busy"));
    assert!(!lab.panel.state("mine").await.reviewing);
    lab.world.borrow_mut().refuses = false;
    assert!(lab.act(GitAction::Review { by: Some("codex".to_owned()) }).await.ok);
    assert_eq!(lab.world.borrow().told[0].1, (words().review_own_shown)("codex"));
    assert!(lab.world.borrow().told[0].0.contains(&(words().changes_of)(&lab.root, Some("main"))));
    assert!(lab.panel.state("mine").await.reviewing);
    let raw = serde_json::json!([{ "path": lab.file("a.txt"), "line": 1, "text": " Rounded twice " }, { "text": "" }, { "path": "./a.txt", "line": 1.5, "text": "Again" }, "x"]);
    assert_eq!(lab.panel.report("mine", &raw).await, 2);
    let state = lab.panel.state("mine").await;
    assert!(!state.reviewing);
    assert_eq!(
        state.points.iter().map(|point| (point.id.as_str(), point.path.as_str(), point.line.map(|line| line.0), point.text.as_str())).collect::<Vec<_>>(),
        [("p1", "a.txt", Some(1.0), "Rounded twice"), ("p3", "a.txt", None, "Again")]
    );
    assert_eq!(state.points[0].root.as_deref(), Some(lab.root.as_str()));
    assert!(lab.act(GitAction::Seen { point: "p3".to_owned() }).await.ok);
    assert!(lab.act(GitAction::FixPoints { root: lab.root.clone() }).await.ok);
    assert!(lab.world.borrow().told[1].0.contains("a.txt:1: Rounded twice"));
    assert!(lab.panel.state("mine").await.fixing);
    lab.panel.turn_ended("mine", TurnEnd::Done).await;
    let state = lab.panel.state("mine").await;
    assert_eq!((state.fixing, state.points.len(), &state.repos[0].reviewed), (false, 0, &Some(ReviewEnd::Fixed)));
    assert_eq!(lab.act(GitAction::FixPoints { root: lab.root.clone() }).await.why.as_deref(), Some(words().nothing_to_fix));
    lab.panel.forget("mine");
    assert_eq!(lab.panel.state("mine").await.repos[0].reviewed, None);
}

#[tokio::test]
async fn a_turn_cut_short_keeps_the_points_and_nothing_found_is_a_clean_review() {
    let lab = lab();
    lab.wrote("a.txt", "two\n");
    assert_eq!(lab.panel.report("mine", &serde_json::json!([{ "path": "a.txt", "text": "Look" }])).await, 1);
    assert!(lab.act(GitAction::FixPoints { root: lab.root.clone() }).await.ok);
    lab.panel.turn_ended("mine", TurnEnd::Interrupted).await;
    let state = lab.panel.state("mine").await;
    assert_eq!((state.fixing, state.points.len()), (false, 1));
    assert_eq!(lab.panel.report("mine", &serde_json::json!([])).await, 0);
    assert_eq!(lab.panel.state("mine").await.repos[0].reviewed, Some(ReviewEnd::Clean));
}

#[tokio::test]
async fn conflicts_and_refused_commits_are_handed_to_the_session() {
    let lab = lab();
    lab.wrote("a.txt", "two\n");
    assert!(lab.act(GitAction::Settle { root: lab.root.clone(), files: vec!["a.txt".to_owned()], own: false }).await.ok);
    assert!(lab.act(GitAction::Repair { root: lab.root.clone(), output: "lint: no".to_owned() }).await.ok);
    let told = lab.world.borrow().told.clone();
    assert_eq!(told[0].0, (words().conflict)(&lab.root, "main", "origin/main", &["a.txt".to_owned()]));
    assert_eq!(told[1], ((words().refused)(&lab.root, "lint: no"), words().refused_shown.to_owned()));
}

#[tokio::test]
async fn a_message_is_suggested_without_quotes_nor_fences_and_told_the_user_s_rules() {
    let lab = lab();
    lab.wrote("a.txt", "two\n");
    let suggest = || GitAction::Suggest { root: lab.root.clone(), files: vec!["a.txt".to_owned()], r#for: SuggestFor::Commit };
    assert_eq!(lab.act(suggest()).await.why.as_deref(), Some(words().failed));
    lab.world.borrow_mut().answer = Some("```text\n\"# Say two\" \nrest\n```".to_owned());
    assert_eq!(lab.act(suggest()).await.text.as_deref(), Some("Say two"));
    let (system, message) = lab.world.borrow().asked[1].clone();
    assert!(system.contains("Conventional Commits") && system.ends_with("The user's own rule, which wins over the rest: no emoji"), "{system}");
    assert!(message.contains("<diff>\nmodified a.txt\n@@"), "{message}");
    lab.world.borrow_mut().answer = Some("Title\n\n- what changes".to_owned());
    let pull = lab.act(GitAction::Suggest { root: lab.root.clone(), files: Vec::new(), r#for: SuggestFor::PullRequest }).await;
    assert_eq!((pull.title.as_deref(), pull.text.as_deref()), (Some("Title"), Some("- what changes")));
    assert!(lab.world.borrow().writers.iter().all(|agent| agent == "claude"), "the session is on Claude");
}

#[tokio::test]
async fn a_pull_request_follows_the_repository_s_template() {
    let lab = lab();
    lab.wrote("a.txt", "two\n");
    let suggest = || GitAction::Suggest { root: lab.root.clone(), files: Vec::new(), r#for: SuggestFor::PullRequest };
    std::fs::create_dir_all(Path::new(&lab.root).join(".github")).unwrap();
    std::fs::write(Path::new(&lab.root).join(".github/PULL_REQUEST_TEMPLATE.md"), "## What changes\n- [ ] tested\n").unwrap();
    lab.world.borrow_mut().answer = Some("Title\n\nbody".to_owned());
    lab.act(suggest()).await;
    let (system, message) = lab.world.borrow().asked[0].clone();
    assert!(system.contains("keep its headings and its checkboxes"), "{system}");
    assert!(message.contains("<template>\n## What changes\n- [ ] tested\n</template>\n<diff>"), "{message}");
}

#[tokio::test]
async fn a_pull_request_is_opened_from_a_branch_of_its_own_once_pushed_and_one_that_is_there_is_linked() {
    let lab = lab();
    lab.wrote("a.txt", "two\n");
    let open = || GitAction::Open { root: lab.root.clone(), title: "Two".to_owned(), body: "Why".to_owned(), draft: true };
    on_github(&lab);
    assert_eq!(lab.act(open()).await.why.as_deref(), Some(words().no_remote));
    lab.world.borrow_mut().reaches = true;
    assert_eq!(lab.act(open()).await.why, Some((words().on_base)("main")));
    assert!(
        lab.act(GitAction::Commit { root: lab.root.clone(), message: "two".to_owned(), files: vec!["a.txt".to_owned()], push: false, branch: Some("two".to_owned()) }).await.ok
    );
    lab.world.borrow_mut().listed = "[]".to_owned();
    let opened = lab.act(open()).await;
    assert_eq!((opened.ok, opened.url.as_deref()), (true, Some("https://github.com/acme/web/pull/7")));
    let made = lab.world.borrow().gh.last().unwrap().clone();
    assert_eq!(made, ["pr", "create", "-R", "acme/web", "--base", "main", "--head", "two", "--title", "Two", "--body", "Why", "--draft"]);
    assert_eq!(lab.world.borrow().linked, ["https://github.com/acme/web/pull/7"]);
    lab.world.borrow_mut().listed = r#"[{"url":"https://github.com/acme/web/pull/4"}]"#.to_owned();
    assert_eq!(lab.act(open()).await.url.as_deref(), Some("https://github.com/acme/web/pull/4"));
}

#[tokio::test]
async fn a_pull_request_of_the_branch_is_found_and_linked_on_its_own() {
    tokio::task::LocalSet::new().run_until(found_and_linked()).await;
}

async fn found_and_linked() {
    let lab = lab();
    on_github(&lab);
    lab.wrote("a.txt", "two\n");
    assert!(lab.act(GitAction::Commit { root: lab.root.clone(), message: "two".to_owned(), files: vec!["a.txt".to_owned()], push: true, branch: Some("two".to_owned()) }).await.ok);
    {
        let mut world = lab.world.borrow_mut();
        world.reaches = true;
        world.listed = r#"[{"url":"https://github.com/acme/web/pull/4"}]"#.to_owned();
    }
    lab.panel.state("mine").await;
    lab.panel.state("mine").await;
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        if !lab.world.borrow().linked.is_empty() {
            break;
        }
    }
    assert_eq!(lab.world.borrow().linked, ["https://github.com/acme/web/pull/4"]);
    assert_eq!(lab.world.borrow().gh.len(), 1);
}

#[tokio::test]
async fn the_end_of_a_turn_is_told_for_a_session_whose_panel_was_asked_for_only() {
    let lab = lab();
    lab.panel.turn_ended("mine", TurnEnd::Done).await;
    assert!(lab.world.borrow().stale.is_empty());
    lab.panel.state("mine").await;
    lab.panel.turn_ended("mine", TurnEnd::Done).await;
    assert_eq!(lab.world.borrow().stale, ["mine"]);
    lab.panel.forget("mine");
    lab.panel.turn_ended("mine", TurnEnd::Done).await;
    assert_eq!(lab.world.borrow().stale, ["mine"]);
}

/// The project's own repository, read only for the user, beside `origin`.
fn project_beside(lab: &Lab, remote: &str, repo: &str) -> PathBuf {
    let project = lab._top.path.join(format!("{remote}.git"));
    fs::create_dir_all(&project).unwrap();
    sh(&project, &["init", "-q", "--bare", "--initial-branch=main"]);
    sh(&lab.repo, &["remote", "add", remote, &project.to_string_lossy()]);
    sh(&lab.repo, &["push", "-q", remote, "main"]);
    sh(&lab.repo, &["remote", "set-url", "--push", remote, &project.to_string_lossy()]);
    sh(&lab.repo, &["remote", "set-url", remote, &format!("git@github.com:{repo}.git")]);
    project
}

async fn opened_from_a_fork(lab: &Lab) -> GitOutcome {
    lab.wrote("a.txt", "two\n");
    lab.world.borrow_mut().reaches = true;
    lab.world.borrow_mut().listed = r#"[{"url":"https://github.com/acme/web/pull/3","headRepositoryOwner":{"login":"someone"}}]"#.to_owned();
    let commit = GitAction::Commit { root: lab.root.clone(), message: "two".to_owned(), files: vec!["a.txt".to_owned()], push: false, branch: Some("two".to_owned()) };
    assert!(lab.act(commit).await.ok);
    lab.act(GitAction::Open { root: lab.root.clone(), title: "Two".to_owned(), body: "Why".to_owned(), draft: false }).await
}

#[tokio::test]
async fn a_clone_of_a_fork_opens_its_pull_request_in_the_project() {
    let lab = lab();
    let disk = sh(&lab.repo, &["remote", "get-url", "origin"]);
    let project = project_beside(&lab, "upstream", "acme/web");
    sh(&lab.repo, &["remote", "set-url", "--push", "origin", disk.trim()]);
    sh(&lab.repo, &["remote", "set-url", "origin", "git@github.com:lea/web.git"]);
    let opened = opened_from_a_fork(&lab).await;
    assert_eq!((opened.ok, opened.url.as_deref()), (true, Some("https://github.com/acme/web/pull/7")));
    let made = lab.world.borrow().gh.last().unwrap().clone();
    assert_eq!(made[..8], ["pr", "create", "-R", "acme/web", "--base", "main", "--head", "lea:two"]);
    assert!(sh(Path::new(disk.trim()), &["branch"]).contains("two"));
    assert!(!sh(&project, &["branch"]).contains("two"));
    lab.world.borrow_mut().reaches = false;
    let repo = lab.panel.state("mine").await.repos.remove(0);
    assert_eq!((repo.published, repo.unpushed.0, repo.remote.unwrap().repo), (true, 0.0, "acme/web".to_owned()));
}

#[tokio::test]
async fn a_branch_goes_to_the_remote_git_was_told_to_push_to() {
    let lab = lab();
    on_github(&lab);
    let fork = project_beside(&lab, "fork", "lea/web");
    sh(&lab.repo, &["config", "remote.pushDefault", "fork"]);
    let opened = opened_from_a_fork(&lab).await;
    assert_eq!(opened.url.as_deref(), Some("https://github.com/acme/web/pull/7"));
    let made = lab.world.borrow().gh.last().unwrap().clone();
    assert_eq!(made[..8], ["pr", "create", "-R", "acme/web", "--base", "main", "--head", "lea:two"]);
    assert!(sh(&fork, &["branch"]).contains("two"));
    lab.world.borrow_mut().reaches = false;
    assert!(lab.panel.state("mine").await.repos[0].published);
}

#[tokio::test]
async fn a_push_the_project_refuses_names_the_other_remote() {
    let lab = lab();
    on_github(&lab);
    let project = PathBuf::from(sh(&lab.repo, &["remote", "get-url", "--push", "origin"]).trim());
    project_beside(&lab, "fork", "lea/web");
    let hook = project.join("hooks").join("pre-receive");
    write(&hook, "#!/bin/sh\necho 'Permission to acme/web.git denied to lea.' >&2\nexit 1\n");
    #[cfg(unix)]
    fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let refused = opened_from_a_fork(&lab).await;
    assert!(!refused.ok);
    let why = refused.why.unwrap();
    assert!(why.contains("git config remote.pushDefault fork"), "{why}");
}

#[tokio::test]
async fn a_pull_request_names_the_ticket_of_its_session() {
    let lab = lab();
    on_github(&lab);
    lab.wrote("a.txt", "two\n");
    {
        let mut world = lab.world.borrow_mut();
        (world.reaches, world.listed) = (true, "[]".to_owned());
        world.answer = Some("Title\n\n- what changes".to_owned());
        let url = "https://github.com/acme/web/issues/157".to_owned();
        world.sessions.first_mut().unwrap().ticket = Some(shared::types::Ticket { key: "#157".to_owned(), title: "Two".to_owned(), url });
    }
    let suggest = GitAction::Suggest { root: lab.root.clone(), files: Vec::new(), r#for: SuggestFor::PullRequest };
    assert_eq!(lab.act(suggest).await.text.as_deref(), Some("- what changes\n\nCloses #157"));
    let commit = GitAction::Commit { root: lab.root.clone(), message: "two".to_owned(), files: vec!["a.txt".to_owned()], push: false, branch: Some("two".to_owned()) };
    assert!(lab.act(commit).await.ok);
    assert!(lab.act(GitAction::Open { root: lab.root.clone(), title: "Two".to_owned(), body: "Why".to_owned(), draft: false }).await.ok);
    let made = lab.world.borrow().gh.last().unwrap().clone();
    assert!(made.contains(&"Why\n\nCloses #157".to_owned()), "{made:?}");
}
