//! A command the user runs with "!" in a session's field, like Claude Code's bash mode in the terminal.
//! Snowkite runs it itself, in the session's folder, with the user's shell and the environment Claude Code gets, without the
//! model. The scripts of pipelines and triggers run here too (run.rs), with the options below.

use std::future::{pending, ready};
use std::path::Path;
use std::pin::pin;
use std::process::Stdio;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, select_all};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::watch;
use tokio::task::spawn_local;
use tokio::time::{Instant, sleep, sleep_until};

use crate::base::environment::Environment;
use crate::base::lines::Utf8Pieces;
use crate::base::process_tree::{self, Signal, Tree};
use crate::base::text;

const TIMEOUT: Duration = Duration::from_secs(120);
const KILL_DELAY: Duration = Duration::from_secs(3);
/// How long after the kill the pipes are still read, before they are closed.
const CUT_DELAY: Duration = Duration::from_millis(500);
/// Kept of each stream: the end, where the useful part of a long output usually is.
const MAX_CHARS: usize = 30_000;

/// `stopped`: by the user (the signal) or out of time (`timed_out`). `output`: both streams in the order they came.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShellResult {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub output: String,
    pub ms: u64,
    pub timed_out: bool,
    pub stopped: bool,
}

/// What a script adds to a "!" command: text on stdin, its own time limit, more environment variables. No `Debug`: the
/// variables hold keys.
#[derive(Default)]
pub struct ShellOptions {
    pub input: Option<String>,
    pub timeout: Option<Duration>,
    pub env: Environment,
}

/// `AbortSignal`s: the command stops as soon as one says true. A sender gone without having said so stops nothing.
pub type Stops = Vec<watch::Receiver<bool>>;

pub trait ShellRunner {
    /// Starts the command at once. It goes on to its end, its time limit or a stop even if nobody waits for the result.
    fn run(&self, command: &str, cwd: &Path, stops: Stops, options: Option<ShellOptions>) -> LocalBoxFuture<'static, ShellResult>;
}

/// The end of a stream as it comes, never more than `MAX_CHARS` UTF-16 units.
#[derive(Default)]
struct Tail {
    text: String,
    units: usize,
    cut: bool,
}

impl Tail {
    // only what goes over is walked: a chatty command writes many small pieces
    fn push(&mut self, piece: &str) {
        self.text.push_str(piece);
        self.units += text::len(piece);
        if self.units <= MAX_CHARS {
            return;
        }
        let (mut over, mut end, mut half) = (self.units - MAX_CHARS, 0, false);
        for c in self.text.chars() {
            if over == 0 {
                break;
            }
            end += c.len_utf8();
            half = c.len_utf16() > over;
            over = over.saturating_sub(c.len_utf16());
        }
        // half of an emoji left by the cut reads as U+FFFD, as node writes it out
        self.text.replace_range(..end, if half { "\u{fffd}" } else { "" });
        (self.units, self.cut) = (MAX_CHARS, true);
    }

    /// What is given of it: "…" for what was cut, and without the last line break.
    fn end(mut self) -> String {
        if self.cut {
            self.text.insert(0, '…');
        }
        if self.text.ends_with('\n') {
            self.text.pop();
            if self.text.ends_with('\r') {
                self.text.pop();
            }
        }
        self.text
    }
}

pub struct Shell {
    environment: Environment,
}

impl Shell {
    pub fn new(environment: Environment) -> Self {
        Self { environment }
    }

    /// The user's shell running `command`.
    fn command(&self, command: &str) -> Command {
        let of = |name: &str, other: &str| self.environment.get(name).filter(|value| !value.is_empty()).map_or_else(|| other.to_owned(), String::clone);
        #[cfg(not(windows))]
        {
            let mut shell = Command::new(of("SHELL", "/bin/sh"));
            shell.args(["-c", command]);
            shell
        }
        #[cfg(windows)]
        {
            let mut shell = Command::new(of("ComSpec", "cmd.exe"));
            // as written: cmd takes away the outer quotes alone (/s)
            shell.raw_arg("/d /s /c").raw_arg(format!("\"{command}\""));
            shell
        }
    }
}

