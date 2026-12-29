//! Sessions on branches of their own, and the branches panel (`shared/protocol.ts`, `shared/worktrees.ts`).

use serde::{Deserialize, Serialize};

pub use shared::types::{BranchAction, ChecksState, Forge, PullRequestState, ReviewState, Ticket, WorkKind, WorkList};
words!(SwitchOff { Merge = "merge", Keep = "keep", Discard = "discard" });
words!(MergeStep { Asked = "asked", Failed = "failed" });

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
    pub borrowed: Option<bool>,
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkLabel {
    pub name: String,
    pub color: String,
}

/// A pull request or an issue that waits for the user on a forge, whatever its repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkItem {
    pub forge: Forge,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub repo: String,
    pub number: u64,
    pub kind: WorkKind,
    #[serde(default)]
    pub lists: Vec<WorkList>,
    #[serde(default)]
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub author: String,
    pub state: PullRequestState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default)]
    pub added: u64,
    #[serde(default)]
    pub removed: u64,
    #[serde(default)]
    pub files: u64,
    pub checks: ChecksState,
    pub review: ReviewState,
    #[serde(default)]
    pub conflicts: bool,
    #[serde(default)]
    pub comments: u64,
    #[serde(default)]
    pub labels: Vec<WorkLabel>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub updated_at: f64,
    /// where the repository is on this computer
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}

/// A forge that could not be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkFailure {
    pub forge: Forge,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub why: String,
}
