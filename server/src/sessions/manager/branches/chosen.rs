//! What the user chose for the worktrees (Preferences): the project's commands run in them, and the finished ones
//! removed once old enough.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use shared::types::{CleanedBranch, Num, OfficeEvent, ProjectCommand, ProjectScripts, WorktreeInfo};

use crate::git::worktrees::{check_on_branch, is_absorbed, list_branches, project_of, worktree_made_at};
use crate::i18n::st;
use crate::scripts::project::commands_of;
use crate::scripts::shell::ShellOptions;
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

/// One of the project's two commands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Script {
    Setup,
    Archive,
}

/// Installing a project's dependencies may take a while; putting one away should not.
const SETUP_LIMIT: Duration = Duration::from_secs(15 * 60);
const ARCHIVE_LIMIT: Duration = Duration::from_secs(2 * 60);

impl SessionManager {
    /// What the project a session works in offers to run: nothing runs here.
    pub fn project_commands(&self, id: &str) -> Vec<ProjectCommand> {
        let Some(folder) = self.folder_of(id) else { return Vec::new() };
        let main_root = self.get(id).and_then(|session| session.snapshot().worktree).map(|worktree| worktree.main_root);
        let project = project_of(Path::new(main_root.as_deref().unwrap_or(&folder)));
        let chosen = self.deps.worktree_choices();
        let own = chosen.scripts.iter().filter(|(root, _)| project.starts_with(project_of(Path::new(root)))).max_by_key(|(root, _)| root.len());
        commands_of(Path::new(&folder), own.and_then(|(_, scripts)| scripts.commands.as_deref()).unwrap_or_default())
    }

    /// The user's command for this repository, '' when there is none.
    fn project_script(&self, which: Script, main_root: &Path) -> String {
        let chosen = self.deps.worktree_choices();
        let project = project_of(main_root);
        let found = chosen.scripts.iter().find(|(root, _)| project_of(Path::new(root)) == project);
        let command = |scripts: &ProjectScripts| if which == Script::Setup { scripts.setup.trim().to_owned() } else { scripts.archive.trim().to_owned() };
        found.map(|(_, scripts)| command(scripts)).unwrap_or_default()
    }

    /// Runs the user's own command for this repository in one of its worktrees; what went wrong, or None.
    async fn run_project_script(&self, which: Script, main_root: &Path, root: &Path, branch: &str) -> Option<String> {
        let command = self.project_script(which, main_root);
        let runner = self.deps.run_shell()?;
        if command.is_empty() || !root.exists() {
            return None;
        }
        let said = |path: &Path| path.to_string_lossy().into_owned();
        let env = [("SNOWKITE_MAIN_ROOT", said(main_root)), ("SNOWKITE_WORKTREE", said(root)), ("SNOWKITE_BRANCH", branch.to_owned())];
        let timeout = Some(if which == Script::Setup { SETUP_LIMIT } else { ARCHIVE_LIMIT });
        let options = ShellOptions { input: None, timeout, env: env.into_iter().map(|(name, value)| (name.to_owned(), value)).collect() };
        let result = runner.run(&command, root, Vec::new(), Some(options)).await;
        if result.code == Some(0) {
            return None;
        }
        let why = if result.timed_out {
            st().worktree.script_timed_out.to_owned()
        } else {
            let lines: Vec<&str> = result.output.trim().lines().collect();
            let end = lines[lines.len().saturating_sub(3)..].join("\n");
            end.chars().skip(end.chars().count().saturating_sub(300)).collect()
        };
        Some(if why.is_empty() { format!("exit {}", result.code.unwrap_or(-1)) } else { why })
    }

    /// The project's setup script in a worktree just made, told in the thread; false when the session was switched off
    /// meanwhile.
    pub(super) async fn set_up(&self, session: &Rc<Session>, worktree: &WorktreeInfo) -> bool {
        let main_root = Path::new(&worktree.main_root);
        let command = self.project_script(Script::Setup, main_root);
        if command.is_empty() {
            return true;
        }
        let first: String = command.lines().next().unwrap_or_default().chars().take(80).collect();
        session.announce(OfficeEvent::Note { text: (st().worktree.setting_up)(&first) });
        if let Some(failure) = self.run_project_script(Script::Setup, main_root, Path::new(&worktree.root), &worktree.branch).await {
            session.announce(OfficeEvent::Note { text: (st().worktree.setup_failed)(&failure) });
        }
        self.holds(session)
    }

    /// The project's archive script, before a worktree's folder goes. A failure is logged: it holds nothing back.
    pub(super) async fn archive_worktree(&self, main_root: &Path, root: &Path, branch: &str) {
        if let Some(failure) = self.run_project_script(Script::Archive, main_root, root, branch).await {
            self.deps.log(&format!("the archive script failed in {}: {failure}", root.display()));
        }
    }

    /// Removes the worktrees Snowkite made that nothing needs any more: untouched for the days the user chose, nothing
    /// uncommitted, and all their commits already in the base. Any doubt keeps them.
    pub async fn clean_old_worktrees(&self, now: f64) -> usize {
        let days = self.deps.worktree_choices().clean_days;
        if days <= 0.0 {
            return 0;
        }
        let old = now - days * 86_400_000.0;
        let mut removed = 0;
        for main_root in self.projects_with_worktrees().await {
            for row in list_branches(Path::new(&main_root)).await.unwrap_or_default() {
                let Some(folder) = row.folder.clone() else { continue };
                if row.claude
                    || row.in_use
                    || row.dirty.0 > 0.0
                    || row.unread
                    || !row.local_files.is_empty()
                    || row.base.is_empty()
                    || row.at.0 > old
                    || worktree_made_at(Path::new(&folder)) > old
                {
                    continue;
                }
                let session = self.session_on(&main_root, &row).map(|session| session.snapshot());
                if session.is_some_and(|info| info.state_since.0 > old || info.worktree.is_some_and(|worktree| worktree.borrowed)) {
                    continue;
                }
                if !row.merged && !is_absorbed(Path::new(&main_root), &row.base, &row.head).await {
                    continue;
                }
                if check_on_branch(Path::new(&folder), &row.branch).await.is_err() {
                    continue;
                }
                let chosen = CleanedBranch { branch: row.branch, folder: Some(folder), head: row.head, dirty: Num(0.0), local_files: Vec::new(), unread: false };
                if self.clean_branches(&main_root, std::slice::from_ref(&chosen)).await.is_ok_and(|failed| failed.is_empty()) {
                    removed += 1;
                }
            }
        }
        removed
    }
}
