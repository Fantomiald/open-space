//! What a new isolated session starts from: a base as the remote has it now, a worktree already there, a pull request.

use std::path::Path;
use std::rc::Rc;

use futures_util::future::join3;
use shared::types::{FolderRepo, OfficeEvent, StartPoints, StartWorktree, WorktreeInfo};

use super::Folder;
use crate::git::worktrees::starts::{BaseRefs, base_project, fetch_base, open_pull, remote_branches, usable_worktrees};
use crate::git::worktrees::{BranchNote, branch_notes, folder_repo, is_made};
use crate::i18n::st;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

impl SessionManager {
    /// Whether the user lets Snowkite ask the remote of this repository: its forge is on in the settings.
    async fn may_fetch(&self, main_root: &Path) -> bool {
        self.deps.may_fetch(base_project(main_root).await.as_ref())
    }

    /// The ref a branch from `base` starts at: the remote's copy when it is ahead of the one here.
    pub(super) async fn start_of(&self, session: &Session, repo: &FolderRepo, base: &str) -> Result<String, String> {
        let main_root = Path::new(&repo.root);
        let unchecked = self.may_fetch(main_root).await && !fetch_base(main_root, base).await;
        let refs = BaseRefs::of(main_root, base).await;
        // a session's own branch is no base for another
        if !refs.exists() || (refs.local().is_some() && !repo.branches.iter().any(|branch| branch == base)) {
            return Err((st().worktree.unknown_base)(base));
        }
        if unchecked {
            session.announce(OfficeEvent::Note { text: (st().worktree.base_unchecked)(base) });
        } else if refs.are_apart() {
            session.announce(OfficeEvent::Note { text: (st().worktree.base_apart)(base) });
        }
        Ok(refs.tip().to_owned())
    }

    /// The name of another session that works in this folder.
    pub(super) fn worker_of(&self, root: &Path, except: &Rc<Session>) -> Option<String> {
        let mut others = self.all().into_iter().filter(|other| !Rc::ptr_eq(other, except)).map(|other| other.snapshot());
        others.find(|info| Path::new(&info.cwd).starts_with(root) || info.worktree.as_ref().is_some_and(|worktree| Path::new(&worktree.root) == root)).map(|info| info.name)
    }

    /// A session goes on in a worktree already there. One the user made stays theirs: switching the session off leaves it.
    pub(super) async fn take_worktree(&self, session: &Rc<Session>, repo: FolderRepo, folder: &str) -> Result<(), String> {
        let main_root = Path::new(&repo.root);
        let folder = self.allowed(folder).ok_or_else(|| st().worktree.no_worktree.to_owned())?;
        let found = usable_worktrees(main_root).await.map_err(|error| error.0)?.into_iter().find(|entry| entry.path == Path::new(&folder));
        let branch = found.and_then(|entry| entry.branch).ok_or_else(|| st().worktree.no_worktree.to_owned())?;
        if let Some(name) = self.worker_of(Path::new(&folder), session) {
            return Err((st().worktree.folder_taken)(&name));
        }
        session.announce(OfficeEvent::Note { text: (st().worktree.taken_over)(&branch) });
        self.move_into(session, repo, folder, branch, None).await
    }

    async fn move_into(&self, session: &Rc<Session>, repo: FolderRepo, root: String, branch: String, base: Option<String>) -> Result<(), String> {
        let note = branch_notes(Path::new(&repo.root)).await.into_iter().find(|(noted, _)| *noted == branch).map(|(_, note)| note).unwrap_or_default();
        let own = !is_made(&branch, &note);
        let filled = |base: Option<String>| base.filter(|base| !base.is_empty());
        let base = filled(base).or_else(|| filled(note.base)).or_else(|| filled(Some(repo.branch.clone()))).unwrap_or_else(|| branch.clone());
        let home = session.snapshot().cwd;
        let worktree = WorktreeInfo {
            branch,
            base,
            root,
            main_root: repo.root.clone(),
            home,
            status: None,
            can_pr: None,
            can_check: None,
            borrowed: false,
            own,
            setting_up: false,
            merge: None,
        };
        self.settle_worktree(session, worktree, &repo.sub, Folder::Found).await
    }

    /// A session works on the branch of a pull request, and what it pushes goes back to it.
    pub(super) async fn open_pull_request(&self, session: &Rc<Session>, repo: FolderRepo, number: f64) -> Result<(), String> {
        let main_root = Path::new(&repo.root);
        let pull = self.deps.pull_start(main_root.to_owned(), number).await?;
        let info = session.snapshot();
        let note = BranchNote { name: Some(info.name.clone()), sub: Some(repo.sub.clone()), conversation: Some(info.id.clone()), ..BranchNote::default() };
        let place = open_pull(main_root, &pull, note, &self.deps.worktree_choices().folder).await.map_err(|error| error.0)?;
        let root = place.root.to_string_lossy().into_owned();
        if !place.made
            && let Some(name) = self.worker_of(&place.root, session)
        {
            return Err((st().worktree.folder_taken)(&name));
        }
        session.announce(OfficeEvent::Note { text: (st().worktree.on_pull)(&pull.number.to_string(), &pull.title, &place.branch) });
        self.deps.link_pull(&info.id, &pull.url);
        if !place.made {
            return self.move_into(session, repo, root, place.branch, Some(pull.base)).await;
        }
        let worktree = WorktreeInfo {
            branch: place.branch,
            base: pull.base,
            root,
            main_root: repo.root.clone(),
            home: info.cwd,
            status: None,
            can_pr: None,
            can_check: None,
            borrowed: false,
            own: false,
            setting_up: false,
            merge: None,
        };
        self.settle_worktree(session, worktree, &repo.sub, Folder::Made).await
    }

    /// What a new session in a folder can start from, besides its branches: the launcher asks when the user looks.
    pub async fn start_points(&self, directory: &str) -> StartPoints {
        let Some(cwd) = self.allowed(directory) else { return StartPoints::default() };
        let Some(repo) = folder_repo(Path::new(&cwd)).await.ok().flatten().filter(|repo| self.allowed(&repo.root).is_some()) else { return StartPoints::default() };
        let main_root = Path::new(&repo.root);
        let project = base_project(main_root).await;
        let ask = self.deps.may_fetch(project.as_ref());
        let items = async { if project.is_some() { self.deps.start_items(main_root.to_owned()).await } else { Ok(Default::default()) } };
        let (worktrees, remote, items) = join3(usable_worktrees(main_root), remote_branches(main_root, ask), items).await;
        let free = worktrees.unwrap_or_default().into_iter().filter(|entry| !self.is_taken(&entry.path));
        let worktrees = free.filter_map(|entry| Some(StartWorktree { folder: self.allowed(&entry.path.to_string_lossy())?, branch: entry.branch? })).collect();
        let ((pulls, issues), why) = match items {
            Ok(items) => (items, None),
            Err(why) => (Default::default(), Some(why)),
        };
        let repo = project.map(|project| project.path.unwrap_or(project.repo));
        StartPoints { worktrees, remote, pulls, issues, repo, why }
    }
}
