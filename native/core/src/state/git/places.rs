//! What the panel can show and what goes in a commit (`src/state/git.ts`), worked out from what the server said.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::{Git, PrEntry};
use crate::protocol::{
    CheckState, ChecksState, DiffSide, GitFile, GitFileStatus, GitRepo, PointVerdict, PrDetail, PrPilot, PrThread, PullRequestLink, PullRequestState, ReviewState,
};
use crate::rules::git::{PrStage, board_of, checks_state, stage_of};
use crate::rules::js;

/// A repository with its branch's pull request, or a pull request whose branch is not here.
#[derive(Debug, Clone, PartialEq)]
pub struct Place<'a> {
    /// the repository's root, else the pull request's address
    pub key: &'a str,
    pub name: String,
    pub repo: Option<&'a GitRepo>,
    pub link: Option<&'a PullRequestLink>,
}

impl Place<'_> {
    /// Named after its remote, else after its folder.
    pub fn repo_name(&self) -> &str {
        let remote = self.repo.and_then(|repo| repo.remote.as_ref()).map(|remote| &remote.repo).or(self.link.map(|link| &link.repo));
        remote.and_then(|repo| repo.rsplit('/').next()).unwrap_or(&self.name)
    }
}

fn is_over(link: &PullRequestLink) -> bool {
    matches!(link.state, PullRequestState::Merged | PullRequestState::Closed)
}

fn same_place(repo: &GitRepo, link: &PullRequestLink) -> bool {
    let remote = |remote: &crate::protocol::GitRemote| link.host == remote.host && link.repo.to_lowercase() == remote.repo.to_lowercase();
    repo.remote.as_ref().is_some_and(remote) && link.head.is_some() && link.head == repo.branch
}

/// Each repository with its branch's latest pull request, then the pull requests whose branch is not here.
pub fn places_of<'a>(repos: &'a [GitRepo], links: &'a [PullRequestLink]) -> Vec<Place<'a>> {
    let mut places: Vec<Place> =
        repos.iter().map(|repo| Place { key: &repo.root, name: repo.name.clone(), repo: Some(repo), link: links.iter().rfind(|link| same_place(repo, link)) }).collect();
    let elsewhere = links.iter().filter(|link| !is_over(link) && !places.iter().any(|place| place.link.is_some_and(|taken| taken.url == link.url)));
    let elsewhere: Vec<Place> = elsewhere.map(|link| Place { key: &link.url, name: format!("#{}", link.number), repo: None, link: Some(link) }).collect();
    places.extend(elsewhere);
    places
}

/// What a colour says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Bad,
    Warn,
    Good,
    Work,
    Done,
    Idle,
}

/// The colour a pull request shows in, from its detail once read, from its link before.
pub fn tone_of(link: &PullRequestLink, entry: Option<&PrEntry>) -> Tone {
    if let Some((entry, detail)) = entry.and_then(|entry| Some((entry, entry.detail.as_ref()?))) {
        if !detail.mine && detail.state == PullRequestState::Open {
            return Tone::Warn;
        }
        return match stage_of(detail, &entry.pilot) {
            PrStage::Merged => Tone::Done,
            PrStage::Closed | PrStage::Draft | PrStage::Waiting => Tone::Idle,
            PrStage::Pushing | PrStage::Fixing | PrStage::Checking => Tone::Work,
            PrStage::Ready | PrStage::Decide | PrStage::Comments => Tone::Warn,
            PrStage::Broken => Tone::Bad,
            PrStage::Mergeable => Tone::Good,
        };
    }
    match (&link.state, &link.checks, &link.review) {
        (PullRequestState::Merged, ..) => Tone::Done,
        (PullRequestState::Closed | PullRequestState::Draft, ..) => Tone::Idle,
        (_, ChecksState::Failure, _) => Tone::Bad,
        (_, _, ReviewState::ChangesRequested) => Tone::Warn,
        (_, ChecksState::Pending, _) => Tone::Work,
        (_, ChecksState::Success, ReviewState::Approved) => Tone::Good,
        _ => Tone::Idle,
    }
}

/// What tells a file of a repository from the others of a session; `root` is empty for a pull request read from GitHub.
pub fn path_key(root: &str, path: &str) -> String {
    if root.is_empty() { path.to_owned() } else { format!("{root}/{path}") }
}

/// Whether a file goes in the commit: the session's own unless unticked, another's only once ticked.
pub fn is_ticked(ticks: &BTreeMap<String, bool>, root: &str, file: &GitFile) -> bool {
    ticks.get(&path_key(root, &file.path)).copied().unwrap_or(file.mine && file.status != GitFileStatus::Conflict)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Batch<'a> {
    pub repo: &'a GitRepo,
    pub files: Vec<String>,
}

