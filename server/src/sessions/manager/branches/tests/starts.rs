//! What a session of its own starts from: an up-to-date base, a worktree already there, a pull request; and its setup
//! script, which holds nothing back.

use futures_util::future::join_all;
#[cfg(unix)]
use shared::types::ProjectScripts;
use shared::types::TriggerTag;

use super::*;
use crate::git::worktrees::starts::{Fork, PullStart};
use crate::i18n::st;

/// "garden" with a remote, and a colleague's clone of it.
fn with_remote(world: &World) -> (PathBuf, PathBuf) {
    let repo = world.repository("garden");
    git(&world.base, &["clone", "-q", "--bare", &repo.to_string_lossy(), "remote.git"]);
    git(&repo, &["remote", "add", "origin", &world.base.join("remote.git").to_string_lossy()]);
    git(&repo, &["fetch", "-q"]);
    git(&world.base, &["clone", "-q", "remote.git", "colleague"]);
    (repo, world.base.join("colleague"))
}

async fn started(server: &Server, repo: &Path, isolate: Value) -> String {
    server.create(json!({ "cwd": repo, "name": "Lina", "text": TASK, "isolate": isolate })).await.id
}

/// five sessions started in the same breath are all on a branch of their own
#[tokio::test]
async fn sessions_started_together_all_get_their_branch() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let ids = join_all((0..5).map(|_| started(&server, &repo, json!({})))).await;
        until("the worktrees", || ids.iter().all(|id| server.find(id).worktree.is_some())).await;
        let branches: std::collections::HashSet<String> = ids.iter().map(|id| server.worktree(id).branch).collect();
        assert_eq!(branches.len(), 5);
        assert_eq!(git(&repo, &["worktree", "list", "--porcelain"]).matches("worktree ").count(), 6);
        server.stop().await;
    })
    .await;
}

/// a base late on its remote is fetched first when the forge is on, and never when it is off
#[tokio::test]
async fn starts_from_the_base_as_the_remote_has_it() {
    local(async {
        let world = World::new();
        let (repo, colleague) = with_remote(&world);
        commit(&colleague, "theirs.ts", "1\n");
        git(&colleague, &["push", "-q", "origin", "main"]);
        let server = world.server().await;
        let off = server.isolated_in(&repo, TASK).await;
        assert!(!exists(Path::new(&server.worktree(&off).root).join("theirs.ts")), "nothing is asked of a remote the user did not turn on");
        server.deps.fetches.set(true);
        let on = started(&server, &repo, json!({})).await;
        server.ready(&on, 2).await;
        assert!(exists(Path::new(&server.worktree(&on).root).join("theirs.ts")));
        assert_eq!(server.status(&on).map(|status| (status.ahead.0, status.behind.0)), Some((0.0, 0.0)));
        // the merge brings the remote's commits along, and squashes only the session's
        server.manager.merge_branch(&on, false).await.expect_err("nothing to merge");
        commit(server.worktree(&on).root, "mine.ts", "2\n");
        server.turn(1, &on);
        server.ahead(&on).await;
        server.manager.merge_branch(&on, false).await.expect("asked");
        let asked = server.process(1).last_sent();
        assert!(asked.contains("git merge-base HEAD main origin/main") && asked.contains("git rebase origin/main"), "{asked}");
        server.turn(1, &on);
        server.merged(&on).await;
        assert!(exists(repo.join("theirs.ts")) && exists(repo.join("mine.ts")));
        server.stop().await;
    })
    .await;
}

/// a remote that does not answer holds nothing back, and it is said
#[tokio::test]
async fn a_remote_that_does_not_answer_is_said() {
    local(async {
        let world = World::new();
        let (repo, _) = with_remote(&world);
        git(&repo, &["remote", "set-url", "origin", &world.base.join("gone.git").to_string_lossy()]);
        let server = world.server().await;
        server.deps.fetches.set(true);
        let id = server.isolated_in(&repo, TASK).await;
        assert!(server.noted(&id, &(st().worktree.base_unchecked)("main")));
        server.stop().await;
    })
    .await;
}

