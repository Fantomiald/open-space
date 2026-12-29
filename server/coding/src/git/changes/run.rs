//! A program run without a shell, as node's execFile: its output once it ended, within a time and a size.

use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::base::json::{self, as_string};
use crate::base::text;

/// What a program said; `code` is -1 when it has none (not started, stopped, too long or too much).
#[derive(Debug, Clone, PartialEq)]
pub struct CliResult {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    /// there is no such program (or no such folder to run it in, which node does not tell apart)
    pub missing: bool,
}

impl CliResult {
    /// gh's own words for what went wrong, its usage left out.
    pub fn gh_words(&self) -> String {
        let answer = json::parse(&self.stdout).unwrap_or_default();
        let rows = self.stderr.split('\n').map(text::trim).find(|line| {
            let lower = line.to_ascii_lowercase();
            !line.is_empty() && !["usage:", "flags:", "flag:"].iter().any(|mark| lower.starts_with(mark))
        });
        let said = rows.unwrap_or_else(|| as_string(&answer["message"], ""));
        let said = text::slice(said.strip_prefix("gh: ").unwrap_or(said), 0, Some(400));
        if said.is_empty() { format!("gh: exit {}", self.code) } else { said }
    }
}

async fn bounded(pipe: Option<impl AsyncRead + Unpin>, most: u64) -> io::Result<Vec<u8>> {
    let mut read = Vec::new();
    if let Some(pipe) = pipe {
        pipe.take(most + 1).read_to_end(&mut read).await?;
    }
    if read.len() as u64 > most {
        return Err(io::Error::other("it wrote too much"));
    }
    Ok(read)
}

/// Runs `program`, with `environment` added to this process's own. Never fails: what went wrong is in the result. A
/// program still there after `limit`, or whose caller left, is killed.
pub async fn run(program: &str, args: &[String], cwd: Option<&Path>, environment: &[(&str, &str)], limit: Duration, most: u64) -> CliResult {
    let failed = |stderr: String, missing: bool| CliResult { code: -1, stdout: String::new(), stderr, missing };
    let mut command = Command::new(program);
    command.args(args).envs(environment.iter().copied()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return failed(error.to_string(), error.kind() == io::ErrorKind::NotFound),
    };
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let ended = tokio::time::timeout(limit, async { tokio::try_join!(bounded(stdout, most), bounded(stderr, most), child.wait()) }).await;
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    match ended {
        Ok(Ok((stdout, stderr, status))) => CliResult { code: status.code().unwrap_or(-1), stdout: text(stdout), stderr: text(stderr), missing: false },
        Ok(Err(error)) => failed(error.to_string(), false),
        Err(_) => failed(String::new(), false),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    async fn shell(script: &str, limit: u64, most: u64) -> CliResult {
        run("/bin/sh", &["-c".to_owned(), script.to_owned()], None, &[("SAID", "hello")], Duration::from_millis(limit), most).await
    }

    #[tokio::test]
    async fn gives_the_code_and_the_output() {
        let ran = shell("echo $SAID; echo no >&2; exit 8", 20_000, 100).await;
        assert_eq!(ran, CliResult { code: 8, stdout: "hello\n".to_owned(), stderr: "no\n".to_owned(), missing: false });
    }

    #[tokio::test]
    async fn gives_up_on_one_that_never_answers_or_says_too_much() {
        let started = std::time::Instant::now();
        assert_eq!(shell("sleep 30", 200, 100).await.code, -1);
        assert_eq!(shell("yes", 20_000, 1000).await.code, -1);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn says_a_program_that_is_not_there() {
        let ran = run("no-such-program-here", &[], None, &[], Duration::from_secs(5), 100).await;
        assert!(ran.missing && ran.code == -1);
    }
}
