//! Where a session's branch starts: its base as the remote has it, a pull request, or a worktree already there.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures_util::future::join;
use shared::types::GitRemote;

use super::exec::{exec, git as git_command};
use super::{
    BranchNote, FOLDER_TIMEOUT, GitError, MAX_OUTPUT, NOTE, WorktreeEntry, add_branch, branch_exists, folder_for, git, git_within, holder_of, in_use, is_alive, is_ancestor, lines,
    local, real, run, set_branch_note, shown, worktree_list, worktree_turn,
};
use crate::base::text;
use crate::git::changes::forges::parse_remote;
use crate::git::repo::{project_of, remotes_of};
use crate::i18n::st;

/// A session waits for this: past it, the base is taken as last fetched.
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
/// Sessions started together ask the remote once.
const FETCH_KEPT: Duration = Duration::from_secs(30);
const MOST_BRANCHES: usize = 300;

/// Which of the two copies of a base holds the other.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Lead {
    Local,
    Remote,
    Apart,
}

/// A base's own branch here, and the remote's copy of it as last fetched.
#[derive(Debug, Clone, PartialEq)]
pub struct BaseRefs {
    here: String,
    there: String,
    is_here: bool,
    is_there: bool,
    lead: Lead,
}

impl BaseRefs {
    pub async fn of(cwd: &Path, base: &str) -> Self {
        let remote = remotes_of(&shown(cwd), "").await.base;
        let (here, there) = (local(base), format!("refs/remotes/{remote}/{base}"));
        let (is_here, is_there) = join(ref_exists(cwd, &here), ref_exists(cwd, &there)).await;
        let lead = match (is_here, is_there) {
            (true, true) if is_ancestor(cwd, &there, &here).await => Lead::Local,
            (true, true) if is_ancestor(cwd, &here, &there).await => Lead::Remote,
            (true, true) => Lead::Apart,
            (false, true) => Lead::Remote,
            _ => Lead::Local,
        };
        Self { here, there, is_here, is_there, lead }
    }

    pub fn exists(&self) -> bool {
        self.is_here || self.is_there
    }

    pub fn are_apart(&self) -> bool {
        self.lead == Lead::Apart
    }

    pub fn local(&self) -> Option<&str> {
        self.is_here.then_some(self.here.as_str())
    }

    /// The most recent of the two, the user's own when they went separate ways.
    pub fn tip(&self) -> &str {
        if self.lead == Lead::Remote { &self.there } else { &self.here }
    }

    /// Both, so that what either holds is not taken for the session's work.
    pub fn all(&self) -> Vec<&str> {
        let mut all: Vec<&str> = [(self.is_here, &self.here), (self.is_there, &self.there)].into_iter().filter(|(is, _)| *is).map(|(_, name)| name.as_str()).collect();
        if all.is_empty() {
            all.push(&self.here);
        }
        all
    }

    /// `tip` and `all` as a command is given them: "origin/main".
    pub fn named(&self) -> (String, String) {
        let short = |name: &str| name.strip_prefix("refs/heads/").or_else(|| name.strip_prefix("refs/remotes/")).unwrap_or(name).to_owned();
        (short(self.tip()), self.all().into_iter().map(short).collect::<Vec<_>>().join(" "))
    }
}

async fn ref_exists(cwd: &Path, name: &str) -> bool {
    run(cwd, &["show-ref", "--verify", "--quiet", name], None).await.code == 0
}

/// The repository the bases come from, None when its remote is on no forge.
pub async fn base_project(main_root: &Path) -> Option<GitRemote> {
    let root = shown(main_root);
    project_of(&root, &remotes_of(&root, "").await).await
}

async fn fetch(main_root: &Path, remote: &str, reference: &str, limit: Duration) -> Result<(), GitError> {
    git_within(main_root, &["fetch", "--quiet", "--no-tags", "--end-of-options", remote, reference], limit).await.map(drop)
}

