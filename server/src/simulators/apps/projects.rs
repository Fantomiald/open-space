//! Which of the sessions' folders hold an app for a phone: only those show the Simulator tab.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::find::{entries_of, skipped};

/// how deep a project is looked for under the session's folder (a monorepo's apps/mobile/ios)
const MAX_DEPTH: usize = 3;
/// the folders read at most for one session: a huge tree is given up on, never walked
const MAX_FOLDERS: usize = 200;
const MAX_READ: u64 = 100_000;
/// a folder is looked at again after this: an app may have been created there since
const FRESH_MS: i64 = 60_000;

/// Whether the start of a file says it: a repository is not to be trusted with the server's time.
fn says(file: &Path, what: &Regex) -> bool {
    let mut start = Vec::new();
    File::open(file).and_then(|opened| opened.take(MAX_READ).read_to_end(&mut start)).is_ok() && what.is_match(String::from_utf8_lossy(&start).as_ref()).unwrap_or(false)
}

/// Whether the folder holds an Xcode project, a Podfile, an Android app, or an Expo app (which has no Xcode project of its own
/// until built).
/// Links are never followed: one could lead to an endless file. Never the home folder: it is no project, and macOS asks the
/// user before its Desktop and Documents are read.
pub fn is_ios_project(folder: &Path, home: &Path) -> bool {
    static EXPO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""expo"\s*:"#).expect("a fixed pattern"));
    // an Android app's module, or the project around it
    static ANDROID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"com\.android\.application|libs\.plugins\.android\.?[aA]pplication").expect("a fixed pattern"));
    if folder == home {
        return false;
    }
    let mut level = vec![folder.to_owned()];
    let mut read = 0;
    for _ in 0..=MAX_DEPTH {
        let mut next = Vec::new();
        for each in &level {
            read += 1;
            if read > MAX_FOLDERS {
                return false;
            }
            for (name, kind) in entries_of(each) {
                if kind.is_dir() {
                    if name.ends_with(".xcodeproj") || name.ends_with(".xcworkspace") {
                        return true;
                    }
                    if !skipped(&name) {
                        next.push(each.join(name));
                    }
                } else if kind.is_file()
                    && (name == "Podfile"
                        || (name == "app.json" || name == "package.json") && says(&each.join(&name), &EXPO)
                        || (name == "build.gradle" || name == "build.gradle.kts") && says(&each.join(&name), &ANDROID))
                {
                    return true;
                }
            }
        }
        level = next;
    }
    false
}

/// The iOS folders among those asked about, each looked at once a minute at most.
#[derive(Default)]
pub struct IosProjects {
    /// by folder: whether it is one, and when it was looked at
    seen: RefCell<HashMap<PathBuf, (bool, i64)>>,
}

impl IosProjects {
    pub fn has(&self, folder: &Path, now: i64, look: impl Fn(&Path) -> bool) -> bool {
        if let Some(&(ios, at)) = self.seen.borrow().get(folder)
            && (ios || now - at < FRESH_MS)
        {
            return ios;
        }
        let ios = look(folder);
        self.seen.borrow_mut().insert(folder.to_owned(), (ios, now));
        ios
    }
}

/// Where each session was when the folders were last looked at for it.
#[derive(Default)]
pub struct SessionPlaces {
    places: HashMap<String, Option<String>>,
    looked_at: Option<i64>,
}

impl SessionPlaces {
    /// Whether the folders are to be looked at again: the session came, moved or ended, or a minute went by.
    pub fn moved(&mut self, session_id: &str, folder: Option<&str>, now: i64) -> bool {
        let same = self.places.get(session_id).is_some_and(|known| known.as_deref() == folder);
        if same && self.looked_at.is_some_and(|at| now - at < FRESH_MS) {
            return false;
        }
        self.places.insert(session_id.to_owned(), folder.map(str::to_owned));
        self.looked_at = Some(now);
        true
    }

