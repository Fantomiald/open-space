//! What the user chose for the worktrees (Preferences): the project's commands run in them, and the finished ones
//! removed once old enough.

use std::path::Path;
use std::time::Duration;

use shared::types::{CleanedBranch, Num, OfficeEvent, ProjectCommand, ProjectDefaults, ProjectScripts, WorktreeInfo};
use tokio::sync::watch;

use crate::git::worktrees::{check_on_branch, is_absorbed, is_from_fork, list_branches, project_of, worktree_made_at};
use crate::i18n::st;
use crate::scripts::project::commands_of;
use crate::scripts::run::clean;
use crate::scripts::shared_project::{merged, read_shared, write_shared};
use crate::scripts::shell::{ShellOptions, ShellResult};
use crate::sessions::manager::SessionManager;
use crate::sessions::session::Session;

/// One of the project's three commands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Script {
    Setup,
    Archive,
    Check,
}

/// How the project's check went on a branch. `NotRun`: nothing ran, which must never read as green.
pub(super) enum Checked {
    Green,
    Red { command: String, code: Num, output: String },
    NoStart { code: Num, output: String },
    TimedOut { minutes: Num, output: String },
    Stopped,
    NotRun,
}

/// A check's limit when the project gives none.
const CHECK_MINUTES: f64 = 20.0;

/// Installing a project's dependencies may take a while, and holds nothing back; putting one away should not.
const SETUP_LIMIT: Duration = Duration::from_secs(2 * 60 * 60);
const ARCHIVE_LIMIT: Duration = Duration::from_secs(2 * 60);

impl SessionManager {
    /// What the project a session works in offers to run: nothing runs here.
    pub fn project_commands(&self, id: &str) -> Vec<ProjectCommand> {
        let Some(folder) = self.folder_of(id) else { return Vec::new() };
        let main_root = self.get(id).and_then(|session| session.snapshot().worktree).map(|worktree| worktree.main_root);
        let project = project_of(Path::new(main_root.as_deref().unwrap_or(&folder)));
        let chosen = self.deps.worktree_choices();
        let own = chosen.scripts.iter().filter(|(root, _)| project.starts_with(project_of(Path::new(root)))).max_by_key(|(root, _)| root.len());
        let settings = merged(own.map(|(_, scripts)| scripts), read_shared(&project), &self.deps.usual_mode());
        commands_of(Path::new(&folder), settings.commands.as_deref().unwrap_or_default())
    }

    /// The user's own settings of a repository, then those it shares.
    fn project_settings(&self, main_root: &Path) -> (Option<ProjectScripts>, ProjectScripts) {
        let chosen = self.deps.worktree_choices();
        let project = project_of(main_root);
        let own = chosen.scripts.iter().find(|(root, _)| project_of(Path::new(root)) == project).map(|(_, scripts)| scripts.clone());
        let settings = merged(own.as_ref(), read_shared(&project), &self.deps.usual_mode());
        (own, settings)
    }

    /// What the new sessions of a repository start on, when anything says so.
    pub(super) fn project_defaults(&self, main_root: &Path) -> Option<ProjectDefaults> {
        let ProjectScripts { provider, model, permission_mode, isolate, .. } = self.project_settings(main_root).1;
        let defaults = ProjectDefaults { provider, model, permission_mode, isolate };
        (defaults != ProjectDefaults::default()).then_some(defaults)
    }

    /// Writes the user's settings of a repository in its snowkite.json, for whoever works on it.
    pub fn share_project(&self, root: &str) -> Result<(), String> {
        let root = self.allowed(root).ok_or_else(|| st().sessions.outside_roots.to_owned())?;
        let own = self.project_settings(Path::new(&root)).0.unwrap_or_default();
        write_shared(&project_of(Path::new(&root)), &own).map_err(|error| error.to_string())
    }

    /// The command for this repository, '' when there is none, and whether it may run: one the repository shares only does
    /// where the user trusts the folder.
    fn project_script(&self, which: Script, main_root: &Path) -> (String, bool) {
        let (own, settings) = self.project_settings(main_root);
        let command = |scripts: &ProjectScripts| {
            let written = match which {
                Script::Setup => scripts.setup.as_str(),
                Script::Archive => scripts.archive.as_str(),
                Script::Check => scripts.check.as_deref().unwrap_or_default(),
            };
            written.trim().to_owned()
        };
        let (mine, said) = (own.as_ref().map(command).unwrap_or_default(), command(&settings));
        let may = said == mine || self.folder_trusted(&project_of(main_root).to_string_lossy());
        (said, may)
    }

