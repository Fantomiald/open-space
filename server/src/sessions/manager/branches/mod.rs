//! Branches of the sessions: a branch and a folder of its own for a session, made here and looked at
//! again after each turn; merged in `merge`, put away in `put_away`, tidied in `tidy`, its caches
//! emptied in `leftovers`. The git side is git/worktrees/.

mod chosen;
mod leftovers;
mod merge;
mod put_away;
mod tidy;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::lists::tickets::branch_start;
use shared::types::{FolderCode, FolderRepo, MergeProblem, MergeState, OfficeEvent, SessionInfo, SessionState, WorktreeInfo};
use tokio::task::spawn_local;

use super::SessionManager;
use crate::files::guard::trust::folder_code;
use crate::git::worktrees::{
    BranchNote, CopyResult, NewBranch, branch_status, can_open_pull_request, copy_included, create_worktree, delete_branch, local_files, move_conversation, recreate_worktree,
    remove_worktree,
};
use crate::i18n::st;
use crate::sessions::session::{Session, TurnEnd};
use crate::sessions::store::conversations::import_conversation;

/// What a folder would run, to tell whether two folders run the same.
fn code_of(folder: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let FolderCode { hooks, mcp_servers, settings, .. } = folder_code(Path::new(folder));
    (hooks, mcp_servers, settings)
}

