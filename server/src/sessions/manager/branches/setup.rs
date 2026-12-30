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
        let (stop, stopped) = watch::channel(false);
        let (over, is_over) = watch::channel(false);
        self.state.borrow_mut().setups.insert(worktree.root.clone(), Setup { stop, over: is_over });
        let (manager, session) = (self.rc(), session.clone());
        spawn_local(async move {
            let failure = manager.run_project_script(Script::Setup, Path::new(&worktree.main_root), Path::new(&worktree.root), &worktree.branch, Some(stopped)).await;
            let setup = manager.state.borrow_mut().setups.remove(&worktree.root);
            let was_stopped = setup.is_none_or(|setup| *setup.stop.borrow());
            over.send_replace(true);
            let now = session.snapshot().worktree.filter(|now| now.root == worktree.root && manager.holds(&session));
            if let Some(now) = now {
                session.set_worktree(Some(WorktreeInfo { setting_up: false, ..now }));
                if !was_stopped {
                    session.announce(OfficeEvent::Note { text: failure.map_or_else(|| st().worktree.setup_done.to_owned(), |failure| (st().worktree.setup_failed)(&failure)) });
                    manager.refresh_branch(&session.id()).await;
                }
            }
        });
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
