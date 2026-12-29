//! What only a worktree holds is never removed without a word: ignored files, and what git could not read.

use shared::types::{CleanedBranch, ForgetBranch};

use super::*;
use crate::base::now_ms;

const LATER: f64 = 8.0 * 86_400_000.0;

fn after_the_delay() -> f64 {
    now_ms() as f64 + LATER
}

/// A session whose worktree holds a database of its own and a changed copy of an ignored file.
async fn with_local_files() -> Garden {
    let world = World::new();
    let repo = world.repository("garden");
    commit(&repo, ".gitignore", "node_modules/\n.env\n*.sqlite\n");
    write(repo.join(".env"), "KEY=main\n");
    let server = world.server().await;
    server.deps.choices.borrow_mut().clean_days = 7.0;
    let id = server.isolated_in(&repo, TASK).await;
    let root = PathBuf::from(server.worktree(&id).root);
    assert_eq!(read(root.join(".env")), "KEY=main\n");
    write(root.join(".env"), "KEY=main\nNEW_KEY=only-here\n");
    write(root.join("local.sqlite"), "rows only here\n");
    Garden { world, repo, server, id }
}

fn all_there(root: &str) -> bool {
    let root = Path::new(root);
    exists(root.join("local.sqlite")) && read(root.join(".env")).contains("only-here")
}

/// merged: the base moves, the session goes home, and the folder stays with its files
#[tokio::test]
async fn a_merge_keeps_the_folder_and_says_so() {
    local(async {
        let Garden { world: _world, repo, server, id } = with_local_files().await;
        let worktree = server.worktree(&id);
        server.asked_to_merge(&id, "pay.ts", "pay\n").await;
        server.turn(0, &id);
        server.merged(&id).await;
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "change pay.ts");
        assert!(all_there(&worktree.root));
        until("the note", || server.noted(&id, "local.sqlite")).await;
        server.stop().await;
    })
    .await;
}

/// switched off without a word: the folder stays, and its conversation goes back there when resumed
#[tokio::test]
async fn switched_off_it_keeps_the_folder_and_goes_back_there() {
    local(async {
        let Garden { world: _world, repo, server, id } = with_local_files().await;
        let worktree = server.worktree(&id);
        write(Path::new(&worktree.root).join("draft.ts"), "draft\n");
        server.turn_done(0, &id).await;
        server.manager.forget(&id, None).await.expect("switched off");
        assert!(all_there(&worktree.root));
        assert_eq!(git(&worktree.root, &["status", "--porcelain"]), "");
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", &worktree.branch]), "wip: Lina");
        let again = server.create(json!({ "cwd": repo, "resumeId": id })).await.id;
        until("the worktree again", || server.find(&again).worktree.is_some()).await;
        assert_eq!(server.worktree(&again).root, worktree.root);
        assert!(all_there(&worktree.root));
        server.stop().await;
    })
    .await;
}

/// thrown away by the user, it goes
#[tokio::test]
async fn thrown_away_by_the_user_it_goes() {
    local(async {
        let Garden { world: _world, repo: _, server, id } = with_local_files().await;
        let worktree = server.worktree(&id);
        server.turn_done(0, &id).await;
        server.manager.forget(&id, Some(ForgetBranch::Discard)).await.expect("switched off");
        assert!(!exists(&worktree.root));
        server.stop().await;
    })
    .await;
}

/// the cleaning on a timer leaves it; the user's own removes what they saw, and nothing they did not
#[tokio::test]
async fn cleaning_leaves_what_the_user_did_not_see() {
    local(async {
        let Garden { world: _world, repo, server, id } = with_local_files().await;
        let worktree = server.worktree(&id);
        let folder = repo.to_string_lossy().into_owned();
        server.turn_done(0, &id).await;
        assert_eq!(server.manager.clean_old_worktrees(after_the_delay()).await, 0);
        assert!(all_there(&worktree.root));
        let (_, rows) = server.manager.branches(&folder).await.expect("its branches");
        let seen = rows.into_iter().next().expect("listed");
        let mut chosen =
            CleanedBranch { branch: seen.branch.clone(), folder: seen.folder, head: seen.head, dirty: seen.dirty, local_files: vec![".env".to_owned()], unread: false };
        assert_eq!(server.manager.clean_branches(&folder, std::slice::from_ref(&chosen)).await, Ok(vec![seen.branch]));
        assert!(all_there(&worktree.root));
        chosen.local_files = seen.local_files;
        assert_eq!(server.manager.clean_branches(&folder, &[chosen]).await, Ok(Vec::new()));
        assert!(!exists(&worktree.root));
        server.stop().await;
    })
    .await;
}

/// a worktree whose status git cannot read is not taken for a clean one
#[tokio::test]
async fn an_unreadable_status_is_not_clean() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        server.deps.choices.borrow_mut().clean_days = 7.0;
        server.turn_done(0, &id).await;
        let worktree = server.worktree(&id);
        let root = Path::new(&worktree.root);
        write(root.join("draft.ts"), "work of the user\n");
        std::fs::write(root.join(git(root, &["rev-parse", "--git-path", "index"])), "not an index").unwrap();
        assert_eq!(server.manager.clean_old_worktrees(after_the_delay()).await, 0);
        assert!(exists(root.join("draft.ts")));
        assert_eq!(server.manager.folder_info(&repo.to_string_lossy()).await.expect("a repository").merged.0, 0.0);
        server.stop().await;
    })
    .await;
}