/// The remote's copy of a base as it is now; false when the remote did not give it.
pub async fn fetch_base(main_root: &Path, base: &str) -> bool {
    thread_local!(static FETCHED: RefCell<HashMap<(PathBuf, String), Instant>> = RefCell::default());
    let key = (real(main_root), base.to_owned());
    worktree_turn(main_root, async {
        if FETCHED.with_borrow(|fetched| fetched.get(&key).is_some_and(|at| at.elapsed() < FETCH_KEPT)) {
            return true;
        }
        let remote = remotes_of(&shown(main_root), "").await.base;
        let done = fetch(main_root, &remote, &format!("+{}:refs/remotes/{remote}/{base}", local(base)), FETCH_TIMEOUT).await.is_ok();
        if done {
            FETCHED.with_borrow_mut(|fetched| {
                fetched.retain(|_, at| at.elapsed() < FETCH_KEPT);
                fetched.insert(key.clone(), Instant::now());
            });
        }
        done
    })
    .await
}

/// The worktrees a session can take over: on a branch, and used by no program.
pub async fn usable_worktrees(main_root: &Path) -> Result<Vec<WorktreeEntry>, GitError> {
    let usable = |entry: &WorktreeEntry| entry.branch.is_some() && !in_use(entry, is_alive) && entry.path.is_dir();
    Ok(worktree_list(main_root).await?.into_iter().skip(1).filter(usable).collect())
}

/// The branches only the remote has, the latest first; `ask`: those pushed since the last fetch too.
pub async fn remote_branches(main_root: &Path, ask: bool) -> Vec<String> {
    let remote = remotes_of(&shown(main_root), "").await.base;
    let folder = format!("refs/remotes/{remote}/");
    let args = ["for-each-ref", "--sort=-committerdate", "--format=%(refname)", &folder, "refs/heads/"];
    let known = run(main_root, &args, None).await.stdout;
    let here: HashSet<&str> = lines(&known).filter_map(|name| name.strip_prefix("refs/heads/")).collect();
    let mut found: Vec<&str> = lines(&known).filter_map(|name| name.strip_prefix(&folder)).collect();
    let asked =
        if ask { exec(git_command(main_root, &["ls-remote", "--heads", "--end-of-options", &remote]), None, FETCH_TIMEOUT, MAX_OUTPUT).await.stdout } else { String::new() };
    let now: Vec<&str> = lines(&asked).filter_map(|line| line.split_once("refs/heads/")).map(|(_, name)| name).collect();
    if !now.is_empty() {
        found.retain(|name| now.contains(name));
    }
    let mut seen = HashSet::new();
    found.into_iter().chain(now).filter(|name| *name != "HEAD" && !here.contains(name) && seen.insert(*name)).take(MOST_BRANCHES).map(str::to_owned).collect()
}

/// A pull request to work on, as its forge describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct PullStart {
    pub number: u32,
    pub title: String,
    pub url: String,
    pub head: String,
    pub base: String,
    /// where the forge keeps its commits, fork or not: "refs/pull/12/head"
    pub reference: String,
    pub fork: Option<Fork>,
}

/// The repository a pull request comes from, when it is not the one it goes to; `repo` None once deleted.
#[derive(Debug, Clone, PartialEq)]
pub struct Fork {
    pub owner: String,
    pub repo: Option<String>,
}

/// The folder of a pull request's branch; `made`: just now.
#[derive(Debug, Clone, PartialEq)]
pub struct PullPlace {
    pub root: PathBuf,
    pub branch: String,
    pub made: bool,
}

/// A branch's name that is safe in a command an agent writes: whoever opened the pull request chose it.
fn is_plain(name: &str) -> bool {
    name.starts_with(char::is_alphanumeric) && name.chars().all(|letter| letter.is_alphanumeric() || "._/@+-".contains(letter)) && name != "HEAD"
}

/// The address of a fork, written as that of the project: same protocol, same account.
fn fork_address(project: &str, fork: &str) -> Option<String> {
    let project = text::trim(project);
    let found = parse_remote(project)?;
    let own = found.path.unwrap_or(found.repo);
    let at = project.rfind(&own)?;
    Some(format!("{}{fork}{}", &project[..at], &project[at + own.len()..]))
}

/// A folder on the branch of a pull request, set to push back to it: a branch already here is taken up, moved to the
/// pull request's last commit unless it holds commits of its own.
pub async fn open_pull(main_root: &Path, pull: &PullStart, note: BranchNote, folder: &str) -> Result<PullPlace, GitError> {
    worktree_turn(main_root, place_pull(main_root, pull, note, folder)).await
}

