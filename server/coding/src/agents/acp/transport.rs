//! The agent's process: JSON-RPC goes over its stdin and stdout, the end of its stderr says why it is gone.

use std::cell::Cell;
use std::cmp::Reverse;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{FutureExt, LocalBoxFuture, Shared};
use shared::types::Secret;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::process::{ChildStderr, Command};
use tokio::sync::{Notify, oneshot};
use tokio::time::timeout;

use crate::base::environment::Environment;
use crate::base::lines::Utf8Pieces;
use crate::base::process_tree::{self, Signal};
use crate::base::text;

/// Why the agent is gone, once it is: what it wrote last, else its exit code.
pub type Exited = Shared<LocalBoxFuture<'static, String>>;

pub struct Transport {
    /// the agent's stdout
    pub reader: Box<dyn AsyncRead + Unpin>,
    /// the agent's stdin
    pub writer: Box<dyn AsyncWrite + Unpin>,
    pub exited: Exited,
    pub kill: Rc<dyn Fn()>,
    /// none for one that runs no program here
    pub pid: Option<u32>,
}

pub fn exited(why: impl Future<Output = String> + 'static) -> Exited {
    why.boxed_local().shared()
}

/// How long the agent's process has to end after SIGTERM.
const KILL_DELAY: Duration = Duration::from_secs(3);
/// how much of its stderr is kept, in UTF-16 units
const STDERR_TAIL: usize = 1000;
/// how long the reason it is gone is waited for
pub(super) const EXIT_WAIT: Duration = Duration::from_secs(1);
/// how long what it wrote last is waited for once it ended: well within EXIT_WAIT, or the reason comes too late
const DRAIN_WAIT: Duration = Duration::from_millis(500);

/// A text with each of these values written as `***`, the longest first.
pub fn masked(text: &str, values: &[String]) -> String {
    let mut values: Vec<&String> = values.iter().filter(|value| !value.is_empty()).collect();
    values.sort_by_key(|value| Reverse(value.len()));
    values.into_iter().fold(text.to_owned(), |shown, value| shown.replace(value.as_str(), "***"))
}

/// A text cut on its left: the end of a value it starts with is written as `***` too.
fn masked_cut(text: &str, values: &[String]) -> String {
    let mut ends: Vec<&str> = values.iter().flat_map(|value| value.char_indices().skip(1).map(|(at, _)| &value[at..])).collect();
    ends.sort_by_key(|end| Reverse(end.len()));
    match ends.into_iter().find_map(|end| text.strip_prefix(end)) {
        Some(rest) => masked(&format!("***{rest}"), values),
        None => masked(text, values),
    }
}

/// The end of what the agent writes on its stderr.
struct Stderr {
    text: String,
    /// its start was dropped, maybe in the middle of a value
    cut: bool,
    kept: usize,
}

impl Stderr {
    fn push(&mut self, more: &str) {
        self.text.push_str(more);
        let length = text::len(&self.text);
        if length > self.kept {
            self.cut = true;
            self.text = text::slice(&self.text, (length - self.kept) as i64, None);
        }
    }

    fn tail(&self, secrets: &[String]) -> String {
        let shown = if self.cut { masked_cut(&self.text, secrets) } else { masked(&self.text, secrets) };
        text::trim(&text::slice(&shown, -(STDERR_TAIL as i64), None)).to_owned()
    }
}

fn gone(why: String) -> Transport {
    Transport { reader: Box::new(tokio::io::empty()), writer: Box::new(tokio::io::sink()), exited: exited(std::future::ready(why)), kill: Rc::new(|| {}), pid: None }
}

