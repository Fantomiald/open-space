//! A session closed, or removed for good.

use std::time::SystemTime;

use futures_util::FutureExt;
use shared::types::{ForgetBranch, OwnMessage};

use crate::files::guard::uploads::set_modified;
use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::store::log::switched_off_folder;

impl SessionManager {
    pub async fn close(&self, id: &str) -> Result<(), String> {
        let session = self.session(id)?;
        if let Some(workers) = self.workers() {
            workers.stop_session(id);
        }
        self.leave_if_working(&session);
        session.close(None).await;
        self.wake_queues();
        Ok(())
    }

    /// Removes a session (closed first if it runs) and its log; Claude Code's own transcript is not touched. One on a
    /// branch of its own never loses its work silently: `branch` says what becomes of it (merged first, kept without its
    /// folder, thrown away); without a word, a branch with work is kept, one without is removed. When its branch cannot
    /// be put away safely, nothing is removed and the session stays (the error says why).
    pub async fn forget(&self, id: &str, branch: Option<ForgetBranch>) -> Result<(), String> {
        let session = self.session(id)?;
        if let Some(workers) = self.workers() {
            workers.stop_session(id);
        }
        if let Some(secrets) = self.deps.secrets() {
            secrets.let_go(id);
        }
        let worktree = session.snapshot().worktree;
        if worktree.is_some() && branch == Some(ForgetBranch::Merge) {
            return self.merge_branch(id, true).boxed_local().await;
        }
        if worktree.is_some() {
            if session.is_preparing() {
                return Err((st().worktree.wait_turn)(&session.snapshot().name));
            }
            // nothing may start in the worktree while it is put away
            session.hold();
        }
        if session.alive() {
            session.clone().close(None).await;
        } else {
            session.stop_shells().await;
        }
        if let Some(worktree) = &worktree
            && let Err(error) = self.switch_off_branch(&session, worktree, branch == Some(ForgetBranch::Discard)).await
        {
            session.finish_preparing(false);
            self.wake_queues();
            return Err(error);
        }
        self.leave_run(&session);
        self.close_aside(id);
        self.drop_checkpoints_of(session.snapshot());
        let log = {
            let mut state = self.state.borrow_mut();
            state.sessions.remove(id);
            state.limit_questions.drop_session(id);
            state.launched_browsers.remove(id);
            state.shared_notes.remove(id);
            state.launched_accounts.remove(id);
            state.switching_browsers.remove(id);
            state.relaunch_requests.remove(id);
            state.awaiting_tag.remove(id);
            state.result_tries.remove(id);
            state.agent_spent.remove(id);
            state.git_reads.remove(id);
            state.logs.remove(id)
        };
        if let Some(log) = log {
            log.close();
        }
        // its thread is kept aside under its conversation's id, to come back if it is resumed (create)
        let off = switched_off_folder(&self.logs_dir);
        let file = self.logs_dir.join(format!("{id}.jsonl"));
        let conversation = session.conversation_id();
        if let Err(error) = set_modified(&file, SystemTime::now())
            && error.kind() != std::io::ErrorKind::NotFound
        {
            self.deps.log(&format!("cannot date the thread of {id}: {error}"));
        }
        if tokio::fs::create_dir_all(&off).await.is_err() || tokio::fs::rename(&file, off.join(format!("{conversation}.jsonl"))).await.is_err() {
            let _ = tokio::fs::remove_file(&file).await;
        }
        let info = session.snapshot();
        let kept = self.state.borrow_mut().conversation_tags.set(&conversation, info.tags.as_deref().unwrap_or_default(), info.title.as_deref());
        if let Err(error) = kept {
            self.deps.log(&format!("cannot keep the tags of a conversation: {error}"));
        }
        self.tell(OwnMessage::Forgotten { session_id: id.to_owned() });
        self.wake_queues();
        self.save();
        self.sweep();
        Ok(())
    }
}
