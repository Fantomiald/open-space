//! Git as the workers read it (git.ts): never prompts, never takes a lock, and never runs a program the folder's own
//! .git/config or .gitattributes names (fsmonitor, external diff, textconv).

use std::path::Path;
use std::time::Duration;

use crate::git::changes::run::run;

const GIT_MAX_BUFFER: u64 = 10 * 1024 * 1024;
const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// What `git <args>` prints in `cwd`; fails when git fails, takes too long or says too much.
pub async fn worker_git(cwd: &Path, args: &[&str]) -> Result<String, String> {
    let args: Vec<String> = ["-c", "core.quotepath=off", "-c", "core.fsmonitor=false"].iter().chain(args).map(|&arg| arg.to_owned()).collect();
    let environment = [("GIT_OPTIONAL_LOCKS", "0"), ("LC_ALL", "C"), ("GIT_TERMINAL_PROMPT", "0")];
    let ran = run("git", &args, Some(cwd), &environment, GIT_TIMEOUT, GIT_MAX_BUFFER).await;
    if ran.code == 0 { Ok(ran.stdout) } else { Err(format!("Command failed: git {}\n{}", args.join(" "), ran.stderr)) }
}

/// The options that keep a diff from running a program the folder names, and from colouring its output.
pub const PLAIN_DIFF: [&str; 3] = ["--no-color", "--no-ext-diff", "--no-textconv"];

/// `^[A-Za-z0-9][\w./-]{0,99}(?:[~^]\d{0,4})*$`, and no "..": never read as an option nor a range.
pub fn is_git_ref(value: &str) -> bool {
    let mut steps = value.split(['~', '^']);
    let name = steps.next().unwrap_or_default();
    name.len() <= 100
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_./-".contains(&byte))
        && steps.all(|step| step.len() <= 4 && step.bytes().all(|byte| byte.is_ascii_digit()))
        && !value.contains("..")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// takes branches, tags, commits and HEAD~1 or HEAD^, never an option nor a range
    #[test]
    fn takes_refs_never_an_option_nor_a_range() {
        for name in ["main", "feature/x", "v1.2.0", "a1b2c3d", "HEAD", "HEAD~1", "HEAD^", "HEAD~", "main^2", "HEAD~2^"] {
            assert!(is_git_ref(name), "{name}");
        }
        for name in ["--output=x", "-p", "main..dev", "a b", "~1", "^HEAD", ""] {
            assert!(!is_git_ref(name), "{name}");
        }
    }
}