fn last_name(folder: &str) -> String {
    Path::new(folder).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A pull request can be opened from this repository: it has a remote, and `gh` is there.
async fn can_pr(main_root: &str) -> Option<bool> {
    let search = std::env::var("PATH").unwrap_or_default();
    can_open_pull_request(Path::new(main_root), &search).await.then_some(true)
}

/// At work, its folder being made or moved, or a merge under way: what touches its branch waits.
fn is_busy(info: &SessionInfo) -> bool {
    matches!(info.state, SessionState::Starting | SessionState::Work | SessionState::Perm) || info.background.is_some()
}

fn check_free(session: &Session) -> Result<(), String> {
    let info = session.snapshot();
    let asked = matches!(info.worktree.as_ref().and_then(|worktree| worktree.merge.as_ref()), Some(MergeState::Asked { .. }));
    if is_busy(&info) || session.is_preparing() || asked {
        return Err((st().worktree.wait_turn)(&info.name));
    }
    Ok(())
}

impl SessionManager {
    fn isolated(&self, id: &str) -> Result<(Rc<Session>, WorktreeInfo), String> {
        let session = self.session(id)?;
        let worktree = session.snapshot().worktree.ok_or_else(|| st().worktree.not_isolated.to_owned())?;
        Ok((session, worktree))
    }

    /// False once it was switched off: what was under way for it stops there.
    fn holds(&self, session: &Rc<Session>) -> bool {
        self.get(&session.snapshot().id).is_some_and(|there| Rc::ptr_eq(&there, session))
    }

    /// Moves the transcripts of the Claude Code conversations a session has written (its own id, and the one it goes on
    /// with after a /clear) from where they are kept for one folder to where they are for another.
    async fn move_transcripts(&self, info: &SessionInfo, from: &str, to: &str) {
        let ids = [info.id.as_str(), info.conversation_id.as_deref().unwrap_or(&info.id)];
        if let Err(error) = move_conversation(from, to, &ids, &self.deps.home()).await {
            self.deps.log(&format!("cannot move the conversation of {}: {error}", info.name));
        }
    }

    // ── making one ──
    /// Makes the worktree of a new isolated session, then lets its first message go; on failure it stays in the main
    /// checkout, its message queued.
    pub(crate) async fn prepare_worktree(&self, id: &str, cwd: &str, repo: Option<FolderRepo>, base: Option<String>, about: &str) {
        let Some(session) = self.get(id) else { return };
        if let Err(error) = self.new_branch(&session, repo, base, about).await {
            self.not_made(&session, &error, cwd);
        }
    }

    async fn new_branch(&self, session: &Rc<Session>, repo: Option<FolderRepo>, asked: Option<String>, about: &str) -> Result<(), String> {
        let repo = repo.ok_or_else(|| st().worktree.not_repo.to_owned())?;
        self.check_repo_allowed(&repo)?;
        let base = asked.filter(|base| !base.is_empty()).unwrap_or_else(|| repo.branch.clone());
        if base.is_empty() {
            return Err(if repo.branches.is_empty() { st().worktree.no_commit } else { st().worktree.no_base }.to_owned());
        }
        if !repo.branches.contains(&base) {
            return Err((st().worktree.unknown_base)(&base));
        }
        let info = session.snapshot();
        let tag = info.tags.as_ref().and_then(|tags| tags.first()).filter(|tag| !tag.is_empty());
        let note = BranchNote { name: Some(info.name.clone()), sub: Some(repo.sub.clone()), conversation: Some(info.id.clone()), ..BranchNote::default() };
        let chosen = self.deps.worktree_choices();
        let about = tag.map_or(about, String::as_str);
        let about = info.ticket.as_ref().map(|ticket| ticket.title.as_str()).filter(|title| !title.is_empty()).unwrap_or(about);
        let prefix = format!("{}{}", chosen.prefix, info.ticket.as_ref().map(branch_start).unwrap_or_default());
        let new = NewBranch { main_root: Path::new(&repo.root), name: &info.name, about, base: &base, note, prefix: &prefix, folder: &chosen.folder };
        let made = create_worktree(new).await.map_err(|error| error.0)?;
        let root = made.root.to_string_lossy().into_owned();
        let worktree = WorktreeInfo { branch: made.branch, base, root, main_root: repo.root, home: info.cwd, status: None, can_pr: None, borrowed: false, merge: None };
        self.settle_worktree(session, worktree, &repo.sub).await
    }

    /// A kept branch resumed: its worktree again, and the conversation moved there.
    pub(crate) async fn revive_worktree(&self, id: &str, repo: FolderRepo, folder: Option<PathBuf>, branch: &str, base: Option<String>) {
        let Some(session) = self.get(id) else { return };
        let home = session.snapshot().cwd;
        let revived = async {
            self.check_repo_allowed(&repo)?;
            let root = match folder {
                Some(folder) => folder,
                None => {
                    let made = recreate_worktree(Path::new(&repo.root), branch, &self.deps.worktree_choices().folder).await.map_err(|error| error.0)?;
                    session.announce(OfficeEvent::Note { text: (st().worktree.revived)(branch) });
                    made
                }
            };
            let base = base.filter(|base| !base.is_empty()).unwrap_or_else(|| repo.branch.clone());
            let root = root.to_string_lossy().into_owned();
            let worktree =
                WorktreeInfo { branch: branch.to_owned(), base, root, main_root: repo.root.clone(), home: home.clone(), status: None, can_pr: None, borrowed: false, merge: None };
            self.settle_worktree(&session, worktree, &repo.sub).await
        };
        if let Err(error) = revived.await {
            self.not_made(&session, &error, &home);
        }
    }

    /// A Claude Desktop conversation goes on in its own worktree, put away like one of Snowkite's (merged, kept, thrown
    /// away): the page says first that it goes from Desktop too.
    pub(crate) async fn borrow_worktree(&self, id: &str, repo: FolderRepo, root: PathBuf, branch: &str, base: Option<String>) {
        let Some(session) = self.get(id) else { return };
        let info = session.snapshot();
        let borrowed = async {
            self.check_repo_allowed(&repo)?;
            session.announce(OfficeEvent::Note { text: (st().worktree.borrowed)(branch) });
            let base = base.filter(|base| !base.is_empty()).or_else(|| Some(repo.branch.clone()).filter(|base| !base.is_empty())).unwrap_or_else(|| branch.to_owned());
            let root = root.to_string_lossy().into_owned();
            let worktree = WorktreeInfo {
                branch: branch.to_owned(),
                base,
                root,
                main_root: repo.root.clone(),
                home: info.cwd.clone(),
                status: None,
                can_pr: None,
                borrowed: true,
                merge: None,
            };
            self.settle_worktree(&session, worktree, &repo.sub).await
        };
        if let Err(error) = borrowed.await {
            // it goes on in the main folder, where --resume needs its transcripts
            if let Err(error) = import_conversation(&info.cwd, &info.id, &self.deps.home()).await {
                self.deps.log(&format!("cannot copy the conversation {}: {error}", info.id));
            }
            self.not_made(&session, &error, &info.cwd);
        }
    }

    fn not_made(&self, session: &Rc<Session>, error: &str, folder: &str) {
        if self.holds(session) {
            session.announce(OfficeEvent::Note { text: (st().worktree.prepare_failed)(error, &last_name(folder)) });
            session.finish_preparing(false);
        }
    }

    /// A worktree goes where the repository is: outside the allowed folders, no process could start there.
    fn check_repo_allowed(&self, repo: &FolderRepo) -> Result<(), String> {
        self.allowed(&repo.root).map(drop).ok_or_else(|| (st().worktree.outside_roots)(&repo.root))
    }

    pub(super) async fn has_local_files(&self, root: &Path) -> bool {
        root.exists() && local_files(root).await.map_or(true, |files| !files.is_empty())
    }

    /// The worktree of a session switched off while it was made: the folder goes, and the branch too when it holds nothing
    /// of its own. Another tool's is left as it is.
    async fn take_back(&self, worktree: &WorktreeInfo) {
        if worktree.borrowed {
            return;
        }
        let (main_root, root) = (Path::new(&worktree.main_root), Path::new(&worktree.root));
        if self.has_local_files(root).await {
            return;
        }
        if let Err(error) = remove_worktree(main_root, root, false).await {
            self.deps.log(&format!("cannot remove the worktree {}: {}", worktree.root, error.0));
        }
        if let Err(error) = delete_branch(main_root, &worktree.branch, Some(&worktree.base)).await {
            self.deps.log(&format!("cannot delete the branch {}: {}", worktree.branch, error.0));
        }
    }

    /// The worktree is there: what git does not carry is copied, the session moves in (`sub`: to the folder it was in),
    /// and its queue leaves. A borrowed one has what it needs and keeps its conversation where it is.
    async fn settle_worktree(&self, session: &Rc<Session>, mut worktree: WorktreeInfo, sub: &str) -> Result<(), String> {
        let root = PathBuf::from(&worktree.root);
        let copied = if worktree.borrowed {
            CopyResult { copied: 0, failed: 0 }
        } else {
            copy_included(Path::new(&worktree.main_root), &root).await.unwrap_or(CopyResult { copied: 0, failed: 1 })
        };
        worktree.can_pr = can_pr(&worktree.main_root).await;
        if !self.holds(session) {
            self.take_back(&worktree).await;
            return Ok(());
        }
        if copied.failed > 0 {
            session.announce(OfficeEvent::Note { text: st().worktree.not_copied.to_owned() });
        }
        if !worktree.borrowed && !self.set_up(session, &worktree).await {
            self.take_back(&worktree).await;
            return Ok(());
        }
        let inside = if sub.is_empty() { root.clone() } else { root.join(sub) };
        let cwd = if inside.exists() { inside } else { root }.to_string_lossy().into_owned();
        // the user agreed to what the main folder runs (trust.rs), not to hooks, MCP servers or settings only the branch has
        let info = session.snapshot();
        if info.untrusted != Some(true) && !self.folder_trusted(&cwd) && code_of(&cwd) != code_of(&worktree.home) {
            session.restrict();
            session.announce(OfficeEvent::Note { text: st().worktree.restricted.to_owned() });
        }
        // a conversation that goes on (resumed) is looked for by its folder: its transcripts follow it
        if info.resumable && !worktree.borrowed {
            self.move_transcripts(&info, &info.cwd, &cwd).await;
            if !self.holds(session) {
                self.move_transcripts(&info, &cwd, &info.cwd).await;
                self.take_back(&worktree).await;
                return Ok(());
            }
        }
        session.relocate(&cwd, Some(worktree))?;
        session.finish_preparing(true);
        let info = session.snapshot();
        if self.state.borrow().folder_commands.get(&info.cwd).is_none() {
            self.probe_folder(&info.cwd, info.untrusted == Some(true));
        }
        self.refresh_branch(&info.id).await;
        Ok(())
    }

    // ── looking again ──
    /// Looks at what an isolated session's branch holds again (after each turn, after a change), for its card.
    pub async fn refresh_branch(&self, id: &str) {
        let Some((session, worktree)) = self.get(id).and_then(|session| session.snapshot().worktree.map(|worktree| (session, worktree))) else { return };
        // its folder removed by hand while Snowkite runs: back to the main checkout, as at startup
        if self.rehome(&session).await {
            return;
        }
        let status = branch_status(Path::new(&worktree.root), &worktree.base).await.ok();
        // a remote may have been added since
        let can_pr = can_pr(&worktree.main_root).await;
        // read again: a merge may have started or ended meanwhile
        let now = session.snapshot().worktree.filter(|now| now.root == worktree.root && self.holds(&session));
        if let (Some(status), Some(now)) = (status, now) {
            session.set_worktree(Some(WorktreeInfo { status: Some(status), can_pr, ..now }));
        }
    }

    /// A session whose worktree was removed while Snowkite was not running (by hand, by another tool) goes back to the main
    /// checkout, with its conversation, and says so.
    pub(crate) async fn check_worktrees(&self) {
        for session in self.all() {
            self.rehome(&session).await;
        }
    }

    /// An isolated session whose worktree's folder is gone goes back to the main checkout (true when it did).
    async fn rehome(&self, session: &Rc<Session>) -> bool {
        let info = session.snapshot();
        let Some(worktree) = &info.worktree else { return false };
        if Path::new(&worktree.root).exists() || session.alive() || session.is_preparing() {
            return false;
        }
        self.move_transcripts(&info, &info.cwd, &worktree.home).await;
        // looked at twice at once (the end of a turn and the page), or switched off meanwhile
        if !self.holds(session) || session.snapshot().worktree.is_none_or(|now| now.root != worktree.root) {
            return true;
        }
        if session.relocate(&worktree.home, None).is_err() {
            return false;
        }
        session.announce(OfficeEvent::Note { text: (st().worktree.folder_gone)(&worktree.branch, &last_name(&worktree.home)) });
        true
    }

    fn look_again(&self, id: &str) {
        let (manager, id) = (self.rc(), id.to_owned());
        spawn_local(async move { manager.refresh_branch(&id).await });
    }

    /// A turn of an isolated session is over: the merge it was asked for is checked and done, or its branch looked at
    /// again.
    pub(crate) fn turn_ended_on_branch(&self, id: &str, how: TurnEnd) {
        let Some(session) = self.get(id) else { return };
        let Some(worktree) = session.snapshot().worktree else { return };
        if let Some(MergeState::Asked { retried, then_off }) = worktree.merge {
            if how == TurnEnd::Done {
                self.complete_merge(session, worktree, retried, then_off);
                return;
            }
            // stopped by the user: no merge, the card comes back; ended on an error or gone: the card says so, with Try again
            let merge = (how != TurnEnd::Interrupted).then_some(MergeState::Failed { problem: MergeProblem::Stopped, then_off });
            session.set_worktree(Some(WorktreeInfo { merge, ..worktree }));
        }
        self.look_again(id);
    }
}
