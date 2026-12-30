//! The cases asked for.

use serde_json::json;
use shared::types::CleanedBranch;

use super::*;
use crate::i18n::st;
use crate::sessions::store::conversations::project_folder;

/// 1. two sessions in one repository: the first one stays in the main folder, untouched
#[tokio::test]
async fn two_sessions_in_one_repository() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let hugo = server.create(json!({ "cwd": repo, "name": "Hugo", "text": "bonjour" })).await.id;
        server.turn_done(0, &hugo).await;
        let lina = server.create(json!({ "cwd": repo, "name": "Lina", "text": "Ajoute Apple Pay", "isolate": {} })).await.id;
        server.ready(&lina, 2).await;
        assert_eq!(Path::new(&server.find(&hugo).cwd), repo);
        assert!(server.find(&hugo).worktree.is_none());
        assert_eq!(Path::new(&server.process(0).launch.cwd), repo);
        server.send(&hugo, "et toi ?");
        assert_eq!(server.processes(), 2, "Hugo keeps his own process");
        assert_eq!(server.process(0).last_sent(), "et toi ?");
        assert_ne!(Path::new(&server.find(&lina).cwd), repo);
        assert_eq!(git(&repo, &["status", "--porcelain"]), "");
        server.stop().await;
    })
    .await;
}

/// 2. a session started in a folder of the repository works in the same folder of its worktree, and comes back there
#[tokio::test]
async fn a_folder_of_the_repository_is_the_same_in_its_worktree() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        commit(&repo, "mobile/index.js", "export {};\n");
        let server = world.server().await;
        let id = server.isolated_in(&repo.join("mobile"), "Le bouton natif").await;
        let worktree = server.worktree(&id);
        let inside = Path::new(&worktree.root).join("mobile");
        assert_eq!(Path::new(&server.find(&id).cwd), inside);
        assert_eq!(Path::new(&server.process(0).launch.cwd), inside);
        assert_eq!(Path::new(&worktree.home), repo.join("mobile"));
        server.turn_done(0, &id).await;
        server.manager.discard_branch(&id).await.expect("thrown away");
        assert_eq!(Path::new(&server.find(&id).cwd), repo.join("mobile"));
        server.stop().await;
    })
    .await;
}

/// 3. the .env files and node_modules are in the worktree, and the main folder does not see .claude/worktrees
#[tokio::test]
async fn the_worktree_has_what_git_does_not_carry() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        commit(&repo, ".gitignore", "node_modules/\n.env\n");
        write(repo.join(".env"), "KEY=1\n");
        write(repo.join("node_modules/pay/index.js"), "export default 1;\n");
        let server = world.server().await;
        let id = server.isolated_in(&repo, "pay").await;
        let root = PathBuf::from(server.worktree(&id).root);
        if cfg!(target_os = "macos") {
            assert_eq!(read(root.join(".env")), "KEY=1\n");
            assert!(exists(root.join("node_modules/pay/index.js")));
        }
        assert_eq!(git(&repo, &["status", "--porcelain"]), "");
        assert_eq!(git(&root, &["status", "--porcelain"]), "");
        server.stop().await;
    })
    .await;
}

/// 4. once merged, its conversation moved with it and goes on from the main folder (same conversation)
#[tokio::test]
async fn once_merged_its_conversation_goes_on_from_the_main_folder() {
    local(async {
        let Garden { world, repo, server, id } = garden().await;
        let main = repo.to_string_lossy().into_owned();
        let before = project_folder(&server.find(&id).cwd, &world.home);
        write(before.join(format!("{id}.jsonl")), "{\"type\":\"user\"}\n");
        write(before.join(&id).join("subagents/agent-1.jsonl"), "{}\n");
        commit(server.worktree(&id).root, "pay.ts", "pay\n");
        server.turn_done(0, &id).await;
        server.manager.merge_branch(&id, false).await.expect("asked");
        server.turn(0, &id);
        server.merged(&id).await;
        let after = project_folder(&main, &world.home);
        assert!(exists(after.join(format!("{id}.jsonl"))));
        assert!(exists(after.join(&id).join("subagents/agent-1.jsonl")));
        assert!(!exists(before.join(format!("{id}.jsonl"))));
        server.send(&id, "tu te souviens ?");
        let next = server.last_process();
        assert_eq!(next.launch.cwd, main);
        assert!(next.launch.resume);
        assert_eq!(next.launch.session_id, id);
        server.stop().await;
    })
    .await;
}

