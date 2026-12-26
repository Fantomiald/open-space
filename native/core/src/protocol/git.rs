//! What the Git panel shows and does: the repositories a session works in, a pull request in detail and its pilot
//! (`shared/git.ts`). Its rules are in [`crate::rules::git`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{PullRequestState, is_false};

words!(GitFileStatus { Modified = "modified", Added = "added", Deleted = "deleted", Conflict = "conflict" });
words!(GitOperation { Merge = "merge", Rebase = "rebase", CherryPick = "cherry-pick", Revert = "revert" });
words!(ReviewEnd { Clean = "clean", Fixed = "fixed", Skipped = "skipped" });
words!(FlightStep { Commit = "commit", Repair = "repair", Review = "review", Fix = "fix", Open = "open" });
words!(PilotStop { Attempts = "attempts", Budget = "budget", Moved = "moved", Empty = "empty", Failed = "failed" });
words!(PilotOption { Review = "review", Checks = "checks", Comments = "comments", Conflicts = "conflicts", Merge = "merge" });
words!(PilotMode { Manual = "manual", Auto = "auto" });
words!(PilotBusy { Triage = "triage", Review = "review" });
words!(PointVerdict { Fix = "fix", Ask = "ask", Leave = "leave" });
words!(FixStatus { Working = "working", Ready = "ready", Pushing = "pushing" });
words!(CheckState { Success = "success", Failure = "failure", Pending = "pending", Skipped = "skipped" });
words!(DiffSide { Old = "old", New = "new" });
words!(PrReviewState { Approved = "approved", ChangesRequested = "changes_requested", Commented = "commented", Pending = "pending" });
words!(
    /// How a pull request merges; the empty word is what the repository says (`Preferences.gitMerge`).
    MergeMethod { Squash = "squash", Merge = "merge", Rebase = "rebase" }
);
words!(ReviewEvent { Comment = "COMMENT", RequestChanges = "REQUEST_CHANGES", Approve = "APPROVE" });
words!(SuggestFor { Commit = "commit", PullRequest = "pullRequest" });
words!(GitRefused { Commit = "commit", Push = "push" });

/// A changed file, `path` from its repository's root. `mine`: the session wrote it; `by`: the other session that did.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitFile {
    pub path: String,
    pub status: GitFileStatus,
    pub added: u64,
    pub removed: u64,
    pub patch: String,
    pub binary: bool,
    pub truncated: bool,
    pub mine: bool,
    pub by: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitCommit {
    pub sha: String,
    pub subject: String,
    pub author: String,
    pub at: f64,
    pub pushed: bool,
}

/// OWNER/REPO and its host, from the origin remote.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitRemote {
    pub host: String,
    pub repo: String,
}

/// What the autopilot may do, on or off.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PilotOptions {
    pub review: bool,
    pub checks: bool,
    pub comments: bool,
    pub conflicts: bool,
    pub merge: bool,
}

/// The autopilot at work on a repository until its pull request is open.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GitFlight {
    pub options: PilotOptions,
    pub step: Option<FlightStep>,
    pub attempts: u64,
    pub cost_usd: f64,
    pub stopped: Option<PilotStop>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GitRepo {
    pub root: String,
    pub name: String,
    /// none on a detached HEAD
    pub branch: Option<String>,
    /// the branch it leaves from and goes back to; none when none is known
    pub base: Option<String>,
    pub on_base: bool,
    pub behind: u64,
    pub unpushed: u64,
    pub published: bool,
    pub remote: Option<GitRemote>,
    pub operation: Option<GitOperation>,
    /// not committed
    pub files: Vec<GitFile>,
    /// files left out past the limit
    pub more: u64,
    /// the branch's own, the latest first
    pub commits: Vec<GitCommit>,
    pub reviewed: Option<ReviewEnd>,
    pub flight: Option<GitFlight>,
    pub options: Option<PilotOptions>,
}

/// What a review of someone's pull request, or of the session's own changes, points at.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReviewPoint {
    pub id: String,
    pub path: String,
    pub line: Option<u64>,
    pub text: String,
    pub root: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitState {
    pub repos: Vec<GitRepo>,
    /// files written outside any repository
    pub outside: Vec<String>,
    pub points: Vec<ReviewPoint>,
    pub reviewing: bool,
    /// the session is on what that review found
    pub fixing: bool,
}

