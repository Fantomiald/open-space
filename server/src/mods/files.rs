//! The files outside its folder a mod's page reads and saves, by the names its mod.json gives them (shared/mods.ts
//! `files`). Nothing is opened before the user said yes to where a name leads, links followed, and some places never are:
//! see `closed`. The answers are kept in OFFICE_DIR/mods-files.json, which neither a mod nor its session can write. A page
//! never gives a path, and every call reads mod.json and follows the links again.

use std::collections::BTreeMap;
#[cfg(unix)]
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf, Prefix};

use serde_json::json;
use shared::accounts::mods::{is_unshown, read_manifest};
use shared::lists::paths::expand_home_path;
use shared::types::{ModAnswer, ModFile, ModFileAccess, ModFileAsked, ModFileState, ModRefusal};

use super::Mods;
use crate::base::json::{self, Json, Value};
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::files::explorer::files::{is_entry_name, read_session_file, write_session_file};
use crate::files::guard::hidden::is_hidden_path;
use crate::files::guard::paths::real_path;
use crate::i18n::st;

/// The largest file a page reads or saves (bytes).
const MAX_FILE: usize = 100 * 1024;

/// What holds keys, or settings that make a program run something: no mod opens anything under such a name.
const CLOSED_FOLDERS: [&str; 8] = [".ssh", ".gnupg", ".aws", ".git", ".claude", ".codex", "launchagents", "launchdaemons"];
/// The same for a file's own name, the shell's start and end files and Snowkite's keys included. `.env.*` too.
const CLOSED_FILES: [&str; 16] = [
    ".env",
    ".claude.json",
    ".mcp.json",
    // its setup and archive scripts run by themselves in a trusted repository
    "snowkite.json",
    ".gitconfig",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".zlogout",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".profile",
    // the keys the app keeps for Snowkite, outside its folder
    "keys-vault.json",
];
/// Folders of a home that are closed by where they are, their own names being too common: git, systemd, the desktop, the
/// shells and PowerShell run what is written there.
const CLOSED_PLACES: [&str; 7] = [".config/git", ".config/systemd", ".config/autostart", ".config/fish", ".config/environment.d", ".config/powershell", ".local/share/systemd"];
/// Windows runs these by their name, with no execute right to tell them by.
const WINDOWS_PROGRAMS: [&str; 8] = ["exe", "com", "bat", "cmd", "ps1", "psm1", "vbs", "msi"];

/// The names of a path as a disk that takes no account of case folds them (a long s is an s to a Mac).
fn folded(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().to_uppercase().to_lowercase()),
            _ => None,
        })
        .collect()
}

fn has_closed_name(path: &Path) -> bool {
    let names = folded(path);
    let file = names.last().map_or("", String::as_str);
    let in_place = |place: &str| {
        let place: Vec<&str> = place.split('/').collect();
        names.windows(place.len()).any(|found| found.iter().eq(&place))
    };
    names.iter().any(|name| CLOSED_FOLDERS.contains(&name.as_str()))
        || CLOSED_PLACES.iter().any(|place| in_place(place))
        // Windows drops a last dot or space, and reads what follows a colon as a part of the file before it
        || file.ends_with(['.', ' '])
        || cfg!(windows) && file.contains(':')
        || CLOSED_FILES.contains(&file)
        || file.starts_with(".env.")
        || cfg!(windows) && Path::new(file).extension().is_some_and(|extension| WINDOWS_PROGRAMS.iter().any(|program| extension == *program))
}

/// Whether the file, or a folder above it, is by what it is on disk Snowkite's folder, what an entry of that folder leads
/// to, or what a closed name of the home leads to (dotfiles are often links). A path says less: a Mac gives one folder two
/// (/System/Volumes/Data).
#[cfg(unix)]
fn is_kept(real: &Path, data_dir: &Path, home: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let on_disk = |path: &Path| fs::metadata(path).ok().map(|found| (found.dev(), found.ino()));
    let entries = fs::read_dir(data_dir).into_iter().flatten().filter_map(|entry| Some(entry.ok()?.path()));
    let named = CLOSED_FOLDERS.iter().chain(&CLOSED_FILES).flat_map(|name| [home.join(name), home.join("Library").join(name)]);
    let named = named.chain(CLOSED_PLACES.iter().map(|place| home.join(place)));
    let kept: HashSet<(u64, u64)> = std::iter::once(data_dir.to_owned()).chain(entries).chain(named).filter_map(|path| on_disk(&path)).collect();
    real.ancestors().filter_map(on_disk).any(|found| kept.contains(&found))
}

/// Windows tells no file by a number here: its paths are compared (is_hidden_path), and only those of a drive are opened.
#[cfg(not(unix))]
fn is_kept(_: &Path, _: &Path, _: &Path) -> bool {
    false
}

