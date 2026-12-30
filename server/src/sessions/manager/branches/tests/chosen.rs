//! The worktrees the user set up: the project's scripts, and finished ones cleaned once old enough.

#[cfg(unix)]
use shared::types::ProjectScripts;

use super::*;
use crate::base::now_ms;

/// A server whose worktrees follow `change`, with a session on a branch of its own in "garden".
async fn garden_with(change: impl FnOnce(&Path, &mut WorktreeChoices)) -> Garden {
    let world = World::new();
    let repo = world.repository("garden");
    let server = world.server().await;
    change(&repo, &mut server.deps.choices.borrow_mut());
    let id = server.isolated_in(&repo, TASK).await;
    Garden { world, repo, server, id }
}

#[cfg(unix)]
fn scripts(repo: &Path, setup: &str, archive: &str) -> shared::types::Record<ProjectScripts> {
    let scripts = ProjectScripts { setup: setup.to_owned(), archive: archive.to_owned(), commands: None };
    [(repo.to_string_lossy().into_owned(), scripts)].into_iter().collect()
}

/// runs the project's scripts in the worktree: one before the first message, one before the folder goes
#[cfg(unix)]
#[tokio::test]
async fn runs_the_projects_scripts_in_the_worktree() {
    local(async {
        let told = tempfile::tempdir().expect("a folder");
        let file = told.path().join("told");
        let shown = file.display().to_string();
        let Garden { world: _world, repo: _, server, id } = garden_with(|repo, choices| {
            choices.scripts = scripts(repo, &format!("echo \"$SNOWKITE_BRANCH\" > {shown}"), &format!("echo \"$SNOWKITE_WORKTREE\" >> {shown}"));
        })
        .await;
        let worktree = server.worktree(&id);
        until("the setup script", || server.noted(&id, crate::i18n::st().worktree.setup_done)).await;
        assert_eq!(read(&file), format!("{}\n", worktree.branch));
        server.turn(0, &id);
        server.manager.discard_branch(&id).await.expect("thrown away");
        assert_eq!(read(&file), format!("{}\n{}\n", worktree.branch, worktree.root));
        assert!(!exists(&worktree.root));
        server.stop().await;
    })
    .await;
}

/// goes on when a setup script fails, and says so
#[cfg(unix)]
#[tokio::test]
async fn goes_on_when_a_setup_script_fails() {
    local(async {
        let Garden { world: _world, repo: _, server, id } = garden_with(|repo, choices| choices.scripts = scripts(repo, "echo no such package; exit 3", "")).await;
        assert_eq!(server.processes(), 1);
        // what it printed, not only its exit code
        let failed = (crate::i18n::st().worktree.setup_failed)("no such package");
        until("the failure", || server.noted(&id, &failed)).await;
        server.stop().await;
    })
    .await;
}

/// removes a finished worktree once old enough, never one with work left
#[tokio::test]
async fn removes_a_finished_worktree_once_old_enough() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden_with(|_, choices| choices.clean_days = 7.0).await;
        server.turn(0, &id);
        let worktree = server.worktree(&id);
        let later = now_ms() as f64 + 8.0 * 86_400_000.0;
        until("the end of the turn", || server.find(&id).state.as_str() == "wait").await;
        assert_eq!(server.manager.clean_old_worktrees(now_ms() as f64).await, 0, "too recent");
        write(Path::new(&worktree.root).join("draft.ts"), "x");
        assert_eq!(server.manager.clean_old_worktrees(later).await, 0, "not committed");
        git(&worktree.root, &["add", "."]);
        git(&worktree.root, &["commit", "-q", "-m", "draft"]);
        assert_eq!(server.manager.clean_old_worktrees(later).await, 0, "not in the base");
        assert!(exists(&worktree.root));
        git(&repo, &["merge", "--squash", "-q", &worktree.branch]);
        git(&repo, &["commit", "-q", "-m", "squashed"]);
        assert_eq!(server.manager.clean_old_worktrees(later).await, 1);
        assert!(!exists(&worktree.root));
        assert_eq!(server.find(&id).cwd, repo.to_string_lossy());
        server.stop().await;
    })
    .await;
}
