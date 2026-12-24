use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use atrium_core::help::preferences::Preferences;
use serde_json::{Map, Value, json};

use super::{carry, places};

/// The port `fixtures/write.cjs` wrote on.
const PORT: u16 = 4291;
const DATABASE: &str = "Local Storage/leveldb";

/// A folder of its own, gone at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!("atrium-old-data-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn old(&self) -> PathBuf {
        self.0.join("open-space")
    }

    fn new_app(&self) -> PathBuf {
        self.0.join("Atrium")
    }

    /// A copy of the folder the installed app wrote.
    fn installed() -> Self {
        let folder = Self::new();
        copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/desktop/old_data/fixtures/userData"), &folder.old());
        folder
    }

    fn carry(&self) -> Option<String> {
        carry(&self.old(), &self.new_app(), PORT)
    }

    fn database(&self, ending: &str) -> PathBuf {
        let files = fs::read_dir(self.old().join(DATABASE)).unwrap().map(|entry| entry.unwrap().path());
        files.filter(|path| path.file_name().unwrap().to_str().unwrap().ends_with(ending)).max().expect(ending)
    }

    /// What the new app has kept, the mark that it was done aside.
    fn kept(&self) -> Map<String, Value> {
        let mut kept = preferences(&self.new_app());
        kept.remove("poste:carried");
        kept
    }

    fn done(&self) -> bool {
        preferences(&self.new_app()).contains_key("poste:carried")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn preferences(folder: &Path) -> Map<String, Value> {
    fs::read(folder.join("preferences.json")).map(|bytes| serde_json::from_slice(&bytes).unwrap()).unwrap_or_default()
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::write(target, fs::read(entry.path()).unwrap()).unwrap();
        }
    }
}

/// Every file under `folder`: its bytes and when it was written.
fn all(folder: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).into_iter().flatten().map(Result::unwrap) {
        if entry.path().is_dir() {
            found.extend(all(&entry.path()));
        } else {
            found.insert(entry.path(), (fs::read(entry.path()).unwrap(), entry.metadata().unwrap().modified().unwrap()));
        }
    }
    found
}

fn written() -> Map<String, Value> {
    serde_json::from_str(include_str!("fixtures/values.json")).unwrap()
}

fn cut(file: &Path) {
    let bytes = fs::read(file).unwrap();
    fs::write(file, &bytes[..bytes.len() / 2]).unwrap();
}

#[test]
fn a_folder_made_by_the_installed_app_gives_every_value_back_and_is_not_touched() {
    let folder = Folder::installed();
    let before = all(&folder.old());
    assert_eq!(folder.carry(), None);
    assert_eq!(folder.kept(), written());
    assert!(folder.done());
    for file in ["window.json", "out-windows.json"] {
        assert_eq!(fs::read(folder.new_app().join(file)).unwrap(), fs::read(folder.old().join(file)).unwrap(), "{file}");
    }
    assert_eq!(all(&folder.old()), before);
    // the copy of the database that was read is gone
    let names: Vec<_> = all(&folder.new_app()).into_keys().map(|path| path.file_name().unwrap().to_owned()).collect();
    assert_eq!(names, ["carry.lock", "out-windows.json", "preferences.json", "window.json"]);
}

#[test]
fn a_second_run_writes_nothing_new() {
    let folder = Folder::installed();
    folder.carry();
    let first = all(&folder.new_app());
    // what the old app wrote since is not taken either
    fs::write(folder.old().join("window.json"), "{}").unwrap();
    assert_eq!(folder.carry(), None);
    assert_eq!(all(&folder.new_app()), first);
}

#[test]
fn what_the_new_app_already_holds_is_not_written_over() {
    let folder = Folder::installed();
    let (mut preferences, _) = Preferences::open(&folder.new_app());
    preferences.write("listWidth", &500, false).unwrap();
    preferences.write("project", &"/w/acme", false).unwrap();
    preferences.write("dashboard", &Value::Null, false).unwrap();
    fs::write(folder.new_app().join("window.json"), "{\"width\":900}").unwrap();
    assert_eq!(folder.carry(), None);
    let kept = folder.kept();
    assert_eq!(kept["poste:listWidth"], json!(500));
    assert_eq!(kept["poste:project"], json!("/w/acme"));
    assert_eq!(kept["poste:dashboard"], Value::Null);
    assert_eq!(kept["poste:terminalHeight"], json!(260));
    assert_eq!(fs::read(folder.new_app().join("window.json")).unwrap(), b"{\"width\":900}");
}

#[test]
fn without_the_installed_apps_folder_the_start_is_clean_and_said_once() {
    let folder = Folder::new();
    let line = folder.carry().expect("a line");
    assert!(line.contains("open-space") && !line.contains('\n'), "{line}");
    assert!(folder.kept().is_empty());
    assert_eq!(folder.carry(), None);
}

#[test]
fn a_missing_database_is_said_and_the_rest_carried_then_tried_again() {
    let folder = Folder::installed();
    let database = folder.old().join(DATABASE);
    let aside = folder.0.join("aside");
    fs::rename(&database, &aside).unwrap();
    let line = folder.carry().expect("a line");
    assert!(line.contains("Local Storage") && !line.contains('\n'), "{line}");
    assert!(folder.kept().is_empty() && !folder.done());
    assert!(folder.new_app().join("window.json").exists());
    assert!(!database.exists(), "nothing is made in the old folder");
    fs::rename(&aside, &database).unwrap();
    assert_eq!(folder.carry(), None);
    assert_eq!(folder.kept(), written());
}

