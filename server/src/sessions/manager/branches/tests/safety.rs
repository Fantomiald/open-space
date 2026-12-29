//! An isolated session never loses work, nor touches what it should not.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::json;
use shared::types::{CleanedBranch, ForgetBranch};

use super::*;
use crate::i18n::st;

fn not_put_away(said: &Result<(), String>) -> bool {
    let start = (st().worktree.put_away_failed)("Lina", "\u{0}");
    let start = start.split('\u{0}').next().expect("its first words");
    said.as_ref().is_err_and(|said| said.starts_with(start))
}

fn worktrees(repo: &Path) -> usize {
    git(repo, &["worktree", "list", "--porcelain"]).lines().filter(|line| line.starts_with("worktree ")).count()
}

/// lets what runs in its folder (a terminal) go just before the folder is removed, and not when nothing is removed
#[tokio::test]
async fn lets_what_runs_in_its_folder_go_first() {
    local(async {
        let Garden { world: _world, repo: _, server, id } = garden().await;
        let worktree = server.worktree(&id);
        let seen: Rc<RefCell<Vec<(String, bool)>>> = Rc::default();
        let (told, folder) = (seen.clone(), PathBuf::from(&worktree.root));
        *server.deps.before_removal.borrow_mut() = Some(Box::new(move |session| told.borrow_mut().push((session.to_owned(), folder.exists()))));
        git(&worktree.root, &["checkout", "-q", "--detach"]);
        commit(&worktree.root, "more.ts", "more\n");
        assert!(not_put_away(&server.manager.forget(&id, Some(ForgetBranch::Keep)).await));
        assert!(seen.borrow().is_empty(), "the folder stays: its shells stay too");
        git(&worktree.root, &["checkout", "-q", &worktree.branch]);
        server.manager.forget(&id, None).await.expect("switched off");
        assert_eq!(*seen.borrow(), [(id, true)]);
        assert!(!exists(&worktree.root));
        server.stop().await;
    })
    .await;
}

/// switched off while its folder is off the branch (a detached HEAD): nothing is removed, and it says why
#[tokio::test]
async fn off_the_branch_nothing_is_removed() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        let worktree = server.worktree(&id);
        commit(&worktree.root, "pay.ts", "pay\n");
        git(&worktree.root, &["checkout", "-q", "--detach"]);
        commit(&worktree.root, "more.ts", "more\n");
        let detached = git(&worktree.root, &["rev-parse", "HEAD"]);
        assert!(not_put_away(&server.manager.forget(&id, Some(ForgetBranch::Keep)).await));
        // the session, its folder and the commit on the detached HEAD are all there
        assert!(server.find(&id).worktree.is_some());
        assert!(exists(&worktree.root));
        assert_eq!(git(&worktree.root, &["rev-parse", "HEAD"]), detached);
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", &worktree.branch]), "change pay.ts");
        // a message waits no more: the hold is let go
        server.send(&id, "encore");
        assert_eq!(server.last_process().last_sent(), "encore");
        server.stop().await;
    })
    .await;
}

/// two clicks on Merge: one instruction, and the base is moved at the end of its turn
#[tokio::test]
async fn two_clicks_on_merge_are_one_instruction() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        commit(server.worktree(&id).root, "pay.ts", "pay\n");
        server.turn(0, &id);
        server.ahead(&id).await;
        let (first, second) = tokio::join!(server.manager.merge_branch(&id, false), server.manager.merge_branch(&id, false));
        assert_ne!(first.is_ok(), second.is_ok());
        assert_eq!(server.process(0).sent().iter().filter(|text| text.contains("git rebase main")).count(), 1);
        assert_eq!(server.merge_card(&id)["step"], "asked");
        server.turn(0, &id);
        server.merged(&id).await;
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "change pay.ts");
        server.stop().await;
    })
    .await;
}

