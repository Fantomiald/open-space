//! The files a session changed with a command (sed, a script, git mv) rather than an editing tool: nothing names them, so
//! a file git says changed is the session's when it was last touched while one of its commands ran in that repository.
//! What another session wrote itself, or could have written at the same moment, is left out.

use std::path::Path;

use crate::git::changes::apart;
use crate::git::changes::shell_runs::ShellRun;
use crate::git::repo::{parse_status, status_of};

#[cfg(test)]
#[path = "shell_writes_tests.rs"]
pub(crate) mod tests;

const SLACK_MS: f64 = 250.0;
const LOOKED_AT: usize = 2000;

fn millis(time: std::io::Result<std::time::SystemTime>) -> Option<f64> {
    time.ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|since| since.as_secs_f64() * 1000.0)
}

/// When the file's name or content last changed: a rename leaves the content's time alone.
#[cfg(unix)]
fn changed(_file: &Path, info: &std::fs::Metadata) -> Option<f64> {
    use std::os::unix::fs::MetadataExt;
    Some(info.ctime() as f64 * 1000.0 + info.ctime_nsec() as f64 / 1e6)
}

#[cfg(windows)]
fn changed(file: &Path, _info: &std::fs::Metadata) -> Option<f64> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FileBasicInfo, GetFileInformationByHandleEx};
    // no access asked: only what the system says of it, a folder's too
    let opened = std::fs::OpenOptions::new().access_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(file).ok()?;
    let mut info = FILE_BASIC_INFO::default();
    let size = u32::try_from(size_of::<FILE_BASIC_INFO>()).ok()?;
    // SAFETY: the handle is open for the whole call, and `info` is as large as the size given
    let read = unsafe { GetFileInformationByHandleEx(opened.as_raw_handle(), FileBasicInfo, (&raw mut info).cast(), size) };
    // 100 ns since 1601
    (read != 0).then(|| info.ChangeTime as f64 / 10_000.0 - 11_644_473_600_000.0)
}

/// When a file last changed; a deleted one: when its folder did.
fn touched_at(file: &str, root: &str) -> Vec<f64> {
    let found = Path::new(file).ancestors().take_while(|at| at.as_os_str().len() >= root.len()).find_map(|at| std::fs::metadata(at).ok().map(|info| (at, info)));
    found.map(|(at, info)| [millis(info.modified()), changed(at, &info)].into_iter().flatten().collect()).unwrap_or_default()
}

fn during(runs: &[&ShellRun], times: &[f64]) -> bool {
    runs.iter().any(|run| times.iter().any(|&time| time >= run.from - SLACK_MS && time <= run.to + SLACK_MS))
}

/// The files of `root` not committed that the commands `mine` changed, without those the commands of others (`theirs`)
/// may have.
pub async fn shell_writes(root: &str, mine: &[&ShellRun], theirs: &[&ShellRun]) -> Vec<String> {
    if mine.is_empty() {
        return Vec::new();
    }
    let Some(status) = status_of(root).await else { return Vec::new() };
    let files: Vec<String> = parse_status(&status).into_iter().take(LOOKED_AT).map(|entry| Path::new(root).join(entry.path).to_string_lossy().into_owned()).collect();
    let top = root.to_owned();
    let touched = apart(move || files.into_iter().map(|file| (touched_at(&file, &top), file)).collect::<Vec<_>>()).await;
    touched.into_iter().filter(|(times, _)| during(mine, times) && !during(theirs, times)).map(|(_, file)| file).collect()
}
