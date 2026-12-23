//! The real pseudo-terminals (portable-pty, ConPTY on Windows). Reading one blocks, and so do writing to it and waiting
//! for its shell: a thread each, and what they hear is sent to the server's thread.

use std::cell::{Cell, RefCell};
use std::io::{self, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc as threads;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use portable_pty::{ChildKiller, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use super::manager::{Pty, PtyEvent, PtyEvents, Ptys, Spawn};
use crate::base::lines::Utf8Pieces;

/// Once the shell ended, how long what it wrote last is waited for: a program it left may hold the terminal for ever.
const LAST_OUTPUT: Duration = Duration::from_millis(200);
/// Pieces of output on their way to the server's thread. Full, the shell is left waiting, as when nothing reads it.
const ON_THE_WAY: usize = 64;

enum Heard {
    Output(String),
    /// nothing more to read
    Closed,
    Exited(i32),
}

/// The pseudo-terminal itself, to resize it; None once closed.
type Console = Rc<RefCell<Option<Box<dyn MasterPty + Send>>>>;

pub struct NativePtys;

impl Ptys for NativePtys {
    fn spawn(&self, spawn: Spawn, events: PtyEvents) -> Result<Box<dyn Pty>, String> {
        // portable-pty would start it in the home folder instead
        if !Path::new(&spawn.cwd).is_dir() {
            return Err(format!("no folder {}", spawn.cwd));
        }
        #[cfg(windows)]
        ends::load_only_trusted_libraries();
        let why = |error: &dyn std::fmt::Display| error.to_string();
        // macOS's openpty fails when two threads are in it at once, as the tests are
        static OPENING: Mutex<()> = Mutex::new(());
        let opening = OPENING.lock().unwrap_or_else(PoisonError::into_inner);
        let pair = native_pty_system().openpty(size(spawn.cols, spawn.rows)).map_err(|error| why(&error))?;
        let mut command = CommandBuilder::new(&spawn.file);
        command.args(&spawn.args);
        command.env_clear();
        for (name, value) in &spawn.env {
            command.env(name, value);
        }
        // node-pty said it too
        #[cfg(unix)]
        command.env("PWD", &spawn.cwd);
        command.cwd(&spawn.cwd);
        // our ends first, so that nothing is left running when one cannot be had
        let (mut reader, mut writer, stop) = ends::open(pair.master.as_ref()).map_err(|error| why(&error))?;
        let mut child = pair.slave.spawn_command(command).map_err(|error| why(&error))?;
        drop(pair.slave);
        drop(opening);
        let pid = child.process_id().unwrap_or_default();
        let killer = RefCell::new(child.clone_killer());

        let (tell, heard) = mpsc::channel(ON_THE_WAY);
        let (input, typed) = threads::channel::<String>();
        // ponytail: a program that outlives its shell and reads nothing keeps this thread until it ends
        thread::spawn(move || {
            for data in typed {
                if writer.write_all(data.as_bytes()).is_err() {
                    break;
                }
            }
        });
        let said = tell.clone();
        #[cfg(windows)]
        let answer = input.clone();
        thread::spawn(move || {
            let mut pieces = Utf8Pieces::default();
            let mut buffer = vec![0; 64 * 1024];
            #[cfg(windows)]
            let (mut answered, mut read_before) = (false, 0);
            loop {
                let read = match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => read,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    // Linux says so once no one holds the terminal
                    Err(_) => break,
                };
                #[allow(unused_mut)]
                let mut text = pieces.push(&buffer[..read]);
                // among the first bytes only: a program that asks the same later is answered by the page
                #[cfg(windows)]
                if !answered && read_before < 128 {
                    read_before += read;
                    answered = take_cursor_query(&mut text);
                    if answered {
                        let _ = answer.send("\u{1b}[1;1R".to_owned());
                    }
                }
                if !text.is_empty() && said.blocking_send(Heard::Output(text)).is_err() {
                    return;
                }
            }
            let rest = pieces.finish();
            if !rest.is_empty() {
                let _ = said.blocking_send(Heard::Output(rest));
            }
            let _ = said.blocking_send(Heard::Closed);
        });
        thread::spawn(move || {
            let code = child.wait().map_or(1, |status| exit_code(&status));
            let _ = tell.blocking_send(Heard::Exited(code));
        });

        let console: Console = Rc::new(RefCell::new(Some(pair.master)));
        let exited = Rc::new(Cell::new(false));
        tokio::task::spawn_local(pass_on(heard, events, console.clone(), exited.clone(), stop));
        Ok(Box::new(Native { pid, input, console, killer, exited }))
    }
}

/// What the threads hear, given on the server's thread; the exit comes last, after what the shell wrote before it.
async fn pass_on(mut heard: mpsc::Receiver<Heard>, events: PtyEvents, console: Console, exited: Rc<Cell<bool>>, stop: ends::Stop) {
    let (mut closed, mut code, mut deadline) = (false, None, Instant::now());
    while !(closed && code.is_some()) {
        tokio::select! {
            next = heard.recv() => match next {
                Some(Heard::Output(text)) => events(PtyEvent::Output(text)),
                Some(Heard::Closed) => closed = true,
                Some(Heard::Exited(it)) => {
                    exited.set(true);
                    code = Some(it);
                    deadline = Instant::now() + LAST_OUTPUT;
                    // Windows keeps the output open until the console is closed
                    close(&console);
                }
                None => break,
            },
            () = sleep_until(deadline), if code.is_some() => break,
        }
    }
    // the reading stops here, and the terminal is let go (a `drop` would be refused for what Windows has there)
    {
        let _stop = stop;
    }
    drop(heard);
    if let Some(code) = code {
        events(PtyEvent::Exit(code));
    }
}

/// The `kill_tree` of the real shells (`signalTree` by a pid): a shell and what it started, at once. On Windows it is
/// waited for, as `taskkill /T` walks down from the shell, which must still be there.
pub fn end_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut taskkill = std::process::Command::new("taskkill.exe");
        taskkill.args(["/pid", &pid.to_string(), "/T", "/F"]).creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        let _ = taskkill.output();
    }
    // the group the shell leads; 0 would be the server's own
    #[cfg(unix)]
    if let Ok(group @ 1..) = libc::pid_t::try_from(pid) {
        // SAFETY: it takes two numbers
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { cols, rows, pixel_width: 0, pixel_height: 0 }
}