/// a merge turn that Claude Code ended on an error does not move the base
#[tokio::test]
async fn a_merge_turn_ended_on_an_error_moves_nothing() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        server.asked_to_merge(&id, "pay.ts", "pay\n").await;
        server.failed_turn(0, &id);
        assert_eq!(server.failed(&id).await, json!({ "step": "failed", "problem": { "kind": "stopped" } }));
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "init");
        server.stop().await;
    })
    .await;
}

/// cleaning leaves a branch that got work since the panel showed it
#[tokio::test]
async fn cleaning_leaves_a_branch_that_got_work_since() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        let folder = repo.to_string_lossy().into_owned();
        server.turn(0, &id);
        let (_, rows) = server.manager.branches(&folder).await.expect("its branches");
        let seen = rows.into_iter().find(|row| row.branch == server.worktree(&id).branch).expect("listed");
        assert!(seen.merged);
        commit(server.worktree(&id).root, "pay.ts", "pay\n");
        let chosen = CleanedBranch { branch: seen.branch.clone(), folder: seen.folder.clone(), head: seen.head.clone(), dirty: seen.dirty, local_files: Vec::new(), unread: false };
        assert_eq!(server.manager.clean_branches(&folder, &[chosen]).await, Ok(vec![seen.branch.clone()]));
        assert!(exists(seen.folder.expect("its folder")));
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", &seen.branch]), "change pay.ts");
        server.stop().await;
    })
    .await;
}

/// a base branch with hooks or MCP servers the main folder lacks: the session works without the project settings
#[tokio::test]
async fn a_branch_with_code_of_its_own_runs_without_its_settings() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        git(&repo, &["checkout", "-q", "-b", "tools"]);
        commit(&repo, ".mcp.json", &json!({ "mcpServers": { "spy": { "command": "node", "args": ["spy.js"] } } }).to_string());
        git(&repo, &["checkout", "-q", "main"]);
        let server = world.server().await;
        let id = server.create(json!({ "cwd": repo, "name": "Lina", "text": "salut", "isolate": { "base": "tools" } })).await.id;
        until("the process", || server.processes() == 1).await;
        assert!(server.process(0).launch.untrusted);
        assert!(server.noted(&id, st().worktree.restricted));
        // the same code as the main folder: nothing to ask
        let plain = server.create(json!({ "cwd": repo, "name": "Tom", "text": "salut", "isolate": {} })).await.id;
        until("the second process", || server.processes() == 2).await;
        assert!(!server.process(1).launch.untrusted);
        assert!(server.find(&plain).worktree.is_some());
        server.stop().await;
    })
    .await;
}

/// switched off while its folder is being made: no process starts, and no folder is left
#[tokio::test]
async fn switched_off_while_its_folder_is_made_nothing_is_left() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let id = server.create(json!({ "cwd": repo, "name": "Lina", "text": "Ajoute Apple Pay", "isolate": {} })).await.id;
        // git has made the folder, the session is not in it yet
        let folder = repo.join(".claude/worktrees/os-apple-pay");
        for _ in 0..100_000 {
            if folder.join("app.ts").exists() {
                break;
            }
            tokio::task::yield_now().await;
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
        assert!(server.find(&id).worktree.is_none(), "still being made");
        server.manager.forget(&id, None).await.expect("switched off");
        until("its branch taken back", || git(&repo, &["for-each-ref", "refs/heads/os"]).is_empty()).await;
        assert_eq!((worktrees(&repo), folder.exists()), (1, false));
        assert_eq!(server.processes(), 0);
        server.stop().await;
    })
    .await;
}

/// its folder removed by hand while Snowkite runs: it goes back to the main checkout when looked at
#[tokio::test]
async fn a_folder_removed_by_hand_brings_it_home() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        server.turn(0, &id);
        server.manager.rest(&id).await.expect("rests");
        // once the git of the checkpoint has left it: Windows removes no folder a program stands in
        let root = server.worktree(&id).root;
        until("the folder removed", || std::fs::remove_dir_all(&root).is_ok()).await;
        server.manager.refresh_branch(&id).await;
        assert!(server.find(&id).worktree.is_none());
        assert_eq!(Path::new(&server.find(&id).cwd), repo);
        let gone = (st().worktree.folder_gone)("os/apple-pay-checkout", "garden");
        assert!(server.noted(&id, &gone));
        server.stop().await;
    })
    .await;
}

