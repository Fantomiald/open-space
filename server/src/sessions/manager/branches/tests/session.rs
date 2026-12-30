//! An isolated session: made, merged, thrown away, switched off, tidied.

use serde_json::json;
use shared::types::{CleanedBranch, ForgetBranch};

use super::*;
use crate::git::changes::{SessionFiles, session_changes};
use crate::i18n::st;
use crate::sessions::store::conversations::project_folder;

/// in a folder the user trusted, its external agents may work in its worktree, which runs the same code
#[tokio::test]
async fn in_a_trusted_folder_its_agents_work_in_its_worktree() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        commit(&repo, ".mcp.json", &json!({ "mcpServers": { "tools": { "command": "node", "args": ["tools.js"] } } }).to_string());
        let server = world.server().await;
        let id = server.create(json!({ "cwd": repo, "name": "Lina", "text": "go", "isolate": {}, "trust": "folder" })).await.id;
        until("the worktree", || server.status(&id).is_some()).await;
        assert_ne!(Path::new(&server.find(&id).cwd), repo);
        assert!(!server.manager.worker_info(&id).expect("a seat").untrusted);
        write(Path::new(&server.find(&id).cwd).join(".mcp.json"), &json!({ "mcpServers": { "other": { "command": "sh" } } }).to_string());
        assert!(server.manager.worker_info(&id).expect("a seat").untrusted);
        server.stop().await;
    })
    .await;
}

/// waits as starting while its worktree is made, then works in it with its first message
#[tokio::test]
async fn waits_as_starting_then_works_in_its_worktree() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let created = server.create(json!({ "cwd": repo, "name": "Lina", "text": TASK, "isolate": {} })).await;
        assert_eq!(created.state.as_str(), "starting");
        assert_eq!(created.queued.as_ref().map(Vec::len), Some(1));
        let id = created.id;
        server.ready(&id, 1).await;
        let session = server.find(&id);
        let worktree = server.worktree(&id);
        assert_eq!(worktree.branch, "os/apple-pay-checkout");
        assert_eq!(worktree.base, "main");
        assert_eq!(Path::new(&worktree.home), repo);
        assert_eq!(Path::new(&session.cwd), repo.join(".claude/worktrees/os-apple-pay-checkout"));
        let process = server.process(0);
        assert_eq!(process.launch.cwd, session.cwd);
        assert_eq!(process.launch.worktree.as_ref().map(|worktree| worktree.branch.as_str()), Some("os/apple-pay-checkout"));
        assert_eq!(process.sent(), [TASK]);
        assert!(server.noted(&id, st().worktree.preparing));
        // the main checkout sees nothing of it
        assert_eq!(git(&repo, &["status", "--porcelain"]), "");
        server.stop().await;
    })
    .await;
}

/// merges: the session is asked, then Snowkite checks and fast-forwards the base and brings it home
#[tokio::test]
async fn merges_and_brings_the_session_home() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        let worktree = server.worktree(&id);
        commit(&worktree.root, "pay.ts", "pay\n");
        server.turn(0, &id);
        server.ahead(&id).await;
        server.manager.merge_branch(&id, false).await.expect("asked");
        assert!(server.process(0).last_sent().contains("git rebase main"));
        assert!(server.events(&id).iter().any(|ev| ev["k"] == "start" && ev["text"] == (st().worktree.merge_bubble)("main").as_str()));
        assert_eq!(server.merge_card(&id)["step"], "asked");
        server.turn(0, &id);
        server.merged(&id).await;
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "change pay.ts");
        assert_eq!(read(repo.join("pay.ts")), "pay\n");
        assert!(!exists(&worktree.root));
        assert_eq!(git(&repo, &["branch", "--list", "os/*"]), "");
        assert_eq!(Path::new(&server.find(&id).cwd), repo);
        assert!(server.branch_news(&id, "merged"));
        // it goes on in the main checkout, and is told so
        server.send(&id, "et maintenant ?");
        let next = server.process(1);
        assert_eq!(Path::new(&next.launch.cwd), repo);
        assert!(next.launch.worktree.is_none());
        let told = next.sent()[0].clone();
        assert!(told.ends_with("et maintenant ?") && told != "et maintenant ?", "{told}");
        server.stop().await;
    })
    .await;
}

