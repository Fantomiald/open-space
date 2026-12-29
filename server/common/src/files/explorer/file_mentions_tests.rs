use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use shared::types::PathEntry;

use super::file_mentions::*;
use super::files::nothing_closed;
use crate::files::guard::paths::tests::{link, put, temporary};

struct Trees {
    _folder: tempfile::TempDir,
    repo: PathBuf,
    plain: PathBuf,
}

fn git(repo: &Path, args: &[&str]) {
    let done = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.org", "-c", "commit.gpgsign=false"]).args(args).current_dir(repo).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

fn trees() -> Trees {
    let (folder, base) = temporary();
    let (repo, plain) = (base.join("repo"), base.join("plain"));
    put(base.join("outside/secret.txt"), "secret");
    put(repo.join(".gitignore"), "*.log\n");
    for file in ["README.md", "src/app.ts", "src/lib/util.ts", "old.ts"] {
        put(repo.join(file), "");
    }
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    // after the commit: new, ignored, a dependency folder .gitignore forgot, a file deleted, a link leading out
    for file in ["notes/todo.md", "debug.log", "node_modules/pkg/index.js"] {
        put(repo.join(file), "");
    }
    fs::remove_file(repo.join("old.ts")).unwrap();
    link(base.join("outside/secret.txt"), repo.join("leak.txt"));
    for file in ["top.txt", "a/b/deep.txt", "node_modules/pkg/index.js", ".git/HEAD"] {
        put(plain.join(file), "");
    }
    Trees { _folder: folder, repo, plain }
}

fn sorted(entries: &[PathEntry]) -> Vec<String> {
    let mut shown: Vec<String> = entries.iter().map(|entry| format!("{}{}", entry.path, if entry.folder { "/" } else { "" })).collect();
    shown.sort();
    shown
}

/// takes git’s list in a repository: tracked and new files, their folders, without what is ignored or node_modules
#[tokio::test]
async fn takes_the_list_of_git() {
    let trees = trees();
    let listed = sorted(&list_paths(&trees.repo).await);
    for wanted in ["src/", "src/lib/", "src/lib/util.ts", "notes/todo.md"] {
        assert!(listed.iter().any(|entry| entry == wanted), "{wanted}: {listed:?}");
    }
    assert!(!listed.iter().any(|entry| entry == "debug.log"), ".gitignore is followed");
    assert!(!listed.iter().any(|entry| entry.starts_with("node_modules")));
}

/// lists from the session’s folder when it is inside a repository, never above it
#[tokio::test]
async fn lists_from_the_folder_of_the_session() {
    let trees = trees();
    assert_eq!(sorted(&list_paths(&trees.repo.join("src")).await), ["app.ts", "lib/", "lib/util.ts"]);
}

/// walks a folder outside git, without .git or node_modules
#[tokio::test]
async fn walks_a_folder_outside_git() {
    let trees = trees();
    assert_eq!(sorted(&list_paths(&trees.plain).await), ["a/", "a/b/", "a/b/deep.txt", "top.txt"]);
}

/// answers a query with paths that are there and inside the folder
#[tokio::test]
async fn answers_with_paths_that_are_there() {
    let trees = trees();
    let finder = PathFinder::new(Duration::ZERO);
    let paths = async |root: &Path, query: &str| finder.find(root, query, &nothing_closed).await.into_iter().map(|entry| entry.path).collect::<Vec<_>>();
    assert_eq!(finder.find(&trees.repo, "util", &nothing_closed).await, [PathEntry { path: "src/lib/util.ts".into(), folder: false }]);
    assert_eq!(paths(&trees.repo, "old").await, Vec::<String>::new(), "deleted, though git still has it");
    assert_eq!(paths(&trees.repo, "leak").await, Vec::<String>::new(), "a link leading out");
    assert_eq!(paths(&trees.repo, "debug").await, Vec::<String>::new());
    assert_eq!(paths(&trees.plain, "deep").await, ["a/b/deep.txt"]);
}

#[tokio::test]
async fn reads_a_folder_once_for_the_keystrokes_that_follow() {
    let (_folder, root) = temporary();
    put(root.join("one.txt"), "");
    let finder = PathFinder::new(Duration::from_secs(5));
    let count = async || finder.find(&root, "", &nothing_closed).await.len();
    // a second keystroke before the list is there gets it too
    assert_eq!(tokio::join!(count(), count()), (1, 1));
    put(root.join("two.txt"), "");
    // only now: with the clock stopped, tokio would jump to git's time limit while git runs
    tokio::time::pause();
    for _ in 0..3 {
        tokio::time::advance(Duration::from_secs(4)).await;
        assert_eq!(count().await, 1, "each keystroke keeps it");
    }
    tokio::time::advance(Duration::from_secs(5)).await;
    assert_eq!(count().await, 2);
}

/// Cut off by the time or the size, git's list is still better than a walk that ignores .gitignore.
#[cfg(unix)]
#[tokio::test]
async fn keeps_what_git_said_before_it_stopped_answering() {
    let (_folder, root) = temporary();
    // read by sh, not run itself: Linux refuses to run a file just written while another test starts a process
    let script = |body: &str| {
        let file = root.join("git");
        fs::write(&file, body).unwrap();
        let mut command = tokio::process::Command::new("/bin/sh");
        command.arg(file);
        command
    };
    let said = async |body: &str, limit| git_files(script(body), &root, Duration::from_millis(limit)).await;
    let both = Some(vec!["a".to_owned(), "b".to_owned()]);
    assert_eq!(said("printf 'a\\0b\\0'", 20_000).await, both);
    assert_eq!(said("printf 'a\\0b\\0half'; exec sleep 30", 2_000).await, both, "stopped answering");
    assert_eq!(said("printf 'a\\0b\\0half'; exit 128", 20_000).await, both, "failed");
    assert_eq!(said("exit 128", 20_000).await, None, "outside git");
    assert_eq!(said("exec sleep 30", 200).await, None);
    assert_eq!(
        said("[ \"$GIT_OPTIONAL_LOCKS $GIT_TERMINAL_PROMPT $LC_ALL\" = '0 0 C' ] && printf '%s\\0' \"$*\"", 20_000).await,
        Some(vec!["-c core.quotepath=off -c core.fsmonitor=false ls-files -z --cached --others --exclude-standard".to_owned()])
    );
    assert_eq!(git_files(tokio::process::Command::new(root.join("no-such-git")), &root, Duration::from_secs(1)).await, None);
}

#[tokio::test]
async fn finds_files_without_their_folders() {
    let trees = trees();
    let finder = PathFinder::new(Duration::from_secs(5));
    let found = finder.find_files(&trees.repo, "", &nothing_closed).await;
    assert!(!found.is_empty() && found.iter().all(|entry| !entry.folder), "{found:?}");
    assert_eq!(finder.find_files(&trees.repo, "util", &nothing_closed).await, [PathEntry { path: "src/lib/util.ts".into(), folder: false }]);
}

#[tokio::test]
async fn finds_a_text_in_the_files_of_a_folder_with_or_without_git() {
    let trees = trees();
    for root in [&trees.repo, &trees.plain] {
        put(root.join("src/app.ts"), "import x;\n\n\tconst Total = été;\n");
        put(root.join("src/total.bin"), "total\0");
        put(root.join("node_modules/pkg/index.js"), "total");
        let finder = PathFinder::new(Duration::from_secs(5));
        let found = finder.search(root, "total", &nothing_closed).await;
        let listed: Vec<_> = found.matches.iter().map(|each| (each.path.as_str(), each.line.0, each.text.as_str(), each.start.0, each.length.0)).collect();
        assert_eq!((listed, found.more), (vec![("src/app.ts", 3.0, "const Total = été;", 6.0, 5.0)], false));
        assert_eq!(finder.search(root, "ETE;", &nothing_closed).await.matches.len(), 1);
        assert!(finder.search(root, "t", &nothing_closed).await.matches.is_empty());
        let closed = |real: &Path| real.ends_with("app.ts");
        assert!(finder.search(root, "total", &closed).await.matches.is_empty());
    }
    // a link that leads out of the folder, a file .gitignore leaves out
    put(trees.repo.join("debug.log"), "secret");
    let finder = PathFinder::new(Duration::from_secs(5));
    assert!(finder.search(&trees.repo, "secret", &nothing_closed).await.matches.is_empty());
}

#[tokio::test]
async fn stops_at_enough_places_and_says_there_are_more() {
    let trees = trees();
    put(trees.repo.join("many.txt"), &"total\n".repeat(50));
    let finder = PathFinder::new(Duration::from_secs(5));
    let found = finder.search(&trees.repo, "total", &nothing_closed).await;
    assert_eq!((found.matches.len(), found.more), (20, true));
}