/// What the commit button takes, repository by repository.
pub fn batches_of<'a>(repos: &'a [GitRepo], ticks: &BTreeMap<String, bool>) -> Vec<Batch<'a>> {
    let batch = |repo: &'a GitRepo| Batch { repo, files: repo.files.iter().filter(|file| is_ticked(ticks, &repo.root, file)).map(|file| file.path.clone()).collect() };
    let settled = |repo: &GitRepo| repo.operation.is_some() && !repo.files.iter().any(|file| file.status == GitFileStatus::Conflict);
    repos.iter().map(batch).filter(|batch| !batch.files.is_empty() || settled(batch.repo)).collect()
}

/// The lines added and removed.
pub fn counts_of<'a>(files: impl IntoIterator<Item = &'a GitFile>) -> (u64, u64) {
    files.into_iter().fold((0, 0), |(added, removed), file| (added + file.added, removed + file.removed))
}

/// The first sentence of a comment, without its Markdown, for a title.
pub fn first_words(body: &str, max: usize) -> String {
    static RULES: LazyLock<[Regex; 10]> = LazyLock::new(|| {
        [
            r"```[\s\S]*?(?:```|$)",
            r"\*\*([^*\n]{8,140})\*\*",
            r"<!--[\s\S]*?-->",
            r"<[^>]+>",
            r"^[\s>#*-]+",
            r"[*_`]",
            r"!?\[([^\]]*)\]\([^)]*\)",
            r"[\p{L}\p{N}]",
            r"^.{12,}?[.!?](?=\s|$)",
            r"\s+\S*$",
        ]
        .map(js::regex)
    });
    let [code, bold, comment, tag, lead, marks, link, letter, sentence, last_word] = &*RULES;
    let without = |rule: &Regex, text: &str| rule.replace_all(text, "").into_owned();
    let bold = bold.captures(without(code, body).as_str()).ok().flatten().map(|found| found[1].to_owned());
    let plain = without(code, &without(tag, &without(comment, &bold.unwrap_or_else(|| body.to_owned()))));
    let line = |line: &str| js::trim(&link.replace_all(&without(marks, &lead.replace(line, "")), "$1")).to_owned();
    let plain = plain.split('\n').map(line).find(|line| letter.is_match(line).unwrap_or_default()).unwrap_or_default();
    let first = sentence.find(&plain).ok().flatten().map_or(plain.as_str(), |found| found.as_str());
    if js::len(first) > max { format!("{}…", last_word.replace(&js::head(first, max), "")) } else { first.to_owned() }
}

pub fn threads_at<'a>(threads: &'a [PrThread], path: &str, side: &DiffSide, line: u64) -> Vec<&'a PrThread> {
    threads.iter().filter(|thread| thread.path == path && thread.side == *side && thread.line == Some(line)).collect()
}

/// The checks of a pull request taken together, and how many there are, those skipped left out.
#[derive(Debug, Clone, PartialEq)]
pub struct ChecksCount {
    pub state: ChecksState,
    pub total: usize,
    pub failed: usize,
    pub passed: usize,
}

pub fn checks_count(detail: &PrDetail) -> ChecksCount {
    let count = |state: CheckState| detail.checks.iter().filter(|check| check.state == state).count();
    let total = detail.checks.len() - count(CheckState::Skipped);
    ChecksCount { state: checks_state(&detail.checks), total, failed: count(CheckState::Failure), passed: count(CheckState::Success) }
}

/// Under what the user's words over an answer are kept: [`Git::draft`].
pub fn reply_key(url: &str, thread: &str) -> String {
    format!("reply {url} {thread}")
}

/// The answers ready to leave with a fix: the session's, those of the comments it leaves included, with what the user
/// wrote over them.
pub fn replies_of<'a>(detail: &'a PrDetail, pilot: &PrPilot, git: &Git) -> Vec<(&'a PrThread, String)> {
    let done = board_of(detail, pilot).done;
    let waits = detail.threads.iter().filter(|thread| !thread.resolved && !done.iter().any(|point| point.id == thread.id));
    waits
        .filter_map(|thread| {
            let left = || pilot.verdicts.get(&thread.id).filter(|verdict| verdict.verdict == PointVerdict::Leave).and_then(|verdict| verdict.reply.as_deref());
            let ready = pilot.fix.as_ref().and_then(|fix| fix.replies.get(&thread.id)).map(String::as_str).or_else(left);
            Some((thread, git.drafted(&reply_key(&detail.url, &thread.id)).or(ready)?.to_owned()))
        })
        .collect()
}