/// As node-pty said it: 0 for a shell ended by a signal; on Windows the code with its sign.
fn exit_code(status: &ExitStatus) -> i32 {
    if status.signal().is_some() { 0 } else { status.exit_code() as i32 }
}

fn close(console: &Console) {
    let master = console.borrow_mut().take();
    // ConPTY: closing waits for the output to be read, which needs this thread
    #[cfg(windows)]
    thread::spawn(move || drop(master));
    #[cfg(not(windows))]
    drop(master);
}

struct Native {
    pid: u32,
    input: threads::Sender<String>,
    console: Console,
    killer: RefCell<Box<dyn ChildKiller + Send + Sync>>,
    exited: Rc<Cell<bool>>,
}

impl Pty for Native {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn write(&self, data: &str) {
        // the shell just ended: its exit follows
        let _ = self.input.send(data.to_owned());
    }

    fn resize(&self, cols: u16, rows: u16) {
        if let Some(master) = self.console.borrow().as_ref() {
            let _ = master.resize(size(cols, rows));
        }
    }

    fn kill(&self) {
        // SIGHUP on a Unix, as node-pty; a pid already waited for may be another's
        if !self.exited.get() {
            let _ = self.killer.borrow_mut().kill();
        }
        // closing a console ends what is attached to it
        #[cfg(windows)]
        close(&self.console);
    }
}

/// ConPTY asks first where the cursor is, and says nothing until it is told (portable-pty has it ask). It is answered
/// here: no page may be there yet, and a page shown the question again would type its answer into the shell.
#[cfg(any(windows, test))]
fn take_cursor_query(text: &mut String) -> bool {
    let Some(at) = text.find("\u{1b}[6n") else { return false };
    text.replace_range(at..at + 4, "");
    true
}

#[cfg(unix)]
mod ends {
    use std::fs::File;
    use std::io::{self, PipeReader, PipeWriter, Read, Write};
    use std::os::fd::{AsRawFd, BorrowedFd};