/// `code ${code ?? signal}` of Node.
fn code(status: std::io::Result<ExitStatus>) -> String {
    let status = match status {
        Ok(status) => status,
        Err(error) => return error.to_string(),
    };
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        let names = [
            (libc::SIGHUP, "SIGHUP"),
            (libc::SIGINT, "SIGINT"),
            (libc::SIGABRT, "SIGABRT"),
            (libc::SIGKILL, "SIGKILL"),
            (libc::SIGSEGV, "SIGSEGV"),
            (libc::SIGPIPE, "SIGPIPE"),
            (libc::SIGTERM, "SIGTERM"),
        ];
        return names.iter().find(|(number, _)| *number == signal).map_or_else(|| format!("code {signal}"), |(_, name)| format!("code {name}"));
    }
    format!("code {}", status.code().unwrap_or_default())
}

/// Starts the agent. Must run inside a `LocalSet`. The end of its stderr becomes the error a session shows, devices
/// included: the values of `secrets` (a custom command's NAME=value words) are masked in it, a value cut by the kept tail too.
pub fn spawn_transport(file: &str, args: &[String], cwd: &Path, env: &Environment, secrets: &[Secret]) -> Transport {
    let secrets: Vec<String> = secrets.iter().map(|secret| secret.expose().to_owned()).collect();
    let secrets = secrets.as_slice();
    let mut command = Command::new(file);
    command.args(args).current_dir(cwd).env_clear().envs(env).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (mut child, tree) = match process_tree::spawn_bound(command) {
        Ok(spawned) => spawned,
        Err(error) => {
            let why = match error.kind() {
                ErrorKind::NotFound => "ENOENT".to_owned(),
                ErrorKind::PermissionDenied => "EACCES".to_owned(),
                _ => error.to_string(),
            };
            return gone(masked(&format!("spawn {file} {why}"), secrets));
        }
    };
    let (Some(stdin), Some(stdout), Some(mut stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else { unreachable!("the three were asked as pipes") };
    let pid = Some(tree.pid());
    let tree = Rc::new(tree);
    // the process ended and nothing holds its pipes any more: there is nothing left to stop
    let closed = Rc::new(Cell::new(false));
    let killed = Rc::new(Notify::new());
    let (told, why) = oneshot::channel();
    let longest = secrets.iter().map(|value| text::len(value)).max().unwrap_or_default();
    let secrets = secrets.to_vec();
    tokio::task::spawn_local({
        let (tree, closed, killed) = (tree.clone(), closed.clone(), killed.clone());
        async move {
            let ended = async {
                let mut said = Stderr { text: String::new(), cut: false, kept: STDERR_TAIL + longest };
                let (status, drained) = {
                    let drain = drain(&mut stderr, &mut said);
                    tokio::pin!(drain);
                    let mut drained = false;
                    let status = loop {
                        tokio::select! {
                            status = child.wait() => break status,
                            () = &mut drain, if !drained => drained = true,
                        }
                    };
                    // what it wrote last may still be in the pipe, and a program it started may hold it for ever
                    drained = drained || timeout(DRAIN_WAIT, &mut drain).await.is_ok();
                    (status, drained)
                };
                let tail = said.tail(&secrets);
                let _ = told.send(if tail.is_empty() { code(status) } else { tail });
                if !drained {
                    self::drain(&mut stderr, &mut said).await;
                }
                closed.set(true);
            };
            tokio::pin!(ended);
            tokio::select! {
                () = &mut ended => {}
                () = killed.notified() => if timeout(KILL_DELAY, &mut ended).await.is_err() {
                    tree.signal(Signal::Kill);
                    ended.await;
                }
            }
        }
    });
    let kill = Rc::new(move || {
        if !closed.get() {
            // at once, so that it is asked even when the server is ending
            tree.signal(Signal::Term);
            killed.notify_one();
        }
    });
    Transport { reader: Box::new(stdout), writer: Box::new(stdin), exited: exited(async { why.await.unwrap_or_default() }), kill, pid }
}

async fn drain(stderr: &mut ChildStderr, said: &mut Stderr) {
    let mut pieces = Utf8Pieces::default();
    let mut chunk = [0; 4096];
    while let Ok(count @ 1..) = stderr.read(&mut chunk).await {
        said.push(&pieces.push(&chunk[..count]));
    }
    said.push(&pieces.finish());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::environment;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::task::LocalSet;

    /// `node -e script`, as an agent: every system's tests have node.
    fn node(script: &str, env: &Environment, secrets: &[Secret]) -> Transport {
        spawn_transport("node", &["-e".to_owned(), script.to_owned()], Path::new("."), env, secrets)
    }

    async fn why(transport: &Transport) -> String {
        timeout(Duration::from_secs(20), transport.exited.clone()).await.expect("the process ends")
    }

    async fn line(reader: &mut BufReader<Box<dyn AsyncRead + Unpin>>) -> String {
        let mut line = String::new();
        timeout(Duration::from_secs(20), reader.read_line(&mut line)).await.expect("a line").unwrap();
        line.trim_end().to_owned()
    }

    /// masks a custom command's values in what the agent wrote before dying, one cut by the tail too
    #[tokio::test]
    async fn masks_values_in_what_the_agent_wrote_before_dying() {
        LocalSet::new()
            .run_until(async {
                let key = "sk-live-0123456789abcdef".to_owned();
                let mut env = environment::current();
                env.insert("API_KEY".to_owned(), key.clone());
                for after in [960, 980] {
                    let script = format!(r#"process.stderr.write("x".repeat(50) + process.env.API_KEY + " bad key " + process.env.API_KEY + "y".repeat({after}));process.exit(3)"#);
                    let told = why(&node(&script, &env, &[Secret::from(key.clone())])).await;
                    assert!(!told.contains("cdef"), "not even the end of a value the tail cuts ({after}): {told}");
                    assert!(told.contains("bad key ***"), "{told}");
                }
            })
            .await;
    }

    #[tokio::test]
    async fn says_why_the_agent_is_gone() {
        LocalSet::new()
            .run_until(async {
                let env = environment::current();
                assert_eq!(why(&node("process.exit(3)", &env, &[])).await, "code 3");
                assert_eq!(why(&node("process.stderr.write('  not logged in\\n');process.exit(3)", &env, &[])).await, "not logged in");
                let missing = spawn_transport("/nowhere/at/all", &[], Path::new("."), &env, &[]);
                assert_eq!(why(&missing).await, "spawn /nowhere/at/all ENOENT");
                // only the variables given: not even one that cargo set for this process
                let mut fewer = env.clone();
                fewer.remove("CARGO_MANIFEST_DIR");
                assert_eq!(why(&node("process.stderr.write(String(process.env.CARGO_MANIFEST_DIR));process.exit(1)", &fewer, &[])).await, "undefined");
            })
            .await;
    }

    #[tokio::test]
    async fn carries_the_lines_both_ways_and_is_killed_even_when_it_ignores_term() {
        LocalSet::new()
            .run_until(async {
                let script = "process.on('SIGTERM',()=>{});process.stdin.on('data',(d)=>process.stdout.write('got '+d));setInterval(()=>{},1000)";
                let mut transport = node(script, &environment::current(), &[]);
                transport.writer.write_all(b"one\n").await.unwrap();
                let mut reader = BufReader::new(transport.reader);
                assert_eq!(line(&mut reader).await, "got one");
                (transport.kill)();
                let gone = timeout(Duration::from_secs(10), transport.exited.clone()).await.expect("SIGKILL after SIGTERM was ignored");
                assert_eq!(gone, if cfg!(windows) { "code 1" } else { "code SIGKILL" });
            })
            .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn says_why_even_while_something_it_started_holds_its_stderr() {
        LocalSet::new()
            .run_until(async {
                // the agent ends, a program of its own keeps its stderr open
                let transport =
                    spawn_transport("/bin/sh", &["-c".to_owned(), "echo broke >&2; sleep 30 >/dev/null & exit 2".to_owned()], Path::new("."), &environment::current(), &[]);
                assert_eq!(timeout(Duration::from_secs(10), transport.exited.clone()).await.expect("it does not wait for the other program"), "broke");
                // and killing takes that program too
                (transport.kill)();
            })
            .await;
    }
}
