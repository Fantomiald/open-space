use std::fs;
use std::path::{Path, PathBuf};

use shared::types::{FileAction, FileEntry, Unreadable};

use super::files::*;
use super::journal::version_of;
use crate::files::guard::hidden::{CASELESS, closed_to_explorer, in_data_dir, key_paths};
use crate::files::guard::paths::tests::{link, put, temporary};

struct Project {
    _folder: tempfile::TempDir,
    base: PathBuf,
    root: PathBuf,
    trash: PathBuf,
}

fn project() -> Project {
    let (folder, base) = temporary();
    let (root, trash) = (base.join("project"), base.join("Trash"));
    for made in [root.join("src/lib"), root.join(".git"), trash.clone(), base.join("outside")] {
        fs::create_dir_all(made).unwrap();
    }
    put(base.join("outside/secret.txt"), "secret");
    put(root.join("README.md"), "# Hello\n");
    put(root.join("file10.ts"), "");
    put(root.join("file2.ts"), "");
    fs::write(root.join("logo.png"), [137, 80, 78, 71, 0, 1]).unwrap();
    link(base.join("outside/secret.txt"), root.join("leak.txt"));
    link(base.join("outside"), root.join("leak"));
    link(root.join("src"), root.join("sources"));
    Project { _folder: folder, base, root, trash }
}

fn listed(root: &Path, relative: &str) -> Option<Vec<(String, bool)>> {
    list_folder(root, relative, &nothing_closed).map(|entries| entries.into_iter().map(|FileEntry { name, folder }| (name, folder)).collect())
}

fn entries(of: &[(&str, bool)]) -> Vec<(String, bool)> {
    of.iter().map(|(name, folder)| ((*name).to_owned(), *folder)).collect()
}

fn read(root: &Path, relative: &str) -> shared::types::SessionFile {
    read_session_file(root, relative, &nothing_closed).unwrap()
}

fn new_file(folder: &str, name: &str) -> FileAction {
    FileAction::NewFile { folder: folder.into(), name: name.into() }
}

fn new_folder(folder: &str, name: &str) -> FileAction {
    FileAction::NewFolder { folder: folder.into(), name: name.into() }
}

fn rename(path: &str, name: &str) -> FileAction {
    FileAction::Rename { path: path.into(), name: name.into() }
}

fn delete(path: &str) -> FileAction {
    FileAction::Delete { path: path.into() }
}

async fn change(project: &Project, action: FileAction) -> Result<Vec<String>, String> {
    change_files(&project.root, &action, Some(&project.trash), &nothing_closed).await
}

/// lists folders first, then files in a person’s order, without .git or links leading out
#[test]
fn lists_folders_first() {
    let project = project();
    put(project.root.join(".DS_Store"), "");
    assert_eq!(listed(&project.root, ""), Some(entries(&[("sources", true), ("src", true), ("file2.ts", false), ("file10.ts", false), ("logo.png", false), ("README.md", false)])));
    assert_eq!(listed(&project.root, "src"), Some(entries(&[("lib", true)])));
    assert_eq!(listed(&project.root, "leak"), None);
    assert_eq!(listed(&project.root, "gone"), None);
    assert_eq!(listed(&project.root, "README.md"), None);
}

/// reads text, and says why it does not show a binary file
#[test]
fn reads_text_and_says_why_not() {
    let project = project();
    let file = read(&project.root, "README.md");
    assert_eq!((file.path.as_str(), file.text.as_deref(), file.version.as_str()), ("README.md", Some("# Hello\n"), version_of("# Hello\n").as_str()));
    assert_eq!((file.unreadable, file.size), (None, None));
    let binary = read(&project.root, "logo.png");
    assert_eq!((binary.unreadable, binary.size.map(|size| size.0), binary.text), (Some(Unreadable::Binary), Some(6.0), None));
    assert_eq!(read(&project.root, "leak.txt").unreadable, Some(Unreadable::Missing));
    assert_eq!(read(&project.root, "src").unreadable, Some(Unreadable::Missing));
}

#[test]
fn opens_up_to_two_megabytes_and_no_more() {
    let project = project();
    put(project.root.join("big.txt"), &"a".repeat(MAX_SESSION_FILE));
    assert_eq!(read(&project.root, "big.txt").unreadable, None);
    put(project.root.join("big.txt"), &"a".repeat(MAX_SESSION_FILE + 1));
    let big = read(&project.root, "big.txt");
    assert_eq!((big.unreadable, big.size.map(|size| size.0)), (Some(Unreadable::TooBig), Some((MAX_SESSION_FILE + 1) as f64)));
    let version = version_of("x");
    let refused = write_session_file(&project.root, "README.md", &"é".repeat(MAX_SESSION_FILE / 2 + 1), &version, &nothing_closed);
    assert_eq!(refused.unwrap_err(), crate::i18n::st().files.too_big);
}