/// Whether Snowkite never opens this to a mod, `asked` being the path as mod.json writes it and `real` where it leads: its
/// own folder (the mods included), keys, what makes a program run something, a program, what is no plain file, and a file
/// with a second name (it may be one of those).
fn closed(asked: &Path, real: &Path, data_dir: &Path, home: &Path) -> bool {
    if real.to_str().is_none_or(|path| path.chars().any(is_unshown)) {
        return true;
    }
    if is_hidden_path(real, &[format!("{}{MAIN_SEPARATOR}", data_dir.display())]) || is_kept(real, data_dir, home) {
        return true;
    }
    // under the names the disk itself gives
    // (for a file not there yet, its folder's: Windows also takes a short name for one)
    let in_folder = || Some(fs::canonicalize(real.parent()?).ok()?.join(real.file_name()?));
    let spelled = fs::canonicalize(real).ok().or_else(in_folder).unwrap_or_else(|| real.to_owned());
    // a share of the network, or a device: what it leads to on this computer is not told by its path
    if let Some(Component::Prefix(start)) = spelled.components().next()
        && !matches!(start.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    {
        return true;
    }
    if has_closed_name(asked) || has_closed_name(&spelled) {
        return true;
    }
    match fs::symlink_metadata(real) {
        Ok(found) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if found.mode() & 0o111 != 0 || found.nlink() > 1 {
                    return true;
                }
            }
            !found.is_file()
        }
        Err(error) => error.kind() != io::ErrorKind::NotFound,
    }
}

/// Where a path of mod.json leads, links followed; for a file not there yet, its real folder plus its name. None when it
/// leads nowhere a file can be: no such folder, a link to nothing.
fn leads_to(path: &str, home: &str) -> Option<PathBuf> {
    let asked = PathBuf::from(expand_home_path(path, home));
    if !asked.is_absolute() {
        return None;
    }
    match real_path(&asked) {
        Ok(real) => Some(real),
        Err(_) if fs::symlink_metadata(&asked).is_err() => {
            let folder = real_path(asked.parent()?).ok().filter(|folder| folder.is_dir())?;
            Some(folder.join(asked.file_name()?))
        }
        Err(_) => None,
    }
}

/// Whether a path of mod.json is only waiting for its folder to be made: nothing closed by its name.
fn lacks_folder(asked: &Path) -> bool {
    let no_folder = |folder: &Path| fs::metadata(folder).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    asked.is_absolute() && !has_closed_name(asked) && asked.parent().is_some_and(no_folder)
}

/// What the user answered, by mod then by real path.
type Answers = BTreeMap<String, BTreeMap<String, bool>>;

/// A file of a mod that may be opened now: its real folder and its name.
struct Open {
    folder: PathBuf,
    name: String,
}

impl Open {
    /// Lets the explorer's reading and saving reach this file alone: not what a link put there meanwhile leads to.
    fn elsewhere(&self) -> impl Fn(&Path) -> bool + use<> {
        let (file, folder) = (self.folder.join(&self.name), self.folder.clone());
        move |found: &Path| found != file && found != folder
    }

    /// Refuses what a page could not show as it is, so that no save replaces it.
    fn check_text(&self) -> Result<(), String> {
        let file = self.folder.join(&self.name);
        let said = |error: io::Error| error.to_string();
        match fs::metadata(&file) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(said(error)),
            Ok(found) if found.len() > MAX_FILE as u64 => Err(st().mods.file_not_text.to_owned()),
            Ok(_) => String::from_utf8(fs::read(file).map_err(said)?).ok().filter(|text| is_text(text)).map(drop).ok_or_else(|| st().mods.file_not_text.to_owned()),
        }
    }
}

fn is_text(text: &str) -> bool {
    text.len() <= MAX_FILE && !text.contains('\0')
}

impl Mods {
    fn answers(&self) -> Answers {
        let stored = read_stored_json(&self.options.files_file, Value::is_object, |message| self.log(message));
        let mods = stored.as_ref().and_then(Value::as_object).into_iter().flatten();
        mods.map(|(id, files)| {
            let files = files.as_object().into_iter().flatten().filter_map(|(real, allowed)| Some((real.clone(), allowed.as_bool()?)));
            (id.clone(), files.collect())
        })
        .collect()
    }

    fn save_answers(&self, answers: &Answers) -> io::Result<()> {
        write_whole(&self.options.files_file, &format!("{}\n", json!(answers)))
    }

    /// The answers of a mod gone, or of one about to take its id, are not another's.
    pub(super) fn forget_files(&self, keep: impl Fn(&str) -> bool) -> io::Result<()> {
        let mut answers = self.answers();
        let before = answers.len();
        answers.retain(|id, _| keep(id));
        if answers.len() == before { Ok(()) } else { self.save_answers(&answers) }
    }

