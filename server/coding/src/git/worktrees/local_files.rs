use std::fs;
use std::io::{self, Read};
use std::path::Path;

use super::caches::is_tagged;
use super::{GitError, apart, checkout_home, git};

const MADE_AGAIN_FOLDERS: &[&str] = &[
    "node_modules",
    "Pods",
    "target",
    "vendor",
    "dist",
    "build",
    "out",
    "coverage",
    "DerivedData",
    "__pycache__",
    "venv",
    ".venv",
    ".next",
    ".nuxt",
    ".output",
    ".svelte-kit",
    ".turbo",
    ".parcel-cache",
    ".cache",
    ".vite",
    ".expo",
    ".gradle",
    ".dart_tool",
    ".nyc_output",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
];
const MADE_AGAIN_FILES: &[&str] = &[".DS_Store", "Thumbs.db", ".eslintcache", ".stylelintcache", "next-env.d.ts", "expo-env.d.ts"];
const MADE_AGAIN_ENDINGS: &[&str] = &[".log", ".tsbuildinfo", ".pyc", ".swp"];
const MAX_NAMES: usize = 50;
const MAX_ENTRIES: usize = 20_000;
const MAX_COMPARED: u64 = 256 * 1024 * 1024;
const BLOCK: usize = 64 * 1024;

#[derive(Default)]
struct Search {
    entries: usize,
    compared: u64,
}

impl Search {
    fn is_same(&mut self, here: &Path, there: &Path, size: u64) -> bool {
        if !fs::symlink_metadata(there).is_ok_and(|found| found.is_file() && found.len() == size) {
            return false;
        }
        self.compared += size;
        self.compared <= MAX_COMPARED && same_bytes(here, there).unwrap_or(false)
    }

    fn is_local(&mut self, here: &Path, there: Option<&Path>) -> bool {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return true;
        }
        let Ok(found) = fs::symlink_metadata(here) else { return true };
        let name = here.file_name().unwrap_or_default().to_string_lossy();
        if found.is_dir() {
            if MADE_AGAIN_FOLDERS.contains(&name.as_ref()) || is_tagged(here) {
                return false;
            }
            let Ok(mut entries) = fs::read_dir(here) else { return true };
            return entries.any(|entry| entry.map_or(true, |entry| self.is_local(&entry.path(), there.map(|there| there.join(entry.file_name())).as_deref())));
        }
        if MADE_AGAIN_FILES.contains(&name.as_ref()) || MADE_AGAIN_ENDINGS.iter().any(|ending| name.ends_with(ending)) {
            return false;
        }
        if found.is_symlink() {
            return there.is_none_or(|there| fs::read_link(there).ok() != fs::read_link(here).ok());
        }
        found.is_file() && found.len() > 0 && !there.is_some_and(|there| self.is_same(here, there, found.len()))
    }
}

fn same_bytes(one: &Path, other: &Path) -> io::Result<bool> {
    let (mut one, mut other) = (fs::File::open(one)?, fs::File::open(other)?);
    let (mut left, mut right) = (vec![0; BLOCK], vec![0; BLOCK]);
    loop {
        let read = one.read(&mut left)?;
        if read == 0 {
            return Ok(other.read(&mut right)? == 0);
        }
        other.read_exact(&mut right[..read])?;
        if left[..read] != right[..read] {
            return Ok(false);
        }
    }
}

pub async fn local_files(worktree_root: &Path) -> Result<Vec<String>, GitError> {
    let listed = git(worktree_root, &["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"]).await?;
    let entries: Vec<String> = listed.split('\0').filter(|entry| !entry.is_empty()).map(str::to_owned).collect();
    let root = worktree_root.to_owned();
    let found = apart(move || {
        let main = checkout_home(&root);
        let mut search = Search::default();
        let local = entries.into_iter().filter(|entry| search.is_local(&root.join(entry), main.as_ref().map(|main| main.join(entry)).as_deref()));
        local.take(MAX_NAMES).collect()
    });
    Ok(found.await)
}