    use portable_pty::MasterPty;

    /// Dropped, the reading ends and lets the terminal go.
    pub type Stop = PipeWriter;
    /// What the threads read and write, and what ends the reading.
    pub type Ends = (Box<dyn Read + Send>, Box<dyn Write + Send>, Stop);

    struct Reader {
        terminal: File,
        stopped: PipeReader,
    }

    impl Read for Reader {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let waiting = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            let mut fds = [waiting(self.terminal.as_raw_fd()), waiting(self.stopped.as_raw_fd())];
            // SAFETY: two open descriptors of ours, in an array of two
            if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
                return Err(io::Error::last_os_error());
            }
            if fds[1].revents != 0 {
                return Ok(0);
            }
            self.terminal.read(buffer)
        }
    }

    /// Our own copies of the terminal's descriptor: the writer of portable-pty types Enter and Ctrl+D when it is dropped,
    /// which would run a line the user was still typing.
    pub fn open(master: &(dyn MasterPty + Send)) -> io::Result<Ends> {
        let raw = master.as_raw_fd().ok_or_else(|| io::Error::other("no descriptor for the terminal"))?;
        // SAFETY: open as long as `master`, which is borrowed here
        let terminal = unsafe { BorrowedFd::borrow_raw(raw) };
        let copy = || terminal.try_clone_to_owned().map(File::from);
        let (stopped, stop) = io::pipe()?;
        Ok((Box::new(Reader { terminal: copy()?, stopped }), Box::new(copy()?), stop))
    }
}

#[cfg(windows)]
mod ends {
    use std::io::{self, Read, Write};

    use portable_pty::MasterPty;

    /// Closing the console ends the reading: there is nothing to stop.
    pub struct Stop;
    pub type Ends = (Box<dyn Read + Send>, Box<dyn Write + Send>, Stop);

    pub fn open(master: &(dyn MasterPty + Send)) -> io::Result<Ends> {
        let why = |error: &dyn std::fmt::Display| io::Error::other(error.to_string());
        Ok((master.try_clone_reader().map_err(|error| why(&error))?, master.take_writer().map_err(|error| why(&error))?, Stop))
    }

