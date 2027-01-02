//! What happens in a session's thread (shared/protocol.ts `OfficeEvent` and what it holds).

use serde::{Deserialize, Serialize};

use super::*;

words! {
    /// Where a session stands.
    enum SessionState { Starting = "starting", Work = "work", Perm = "perm", Wait = "wait", Done = "done", Closed = "closed", Error = "error" }
}

words! { enum PlanStatus { Pending = "pending", InProgress = "in_progress", Completed = "completed" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanItem {
    pub text: String,
    pub status: PlanStatus,
}

/// What happens in a session. `who` is "chef" (the main agent) or the id of the Task/Agent call that started a sub-agent.
/// The reasons of each are in shared/protocol.ts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case", rename_all_fields = "camelCase")]
#[allow(clippy::large_enum_variant)]
pub enum OfficeEvent {
    Start {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        images: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        files: Option<Vec<UploadedFile>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        handoff: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quiet: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sender: Option<SessionSender>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        steered: bool,
    },
    Init {
        model: String,
    },
    Think {
        who: String,
    },
    Say {
        who: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        provider: Option<WorkerCli>,
        #[serde(skip_serializing_if = "Option::is_none")]
        renamed: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        relay: Option<SayRelay>,
    },
    Plan {
        items: Vec<PlanItem>,
    },
    Hire {
        id: String,
        r#type: String,
        name: String,
        task: String,
        prompt: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        workflow: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        worker: Option<WorkerCli>,
    },
    Act {
        who: String,
        id: String,
        tool: String,
        detail: String,
    },
    ActDone {
        who: String,
        id: String,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        output: Option<ToolOutput>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quiet: bool,
    },
    Diff {
        who: String,
        id: String,
        diff: FileDiff,
    },
    Report {
        who: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        provider: Option<WorkerCli>,
    },
    Leave {
        who: String,
        ok: bool,
        tokens: Num,
        tools: Num,
        ms: Num,
        #[serde(skip_serializing_if = "Option::is_none")]
        failure: Option<ImageFailure>,
    },
    Ask {
        #[serde(flatten)]
        prompt: PermissionPrompt,
        #[serde(skip_serializing_if = "Option::is_none")]
        call_id: Option<String>,
    },
    AskDone {
        request_id: String,
        allow: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        cancelled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    End {
        ok: bool,
        text: String,
        ms: Num,
        #[serde(skip_serializing_if = "Option::is_none")]
        stopped: Option<bool>,
    },
    Error {
        message: String,
    },
    Peer {
        from: String,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        subagent: Option<String>,
    },
    Shell {
        id: String,
        command: String,
    },
    ShellDone {
        id: String,
        code: Option<Num>,
        output: String,
        ms: Num,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        by_user: bool,
    },
    Files {
        who: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        files: Vec<SentFile>,
        #[serde(skip_serializing_if = "Option::is_none")]
        generated: Option<GeneratedPicture>,
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<ResultInfo>,
    },
    Artifact {
        who: String,
        title: String,
        url: String,
        stored: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        bundle: Option<String>,
    },
    Compact {
        auto: bool,
        before: Num,
        after: Num,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        idle: bool,
    },
    Cleared,
    Note {
        text: String,
    },
    Branch {
        what: BranchNews,
        branch: String,
        base: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        behind: Option<Num>,
    },
    State {
        state: SessionState,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Checkpoint {
        n: Num,
        turn: Num,
        files: Num,
        #[serde(skip_serializing_if = "Option::is_none")]
        undo: Option<Num>,
    },
    Cut {
        why: CutReason,
        from: Num,
        to: Num,
        #[serde(skip_serializing_if = "Option::is_none")]
        exchanges: Option<Num>,
        #[serde(skip_serializing_if = "Option::is_none")]
        files: Option<Num>,
    },
    Uncut {
        of: Num,
    },
    Forked {
        from: String,
        name: String,
    },
    /// an event of another version, or a line of an old log that lacks a field: the thread keeps it as it is
    #[serde(untagged)]
    Other(Unread),
}

/// An image run's work taken over by another agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SayRelay {
    pub to: WorkerCli,
    pub failure: ImageFailure,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedPicture {
    pub by: WorkerCli,
    pub prompt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Num>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

words! { enum ImageFailureCause { Limit = "limit", SignedOut = "signedOut", NoImage = "noImage", Error = "error" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageFailure {
    pub by: WorkerCli,
    pub cause: ImageFailureCause,
    pub reason: String,
}

/// A file a session sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SentFile {
    pub title: String,
    pub stored: Option<String>,
    pub image: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub page: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub video: bool,
    /// the page with the files it loads, served under /pages/
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<String>,
    pub size: Num,
}

/// An event as stored in the session log.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoggedEvent {
    pub seq: Num,
    pub at: Num,
    pub ev: OfficeEvent,
}

/// A file of any kind the user sent with a message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UploadedFile {
    pub id: String,
    pub name: String,
    pub size: Num,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    pub description: String,
}

/// One question of an AskUserQuestion call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    pub header: String,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// A tool call waiting for the user's yes or no, or for the answers to its questions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionPrompt {
    pub request_id: String,
    pub who: String,
    pub tool: String,
    pub detail: String,
    pub can_always: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub always: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<Question>>,
    /// the names of the keys asked for, never their values
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secrets: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<KeysCard>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declinable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<FileDiff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

/// A part of a diff: where it starts before and after, and its lines, each after " ", "-" or "+".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub old_start: Num,
    pub new_start: Num,
    pub lines: Vec<String>,
}

/// What one Edit, MultiEdit or Write call changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    pub created: bool,
    pub added: Num,
    pub removed: Num,
    pub hunks: Vec<DiffHunk>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// What a tool call gave back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolOutput {
    pub lines: Vec<String>,
    pub total: Num,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// its last lines, when `lines` stops before them
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<Vec<String>>,
    /// what a test runner counted
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tests: Option<TestCount>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestCount {
    pub passed: Num,
    pub failed: Num,
}

words! { enum CheckStatus { Passed = "passed", Failed = "failed", Stale = "stale", Unseen = "unseen" } }
words! { enum CutReason { Rewind = "rewind", Retry = "retry", Version = "version" } }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultCheck {
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub status: CheckStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<ToolOutput>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
}

/// A result card (the show_result tool).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResultInfo {
    pub title: String,
    pub labels: Vec<String>,
    pub checks: Vec<ResultCheck>,
}

words! {
    /// What a thread says of an isolated session's branch.
    enum BranchNews { Moved = "moved", Merged = "merged", Discarded = "discarded", Kept = "kept", Cleaned = "cleaned" }
}
