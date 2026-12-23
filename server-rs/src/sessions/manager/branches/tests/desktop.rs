//! A Claude Desktop conversation, in a worktree of the folder.

use serde_json::json;
use shared::types::ForgetBranch;

use super::*;
use crate::git::worktrees::folder_repo;
use crate::sessions::store::conversations::project_folder;

const C: &str = "7d1c2e3f-0a1b-4c2d-8e3f-9a0b1c2d3e4f";

/// The transcript Claude Desktop left for a session run in `folder`, on `branch`.
fn transcript(world: &World, folder: &Path, branch: &str) {
    let lines = [json!({ "type": "custom-title", "customTitle": "Réparer le login" }), json!({ "type": "user", "gitBranch": branch, "message": { "content": "Le login plante" } })];
    write(kept(world, folder), &lines.map(|line| line.to_string()).join("\n"));
}

/// Where the conversation is kept for this folder.
fn kept(world: &World, folder: &Path) -> PathBuf {
    project_folder(&folder.to_string_lossy(), &world.home).join(format!("{C}.jsonl"))
}

fn desktop_worktree(repo: &Path, name: &str) -> PathBuf {
    repo.join(".claude/worktrees").join(name)
}

async fn resumed(server: &Server, repo: &Path) {
    server.create(json!({ "cwd": repo, "resumeId": C, "text": "On continue" })).await;
}

/// goes on in its worktree, put away like one of Atrium's: thrown away, it goes from Desktop too
#[tokio::test]
async fn goes_on_in_its_worktree_and_is_put_away_like_one_of_atriums() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let desktop = desktop_worktree(&repo, "fix-login");
        git(&repo, &["worktree", "add", "-q", "-b", "claude/fix-login", &desktop.to_string_lossy()]);
        commit(&desktop, "login.ts", "fixed\n");
        transcript(&world, &desktop, "claude/fix-login");
        let server = world.server().await;
        resumed(&server, &repo).await;
        server.ready(C, 1).await;
        let (session, worktree) = (server.find(C), server.worktree(C));
        assert_eq!(Path::new(&session.cwd), desktop);
        assert_eq!(worktree.branch, "claude/fix-login");
        assert_eq!(worktree.base, "main");
        assert!(worktree.borrowed);
        assert_eq!(server.status(C).map(|status| status.ahead.0), Some(1.0));
        assert_ne!(session.name, "Réparer le login", "Desktop's title is not a name");
        assert_eq!(Path::new(&server.process(0).launch.cwd), desktop);
        // told where it works now, and its name here, before the message
        let sent = server.process(0).sent();
        assert_eq!(sent.len(), 1);
        assert!(sent[0].contains("claude/fix-login") && sent[0].ends_with("On continue"), "{}", sent[0]);
        assert!(server.noted(C, "Claude Desktop"));
        // the conversation stays where Desktop keeps it, without a copy in the main folder
        assert!(exists(kept(&world, &desktop)));
        assert!(!exists(kept(&world, &repo)));
        server.turn(0, C);
        until("the end of the turn", || server.find(C).state.as_str() == "wait").await;
        server.manager.discard_branch(C).await.expect("thrown away");
        assert!(!exists(&desktop));
        assert_eq!(git(&repo, &["branch", "--list", "claude/fix-login"]), "");
        assert_eq!(Path::new(&server.find(C).cwd), repo);
        // its conversation goes on from the main folder
        assert!(exists(kept(&world, &repo)));
        server.stop().await;
    })
    .await;
}

/// switched off with work, Desktop's branch is kept as Atrium keeps its own (wip), its folder removed
#[tokio::test]
async fn switched_off_with_work_desktops_branch_is_kept() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let desktop = desktop_worktree(&repo, "fix-login");
        git(&repo, &["worktree", "add", "-q", "-b", "claude/fix-login", &desktop.to_string_lossy()]);
        transcript(&world, &desktop, "claude/fix-login");
        let server = world.server().await;
        resumed(&server, &repo).await;
        server.ready(C, 1).await;
        write(desktop.join("login.ts"), "fixed\n");
        server.manager.forget(C, Some(ForgetBranch::Keep)).await.expect("switched off");
        assert!(!exists(&desktop));
        assert!(git(&repo, &["log", "-1", "--format=%s", "claude/fix-login"]).starts_with("wip: "));
        server.stop().await;
    })
    .await;
}

/// merges back into the branch its Desktop session started from, whatever the main checkout is on
#[tokio::test]
async fn merges_back_into_the_branch_its_desktop_session_started_from() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        git(&repo, &["branch", "dev"]);
        let desktop = desktop_worktree(&repo, "fix-login");
        git(&repo, &["worktree", "add", "-q", "-b", "claude/fix-login", &desktop.to_string_lossy(), "dev"]);
        commit(&desktop, "login.ts", "fixed\n");
        let server = world.server().await;
        let id = server.create(json!({ "cwd": repo, "name": "Lina" })).await.id;
        // the branch Desktop's record names is read by the list (manager/tools), and given here
        let found = folder_repo(&repo).await.expect("git").expect("a repository");
        let root = crate::files::guard::paths::real_path(&desktop).expect("there");
        server.manager.borrow_worktree(&id, found, root, "claude/fix-login", Some("dev".to_owned())).await;
        assert_eq!(server.worktree(&id).base, "dev");
        server.manager.merge_branch(&id, false).await.expect("asked");
        server.turn(0, &id);
        server.merged(&id).await;
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "dev"]), "change login.ts");
        assert_eq!(git(&repo, &["log", "-1", "--format=%s", "main"]), "init");
        server.stop().await;
    })
    .await;
}

// not carried: lists a conversation whose Desktop session is archived as archived, and only that one
// because: the list of conversations and the reading of Claude Desktop's records are carried with them (manager/tools)

/// its worktree gone, it goes on on its branch in a folder made again
#[tokio::test]
async fn its_worktree_gone_a_folder_is_made_again() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let desktop = desktop_worktree(&repo, "fix-login");
        git(&repo, &["worktree", "add", "-q", "-b", "claude/fix-login", &desktop.to_string_lossy()]);
        commit(&desktop, "login.ts", "fixed\n");
        git(&repo, &["worktree", "remove", &desktop.to_string_lossy()]);
        transcript(&world, &desktop, "claude/fix-login");
        let server = world.server().await;
        resumed(&server, &repo).await;
        server.ready(C, 1).await;
        let worktree = server.worktree(C);
        assert_eq!(worktree.branch, "claude/fix-login");
        assert!(!worktree.borrowed);
        assert!(exists(Path::new(&worktree.root).join("login.ts")));
        assert!(exists(kept(&world, Path::new(&server.find(C).cwd))), "its conversation is where --resume looks");
        server.stop().await;
    })
    .await;
}

/// neither its worktree nor its branch left: it goes on in the main folder, its conversation copied there
#[tokio::test]
async fn neither_left_it_goes_on_in_the_main_folder() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let desktop = desktop_worktree(&repo, "gone");
        transcript(&world, &desktop, "claude/gone");
        let server = world.server().await;
        resumed(&server, &repo).await;
        until("the process", || server.processes() == 1).await;
        assert_eq!(Path::new(&server.find(C).cwd), repo);
        assert!(server.find(C).worktree.is_none());
        assert!(exists(kept(&world, &repo)));
        assert!(exists(kept(&world, &desktop)));
        server.stop().await;
    })
    .await;
}
