//! The Git panel, a pull request in detail and its pilot (shared/git.ts). What each is for is in that file.

use serde::{Deserialize, Serialize};

use super::*;

words! { enum GitFileStatus { Modified = "modified", Added = "added", Deleted = "deleted", Conflict = "conflict" } }
words! { enum GitOperation { Merge = "merge", Rebase = "rebase", CherryPick = "cherry-pick", Revert = "revert" } }
words! { enum ReviewEnd { Clean = "clean", Fixed = "fixed", Skipped = "skipped" } }
words! { enum FlightStep { Commit = "commit", Repair = "repair", Review = "review", Fix = "fix", Open = "open" } }
words! { enum PilotStop { Attempts = "attempts", Budget = "budget", Moved = "moved", Empty = "empty", Failed = "failed" } }
words! { enum PilotOption { Review = "review", Checks = "checks", Comments = "comments", Conflicts = "conflicts", Merge = "merge" } }
words! { enum PilotMode { Manual = "manual", Auto = "auto" } }
words! { enum MergeMethod { Squash = "squash", Merge = "merge", Rebase = "rebase" } }
words! { enum CheckState { Success = "success", Failure = "failure", Pending = "pending", Skipped = "skipped" } }
words! { enum DiffSide { Old = "old", New = "new" } }
words! { enum PrReviewState { Approved = "approved", ChangesRequested = "changes_requested", Commented = "commented", Pending = "pending" } }
words! { enum PointVerdict { Fix = "fix", Ask = "ask", Leave = "leave" } }
words! { enum FixStatus { Working = "working", Ready = "ready", Pushing = "pushing" } }
words! { enum PilotBusy { Triage = "triage", Review = "review" } }
words! { enum RefusedStep { Commit = "commit", Push = "push" } }
words! { enum SuggestFor { Commit = "commit", PullRequest = "pullRequest" } }
words! { enum ReviewEvent { Comment = "COMMENT", RequestChanges = "REQUEST_CHANGES", Approve = "APPROVE" } }

/// A changed file, `path` from its repository's root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitFile {
    pub path: String,
    pub status: GitFileStatus,
    pub added: Num,
    pub removed: Num,
    pub patch: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    pub mine: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitCommit {
    pub sha: String,
    pub subject: String,
    pub author: String,
    pub at: Num,
    pub pushed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitRemote {
    pub host: String,
    pub repo: String,
    /// the whole path, when it is longer than OWNER/REPO
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// on another forge than GitHub
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forge: Option<Forge>,
}

/// What the autopilot may do, on or off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PilotOptions {
    pub review: bool,
    pub checks: bool,
    pub comments: bool,
    pub conflicts: bool,
    pub merge: bool,
}

/// The autopilot at work on a branch until its pull request is open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFlight {
    pub options: PilotOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<FlightStep>,
    pub attempts: Num,
    pub cost_usd: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<PilotStop>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitRepo {
    pub root: String,
    pub name: String,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub on_base: bool,
    pub behind: Num,
    pub unpushed: Num,
    pub published: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<GitRemote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<GitOperation>,
    pub files: Vec<GitFile>,
    pub more: Num,
    pub commits: Vec<GitCommit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<ReviewEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flight: Option<GitFlight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<PilotOptions>,
}

/// What a review of a pull request, or of the session's own changes, points at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewPoint {
    pub id: String,
    pub path: String,
    pub line: Option<Num>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitState {
    pub repos: Vec<GitRepo>,
    pub outside: Vec<String>,
    pub points: Vec<ReviewPoint>,
    pub reviewing: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixing: bool,
}

/// Which changes a list of files shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GitRange {
    Branch,
    Commit { sha: String },
    Since { sha: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GitAction {
    Commit {
        root: String,
        message: String,
        files: Vec<String>,
        push: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        branch: Option<String>,
    },
    Push {
        root: String,
    },
    Update {
        root: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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
    Settle {
        root: String,
        files: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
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

/// How an action ended: `ok` says which of the other fields it may carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GitOutcome {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<RefusedStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrCheck {
    pub name: String,
    pub state: CheckState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub red_on_base: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrComment {
    pub id: Num,
    pub author: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bot: bool,
    pub body: String,
    pub at: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrThread {
    pub id: String,
    pub path: String,
    pub line: Option<Num>,
    pub side: DiffSide,
    pub resolved: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outdated: bool,
    pub trusted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub comments: Vec<PrComment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrReviewer {
    pub login: String,
    pub state: PrReviewState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrDetail {
    pub url: String,
    pub number: Num,
    pub host: String,
    pub repo: String,
    pub title: String,
    pub body: String,
    pub state: PullRequestState,
    pub author: String,
    pub viewer: String,
    pub mine: bool,
    pub can_write: bool,
    pub base: String,
    pub head: String,
    pub head_sha: String,
    pub conflicts: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moved: bool,
    pub computing: bool,
    pub held: bool,
    pub needs_review: bool,
    pub checks: Vec<PrCheck>,
    pub threads: Vec<PrThread>,
    pub reviewers: Vec<PrReviewer>,
    pub methods: Vec<MergeMethod>,
    pub added: Num,
    pub removed: Num,
    pub files: Num,
    pub root: Option<String>,
    pub read_at: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrVerdict {
    pub verdict: PointVerdict,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    pub heard: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrFix {
    pub status: FixStatus,
    pub items: Vec<String>,
    pub from: String,
    pub at: Num,
    pub replies: Record<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commits: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Num>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrPilot {
    pub mode: PilotMode,
    pub options: PilotOptions,
    pub attempts: Num,
    pub cost_usd: Num,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<PilotStop>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    pub verdicts: Record<PrVerdict>,
    pub choices: Record<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<PilotBusy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<PrFix>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<ReviewPoint>>,
    pub heads: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<MergeMethod>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told_ready: Option<String>,
}

/// A point of a review the user submits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewComment {
    pub path: String,
    pub line: Option<Num>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PrAction {
    Mode {
        mode: PilotMode,
    },
    Option {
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
        replies: Record<String>,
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
    Merge {
        method: MergeMethod,
        head_sha: String,
        #[serde(skip_serializing_if = "std::option::Option::is_none")]
        title: std::option::Option<String>,
        #[serde(skip_serializing_if = "std::option::Option::is_none")]
        body: std::option::Option<String>,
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
        points: Vec<ReviewComment>,
        head_sha: String,
    },
}