/// a base that moves on during the merge is caught up once, then the card says so
#[tokio::test]
async fn a_base_that_moves_is_caught_up_once() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        server.asked_to_merge(&id, "pay.ts", "pay\n").await;
        commit(&repo, "other.ts", "other\n");
        server.turn(0, &id);
        until("the catch up", || server.merge_card(&id)["retried"] == true).await;
        assert_eq!(server.process(0).last_sent(), (st().prompt.catch_up)("main", "main"));
        commit(&repo, "third.ts", "third\n");
        server.turn(0, &id);
        assert_eq!(server.failed(&id).await, json!({ "step": "failed", "problem": { "kind": "behind" } }));
        server.stop().await;
    })
    .await;
}

/// refuses to merge over uncommitted changes of the main checkout in the same files
#[tokio::test]
async fn refuses_to_merge_over_uncommitted_changes() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        commit(server.worktree(&id).root, "app.ts", "export const a = 2;\n");
        server.turn(0, &id);
        server.ahead(&id).await;
        write(repo.join("app.ts"), "export const a = 3;\n");
        server.manager.merge_branch(&id, false).await.expect("asked");
        server.turn(0, &id);
        assert_eq!(server.failed(&id).await, json!({ "step": "failed", "problem": { "kind": "overlap", "count": 1 } }));
        // nothing moved, nothing lost
        assert_eq!(read(repo.join("app.ts")), "export const a = 3;\n");
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "init");
        server.stop().await;
    })
    .await;
}

/// puts a failed merge aside when the user writes to the session again
#[tokio::test]
async fn puts_a_failed_merge_aside_on_a_new_message() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        commit(server.worktree(&id).root, "app.ts", "export const a = 2;\n");
        server.turn(0, &id);
        server.ahead(&id).await;
        write(repo.join("app.ts"), "export const a = 3;\n");
        server.manager.merge_branch(&id, false).await.expect("asked");
        server.turn(0, &id);
        server.failed(&id).await;
        server.send(&id, "on continue autrement");
        assert!(server.merge_card(&id).is_null());
        server.stop().await;
    })
    .await;
}

/// thrown away from its card, it goes on in the main checkout
#[tokio::test]
async fn thrown_away_it_goes_on_in_the_main_checkout() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        let worktree = server.worktree(&id);
        write(Path::new(&worktree.root).join("draft.ts"), "draft\n");
        assert_eq!(server.manager.discard_branch(&id).await, Err((st().worktree.wait_turn)("Lina")));
        server.turn(0, &id);
        server.manager.discard_branch(&id).await.expect("thrown away");
        assert!(!exists(&worktree.root));
        assert_eq!(Path::new(&server.find(&id).cwd), repo);
        assert!(server.branch_news(&id, "discarded"));
        server.stop().await;
    })
    .await;
}

/// back in the main checkout, none of its worktree's checkpoints can be brought back there
#[tokio::test]
async fn back_in_the_main_checkout_no_checkpoint_of_the_worktree_is_offered() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        let worktree = server.worktree(&id);
        write(Path::new(&worktree.root).join("app.ts"), "in the worktree\n");
        server.turn(0, &id);
        until("the checkpoint", || server.events(&id).iter().any(|ev| ev["k"] == "checkpoint" && ev["turn"] == 1)).await;
        server.manager.discard_branch(&id).await.expect("thrown away");
        let info = server.find(&id);
        assert_eq!((info.checkpoint_from, info.rewound), (None, None));
        assert_eq!(git(&repo, &["status", "--short"]), "");
        server.stop().await;
    })
    .await;
}

/// switched off with work, its branch is kept (wip) and comes back with its conversation
#[tokio::test]
async fn switched_off_with_work_its_branch_is_kept() {
    local(async {
        let Garden { world, repo, server, id } = garden().await;
        let worktree = server.worktree(&id);
        let transcript = project_folder(&server.find(&id).cwd, &world.home).join(format!("{id}.jsonl"));
        write(&transcript, &format!("{}\n", json!({ "type": "user", "message": { "content": TASK } })));
        write(Path::new(&worktree.root).join("pay.ts"), "pay\n");
        server.manager.forget(&id, None).await.expect("switched off");
        assert!(!exists(&worktree.root));
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", &worktree.branch]), "wip: Lina");
        // its conversation is found from the main checkout
        let main = repo.to_string_lossy().into_owned();
        assert!(exists(project_folder(&main, &world.home).join(format!("{id}.jsonl"))));
        let again = server.create(json!({ "cwd": repo, "resumeId": id })).await.id;
        until("the revived worktree", || server.manager.list().iter().any(|session| session.id == again && session.worktree.is_some())).await;
        let revived = server.find(&again);
        assert_eq!(server.worktree(&again).branch, worktree.branch);
        assert_eq!(read(Path::new(&revived.cwd).join("pay.ts")), "pay\n");
        assert!(exists(project_folder(&revived.cwd, &world.home).join(format!("{id}.jsonl"))));
        server.stop().await;
    })
    .await;
}