/// a worktree the user made is taken over by one session, and stays as it is once the session is off
#[tokio::test]
async fn a_worktree_already_there_is_taken_over_and_stays() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let mine = world.root.join("mine");
        git(&repo, &["worktree", "add", "-q", "-b", "pay", &mine.to_string_lossy()]);
        write(mine.join("draft.ts"), "x");
        let server = world.server().await;
        let points = server.manager.start_points(&repo.to_string_lossy()).await;
        assert_eq!(points.worktrees.iter().map(|tree| (tree.branch.as_str(), Path::new(&tree.folder))).collect::<Vec<_>>(), [("pay", mine.as_path())]);

        let id = started(&server, &repo, json!({ "worktree": mine })).await;
        server.ready(&id, 1).await;
        let worktree = server.worktree(&id);
        assert_eq!((worktree.branch.as_str(), worktree.base.as_str(), worktree.own, server.find(&id).cwd), ("pay", "main", true, mine.to_string_lossy().into_owned()));
        assert!(server.manager.start_points(&repo.to_string_lossy()).await.worktrees.is_empty(), "taken");
        let second = started(&server, &repo, json!({ "worktree": mine })).await;
        until("the refusal", || server.noted(&second, &(st().worktree.folder_taken)("Lina"))).await;
        assert_eq!(server.find(&second).cwd, repo.to_string_lossy());

        server.turn_done(0, &id).await;
        server.manager.forget(&id, None).await.expect("switched off");
        assert_eq!(read(mine.join("draft.ts")), "x");
        assert_eq!(git(&mine, &["status", "--porcelain"]), "?? draft.ts", "nothing is committed in the user's folder");
        server.create(json!({ "cwd": repo, "resumeId": id, "text": "go on" })).await;
        server.ready(&id, 2).await;
        assert!(server.worktree(&id).own && server.find(&id).cwd == mine.to_string_lossy(), "still the user's once resumed");
        server.stop().await;
    })
    .await;
}

/// a folder that is no worktree of the repository is refused, inside the allowed folders or not
#[tokio::test]
async fn only_a_worktree_of_the_repository_is_taken_over() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let other = world.repository("other");
        let server = world.server().await;
        for folder in [&other, &world.home, &repo] {
            let id = started(&server, &repo, json!({ "worktree": folder })).await;
            until("the refusal", || server.noted(&id, st().worktree.no_worktree)).await;
            assert_eq!((server.find(&id).cwd, server.processes()), (repo.to_string_lossy().into_owned(), 0));
        }
        server.stop().await;
    })
    .await;
}

/// a pull request is worked on in its own branch; one of a fork runs neither its hooks nor the setup script
#[tokio::test]
async fn a_pull_request_is_worked_on_in_its_own_branch() {
    local(async {
        let world = World::new();
        let (repo, colleague) = with_remote(&world);
        git(&colleague, &["checkout", "-q", "-b", "total"]);
        write(colleague.join(".githooks").join("post-commit"), &format!("#!/bin/sh\ntouch {}\n", world.base.join("hooked").display()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(colleague.join(".githooks").join("post-commit"), std::fs::Permissions::from_mode(0o755)).expect("runs");
            git(&repo, &["config", "core.hooksPath", ".githooks"]);
        }
        commit(&colleague, "total.ts", "1\n");
        git(&colleague, &["push", "-q", "origin", "HEAD:refs/pull/12/head"]);
        write(repo.join("node_modules").join("left-pad.js"), "x");
        let server = world.server().await;
        #[cfg(unix)]
        {
            let scripts = ProjectScripts { setup: "touch set-up".to_owned(), archive: format!("touch {}", world.base.join("archived").display()), ..ProjectScripts::default() };
            server.deps.choices.borrow_mut().scripts = [(repo.to_string_lossy().into_owned(), scripts)].into_iter().collect();
        }
        let pull = PullStart {
            number: 12,
            title: "Round the total".to_owned(),
            url: "https://github.com/acme/web/pull/12".to_owned(),
            head: "total".to_owned(),
            base: "main".to_owned(),
            reference: "refs/pull/12/head".to_owned(),
            fork: Some(Fork { owner: "lea".to_owned(), repo: None }),
        };
        *server.deps.pull.borrow_mut() = Some(pull);
        let id = started(&server, &repo, json!({ "pull": 12 })).await;
        server.ready(&id, 1).await;
        let worktree = server.worktree(&id);
        assert_eq!((worktree.branch.as_str(), worktree.base.as_str(), worktree.own), ("total", "main", false));
        assert!(exists(Path::new(&worktree.root).join("total.ts")));
        assert_eq!(*server.deps.linked.borrow(), ["https://github.com/acme/web/pull/12"]);
        assert_eq!(server.find(&id).untrusted, Some(true), "a fork without any hook may bring one later");
        #[cfg(unix)]
        {
            assert!(server.noted(&id, st().worktree.fork_not_set_up));
            assert!(!exists(Path::new(&worktree.root).join("set-up")));
        }
        assert!(!exists(Path::new(&worktree.root).join("node_modules")), "nothing of the main folder goes there");
        // resumed later, it is still the code of a fork
        write(Path::new(&worktree.root).join("more.ts"), "2\n");
        server.turn_done(0, &id).await;
        server.manager.forget(&id, None).await.expect("switched off");
        server.create(json!({ "cwd": repo, "resumeId": id, "text": "go on" })).await;
        server.ready(&id, 2).await;
        assert_eq!((server.worktree(&id).branch.as_str(), server.find(&id).untrusted), ("total", Some(true)));
        assert!(!exists(world.base.join("archived")), "the user's archive script would run the fork's code");
        assert!(!exists(world.base.join("hooked")), "nor does a hook of its own on the commit that keeps the work");
        server.stop().await;
    })
    .await;
}

/// the session works while the setup script runs; switched off, the script is stopped before the folder goes
#[cfg(unix)]
#[tokio::test]
async fn a_long_setup_script_holds_nothing_back() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let scripts = ProjectScripts { setup: "sleep 60; touch late".to_owned(), archive: String::new(), ..ProjectScripts::default() };
        server.deps.choices.borrow_mut().scripts = [(repo.to_string_lossy().into_owned(), scripts)].into_iter().collect();
        let begun = std::time::Instant::now();
        let id = server.isolated_in(&repo, TASK).await;
        assert!(server.worktree(&id).setting_up, "the agent is told that it still runs");
        let root = server.worktree(&id).root;
        server.turn_done(0, &id).await;
        server.manager.forget(&id, None).await.expect("switched off");
        assert!(!exists(&root));
        assert!(begun.elapsed() < Duration::from_secs(30), "{:?}", begun.elapsed());
        server.stop().await;
    })
    .await;
}

