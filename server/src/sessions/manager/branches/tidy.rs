//! The cleaning panel: the branches of a folder's repository, and those the user checked removed.

use std::path::Path;
use std::rc::Rc;

use shared::types::{BranchNews, BranchRow, CleanedBranch, FolderRepo, Num};

use tokio::task::spawn_local;

use super::{check_free, is_busy};
use crate::git::worktrees::{branch_status, check_on_branch, drop_branch, folder_repo, list_branches};
use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

impl SessionManager {
    /// Whether a folder is in a git repository, its branches, its uncommitted files, and how many branches are left to
    /// tidy.
    pub async fn folder_info(&self, directory: &str) -> Option<FolderRepo> {
        let cwd = self.allowed(directory)?;
        let repo = folder_repo(Path::new(&cwd)).await.ok().flatten()?;
        // a repository that starts above the allowed folders cannot have its worktrees there: no branch is offered
        self.allowed(&repo.root)?;
        let rows = list_branches(Path::new(&repo.root)).await.unwrap_or_default();
        let merged = rows.iter().filter(|row| row.merged && !row.in_use && self.session_on(&repo.root, row).is_none()).count();
        let project = self.project_defaults(Path::new(&repo.root));
        Some(FolderRepo { merged: Num(merged as f64), project, ..repo })
    }

    /// A run done with nothing left in its worktree gives it back at once: a trigger that fires often would pile them up.
    pub(super) fn tidy_run(&self, session: Rc<Session>) {
        let Some(worktree) = session.snapshot().worktree.filter(|_| check_free(&session).is_ok()) else { return };
        session.hold();
        let manager = self.rc();
        spawn_local(async move {
            manager.stop_setup(&worktree.root).await;
            let root = Path::new(&worktree.root);
            // what HEAD holds is only what the branch does while it is on it
            let on_branch = check_on_branch(root, &worktree.branch).await.is_ok();
            let status = branch_status(root, &worktree.base).await;
            let is_empty = on_branch && status.is_ok_and(|status| status.ahead.0 == 0.0 && status.dirty.0 == 0.0 && status.local_files.is_empty());
            if is_empty && let Err(error) = manager.move_out(&session, BranchNews::Cleaned).await {
                manager.deps.log(&format!("cannot tidy the worktree {}: {error}", worktree.root));
            }
            session.finish_preparing(true);
            manager.refresh_branch(&session.id()).await;
        });
    }

    /// The session working on a branch of the cleaning panel, if one does.
    pub(super) fn session_on(&self, main_root: &str, row: &BranchRow) -> Option<Rc<Session>> {
        self.all().into_iter().find(|session| {
            session.snapshot().worktree.is_some_and(|worktree| {
                worktree.main_root == main_root && (row.folder.as_ref() == Some(&worktree.root) || (!row.branch.is_empty() && worktree.branch == row.branch))
            })
        })
    }

    /// The branches of a folder's repository, for the cleaning panel: its root ("" outside git), then the rows.
    pub async fn branches(&self, directory: &str) -> Result<(String, Vec<BranchRow>), String> {
        let cwd = self.allowed(directory).ok_or_else(|| st().sessions.outside_roots.to_owned())?;
        let Some(repo) = folder_repo(Path::new(&cwd)).await.map_err(|error| error.0)? else { return Ok((String::new(), Vec::new())) };
        let rows = list_branches(Path::new(&repo.root)).await.map_err(|error| error.0)?;
        Ok((repo.root, rows))
    }

    /// Removes branches of a folder's repository and their worktrees, as the user checked them. One a session is working
    /// on, one still in use (a terminal's Claude Code), and one that got work since the page showed it are left alone; one
    /// a session waits or rests on takes it back to the main checkout. Returns the branches that could not go.
    pub async fn clean_branches(&self, directory: &str, chosen: &[CleanedBranch]) -> Result<Vec<String>, String> {
        let (root, rows) = self.branches(directory).await?;
        let mut failed = Vec::new();
        for wanted in chosen {
            let Some(row) = rows.iter().find(|row| row.branch == wanted.branch && row.folder == wanted.folder) else { continue };
            let name = if row.branch.is_empty() { row.folder.clone().unwrap_or_default() } else { row.branch.clone() };
            let session = self.session_on(&root, row);
            // what the user agreed to lose is what they saw: new commits or more changes since are not part of it
            let unseen = row.local_files.iter().any(|file| !wanted.local_files.contains(file)) || (row.unread && !wanted.unread);
            let changed = !row.merged && (row.head != wanted.head || row.dirty.0 > wanted.dirty.0 || unseen);
            if row.in_use || changed || session.as_ref().is_some_and(|session| is_busy(&session.snapshot()) || session.is_preparing()) {
                failed.push(name);
                continue;
            }
            let removed = match session {
                Some(session) => self.leave_worktree(&session, BranchNews::Cleaned).await,
                None => {
                    if let Some(folder) = row.folder.as_deref().filter(|_| !row.claude) {
                        self.archive_worktree(Path::new(&root), Path::new(folder), &row.branch).await;
                    }
                    drop_branch(Path::new(&root), &row.branch, row.folder.as_deref().map(Path::new), None).await.map_err(|error| error.0)
                }
            };
            if let Err(error) = removed {
                self.deps.log(&format!("cannot clean {name}: {error}"));
                failed.push(name);
            }
        }
        Ok(failed)
    }
}
