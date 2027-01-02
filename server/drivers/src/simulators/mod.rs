//! An iOS simulator per session, shown live beside its thread, that the user and the agent both touch
//! (shared/simulator.ts).
//!
//! `xcrun simctl` lists, boots and shuts down the devices; the pictures and the touches go through a process apart
//! (native/package/simulator-host.mjs, serve-sim inside, see host.rs), started with the first device and stopped with the last
//! one. A device belongs to one session at a time. Snowkite shuts down only the devices it booted: one that was already on
//! is left on.

pub mod android;
pub mod apps;
pub mod devices;
pub mod elements;
pub mod film;
pub mod host;
pub mod keys;
pub mod manager;
pub mod phones;
pub mod pointed;
pub mod settings;

#[cfg(test)]
mod phones_tests;
#[cfg(test)]
mod pure_tests;

use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::base::environment::Environment;

pub use manager::{Deps, Error, Simulators};

const COMMAND: Duration = Duration::from_secs(30);
const MAX_OUTPUT: u64 = 40 * 1024 * 1024;

/// What a program said; `stderr` is "timeout" for one killed because it took too long.
#[derive(Debug, Clone)]
pub struct Ran {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Default)]
pub struct RunOptions {
    /// written to its standard input
    pub input: Option<String>,
    pub timeout: Option<Duration>,
    /// added to the server's own
    pub env: &'static [(&'static str, &'static str)],
}

/// What is asked or told about a session or a device, by its id.
pub type Ask<T> = Box<dyn Fn(&str) -> T>;
pub type Tell<T> = Box<dyn Fn(&str, T)>;

/// How the programs of the simulators are run; a test gives its own.
pub type Run = Rc<dyn Fn(&str, &[String], RunOptions) -> LocalBoxFuture<'static, Ran>>;

/// What a program printed, byte for byte, or why it failed: a screen's picture is no text.
pub type Shot = Rc<dyn Fn(&str, &[String], RunOptions) -> LocalBoxFuture<'static, Result<Vec<u8>, String>>>;

/// As [`run_in`], for what is not text.
pub fn shot_in(environment: Environment) -> Shot {
    Rc::new(move |program: &str, args: &[String], options: RunOptions| {
        let mut command = Command::new(program);
        command.args(args).env_clear().envs(&environment).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        async move {
            let (code, stdout, stderr) = ran_bytes(command, options.input, options.timeout.unwrap_or(COMMAND)).await;
            if code == 0 { Ok(stdout) } else { Err(stderr) }
        }
        .boxed_local()
    })
}

/// The same with this environment and no other: what runs the code of a project never gets the server's own.
pub fn run_in(environment: Environment) -> Run {
    Rc::new(move |program: &str, args: &[String], options: RunOptions| {
        let mut command = Command::new(program);
        command.args(args).env_clear().envs(&environment).envs(options.env.iter().copied()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        async move { ran(command, options.input, options.timeout.unwrap_or(COMMAND)).await }.boxed_local()
    })
}

/// The programs as they are on this computer.
pub fn run() -> Run {
    Rc::new(|program: &str, args: &[String], options: RunOptions| {
        let mut command = Command::new(program);
        command.args(args).envs(options.env.iter().copied()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        async move { ran(command, options.input, options.timeout.unwrap_or(COMMAND)).await }.boxed_local()
    })
}

async fn ran(command: Command, input: Option<String>, limit: Duration) -> Ran {
    let (code, stdout, stderr) = ran_bytes(command, input, limit).await;
    Ran { code, stdout: String::from_utf8_lossy(&stdout).into_owned(), stderr }
}

async fn ran_bytes(mut command: Command, input: Option<String>, limit: Duration) -> (i32, Vec<u8>, String) {
    let failed = |stderr: String| (1, Vec::new(), stderr);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return failed(error.to_string()),
    };
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let ended = tokio::time::timeout(limit, async {
        let write = async {
            if let (Some(mut stdin), Some(input)) = (stdin, input) {
                // one that does not read it ends all the same
                let _ = stdin.write_all(input.as_bytes()).await;
            }
        };
        let (mut said, mut complained) = (Vec::new(), Vec::new());
        let read = async {
            if let Some(stdout) = stdout {
                stdout.take(MAX_OUTPUT).read_to_end(&mut said).await?;
            }
            Ok::<_, std::io::Error>(())
        };
        let hear = async {
            if let Some(stderr) = stderr {
                stderr.take(MAX_OUTPUT).read_to_end(&mut complained).await?;
            }
            Ok::<_, std::io::Error>(())
        };
        let ((), read, heard) = tokio::join!(write, read, hear);
        read.and(heard)?;
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status.code().unwrap_or(1), said, String::from_utf8_lossy(&complained).trim().to_owned()))
    })
    .await;
    match ended {
        Ok(Ok(ran)) => ran,
        Ok(Err(error)) => failed(error.to_string()),
        Err(_) => failed("timeout".to_owned()),
    }
}

/// Runs a program that outlives Snowkite, which does not wait for it.
pub fn run_detached(program: &str, args: &[String]) {
    let mut command = std::process::Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    // nothing to tell: the server is stopping
    let _ = command.spawn();
}
