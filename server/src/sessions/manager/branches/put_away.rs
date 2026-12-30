//! A session leaving its worktree: merged, thrown away, cleaned, or switched off. Work is never lost without a word.

use std::path::Path;

use shared::types::{BranchNews, OfficeEvent, OwnMessage, ToastKind, WorktreeInfo};

use super::check_free;
use crate::git::worktrees::{
    BranchNote, branch_status, check_on_branch, commit_work, delete_branch, delete_made_branch, drop_branch, forget_conversation, local_files, remove_worktree, set_branch_note,
};
use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

impl SessionManager {
    /// Throws an isolated session's branch away, with its folder: the session goes on in the main checkout.
    pub async fn discard_branch(&self, id: &str) -> Result<(), String> {
        let (session, _) = self.isolated(id)?;
        check_free(&session)?;
        self.leave_worktree(&session, BranchNews::Discarded).await
    }

    /// `move_out`, with nothing starting in the worktree meanwhile, and nothing else touching the branch.
    pub(super) async fn leave_worktree(&self, session: &Session, what: BranchNews) -> Result<(), String> {
        if session.is_preparing() {
            return Err((st().worktree.wait_turn)(&session.snapshot().name));
        }
        session.hold();
        let left = self.move_out(session, what).await;
        session.finish_preparing(true);
        left
    }

    /// An isolated session leaves its worktree for the main checkout, its process stopped first: merged (the folder
    /// removed, the branch deleted only when all of it is in the base), thrown away or cleaned (removed whatever they
    /// hold). Once the folder is gone, the session moves home whatever else fails; its conversation's transcripts move
    /// with it.
    pub(super) async fn move_out(&self, session: &Session, what: BranchNews) -> Result<(), String> {
        let info = session.snapshot();
        let Some(worktree) = &info.worktree else { return Ok(()) };
        let WorktreeInfo { branch, base, root, main_root, home, .. } = worktree;
        let main_root = Path::new(main_root);
        let merged = what == BranchNews::Merged;
        session.stop_for_move(st().sessions.stopped.moved).await;
        self.stop_setup(root).await;
        let stays = worktree.own && merged;
        if !worktree.borrowed && !stays {
            self.archive_worktree(main_root, Path::new(root), branch).await;
        }
        let mut kept = if merged && !stays { self.kept_for_local_files(Path::new(root)).await } else { None };
        if kept.is_none()
            && !stays
            && let Err(error) = remove_worktree(main_root, Path::new(root), !merged).await
        {
            if !merged {
                return Err(error.0);
            }
            // its work is in the base already: git may keep the folder (a submodule in it), the merge is done
            kept = Some((st().worktree.folder_not_removed)(root, &error.0));
        }
        if kept.is_some() || stays {
            forget_conversation(main_root, branch).await;
        } else {
            let deleted = if what == BranchNews::Discarded || worktree.borrowed {
                delete_branch(main_root, branch, merged.then_some(base)).await
            } else {
                delete_made_branch(main_root, branch, merged.then_some(base)).await
            };
            match deleted {
                Ok(true) => {}
                Ok(false) => self.deps.log(&format!("kept the branch {branch}: it has commits that are not in {base}")),
                Err(error) => self.deps.log(&format!("cannot delete the branch {branch}: {}", error.0)),
            }
        }
        self.move_transcripts(&info, &info.cwd, home).await;
        session.relocate(home, None)?;
        self.refresh_git(&info.id);
        session.announce(OfficeEvent::Branch { what, branch: branch.clone(), base: base.clone(), behind: None });
        if let Some(text) = kept {
            session.announce(OfficeEvent::Note { text });
        }
        Ok(())
    }

    async fn kept_for_local_files(&self, root: &Path) -> Option<String> {
        let folder = root.to_string_lossy();
        match local_files(root).await {
            Ok(files) if files.is_empty() => None,
            Ok(files) => Some((st().worktree.folder_kept)(&folder, &files)),
            Err(error) => Some((st().worktree.folder_unread)(&folder, &error.0)),
        }
    }

    /// What becomes of a switched off session's branch: thrown away when asked; kept when it holds work (what is left
    /// committed as "wip", the folder removed); else removed. Fails, removing nothing, when that cannot be done safely.
    pub(crate) async fn switch_off_branch(&self, session: &Session, worktree: &WorktreeInfo, discard: bool) -> Result<(), String> {
        let info = session.snapshot();
        let WorktreeInfo { branch, base, root, main_root, home, .. } = worktree;
        let (main_root, root) = (Path::new(main_root), Path::new(root));
        let conversation = info.conversation_id.clone().unwrap_or_else(|| info.id.clone());
        let note = BranchNote { name: Some(info.name.clone()), conversation: Some(conversation), base: Some(base.clone()), ..BranchNote::default() };
        self.stop_setup(&worktree.root).await;
        let put_away = async {
            if worktree.own && !discard {
                // the folder was there before the session: it stays as the session leaves it, and is found again if resumed
                set_branch_note(main_root, branch, &BranchNote { made: Some("no".to_owned()), ..note }).await
            } else if discard {
                self.deps.before_worktree_removal(&info.id);
                if !worktree.borrowed {
                    self.archive_worktree(main_root, root, branch).await;
                }
                drop_branch(main_root, branch, Some(root), None).await
            } else if !root.exists() {
                // its folder went (by hand): what was committed stays on the branch, and git forgets the folder
                set_branch_note(main_root, branch, &note).await?;
                remove_worktree(main_root, root, true).await
            } else {
                // what is not on the branch (a detached HEAD, a rebase under way) would go with the folder
                check_on_branch(root, branch).await?;
                if !worktree.borrowed {
                    self.archive_worktree(main_root, root, branch).await;
                }
                let status = branch_status(root, base).await.ok();
                if let Some(text) = self.kept_for_local_files(root).await {
                    commit_work(root, &info.name).await?;
                    set_branch_note(main_root, branch, &note).await?;
                    session.announce(OfficeEvent::Note { text: text.clone() });
                    self.tell(OwnMessage::Toast { kind: ToastKind::Info, text, r#ref: None, back: None });
                    return Ok(());
                }
                self.deps.before_worktree_removal(&info.id);
                // what cannot be read is kept, rather than lost
                if status.is_none_or(|status| status.ahead.0 > 0.0 || status.dirty.0 > 0.0) {
                    commit_work(root, &info.name).await?;
                    set_branch_note(main_root, branch, &note).await?;
                    remove_worktree(main_root, root, true).await
                } else {
                    drop_branch(main_root, branch, Some(root), Some(base)).await
                }
            }
        };
        if let Err(error) = put_away.await {
            self.deps.log(&format!("cannot put away the branch of {}: {}", info.name, error.0));
            return Err((st().worktree.put_away_failed)(&info.name, &error.0));
        }
        self.move_transcripts(&info, &info.cwd, home).await;
        Ok(())
    }
}
