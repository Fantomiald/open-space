//! Sessions on branches of their own, and the branches panel (`shared/protocol.ts`, `shared/worktrees.ts`).

use serde::{Deserialize, Serialize};

pub use shared::types::{BranchAction, ChecksState, Forge, PullRequestState, ReviewState, StartPoints, Ticket};
words!(SwitchOff { Merge = "merge", Keep = "keep", Discard = "discard" });
words!(MergeStep { Asked = "asked", Failed = "failed", Queued = "queued" });
words!(
    /// What the server does of a session in the queue of its repository and base.
    QueueStage { Waiting = "waiting", Preparing = "preparing", Rebasing = "rebasing", Checking = "checking", Landing = "landing", Fixing = "fixing" }
);
words!(QueueReturn { Conflict = "conflict", Red = "red" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BranchStatus {
    pub ahead: u64,
    pub behind: u64,
    pub files: u64,
    pub dirty: u64,
    pub head: String,
    pub local_files: Vec<String>,
}

/// Why a merge did not go through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MergeProblem {
    Dirty {
        #[serde(default)]
        count: u64,
    },
    Behind,
    Overlap {
        #[serde(default)]
        count: u64,
    },
    Elsewhere {
        #[serde(default)]
        folder: String,
    },
    Git {
        #[serde(default)]
        text: String,
    },
    Stopped,
    Conflict {
        #[serde(default)]
        files: Vec<String>,
    },
    Red {
        #[serde(default)]
        code: i64,
        #[serde(default)]
        output: String,
    },
    NoStart {
        #[serde(default)]
        code: i64,
        #[serde(default)]
        output: String,
    },
    TimedOut {
        #[serde(default)]
        minutes: u64,
        #[serde(default)]
        output: String,
    },
    NoCheck,
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Merge {
    pub step: MergeStep,
    pub retried: Option<bool>,
    pub then_off: Option<bool>,
    pub problem: Option<MergeProblem>,
    /// a failure that came from the queue, where trying again takes it back
    pub queued: Option<bool>,
    pub stage: Option<QueueStage>,
    /// in the queue since then: its place
    pub at: Option<f64>,
    /// how many times the queue sent it back to its session, and why the last time
    pub returns: Option<u64>,
    pub why: Option<QueueReturn>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorktreeInfo {
    pub branch: String,
    pub base: String,
    pub root: String,
    pub main_root: String,
    pub home: String,
    pub status: Option<BranchStatus>,
    pub can_pr: Option<bool>,
    /// the project has a check command, which the queue runs before it merges
    pub can_check: Option<bool>,
    pub borrowed: Option<bool>,
    pub own: Option<bool>,
    pub setting_up: Option<bool>,
    pub merge: Option<Merge>,
}

/// A branch in the branches panel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BranchRow {
    pub branch: String,
    pub folder: Option<String>,
    pub base: String,
    pub name: Option<String>,
    pub conversation: Option<String>,
    pub at: f64,
    pub head: String,
    pub ahead: u64,
    pub dirty: u64,
    pub local_files: Vec<String>,
    pub unread: bool,
    pub merged: bool,
    pub claude: bool,
    pub in_use: Option<bool>,
}

/// A branch the cleaning panel was told to remove, as it saw it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CleanedBranch {
    pub branch: String,
    pub folder: Option<String>,
    pub head: String,
    pub dirty: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub local_files: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderRepo {
    pub root: String,
    pub sub: String,
    pub branch: String,
    pub branches: Vec<String>,
    pub dirty: u64,
    pub merged: u64,
    pub project: Option<ProjectDefaults>,
}

/// What the new sessions of a project start on: the user's settings of it, then those its repository shares.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectDefaults {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<super::PermissionMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isolate: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CodeRepo {
    pub root: String,
    pub main: String,
    pub branch: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GitPending {
    pub dirty: u64,
    pub unpushed: u64,
    pub no_upstream: bool,
    pub branch: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PullRequestLink {
    pub forge: Forge,
    pub host: String,
    pub repo: String,
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: PullRequestState,
    pub base: Option<String>,
    pub head: Option<String>,
    pub checks: ChecksState,
    pub review: ReviewState,
    pub head_sha: Option<String>,
    pub changes_at: Option<String>,
    /// it conflicts with its base; none: not known
    pub conflicts: Option<bool>,
    /// merged elsewhere first, its code is in main or master now
    pub shipped: Option<bool>,
    pub watched: bool,
    pub checked_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForgeAccount {
    pub host: String,
    pub user: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ForgeStatus {
    pub forge: Forge,
    pub cli: String,
    pub version: Option<String>,
    pub accounts: Vec<ForgeAccount>,
    pub error: Option<String>,
}
