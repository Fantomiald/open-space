//! What happens in a session (`OfficeEvent` of `shared/protocol.ts`). `who` is "chef", the main agent, or the call that
//! started a sub-agent.

use serde::{Deserialize, Serialize};

use super::{FileDiff, GeneratedPicture, KeysCard, Question, ResultInfo, SentFile, SessionState, ToolOutput, UploadedFile, WorkerCli};

words!(PlanStatus { Pending = "pending", InProgress = "in_progress", Completed = "completed" });
words!(ImageFailureCause { Limit = "limit", SignedOut = "signedOut", NoImage = "noImage", Error = "error" });
words!(BranchNews { Moved = "moved", Merged = "merged", Discarded = "discarded", Kept = "kept", Cleaned = "cleaned" });
words!(
    /// Why events are out of the thread.
    CutReason { Rewind = "rewind", Retry = "retry", Version = "version" }
);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanItem {
    pub text: String,
    pub status: PlanStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageFailure {
    pub by: WorkerCli,
    pub cause: ImageFailureCause,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Relay {
    pub to: WorkerCli,
    pub failure: ImageFailure,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "k", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Event {
    Start {
        #[serde(default)]
        text: String,
        images: Option<Vec<String>>,
        files: Option<Vec<UploadedFile>>,
        /// the thread handed to another provider, not the user's words
        #[serde(default)]
        handoff: bool,
        /// an external agent's report, shown otherwise
        #[serde(default)]
        quiet: bool,
    },
    Init {
        #[serde(default)]
        model: String,
    },
    Think {
        #[serde(default)]
        who: String,
    },
    Say {
        #[serde(default)]
        who: String,
        #[serde(default)]
        text: String,
        provider: Option<WorkerCli>,
        renamed: Option<String>,
        relay: Option<Relay>,
    },
    Plan {
        #[serde(default)]
        items: Vec<PlanItem>,
    },
    Hire {
        #[serde(default)]
        id: String,
        #[serde(default)]
        r#type: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        task: String,
        #[serde(default)]
        prompt: String,
        workflow: Option<String>,
        worker: Option<WorkerCli>,
    },
    Act {
        #[serde(default)]
        who: String,
        #[serde(default)]
        id: String,
        #[serde(default)]
        tool: String,
        #[serde(default)]
        detail: String,
    },
    ActDone {
        #[serde(default)]
        who: String,
        #[serde(default)]
        id: String,
        #[serde(default)]
        ok: bool,
        output: Option<ToolOutput>,
        #[serde(default)]
        quiet: bool,
    },
    Diff {
        #[serde(default)]
        who: String,
        #[serde(default)]
        id: String,
        #[serde(default)]
        diff: FileDiff,
    },
    Report {
        #[serde(default)]
        who: String,
        #[serde(default)]
        text: String,
        provider: Option<WorkerCli>,
    },
    Leave {
        #[serde(default)]
        who: String,
        #[serde(default)]
        ok: bool,
        #[serde(default)]
        tokens: u64,
        #[serde(default)]
        tools: u64,
        #[serde(default)]
        ms: f64,
        failure: Option<ImageFailure>,
    },
    Ask {
        #[serde(default)]
        who: String,
        #[serde(default)]
        request_id: String,
        #[serde(default)]
        tool: String,
        #[serde(default)]
        detail: String,
        #[serde(default)]
        can_always: bool,
        call_id: Option<String>,
        always: Option<Vec<String>>,
        questions: Option<Vec<Question>>,
        secrets: Option<Vec<String>>,
        keys: Option<Box<KeysCard>>,
        declinable: Option<bool>,
        diff: Option<Box<FileDiff>>,
        reason: Option<String>,
        cause: Option<String>,
    },
    AskDone {
        #[serde(default)]
        request_id: String,
        #[serde(default)]
        allow: bool,
        cancelled: Option<bool>,
    },
    End {
        #[serde(default)]
        ok: bool,
        #[serde(default)]
        text: String,
        #[serde(default)]
        ms: f64,
        stopped: Option<bool>,
    },
    Error {
        #[serde(default)]
        message: String,
    },
    Peer {
        #[serde(default)]
        from: String,
        #[serde(default)]
        text: String,
        subagent: Option<String>,
    },
    Shell {
        #[serde(default)]
        id: String,
        #[serde(default)]
        command: String,
    },
    ShellDone {
        #[serde(default)]
        id: String,
        /// none when it was stopped
        code: Option<i64>,
        #[serde(default)]
        output: String,
        #[serde(default)]
        ms: f64,
        by_user: Option<bool>,
    },
    Files {
        #[serde(default)]
        who: String,
        caption: Option<String>,
        #[serde(default)]
        files: Vec<SentFile>,
        generated: Option<GeneratedPicture>,
        result: Option<Box<ResultInfo>>,
    },
    Artifact {
        #[serde(default)]
        who: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        url: String,
        stored: Option<String>,
        bundle: Option<String>,
    },
    Compact {
        #[serde(default)]
        auto: bool,
        #[serde(default)]
        before: u64,
        #[serde(default)]
        after: u64,
        idle: Option<bool>,
    },
    Cleared {},
    Note {
        #[serde(default)]
        text: String,
    },
    Branch {
        #[serde(default)]
        what: BranchNews,
        #[serde(default)]
        branch: String,
        #[serde(default)]
        base: String,
        behind: Option<u64>,
    },
    State {
        #[serde(default)]
        state: SessionState,
        reason: Option<String>,
    },
    /// what its repository held at the end of turn `turn`, kept as checkpoint `n`; with `undo`, the files were brought
    /// back to the end of turn `undo`
    Checkpoint {
        #[serde(default)]
        n: u64,
        #[serde(default)]
        turn: u64,
        #[serde(default)]
        files: u64,
        undo: Option<u64>,
    },
    /// the events `from` to `to` are out of the thread, kept in the log
    Cut {
        #[serde(default)]
        why: CutReason,
        #[serde(default)]
        from: u64,
        #[serde(default)]
        to: u64,
        exchanges: Option<u64>,
        files: Option<u64>,
    },
    /// the cut `of` no longer holds
    Uncut {
        #[serde(default)]
        of: u64,
    },
    /// a new session that goes on from a message of the session `from`
    Forked {
        #[serde(default)]
        from: String,
        #[serde(default)]
        name: String,
    },
    #[serde(other)]
    Other,
}

/// An event as the session's log keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Logged {
    pub seq: u64,
    #[serde(default)]
    pub at: f64,
    pub ev: Event,
}
