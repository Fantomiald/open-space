//! Allowed folders, trust, files kept closed.

pub mod attachments;
pub mod hidden;
pub mod page_files;
pub mod paths;
pub mod system_folders;
pub mod trust;
pub mod uploads;
pub mod wallpapers;

use crate::base::random_hex;
use crate::base::stored_file::make_private;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Whether a copy of `file` set aside as damaged is beside it (base/stored_file.rs): what it listed is not all known, and
/// what it named is not to be removed.
pub fn was_set_aside(file: &Path) -> bool {
    let Some((folder, name)) = file.parent().zip(file.file_name().and_then(|name| name.to_str())) else { return false };
    let copy = format!("{name}.corrupt-");
    fs::read_dir(folder).is_ok_and(|entries| entries.flatten().any(|entry| entry.file_name().to_string_lossy().starts_with(&copy)))
}

/// What a regular file holds; None for anything else. A folder someone else wrote may hold a link to an endless file where
/// a settings file is expected.
fn read_regular_bytes(file: &Path) -> Option<Vec<u8>> {
    fs::metadata(file).ok().filter(fs::Metadata::is_file)?;
    fs::read(file).ok()
}

/// The same as text, as `readFileSync(file, 'utf8')`.
pub(crate) fn read_regular(file: &Path) -> Option<String> {
    read_regular_bytes(file).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// A copy being written: its own new file, for this account only, gone unless it is moved to its place.
struct Half {
    path: PathBuf,
}

impl Half {
    fn new(folder: &Path) -> io::Result<(Self, File)> {
        let path = folder.join(format!(".copy-{}", random_hex(16)));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path)?;
        Ok((Self { path }, file))
    }
}

impl Drop for Half {
    fn drop(&mut self) {
        // already moved away when all went well
        let _ = fs::remove_file(&self.path);
    }
}

/// Whether a file is kept there already: a link is none, whatever it leads to.
fn is_kept(file: &Path) -> bool {
    fs::symlink_metadata(file).is_ok_and(|kept| kept.is_file())
}

/// Writes a file of a folder once, whole or not at all: true when it was there already. A link in its place is replaced,
/// never written through.
fn keep_once(folder: &Path, name: &str, bytes: &[u8]) -> io::Result<bool> {
    let file = folder.join(name);
    if is_kept(&file) {
        return Ok(true);
    }
    make_private(folder)?;
    let (half, mut written) = Half::new(folder)?;
    written.write_all(bytes)?;
    drop(written);
    fs::rename(&half.path, file)?;
    Ok(false)
}
