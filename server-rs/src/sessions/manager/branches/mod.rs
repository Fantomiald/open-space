//! Branches of the sessions: merge, clean.
//!
//! Not carried yet: until it is, no worktree is made nor put away, and a session that has one is not removed.

use std::path::PathBuf;

use shared::types::{FolderRepo, OfficeEvent, WorktreeInfo};

use super::SessionManager;
use crate::i18n::st;
use crate::sessions::session::{Session, TurnEnd};

impl SessionManager {
    pub(crate) async fn check_worktrees(&self) {}

    pub(crate) fn turn_ended_on_branch(&self, _id: &str, _how: TurnEnd) {}

    pub(crate) async fn merge_branch(&self, id: &str, _then_off: bool) -> Result<(), String> {
        let name = self.session(id)?.snapshot().name;
        Err((st().worktree.put_away_failed)(&name, st().worktree.not_repo))
    }

    /// Nothing is removed: the session and its work stay.
    pub(crate) async fn switch_off_branch(&self, session: &Session, _worktree: &WorktreeInfo, _discard: bool) -> Result<(), String> {
        Err((st().worktree.put_away_failed)(&session.snapshot().name, st().worktree.not_repo))
    }

    /// As a worktree that could not be made: the session stays in the main folder, its message queued.
    fn no_worktree(&self, id: &str) {
        let Some(session) = self.get(id) else { return };
        let folder = session.snapshot().cwd;
        let folder = folder.rsplit(['/', '\\']).next().unwrap_or_default();
        session.announce(OfficeEvent::Note { text: (st().worktree.prepare_failed)(st().worktree.not_repo, folder) });
        session.finish_preparing(false);
    }

    pub(crate) async fn prepare_worktree(&self, id: &str, _cwd: &str, _repo: Option<FolderRepo>, _base: Option<String>, _about: &str) {
        self.no_worktree(id);
    }

    pub(crate) async fn revive_worktree(&self, id: &str, _repo: FolderRepo, _branch: &str, _base: Option<String>) {
        self.no_worktree(id);
    }

    pub(crate) async fn borrow_worktree(&self, id: &str, _repo: FolderRepo, _root: PathBuf, _branch: &str, _base: Option<String>) {
        self.no_worktree(id);
    }
}