/// what git says of it is that of the main folder, no longer that of the branch it left
#[tokio::test]
async fn once_merged_what_git_says_is_that_of_the_main_folder() {
    local(async {
        let Garden { world, repo, server, id } = garden().await;
        let remote = world.base.join("remote.git").to_string_lossy().into_owned();
        git(&repo, &["clone", "-q", "--bare", ".", &remote]);
        git(&repo, &["remote", "add", "origin", &remote]);
        git(&repo, &["fetch", "-q", "origin"]);
        git(&repo, &["branch", "-q", "-u", "origin/main", "main"]);
        server.asked_to_merge(&id, "pay.ts", "pay\n").await;
        until("the branch", || server.find(&id).git.is_some_and(|git| git.no_upstream)).await;
        server.turn(0, &id);
        server.merged(&id).await;
        until("the main folder", || server.find(&id).git.is_some_and(|git| git.branch == "main" && !git.no_upstream && git.unpushed.0 == 1.0)).await;
        server.stop().await;
    })
    .await;
}

/// 6. uncommitted changes of the main folder in the same file: a clear failure, nothing lost, Try again works once committed
#[tokio::test]
async fn try_again_works_once_the_main_folder_is_committed() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        commit(&repo, "menu.ts", "one\ntwo\nthree\nfour\nfive\nsix\n");
        let server = world.server().await;
        let id = server.isolated_in(&repo, "menu").await;
        let root = server.worktree(&id).root;
        commit(&root, "menu.ts", "ONE\ntwo\nthree\nfour\nfive\nsix\n");
        server.turn_done(0, &id).await;
        write(repo.join("menu.ts"), "one\ntwo\nthree\nfour\nfive\nSIX\n");
        server.manager.merge_branch(&id, false).await.expect("asked");
        server.turn(0, &id);
        assert_eq!(server.failed(&id).await, json!({ "step": "failed", "problem": { "kind": "overlap", "count": 1 } }));
        assert_eq!(read(repo.join("menu.ts")), "one\ntwo\nthree\nfour\nfive\nSIX\n");
        // the user commits their change, then Try again: the session catches up (no conflict here), Snowkite merges
        git(&repo, &["commit", "-q", "-am", "six in capitals"]);
        server.manager.merge_branch(&id, false).await.expect("asked again");
        git(&root, &["rebase", "-q", "main"]);
        server.turn(0, &id);
        server.merged(&id).await;
        assert_eq!(read(repo.join("menu.ts")), "ONE\ntwo\nthree\nfour\nfive\nSIX\n");
        server.stop().await;
    })
    .await;
}

/// 8. resting then called back, it finds the same worktree and the same conversation
#[tokio::test]
async fn resting_then_called_back_it_finds_its_worktree() {
    local(async {
        let Garden { world: _world, repo: _, server, id } = garden().await;
        server.turn_done(0, &id).await;
        let worktree = server.worktree(&id);
        server.manager.rest(&id).await.expect("rests");
        assert!(!server.process(0).alive.get());
        assert!(exists(&worktree.root));
        server.send(&id, "reviens");
        let next = server.last_process();
        assert_eq!(next.launch.cwd, worktree.root);
        assert!(next.launch.resume);
        assert_eq!(next.launch.session_id, id);
        assert_eq!(server.worktree(&id).branch, worktree.branch);
        server.stop().await;
    })
    .await;
}

/// 9. after a restart of the server, the branch, its card and the merge are all there
#[tokio::test]
async fn after_a_restart_the_branch_and_the_merge_are_there() {
    local(async {
        let Garden { world, repo, server, id } = garden().await;
        commit(server.worktree(&id).root, "pay.ts", "pay\n");
        server.turn_done(0, &id).await;
        // git reads the branch after the turn, in its own time: what is saved at shutdown must hold that commit
        server.ahead(&id).await;
        let branch = server.worktree(&id).branch;
        server.stop().await;
        let again = world.server().await;
        assert_eq!(again.worktree(&id).branch, branch);
        assert_eq!(again.status(&id).map(|status| status.ahead.0), Some(1.0));
        again.manager.refresh_branch(&id).await;
        again.manager.merge_branch(&id, false).await.expect("asked");
        assert!(again.process(0).sent()[0].contains("git rebase main"));
        assert!(again.process(0).launch.resume);
        again.turn(0, &id);
        again.merged(&id).await;
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "change pay.ts");
        again.stop().await;
    })
    .await;
}

