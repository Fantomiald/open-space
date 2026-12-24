use std::fs;

use super::trash::*;
use crate::files::guard::paths::tests::{link, put, temporary};

#[test]
fn takes_the_first_name_nothing_stands_at() {
    let (_folder, trash) = temporary();
    assert_eq!(free_name(&trash, "a.tar.gz"), trash.join("a.tar.gz"));
    for there in ["a.tar.gz", ".env", "docs", "a.tar 2.gz"] {
        put(trash.join(there), "x");
    }
    assert_eq!(free_name(&trash, "a.tar.gz"), trash.join("a.tar 3.gz"));
    assert_eq!(free_name(&trash, ".env"), trash.join(".env 2"));
    assert_eq!(free_name(&trash, "docs"), trash.join("docs 2"));
    link(trash.join("nowhere"), trash.join("dangling"));
    assert_eq!(free_name(&trash, "dangling"), trash.join("dangling 2"), "a link leading nowhere stands there too");
}

#[tokio::test]
async fn moves_a_folder_into_the_trash_and_says_where() {
    let (_folder, base) = temporary();
    let trash = base.join("Trash");
    fs::create_dir(&trash).unwrap();
    put(base.join("docs/a.txt"), "a");
    assert_eq!(move_to_trash(&base.join("docs"), true, Some(&trash)).await.unwrap(), Some(trash.join("docs")));
    assert_eq!(fs::read_to_string(trash.join("docs/a.txt")).unwrap(), "a");
    assert!(!base.join("docs").exists());
    put(base.join("docs/b.txt"), "b");
    assert_eq!(move_to_trash(&base.join("docs"), true, Some(&base.join("none"))).await.unwrap(), None);
    assert!(!base.join("docs").exists() && !base.join("none").exists());
    assert!(move_to_trash(&base.join("gone"), false, Some(&trash)).await.is_err());
}

#[test]
fn copies_to_a_trash_on_another_disk_then_removes() {
    let (_folder, base) = temporary();
    put(base.join("outside/kept.txt"), "kept");
    put(base.join("docs/deep/a.txt"), "a");
    link(base.join("outside"), base.join("docs/out"));
    move_across(&base.join("docs"), &base.join("moved")).unwrap();
    assert!(!base.join("docs").exists());
    assert_eq!(fs::read_to_string(base.join("moved/deep/a.txt")).unwrap(), "a");
    assert_eq!(fs::read_link(base.join("moved/out")).unwrap(), base.join("outside"), "the link, not what it leads to");
    assert!(base.join("outside/kept.txt").exists());
}

/// A pipe would be read for ever: nothing is removed unless all of it was copied.
#[cfg(unix)]
#[test]
fn keeps_what_it_cannot_copy_whole() {
    let (_folder, base) = temporary();
    put(base.join("docs/a.txt"), "a");
    let pipe = std::ffi::CString::new(base.join("docs/pipe").to_string_lossy().into_owned()).unwrap();
    // SAFETY: a path ending with a nul, read by the call only
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    assert!(move_across(&base.join("docs"), &base.join("moved")).is_err());
    assert_eq!(fs::read_to_string(base.join("docs/a.txt")).unwrap(), "a");
}