    /// Runs the user's own command for this repository in one of its worktrees; None when it did not run.
    #[allow(clippy::too_many_arguments)]
    async fn script_in(
        &self,
        command: &str,
        may: bool,
        main_root: &Path,
        root: &Path,
        branch: &str,
        stop: Option<watch::Receiver<bool>>,
        timeout: Duration,
    ) -> Option<ShellResult> {
        let runner = self.deps.run_shell()?;
        // in a fork's folder, the user's own command would run what someone else wrote
        if command.is_empty() || !may || !root.exists() || is_from_fork(main_root, branch).await {
            return None;
        }
        let said = |path: &Path| path.to_string_lossy().into_owned();
        let env = [("SNOWKITE_MAIN_ROOT", said(main_root)), ("SNOWKITE_WORKTREE", said(root)), ("SNOWKITE_BRANCH", branch.to_owned())];
        let options = ShellOptions { input: None, timeout: Some(timeout), env: env.into_iter().map(|(name, value)| (name.to_owned(), value)).collect() };
        Some(runner.run(command, root, stop.into_iter().collect(), Some(options)).await)
    }

    /// The project's setup or archive script; what went wrong, or None.
    pub(super) async fn run_project_script(&self, which: Script, main_root: &Path, root: &Path, branch: &str, stop: Option<watch::Receiver<bool>>) -> Option<String> {
        let (command, may) = self.project_script(which, main_root);
        let limit = if which == Script::Setup { SETUP_LIMIT } else { ARCHIVE_LIMIT };
        let result = self.script_in(&command, may, main_root, root, branch, stop, limit).await?;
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

    /// The project has a check that may run: the queue of merges takes its branches.
    pub(super) fn can_check(&self, main_root: &Path) -> bool {
        let (command, may) = self.project_script(Script::Check, main_root);
        may && !command.is_empty() && self.deps.run_shell().is_some()
    }

    /// The projects' commands changed: each card says at once whether the queue takes its branch.
    pub fn scripts_changed(&self) {
        for session in self.all() {
            let Some(worktree) = session.snapshot().worktree else { continue };
            let can_check = self.can_check(Path::new(&worktree.main_root)).then_some(true);
            if can_check != worktree.can_check {
                session.set_worktree(Some(WorktreeInfo { can_check, ..worktree }));
            }
        }
    }

    /// The project's check in a worktree, with no key given.
    pub(super) async fn run_check(&self, main_root: &Path, root: &Path, branch: &str, stop: watch::Receiver<bool>) -> Checked {
        let (command, may) = self.project_script(Script::Check, main_root);
        let minutes = self.project_settings(main_root).1.check_minutes.map_or(CHECK_MINUTES, |minutes| minutes.0);
        let limit = Duration::try_from_secs_f64(minutes * 60.0).unwrap_or_default();
        let Some(result) = self.script_in(&command, may, main_root, root, branch, Some(stop), limit).await else { return Checked::NotRun };
        let output = clean(&result.output, &[]);
        if result.timed_out {
            return Checked::TimedOut { minutes: Num(minutes), output };
        }
        if result.stopped {
            return Checked::Stopped;
        }
        match result.code {
            Some(0) => Checked::Green,
            // the shell found no such command, or could not run it (9009: Windows' "not found")
            Some(code @ (126 | 127 | 9009)) => Checked::NoStart { code: Num(f64::from(code)), output },
            code => Checked::Red { command, code: Num(f64::from(code.unwrap_or(-1))), output },
        }
    }

    /// The project's setup script for a worktree just made, '' when none runs: one the repository shares is told in the
    /// thread instead, where the folder is not trusted.
    pub(super) fn setup_command(&self, session: &Session, worktree: &WorktreeInfo) -> String {
        if self.deps.run_shell().is_none() {
            return String::new();
        }
        let (command, may) = self.project_script(Script::Setup, Path::new(&worktree.main_root));
        if may || command.is_empty() {
            return command;
        }
        let first: String = command.lines().next().unwrap_or_default().chars().take(80).collect();
        session.announce(OfficeEvent::Note { text: (st().worktree.setup_untrusted)(&first) });
        String::new()
    }

    /// The project's archive script, before a worktree's folder goes. A failure is logged: it holds nothing back.
    pub(super) async fn archive_worktree(&self, main_root: &Path, root: &Path, branch: &str) {
        if let Some(failure) = self.run_project_script(Script::Archive, main_root, root, branch, None).await {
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
                if session.is_some_and(|info| info.state_since.0 > old || info.worktree.is_some_and(|worktree| worktree.borrowed || worktree.own)) {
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
