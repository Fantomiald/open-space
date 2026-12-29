//! Files of any kind the user sends with a message (a zip, a PDF, a CSV…). Like Claude Code in the terminal, where a
//! dropped file becomes its path in the message, Claude gets the file's path and opens it with its own tools: the page
//! cannot give a path of the user's disk, so the file is first uploaded (POST /upload) and kept here, in
//! OFFICE_DIR/uploads/<the start of its SHA-256>/<its own name>, a folder every session may read (--add-dir).

use crate::base::stored_file::make_private;
use std::collections::HashSet;
use std::fs::{self, FileTimes, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fancy_regex::Regex;

use super::attachments::sha256_hex;
use super::keep_once;
use super::paths::resolve_inside;
#[cfg(test)]
use crate::base::now_ms;
use crate::base::text;

/// A file the user sends, up to this size.
pub const MAX_UPLOAD_BYTES: usize = 200 * 1024 * 1024;
/// Files per message.
pub const MAX_FILES: usize = 10;
/// An upload this recent is kept even when no log names it: it may still be waiting in a field, or in a queue.
pub const UPLOAD_GRACE_MS: i64 = 24 * 60 * 60 * 1000;
/// How a log names an upload: its folder, before the slash, or before the backslash of a Windows path.
pub static UPLOAD_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9a-f]{16})[/\\]").expect("a fixed pattern"));

fn is_upload_folder(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// How a message names an uploaded file: its folder (16 hexadecimal digits of its SHA-256), then its name.
pub fn is_upload_id(id: &str) -> bool {
    id.split_once('/').is_some_and(|(folder, name)| is_upload_folder(folder) && !name.contains(['/', '\\', '\0']) && (1..=200).contains(&text::len(name)))
}

pub fn uploads_folder(data_dir: &Path) -> PathBuf {
    data_dir.join("uploads")
}

/// The file's own name, made safe as one path segment (no folders, no control characters, no leading dots).
pub fn upload_name(raw: &str) -> String {
    let slashed = raw.replace('\\', "/");
    let mut base = slashed.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    // a drive of Windows before the name would take the file out of its folder
    while cfg!(windows) && base.as_bytes().get(1) == Some(&b':') && base.as_bytes()[0].is_ascii_alphabetic() {
        base = &base[2..];
    }
    let clean: String = base.chars().filter(|c| !matches!(c, '\0'..='\u{1f}' | '\u{7f}')).collect();
    let mut clean = clean.as_str();
    loop {
        // white space may hide more dots
        let stripped = text::trim(clean.trim_start_matches('.'));
        if stripped == clean {
            break;
        }
        clean = stripped;
    }
    let clean = text::slice(clean, 0, Some(200));
    if clean.is_empty() { "file".to_owned() } else { clean }
}

/// Changes the date of a file or a folder.
pub fn set_modified(path: &Path, at: SystemTime) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES};
        // a folder opens with this flag only
        options.access_mode(FILE_WRITE_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    options.open(path)?.set_times(FileTimes::new().set_accessed(at).set_modified(at))
}

/// Keeps a file the user sent (once: the same file twice is the same copy) and returns its id.
pub fn save_upload(folder: &Path, raw_name: &str, bytes: &[u8]) -> io::Result<String> {
    let hash = &sha256_hex(bytes)[..16];
    let name = upload_name(raw_name);
    let directory = folder.join(hash);
    make_private(folder)?;
    // a link there would take the file anywhere
    if fs::symlink_metadata(&directory).is_ok_and(|kept| kept.is_symlink()) {
        return Err(io::Error::other("the folder of this upload is a link"));
    }
    if keep_once(&directory, &name, bytes)? {
        // sent again: its grace starts over (sweep_uploads)
        set_modified(&directory, SystemTime::now())?;
    }
    Ok(format!("{hash}/{name}"))
}

/// Where an uploaded file is, or None when the id is not one, the file is gone or a link leads it out of the uploads.
pub fn upload_path(folder: &Path, id: &str) -> Option<PathBuf> {
    if !is_upload_id(id) || id.ends_with("/..") {
        return None;
    }
    resolve_inside(folder, id).filter(|real| real.is_file()).map(|_| folder.join(id))
}

pub fn renew_upload(folder: &Path, id: &str) -> io::Result<()> {
    match upload_path(folder, id).as_deref().and_then(Path::parent) {
        Some(directory) => set_modified(directory, SystemTime::now()),
        None => Ok(()),
    }
}

/// How long ago a path changed; a link counts as itself.
pub(super) fn age_ms(path: &Path, now: i64) -> io::Result<i64> {
    let modified = fs::symlink_metadata(path)?.modified()?;
    Ok(now - modified.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO).as_millis() as i64)
}

