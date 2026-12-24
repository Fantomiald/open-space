//! The error sound: macOS's own "Basso", converted once to WAV (browsers do not all read AIFF) into OFFICE_DIR. It is taken
//! from the user's system, so no Apple sound ships with the project. Elsewhere there is no file, and the page plays a sound
//! of its own instead (server/sounds.ts).

use std::fs::{self, DirBuilder};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::process::Command;

const BASSO: &str = "/System/Library/Sounds/Basso.aiff";
const TIMEOUT: Duration = Duration::from_secs(15);

/// The folder served under /sounds/.
pub fn sounds_folder(data_dir: &Path) -> PathBuf {
    data_dir.join("sounds")
}

/// Converts `source` into `target`, which holds the whole sound or is not there: the next start tries again.
async fn convert(source: &Path, target: &Path) -> Result<(), String> {
    let half = target.with_extension("tmp");
    let mut command = Command::new("/usr/bin/afconvert");
    command.args(["-f", "WAVE", "-d", "LEI16"]).arg(source).arg(&half).kill_on_drop(true);
    let done = tokio::time::timeout(TIMEOUT, command.output()).await;
    let done = match done {
        Ok(Ok(output)) if output.status.success() => fs::rename(&half, target).map_err(|error| error.to_string()),
        Ok(Ok(output)) => Err(format!("{}: {}", output.status, String::from_utf8_lossy(&output.stderr).trim_end())),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err(format!("no answer in {} s", TIMEOUT.as_secs())),
    };
    if done.is_err() {
        let _ = fs::remove_file(&half);
    }
    done
}

/// Run beside the start, which does not wait for it.
pub async fn prepare_sounds(data_dir: &Path, log: impl Fn(&str)) {
    let target = sounds_folder(data_dir).join("error.wav");
    if !cfg!(target_os = "macos") || !Path::new(BASSO).exists() || target.exists() {
        return;
    }
    let mut folder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    let made = folder.recursive(true).create(sounds_folder(data_dir)).map_err(|error| error.to_string());
    let done = match made {
        Ok(()) => convert(Path::new(BASSO), &target).await,
        failed => failed,
    };
    if let Err(why) = done {
        log(&format!("could not convert the error sound: {why}"));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn serves_them_from_the_data_folder() {
        assert_eq!(sounds_folder(Path::new("/data")), Path::new("/data").join("sounds"));
    }

    #[tokio::test]
    async fn converts_the_error_sound_once_on_a_mac_and_nothing_elsewhere() {
        let folder = tempfile::tempdir().unwrap();
        let target = sounds_folder(folder.path()).join("error.wav");
        let told = RefCell::new(Vec::new());
        prepare_sounds(folder.path(), |message| told.borrow_mut().push(message.to_owned())).await;
        assert!(told.borrow().is_empty(), "{told:?}");
        if !cfg!(target_os = "macos") || !Path::new(BASSO).exists() {
            assert!(!folder.path().join("sounds").exists());
            return;
        }
        assert!(std::fs::read(&target).unwrap().starts_with(b"RIFF"));
        let left: Vec<_> = std::fs::read_dir(sounds_folder(folder.path())).unwrap().collect();
        assert_eq!(left.len(), 1, "nothing half made is left");
        std::fs::write(&target, "kept").unwrap();
        prepare_sounds(folder.path(), |_| {}).await;
        assert_eq!(std::fs::read(&target).unwrap(), b"kept");
    }

    #[tokio::test]
    async fn says_when_the_conversion_fails_and_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("broken.aiff");
        std::fs::write(&source, "not a sound").unwrap();
        let target = folder.path().join("error.wav");
        let failed = convert(&source, &target).await;
        assert!(failed.is_err());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