/// switched off with nothing on its branch, the branch and its folder go; thrown away, they go whatever they hold
#[tokio::test]
async fn switched_off_empty_or_thrown_away_they_go() {
    local(async {
        let world = World::new();
        let (first, second) = (world.repository("one"), world.repository("two"));
        let server = world.server().await;
        let id = server.isolated_in(&first, TASK).await;
        let worktree = server.worktree(&id);
        server.manager.forget(&id, None).await.expect("switched off");
        assert!(!exists(&worktree.root));
        assert_eq!(git(&first, &["branch", "--list", "os/*"]), "");
        let id = server.create(json!({ "cwd": second, "name": "Lina", "text": TASK, "isolate": {} })).await.id;
        server.ready(&id, 2).await;
        let other = server.worktree(&id);
        commit(&other.root, "pay.ts", "pay\n");
        server.manager.forget(&id, Some(ForgetBranch::Discard)).await.expect("thrown away");
        assert!(!exists(&other.root));
        assert_eq!(git(&second, &["branch", "--list", "os/*"]), "");
        server.stop().await;
    })
    .await;
}

/// its changes count from where the branch left its base, commits included
#[tokio::test]
async fn its_changes_count_from_where_it_left_its_base() {
    local(async {
        let Garden { world, repo: _, server, id } = garden().await;
        commit(server.worktree(&id).root, "pay.ts", "pay\nmore\n");
        let (session, base) = (server.find(&id), server.worktree(&id).base);
        let asked = SessionFiles { cwd: &session.cwd, session_id: &id, home: &world.home, base: Some(&base), logged: &[] };
        let changes = session_changes(&asked, |_| true).await;
        let files: Vec<_> = changes.files.iter().map(|file| (Path::new(&file.path).file_name().and_then(|name| name.to_str()), file.added.0)).collect();
        assert_eq!(files, [(Some("pay.ts"), 2.0)]);
        server.stop().await;
    })
    .await;
}

/// the cleaning panel brings a waiting session home; the launcher counts what is left to tidy
#[tokio::test]
async fn the_cleaning_panel_brings_a_waiting_session_home() {
    local(async {
        let Garden { world: _world, repo, server, id } = garden().await;
        let folder = repo.to_string_lossy().into_owned();
        git(&repo, &["branch", "os/old-merged"]);
        // made by Snowkite, as its note says (an os/* branch without one is the user's own)
        git(&repo, &["config", "branch.os/old-merged.openspace-name", "Hugo"]);
        let info = server.manager.folder_info(&folder).await.expect("a repository");
        assert_eq!(info.branch, "main");
        assert_eq!(info.merged.0, 1.0);
        let (_, rows) = server.manager.branches(&folder).await.expect("its branches");
        let mut names: Vec<_> = rows.iter().map(|row| row.branch.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["os/apple-pay-checkout", "os/old-merged"]);
        let chosen: Vec<_> = rows
            .into_iter()
            .map(|row| CleanedBranch { branch: row.branch, folder: row.folder, head: row.head, dirty: row.dirty, local_files: row.local_files, unread: row.unread })
            .collect();
        // at work: left alone
        assert_eq!(server.manager.clean_branches(&folder, &chosen).await, Ok(vec!["os/apple-pay-checkout".to_owned()]));
        assert!(server.find(&id).worktree.is_some());
        server.turn(0, &id);
        assert_eq!(server.manager.clean_branches(&folder, &chosen).await, Ok(vec![]));
        assert!(server.find(&id).worktree.is_none());
        assert_eq!(Path::new(&server.find(&id).cwd), repo);
        assert_eq!(git(&repo, &["branch", "--list", "os/*"]), "");
        server.stop().await;
    })
    .await;
}

/// in a folder outside git, it stays where it is, its message waiting above the field
#[tokio::test]
async fn outside_git_it_stays_its_message_waiting() {
    local(async {
        let world = World::new();
        let folder = world.root.join("plain");
        std::fs::create_dir(&folder).expect("a folder");
        let server = world.server().await;
        let id = server.create(json!({ "cwd": folder, "text": "bonjour", "isolate": {} })).await.id;
        until("the failure", || server.find(&id).state.as_str() == "wait").await;
        assert_eq!(server.processes(), 0);
        assert_eq!(server.find(&id).queued.expect("queued")[0].text, "bonjour");
        assert!(server.noted(&id, st().worktree.not_repo));
        server.stop().await;
    })
    .await;
}