    /// Where each file a mod asks for leads now, and what may be done with it.
    pub(super) fn file_states(&self, id: &str, files: &[ModFile]) -> Vec<ModFileState> {
        if files.is_empty() {
            return Vec::new();
        }
        let answers = self.answers();
        let data_dir = self.options.folder.parent().unwrap_or(&self.options.folder);
        files
            .iter()
            .map(|file| {
                let home = &self.options.home;
                let found = leads_to(&file.path, home);
                let asked = expand_home_path(&file.path, home);
                let open = found
                    .as_deref()
                    .filter(|real| !closed(Path::new(&asked), real, data_dir, Path::new(home)) && real.file_name().and_then(|name| name.to_str()).is_some_and(is_entry_name));
                let real = found.as_deref().map_or_else(|| asked.clone(), |real| real.to_string_lossy().into_owned());
                let state = match open.map(|_| answers.get(id).and_then(|answered| answered.get(&real))) {
                    None if found.is_none() && lacks_folder(Path::new(&asked)) => ModFileAccess::Missing,
                    None => ModFileAccess::Closed,
                    Some(None) => ModFileAccess::Ask,
                    Some(Some(true)) => ModFileAccess::Allowed,
                    Some(Some(false)) => ModFileAccess::Denied,
                };
                ModFileState { name: file.name.clone(), real, state }
            })
            .collect()
    }

    /// Where the files of a mod lead, as its mod.json and the disk say now.
    fn states_now(&self, id: &str) -> Vec<ModFileState> {
        let Some((_, manifest)) = self.manifest_of(id) else { return Vec::new() };
        let raw = fs::read(manifest).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes))).unwrap_or(Value::Null);
        self.file_states(id, &read_manifest(&raw, id).files)
    }

    /// Keeps the user's answer, yes or no, for the files they were shown. Refused whole when one of them is not, or no
    /// longer, where its name leads, or is closed.
    pub fn allow_files(&self, id: &str, asked: &[ModFileAsked], allow: bool) -> Result<(), String> {
        let states = self.states_now(id);
        let shown =
            |file: &ModFileAsked| states.iter().any(|now| now.name == file.name && now.real == file.real && !matches!(now.state, ModFileAccess::Closed | ModFileAccess::Missing));
        if !asked.iter().all(shown) {
            self.announce();
            return Err(st().mods.files_changed.to_owned());
        }
        let mut answers = self.answers();
        answers.entry(id.to_owned()).or_default().extend(asked.iter().map(|file| (file.real.clone(), allow)));
        self.save_answers(&answers).map_err(|error| error.to_string())?;
        self.announce();
        Ok(())
    }

    /// A page's 'file-read' or 'file-write'. Nothing is awaited between the check and the write.
    pub fn file_call(&self, id: &str, operation: &str, args: &Json) -> ModAnswer {
        let refused = |reason, message: String| ModAnswer { ok: false, value: None, reason: Some(reason), message: Some(message), fields: None };
        let name = args.get("name").and_then(Value::as_str);
        let state = self.states_now(id).into_iter().find(|each| Some(each.name.as_str()) == name);
        if state.as_ref().is_some_and(|state| state.state == ModFileAccess::Missing) {
            return refused(ModRefusal::Failed, st().mods.file_folder_missing.to_owned());
        }
        let open = state.filter(|state| state.state == ModFileAccess::Allowed).and_then(|state| {
            let real = PathBuf::from(state.real);
            Some(Open { folder: real.parent()?.to_owned(), name: real.file_name()?.to_str()?.to_owned() })
        });
        let Some(open) = open else {
            // a file moved since the pages were told: they ask again
            self.announce();
            return refused(ModRefusal::Disconnected, st().mods.file_not_allowed.to_owned());
        };
        let elsewhere = open.elsewhere();
        let value = match operation {
            "file-read" => open.check_text().and_then(|()| {
                let read = read_session_file(&open.folder, &open.name, &elsewhere)?;
                Ok(json!({ "text": read.text, "version": read.version }))
            }),
            _ => match (args.get("text").and_then(Value::as_str), args.get("version").and_then(Value::as_str)) {
                (Some(text), Some(_)) if !is_text(text) => Err(st().mods.file_not_text.to_owned()),
                (Some(text), Some(version)) => open.check_text().and_then(|()| {
                    let (saved, now) = write_session_file(&open.folder, &open.name, text, version, &elsewhere)?;
                    Ok(if saved { json!({ "saved": true, "version": now.version }) } else { json!({ "saved": false, "text": now.text, "version": now.version }) })
                }),
                _ => Err(st().mods.file_bad_call.to_owned()),
            },
        };
        match value {
            Ok(value) => ModAnswer { ok: true, value: Some(value), reason: None, message: None, fields: None },
            Err(message) => refused(ModRefusal::Failed, message),
        }
    }
}
