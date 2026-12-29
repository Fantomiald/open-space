//! What the installed app remembers, carried over once.
//!
//! The installed app keeps `window.json`, `out-windows.json` and the page's `poste:` values (Chromium's Local Storage,
//! a LevelDB) in its own folder. At the first start of this app they are copied into this app's folder, and the old
//! one is only ever read: the database is copied before it is opened, since opening one writes in it and the old app
//! keeps it locked while it runs.
//!
//! Once everything there was has been carried, nothing is read again. What could not be read is tried again at the
//! next start, and then only fills in what this app does not hold yet.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use rusty_leveldb::{DB, LdbIterator, Options};
use serde_json::Value;
use snowkite_core::help::preferences::{Preferences, Problem};

use crate::Place;

/// The installed app's folder has its package's name, not the one under its icon.
const OLD: &str = "open-space";
const NEW: &str = "Snowkite";
const FILES: [&str; 2] = ["window.json", "out-windows.json"];
const DATABASE: &str = "Local Storage/leveldb";
/// Held by the start that is carrying, in this app's folder.
const TURN: &str = "carry.lock";
/// The preference that says everything was carried.
const DONE: &str = "carried";
/// The last bytes of a LevelDB table.
const TABLE_END: [u8; 8] = 0xdb47_7524_8b80_fb57_u64.to_le_bytes();
const LOG_BLOCK: usize = 32 * 1024;

#[derive(Default)]
pub struct OldData;

impl Place for OldData {}

/// This app's own folder, where `preferences.json`, `window.json` and `out-windows.json` are. `SNOWKITE_DATA` names
/// another one, to try the app on made up data.
pub fn folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name);
    given(&var, "SNOWKITE_DATA").or_else(|| Some(system(&var)?.join(NEW)))
}

/// Where this run remembers what is open: the app's folder once installed, `SNOWKITE_DATA` when it names one; none
/// for a build run from its sources without it, which touches nothing of this computer's.
pub fn own_folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name);
    own(&std::env::current_exe().ok()?, &var)
}

fn own(exe: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    given(var, "SNOWKITE_DATA").or_else(|| installed(exe).then(|| system(var)).flatten().map(|system| system.join(NEW)))
}

fn installed(exe: &Path) -> bool {
    if cfg!(target_os = "macos") {
        exe.ancestors().nth(3).is_some_and(|app| app.extension().is_some_and(|end| end == "app"))
    } else if cfg!(windows) {
        exe.with_file_name("Uninstall Snowkite.exe").exists()
    } else {
        // a deb or an AppImage has no uninstaller beside it: the server it was packaged with (desktop/server.rs)
        exe.with_file_name("resources").join("snowkite-server").is_file()
    }
}

/// Reads the folder of the installed app, never writes there; a second run writes nothing new. To be called before
/// the preferences are opened.
pub fn carry_over() {
    let var = |name: &str| std::env::var_os(name);
    let Ok(exe) = std::env::current_exe() else { return };
    let Some((old, new)) = places(&exe, &var) else { return };
    // the address the page was at, as server/common/src/base/config.rs picks it
    let port = var("PORT").and_then(|port| port.to_str()?.parse().ok()).filter(|port| *port > 0).unwrap_or(4848);
    if let Some(line) = carry(&old, &new, port) {
        say(&line);
    }
}

/// The installed Electron app's folder, when this run may touch it.
pub fn old_folder() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name);
    places(&std::env::current_exe().ok()?, &var).map(|(old, _)| old)
}

