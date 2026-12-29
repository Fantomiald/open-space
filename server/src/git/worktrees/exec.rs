//! Running git, as Node's `execFile` did.

use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};

pub struct Ran {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// git in `cwd`, never waiting for a password nor taking a lock it can do without.
pub fn git(cwd: &Path, args: &[impl AsRef<OsStr>]) -> Command {
    let mut command = Command::new("git");
    // core.fsmonitor names a program git runs on status: a folder's own .git/config must not start one here
    command.args(["-c", "core.quotepath=off", "-c", "core.fsmonitor=false"]).args(args).current_dir(cwd);
    command.envs([("GIT_OPTIONAL_LOCKS", "0"), ("LC_ALL", "C"), ("GIT_TERMINAL_PROMPT", "0")]);
    command
}

/// Runs it to its end; never fails, the code says how it went: 1 too when it could not start, took more than `limit` or
/// wrote more than `max` bytes. Dropping the future leaves the program running, as a promise nobody waits for did.
pub async fn exec(mut command: Command, input: Option<&str>, limit: Duration, max: usize) -> Ran {
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let Ok(mut child) = command.spawn() else { return Ran { code: 1, stdout: String::new(), stderr: String::new() } };
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take().expect("stdout is piped"), child.stderr.take().expect("stderr is piped"));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let ended = tokio::time::timeout(limit, async {
        let feed = async {
            if let (Some(mut pipe), Some(text)) = (stdin, input) {
                // it may end without reading it all: its code tells
                let _ = pipe.write_all(text.as_bytes()).await;
            }
            Ok(())
        };
        tokio::try_join!(feed, collect(stdout, &mut out, max), collect(stderr, &mut err, max))?;
        child.wait().await
    })
    .await;
    let exited = match ended {
        Ok(done) => done.ok(),
        // past the limit, a program that had ended was only held by what it left running with its pipes (a hook's)
        Err(_) => child.try_wait().ok().flatten(),
    };
    let code = if let Some(status) = exited {
        status.code().unwrap_or(1)
    } else {
        stop(&mut child).await;
        1
    };
    let said = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    Ran { code, stdout: said(out), stderr: said(err) }
}

async fn collect(pipe: impl AsyncRead + Unpin, into: &mut Vec<u8>, max: usize) -> io::Result<()> {
    pipe.take(max as u64 + 1).read_to_end(into).await?;
    if into.len() <= max {
        return Ok(());
    }
    into.truncate(max);
    Err(io::Error::other("it wrote too much"))
}

/// Asks it to end, so that git takes its lock files with it, then kills what would not.
async fn stop(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id().and_then(|pid| libc::pid_t::try_from(pid).ok()) {
        // SAFETY: kill takes two numbers and touches no memory; the child is not waited for yet, its pid is its own
        unsafe { libc::kill(pid, libc::SIGTERM) };
        if tokio::time::timeout(Duration::from_secs(2), child.wait()).await.is_ok() {
            return;
        }
    }
    let _ = child.kill().await;
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Instant;

    use super::super::testing::{read, scratch};
    use super::*;

    fn shell(script: &str, cwd: &Path) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]).current_dir(cwd);
        command
    }

    /// a program that never answers is asked to end, so that it can clean up after itself
    #[tokio::test]
    async fn a_program_that_never_answers_is_asked_to_end() {
        let folder = scratch();
        // what it started keeps the pipes open: they are not waited for
        let script = "trap 'echo bye > left; exit' TERM; echo said >&2; sleep 20 & wait";
        let started = Instant::now();
        // a wide margin: on a busy machine `sh` takes seconds to set its trap
        let ran = exec(shell(script, &folder.path), None, Duration::from_secs(5), 1024).await;
        assert_eq!((ran.code, ran.stderr.as_str()), (1, "said\n"));
        assert!(started.elapsed() < Duration::from_secs(15));
        assert_eq!(read(&folder.path.join("left")), "bye\n");
    }

    /// a program that ended keeps its own code, whatever it left running with the pipes open
    #[tokio::test]
    async fn a_program_that_ended_keeps_its_code_when_the_pipes_stay_open() {
        let folder = scratch();
        // a wide margin for `sh` to end on a busy machine; what it leaves running holds the pipes well past it
        let limit = Duration::from_secs(5);
        let (done, failed) = tokio::join!(
            exec(shell("echo made; sleep 20 &", &folder.path), None, limit, 1024),
            exec(shell("sleep 20 & exit 3", &folder.path), None, limit, 1024),
        );
        assert_eq!((done.code, done.stdout.as_str()), (0, "made\n"));
        assert_eq!(failed.code, 3);
    }

    /// a program that will not end is killed
    #[tokio::test]
    async fn a_program_that_will_not_end_is_killed() {
        let folder = scratch();
        let started = Instant::now();
        let ran = exec(shell("trap '' TERM; sleep 20", &folder.path), None, Duration::from_millis(200), 1024).await;
        assert_eq!(ran.code, 1);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// a program that writes too much is stopped
    #[tokio::test]
    async fn a_program_that_writes_too_much_is_stopped() {
        let folder = scratch();
        let ran = exec(shell("while :; do echo more; done", &folder.path), None, Duration::from_secs(20), 1000).await;
        assert_eq!((ran.code, ran.stdout.len()), (1, 1000));
    }

    /// its input is given whole, and its code and both outputs come back
    #[tokio::test]
    async fn its_input_is_given_and_its_code_comes_back() {
        let folder = scratch();
        let ran = exec(shell("cat; echo no >&2; exit 3", &folder.path), Some("a\0b"), Duration::from_secs(20), 1000).await;
        assert_eq!((ran.code, ran.stdout.as_str(), ran.stderr.as_str()), (3, "a\0b", "no\n"));
        let mut missing = Command::new("no-such-program-here");
        missing.current_dir(&folder.path);
        assert_eq!(exec(missing, None, Duration::from_secs(20), 1000).await.code, 1);
    }
}
