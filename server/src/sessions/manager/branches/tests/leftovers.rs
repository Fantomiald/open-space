//! What closed sessions leave: only what is made again goes, and only where nobody works.

use super::*;
use crate::base::now_ms;

const DAY: f64 = 86_400_000.0;
const HOUR: f64 = 3_600_000.0;
const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";
const CLOSED: &str = "0f6b1f5e-2d0c-4d53-9a5e-3b0a1c2d3e4f";

/// Installed packages, build output and the user's own ignored files, in a checkout.
fn filled(folder: &Path) {
    write(folder.join("package.json"), "{}");
    write(folder.join("node_modules/left-pad/index.js"), "x");
    write(folder.join("native/target/CACHEDIR.TAG"), TAG);
    write(folder.join("native/target/debug/app"), "x");
    write(folder.join("dist/by-hand.txt"), "x");
    write(folder.join(".env"), "KEY=1");
}

/// A repository "garden", and beside it a worktree made by hand, both filled; the caches are to be emptied.
async fn garden_by_hand() -> (World, PathBuf, PathBuf, Server) {
    let world = World::new();
    let repo = world.repository("garden");
    commit(&repo, ".gitignore", "node_modules/\ntarget/\ndist/\n.env\n");
    let copy = world.root.join("copy");
    git(&repo, &["worktree", "add", "-q", "-b", "copy", &copy.to_string_lossy()]);
    filled(&repo);
    filled(&copy);
    let server = world.server().await;
    server.deps.choices.borrow_mut().clean_caches = true;
    (world, repo, copy, server)
}

fn later() -> f64 {
    now_ms() as f64 + 2.0 * DAY
}

/// empties the caches of a worktree nobody uses, and nothing else
#[tokio::test]
async fn empties_the_caches_of_a_worktree_nobody_uses() {
    local(async {
        let (_world, repo, copy, server) = garden_by_hand().await;
        write(copy.join("draft.ts"), "x");
        assert_eq!(server.manager.clean_caches(now_ms() as f64).await, 0, "used today");
        assert!(exists(copy.join("node_modules")));
        server.manager.clean_caches(later()).await;
        assert!(!exists(copy.join("node_modules")) && !exists(copy.join("native/target")));
        for kept in ["draft.ts", "package.json", "dist/by-hand.txt", ".env", "app.ts"] {
            assert!(exists(copy.join(kept)), "{kept}");
        }
        assert!(exists(repo.join("node_modules")) && exists(repo.join("native/target")), "a main checkout is never touched");
        server.stop().await;
    })
    .await;
}

/// empties what was built after three hours, the installed packages only after a day
#[tokio::test]
async fn empties_builds_before_packages() {
    local(async {
        let (_world, _repo, copy, server) = garden_by_hand().await;
        server.manager.clean_caches(now_ms() as f64 + 2.0 * HOUR).await;
        assert!(exists(copy.join("native/target")));
        server.manager.clean_caches(now_ms() as f64 + 4.0 * HOUR).await;
        assert!(!exists(copy.join("native/target")) && exists(copy.join("node_modules")));
        server.stop().await;
    })
    .await;
}

/// leaves everything when the user turned it off
#[tokio::test]
async fn leaves_the_caches_when_turned_off() {
    local(async {
        let (_world, _repo, copy, server) = garden_by_hand().await;
        server.deps.choices.borrow_mut().clean_caches = false;
        assert_eq!(server.manager.clean_caches(later()).await, 0);
        assert!(exists(copy.join("node_modules")));
        server.stop().await;
    })
    .await;
}

/// leaves the worktree of an open session, even one waiting for days
#[tokio::test]
async fn leaves_the_worktree_of_an_open_session() {
    local(async {
        let (_world, _repo, copy, server) = garden_by_hand().await;
        let info = server.create(json!({ "cwd": copy, "name": "Lina", "text": TASK })).await;
        server.manager.clean_caches(later()).await;
        assert!(exists(copy.join("node_modules")));
        server.manager.forget(&info.id, None).await.expect("closed");
        let emptied = async {
            while exists(copy.join("node_modules")) {
                server.manager.clean_caches(later()).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), emptied).await.expect("emptied once its program is gone");
        server.stop().await;
    })
    .await;
}

/// leaves a cache another folder links to, and one git tracks or does not ignore
#[cfg(unix)]
#[tokio::test]
async fn leaves_a_cache_used_from_elsewhere() {
    local(async {
        let (world, _repo, copy, server) = garden_by_hand().await;
        let film = world.root.join("film/app");
        std::fs::create_dir_all(&film).expect("a folder");
        std::os::unix::fs::symlink(copy.join("node_modules"), film.join("node_modules")).expect("a link");
        write(copy.join("vendor/package.json"), "{}");
        write(copy.join("vendor/node_modules/own/index.js"), "x");
        git(&copy, &["add", "-f", "vendor/node_modules/own/index.js"]);
        server.manager.clean_caches(later()).await;
        assert!(exists(copy.join("node_modules")), "linked");
        assert!(exists(copy.join("vendor/node_modules/own/index.js")), "tracked");
        assert!(!exists(copy.join("native/target")), "the others go");
        server.stop().await;
    })
    .await;
}

/// leaves a worktree a program has a file open in
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[tokio::test]
async fn leaves_a_worktree_a_program_uses() {
    local(async {
        let (_world, _repo, copy, server) = garden_by_hand().await;
        let held = std::fs::File::open(copy.join("app.ts")).expect("the file is there");
        server.manager.clean_caches(later()).await;
        assert!(exists(copy.join("node_modules")));
        drop(held);
        server.manager.clean_caches(later()).await;
        assert!(!exists(copy.join("node_modules")));
        server.stop().await;
    })
    .await;
}

/// empties the folders of closed conversations, never that of an open one, nor what a repository there would show
#[tokio::test]
async fn empties_what_closed_conversations_left() {
    local(async {
        let world = World::new();
        let repo = world.repository("garden");
        let server = world.server().await;
        server.deps.choices.borrow_mut().clean_caches = true;
        let agents = world.base.join("agents");
        *server.deps.agents.borrow_mut() = Some(agents.clone());
        let open = server.create(json!({ "cwd": repo, "name": "Lina", "text": TASK })).await.id;
        let (left, used) = (agents.join("project").join(CLOSED), agents.join("project").join(&open));
        for folder in [&left, &used] {
            filled(&folder.join("scratchpad"));
        }
        let clone = left.join("scratchpad/clone");
        write(clone.join("package.json"), "{}");
        write(clone.join("node_modules/own.js"), "x");
        git(&clone, &["init", "-q"]);
        write(agents.join("project/notes/node_modules/own.js"), "x");
        write(agents.join("project/notes/package.json"), "{}");
        server.manager.clean_caches(later()).await;
        assert!(!exists(left.join("scratchpad/node_modules")) && !exists(left.join("scratchpad/native/target")));
        assert!(exists(left.join("scratchpad/dist/by-hand.txt")));
        assert!(exists(clone.join("node_modules/own.js")), "git does not ignore it");
        assert!(exists(used.join("scratchpad/node_modules")), "still open");
        assert!(exists(agents.join("project/notes/node_modules")), "not a conversation");
        server.stop().await;
    })
    .await;
}

/// finds the repository again once its last session is closed
#[tokio::test]
async fn cleans_a_project_without_any_open_session() {
    local(async {
        let (_world, _repo, copy, server) = garden_by_hand().await;
        assert!(server.manager.list().is_empty());
        server.manager.clean_caches(later()).await;
        assert!(!exists(copy.join("node_modules")));
        server.stop().await;
    })
    .await;
}