async fn place_pull(main_root: &Path, pull: &PullStart, note: BranchNote, folder: &str) -> Result<PullPlace, GitError> {
    let remote = remotes_of(&shown(main_root), "").await.base;
    let kept = format!("refs/snowkite/pull/{}", pull.number);
    fetch(main_root, &remote, &format!("+{}:{kept}", pull.reference), FOLDER_TIMEOUT).await?;
    let source = match &pull.fork {
        None => Some(remote.clone()),
        Some(fork) => {
            let project = git(main_root, &["remote", "get-url", &remote]).await?;
            fork.repo.as_ref().and_then(|repo| fork_address(&project, repo))
        }
    };
    let merges = local(&pull.head);
    if pull.fork.is_none() {
        // for git to say how far the branch is from it; gone once merged
        let _ = fetch(main_root, &remote, &format!("+{merges}:refs/remotes/{remote}/{}", pull.head), FETCH_TIMEOUT).await;
    }

    let mut names = Vec::new();
    if is_plain(&pull.head) {
        let is_the_projects = pull.fork.is_some() && (pull.head == pull.base || ref_exists(main_root, &format!("refs/remotes/{remote}/{}", pull.head)).await);
        if !is_the_projects {
            names.push(pull.head.clone());
        }
        if let Some(fork) = &pull.fork {
            names.push(format!("{}-{}", fork.owner, pull.head));
        }
    }
    let note = BranchNote { fork: pull.fork.is_some().then(|| "yes".to_owned()), ..note };
    let numbered = (1..).map(|count| if count == 1 { format!("pr-{}", pull.number) } else { format!("pr-{}-{count}", pull.number) });
    for branch in names.into_iter().filter(|name| is_plain(name)).chain(numbered) {
        if !branch_exists(main_root, &branch).await {
            let root = holder_of(main_root, folder);
            let place = super::free_folder(&root, &branch);
            let key = |field: &str| format!("branch.{branch}.{field}");
            let mut config = Vec::new();
            if let Some(source) = &source {
                config.extend([(key("remote"), source.clone()), (key("merge"), merges.clone())]);
                if pull.fork.is_some() {
                    config.push((key("pushRemote"), source.clone()));
                }
                if branch != pull.head {
                    config.push((key(&format!("{NOTE}-push")), pull.head.clone()));
                }
            }
            let note = BranchNote { base: Some(pull.base.clone()), made: Some("yes".to_owned()), ..note };
            add_branch(main_root, &root, &place, &branch, &kept, &note, &config).await?;
            return Ok(PullPlace { root: real(&place), branch, made: true });
        }
        let follows = async |field: &str| text::trim(&run(main_root, &["config", "--get", &format!("branch.{branch}.{field}")], None).await.stdout).to_owned();
        let is_its_own = (pull.fork.is_none() && branch == pull.head) || (follows("merge").await == merges && Some(follows("remote").await) == source);
        if !is_its_own {
            continue;
        }
        let list = worktree_list(main_root).await?;
        if let Some(at) = list.iter().position(|entry| entry.branch.as_ref() == Some(&branch)) {
            if at == 0 {
                return Err(GitError((st().worktree.pull_in_main)(&branch)));
            }
            mark_fork(main_root, &branch, &note).await?;
            return Ok(PullPlace { root: list[at].path.clone(), branch, made: false });
        }
        let reference = local(&branch);
        if is_ancestor(main_root, &reference, &kept).await {
            git(main_root, &["update-ref", &reference, &kept]).await?;
        }
        mark_fork(main_root, &branch, &note).await?;
        let root = folder_for(main_root, &branch, folder).await?;
        return Ok(PullPlace { root, branch, made: true });
    }
    unreachable!("the numbers never end")
}

async fn mark_fork(main_root: &Path, branch: &str, note: &BranchNote) -> Result<(), GitError> {
    set_branch_note(main_root, branch, &BranchNote { fork: note.fork.clone(), ..BranchNote::default() }).await
}

/// The branch a push goes to when it is not the one of the same name.
pub async fn push_target(root: &Path, branch: &str) -> Option<String> {
    let key = format!("branch.{branch}.{NOTE}-push");
    let args: [&OsStr; 3] = ["config".as_ref(), "--get".as_ref(), key.as_ref()];
    Some(text::trim(&run(root, &args, None).await.stdout).to_owned()).filter(|name| !name.is_empty())
}

#[cfg(test)]
#[path = "starts_tests.rs"]
mod tests;