/// a file in another encoding is shown, and never written over
#[test]
fn a_file_not_in_utf8_is_read_only() {
    let project = project();
    let file = project.root.join("legacy.php");
    let before = b"// caf\xe9\n$a = 1;\n";
    fs::write(&file, before).unwrap();
    let opened = read(&project.root, "legacy.php");
    assert!(opened.not_utf8 && opened.text.is_some());
    let refused = write_session_file(&project.root, "legacy.php", "$a = 2;\n", &opened.version, &nothing_closed);
    assert_eq!(refused.unwrap_err(), crate::i18n::st().files.not_utf8);
    assert_eq!(fs::read(&file).unwrap(), before);
}

/// saves from the version read, and gives the file back when it changed meanwhile
#[test]
fn saves_from_the_version_read() {
    let project = project();
    let root = &project.root;
    let save = |relative: &str, text: &str, version: &str| write_session_file(root, relative, text, version, &nothing_closed);
    let (saved, file) = save("README.md", "# Mine\n", &read(root, "README.md").version).unwrap();
    assert!(saved);
    fs::write(root.join("README.md"), "# The session’s\n").unwrap();
    let (saved, refused) = save("README.md", "# Mine again\n", &file.version).unwrap();
    assert!(!saved);
    assert_eq!(refused.text.as_deref(), Some("# The session’s\n"));
    assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "# The session’s\n");
    fs::remove_file(root.join("README.md")).unwrap();
    assert!(save("README.md", "# Back\n", &refused.version).unwrap().0, "a file deleted meanwhile is written again");
    assert_eq!(fs::read_to_string(root.join("README.md")).unwrap(), "# Back\n");
    assert!(save("leak.txt", "x", &version_of("secret")).is_err());
    assert_eq!(fs::read_to_string(project.base.join("outside/secret.txt")).unwrap(), "secret");
    assert!(save("leak/secret.txt", "x", &version_of("secret")).is_err());
    assert!(save("leak/new.txt", "x", &version_of("")).is_err());
    assert!(save("../outside/new.txt", "x", &version_of("")).is_err());
    // something made there meanwhile is never replaced
    assert!(save("src", "x", &version_of("")).is_err());
    assert!(!project.base.join("outside/new.txt").exists());
}

/// makes, renames and puts in the Trash files and folders, and never what is taken or outside
#[tokio::test]
async fn makes_renames_and_deletes() {
    let project = project();
    let root = &project.root;
    assert_eq!(change(&project, new_file("src", "index.ts")).await, Ok(vec!["src".to_owned()]));
    assert_eq!(fs::read_to_string(root.join("src/index.ts")).unwrap(), "");
    change(&project, new_folder("", "docs")).await.unwrap();
    assert!(change(&project, new_file("", "docs")).await.unwrap_err().contains("docs"));
    assert!(change(&project, new_file("leak", "x")).await.is_err());
    assert!(!project.base.join("outside/x").exists());
    assert_eq!(change(&project, rename("src/index.ts", "main.ts")).await, Ok(vec!["src".to_owned()]));
    assert!(root.join("src/main.ts").exists());
    assert!(change(&project, rename("file2.ts", "file10.ts")).await.unwrap_err().contains("file10"));
    assert_eq!(change(&project, delete("docs")).await, Ok(vec![String::new()]));
    assert!(project.trash.join("docs").is_dir());
    change(&project, delete("leak")).await.unwrap();
    assert!(project.base.join("outside/secret.txt").exists(), "a link is deleted, not what it leads to");
    assert!(fs::symlink_metadata(root.join("leak")).is_err());
    assert!(change(&project, delete("")).await.is_err());
    assert!(change(&project, delete("sources/..")).await.is_err());
    assert!(change(&project, new_file("", "../x")).await.is_err());
    assert!(!project.base.join("x").exists());
}

#[test]
fn takes_only_names_of_one_entry() {
    for good in ["a", ".env", "a b.txt", "...rest", &"é".repeat(255)] {
        assert!(is_entry_name(good), "{good}");
    }
    for bad in ["", ".", "..", "a/b", "a\\b", "a\0b", " a", "a ", "a\n", &"a".repeat(256), &"😀".repeat(128)] {
        assert!(!is_entry_name(bad), "{bad:?}");
    }
    // on Windows "C:x" would be a path of another drive, and "a:b" a hidden stream of the file "a"
    assert_eq!(is_entry_name("C:x"), !cfg!(windows));
}

