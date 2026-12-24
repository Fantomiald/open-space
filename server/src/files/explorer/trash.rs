//! The user's Trash (macOS), the Recycle Bin (Windows), or a plain delete where there is neither (server/trash.ts).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::base::windows;

/// "name.ext", "name 2.ext", "name 3.ext"…: the first name nothing stands at in `folder`, a link leading nowhere included.
pub(super) fn free_name(folder: &Path, name: &str) -> PathBuf {
    // `path.extname`: a name that only starts with a dot has none
    let extension = name.rfind('.').filter(|at| *at > 0 && name != "..").map_or("", |at| &name[at..]);
    let stem = &name[..name.len() - extension.len()];
    let mut target = folder.join(name);
    let mut copy = 2;
    while fs::symlink_metadata(&target).is_ok() {
        target = folder.join(format!("{stem} {copy}{extension}"));
        copy += 1;
    }
    target
}

/// Whether Windows refused because something still holds what is moved: EPERM, EACCES and EBUSY of Node.
fn is_held(error: &io::Error) -> bool {
    // access denied, sharing violation, lock violation
    matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// rename, tried again for a moment on Windows when it is refused: a file just written there may still be held open
/// (antivirus, indexer), which refuses moving its folder until it lets go.
async fn rename_soon(from: &Path, to: &Path) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match fs::rename(from, to) {
            Err(error) if cfg!(windows) && attempt < 10 && is_held(&error) => tokio::time::sleep(Duration::from_millis(attempt * 50)).await,
            done => return done,
        }
        attempt += 1;
    }
}

/// A copy that keeps the links as they are. What is neither a file, a folder nor a link (a pipe would be read for ever)
/// is refused.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(from)?.file_type();
    if kind.is_symlink() {
        let target = fs::read_link(from)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, to)?;
        #[cfg(windows)]
        if fs::metadata(from).is_ok_and(|leads_to| leads_to.is_dir()) {
            std::os::windows::fs::symlink_dir(target, to)?;
        } else {
            std::os::windows::fs::symlink_file(target, to)?;
        }
    } else if kind.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let name = entry?.file_name();
            copy(&from.join(&name), &to.join(&name))?;
        }
        // last: a folder that cannot be written would refuse what goes in it
        fs::set_permissions(to, fs::metadata(from)?.permissions())?;
    } else if kind.is_file() {
        fs::copy(from, to)?;
    } else {
        return Err(io::Error::other(format!("{} cannot be copied", from.display())));
    }
    Ok(())
}

/// The Trash on another disk: copied there, then removed here, and only once all of it is there.
pub(super) fn move_across(target: &Path, destination: &Path) -> io::Result<()> {
    copy(target, destination)?;
    if fs::symlink_metadata(target)?.is_dir() { fs::remove_dir_all(target) } else { fs::remove_file(target) }
}

/// Puts a file or a folder in the user's Trash (macOS) under a free name, or in the Recycle Bin (Windows); deletes it
/// where there is neither. `trash`, given by the tests, is the Trash folder, on every platform. Returns where it went in
/// the Trash folder (gone once the Trash is emptied), None when it was deleted or went to the Recycle Bin.
pub async fn move_to_trash(target: &Path, folder: bool, trash: Option<&Path>) -> io::Result<Option<PathBuf>> {
    if trash.is_none() && cfg!(windows) {
        windows::recycle(target, folder).await.map_err(io::Error::other)?;
        return Ok(None);
    }
    let trash = match trash {
        Some(trash) => trash.to_owned(),
        None => std::env::home_dir().ok_or_else(|| io::Error::other("no home folder"))?.join(".Trash"),
    };
    if !trash.exists() {
        if folder {
            fs::remove_dir_all(target)?
        } else {
            fs::remove_file(target)?
        }
        return Ok(None);
    }
    let name = target.file_name().ok_or_else(|| io::Error::other("nothing to move"))?.to_string_lossy();
    let destination = free_name(&trash, &name);
    match rename_soon(target, &destination).await {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            let (from, to) = (target.to_owned(), destination.clone());
            tokio::task::spawn_blocking(move || move_across(&from, &to)).await.map_err(io::Error::other)??;
        }
        done => done?,
    }
    Ok(Some(destination))
}