    /// portable-pty loads `conpty.dll` by its bare name, which Windows would also look for in the current folder and in
    /// PATH: a project's folder must not put its code in the server.
    pub fn load_only_trusted_libraries() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetDefaultDllDirectories(flags: u32) -> i32;
        }
        /// LOAD_LIBRARY_SEARCH_DEFAULT_DIRS: the program's folder and System32
        const DEFAULT_DIRS: u32 = 0x1000;
        // SAFETY: it takes a number
        unsafe { SetDefaultDllDirectories(DEFAULT_DIRS) };
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::cell::RefCell;
    use std::future::Future;
    use std::rc::Rc;
    use std::time::Duration;

    use tokio::task::LocalSet;
    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::base::environment::Environment;
    use crate::terminal::manager::PtyEvent;

    fn run(test: impl Future<Output = ()>) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        LocalSet::new().block_on(&runtime, test);
    }

    #[derive(Clone, Default)]
    struct Seen(Rc<RefCell<(String, Option<i32>)>>);

    impl Seen {
        fn events(&self) -> PtyEvents {
            let seen = self.0.clone();
            Box::new(move |event| {
                let mut seen = seen.borrow_mut();
                assert_eq!(seen.1, None, "nothing follows the exit");
                match event {
                    PtyEvent::Output(text) => seen.0.push_str(&text),
                    PtyEvent::Exit(code) => seen.1 = Some(code),
                }
            })
        }
        fn output(&self) -> String {
            self.0.borrow().0.clone()
        }
        async fn until(&self, what: &str, done: impl Fn(&str, Option<i32>) -> bool) {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                if done(&self.0.borrow().0, self.0.borrow().1) {
                    return;
                }
                assert!(Instant::now() < end, "no {what} in {:?}", self.0.borrow());
                sleep(Duration::from_millis(5)).await;
            }
        }
        async fn says(&self, text: &str) {
            self.until(text, |output, _| output.contains(text)).await;
        }
        async fn ends(&self) -> i32 {
            self.until("exit", |_, exit| exit.is_some()).await;
            self.0.borrow().1.unwrap()
        }
    }

    fn script(source: &str) -> Spawn {
        let env = Environment::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned()), ("TERM".to_owned(), "xterm-256color".to_owned())]);
        Spawn { file: "/bin/sh".to_owned(), args: vec!["-c".to_owned(), source.to_owned()], cwd: env!("CARGO_MANIFEST_DIR").to_owned(), cols: 100, rows: 30, env }
    }

    fn start(source: &str) -> (Box<dyn Pty>, Seen) {
        let seen = Seen::default();
        (NativePtys.spawn(script(source), seen.events()).unwrap(), seen)
    }

    /// Whether a process still is, a zombie not counted.
    fn runs(pid: &str) -> bool {
        let found = std::process::Command::new("ps").args(["-o", "stat=", "-p", pid]).output().unwrap();
        let state = String::from_utf8_lossy(&found.stdout).trim().to_owned();
        !state.is_empty() && !state.starts_with('Z')
    }

    async fn gone(pid: &str) -> bool {
        for _ in 0..200 {
            if !runs(pid) {
                return true;
            }
            sleep(Duration::from_millis(20)).await;
        }
        false
    }

    fn word_after<'a>(output: &'a str, label: &str) -> &'a str {
        output.split(label).nth(1).unwrap().split_whitespace().next().unwrap()
    }

    #[test]
    fn a_shell_that_ends_with_3_gives_3_after_its_last_words() {
        run(async {
            let (_pty, seen) = start("echo bye; exit 3");
            assert_eq!(seen.ends().await, 3);
            assert_eq!(seen.output(), "bye\r\n");
        });
    }

    #[test]
    fn a_shell_ended_by_a_signal_gives_0_as_node_pty_did() {
        run(async {
            let (_pty, seen) = start("kill -KILL $$");
            assert_eq!(seen.ends().await, 0);
        });
    }

    #[test]
    fn gives_the_shell_its_folder_size_and_only_the_environment_said() {
        run(async {
            let (pty, seen) = start("stty size; env; pwd -P; read go; stty size");
            seen.says(env!("CARGO_MANIFEST_DIR")).await;
            let output = seen.output();
            assert!(output.starts_with("30 100\r\n"), "{output}");
            assert!(output.contains(&format!("PWD={}\r\n", env!("CARGO_MANIFEST_DIR"))) && output.contains("TERM=xterm-256color\r\n"), "{output}");
            // cargo gives its tests this one: the shell was not given it
            assert!(!output.contains("CARGO_MANIFEST_DIR="), "{output}");
            pty.resize(120, 40);
            pty.write("\r");
            seen.says("40 120").await;
        });
    }

    #[test]
    fn a_paste_of_200000_characters_arrives_whole() {
        run(async {
            let folder = tempfile::tempdir().unwrap();
            let kept = folder.path().join("pasted");
            let (pty, seen) = start(&format!("stty raw -echo; printf ready; head -c 200000 >'{}'; printf whole", kept.display()));
            seen.says("ready").await;
            let paste: String = (0..).map(|line| format!("line {line} é\r")).flat_map(|line| line.chars().collect::<Vec<_>>()).take(180_000).collect();
            let paste = format!("{paste}{}", "x".repeat(200_000 - paste.len()));
            pty.write(&paste);
            seen.says("whole").await;
            assert_eq!(std::fs::read_to_string(kept).unwrap(), paste);
        });
    }

    #[test]
    fn does_not_wait_for_a_program_that_reads_nothing() {
        run(async {
            let (pty, seen) = start("stty raw -echo; printf ready; sleep 30");
            seen.says("ready").await;
            let before = Instant::now();
            for _ in 0..16 {
                pty.write(&"x".repeat(65_536));
            }
            assert!(before.elapsed() < Duration::from_secs(1));
            pty.kill();
            seen.ends().await;
        });
    }

    #[test]
    fn ctrl_c_stops_a_sleep() {
        run(async {
            let (pty, seen) = start("trap 'echo stopped; exit 5' INT; echo ready; sleep 60; echo slept");
            seen.says("ready").await;
            // the sleep is started after the word: a moment for it
            sleep(Duration::from_millis(200)).await;
            pty.write("\u{3}");
            assert_eq!(seen.ends().await, 5);
            assert!(seen.output().contains("stopped") && !seen.output().contains("slept"), "{}", seen.output());
        });
    }

    #[test]
    fn an_accent_cut_between_two_reads_is_whole() {
        run(async {
            let (_pty, seen) = start(r"printf 'caf\303'; sleep 0.3; printf '\251\n\360\237'; sleep 0.3; printf '\230\200 \377 end\n'");
            seen.ends().await;
            assert_eq!(seen.output(), "café\r\n😀 \u{fffd} end\r\n");
        });
    }

    #[test]
    fn closing_ends_the_shell_and_what_it_runs() {
        run(async {
            let (pty, seen) = start("echo shell $$; sh -c 'echo child $$; exec sleep 60'");
            seen.until("child", |output, _| output.contains("child") && output.ends_with('\n')).await;
            let (shell, child) = (word_after(&seen.output(), "shell ").to_owned(), word_after(&seen.output(), "child ").to_owned());
            assert_eq!(shell, pty.pid().to_string());
            assert!(runs(&shell) && runs(&child));
            pty.kill();
            seen.ends().await;
            assert!(gone(&shell).await && gone(&child).await);
        });
    }

    #[test]
    fn closing_stops_a_flood() {
        run(async {
            let (pty, seen) = start("echo shell $$; exec yes");
            seen.says("y\r\ny").await;
            let shell = pty.pid().to_string();
            pty.kill();
            drop(pty);
            seen.ends().await;
            assert!(gone(&shell).await);
        });
    }

    #[test]
    fn says_the_shell_ended_while_a_program_it_left_still_holds_the_terminal() {
        run(async {
            let before = Instant::now();
            let (_pty, seen) = start("trap '' HUP; sleep 30 & echo left $!; exit 7");
            assert_eq!(seen.ends().await, 7);
            assert!(before.elapsed() < Duration::from_secs(5));
            let left = word_after(&seen.output(), "left ").to_owned();
            assert!(runs(&left), "what was left running is left running");
            std::process::Command::new("kill").arg(&left).status().unwrap();
        });
    }

    #[test]
    fn lets_the_terminal_go_after_the_shell_ended() {
        run(async {
            let folder = tempfile::tempdir().unwrap();
            let marker = folder.path().join("let-go");
            // what is left writes a second later: that fails once no one holds the other end
            let (pty, seen) = start(&format!("trap '' HUP; sh -c \"sleep 1; echo late 2>/dev/null || : >'{}'\" & exit 0", marker.display()));
            seen.ends().await;
            // as the tabs do with a shell that ended
            drop(pty);
            for _ in 0..300 {
                if marker.exists() {
                    return;
                }
                sleep(Duration::from_millis(20)).await;
            }
            panic!("the terminal is still held");
        });
    }

    #[test]
    fn a_line_not_entered_is_not_run_when_the_tab_closes() {
        run(async {
            let folder = tempfile::tempdir().unwrap();
            let marker = folder.path().join("ran");
            // a shell that does not leave on a hang-up, waiting for a line
            let (pty, seen) = start(&format!("trap '' HUP; printf ready; read line && : >'{}'; sleep 30", marker.display()));
            seen.says("ready").await;
            pty.write("half a line");
            seen.says("half a line").await;
            let shell = pty.pid().to_string();
            pty.kill();
            drop(pty);
            sleep(Duration::from_millis(500)).await;
            assert!(!marker.exists(), "Enter was typed for the user");
            std::process::Command::new("kill").args(["-KILL", &shell]).status().unwrap();
            seen.ends().await;
        });
    }

    #[test]
    fn ends_a_whole_group_by_the_pid_of_its_shell() {
        run(async {
            let (pty, seen) = start("trap '' HUP; sh -c 'echo child $$; exec sleep 60'");
            seen.until("child", |output, _| output.ends_with('\n')).await;
            let child = word_after(&seen.output(), "child ").to_owned();
            end_tree(pty.pid());
            seen.ends().await;
            assert!(gone(&child).await);
            // no group of number 0: that would be ours
            end_tree(0);
        });
    }

    #[test]
    fn says_why_a_shell_cannot_start() {
        run(async {
            let seen = Seen::default();
            let nowhere = Spawn { cwd: "/nowhere/at/all".to_owned(), ..script("true") };
            assert!(NativePtys.spawn(nowhere, seen.events()).err().unwrap().contains("/nowhere/at/all"), "not started elsewhere");
            let missing = Spawn { file: "/no/such/shell".to_owned(), ..script("true") };
            assert!(NativePtys.spawn(missing, seen.events()).is_err());
        });
    }
}