/// A change of case is the same entry on a Mac's disk; elsewhere it may be another file, which must not be replaced.
#[tokio::test]
async fn never_replaces_another_file_whose_name_differs_by_its_case() {
    let project = project();
    let root = &project.root;
    put(root.join("case.txt"), "lower");
    if root.join("CASE.txt").exists() {
        change(&project, rename("case.txt", "Case.txt")).await.unwrap();
        assert!(fs::read_dir(root).unwrap().any(|entry| entry.unwrap().file_name() == "Case.txt"));
    } else {
        put(root.join("Case.txt"), "upper");
        assert!(change(&project, rename("case.txt", "Case.txt")).await.is_err());
        assert_eq!(fs::read_to_string(root.join("Case.txt")).unwrap(), "upper");
        assert_eq!(fs::read_to_string(root.join("case.txt")).unwrap(), "lower");
    }
}

#[test]
fn shows_a_file_with_the_program_of_the_system() {
    let file = Path::new("/a folder/b.txt");
    let (program, args) = reveal_command(file);
    let args: Vec<_> = args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
    if cfg!(target_os = "macos") {
        assert_eq!((program, args), ("open", vec!["-R".to_owned(), "/a folder/b.txt".to_owned()]));
    } else if cfg!(windows) {
        assert_eq!((program, args), ("explorer.exe", vec!["/select,/a folder/b.txt".to_owned()]));
    } else {
        assert_eq!((program, args), ("xdg-open", vec!["/a folder".to_owned()]));
    }
}

/// An OFFICE_DIR in a home that is a session's folder.
fn office() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (folder, home) = temporary();
    let office = home.join(".open-space");
    for file in ["secret", "accounts/a1/.credentials.json", "uploads/photo.png", "mods/sales/index.html", "old.json.before-reorg", "attachments/a.png", "logs/s1.jsonl"] {
        put(office.join(file), "x");
    }
    put(home.join("project/README.md"), "# hi");
    (folder, home, office)
}

/// shows the computer’s explorer OFFICE_DIR without its keys, and a device none of it
#[test]
fn shows_office_dir_without_its_keys() {
    let (_folder, _home, office) = office();
    let keys = key_paths(&office);
    let names = |from_device| {
        let closed = closed_to_explorer(&office, &keys, from_device);
        list_folder(&office, "", &closed).map(|entries| entries.into_iter().map(|entry| entry.name).collect::<Vec<_>>())
    };
    assert_eq!(names(false), Some(["accounts", "attachments", "logs", "mods", "uploads", "old.json.before-reorg"].map(str::to_owned).to_vec()));
    assert_eq!(names(true), None);
    let desk = closed_to_explorer(&office, &keys, false);
    assert_eq!(file_at(&office, "accounts/a1/.credentials.json", &desk), None);
    assert_eq!(read_session_file(&office, "secret", &desk).unwrap().unreadable, Some(Unreadable::Missing));
}

/// keeps a device’s file explorer out of OFFICE_DIR when a root holds it
#[tokio::test]
async fn keeps_a_device_out_of_office_dir() {
    let (_folder, home, office) = office();
    let data = office.clone();
    let closed = move |real: &Path| in_data_dir(real, &data, CASELESS);
    let names: Vec<_> = list_folder(&home, "", &closed).unwrap().into_iter().map(|entry| entry.name).collect();
    assert_eq!(names, ["project"]);
    assert_eq!(list_folder(&home, ".open-space", &closed), None);
    assert_eq!(read_session_file(&home, ".open-space/secret", &closed).unwrap().unreadable, Some(Unreadable::Missing));
    assert_eq!(file_at(&home, ".open-space/accounts/a1/.credentials.json", &closed), None);
    assert_eq!(file_at(&home, ".open-space/uploads/photo.png", &closed), Some(office.join("uploads/photo.png")), "the uploads stay readable");
    let trash = home.join("Trash");
    assert!(change_files(&home, &delete(".open-space"), Some(&trash), &closed).await.is_err());
    let finder = super::file_mentions::PathFinder::new(std::time::Duration::from_secs(5));
    let found = finder.find(&home, "secret", &closed).await;
    assert!(!found.iter().any(|entry| entry.path.contains(".open-space/secret")), "{found:?}");
}

// not carried: takes only paths from the session’s folder
// because: checking what a page sends is web/messages/, to be carried there
