//! A session's branch brought into its base, and the two other things asked from its card between turns.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::types::{BranchNews, MergeProblem, MergeState, Num, OfficeEvent, WorktreeInfo};
use tokio::task::spawn_local;

use super::check_free;
use crate::git::worktrees::rebase::put_back_left;
use crate::git::worktrees::starts::BaseRefs;
use crate::git::worktrees::{Landing, branch_status, land_branch};
use crate::i18n::{Merge, PullRequest, st};
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

fn moved(worktree: &WorktreeInfo, behind: Option<Num>) -> OfficeEvent {
    OfficeEvent::Branch { what: BranchNews::Moved, branch: worktree.branch.clone(), base: worktree.base.clone(), behind: behind.filter(|behind| behind.0 > 0.0) }
}

impl SessionManager {
    /// Merges an isolated session's branch into its base: the session is asked to squash its work into one commit, catch
    /// up with the base and settle the conflicts; at the end of that turn Snowkite checks and fast-forwards the base
    /// (`complete_merge`). `then_off`: switched off once merged.
    pub async fn merge_branch(&self, id: &str, then_off: bool) -> Result<(), String> {
        let (session, worktree) = self.isolated(id)?;
        check_free(&session)?;
        put_back_left(Path::new(&worktree.root), &worktree.branch).await.map_err(|error| error.0)?;
        let status = branch_status(&PathBuf::from(&worktree.root), &worktree.base).await.map_err(|error| error.0)?;
        let (tip, bases) = BaseRefs::of(Path::new(&worktree.root), &worktree.base).await.named();
        // read again: another click (another tab) may have asked meanwhile
        check_free(&session)?;
        let now = session.snapshot().worktree.filter(|now| now.root == worktree.root).ok_or_else(|| st().worktree.not_isolated.to_owned())?;
        if status.ahead.0 == 0.0 && status.dirty.0 == 0.0 {
            if then_off {
                return self.forget(id, None).await;
            }
            // nothing left to merge (a merge cut by a restart after the base moved): a failed card goes
            session.set_worktree(Some(WorktreeInfo { status: Some(status), merge: None, ..now }));
            return Err(st().worktree.nothing_to_merge.to_owned());
        }
        let behind = status.behind;
        session.set_worktree(Some(WorktreeInfo { status: Some(status.clone()), merge: Some(MergeState::Asked { retried: false, then_off }), ..now.clone() }));
        let prompt = (st().prompt.merge)(Merge { branch: &worktree.branch, base: &worktree.base, tip: &tip, bases: &bases, root: &worktree.root, main_root: &worktree.main_root });
        if let Err(error) = session.instruct(&prompt, &(st().worktree.merge_bubble)(&worktree.base)) {
            session.set_worktree(Some(WorktreeInfo { status: Some(status), ..now }));
            return Err(error);
        }
        // after the user's line: the thread reads "merge into main", then why the session catches up first
        if behind.0 > 0.0 {
            session.announce(moved(&worktree, Some(behind)));
        }
        Ok(())
    }

    /// The session did its part of a merge: the checks, then the base moves; a base that moved meanwhile is caught up once
    /// more. Nothing starts in the worktree, nothing else touches the branch, until it is landed and left: the hold is
    /// taken at the call, before anything else is read.
    pub(super) fn complete_merge(&self, session: Rc<Session>, worktree: WorktreeInfo, retried: bool, then_off: bool) {
        if session.is_preparing() {
            return;
        }
        session.hold();
        let manager = self.rc();
        spawn_local(async move { manager.land(session, worktree, retried, then_off).await });
    }

    async fn land(&self, session: Rc<Session>, worktree: WorktreeInfo, retried: bool, then_off: bool) {
        self.stop_setup(&worktree.root).await;
        let worktree = WorktreeInfo { setting_up: false, ..worktree };
        let landing = Landing {
            main_root: PathBuf::from(&worktree.main_root),
            worktree_root: PathBuf::from(&worktree.root),
            branch: worktree.branch.clone(),
            base: worktree.base.clone(),
            checked: None,
        };
        if let Err(problem) = land_branch(landing).await {
            session.finish_preparing(true);
            if problem == MergeProblem::Behind && !retried {
                let status = branch_status(&PathBuf::from(&worktree.root), &worktree.base).await.ok();
                let (tip, _) = BaseRefs::of(Path::new(&worktree.root), &worktree.base).await.named();
                session.announce(moved(&worktree, status.map(|status| status.behind)));
                session.set_worktree(Some(WorktreeInfo { merge: Some(MergeState::Asked { retried: true, then_off }), ..worktree.clone() }));
                if session.instruct(&(st().prompt.catch_up)(&worktree.base, &tip), &(st().worktree.catch_up_bubble)(&worktree.base)).is_err() {
                    self.merge_failed(&session, worktree, problem, then_off);
                }
                return;
            }
            self.merge_failed(&session, worktree, problem, then_off);
            return;
        }
        self.landed(&session, then_off, |text| self.merge_failed(&session, worktree, MergeProblem::Git { text }, then_off)).await;
    }

    /// What follows a landing, the session held: it leaves its worktree (`failed` told why when it cannot), what waited
    /// goes, and it is switched off when asked.
    pub(super) async fn landed(&self, session: &Rc<Session>, then_off: bool, failed: impl FnOnce(String)) {
        let left = self.move_out(session, BranchNews::Merged).await;
        let merged = left.is_ok();
        if let Err(text) = left {
            failed(text);
        }
        session.finish_preparing(!then_off);
        let id = session.snapshot().id;
        if merged
            && then_off
            && let Err(error) = self.forget(&id, None).await
        {
            self.deps.log(&format!("cannot switch off {id} once merged: {error}"));
        }
    }

    fn merge_failed(&self, session: &Session, worktree: WorktreeInfo, problem: MergeProblem, then_off: bool) {
        session.set_worktree(Some(WorktreeInfo { merge: Some(MergeState::Failed { problem, then_off, queued: false }), ..worktree }));
        self.look_again(&session.snapshot().id);
    }

    /// Puts a failed merge aside: the card goes back to what the branch holds.
    pub fn dismiss_merge(&self, id: &str) -> Result<(), String> {
        let (session, worktree) = self.isolated(id)?;
        if matches!(worktree.merge, Some(MergeState::Failed { .. })) {
            session.set_worktree(Some(WorktreeInfo { merge: None, ..worktree }));
        }
        Ok(())
    }

    /// Asks an isolated session to push its branch and open a pull request into its base.
    pub fn pull_request(&self, id: &str) -> Result<(), String> {
        let (session, worktree) = self.isolated(id)?;
        check_free(&session)?;
        let prompt = (st().prompt.pull_request)(PullRequest { branch: &worktree.branch, base: &worktree.base, main_root: &worktree.main_root });
        session.instruct(&prompt, &(st().worktree.pr_bubble)(&worktree.base))
    }
}