/// Removes what the Electron app kept of one claude.ai sign-in (`Partitions/claude-*`), which nothing else clears: the
/// one thing ever written in its folder, and only as the user signs out. `partition`: `persist:claude-<account>`.
pub fn forget_sign_in(old: &Path, partition: &str) -> Result<(), String> {
    let name = partition.strip_prefix("persist:").unwrap_or_default();
    let ours = name.strip_prefix("claude-").is_some_and(|account| !account.is_empty() && account.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    if !ours {
        return Ok(());
    }
    match std::fs::remove_dir_all(old.join("Partitions").join(name)) {
        Err(why) if why.kind() != std::io::ErrorKind::NotFound => Err(why.to_string()),
        _ => Ok(()),
    }
}

/// Where to read and where to write. A build run from its sources touches neither folder of this computer: it takes
/// both from `SNOWKITE_OLD_DATA` and `SNOWKITE_DATA`, or does nothing.
fn places(exe: &Path, var: &dyn Fn(&str) -> Option<OsString>) -> Option<(PathBuf, PathBuf)> {
    let old = given(var, "SNOWKITE_OLD_DATA").or_else(|| installed(exe).then(|| system(var)).flatten().map(|system| system.join(OLD)))?;
    Some((old, own(exe, var)?))
}

fn given(var: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    var(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// Where the system has apps keep their data, as Electron's `appData`.
fn system(var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name: &str| given(var, name).filter(|path| path.is_absolute());
    if cfg!(target_os = "macos") {
        Some(absolute("HOME")?.join("Library/Application Support"))
    } else if cfg!(windows) {
        absolute("APPDATA")
    } else {
        absolute("XDG_CONFIG_HOME").or_else(|| Some(absolute("HOME")?.join(".config")))
    }
}

/// On the terminal and in the server's `server.log`, where the installed app wrote its own lines.
pub(crate) fn say(line: &str) {
    eprintln!("{line}");
    let data = std::env::var_os("OFFICE_DIR").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".open-space")));
    if let Some(data) = data
        && let Ok(mut log) = OpenOptions::new().append(true).create(true).open(data.join("server.log"))
    {
        let _ = writeln!(log, "{line}");
    }
}

/// Copies what `old` holds into `new`. The line for the log, when there is something to say.
fn carry(old: &Path, new: &Path, port: u16) -> Option<String> {
    // before anything is read: a second start waits here, then finds what the first one did
    let _turn = match turn(new) {
        Ok(turn) => turn,
        Err(error) => return Some(format!("previous app's data not carried over, {} cannot be written: {error}", new.display())),
    };
    let (mut preferences, problem) = Preferences::open(new);
    let mut told = Vec::new();
    match problem {
        Some(Problem::Unreadable(why)) => return Some(format!("previous app's data not carried over, the preferences cannot be read: {why}")),
        Some(Problem::SetAside(kept)) => told.push(format!("the damaged preferences are now {}", kept.display())),
        None => {}
    }
    if preferences.read(DONE, false) {
        return None;
    }
    let mut failed = Vec::new();
    if fs::metadata(old).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
        told.push(format!("there is none at {}, this is a clean start", old.display()));
    } else {
        for file in FILES {
            if let Err(error) = copy_json(&old.join(file), &new.join(file)) {
                failed.push(format!("{file}: {error}"));
            }
        }
        match stored(&old.join(DATABASE), &new.join("old-database"), port) {
            Ok(stored) => {
                if stored.cut {
                    told.push("the last change was cut short in Local Storage".to_owned());
                }
                if stored.values.is_empty() {
                    told.push(format!("Local Storage has nothing for http://127.0.0.1:{port}"));
                }
                for (key, text) in stored.values {
                    // the language is the one value the page does not write as JSON
                    let Some(value) = serde_json::from_str(&text).ok().or_else(|| (key == "language").then_some(Value::String(text))) else {
                        told.push(format!("{key} is not readable"));
                        continue;
                    };
                    if !holds(&preferences, &key)
                        && let Err(error) = preferences.write(&key, &value, false)
                    {
                        failed.push(format!("preferences: {error}"));
                        break;
                    }
                }
            }
            Err(why) => failed.push(format!("Local Storage: {why}")),
        }
    }
    if failed.is_empty()
        && let Err(error) = preferences.write(DONE, &true, false)
    {
        failed.push(format!("preferences: {error}"));
    }
    if !failed.is_empty() {
        told.append(&mut failed);
        told.push("tried again at the next start".to_owned());
    }
    // one line, whatever the errors say
    (!told.is_empty()).then(|| format!("previous app's data: {}", told.join("; ")).replace('\n', " "))
}

/// Its own turn among the starts of this moment: they share the work files and the preferences. It ends with the file
/// returned, or with the process.
fn turn(new: &Path) -> io::Result<File> {
    fs::create_dir_all(new)?;
    // read too: Windows refuses to lock a file opened only to append
    let file = OpenOptions::new().read(true).append(true).create(true).open(new.join(TURN))?;
    file.lock()?;
    Ok(file)
}

/// Whether there is a value under `key`, a null one included.
fn holds(preferences: &Preferences, key: &str) -> bool {
    preferences.read(key, Value::Null) != Value::Null || preferences.read(key, Value::Bool(true)) != Value::Bool(true)
}