/// 10. cleaning removes what was checked, and only that
#[tokio::test]
async fn cleaning_removes_only_what_was_checked() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let folder = repo.to_string_lossy().into_owned();
        let server = world.server().await;
        for (branch, name) in [("os/merged-one", "Hugo"), ("os/ahead-one", "Iris")] {
            git(&repo, &["branch", branch]);
            git(&repo, &["config", &format!("branch.{branch}.openspace-name"), name]);
        }
        commit(&repo, "later.ts", "later\n");
        git(&repo, &["checkout", "-q", "os/ahead-one"]);
        commit(&repo, "mine.ts", "mine\n");
        git(&repo, &["checkout", "-q", "main"]);
        git(&repo, &["reset", "-q", "--hard", "HEAD~1"]);
        let (_, rows) = server.manager.branches(&folder).await.expect("its branches");
        let mut merged: Vec<_> = rows.iter().map(|row| (row.branch.as_str(), row.merged)).collect();
        merged.sort_unstable();
        assert_eq!(merged, [("os/ahead-one", false), ("os/merged-one", true)]);
        let head = rows.iter().find(|row| row.branch == "os/merged-one").expect("listed").head.clone();
        let chosen = |branch: &str, folder: Option<String>| {
            [CleanedBranch { branch: branch.to_owned(), folder, head: head.clone(), dirty: shared::types::Num(0.0), local_files: Vec::new(), unread: false }]
        };
        assert_eq!(server.manager.clean_branches(&folder, &chosen("os/merged-one", None)).await, Ok(vec![]));
        assert_eq!(git(&repo, &["branch", "--list", "os/*"]), "os/ahead-one");
        // a folder the panel did not list is never removed
        let outside = world.root.join("elsewhere");
        std::fs::create_dir(&outside).expect("a folder");
        assert_eq!(server.manager.clean_branches(&folder, &chosen("", Some(outside.to_string_lossy().into_owned()))).await, Ok(vec![]));
        assert!(exists(&outside));
        server.stop().await;
    })
    .await;
}

/// 11. its terminal opens in its worktree
#[tokio::test]
async fn its_terminal_opens_in_its_worktree() {
    local(async {
        let Garden { world: _world, repo: _, server, id } = garden().await;
        let folder = server.manager.folder_of(&id).expect("its folder");
        assert_eq!(folder, server.find(&id).cwd);
        assert!(Path::new(&folder).ends_with(".claude/worktrees/os-apple-pay-checkout"));
        server.stop().await;
    })
    .await;
}

/// 12. a repository without commit, a branch name taken: no crash, a clear outcome
#[tokio::test]
async fn no_commit_or_a_name_taken_is_a_clear_outcome() {
    local(async {
        let world = World::new();
        let empty = world.root.join("empty");
        std::fs::create_dir(&empty).expect("a folder");
        git(&empty, &["init", "-q", "-b", "main"]);
        let server = world.server().await;
        let info = server.manager.folder_info(&empty.to_string_lossy()).await.expect("a repository");
        assert_eq!(info.branch, "", "nothing to start a branch from: not offered");
        let id = server.create(json!({ "cwd": empty, "text": "bonjour", "isolate": {} })).await.id;
        until("the failure", || server.find(&id).state.as_str() == "wait").await;
        assert!(server.noted(&id, st().worktree.no_commit));
        assert_eq!(server.find(&id).queued.map(|queued| queued.len()), Some(1));
        let repo = world.repository("garden");
        git(&repo, &["branch", "os/apple-pay-checkout"]);
        let taken = server.isolated_in(&repo, TASK).await;
        assert_eq!(server.worktree(&taken).branch, "os/apple-pay-checkout-2");
        server.stop().await;
    })
    .await;
}

#[tokio::test]
async fn a_session_s_branch_starts_with_the_key_of_its_ticket() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let ticket = json!({ "key": "PROJ-3", "title": "Apple Pay at checkout", "url": "https://acme.atlassian.net/browse/PROJ-3" });
        let id = server.create(json!({ "cwd": repo, "name": "Lina", "text": "Go", "isolate": {}, "ticket": ticket })).await.id;
        server.ready(&id, 1).await;
        assert_eq!(server.find(&id).ticket.map(|ticket| ticket.key).as_deref(), Some("PROJ-3"));
        assert_eq!(server.worktree(&id).branch, "os/PROJ-3-apple-pay-checkout");
        server.stop().await;
    })
    .await;
}
