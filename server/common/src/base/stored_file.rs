//! The files of OFFICE_DIR that hold what cannot be made again (bots and their links, linked devices, settings): written
//! whole or not at all, and never replaced when they cannot be read, but moved aside for the user to look at.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::json::{self, Value};
use super::now_ms;

/// Moves an unreadable file aside, to `<file>.corrupt-<time>`, so that the next write does not replace it; where it went,
/// None when it could not be moved.
pub fn set_aside(file: &Path, now: i64) -> Option<PathBuf> {
    let mut backup = file.as_os_str().to_owned();
    backup.push(format!(".corrupt-{now}"));
    fs::rename(file, &backup).ok().map(|()| PathBuf::from(backup))
}

/// A stored JSON file, None when there is none. One that cannot be read or parsed, or whose content `valid` refuses, is
/// moved aside (`set_aside`) and `log` told where: it reads as None, and what the next write puts there replaces nothing.
pub fn read_stored_json(file: &Path, valid: impl FnOnce(&Value) -> bool, log: impl FnOnce(&str)) -> Option<Value> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let moved = || set_aside(file, now_ms()).map_or_else(|| "nowhere".to_owned(), |backup| backup.display().to_string());
    // as readFileSync 'utf8': a byte that is no UTF-8 is read as U+FFFD, it does not make the file unreadable
    let text = match fs::read(file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) => {
            if error.kind() != io::ErrorKind::NotFound {
                log(&format!("{name} cannot be read ({error}), moved to {}", moved()));
            }
            return None;
        }
    };
    let raw = json::parse(&text).filter(|raw| valid(raw));
    if raw.is_none() {
        log(&format!("{name} is unreadable, moved to {}", moved()));
    }
    raw
}

/// Makes a folder, and those above it, for the user's account only.
pub fn make_private(folder: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

/// Writes a file whole or not at all (a temporary file renamed over it), readable by the user's account only.
pub fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    let mut folder = DirBuilder::new();
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        folder.mode(0o700);
        options.mode(0o600);
    }
    if let Some(parent) = file.parent() {
        folder.recursive(true).create(parent)?;
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let mut written = options.open(&temporary)?;
    // one left by a crash keeps the mode it had
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        written.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    written.write_all(text.as_bytes())?;
    drop(written);
    fs::rename(&temporary, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    /// What `read_stored_json` gave, and what it told the log.
    fn read(file: &Path, valid: fn(&Value) -> bool) -> (Option<Value>, String) {
        let told = RefCell::new(String::new());
        let value = read_stored_json(file, valid, |message| told.borrow_mut().push_str(message));
        (value, told.into_inner())
    }

    #[test]
    fn writes_whole_for_this_account_only() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("made/settings.json");
        write_whole(&file, "one").unwrap();
        // a temporary file left by a crash, readable by others
        let left = folder.path().join(format!("made/settings.json.{}.tmp", std::process::id()));
        fs::write(&left, "half").unwrap();
        write_whole(&file, "two").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "two");
        assert_eq!(names(&folder.path().join("made")), ["settings.json"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&file), mode(file.parent().unwrap())), (0o600, 0o700));
        }
    }

    #[test]
    fn says_when_it_cannot_write_and_leaves_what_was_there() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("settings.json");
        fs::create_dir(&file).unwrap();
        fs::write(file.join("kept"), "").unwrap();
        assert!(write_whole(&file, "new").is_err());
        assert!(file.join("kept").exists());
    }

    #[test]
    fn reads_a_stored_file_and_says_nothing_of_a_missing_one() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("devices.json");
        assert_eq!(read(&file, |_| true), (None, String::new()));
        // half an emoji, as JavaScript saved it, and a byte that is no UTF-8: neither makes the file unreadable
        fs::write(&file, b"{\"a\":\"\\ud83d\",\"b\":\"\xff\"}").unwrap();
        assert_eq!(read(&file, Value::is_object), (Some(json!({ "a": "\u{fffd}", "b": "\u{fffd}" })), String::new()));
        assert!(file.exists());
    }

    #[test]
    fn moves_aside_what_it_cannot_take() {
        for (content, valid) in [("{\"a\":", (|_| true) as fn(&Value) -> bool), ("[1]", Value::is_object)] {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("devices.json");
            fs::write(&file, content).unwrap();
            let (value, told) = read(&file, valid);
            assert_eq!(value, None);
            let kept = names(folder.path());
            assert_eq!(kept.len(), 1, "{kept:?}");
            assert!(kept[0].starts_with("devices.json.corrupt-"), "{kept:?}");
            assert_eq!(fs::read_to_string(folder.path().join(&kept[0])).unwrap(), content);
            assert_eq!(told, format!("devices.json is unreadable, moved to {}", folder.path().join(&kept[0]).display()));
        }
    }

    #[test]
    fn moves_aside_what_it_cannot_read() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("devices.json");
        fs::create_dir(&file).unwrap();
        let (value, told) = read(&file, |_| true);
        assert_eq!(value, None);
        assert!(told.starts_with("devices.json cannot be read (") && told.contains("), moved to "), "{told}");
        assert!(!file.exists());
    }

    #[test]
    fn says_nowhere_when_it_cannot_move_it() {
        assert_eq!(set_aside(Path::new("/nowhere/at/all.json"), 5), None);
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.json"), "x").unwrap();
        assert_eq!(set_aside(&folder.path().join("a.json"), 5), Some(folder.path().join("a.json.corrupt-5")));
    }
}
