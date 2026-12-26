//! Sessions on branches of their own, and the branches panel (`shared/protocol.ts`, `shared/worktrees.ts`).

use serde::{Deserialize, Serialize};

words!(BranchAction { Merge = "merge", Pr = "pr", Discard = "discard", Refresh = "refresh", Dismiss = "dismiss" });
words!(SwitchOff { Merge = "merge", Keep = "keep", Discard = "discard" });
words!(MergeStep { Asked = "asked", Failed = "failed" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BranchStatus {
    pub ahead: u64,
    pub behind: u64,
    pub files: u64,
    pub dirty: u64,
    pub head: String,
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
    pub merged: bool,
    pub claude: bool,
    pub in_use: Option<bool>,
}

/// A branch the cleaning panel was told to remove, as it saw it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CleanedBranch {
    pub branch: String,
    pub folder: Option<String>,
    pub head: String,
    pub dirty: u64,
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

words!(Forge { Github = "github", Gitea = "gitea" });
words!(PullRequestState { Open = "open", Draft = "draft", Merged = "merged", Closed = "closed" });
words!(ChecksState { None = "none", Pending = "pending", Success = "success", Failure = "failure" });
words!(ReviewState { Approved = "approved", ChangesRequested = "changes_requested", Commented = "commented", None = "none" });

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
