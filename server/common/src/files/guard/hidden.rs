//! What of OFFICE_DIR is kept from the sessions, the other agents and the file explorer.

use std::collections::HashSet;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use super::paths::{entries, is_within, on_disk, real_path, resolve};

/// The folders of OFFICE_DIR a session reads: the files the user sends and the mods (both --add-dir), the files kept for
/// the thread.
pub const OPEN_FOLDERS: [&str; 3] = ["uploads", "mods", "attachments"];

/// Open to the sessions, but not to the file explorer of a device without full access: the mobile app's updates, which a
/// session publishes for the user, signed (web/http/mobile_updates.rs), and the notes the agents of a project share, which
/// Claude Code reads and writes there (sessions/store/shared_memory.rs).
const PUBLISHED_FOLDERS: [&str; 2] = ["mobile-updates", "memory"];

/// The added accounts' Claude Code folders: a session on one is told its memory, plans, skills and kept tool results by
/// their paths there, so only who is signed in stays hidden (WRITTEN), in the accounts added later too.
const ACCOUNTS: &str = "accounts";

const KEY_FILES: [&str; 16] = [
    "secret",
    "secret.sealed",
    "mcp-key",
    "settings.json",
    "apns.json",
    "triggers.json",
    "trigger-keys.json",
    "mods-env.json",
    "account-keys.json",
    "messengers.json",
    "push-vapid.json",
    "devices.json",
    "vault-keys.json",
    "machines.json",
    "tool-keys.json",
    "connections.json",
];
const ACCOUNT_KEY_FILES: [&str; 5] =
    ["accounts/*/.credentials.json*", "accounts/*/.claude.json*", "accounts/*/backups/.claude.json*", "agent-accounts/*/auth.json*", "agent-accounts/*/credentials/*"];
/// With the key files, what Snowkite writes in OFFICE_DIR at any time, hidden before it exists: a session started earlier
/// must not reach it either. A `*` stands for any part of one name.
const WRITTEN: [&str; 14] = [
    "agent-accounts/",
    "processes/",
    "browsers/",
    "logs/",
    "messenger-agent/",
    "bin/",
    "computer-apps.json",
    "simulators.json",
    "emulators.json",
    "simulator-apps.json",
    "simulator-launches.json",
    "simulators-films/",
    "emulators-films/",
    "mods-files.json",
];

/// Whether the disks of this system read one file under other letters: a Mac and Windows.
pub const CASELESS: bool = cfg!(any(target_os = "macos", windows));

/// `path.join(folder, name)`, with the separators of this system.
fn join(folder: &Path, name: &str) -> PathBuf {
    name.split('/').filter(|part| !part.is_empty()).fold(folder.to_owned(), |path, part| path.join(part))
}

/// The folder as given and its real path (the folder as given when it is not there yet).
fn both_paths(data_dir: &Path) -> Vec<PathBuf> {
    let given = resolve(data_dir);
    let real = real_path(data_dir).unwrap_or_else(|_| data_dir.to_owned());
    if real == given { vec![given] } else { vec![given, real] }
}

/// Every entry of `data_dir` but OPEN_FOLDERS and PUBLISHED_FOLDERS (and, of ACCOUNTS, only the account key files), those
/// found now and those Snowkite writes later, under its path as given and its real one. A folder ends with the separator.
pub fn hidden_paths(data_dir: &Path) -> Vec<String> {
    let found = entries(data_dir).unwrap_or_default().into_iter().map(|(name, kind)| format!("{}{}", name.to_string_lossy(), if kind.is_dir() { "/" } else { "" }));
    let mut seen = HashSet::new();
    let names: Vec<String> = KEY_FILES
        .iter()
        .chain(&ACCOUNT_KEY_FILES)
        .chain(&WRITTEN)
        .map(|name| (*name).to_owned())
        .chain(found)
        .filter(|name| seen.insert(name.clone()))
        .filter(|name| {
            let bare = name.strip_suffix('/').unwrap_or(name);
            bare != ACCOUNTS && !OPEN_FOLDERS.contains(&bare) && !PUBLISHED_FOLDERS.contains(&bare)
        })
        .collect();
    let mut hidden = Vec::new();
    for folder in both_paths(data_dir) {
        for name in &names {
            let mut path = join(&folder, name).to_string_lossy().into_owned();
            if name.ends_with('/') {
                path.push(MAIN_SEPARATOR);
            }
            hidden.push(path);
        }
    }
    hidden
}