impl ShellRunner for Shell {
    fn run(&self, command: &str, cwd: &Path, stops: Stops, options: Option<ShellOptions>) -> LocalBoxFuture<'static, ShellResult> {
        let started = Instant::now();
        // a script, which has to end: its pipes are closed, and nothing it started is left once it is stopped
        let is_script = options.is_some();
        let options = options.unwrap_or_default();
        let mut shell = self.command(command);
        let stdin = if options.input.is_some() { Stdio::piped() } else { Stdio::null() };
        shell.current_dir(cwd).env_clear().envs(&self.environment).envs(&options.env).stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
        let file = shell.as_std().get_program().to_string_lossy().into_owned();
        // a process group of its own, so a timeout stops what the command started too
        let task = match process_tree::spawn_bound(shell) {
            Ok((child, tree)) => spawn_local(follow(Started { child, tree, at: started, input: options.input, limit: options.timeout.unwrap_or(TIMEOUT), is_script }, stops)),
            Err(error) => {
                let why = format!("Error: spawn {file}: {error}");
                let stopped = stops.iter().any(|stop| *stop.borrow());
                return ready(ShellResult { stderr: why.clone(), output: why, ms: ms_since(started), stopped, ..ShellResult::default() }).boxed_local();
            }
        };
        async move { task.await.expect("a command's task ends with its result") }.boxed_local()
    }
}

fn ms_since(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

/// Resolves once one of the signals says stop.
pub async fn stopped(stops: &mut Stops) {
    if stops.is_empty() {
        return pending().await;
    }
    let each = stops.iter_mut().map(|stop| {
        async move {
            if stop.wait_for(|stop| *stop).await.is_err() {
                pending::<()>().await;
            }
        }
        .boxed_local()
    });
    select_all(each).await;
}

/// The next piece of a pipe, empty at its end; never anything once it is closed.
async fn piece(pipe: &mut Option<impl AsyncRead + Unpin>, buffer: &mut [u8]) -> usize {
    match pipe {
        Some(pipe) => pipe.read(buffer).await.unwrap_or(0),
        None => pending().await,
    }
}

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => pending().await,
    }
}

/// One pipe of the child, and the end of what it wrote.
struct Stream<R> {
    pipe: Option<R>,
    buffer: Vec<u8>,
    pieces: Utf8Pieces,
    kept: Tail,
}

impl<R: AsyncRead + Unpin> Stream<R> {
    fn new(pipe: Option<R>) -> Self {
        Self { pipe, buffer: vec![0; 8192], pieces: Utf8Pieces::default(), kept: Tail::default() }
    }

    /// Keeps the `count` bytes just read, here and among both streams.
    fn keep(&mut self, count: usize, both: &mut Tail) {
        let text = if count == 0 {
            self.pipe = None;
            self.pieces.finish()
        } else {
            self.pieces.push(&self.buffer[..count])
        };
        self.kept.push(&text);
        both.push(&text);
    }
}

struct Started {
    child: Child,
    tree: Tree,
    at: Instant,
    input: Option<String>,
    limit: Duration,
    is_script: bool,
}

