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
