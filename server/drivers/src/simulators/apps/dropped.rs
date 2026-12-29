//! An app (.app, a folder on the Mac) the user drops on the simulator: its files come one by one from the page, and are put
//! back together in a folder of their own, gone once the app is installed.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::task::spawn_local;
use tokio::time::sleep;

/// "Randos.app/Assets.car", "randos.apk": names only, under one .app or an .apk alone, never up nor absolute.
pub const MAX_APP_BYTES: usize = 1024 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
/// apps being sent at the same time
const MAX_UPLOADS: usize = 2;
const KEPT: Duration = Duration::from_secs(10 * 60);

/// "Randos.app/Assets.car", "randos.apk": names only, under one .app or an .apk alone, never up nor absolute.
pub fn dropped_path(raw: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = raw.split('/').collect();
    let plain = parts.iter().all(|part| !["", ".", ".."].contains(part) && part.len() <= 255 && !part.contains(['\\', '\0']));
    let under = if parts.len() == 1 { parts[0].ends_with(".apk") } else { parts.len() <= 40 && parts[0].ends_with(".app") };
    (plain && under).then_some(parts)
}

struct Dropped {
    /// removed, with what it holds, when this goes
    folder: tempfile::TempDir,
    bytes: usize,
    files: usize,
}

/// What is being sent; all of it goes with this, so nothing half sent stays on the disk when the server stops.
#[derive(Default)]
pub struct DroppedApps {
    dropped: Rc<RefCell<HashMap<String, Dropped>>>,
}

impl DroppedApps {
    /// Keeps a file of an app being sent; false when it is refused (its name, or an app too big).
    pub async fn add(&self, upload: &str, name: &str, bytes: &[u8]) -> io::Result<bool> {
        let Some(parts) = dropped_path(name).filter(|_| is_upload_id(upload)) else { return Ok(false) };
        let Some(file) = self.make_room(upload, bytes.len(), &parts)? else { return Ok(false) };
        if let Some(parent) = file.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        // the page cannot tell which files are programs: the app's own must be one for iOS to open it
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        options.mode(0o755);
        let mut written = options.open(&file).await?;
        written.write_all(bytes).await?;
        written.flush().await?;
        Ok(true)
    }

    /// Where a file of this many bytes goes, None for one too many.
    fn make_room(&self, upload: &str, bytes: usize, parts: &[&str]) -> io::Result<Option<PathBuf>> {
        let mut dropped = self.dropped.borrow_mut();
        if !dropped.contains_key(upload) {
            if dropped.len() >= MAX_UPLOADS {
                return Ok(None);
            }
            dropped.insert(upload.to_owned(), Dropped { folder: own_folder("snowkite-app-")?, bytes: 0, files: 0 });
            let (kept, upload) = (Rc::downgrade(&self.dropped), upload.to_owned());
            spawn_local(async move {
                sleep(KEPT).await;
                if let Some(dropped) = kept.upgrade() {
                    dropped.borrow_mut().remove(&upload);
                }
            });
        }
        let Some(app) = dropped.get_mut(upload) else { return Ok(None) };
        app.bytes += bytes;
        app.files += 1;
        if app.bytes > MAX_APP_BYTES || app.files > MAX_FILES {
            dropped.remove(upload);
            return Ok(None);
        }
        Ok(Some(parts.iter().fold(app.folder.path().to_owned(), |path, part| path.join(part))))
    }

    /// The app sent under this id, or None when it is not a whole one.
    pub fn path(&self, upload: &str) -> Option<PathBuf> {
        let dropped = self.dropped.borrow();
        let folder = dropped.get(upload)?.folder.path();
        let app = std::fs::read_dir(folder).ok()?.next()?.ok()?.path();
        (app.extension().is_some_and(|kind| kind == "apk") || app.join("Info.plist").exists()).then_some(app)
    }

    pub fn drop_app(&self, upload: &str) {
        self.dropped.borrow_mut().remove(upload);
    }

    pub fn shutdown(&self) {
        self.dropped.borrow_mut().clear();
    }
}

/// A temporary folder the user's account alone reaches: `tempfile` leaves it to the umask.
pub(super) fn own_folder(prefix: &str) -> io::Result<tempfile::TempDir> {
    let mut folder = tempfile::Builder::new();
    folder.prefix(prefix);
    #[cfg(unix)]
    folder.permissions(<std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700));
    folder.tempdir()
}

/// The id the page sends an app under.
fn is_upload_id(upload: &str) -> bool {
    upload.len() == 36 && upload.bytes().enumerate().all(|(at, byte)| if [8, 13, 18, 23].contains(&at) { byte == b'-' } else { matches!(byte, b'0'..=b'9' | b'a'..=b'f') })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    #[test]
    fn takes_files_under_one_app_only_never_above_nor_elsewhere() {
        assert_eq!(dropped_path("Randos.app/Frameworks/x.dylib").unwrap(), ["Randos.app", "Frameworks", "x.dylib"]);
        for bad in [
            "",
            "Randos.app",
            "x/Info.plist",
            "/etc/passwd",
            "../Randos.app/x",
            "Randos.app/../../x",
            "Randos.app//x",
            "Randos.app/./x",
            "Randos.app/a\\b",
            "Randos.app/a\0b",
            "..app/../x",
        ] {
            assert_eq!(dropped_path(bad), None, "{bad}");
        }
    }

    #[tokio::test(flavor = "local")]
    async fn puts_an_app_back_together_then_removes_it() {
        let apps = DroppedApps::default();
        assert!(!apps.add("../../etc", "Randos.app/Info.plist", b"x").await.unwrap());
        assert!(apps.add(ID, "Randos.app/fr.lproj/a.strings", b"a").await.unwrap());
        assert_eq!(apps.path(ID), None, "without its Info.plist it is not whole");
        assert!(apps.add(ID, "Randos.app/Info.plist", b"plist").await.unwrap());
        let app = apps.path(ID).unwrap();
        assert!(app.ends_with("Randos.app"));
        assert_eq!(std::fs::read_to_string(app.join("fr.lproj/a.strings")).unwrap(), "a");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let folder = app.parent().unwrap().metadata().unwrap().permissions().mode();
            assert_eq!(folder & 0o077, 0, "another account of the computer cannot reach it");
        }
        apps.drop_app(ID);
        assert!(!app.exists());
        assert_eq!(apps.path(ID), None);
    }

    #[tokio::test(flavor = "local")]
    async fn takes_two_apps_at_a_time_and_nothing_half_sent_stays_when_the_server_stops() {
        let apps = DroppedApps::default();
        let ids = [ID, "22222222-2222-3333-4444-555555555555", "33333333-2222-3333-4444-555555555555"];
        assert!(apps.add(ids[0], "A.app/Info.plist", b"a").await.unwrap());
        assert!(apps.add(ids[1], "B.app/Info.plist", b"b").await.unwrap());
        assert!(!apps.add(ids[2], "C.app/Info.plist", b"c").await.unwrap());
        let kept = apps.path(ids[0]).unwrap();
        drop(apps);
        assert!(!kept.exists());
    }
}
