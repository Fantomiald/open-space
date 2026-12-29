//! What closed sessions leave behind them: the caches of their worktrees and of the agents' own folders, emptied once
//! nothing touched them for a while. The code and the user's own files stay.

use std::path::{Path, PathBuf};

use crate::files::guard::paths::real_path;
use crate::git::worktrees::caches::{caches_of, caches_under, is_packages, linked_folders, open_paths, remove_cache, weight, worktree_used_at};
use crate::git::worktrees::{in_use, is_alive, project_of, worktree_list};
use crate::sessions::manager::SessionManager;

const PACKAGES_UNUSED_MS: f64 = 86_400_000.0;
const BUILDS_UNUSED_MS: f64 = 10_800_000.0;

/// A folder no open session uses, and its caches.
struct Leftover {
    folder: PathBuf,
    used: f64,
    caches: Vec<PathBuf>,
}

/// A UUID, as Claude Code names its conversations.
fn is_conversation_id(name: &str) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    parts.iter().map(|part| part.len()).eq([8, 4, 4, 4, 12]) && parts.iter().all(|part| part.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn folders_in(parent: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(parent).into_iter().flatten().flatten();
    entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())).map(|entry| entry.path()).collect()
}

fn name_of(folder: &Path) -> String {
    folder.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

impl SessionManager {
    /// The main checkouts whose repository has worktrees: those of the open sessions, and of the folders the user works in.
    pub(super) async fn projects_with_worktrees(&self) -> Vec<String> {
        let open = self.list().into_iter().map(|info| info.worktree.map_or(info.cwd, |worktree| worktree.main_root));
        let mut found: Vec<String> = Vec::new();
        for folder in open.chain(self.directories().await) {
            let root = project_of(Path::new(&folder));
            let shown = root.to_string_lossy().into_owned();
            if root.join(".git").join("worktrees").is_dir() && !found.contains(&shown) && self.allowed(&shown).is_some() {
                found.push(shown);
            }
        }
        found
    }

    /// Whether an open session works in this folder, or it is that of its conversation.
    pub(in crate::sessions::manager) fn is_taken(&self, folder: &Path) -> bool {
        let real = |path: &str| real_path(Path::new(path)).unwrap_or_else(|_| PathBuf::from(path));
        let name = name_of(folder);
        self.list().into_iter().any(|info| {
            let works_there = real(&info.cwd).starts_with(folder) || info.worktree.is_some_and(|worktree| real(&worktree.root).starts_with(folder));
            let left = info.left_conversations.unwrap_or_default();
            works_there || info.id == name || info.conversation_id.is_some_and(|id| id == name) || left.contains(&name)
        })
    }

    /// The worktrees no open session uses, whoever made them, never a main checkout.
    async fn left_worktrees(&self, old: f64) -> Vec<Leftover> {
        let mut found = Vec::new();
        for main_root in self.projects_with_worktrees().await {
            for entry in worktree_list(Path::new(&main_root)).await.unwrap_or_default().into_iter().skip(1) {
                let folder = entry.path.clone();
                if in_use(&entry, is_alive) || self.allowed(&folder.to_string_lossy()).is_none() || self.is_taken(&folder) {
                    continue;
                }
                if let Some(used) = worktree_used_at(&folder).await.filter(|used| *used < old) {
                    found.push(Leftover { caches: caches_of(&folder).await, used, folder });
                }
            }
        }
        found
    }

    /// The folders Claude Code gave to conversations no longer open: `<agents>/<project>/<conversation>`.
    async fn left_by_agents(&self, agents: &Path) -> Vec<Leftover> {
        let mut found = Vec::new();
        for folder in folders_in(agents).iter().flat_map(|project| folders_in(project)) {
            if is_conversation_id(&name_of(&folder)) && !self.is_taken(&folder) {
                found.push(Leftover { caches: caches_under(&folder).await, used: 0.0, folder });
            }
        }
        found
    }

    /// Empties the caches closed sessions left. One something links to, holds open or wrote in lately stays, and so
    /// does one that cannot be told apart. Returns the room they took, in bytes.
    pub async fn clean_caches(&self, now: f64) -> u64 {
        if !self.deps.worktree_choices().clean_caches {
            return 0;
        }
        let agents = self.deps.agents_folder();
        let mut leftovers = self.left_worktrees(now - BUILDS_UNUSED_MS).await;
        if let Some(agents) = &agents {
            leftovers.extend(self.left_by_agents(agents).await);
        }
        leftovers.retain(|leftover| !leftover.caches.is_empty());
        if leftovers.is_empty() {
            return 0;
        }
        let tops = self.roots().into_iter().chain(agents).collect();
        let Some(linked) = linked_folders(tops).await else { return 0 };
        let mut freed = 0;
        for Leftover { folder, used, caches } in leftovers {
            let Some(open) = open_paths().await else { break };
            if open.iter().any(|path| path.starts_with(&folder)) {
                continue;
            }
            for cache in caches.iter().filter(|cache| !linked.iter().any(|target| target.starts_with(cache))) {
                let old = now - if is_packages(cache) { PACKAGES_UNUSED_MS } else { BUILDS_UNUSED_MS };
                let Some(weight) = weight(cache).await.filter(|weight| weight.written.max(used) < old) else { continue };
                // a session may have started there since
                if self.is_taken(&folder) {
                    break;
                }
                match remove_cache(cache).await {
                    Ok(()) => freed += weight.bytes,
                    Err(error) => self.deps.log(&format!("cannot empty {}: {error}", cache.display())),
                }
            }
        }
        freed
    }
}
