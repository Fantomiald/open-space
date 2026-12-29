//! A child in a group of its own, so that one signal ends it and all it started: a session of its own on Unix (Node's
//! `detached`), a job object on Windows.

use std::io;

use tokio::process::{Child, Command};

use super::launched;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Signal {
    Term,
    Kill,
}

/// The child's group. Dropping it stops nothing.
pub struct Tree {
    pid: u32,
    /// None when Windows would not put the child in one: its tree is then ended with taskkill, as before
    #[cfg(windows)]
    job: Option<job::Job>,
    /// the child itself, all that can be asked about without a job
    #[cfg(windows)]
    child: Option<std::os::windows::io::OwnedHandle>,
}

/// Starts `command` at the head of a group of its own. It is taken whole: setsid cannot be asked twice of one Command.
pub fn spawn(mut command: Command) -> io::Result<(Child, Tree)> {
    #[cfg(unix)]
    // SAFETY: setsid is async-signal-safe, nothing else runs between fork and exec
    unsafe {
        command.pre_exec(|| if libc::setsid() < 0 { Err(io::Error::last_os_error()) } else { Ok(()) });
    }
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let child = command.spawn()?;
    let tree = Tree {
        pid: child.id().expect("a child not yet waited for has its id"),
        #[cfg(windows)]
        job: child.raw_handle().and_then(job::Job::holding),
        // SAFETY: the child's own handle, open for as long as `child` is here; a copy of it is kept
        #[cfg(windows)]
        child: child.raw_handle().and_then(|raw| unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(raw) }.try_clone_to_owned().ok()),
    };
    Ok((child, tree))
}

/// `spawn`, for what must not go on without this server: written down, so that the next one stops it after a crash.
pub fn spawn_bound(command: Command) -> io::Result<(Child, Tree)> {
    let (child, tree) = spawn(command)?;
    launched::note(tree.pid);
    Ok((child, tree))
}

impl Tree {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// `signalTree`: to the whole group, nothing when it is gone.
    #[cfg(unix)]
    pub fn signal(&self, signal: Signal) {
        self.kill_group(if signal == Signal::Term { libc::SIGTERM } else { libc::SIGKILL });
    }

    /// Windows has no SIGTERM: both end everything at once, as `taskkill /F` did.
    #[cfg(windows)]
    pub fn signal(&self, _signal: Signal) {
        match &self.job {
            Some(job) => job.terminate(),
            None => {
                let mut taskkill = std::process::Command::new("taskkill.exe");
                taskkill.args(["/pid", &self.pid.to_string(), "/T", "/F"]);
                std::os::windows::process::CommandExt::creation_flags(&mut taskkill, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
                let _ = taskkill.spawn();
            }
        }
    }

    /// Whether anything of the group is left. A child that ended counts until it is waited for.
    #[cfg(unix)]
    pub fn alive(&self) -> bool {
        self.kill_group(0)
    }

    /// Without a job only the child itself can be seen, not what it left running.
    #[cfg(windows)]
    pub fn alive(&self) -> bool {
        self.job.as_ref().map_or_else(|| self.child.as_ref().is_some_and(job::running), job::Job::busy)
    }

    /// False when there is no such group (or it is not ours to signal).
    #[cfg(unix)]
    fn kill_group(&self, signal: i32) -> bool {
        // a pid is never 0, which would be the server's own group
        let group = libc::pid_t::try_from(self.pid).expect("a pid fits pid_t");
        // SAFETY: killpg takes two numbers and touches no memory
        unsafe { libc::killpg(group, signal) == 0 }
    }
}

#[cfg(windows)]
mod job {
    use std::os::windows::io::{AsRawHandle, OwnedHandle, RawHandle};
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::WaitForSingleObject;

    /// A process handle is signalled once the process ends: a wait of no time that runs out means it runs.
    pub fn running(process: &OwnedHandle) -> bool {
        // SAFETY: the handle is open, and nothing is written
        unsafe { WaitForSingleObject(process.as_raw_handle() as HANDLE, 0) == WAIT_TIMEOUT }
    }

    /// A server that ends without saying anything (a crash, `exit`) closes the handle, and the job takes its processes with
    /// it, as Node's own job did its children; a `Tree` dropped lifts that limit first, so that dropping stops nothing.
    pub struct Job(HANDLE);

    impl Job {
        // ponytail: a program the child starts before it is in the job escapes it; CREATE_SUSPENDED closes that gap
        pub fn holding(process: RawHandle) -> Option<Self> {
            // SAFETY: no name and no security attributes; the handle is closed by Drop
            let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
            if job.is_null() {
                return None;
            }
            let job = Job(job);
            // SAFETY: both handles are open
            let held = job.limit(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK) && unsafe { AssignProcessToJobObject(job.0, process as HANDLE) } != 0;
            held.then_some(job)
        }