    pub fn forget(&mut self, session_id: &str) {
        self.places.remove(session_id);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::simulators::apps::tests::folder;

    fn is(files: &[(&str, &str)]) -> bool {
        is_ios_project(folder(files).path(), Path::new("/nobody"))
    }

    #[test]
    fn knows_an_xcode_project_a_podfile_and_an_expo_app_a_few_folders_down_too() {
        for files in
            [("App.xcodeproj/project.pbxproj", ""), ("ios/Podfile", ""), ("package.json", r#"{"dependencies":{"expo":"^57.0.0"}}"#), ("apps/mobile/ios/App.xcworkspace/x", "")]
        {
            assert!(is(&[files]), "{}", files.0);
        }
    }

    #[test]
    fn knows_an_android_app_by_its_module_and_not_a_library() {
        assert!(is(&[("android/app/build.gradle", "apply plugin: 'com.android.application'")]));
        assert!(is(&[("build.gradle.kts", "alias(libs.plugins.androidApplication) apply false")]));
        assert!(!is(&[("lib/build.gradle", "apply plugin: 'com.android.library'")]));
    }

    #[test]
    fn leaves_the_others_what_the_dependencies_hold_and_the_home_folder() {
        assert!(!is(&[("package.json", r#"{"dependencies":{"react":"19"}}"#), ("src/index.ts", "")]));
        assert!(!is(&[("node_modules/lib/ios/Podfile", ""), (".cache/Podfile", "")]));
        assert!(!is(&[("src/app/app.config.ts", "")]));
        assert!(!is_ios_project(Path::new("/nowhere/at/all"), Path::new("/nobody")));
        let home = folder(&[("ios/Podfile", "")]);
        assert!(!is_ios_project(home.path(), home.path()));
    }

    #[cfg(unix)]
    #[test]
    fn never_follows_a_link_which_could_lead_to_an_endless_file() {
        let root = folder(&[("src/index.ts", "")]);
        for name in ["package.json", "app.json", "Podfile"] {
            std::os::unix::fs::symlink("/dev/zero", root.path().join(name)).unwrap();
        }
        assert!(!is_ios_project(root.path(), Path::new("/nobody")));
    }

    #[test]
    fn gives_up_on_a_huge_tree() {
        let mut files: Vec<(String, &str)> = (0..220).map(|at| (format!("d{at:03}/file"), "")).collect();
        files.push(("z/App.xcodeproj/x".to_owned(), ""));
        let files: Vec<(&str, &str)> = files.iter().map(|(name, text)| (name.as_str(), *text)).collect();
        assert!(!is(&files));
    }

    #[test]
    fn looks_at_a_folder_once_a_minute_at_most_and_no_more_once_it_is_one() {
        let (looks, ios) = (Cell::new(0), Cell::new(false));
        let look = |_: &Path| {
            looks.set(looks.get() + 1);
            ios.get()
        };
        let projects = IosProjects::default();
        let at = Path::new("/a");
        assert!(!projects.has(at, 0, look));
        ios.set(true);
        assert!(!projects.has(at, 0, look));
        assert_eq!(looks.get(), 1);
        assert!(projects.has(at, 61_000, look));
        assert!(projects.has(at, 200_000, look));
        assert_eq!(looks.get(), 2);
    }

    #[test]
    fn looks_again_when_a_session_comes_moves_or_ends_and_once_a_minute_not_at_each_message() {
        let mut places = SessionPlaces::default();
        assert!(places.moved("s1", Some("/a"), 0));
        assert!(!places.moved("s1", Some("/a"), 0));
        assert!(places.moved("s2", Some("/a"), 0));
        assert!(places.moved("s1", Some("/b"), 0));
        assert!(places.moved("s1", None, 0));
        assert!(!places.moved("s1", None, 0));
        assert!(places.moved("s2", Some("/a"), 60_000));
        assert!(!places.moved("s1", None, 60_000));
        places.forget("s2");
        assert!(places.moved("s2", Some("/a"), 60_000));
    }
}
