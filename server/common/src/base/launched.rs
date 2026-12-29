//! The agents and commands a server launched, written down so that the next one stops those a crash left running. A process
//! is known by its id and the time it started, never by its name: an id is given again, and a `claude` of the user's own
//! looks the same.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
#[cfg(unix)]
use std::time::Duration;

use futures_util::future::join_all;
use serde::{Deserialize, Serialize};

use super::stored_file::write_whole;

const FOLDER: &str = "processes";
#[cfg(unix)]
const KILL_AFTER_TERM: Duration = Duration::from_secs(3);
#[cfg(unix)]
const GONE_AFTER_KILL: Duration = Duration::from_secs(2);
#[cfg(unix)]
const LOOK_EVERY: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Process {
    pid: u32,
    started: String,
}

impl Process {
    fn of(pid: u32) -> Option<Self> {
        started_at(pid).map(|started| Self { pid, started })
    }

    fn runs(&self) -> bool {
        started_at(self.pid).as_ref() == Some(&self.started)
    }
}

/// What one server launched, in a file of its own: two servers may share the folder.
#[derive(Serialize, Deserialize)]
struct Record {
    server: Process,
    launched: Vec<Process>,
}

struct Book {
    file: PathBuf,
    record: Record,
}

impl Book {
    fn open(data_dir: &Path) -> Option<Self> {
        let server = Process::of(std::process::id())?;
        let book = Self { file: data_dir.join(FOLDER).join(format!("{}.json", server.pid)), record: Record { server, launched: Vec::new() } };
        book.write();
        Some(book)
    }

    fn note(&mut self, pid: u32) {
        self.record.launched.retain(Process::runs);
        self.record.launched.extend(Process::of(pid));
        self.write();
    }

    /// A record that cannot be written is removed: what it said before would pass for all there is.
    fn write(&self) {
        let text = serde_json::to_string(&self.record).expect("a record is JSON");
        if write_whole(&self.file, &text).is_err() {
            let _ = fs::remove_file(&self.file);
        }
    }
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

/// Writes down what this server launches from now on.
pub fn begin(data_dir: &Path) {
    *BOOK.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Book::open(data_dir);
}

pub(super) fn note(pid: u32) {
    if let Some(book) = BOOK.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_mut() {
        book.note(pid);
    }
}

/// This server stopped all it launched: the next one has nothing to look for.
pub fn end() {
    if let Some(book) = BOOK.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take() {
        let _ = fs::remove_file(book.file);
    }
}

/// How the servers before this one left the folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Before {
    /// they stopped all they launched, or never wrote it down
    #[default]
    Clean,
    /// one was killed or crashed, and nothing it launched runs any more
    Crashed,
    /// another server still runs, or something that could not be stopped
    StillRunning,
}

/// Stops what the servers that are gone left running.
pub async fn stop_leftovers(data_dir: &Path) -> Before {
    let mut before = Before::Clean;
    for entry in fs::read_dir(data_dir.join(FOLDER)).into_iter().flatten().flatten() {
        let file = entry.path();
        if file.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let record = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Record>(&bytes).ok());
        let Some(record) = record else {
            let _ = fs::remove_file(&file);
            continue;
        };
        if record.server.runs() || !join_all(record.launched.iter().map(stop)).await.into_iter().all(|gone| gone) {
            before = Before::StillRunning;
            continue;
        }
        let _ = fs::remove_file(&file);
        if before == Before::Clean {
            before = Before::Crashed;
        }
    }
    before
}

/// Ends a process and its group, true once it is gone. One that no longer leads its group is left alone.
#[cfg(unix)]
async fn stop(process: &Process) -> bool {
    let Ok(group) = libc::pid_t::try_from(process.pid) else { return true };
    if !process.runs() {
        return true;
    }
    // SAFETY: a read of the kernel's tables
    if group < 2 || unsafe { libc::getpgid(group) } != group {
        return false;
    }
    // SAFETY: killpg takes two numbers and touches no memory
    let signal = |signal: i32| unsafe { libc::killpg(group, signal) == 0 };
    signal(libc::SIGTERM);
    if gone_within(KILL_AFTER_TERM, || !signal(0)).await {
        return true;
    }
    signal(libc::SIGKILL);
    gone_within(GONE_AFTER_KILL, || !process.runs()).await
}

/// Windows ends them with the server (process_tree's job).
#[cfg(windows)]
async fn stop(process: &Process) -> bool {
    !process.runs()
}

