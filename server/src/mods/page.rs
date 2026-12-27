//! The page of a mod as files: copied from the catalogue, and printed to tell whether it was touched since.

use std::fs;
use std::io;
use std::path::Path;

use sha2::{Digest, Sha256};
use shared::accounts::mods::MOD_DATA_FOLDER;

use super::is_shown;

/// Kept as a file of the mod's folder when the user gives it a picture.
pub const LOGO_FILE: &str = "logo.png";

/// The pages of the official mods shipped up to 2.14.0, as `page_print` reads them: a copy installed then did not keep
/// its own.
pub fn shipped(entry: &str) -> &'static [&'static str] {
    match entry {
        "costs" => &["41cb169f340767c4"],
        "jira" => &["704c8c83e603a0cb", "78c960fc02715c98", "451ca6e73867aae5", "96157e746e2d8240", "266c0f284e7b5285"],
        "kanban" => &["ac4ddc081baee6d1", "e1e0ad5e2b21383e"],
        "linear" => &["152a630aaded217a", "350f1d0e0bcd3542", "9421a10794cd3c54", "bf647e31a44af73b", "7ef5a8ec6a4b49c5"],
        "sentry" => &["6f36f5855da75cec", "2088f2670d0947ca", "8d9ec717f8f5b3f3"],
        _ => &[],
    }
}

/// `preview.<language>.webp`: what the Mods page shows of a mod of the catalogue.
pub fn is_preview(name: &str) -> bool {
    let language = name.strip_prefix("preview.").and_then(|rest| rest.strip_suffix(".webp"));
    language.is_some_and(|language| !language.is_empty() && language.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'))
}

/// Removes a link a mod's session left where Snowkite is about to write, so that nothing outside the folder is written.
pub fn unlink(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(info) if info.is_symlink() => fs::remove_file(path),
        _ => Ok(()),
    }
}

/// Copies a folder file by file, links left out; `takes`: the names to copy. Writes through no link.
pub fn copy_folder(from: &Path, to: &Path, takes: &dyn Fn(&str) -> bool) -> io::Result<()> {
    unlink(to)?;
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if !takes(&name.to_string_lossy()) {
            continue;
        }
        let (kind, target) = (entry.file_type()?, to.join(&name));
        if kind.is_dir() {
            copy_folder(&entry.path(), &target, &|name| takes(name))?;
        } else if kind.is_file() {
            unlink(&target)?;
            fs::write(target, fs::read(entry.path())?)?;
        }
    }
    Ok(())
}

fn names(folder: &Path, takes: impl Fn(&str) -> bool) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if takes(&name) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

fn add(hash: &mut Sha256, folder: &Path, within: &str, names_in: Vec<String>) -> io::Result<()> {
    for name in names_in {
        let (file, relative) = (folder.join(&name), format!("{within}{name}"));
        if fs::metadata(&file)?.is_dir() {
            add(hash, &file, &format!("{relative}/"), names(&file, is_shown)?)?;
        } else {
            hash.update(format!("{relative}\0"));
            hash.update(Sha256::digest(fs::read(&file)?));
        }
    }
    Ok(())
}

/// What a mod's page is made of, in a few letters: neither its manifest, its logo, its data nor what is hidden.
pub fn page_print(folder: &Path) -> io::Result<String> {
    let own = |name: &str| is_shown(name) && ![MOD_DATA_FOLDER, LOGO_FILE, "mod.json"].contains(&name) && !is_preview(name);
    let mut hash = Sha256::new();
    add(&mut hash, folder, "", names(folder, own)?)?;
    Ok(hash.finalize().iter().take(8).map(|byte| format!("{byte:02x}")).collect())
}