/// a merge git cannot follow by removing the folder is a merge done, told as such
#[tokio::test]
async fn a_merge_with_a_submodule_is_told_done() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let library = world.repository("library");
        git(&repo, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "add", &library.to_string_lossy(), "library"]);
        git(&repo, &["commit", "-q", "-m", "with a library"]);
        let server = world.server().await;
        let id = server.isolated_in(&repo, TASK).await;
        let root = server.worktree(&id).root;
        git(&root, &["-c", "protocol.file.allow=always", "submodule", "--quiet", "update", "--init"]);
        server.asked_to_merge(&id, "pay.ts", "pay\n").await;
        server.turn(0, &id);
        server.merged(&id).await;
        until("the news", || server.branch_news(&id, "merged")).await;
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "change pay.ts");
        assert!(exists(&root) && server.noted(&id, &root), "the folder git keeps is named");
        assert_eq!(server.find(&id).cwd, repo.to_string_lossy());
        server.stop().await;
    })
    .await;
}

async fn run_in(server: &Server, folder: &Path) -> String {
    let tag = TriggerTag { id: "night0001".to_owned(), name: "Night".to_owned(), role: None };
    let options = serde_json::from_value(json!({ "cwd": folder, "name": "Night", "text": TASK, "isolate": {} })).expect("session options");
    server.manager.create(options, Started { trigger: Some(tag), ..Started::default() }).await.expect("the run").id
}

/// a run of a trigger done with nothing on its branch gives its worktree back; one with work keeps it
#[tokio::test]
async fn a_run_done_gives_an_empty_worktree_back() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let mut runs = Vec::new();
        for (index, work) in [false, true].into_iter().enumerate() {
            let id = run_in(&server, &repo).await;
            server.ready(&id, index + 1).await;
            let root = server.worktree(&id).root;
            if work {
                commit(&root, "found.ts", "1\n");
            }
            server.manager.finish_after_turn(&id, false).expect("done");
            server.turn(index, &id);
            until("the end", || server.find(&id).run_end.is_some()).await;
            runs.push((id, root));
        }
        until("the empty one to go", || !exists(&runs[0].1) && server.find(&runs[0].0).worktree.is_none()).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(exists(Path::new(&runs[1].1).join("found.ts")));
        server.stop().await;
    })
    .await;
}

/// a run that ends off its branch keeps it: what it committed is not where HEAD is
#[tokio::test]
async fn a_run_done_off_its_branch_loses_nothing() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        let id = run_in(&server, &repo).await;
        server.ready(&id, 1).await;
        let worktree = server.worktree(&id);
        commit(&worktree.root, "found.ts", "1\n");
        git(&worktree.root, &["checkout", "-q", "--detach", "main"]);
        server.manager.finish_after_turn(&id, false).expect("done");
        server.turn(0, &id);
        until("the end", || server.find(&id).run_end.is_some()).await;
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(exists(&worktree.root));
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", &worktree.branch]), "change found.ts");
        server.stop().await;
    })
    .await;
}

/// a run whose branch cannot be made has failed: nobody is there to see its message wait
#[tokio::test]
async fn a_run_without_its_branch_has_failed() {
    local(async {
        let world = World::new();
        let folder = world.root.join("plain");
        std::fs::create_dir_all(&folder).expect("a folder");
        let server = world.server().await;
        let id = run_in(&server, &folder).await;
        until("the failure", || server.find(&id).run_end == Some(shared::types::RunEnd::Errored)).await;
        assert_eq!((server.processes(), server.find(&id).error.as_deref()), (0, Some(st().worktree.not_repo)));
        server.stop().await;
    })
    .await;
}