        fn limit(&self, flags: u32) -> bool {
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = flags;
            // SAFETY: the pointer and the size are those of `limits`
            unsafe { SetInformationJobObject(self.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size_of_val(&limits) as u32) != 0 }
        }

        pub fn terminate(&self) {
            // SAFETY: the handle is open
            unsafe { TerminateJobObject(self.0, 1) };
        }

        pub fn busy(&self) -> bool {
            let mut counted = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            // SAFETY: the pointer and the size are those of `counted`
            let read = unsafe { QueryInformationJobObject(self.0, JobObjectBasicAccountingInformation, (&raw mut counted).cast(), size_of_val(&counted) as u32, ptr::null_mut()) };
            read != 0 && counted.ActiveProcesses > 0
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            self.limit(0);
            // SAFETY: the handle is ours and is not used after
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::time::{sleep, timeout};

    fn shell(script: &str) -> Command {
        let mut command = Command::new(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" });
        command.args(if cfg!(windows) { ["/c", script] } else { ["-c", script] }).stdin(Stdio::null()).stdout(Stdio::piped());
        command
    }

    async fn gone(tree: &Tree) -> bool {
        for _ in 0..200 {
            if !tree.alive() {
                return true;
            }
            sleep(Duration::from_millis(25)).await;
        }
        false
    }

    async fn first_line(child: &mut Child) -> String {
        BufReader::new(child.stdout.take().unwrap()).lines().next_line().await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn stops_the_child_and_what_it_started() {
        // the shell waits for a program of its own: on both systems the group holds two
        let script = if cfg!(windows) { "echo started && ping -n 60 127.0.0.1 >nul" } else { "sleep 60 & echo started; wait" };
        let (mut child, tree) = spawn(shell(script)).unwrap();
        assert_eq!(first_line(&mut child).await.trim(), "started");
        assert!(tree.alive());
        tree.signal(Signal::Kill);
        timeout(Duration::from_secs(5), child.wait()).await.unwrap().unwrap();
        assert!(gone(&tree).await);
        // gone: nothing to do, nothing to say
        tree.signal(Signal::Kill);
        tree.signal(Signal::Term);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn kills_what_ignores_term() {
        let (mut child, tree) = spawn(shell("trap '' TERM; echo ready; sleep 60")).unwrap();
        first_line(&mut child).await;
        tree.signal(Signal::Term);
        assert!(timeout(Duration::from_millis(300), child.wait()).await.is_err());
        tree.signal(Signal::Kill);
        timeout(Duration::from_secs(5), child.wait()).await.unwrap().unwrap();
        assert!(gone(&tree).await);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn keeps_hold_of_what_outlives_the_child() {
        let (mut child, tree) = spawn(shell("sleep 60 >/dev/null 2>&1 &")).unwrap();
        timeout(Duration::from_secs(5), child.wait()).await.unwrap().unwrap();
        assert!(tree.alive(), "what it left running is still of its group");
        tree.signal(Signal::Term);
        assert!(gone(&tree).await);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn gives_the_child_a_session_of_its_own_without_a_terminal() {
        let (mut child, tree) = spawn(shell("sleep 60")).unwrap();
        let pid = i32::try_from(tree.pid()).unwrap();
        // SAFETY: two reads of the kernel's tables
        let (session, group) = unsafe { (libc::getsid(pid), libc::getpgid(pid)) };
        assert_eq!((session, group, Some(tree.pid())), (pid, pid, child.id()));
        tree.signal(Signal::Kill);
        child.wait().await.unwrap();
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn sees_and_stops_a_child_that_is_in_no_job() {
        let (mut child, mut tree) = spawn(shell("ping -n 60 127.0.0.1 >nul")).unwrap();
        // as when Windows refuses the job
        tree.job = None;
        assert!(tree.alive(), "the child runs");
        tree.signal(Signal::Kill);
        timeout(Duration::from_secs(10), child.wait()).await.unwrap().unwrap();
        assert!(!tree.alive());
    }

    #[tokio::test]
    async fn stops_nothing_when_the_tree_is_dropped() {
        let script = if cfg!(windows) { "ping -n 60 127.0.0.1 >nul" } else { "exec sleep 60" };
        let (mut child, tree) = spawn(shell(script)).unwrap();
        {
            let _dropped_here = tree;
        }
        assert!(timeout(Duration::from_millis(500), child.wait()).await.is_err());
        child.kill().await.unwrap();
    }

    #[tokio::test]
    async fn says_when_the_program_cannot_start() {
        assert!(spawn(Command::new("/nowhere/at/all")).is_err());
    }
}