/// Removes the uploaded files no session log names any more (see sweep_attachments); returns how many folders went.
pub async fn sweep_uploads(folder: &Path, named: &HashSet<String>, now: i64) -> io::Result<usize> {
    let (folder, named) = (folder.to_owned(), named.clone());
    tokio::task::spawn_blocking(move || {
        let Ok(stored) = fs::read_dir(&folder) else { return Ok(0) };
        let mut removed = 0;
        for name in stored.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).filter(|name| is_upload_folder(name) && !named.contains(name)) {
            let directory = folder.join(name);
            if age_ms(&directory, now)? < UPLOAD_GRACE_MS {
                continue;
            }
            // neither call follows a link
            if fs::symlink_metadata(&directory)?.is_dir() {
                fs::remove_dir_all(&directory)?
            } else {
                fs::remove_file(&directory)?
            }
            removed += 1;
        }
        Ok(removed)
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::files::guard::attachments::named_in_logs;
    use crate::files::guard::paths::tests::{link, put, temporary};
    use std::fs;

    /// Moves what a path holds (a file or a folder) that long before now.
    pub(crate) fn age(path: &Path, ms: i64) {
        let at = SystemTime::now() - Duration::from_millis(ms as u64);
        set_modified(path, at).unwrap();
    }

    /// keeps a file under its own name, made safe, in a folder named by its content
    #[test]
    fn keeps_a_file_under_a_safe_name() {
        for (raw, name) in [
            ("../../etc/passwd", "passwd"),
            ("C:\\Users\\me\\report.pdf", "report.pdf"),
            ("..hidden", "hidden"),
            ("", "file"),
            ("a/b/", "b"),
            ("..", "file"),
            (" ..", "file"),
            (" . .x\u{7}\n", "x"),
        ] {
            assert_eq!(upload_name(raw), name, "{raw:?}");
        }
        assert_eq!(crate::base::text::len(&upload_name(&"é".repeat(300))), 200);
        let (_base, folder) = temporary();
        let id = save_upload(&folder, "archive.zip", b"PK").unwrap();
        let (hash, name) = id.split_once('/').unwrap();
        assert!(hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) && name == "archive.zip", "{id}");
        assert_eq!(save_upload(&folder, "archive.zip", b"PK").unwrap(), id, "the same file twice is the same copy");
        assert_eq!(fs::read_dir(folder.join(hash)).unwrap().count(), 1, "no copy left half-way");
        assert_eq!(upload_path(&folder, &id), Some(folder.join(&id)));
        for forged in
            ["0123456789abcdef/../secret", "../x", "ffffffffffffffff/missing.zip", &format!("{hash}/.."), &format!("{hash}/."), &format!("{}/archive.zip", hash.to_uppercase())]
        {
            assert_eq!(upload_path(&folder, forged), None, "{forged}");
        }
    }

    #[test]
    fn refuses_a_link_that_leaves_the_uploads() {
        let (_base, base) = temporary();
        let folder = base.join("uploads");
        put(base.join("secret"), "secret");
        let id = save_upload(&folder, "a.txt", b"a").unwrap();
        let (hash, _) = id.split_once('/').unwrap();
        // a session can write here: a link in the place of an upload, or of its folder
        link(base.join("secret"), folder.join(hash).join("leak"));
        assert_eq!(upload_path(&folder, &format!("{hash}/leak")), None);
        fs::remove_file(folder.join(&id)).unwrap();
        link(base.join("secret"), folder.join(&id));
        assert_eq!(upload_path(&folder, &id), None);
        // sent again: a file of its own takes the place of the link, which is not written through
        assert_eq!(save_upload(&folder, "a.txt", b"a").unwrap(), id);
        assert_eq!(upload_path(&folder, &id), Some(folder.join(&id)));
        assert_eq!(fs::read_to_string(base.join("secret")).unwrap(), "secret");
        // the folder of an upload that leads elsewhere takes nothing
        fs::remove_dir_all(folder.join(hash)).unwrap();
        fs::create_dir(base.join("elsewhere")).unwrap();
        link(base.join("elsewhere"), folder.join(hash));
        assert!(save_upload(&folder, "a.txt", b"a").is_err());
        assert_eq!(fs::read_dir(base.join("elsewhere")).unwrap().count(), 0);
    }

    /// keeps an upload a log names by its Windows path, as the server before this one gave it there
    #[tokio::test]
    async fn keeps_an_upload_named_by_a_windows_path() {
        let (_base, base) = temporary();
        let (folder, logs) = (base.join("swept"), base.join("logs"));
        let id = save_upload(&folder, "notes.txt", b"made up").unwrap();
        age(&folder.join(id.split('/').next().unwrap()), 2 * UPLOAD_GRACE_MS);
        let path = format!(r"C:\made-up\uploads\{}", id.replace('/', r"\"));
        put(logs.join("s1.jsonl"), &format!("{}\n", serde_json::json!({ "seq": 1, "at": 1, "ev": { "k": "say", "text": path } })));
        let named = named_in_logs(&logs, &[&UPLOAD_PATTERN]).await.unwrap();
        assert_eq!(sweep_uploads(&folder, &named[0], now_ms()).await.unwrap(), 0);
        assert!(folder.join(&id).exists());
    }

    /// removes the uploads no log names any more, but not the ones just sent
    #[tokio::test]
    async fn removes_the_uploads_no_log_names() {
        let (_base, base) = temporary();
        let (folder, logs) = (base.join("swept"), base.join("logs"));
        let [kept, forgotten, fresh] = [("keep.zip", b"0"), ("old.zip", b"1"), ("new.zip", b"2")].map(|(name, bytes)| save_upload(&folder, name, bytes).unwrap());
        let of = |id: &str| folder.join(id.split('/').next().unwrap());
        for id in [&kept, &forgotten, &fresh] {
            age(&of(id), 2 * UPLOAD_GRACE_MS);
        }
        // attached again (still waiting in a field): its grace starts over
        save_upload(&folder, "new.zip", b"2").unwrap();
        put(
            logs.join("s1.jsonl"),
            &format!("{}\n", serde_json::json!({ "seq": 1, "at": 1, "ev": { "k": "start", "text": "", "files": [{ "id": kept, "name": "keep.zip", "size": 1 }] } })),
        );
        let named = named_in_logs(&logs, &[&UPLOAD_PATTERN]).await.unwrap();
        assert_eq!(sweep_uploads(&folder, &named[0], now_ms()).await.unwrap(), 1);
        assert_eq!([&kept, &forgotten, &fresh].map(|id| folder.join(id).exists()), [true, false, true]);
        assert_eq!(sweep_uploads(&base.join("none"), &named[0], now_ms()).await.unwrap(), 0);
    }
}
