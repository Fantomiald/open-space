//! What the app remembers between two starts: the page's `poste:` values (`src/lib/preferences.ts`), kept in one JSON
//! file of the app's own folder, under the same keys and with the same shapes.
//!
//! The file is written whole beside and then moved in place, so it is never half written. One that does not read as
//! JSON is moved aside, never deleted; one that cannot be opened at all is never written over.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};

const FILE: &str = "preferences.json";

/// What only the main window keeps: one taken out reads these but never writes them.
const MAIN_ONLY: [&str; 7] = ["layout", "windows", "seen", "mods-open", "pip", "view", "project"];

/// Why the app did not start with what it had kept, for the user to be told.
#[derive(Debug)]
pub enum Problem {
    /// The file was damaged: it is now here.
    SetAside(PathBuf),
    /// The file could not be read or moved: nothing will be saved.
    Unreadable(String),
}

pub struct Preferences {
    file: PathBuf,
    values: Map<String, Value>,
    /// Why the file must be left as it is.
    locked: Option<String>,
}

/// A name beside the file that nothing has yet.
fn aside(file: &Path) -> PathBuf {
    let mut number = 1;
    loop {
        let suffix = if number == 1 { String::new() } else { format!("-{number}") };
        let path = file.with_file_name(format!("{FILE}.broken{suffix}"));
        if !path.exists() {
            return path;
        }
        number += 1;
    }
}

impl Preferences {
    /// What `folder` holds. One for the whole app: two would write over each other's values.
    pub fn open(folder: &Path) -> (Self, Option<Problem>) {
        let mut preferences = Self { file: folder.join(FILE), values: Map::new(), locked: None };
        let problem = preferences.load();
        if let Some(Problem::Unreadable(why)) = &problem {
            preferences.locked = Some(why.clone());
        }
        (preferences, problem)
    }

    fn load(&mut self) -> Option<Problem> {
        let bytes = match fs::read(&self.file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => return Some(Problem::Unreadable(error.to_string())),
        };
        if let Ok(values) = serde_json::from_slice(&bytes) {
            self.values = values;
            return None;
        }
        let kept = aside(&self.file);
        Some(match fs::rename(&self.file, &kept) {
            Ok(()) => Problem::SetAside(kept),
            Err(error) => Problem::Unreadable(error.to_string()),
        })
    }

    /// Every value kept, each under its key.
    pub fn all(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.values.iter().filter_map(|(key, value)| Some((key.strip_prefix("poste:")?, value)))
    }

    /// The value kept under `key`; `fallback` when there is none, or one of another shape.
    pub fn read<T: DeserializeOwned>(&self, key: &str, fallback: T) -> T {
        self.values.get(&format!("poste:{key}")).and_then(|value| T::deserialize(value).ok()).unwrap_or(fallback)
    }

    /// Keeps `value` under `key`. On an error it is still known until the app stops. `taken_out`: the value comes from
    /// a window taken out of the main one.
    pub fn write<T: Serialize + ?Sized>(&mut self, key: &str, value: &T, taken_out: bool) -> io::Result<()> {
        if taken_out && MAIN_ONLY.contains(&key) {
            return Ok(());
        }
        self.values.insert(format!("poste:{key}"), serde_json::to_value(value)?);
        if let Some(why) = &self.locked {
            return Err(io::Error::other(why.clone()));
        }
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        // one name for every save: one cut short is taken over by the next, and they do not pile up
        let next = self.file.with_extension("json.next");
        let written = private(&next).and_then(|mut file| {
            file.write_all(&serde_json::to_vec(&self.values)?)?;
            file.sync_all()
        });
        let moved = written.and_then(|()| fs::rename(&next, &self.file));
        if moved.is_err() {
            let _ = fs::remove_file(&next);
        }
        moved
    }
}

/// A new file only its owner reads: the drafts and notes kept here are the user's own.
fn private(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}
