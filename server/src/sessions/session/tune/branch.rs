//! Where the session works: what git and the forge say of it, its worktree, a move to another folder.

use std::path::Path;

use serde_json::json;
use shared::types::{GitPending, Num, PullRequestLink, WorktreeInfo};
use tokio::task::spawn_local;

use super::{GRACE_STOP, request};
use crate::claude::process::asked_tools;
use crate::git::worktrees::checkout_home;
use crate::i18n::st;
use crate::sessions::session::{Session, StopReason};

impl Session {
    /// What git says its folder holds, None: nothing; published only when it changes.
    pub fn set_git(&self, git: Option<GitPending>) {
        if git == self.get().info.git {
            return;
        }
        self.set().info.git = git;
        self.publish();
    }

    /// The pull requests linked to it. Published when something else than when they were last read changed; a read that found
    /// nothing new is kept without a word, and goes with the next publish.
    pub fn set_pull_requests(&self, links: Vec<PullRequestLink>) {
        let shown = |links: &[PullRequestLink]| links.iter().map(|link| PullRequestLink { checked_at: Num(0.0), ..link.clone() }).collect::<Vec<_>>();
        let changed = shown(&links) != shown(self.get().info.pull_requests.as_deref().unwrap_or_default());
        self.set().info.pull_requests = (!links.is_empty()).then_some(links);
        if changed {
            self.publish();
        }
    }

    /// While on, a push from the session's shell asks the user, whatever its mode (flag settings reach the running process).
    pub fn hold_pushes(&self, on: bool) {
        if std::mem::replace(&mut self.set().pushes_held, on) == on || self.get().info.provider.is_some() {
            return;
        }
        let Some(process) = self.live() else { return };
        let session = self.this.clone();
        spawn_local(async move {
            let settings = json!({ "subtype": "apply_flag_settings", "settings": { "permissions": { "ask": asked_tools(on) } } });
            // refused: the next process takes it, started once the turn is over
            if process.control(request(settings)).await.is_err()
                && let Some(session) = session.upgrade()
            {
                session.set().release_after_turn = Some(st().sessions.stopped.agent_mode);
            }
        });
    }

    /// Its worktree's state changed (what the branch holds, a merge under way), or it has none any more.
    pub fn set_worktree(&self, worktree: Option<WorktreeInfo>) {
        self.set().info.worktree = worktree;
        self.publish();
    }

    /// Moves the session to another folder (into its worktree, or back to the main checkout), its process stopped first (see
    /// stop_for_move): its conversation goes on there, and is told where it now is with the next message.
    pub fn relocate(&self, cwd: &str, worktree: Option<WorktreeInfo>) -> Result<(), String> {
        if self.alive() {
            return Err(st().sessions.closing.to_owned());
        }
        let checkout = checkout_home(Path::new(cwd)).map(|folder| folder.to_string_lossy().into_owned()).or_else(|| self.deps.project_home(cwd));
        {
            let mut inner = self.set();
            // a conversation started before worktrees was never told where it works: from now on it is
            if inner.info.resumable || inner.info.fork_of.is_some() {
                let before = inner.info.cwd.clone();
                inner.info.told_place.get_or_insert(before);
            }
            inner.info.cwd = cwd.to_owned();
            // its checkpoints are of the folder it leaves: none is offered any more
            inner.info.checkpoint_from = None;
            inner.info.rewound = None;
            inner.info.versions = None;
            inner.info.worktree = worktree;
            inner.checkout = checkout;
        }
        self.publish();
        Ok(())
    }

    /// Stops the process (and Remote Control, the "!" commands) without closing the session: it waits, and its next message
    /// starts one again.
    pub async fn stop_for_move(&self, note: &str) {
        // Remote Control may refuse to be turned off: the process goes anyway
        let (_, ()) = futures_util::future::join(self.set_remote(false), self.stop_shells()).await;
        self.clear_idle_timer();
        if let Some(stopping) = self.stop_process(StopReason::Idle, note, None, GRACE_STOP) {
            stopping.await;
        }
    }
}