/// The same with `cmd`: ConPTY draws its own screen, so only what a shell says is looked for, not how it is laid out.
#[cfg(all(test, windows))]
mod windows_tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    use tokio::task::LocalSet;
    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::base::environment;

    #[derive(Clone, Default)]
    struct Seen(Rc<RefCell<(String, Option<i32>)>>);

    impl Seen {
        async fn until(&self, what: &str, done: impl Fn(&str, Option<i32>) -> bool) {
            let end = Instant::now() + Duration::from_secs(30);
            loop {
                if done(&self.0.borrow().0, self.0.borrow().1) {
                    return;
                }
                assert!(Instant::now() < end, "no {what} in {:?}", self.0.borrow());
                sleep(Duration::from_millis(10)).await;
            }
        }
        async fn says(&self, text: &str) {
            self.until(text, |output, _| output.contains(text)).await;
        }
        async fn ends(&self) -> i32 {
            self.until("exit", |_, exit| exit.is_some()).await;
            self.0.borrow().1.unwrap()
        }
    }

    fn start(args: &[&str]) -> (Box<dyn Pty>, Seen) {
        let env = environment::current();
        let file = env.iter().find(|(name, _)| name.eq_ignore_ascii_case("ComSpec")).map_or("cmd.exe", |(_, value)| value).to_owned();
        let args = args.iter().map(|&arg| arg.to_owned()).collect();
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let seen = Seen::default();
        let said = seen.0.clone();
        let events: PtyEvents = Box::new(move |event| match event {
            PtyEvent::Output(text) => said.borrow_mut().0.push_str(&text),
            PtyEvent::Exit(code) => said.borrow_mut().1 = Some(code),
        });
        (NativePtys.spawn(Spawn { file, args, cwd, cols: 100, rows: 30, env }, events).unwrap(), seen)
    }

    fn run(test: impl Future<Output = ()>) {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        LocalSet::new().block_on(&runtime, test);
    }

    #[test]
    fn a_shell_that_ends_with_3_gives_3_after_its_last_words() {
        run(async {
            let (_pty, seen) = start(&["/d", "/c", "echo bye& exit 3"]);
            assert_eq!(seen.ends().await, 3);
            assert!(seen.0.borrow().0.contains("bye"), "{:?}", seen.0.borrow());
            assert!(!seen.0.borrow().0.contains("\u{1b}[6n"), "the console's question is not shown to a page");
        });
    }

    #[test]
    fn takes_what_is_typed_and_is_resized() {
        run(async {
            let (pty, seen) = start(&["/d"]);
            seen.says(">").await;
            pty.resize(120, 40);
            pty.write("set /a 6*7\r");
            seen.says("42").await;
            pty.write("exit 5\r");
            assert_eq!(seen.ends().await, 5);
        });
    }

    #[test]
    fn closing_ends_the_shell() {
        run(async {
            let (pty, seen) = start(&["/d"]);
            seen.says(">").await;
            pty.kill();
            seen.ends().await;
        });
    }
}

#[cfg(test)]
mod cursor {
    use super::*;

    #[test]
    fn the_question_of_the_windows_console_is_taken_out_once() {
        let mut text = "\u{1b}[?9001h\u{1b}[6n\u{1b}[2J\u{1b}[6n".to_owned();
        assert!(take_cursor_query(&mut text));
        assert_eq!(text, "\u{1b}[?9001h\u{1b}[2J\u{1b}[6n");
        assert!(!take_cursor_query(&mut "plain".to_owned()));
    }
}
