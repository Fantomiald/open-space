//! What git says each session's folder holds that is not committed or not pushed. Never read in a folder that was not
//! trusted: its git config could run code.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use futures_util::future::join_all;
use shared::types::SessionState;
use tokio::task::spawn_local;

use crate::sessions::manager::SessionManager;

const GIT_READS_AT_ONCE: usize = 2;

impl SessionManager {
    /// Looks again at the session's folder, in the background.
    pub(crate) fn refresh_git(&self, id: &str) {
        let Some(info) = self.get(id).map(|session| session.snapshot()) else { return };
        if info.untrusted == Some(true) {
            return;
        }
        spawn_local(self.read_git_for(info.cwd, vec![info.id]));
    }

    /// Reads a folder for the sessions that work in it. The latest read of each one wins, whenever it ends.
    fn read_git_for(&self, cwd: String, ids: Vec<String>) -> impl Future<Output = ()> + use<> {
        let reads: Vec<(String, u64)> = {
            let mut state = self.state.borrow_mut();
            ids.into_iter()
                .map(|id| {
                    let read = state.git_reads.entry(id.clone()).or_default();
                    *read += 1;
                    let read = *read;
                    (id, read)
                })
                .collect()
        };
        let asked = self.deps.read_git(cwd.into());
        let manager = self.this.clone();
        async move {
            let git = asked.await;
            let Some(manager) = manager.upgrade() else { return };
            for (id, read) in reads {
                if manager.state.borrow().git_reads.get(&id) == Some(&read)
                    && let Some(session) = manager.get(&id)
                {
                    session.set_git(git.clone());
                }
            }
        }
    }

    /// The folders of the sessions open now, at the start: a few at a time. They are listed at the call, not when the
    /// future first runs: a session made meanwhile reads its own folder.
    pub(crate) fn refresh_open_git(self: &Rc<Self>) -> impl Future<Output = ()> + use<> {
        let mut folders: Vec<(String, Vec<String>)> = Vec::new();
        for info in self.list() {
            if info.untrusted == Some(true) || info.state == SessionState::Closed {
                continue;
            }
            match folders.iter_mut().find(|(cwd, _)| *cwd == info.cwd) {
                Some((_, ids)) => ids.push(info.id),
                None => folders.push((info.cwd, vec![info.id])),
            }
        }
        let manager = self.clone();
        async move {
            let queue = RefCell::new(VecDeque::from(folders));
            let work = || async {
                loop {
                    let next = queue.borrow_mut().pop_front();
                    let Some((cwd, ids)) = next else { break };
                    manager.read_git_for(cwd, ids).await;
                }
            };
            join_all((0..GIT_READS_AT_ONCE).map(|_| work())).await;
        }
    }
}
