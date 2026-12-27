//! The whiteboard's notes (`shared/journal.ts`).

use serde::{Deserialize, Serialize};

words!(NoteOutcome { Read = "read", Saved = "saved", Conflict = "conflict" });

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteFile {
    pub name: String,
    pub mtime: f64,
}

/// A note's text, and the version a save is made from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub name: String,
    pub mtime: f64,
    pub text: String,
    pub version: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteMatch {
    pub name: String,
    pub count: u64,
    pub excerpt: String,
}