#[cfg(unix)]
async fn gone_within(limit: Duration, gone: impl Fn() -> bool) -> bool {
    let until = tokio::time::Instant::now() + limit;
    loop {
        if gone() {
            return true;
        }
        if tokio::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// When a process started, as its system writes it; None when there is none, or it ended and nobody waited for it.
#[cfg(target_os = "macos")]
fn started_at(pid: u32) -> Option<String> {
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = i32::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: the pointer and the size are those of `info`, which any bytes make a value of
    let info = unsafe {
        let read = libc::proc_pidinfo(libc::c_int::try_from(pid).ok()?, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size);
        (read == size).then(|| info.assume_init())
    }?;
    Some(format!("{}.{:06}", info.pbi_start_tvsec, info.pbi_start_tvusec))
}

/// Linux counts from its own start: which one it was goes with it.
#[cfg(target_os = "linux")]
fn started_at(pid: u32) -> Option<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    if *fields.first()? == "Z" {
        return None;
    }
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(format!("{}:{}", boot.trim(), fields.get(19)?))
}

#[cfg(windows)]
fn started_at(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut started, mut ended, mut kernel, mut user, mut code) = (zero, zero, zero, zero, 0);
    // SAFETY: the handle is checked, then closed; each pointer is that of a value of its type
    let read = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let read = GetProcessTimes(process, &mut started, &mut ended, &mut kernel, &mut user) != 0 && GetExitCodeProcess(process, &mut code) != 0;
        CloseHandle(process);
        read
    };
    (read && code == STILL_ACTIVE as u32).then(|| format!("{}:{}", started.dwHighDateTime, started.dwLowDateTime))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn started_at(_pid: u32) -> Option<String> {
    None
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use std::process::Stdio;

    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::process::{Child, Command};
    use tokio::time::timeout;

    use super::super::process_tree::{Tree, spawn};
    use super::*;

    async fn started(script: &str) -> (Child, Tree) {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", &format!("{script} echo ready; sleep 60 & wait")]).stdin(Stdio::null()).stdout(Stdio::piped()).kill_on_drop(true);
        let (mut child, tree) = spawn(command).unwrap();
        BufReader::new(child.stdout.take().unwrap()).lines().next_line().await.unwrap().unwrap();
        (child, tree)
    }

    async fn ends(child: &mut Child) -> bool {
        timeout(Duration::from_millis(500), child.wait()).await.is_ok()
    }

    fn write(folder: &Path, server: Process, launched: Vec<Process>) -> PathBuf {
        let file = folder.join(FOLDER).join(format!("{}.json", server.pid));
        write_whole(&file, &serde_json::to_string(&Record { server, launched }).unwrap()).unwrap();
        file
    }

    fn dead() -> Process {
        Process { pid: std::process::id(), started: "0".to_owned() }
    }

    #[tokio::test]
    async fn stops_what_a_server_that_crashed_left() {
        let folder = tempfile::tempdir().unwrap();
        let ((mut child, _), (mut stubborn, _)) = (started("").await, started("trap '' TERM;").await);
        let launched = [&child, &stubborn].map(|child| Process::of(child.id().unwrap()).unwrap()).to_vec();
        let file = write(folder.path(), dead(), launched);
        let reaped = async { (child.wait().await.is_ok(), stubborn.wait().await.is_ok()) };
        let (before, reaped) = tokio::join!(stop_leftovers(folder.path()), timeout(Duration::from_secs(10), reaped));
        assert_eq!((before, reaped.unwrap()), (Before::Crashed, (true, true)));
        assert!(!file.exists());
        assert_eq!(stop_leftovers(folder.path()).await, Before::Clean);
    }

    #[tokio::test]
    async fn leaves_a_process_that_took_the_id_of_one_it_launched() {
        let folder = tempfile::tempdir().unwrap();
        let (mut child, _tree) = started("").await;
        write(folder.path(), dead(), vec![Process { pid: child.id().unwrap(), started: "1.000000".to_owned() }]);
        assert_eq!(stop_leftovers(folder.path()).await, Before::Crashed);
        assert!(!ends(&mut child).await, "not the one that was launched");
    }

    #[tokio::test]
    async fn leaves_what_another_server_still_runs() {
        let folder = tempfile::tempdir().unwrap();
        let (mut child, _tree) = started("").await;
        let file = write(folder.path(), Process::of(std::process::id()).unwrap(), vec![Process::of(child.id().unwrap()).unwrap()]);
        assert_eq!(stop_leftovers(folder.path()).await, Before::StillRunning);
        assert!(!ends(&mut child).await);
        assert!(file.exists());
    }

    #[tokio::test]
    async fn leaves_a_process_that_does_not_lead_its_group() {
        let folder = tempfile::tempdir().unwrap();
        let mut child = Command::new("sleep").arg("60").kill_on_drop(true).spawn().unwrap();
        write(folder.path(), dead(), vec![Process::of(child.id().unwrap()).unwrap()]);
        assert_eq!(stop_leftovers(folder.path()).await, Before::StillRunning);
        assert!(!ends(&mut child).await);
    }

    #[tokio::test]
    async fn writes_down_only_what_still_runs() {
        let folder = tempfile::tempdir().unwrap();
        let mut book = Book::open(folder.path()).unwrap();
        let ((mut first, tree), (second, _other)) = (started("").await, started("").await);
        let id = |child: &Child| child.id().unwrap();
        book.note(id(&first));
        tree.signal(super::super::process_tree::Signal::Kill);
        first.wait().await.unwrap();
        book.note(id(&second));
        let kept: Record = serde_json::from_slice(&fs::read(&book.file).unwrap()).unwrap();
        assert_eq!(kept.launched, [Process::of(id(&second)).unwrap()]);
        assert!(kept.server.runs());
    }
}