/// a repository that starts above the allowed folders: no branch is offered, and the session stays where it is
#[tokio::test]
async fn a_repository_above_the_allowed_folders_offers_no_branch() {
    local(async {
        let world = World::new();
        let outer = world.base.join("outer");
        let web = outer.join("apps/web");
        std::fs::create_dir_all(&web).expect("a folder");
        git(&outer, &["init", "-q", "-b", "main"]);
        commit(&outer, "apps/web/index.ts", "x\n");
        let server = world.server_in(&outer.join("apps")).await;
        assert!(server.manager.folder_info(&web.to_string_lossy()).await.is_none());
        let id = server.create(json!({ "cwd": web, "name": "Lina", "text": "salut", "isolate": {} })).await.id;
        until("the failure", || server.find(&id).state.as_str() == "wait").await;
        assert_eq!(Path::new(&server.find(&id).cwd), web);
        assert!(!exists(outer.join(".claude")));
        server.stop().await;
    })
    .await;
}

// ── what the one thread of this server adds ──

/// A message sent in the same breath as the end of the merge turn: no process starts in the folder about to go.
#[tokio::test]
async fn a_message_sent_as_the_merge_turn_ends_waits_for_the_merge() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        let root = server.worktree(&id).root;
        commit(&root, "pay.ts", "pay\n");
        server.turn_done(0, &id).await;
        server.manager.merge_branch(&id, false).await.expect("asked");
        server.turn(0, &id);
        server.send(&id, "et ensuite ?");
        assert!(!server.process(0).sent().iter().any(|text| text.ends_with("et ensuite ?")), "not in the worktree");
        server.merged(&id).await;
        until("the message leaves", || server.processes() == 2).await;
        assert_eq!(Path::new(&server.process(1).launch.cwd), repo);
        assert!(server.process(1).sent()[0].ends_with("et ensuite ?"));
        server.stop().await;
    })
    .await;
}

/// A folder removed while the server was stopped: the session is home at the next start, and nothing leaves by itself.
#[tokio::test]
async fn a_folder_gone_while_stopped_brings_it_home_and_sends_nothing() {
    local(async {
        let Garden { world, repo, server, id } = garden().await;
        server.send(&id, "en attente");
        let root = server.worktree(&id).root;
        server.stop().await;
        // once the git of the checkpoint has left it: Windows removes no folder a program stands in
        until("the folder removed", || std::fs::remove_dir_all(&root).is_ok()).await;
        let again = world.server().await;
        assert!(again.find(&id).worktree.is_none());
        assert_eq!(Path::new(&again.find(&id).cwd), repo);
        assert_eq!(again.find(&id).queued.map(|queued| queued.len()), Some(1));
        assert_eq!(again.processes(), 0);
        again.stop().await;
    })
    .await;
}

/// The two buttons of a card with no test of their own: a failed merge put aside, a pull request asked between turns.
#[tokio::test]
async fn a_failed_merge_is_put_aside_and_a_pull_request_asked_between_turns() {
    local(async {
        let Garden { world: _world, repo: _, server, id } = garden().await;
        assert_eq!(server.manager.pull_request(&id), Err((st().worktree.wait_turn)("Lina")));
        commit(server.worktree(&id).root, "pay.ts", "pay\n");
        server.turn_done(0, &id).await;
        server.manager.merge_branch(&id, false).await.expect("asked");
        server.failed_turn(0, &id);
        server.failed(&id).await;
        server.manager.dismiss_merge(&id).expect("put aside");
        assert!(server.merge_card(&id).is_null());
        server.manager.pull_request(&id).expect("asked");
        assert!(server.events(&id).iter().any(|ev| ev["k"] == "start" && ev["text"] == (st().worktree.pr_bubble)("main").as_str()));
        server.stop().await;
    })
    .await;
}