#[test]
fn a_cut_database_gives_a_clean_start_and_one_line_never_part_of_the_values() {
    for ending in [".ldb", "CURRENT", "MANIFEST-000001"] {
        let folder = Folder::installed();
        cut(&folder.database(ending));
        let before = all(&folder.old());
        let line = folder.carry().expect(ending);
        assert!(line.contains("Local Storage") && !line.contains('\n'), "{line}");
        assert!(folder.kept().is_empty() && !folder.done(), "{ending}: {:?}", folder.kept().keys());
        assert_eq!(all(&folder.old()), before);
    }
}

#[test]
fn a_log_cut_short_gives_what_was_written_before_the_cut() {
    // as the installed app itself reads it after it was killed while writing: the last change is lost
    let folder = Folder::installed();
    let log = folder.database(".log");
    let bytes = fs::read(&log).unwrap();
    fs::write(&log, &bytes[..bytes.len() - 5]).unwrap();
    let line = folder.carry().expect("a line");
    assert!(line.contains("cut short") && !line.contains('\n'), "{line}");
    assert_eq!(folder.kept()["poste:terminalHeight"], json!(260));
    assert!(folder.done());
}

#[test]
fn a_cut_window_file_is_left_out_and_said() {
    let folder = Folder::installed();
    cut(&folder.old().join("window.json"));
    let line = folder.carry().expect("a line");
    assert!(line.contains("window.json") && !line.contains('\n'), "{line}");
    assert!(!folder.new_app().join("window.json").exists() && !folder.done());
    assert!(folder.new_app().join("out-windows.json").exists());
    assert_eq!(folder.kept(), written());
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_gives_one_line_and_is_read_at_a_later_start() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::installed();
    let table = folder.database(".ldb");
    fs::set_permissions(&table, fs::Permissions::from_mode(0o000)).unwrap();
    let line = folder.carry().expect("a line");
    assert!(line.contains("Local Storage") && !line.contains('\n'), "{line}");
    assert!(folder.kept().is_empty() && !folder.done());
    fs::set_permissions(&table, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(folder.carry(), None);
    assert_eq!(folder.kept(), written());
}

#[test]
fn preferences_that_cannot_be_read_are_left_alone() {
    let folder = Folder::installed();
    fs::create_dir_all(folder.new_app().join("preferences.json/inside")).unwrap();
    let line = folder.carry().expect("a line");
    assert!(line.contains("preferences") && !line.contains('\n'), "{line}");
    assert!(folder.new_app().join("preferences.json/inside").exists());
}

#[test]
fn starts_at_the_same_moment_carry_every_value() {
    for _ in 0..20 {
        let folder = Folder::installed();
        let lines: Vec<_> = std::thread::scope(|scope| {
            let starts: Vec<_> = (0..4).map(|_| scope.spawn(|| folder.carry())).collect();
            starts.into_iter().map(|start| start.join().unwrap()).collect()
        });
        assert_eq!(lines, [None, None, None, None]);
        assert_eq!(folder.kept(), written());
        assert!(folder.done());
    }
}

#[test]
fn a_new_folder_that_cannot_be_made_is_said() {
    let folder = Folder::installed();
    fs::write(folder.new_app(), "a file where the folder goes").unwrap();
    let line = folder.carry().expect("a line");
    assert!(line.contains("Atrium") && !line.contains('\n'), "{line}");
}

#[test]
fn a_port_the_installed_app_never_used_is_said() {
    let folder = Folder::installed();
    let line = carry(&folder.old(), &folder.new_app(), 4848).expect("a line");
    assert!(line.contains("127.0.0.1:4848"), "{line}");
    assert!(folder.kept().is_empty());
}

#[test]
fn only_an_installed_app_reads_the_folders_of_this_computer() {
    let none = |_: &str| None;
    let built = Path::new("/w/atrium/native/target/release/atrium-rune");
    assert_eq!(places(built, &none), None);
    // one folder alone is not enough: a try never writes into the real app's folder
    let old_only = |name: &str| (name == "ATRIUM_OLD_DATA").then(|| OsString::from("/tmp/old"));
    assert_eq!(places(built, &old_only), None);
    let both = |name: &str| match name {
        "ATRIUM_OLD_DATA" => Some(OsString::from("/tmp/old")),
        "ATRIUM_DATA" => Some(OsString::from("/tmp/new")),
        _ => None,
    };
    assert_eq!(places(built, &both), Some(("/tmp/old".into(), "/tmp/new".into())));
}

/// A deb or an AppImage has no uninstaller to tell it by: it is the program with the server beside it, as packaged.
#[cfg(target_os = "linux")]
#[test]
fn the_packaged_linux_app_is_an_installed_one() {
    let folder = Folder::new();
    let home = |name: &str| (name == "HOME").then(|| OsString::from("/home/someone"));
    let exe = folder.0.join("atrium");
    assert_eq!(places(&exe, &home), None, "a program alone is a build");
    let server = folder.0.join("resources/app/server/index.js");
    fs::create_dir_all(server.parent().unwrap()).unwrap();
    fs::write(server, "").unwrap();
    let config = Path::new("/home/someone/.config");
    assert_eq!(places(&exe, &home), Some((config.join("open-space"), config.join("Atrium"))));
}

#[cfg(target_os = "macos")]
#[test]
fn the_installed_app_reads_open_space_and_writes_atrium() {
    let home = |name: &str| (name == "HOME").then(|| OsString::from("/Users/someone"));
    let inside = Path::new("/Applications/Atrium.app/Contents/MacOS/atrium-rune");
    let support = Path::new("/Users/someone/Library/Application Support");
    assert_eq!(places(inside, &home), Some((support.join("open-space"), support.join("Atrium"))));
}