/// A file of the installed app, unless there is one here already. One that is not JSON is left where it is.
fn copy_json(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        return Ok(());
    }
    let bytes = match fs::read(from) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        read => read?,
    };
    serde_json::from_slice::<Value>(&bytes)?;
    // whole or not at all: a half written one would be taken for this app's own at the next start
    let next = to.with_extension("json.next");
    fs::write(&next, bytes)?;
    fs::rename(next, to)
}

struct Stored {
    /// the `poste:` values of the page, without that prefix, as written
    values: Vec<(String, String)>,
    /// the database stops in the middle of its last change
    cut: bool,
}

/// Reads a copy of the database, made in `work` and removed after.
fn stored(database: &Path, work: &Path, port: u16) -> Result<Stored, String> {
    let read = copy_database(database, work).and_then(|cut| {
        // damaged files must never stop the app
        let values = std::panic::catch_unwind(|| values(work, port)).unwrap_or_else(|_| Err("it is damaged".to_owned()))?;
        Ok(Stored { values, cut })
    });
    let _ = fs::remove_dir_all(work);
    read
}

/// The library skips what it cannot read without a word, so a file cut short is told from its shape here. True when
/// only the log's last change is cut, which the installed app drops as well.
fn copy_database(database: &Path, work: &Path) -> Result<bool, String> {
    let said = |error: io::Error| error.to_string();
    let files = fs::read_dir(database).map_err(said)?;
    // what a start cut short left
    let _ = fs::remove_dir_all(work);
    let mut private = DirBuilder::new();
    private.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut private, 0o700);
    private.create(work).map_err(said)?;
    let mut cut = false;
    for file in files {
        let file = file.map_err(said)?;
        let name = file.file_name().to_string_lossy().into_owned();
        // the lock is the old app's, and these two are not data
        if ["LOCK", "LOG", "LOG.old"].contains(&name.as_str()) {
            continue;
        }
        let bytes = fs::read(file.path()).map_err(|error| format!("{name}: {error}"))?;
        let table = name.ends_with(".ldb") || name.ends_with(".sst");
        if table && !bytes.ends_with(&TABLE_END) || name.starts_with("MANIFEST") && cut_short(&bytes) {
            return Err(format!("{name} is cut short"));
        }
        cut |= name.ends_with(".log") && cut_short(&bytes);
        fs::write(work.join(&name), bytes).map_err(said)?;
    }
    Ok(cut)
}

/// Whether a file in LevelDB's log form stops inside a record: blocks of 32 KiB holding records, each with a header
/// of 7 bytes (checksum, length, kind: 1 whole, 2 first, 3 middle, 4 last part).
fn cut_short(bytes: &[u8]) -> bool {
    let mut unfinished = false;
    for block in bytes.chunks(LOG_BLOCK) {
        let mut at = 0;
        while let Some(&[_, _, _, _, low, high, kind]) = block.get(at..at + 7) {
            let length = usize::from(u16::from_le_bytes([low, high]));
            // room not written yet
            if kind == 0 && length == 0 {
                break;
            }
            at += 7 + length;
            if at > block.len() {
                return true;
            }
            unfinished = kind == 2 || kind == 3;
        }
        // a whole block ends on zeros; the last one may stop inside a header
        if block.len() < LOG_BLOCK && block[at..].iter().any(|byte| *byte != 0) && block.len() - at < 7 {
            return true;
        }
    }
    unfinished
}

/// The `poste:` values of the page at `127.0.0.1:port`.
fn values(database: &Path, port: u16) -> Result<Vec<(String, String)>, String> {
    let options = Options { create_if_missing: false, ..Options::default() };
    let mut database = DB::open(database, options).map_err(|error| error.to_string())?;
    let mut entries = database.new_iter().map_err(|error| error.to_string())?;
    // Chromium's key: `_`, the origin, a zero byte, the page's key
    let origin = format!("_http://127.0.0.1:{port}\0").into_bytes();
    let mut values = Vec::new();
    while let Some((key, value)) = entries.next() {
        let Some(key) = key.strip_prefix(origin.as_slice()).and_then(decoded) else { continue };
        if let (Some(key), Some(value)) = (key.strip_prefix("poste:"), decoded(&value)) {
            values.push((key.to_owned(), value));
        }
    }
    Ok(values)
}

/// A string as Chromium stores it: a 1 and Latin-1 bytes, or a 0 and UTF-16.
fn decoded(bytes: &[u8]) -> Option<String> {
    match bytes.split_first()? {
        (1, latin) => Some(latin.iter().map(|byte| char::from(*byte)).collect()),
        (0, wide) => {
            let units: Vec<u16> = wide.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
            Some(String::from_utf16_lossy(&units))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
