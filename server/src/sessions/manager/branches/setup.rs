//! The project's setup script in a worktree just made: the session works meanwhile, and its thread tells how it went.

use std::path::Path;
use std::rc::Rc;

use shared::types::{OfficeEvent, WorktreeInfo};
use tokio::sync::watch;
use tokio::task::spawn_local;

use super::chosen::Script;
use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

/// A script under way: what stops it, and what says it is over.
pub(in crate::sessions::manager) struct Setup {
    stop: watch::Sender<bool>,
    over: watch::Receiver<bool>,
}

impl SessionManager {
    pub(super) fn set_up(&self, session: &Rc<Session>, worktree: WorktreeInfo, command: String) {
        let first: String = command.lines().next().unwrap_or_default().chars().take(80).collect();
        session.announce(OfficeEvent::Note { text: (st().worktree.setting_up)(&first) });
        let (stopped, over) = self.begin_script(&worktree.root);
        let (manager, session) = (self.rc(), session.clone());
        spawn_local(async move {
            let failure = manager.run_project_script(Script::Setup, Path::new(&worktree.main_root), Path::new(&worktree.root), &worktree.branch, Some(stopped)).await;
            let was_stopped = manager.end_script(&worktree.root, over);
            let now = session.snapshot().worktree.filter(|now| now.root == worktree.root && manager.holds(&session));
            if let Some(now) = now {
                session.set_worktree(Some(WorktreeInfo { setting_up: false, ..now }));
                if !was_stopped {
                    session.announce(OfficeEvent::Note { text: failure.map_or_else(|| st().worktree.setup_done.to_owned(), |failure| (st().worktree.setup_failed)(&failure)) });
                    manager.refresh_branch(&session.id()).await;
                }
            }
            manager.wake_queues();
        });
    }

    /// A script starts in the worktree `root` (its setup, its check): `stop_setup` stops it and waits for `end_script`.
    pub(super) fn begin_script(&self, root: &str) -> (watch::Receiver<bool>, watch::Sender<bool>) {
        let (stop, stopped) = watch::channel(false);
        let (over, is_over) = watch::channel(false);
        self.state.borrow_mut().setups.insert(root.to_owned(), Setup { stop, over: is_over });
        (stopped, over)
    }

    /// It ended; true when it had been asked to stop.
    pub(super) fn end_script(&self, root: &str, over: watch::Sender<bool>) -> bool {
        let setup = self.state.borrow_mut().setups.remove(root);
        over.send_replace(true);
        setup.is_none_or(|setup| *setup.stop.borrow())
    }

    /// Asks the script of a worktree to stop, without waiting for it.
    pub(super) fn signal_stop(&self, root: &str) {
        if let Some(setup) = self.state.borrow().setups.get(root) {
            setup.stop.send_replace(true);
        }
    }

    /// Stops the setup script of a worktree about to go, or to be merged, and waits for its end.
    pub(super) async fn stop_setup(&self, root: &str) {
        let over = self.state.borrow().setups.get(root).map(|setup| {
            setup.stop.send_replace(true);
            setup.over.clone()
        });
        if let Some(mut over) = over {
            // its sender gone is an end too
            let _ = over.wait_for(|over| *over).await;
        }
    }

    pub(crate) async fn stop_setups(&self) {
        let roots: Vec<String> = self.state.borrow().setups.keys().cloned().collect();
        for root in roots {
            self.stop_setup(&root).await;
        }
    }
}
