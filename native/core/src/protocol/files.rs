//! Files: those a session wrote, sent or lets the user browse.

use serde::{Deserialize, Serialize};

use super::WorkerCli;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UploadedFile {
    pub id: String,
    pub name: String,
    pub size: u64,
}

words!(ImageType { Png = "image/png", Jpeg = "image/jpeg", Gif = "image/gif", Webp = "image/webp" });

/// A picture sent with a message, in base64.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageUpload {
    pub media_type: ImageType,
    pub data: String,
}

words!(FileStatus { Modified = "modified", Added = "added", Deleted = "deleted", Outside = "outside" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileChange {
    pub path: String,
    pub status: FileStatus,
    pub added: u64,
    pub removed: u64,
    pub patch: String,
    pub binary: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionChanges {
    pub files: Vec<FileChange>,
    pub added: u64,
    pub removed: u64,
    pub touched: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DiffHunk {
    pub old_start: u64,
    pub new_start: u64,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileDiff {
    pub path: String,
    pub created: bool,
    pub added: u64,
    pub removed: u64,
    pub hunks: Vec<DiffHunk>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolOutput {
    pub lines: Vec<String>,
    pub total: u64,
    pub read: bool,
    pub image: Option<String>,
    /// its last lines, when `lines` stops before them
    pub end: Option<Vec<String>>,
    /// what a test runner counted
    pub tests: Option<TestCount>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TestCount {
    pub passed: u64,
    pub failed: u64,
}

words!(
    /// Read from the session's own commands, never from what the agent says.
    CheckStatus { Passed = "passed", Failed = "failed", Stale = "stale", Unseen = "unseen" }
);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResultCheck {
    pub command: String,
    /// what it checks, in the agent's words
    pub label: Option<String>,
    pub status: CheckStatus,
    pub output: Option<ToolOutput>,
    /// it failed earlier in the session, and passes now
    pub fixed: bool,
}

/// A result card: `labels` name its files, in their order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResultInfo {
    pub title: String,
    pub labels: Vec<String>,
    pub checks: Vec<ResultCheck>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SentFile {
    pub title: String,
    pub stored: Option<String>,
    pub image: bool,
    pub page: bool,
    pub video: bool,
    pub size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneratedPicture {
    pub by: WorkerCli,
    pub prompt: String,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub run: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileEntry {
    pub name: String,
    pub folder: bool,
}

words!(Unreadable { Binary = "binary", TooBig = "tooBig", Missing = "missing" });
words!(FileOutcome { Read = "read", Saved = "saved", Conflict = "conflict" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionFile {
    pub path: String,
    pub text: Option<String>,
    pub unreadable: Option<Unreadable>,
    pub version: String,
    pub size: Option<u64>,
}

/// What the explorer does to a file or a folder of the session's folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FileAction {
    NewFile { folder: String, name: String },
    NewFolder { folder: String, name: String },
    Rename { path: String, name: String },
    Delete { path: String },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PathEntry {
    pub path: String,
    pub folder: bool,
}
