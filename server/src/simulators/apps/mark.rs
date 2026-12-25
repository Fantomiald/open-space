//! Whether the code of a folder changed since: its files' names, sizes and times, as one short text. What a build writes
//! (libraries, products, Xcode's own notes) does not count, nor what is hidden.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use base64::Engine;
use base64::prelude::BASE64_STANDARD_NO_PAD;
use sha2::{Digest, Sha256};

const MAX_FILES: usize = 20_000;
const SKIPPED: [&str; 9] = ["node_modules", "Pods", "DerivedData", "build", "dist", "out", "vendor", "xcuserdata", "xcshareddata"];

fn marks_of(folder: &Path) -> Vec<String> {
    let mut marks = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || name.ends_with(".log") || SKIPPED.contains(&name.as_ref()) {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() && marks.len() < MAX_FILES {
                let told = entry.metadata().ok();
                let size = told.as_ref().map_or(0, std::fs::Metadata::len);
                let changed = told.and_then(|told| told.modified().ok()).and_then(|at| at.duration_since(UNIX_EPOCH).ok()).map_or(0, |at| at.as_nanos());
                marks.push(format!("{}:{size}:{changed}", entry.path().display()));
            }
        }
    }
    marks
}

/// Read apart from the server's thread: a folder can hold thousands of files.
pub async fn source_mark(folder: PathBuf) -> String {
    let read = tokio::task::spawn_blocking(move || {
        let mut marks = marks_of(&folder);
        marks.sort_unstable();
        BASE64_STANDARD_NO_PAD.encode(Sha256::digest(marks.join("\n")))
    });
    read.await.unwrap_or_default()
}