pub fn key_paths(data_dir: &Path) -> Vec<String> {
    let names: Vec<String> = KEY_FILES.iter().flat_map(|name| [(*name).to_owned(), format!("{name}.*")]).chain(ACCOUNT_KEY_FILES.map(str::to_owned)).collect();
    both_paths(data_dir).iter().flat_map(|folder| names.iter().map(|name| join(folder, name).to_string_lossy().into_owned())).collect()
}

/// Whether a path is the one an entry names, its `*` as in Claude Code's rules (any part of one name).
fn named(entry: &str, target: &str) -> bool {
    let Some((head, tail)) = entry.split_once('*') else { return entry == target };
    let Some(rest) = target.strip_prefix(head) else { return false };
    let ends = rest.find(['/', '\\']).unwrap_or(rest.len());
    (0..=ends).filter(|end| rest.is_char_boundary(*end)).any(|end| named(tail, &rest[end..]))
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// An entry of `hidden`, under the path written there and under the names the disk gives it.
struct Entry {
    folder: bool,
    written: String,
    kept: String,
}

/// The disk is asked once for a list of entries, however many paths are then compared with it. An entry that is a link
/// closes what it leads to as well.
fn entries_of(hidden: &[String]) -> Vec<Entry> {
    hidden
        .iter()
        .map(|each| {
            let entry = resolve(Path::new(each));
            Entry { folder: each.ends_with(MAIN_SEPARATOR), written: lower(&entry), kept: lower(&on_disk(&entry)) }
        })
        .collect()
}

fn is_one_of(file: &Path, hidden: &[Entry]) -> bool {
    let asked = resolve(file);
    let (written, kept) = (lower(&asked), lower(&on_disk(&asked)));
    hidden.iter().any(|entry| {
        let holds = |entry_path: &str, target: &str| if entry.folder { is_within(Path::new(entry_path), Path::new(target)) } else { named(entry_path, target) };
        holds(&entry.written, &written) || holds(&entry.kept, &kept)
    })
}

/// Whether a path is one of `hidden` (hidden_paths), or inside one of its folders; case aside, as the disks of a Mac and of
/// Windows. Both are also compared under the names the disk gives them, which may differ from those asked in more than
/// their case.
pub fn is_hidden_path(file: &Path, hidden: &[String]) -> bool {
    is_one_of(file, &entries_of(hidden))
}

/// Whether a real path is inside `data_dir` (a real path) but outside its OPEN_FOLDERS: what a device's file explorer
/// never shows. With `caseless` (CASELESS), both are compared under the names the disk gives them, case aside.
pub fn in_data_dir(real: &Path, data_dir: &Path, caseless: bool) -> bool {
    let spelled = |path: &Path| if caseless { PathBuf::from(on_disk(path).to_string_lossy().to_lowercase()) } else { path.to_owned() };
    let (target, folder) = (spelled(real), spelled(data_dir));
    is_within(&folder, &target) && !OPEN_FOLDERS.iter().any(|open| is_within(&folder.join(open), &target))
}

/// What the file explorer never shows: to a device all of OFFICE_DIR but its open folders, to the computer its keys.
pub fn closed_to_explorer(data_dir: &Path, key_files: &[String], from_device: bool) -> impl Fn(&Path) -> bool + use<> {
    let (data_dir, keys) = (data_dir.to_owned(), if from_device { Vec::new() } else { entries_of(key_files) });
    move |real| if from_device { in_data_dir(real, &data_dir, CASELESS) } else { is_one_of(real, &keys) }
}

/// The --disallowedTools rules that keep Claude Code out of these paths: "//" starts an absolute path in its rules, a
/// Windows drive being its letter alone (`//c/Users`). A path ending with a separator is a folder: everything in it.
pub fn hidden_rules(files: &[String]) -> Vec<String> {
    files
        .iter()
        .flat_map(|file| {
            let mut path = file.replace('\\', "/");
            if let [drive, b':', b'/', ..] = path.as_bytes()
                && drive.is_ascii_alphabetic()
            {
                path = format!("{}{}", drive.to_ascii_lowercase() as char, &path[2..]);
            }
            let path = path.trim_start_matches('/');
            let absolute = match path.strip_suffix('/') {
                Some(folder) => format!("//{folder}/**"),
                None => format!("//{path}"),
            };
            [format!("Read({absolute})"), format!("Edit({absolute})")]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::guard::paths::resolve_inside;
    use crate::files::guard::paths::tests::{link, put, temporary};
    use std::fs;

    struct Office {
        _folder: tempfile::TempDir,
        home: PathBuf,
        office: PathBuf,
    }

    fn office() -> Office {
        let (folder, home) = temporary();
        let office = home.join(".open-space");
        for folder in ["uploads", "mods/ventes", "attachments", "accounts/a1", "logs"] {
            fs::create_dir_all(office.join(folder)).unwrap();
        }
        for file in ["secret", "apns.json", "triggers.json", "accounts/a1/.credentials.json", "uploads/photo.png", "mods/ventes/index.html", "old.json.before-reorg"] {
            put(office.join(file), "x");
        }
        put(home.join("project/README.md"), "# hi");
        Office { _folder: folder, home, office }
    }

    fn absolute(office: &Path) -> String {
        let slashed = office.to_str().unwrap().replace('\\', "/");
        match slashed.split_once(":/") {
            Some((drive, rest)) => format!("//{}/{rest}", drive.to_lowercase()),
            None => format!("//{}", slashed.trim_start_matches('/')),
        }
    }

    /// hides every entry of OFFICE_DIR, those written later included, but the folders sessions read
    #[test]
    fn hides_every_entry_but_the_folders_sessions_read() {
        let Office { _folder, office, .. } = office();
        let hidden = hidden_paths(&office);
        for file in [
            "secret",
            "secret.sealed",
            "apns.json",
            "triggers.json",
            "accounts/a1/.credentials.json",
            "logs/s1.jsonl",
            "old.json.before-reorg",
            "mcp-key",
            "devices.json",
            "machines.json",
            "tool-keys.json",
            "connections.json",
        ] {
            assert!(is_hidden_path(&office.join(file), &hidden), "{file}");
        }
        for file in ["uploads/photo.png", "mods/ventes/index.html", "attachments/a.png", "../project/README.md"] {
            assert!(!is_hidden_path(&office.join(file), &hidden), "{file}");
        }
    }

    /// turns a hidden folder into a rule for all it holds
    #[test]
    fn turns_a_hidden_folder_into_a_rule() {
        let Office { _folder, office, .. } = office();
        let rules = hidden_rules(&hidden_paths(&office));
        let absolute = absolute(&office);
        let holds = |rule: String| assert!(rules.contains(&rule), "{rule}");
        holds(format!("Read({absolute}/apns.json)"));
        holds(format!("Read({absolute}/logs/**)"));
        for file in [".credentials.json*", ".claude.json*", "backups/.claude.json*"] {
            for tool in ["Read", "Edit"] {
                holds(format!("{tool}({absolute}/accounts/*/{file})"));
            }
        }
        holds(format!("Edit({absolute}/triggers.json)"));
        assert!(!rules.iter().any(|rule| ["uploads", "mods", "attachments"].iter().any(|open| rule.ends_with(&format!("/{open})")) || rule.contains(&format!("/{open}/")))));
    }

    /// hides what the simulators keep before they keep it
    #[test]
    fn hides_what_the_simulators_keep() {
        let Office { _folder, office, .. } = office();
        let hidden = hidden_paths(&office);
        for file in ["simulators.json", "emulators.json", "simulator-apps.json", "simulator-launches.json", "simulators-films/a.mp4", "emulators-films/a.mp4"] {
            assert!(is_hidden_path(&office.join(file), &hidden), "{file}");
        }
    }

    /// hides the apps of the Mac allowed for good before the first one is: a session would allow itself another
    #[test]
    fn hides_the_apps_of_the_mac_allowed_for_good() {
        let Office { _folder, office, .. } = office();
        assert!(is_hidden_path(&office.join("computer-apps.json"), &hidden_paths(&office)));
    }

    /// lets a session publish an update of the mobile app, which a device’s file explorer still does not show
    #[test]
    fn lets_a_session_publish_an_update_of_the_mobile_app() {
        let Office { _folder, office, .. } = office();
        let file = office.join("mobile-updates/runtimes/r1/latest.json");
        fs::create_dir(office.join("mobile-updates")).unwrap();
        let hidden = hidden_paths(&office);
        fs::remove_dir(office.join("mobile-updates")).unwrap();
        assert!(!is_hidden_path(&file, &hidden));
        assert!(!hidden_rules(&hidden).iter().any(|rule| rule.contains("/mobile-updates")));
        assert!(!is_hidden_path(&office.join("memory/-w-app/memory/stop.md"), &hidden), "nor the notes the agents share");
        assert!(in_data_dir(&file, &office, CASELESS));
    }

    /// writes the drive of a Windows path as Claude Code reads it, its letter alone
    #[test]
    fn writes_the_drive_of_a_windows_path_as_a_letter() {
        let rules = hidden_rules(&["C:\\Users\\ada\\.open-space\\secret".to_owned(), "C:\\Users\\ada\\.open-space\\logs\\".to_owned()]);
        assert_eq!(
            rules,
            [
                "Read(//c/Users/ada/.open-space/secret)",
                "Edit(//c/Users/ada/.open-space/secret)",
                "Read(//c/Users/ada/.open-space/logs/**)",
                "Edit(//c/Users/ada/.open-space/logs/**)"
            ]
        );
    }

    /// leaves a session on an added account its memory, plans, skills and kept results, never who is signed in there
    #[test]
    fn leaves_an_added_account_its_memory() {
        let Office { _folder, office, .. } = office();
        let hidden = hidden_paths(&office);
        for account in ["a1", "added-later"] {
            let folder = office.join("accounts").join(account);
            for file in ["projects/p/memory/MEMORY.md", "projects/p/s/tool-results/r.txt", "plans/plan.md", "skills/kit/ref.md", "CLAUDE.md"] {
                assert!(!is_hidden_path(&folder.join(file), &hidden), "{account}/{file}");
            }
            for file in [".credentials.json", ".claude.json", ".claude.json.backup", "backups/.claude.json.backup.1", ".CREDENTIALS.json"] {
                assert!(is_hidden_path(&folder.join(file), &hidden), "{account}/{file}");
            }
        }
        assert!(
            !hidden_rules(&hidden).iter().any(|rule| rule.ends_with("/accounts)") || rule.ends_with("/accounts/**)") || rule.ends_with("/accounts/*/**)")),
            "no rule for a whole account"
        );
        assert!(in_data_dir(&office.join("accounts/a1/CLAUDE.md"), &office, CASELESS), "the file explorer still shows none of it");
    }

    // The next two carry what these tests ask of the paths. How a call of another agent names them is touchesKeyFile's,
    // which the port of its session holds.

    /// sees an agent’s call reaching the APNs key or another account’s credentials
    #[test]
    fn names_the_apns_key_and_another_accounts_credentials() {
        let Office { _folder, office, .. } = office();
        let hidden = hidden_paths(&office);
        assert!(is_hidden_path(&office.join("apns.json"), &hidden));
        assert!(is_hidden_path(&office.join("accounts/a1/.credentials.json"), &hidden));
        assert!(!is_hidden_path(&office.join("uploads/photo.png"), &hidden));
    }

    /// lets an agent run os-secret, read the sessions and the logs, and still stops it at a key file
    #[test]
    fn keeps_only_the_key_files_from_an_agent() {
        let Office { _folder, office, .. } = office();
        let keys = key_paths(&office);
        for file in ["bin/os-secret", "sessions.json", "logs/s1.jsonl", ""] {
            assert!(!is_hidden_path(&office.join(file), &keys), "{file}");
        }
        for file in [
            "secret",
            "secret.sealed",
            "mcp-key",
            "settings.json",
            "settings.json.corrupt-1",
            "apns.json",
            "triggers.json",
            "vault-keys.json",
            "machines.json",
            "machines.json.corrupt-1",
            "accounts/a1/.credentials.json",
            "accounts/a1/.claude.json.backup",
        ] {
            assert!(is_hidden_path(&office.join(file), &keys), "{file}");
        }
    }

    // The next two carry the rule these tests ask for. The lists, reads and searches themselves are the file explorer's.

    /// shows the computer’s explorer OFFICE_DIR without its keys, and a device none of it
    #[test]
    fn closes_the_keys_to_the_computer_and_everything_to_a_device() {
        let Office { _folder, office, .. } = office();
        let keys = key_paths(&office);
        let (desk, device) = (closed_to_explorer(&office, &keys, false), closed_to_explorer(&office, &keys, true));
        for name in ["", "accounts", "attachments", "logs", "mods", "uploads", "old.json.before-reorg"] {
            assert!(!desk(&office.join(name)), "{name}");
        }
        for name in ["secret", "apns.json", "triggers.json", "accounts/a1/.credentials.json"] {
            assert!(desk(&office.join(name)), "{name}");
        }
        assert!(device(&office) && device(&office.join("logs")) && !device(&office.join("uploads/photo.png")));
    }

    /// keeps a device’s file explorer out of OFFICE_DIR when a root holds it
    #[test]
    fn keeps_a_device_out_when_a_root_holds_the_folder() {
        let Office { _folder, home, office } = office();
        let closed = |path: &str| resolve_inside(&home, path).map(|real| in_data_dir(&real, &office, CASELESS));
        for path in [".open-space", ".open-space/secret", ".open-space/accounts/a1/.credentials.json"] {
            assert_eq!(closed(path), Some(true), "{path}");
        }
        assert_eq!(closed("project"), Some(false));
        assert_eq!(closed(".open-space/uploads/photo.png"), Some(false), "the uploads stay readable");
        link(office.join("secret"), home.join("project/leak"));
        assert_eq!(closed("project/leak"), Some(true), "a link to it is it");
    }

    /// A Mac and Windows read one file under several spellings, and not only in other letters.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn knows_the_folder_under_every_spelling_the_disk_takes() {
        let Office { _folder, home, .. } = office();
        // a folder whose name has an accent, asked with the other form of it
        let accented = home.join("caf\u{e9}/office");
        put(accented.join("secret"), "x");
        let typed = home.join("cafe\u{301}/office/secret");
        // Windows tells the two forms apart
        if typed.exists() {
            assert!(in_data_dir(&typed, &accented, true));
            assert!(is_hidden_path(&typed, &hidden_paths(&accented)));
            assert!(is_hidden_path(&typed, &key_paths(&accented)));
            assert!(closed_to_explorer(&accented, &key_paths(&accented), false)(&typed));
        }
        #[cfg(target_os = "macos")]
        assert!(typed.exists(), "the disk of this Mac takes this spelling");
    }

    /// knows a path of OFFICE_DIR written in other letters, as the disk of a Mac reads it
    #[test]
    fn knows_a_path_written_in_other_letters() {
        let Office { _folder, office, .. } = office();
        let upper = PathBuf::from(office.to_str().unwrap().to_uppercase());
        assert!(in_data_dir(&upper.join("SECRET"), &office, true));
        assert!(!in_data_dir(&upper.join("UPLOADS/photo.png"), &office, true));
    }

    /// tells letters apart on a disk that does
    #[cfg(not(windows))]
    #[test]
    fn tells_letters_apart_on_a_disk_that_does() {
        let Office { _folder, office, .. } = office();
        let upper = PathBuf::from(office.to_str().unwrap().to_uppercase());
        assert!(!in_data_dir(&upper.join("SECRET"), &office, false));
    }
}