/// Which changes a list of files shows: what is not committed or the whole branch, one commit, or what came since one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GitRange {
    Branch,
    Commit {
        #[serde(default)]
        sha: String,
    },
    Since {
        #[serde(default)]
        sha: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GitAction {
    Commit {
        root: String,
        message: String,
        files: Vec<String>,
        push: bool,
        /// made first, for work started on the base
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    Push {
        root: String,
    },
    /// takes the base's commits in, or those someone else pushed on the branch itself (`own`)
    Update {
        root: String,
        #[serde(default, skip_serializing_if = "is_false")]
        own: bool,
    },
    Discard {
        root: String,
        path: String,
    },
    Restore {
        root: String,
        undo: String,
    },
    Suggest {
        root: String,
        files: Vec<String>,
        r#for: SuggestFor,
    },
    Open {
        root: String,
        title: String,
        body: String,
        draft: bool,
    },
    /// handed to the session: the base's conflicts, what a hook refused, a review of what is not committed
    Settle {
        root: String,
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        own: bool,
    },
    Repair {
        root: String,
        output: String,
    },
    Review {
        #[serde(skip_serializing_if = "Option::is_none")]
        by: Option<String>,
    },
    FixPoints {
        root: String,
    },
    PassReview {
        root: String,
    },
    /// the autopilot of a repository without a pull request yet
    Fly {
        root: String,
        on: bool,
    },
    FlyOption {
        root: String,
        option: PilotOption,
        on: bool,
    },
    Seen {
        point: String,
    },
}

/// How an action ended; `refused`: a hook or git said no; `conflict`: the files both sides changed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitOutcome {
    pub ok: bool,
    pub undo: Option<String>,
    pub text: Option<String>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub why: Option<String>,
    pub refused: Option<GitRefused>,
    pub conflict: Option<Vec<String>>,
}

// ── a pull request ──

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrCheck {
    pub name: String,
    pub state: CheckState,
    pub url: Option<String>,
    /// its GitHub Actions job, to run again
    pub job: Option<String>,
    pub run: Option<String>,
    /// the same check fails on the base's last commit
    pub red_on_base: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrComment {
    pub id: u64,
    pub author: String,
    pub bot: bool,
    pub body: String,
    pub at: f64,
}

/// What someone wrote on a line, or in a review's own words (`path` empty).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrThread {
    pub id: String,
    pub path: String,
    pub line: Option<u64>,
    pub side: DiffSide,
    pub resolved: bool,
    pub outdated: bool,
    /// they may write to the repository, or are a known review bot
    pub trusted: bool,
    pub url: Option<String>,
    pub comments: Vec<PrComment>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrReviewer {
    pub login: String,
    pub state: PrReviewState,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrDetail {
    pub url: String,
    pub number: u64,
    pub host: String,
    pub repo: String,
    pub title: String,
    pub body: String,
    pub state: PullRequestState,
    pub author: String,
    /// the signed-in account, under whose name everything leaves
    pub viewer: String,
    pub mine: bool,
    pub can_write: bool,
    pub base: String,
    pub head: String,
    pub head_sha: String,
    pub conflicts: bool,
    /// its branch has commits on GitHub that the folder here has not
    pub moved: bool,
    /// GitHub is still working out whether it merges
    pub computing: bool,
    pub held: bool,
    pub needs_review: bool,
    pub checks: Vec<PrCheck>,
    pub threads: Vec<PrThread>,
    pub reviewers: Vec<PrReviewer>,
    pub methods: Vec<MergeMethod>,
    pub added: u64,
    pub removed: u64,
    pub files: u64,
    /// the session's folder that holds its branch; none when none does
    pub root: Option<String>,
    pub read_at: f64,
}

// ── the pilot ──

/// What the session thinks of a point: `heard`, how many comments its thread had then.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrVerdict {
    pub verdict: PointVerdict,
    pub title: Option<String>,
    pub reason: Option<String>,
    pub reply: Option<String>,
    pub options: Option<Vec<String>>,
    pub heard: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrFix {
    pub status: FixStatus,
    pub items: Vec<String>,
    /// the commit it started from
    pub from: String,
    pub at: f64,
    pub replies: BTreeMap<String, String>,
    pub commits: Option<Vec<String>>,
    pub files: Option<u64>,
    pub auto: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrPilot {
    pub mode: PilotMode,
    pub options: PilotOptions,
    pub attempts: u64,
    pub cost_usd: f64,
    pub stopped: Option<PilotStop>,
    pub problem: Option<String>,
    pub verdicts: BTreeMap<String, PrVerdict>,
    pub choices: BTreeMap<String, String>,
    pub busy: Option<PilotBusy>,
    pub fix: Option<PrFix>,
    pub points: Option<Vec<ReviewPoint>>,
    pub heads: Vec<String>,
    pub method: Option<MergeMethod>,
    pub told_ready: Option<String>,
}

/// A point of a review being submitted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReviewNote {
    pub path: String,
    pub line: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PrAction {
    Mode {
        mode: PilotMode,
    },
    #[serde(rename = "option")]
    SetOption {
        option: PilotOption,
        on: bool,
    },
    Triage,
    Fix {
        items: Vec<String>,
    },
    Choose {
        item: String,
        choice: String,
    },
    CancelFix,
    Push {
        replies: BTreeMap<String, String>,
    },
    Reply {
        thread: String,
        text: String,
        resolve: bool,
    },
    Rerun {
        check: String,
    },
    Method {
        method: MergeMethod,
    },
    /// `title` and `body`: the words of the commit it makes, GitHub's own without them
    Merge {
        method: MergeMethod,
        head_sha: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        body: Option<String>,
    },
    Ready,
    Reopen,
    AskReview {
        login: String,
    },
    Review,
    SubmitReview {
        event: ReviewEvent,
        body: String,
        points: Vec<ReviewNote>,
        head_sha: String,
    },
}