/// Reads the child to its end, and stops it when asked or out of time.
async fn follow(Started { mut child, tree, at, input, limit, is_script }: Started, mut stops: Stops) -> ShellResult {
    // a command may end without reading what it is given (EPIPE): its exit code alone says how it went
    let mut feeding = child.stdin.take().zip(input).map(|(mut pipe, input)| {
        async move {
            let _ = pipe.write_all(input.as_bytes()).await;
        }
        .boxed_local()
    });
    let mut out = Stream::new(child.stdout.take());
    let mut err = Stream::new(child.stderr.take());
    let mut both = Tail::default();
    let mut exit = None;
    let (mut timed_out, mut stopped_at, mut kill_at, mut cut_at) = (false, None, None, None);
    let mut asked = pin!(stopped(&mut stops));
    let mut out_of_time = pin!(sleep(limit));

    while exit.is_none() || out.pipe.is_some() || err.pipe.is_some() {
        let stop = tokio::select! {
            count = piece(&mut out.pipe, &mut out.buffer) => { out.keep(count, &mut both); false }
            count = piece(&mut err.pipe, &mut err.buffer) => { err.keep(count, &mut both); false }
            status = child.wait(), if exit.is_none() => {
                exit = Some(status.ok().and_then(|status| status.code()));
                // what the command left running is given no more input
                feeding = None;
                false
            }
            () = async { feeding.as_mut().expect("asked while there is input").await }, if feeding.is_some() => { feeding = None; false }
            () = &mut asked, if stopped_at.is_none() => true,
            () = &mut out_of_time, if stopped_at.is_none() => { timed_out = true; true }
            () = until(kill_at) => {
                // a command that ignores SIGTERM (a dev server, a watcher) is killed a moment later
                tree.signal(Signal::Kill);
                kill_at = None;
                // a process that left the group survives the kill and would hold the pipes for as long as it lives
                cut_at = Some(Instant::now() + CUT_DELAY);
                false
            }
            () = until(cut_at) => { (out.pipe, err.pipe, cut_at) = (None, None, None); false }
        };
        if stop {
            tree.signal(Signal::Term);
            stopped_at = Some(Instant::now());
            kill_at = Some(Instant::now() + KILL_DELAY);
        }
    }

    let ms = ms_since(at);
    // what is left of a stopped script's group once its output is closed (it was writing elsewhere) has until the kill
    // was due to end, then is killed
    if let Some(stopped_at) = stopped_at.filter(|_| is_script && cfg!(unix)) {
        while tree.alive() && Instant::now() < stopped_at + KILL_DELAY {
            sleep(Duration::from_millis(50)).await;
        }
        tree.signal(Signal::Kill);
    }
    ShellResult { code: exit.flatten(), stdout: out.kept.end(), stderr: err.kept.end(), output: both.end(), ms, timed_out, stopped: stopped_at.is_some() }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tokio::task::LocalSet;

    use super::*;
    #[cfg(unix)]
    use crate::scripts::testing::alive_after_a_while;
    use crate::scripts::testing::{node, node_path};

    fn shell() -> Shell {
        let mut environment = crate::base::environment::current();
        environment.insert("SHELL".to_owned(), "/bin/sh".to_owned());
        Shell::new(environment)
    }

    fn temp() -> PathBuf {
        std::env::temp_dir()
    }

    /// A stop to give a command, and what says it.
    fn stop() -> (watch::Sender<bool>, Stops) {
        let (sender, receiver) = watch::channel(false);
        (sender, vec![receiver])
    }

    fn stop_in(sender: watch::Sender<bool>, after: u64) {
        spawn_local(async move {
            sleep(Duration::from_millis(after)).await;
            sender.send_replace(true);
        });
    }

    #[cfg(unix)]
    fn limit(ms: u64) -> Option<ShellOptions> {
        Some(ShellOptions { timeout: Some(Duration::from_millis(ms)), ..ShellOptions::default() })
    }

    async fn local(test: impl Future<Output = ()>) {
        LocalSet::new().run_until(test).await;
    }

    /// runs a command in the folder and keeps what it wrote
    #[tokio::test]
    async fn runs_a_command_and_keeps_what_it_wrote() {
        local(async {
            let command = if cfg!(windows) { "(echo out)&(echo err)>&2&exit /b 3" } else { "echo out; echo err >&2; exit 3" };
            let result = shell().run(command, &temp(), vec![], None).await;
            assert_eq!((result.code, result.stdout.as_str(), result.stderr.as_str(), result.stopped), (Some(3), "out", "err", false));
        })
        .await;
    }

    /// stops the command and what it started when asked
    #[tokio::test]
    async fn stops_the_command_and_what_it_started() {
        local(async {
            let (sender, stops) = stop();
            let command = if cfg!(windows) { "(echo started)&ping -n 31 127.0.0.1 >nul" } else { "echo started; sleep 30 & wait" };
            let running = shell().run(command, &temp(), stops, None);
            stop_in(sender, 1000);
            let result = running.await;
            assert!(result.stopped);
            assert!(!result.timed_out);
            assert_eq!(result.stdout, "started");
            assert!(result.ms < 5000);
        })
        .await;
    }

    /// runs a quoted executable path and keeps quoted arguments intact
    #[tokio::test]
    async fn runs_a_quoted_executable_path() {
        local(async {
            let command = format!("\"{}\" -e \"process.stdout.write('spaces & symbols')\"", node_path());
            let result = shell().run(&command, &temp(), vec![], None).await;
            assert_eq!(result.code, Some(0), "{}", result.stderr);
            assert_eq!(result.stdout, "spaces & symbols");
        })
        .await;
    }

    /// kills a command that ignores being asked to stop
    #[cfg(unix)]
    #[tokio::test]
    async fn kills_a_command_that_ignores_being_asked_to_stop() {
        local(async {
            let (sender, stops) = stop();
            let running = shell().run("trap '' TERM; sleep 30", &temp(), stops, None);
            stop_in(sender, 1000);
            let result = running.await;
            assert!(result.stopped);
            assert!(result.ms < 8000);
        })
        .await;
    }

    /// writes the input on stdin as it is
    #[tokio::test]
    async fn writes_the_input_on_stdin_as_it_is() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let input = "$(touch x)\"; exit 9";
            let command = node(folder.path(), "cat", "process.stdin.pipe(process.stdout)");
            let options = ShellOptions { input: Some(input.to_owned()), ..ShellOptions::default() };
            let result = shell().run(&command, folder.path(), vec![], Some(options)).await;
            assert_eq!((result.code, result.stdout.as_str()), (Some(0), input));
            assert!(!folder.path().join("x").exists());
        })
        .await;
    }

    /// ends normally when the command never reads a large input
    #[tokio::test]
    async fn ends_normally_when_the_input_is_never_read() {
        local(async {
            let command = if cfg!(windows) { "exit /b 0" } else { "exit 0" };
            let options = ShellOptions { input: Some("x".repeat(4_000_000)), ..ShellOptions::default() };
            let result = shell().run(command, &temp(), vec![], Some(options)).await;
            assert_eq!(result.code, Some(0), "{}", result.stderr);
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn ends_when_what_it_left_running_holds_the_input_open() {
        local(async {
            let options = ShellOptions { input: Some("x".repeat(4_000_000)), ..ShellOptions::default() };
            let result = timeout_of(10, shell().run("exec 3<&0; sleep 20 <&3 >/dev/null 2>&1 & echo $!", &temp(), vec![], Some(options))).await;
            // SAFETY: kill takes two numbers and touches no memory
            unsafe { libc::kill(result.stdout.parse().unwrap(), libc::SIGKILL) };
            assert_eq!(result.code, Some(0));
        })
        .await;
    }

    #[cfg(unix)]
    async fn timeout_of(seconds: u64, run: LocalBoxFuture<'static, ShellResult>) -> ShellResult {
        tokio::time::timeout(Duration::from_secs(seconds), run).await.expect("the command ends")
    }

    /// adds the variables given to the environment
    #[tokio::test]
    async fn adds_the_variables_given_to_the_environment() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let command = node(folder.path(), "env", "process.stdout.write(process.env.GIVEN + \" \" + !!process.env.PATH)");
            let options = ShellOptions { env: Environment::from([("GIVEN".to_owned(), "value".to_owned())]), ..ShellOptions::default() };
            let result = shell().run(&command, folder.path(), vec![], Some(options)).await;
            assert_eq!(result.stdout, "value true");
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn gives_the_command_no_variable_but_those_given() {
        local(async {
            let environment = Environment::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned())]);
            let result = Shell::new(environment).run("echo \"${HOME-unset} ${CARGO_MANIFEST_DIR-unset}\"", &temp(), vec![], None).await;
            assert_eq!(result.stdout, "unset unset");
        })
        .await;
    }

    /// keeps both streams in the order they came
    #[tokio::test]
    async fn keeps_both_streams_in_the_order_they_came() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let code =
                "const say = (stream, text, at) => setTimeout(() => process[stream].write(text), at); say('stdout', 'a', 0); say('stderr', 'b', 150); say('stdout', 'c', 300);";
            let result = shell().run(&node(folder.path(), "order", code), folder.path(), vec![], None).await;
            assert_eq!((result.output.as_str(), result.stdout.as_str(), result.stderr.as_str()), ("abc", "ac", "b"));
        })
        .await;
    }

    /// keeps the end of a long output
    #[tokio::test]
    async fn keeps_the_end_of_a_long_output() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let command = node(folder.path(), "long", "process.stdout.write('x'.repeat(100000) + 'end')");
            let result = shell().run(&command, folder.path(), vec![], None).await;
            assert_eq!(text::len(&result.output), 30_001);
            assert!(result.output.starts_with('…') && result.output.ends_with("end"));
        })
        .await;
    }

    #[test]
    fn counts_and_cuts_as_javascript_does() {
        let mut tail = Tail::default();
        tail.push(&"x".repeat(MAX_CHARS));
        assert_eq!(tail.end(), "x".repeat(MAX_CHARS));
        // an emoji counts two, and half of one left by the cut reads as U+FFFD
        let mut tail = Tail::default();
        tail.push("😀");
        tail.push(&"é".repeat(MAX_CHARS - 1));
        assert_eq!(tail.end(), format!("…\u{fffd}{}", "é".repeat(MAX_CHARS - 1)));
        let mut tail = Tail::default();
        tail.push("done\r\n");
        assert_eq!(tail.end(), "done");
    }

    /// stops after the time it is given, with what it started
    #[cfg(unix)]
    #[tokio::test]
    async fn stops_after_the_time_it_is_given() {
        local(async {
            let result = shell().run("sleep 30 & echo $!; wait", &temp(), vec![], limit(1000)).await;
            assert_eq!((result.timed_out, result.stopped), (true, true));
            assert!(result.ms < 5000);
            assert!(!alive_after_a_while(result.stdout.parse().unwrap()).await);
        })
        .await;
    }

    /// kills what it started and that ignores being asked to stop, its output elsewhere
    #[cfg(unix)]
    #[tokio::test]
    async fn kills_what_ignores_being_asked_with_its_output_elsewhere() {
        local(async {
            let (sender, stops) = stop();
            let running = shell().run("(trap '' TERM; exec sleep 30) >/dev/null 2>&1 & echo $!; wait", &temp(), stops, Some(ShellOptions::default()));
            stop_in(sender, 1000);
            let result = running.await;
            assert!(!alive_after_a_while(result.stdout.parse().unwrap()).await);
        })
        .await;
    }

    /// says stopped, not out of time, when the time runs out after it was told to stop
    #[cfg(unix)]
    #[tokio::test]
    async fn says_stopped_not_out_of_time() {
        local(async {
            let (sender, stops) = stop();
            let running = shell().run("trap '' TERM; sleep 30", &temp(), stops, limit(1500));
            stop_in(sender, 1000);
            let result = running.await;
            assert_eq!((result.stopped, result.timed_out), (true, false));
        })
        .await;
    }

    /// ends even when a process that left its group still holds the output
    #[cfg(unix)]
    #[tokio::test]
    async fn ends_even_when_a_leaver_holds_the_output() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let leaver = "const child = require('child_process').spawn(process.execPath, ['-e', 'setTimeout(() => {}, 20000)'], { detached: true, stdio: 'inherit' }); child.unref(); process.stdout.write(String(child.pid));";
            let result = shell().run(&node(folder.path(), "leaver", leaver), folder.path(), vec![], limit(500)).await;
            // SAFETY: kill takes two numbers and touches no memory
            unsafe { libc::kill(result.stdout.parse().unwrap(), libc::SIGKILL) };
            assert!(result.timed_out);
            assert!(result.ms < 8000, "took {} ms", result.ms);
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn tells_a_command_killed_by_a_signal_from_one_that_did_not_start() {
        local(async {
            let killed = shell().run("kill -9 $$", &temp(), vec![], None).await;
            assert_eq!((killed.code, killed.output.as_str(), killed.stopped), (None, "", false));
            let never = Shell::new(Environment::from([("SHELL".to_owned(), "/nowhere/sh".to_owned())])).run("true", &temp(), vec![], None).await;
            assert_eq!(never.code, None);
            assert!(never.stderr.contains("/nowhere/sh") && never.output == never.stderr, "{never:?}");
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn goes_on_to_its_time_limit_when_nobody_waits() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            drop(shell().run("sleep 30 & echo $! > pid; wait", folder.path(), vec![], limit(500)));
            sleep(Duration::from_millis(1500)).await;
            let pid = std::fs::read_to_string(folder.path().join("pid")).expect("it started");
            assert!(!alive_after_a_while(pid.trim().parse().unwrap()).await);
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stops_a_command_whose_daemon_holds_the_output() {
        local(async {
            let daemon = r"/usr/bin/perl -MPOSIX -e 'exit if fork; POSIX::setsid(); sleep 25'; echo started";
            let (sender, stops) = stop();
            // long enough for the shell to have written its word on a slow machine: stopped sooner, there is nothing to read
            stop_in(sender, 2000);
            let ended = tokio::time::timeout(Duration::from_secs(10), shell().run(daemon, &temp(), stops, None)).await;
            let result = ended.expect("the stop does not wait for the daemon");
            assert_eq!((result.stopped, result.stdout.as_str()), (true, "started"));
        })
        .await;
    }
}
