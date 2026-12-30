//! An agent's program: the version it says, and its own update command (Settings > About). Only the programs Snowkite knows
//! are asked anything: a command of the user's own is never run for it.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Duration;

use fancy_regex::Regex;
use shared::accounts::agents::{agent_catalog, parse_custom_command};
use shared::accounts::providers::is_built_in;
use shared::types::{AddedAgent, AgentProgram};
use tokio::process::Command;

use crate::agents::session::added::{find_program, on_node, unshimmed};
use crate::agents::specs::agents::{AgentLaunch, spec_of};
use crate::agents::tasks::run::{find_cli, find_node};
use crate::base::environment::Environment;

const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
const USAGE_TIMEOUT: Duration = Duration::from_secs(30);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(300);

const UPDATE_COMMANDS: [(&str, &[&str]); 9] = [
    ("codex", &["update"]),
    ("agy", &["update"]),
    ("kimi", &["upgrade", "-y"]),
    ("opencode", &["upgrade"]),
    ("cursor-agent", &["update"]),
    ("copilot", &["update"]),
    ("grok", &["update"]),
    ("goose", &["update"]),
    ("cline", &["update"]),
];

fn update_command(file: &Path) -> Option<&'static [&'static str]> {
    let name = file.file_name()?.to_string_lossy().into_owned();
    let lower = name.to_ascii_lowercase();
    let name = if lower.ends_with(".exe") || lower.ends_with(".cmd") { &name[..name.len() - 4] } else { &name };
    UPDATE_COMMANDS.iter().find(|(known, _)| *known == name).map(|(_, args)| *args)
}

/// Where an agent's program is; None for a command of the user's own: nothing says what `--version` would do there.
pub async fn agent_file(cli: &str, added: &[AddedAgent], env: &Environment) -> Option<PathBuf> {
    if is_built_in(cli) {
        return find_cli(spec_of(cli).binary, env, true).await;
    }
    let agent = added.iter().find(|each| each.id == cli)?;
    let known = agent_catalog().iter().find(|known| format!("acp-{}", known.id) == agent.id)?;
    agent.command.as_ref().filter(|command| command.expose() == known.command)?;
    find_program(&parse_custom_command(&known.command).command?.program, env)
}

/// What the program prints; Err says why it did not end well.
async fn run(file: &Path, args: &[&str], env: &Environment, limit: Duration) -> Result<String, String> {
    let home = std::env::home_dir().unwrap_or_default();
    let node = find_node(env, &home, &[]).await.map(|node| node.to_string_lossy().into_owned());
    let launch = AgentLaunch { file: file.to_string_lossy().into_owned(), args: args.iter().map(|&arg| arg.to_owned()).collect(), env: env.clone(), masked: Vec::new() };
    let launch = on_node(unshimmed(launch, cfg!(windows)), node.as_deref());
    let mut command = Command::new(&launch.file);
    // no input: an update that asks something gets no answer and ends
    command.args(&launch.args).env_clear().envs(&launch.env).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let output = tokio::time::timeout(limit, command.output()).await.map_err(|_| crate::i18n::st().process.timed_out.to_owned())?;
    let output = output.map_err(|error| format!("spawn {}: {error}", launch.file))?;
    let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
    let (stdout, stderr) = (said(&output.stdout), said(&output.stderr));
    let printed = if stdout.is_empty() { stderr } else { stdout };
    if output.status.success() { Ok(printed) } else { Err(printed.lines().last().unwrap_or_default().to_owned()) }
}

pub fn read_version(text: &str) -> Option<String> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+\.[0-9]+(?:\.[0-9]+)?(?:-[A-Za-z0-9_.]+)?").expect("a fixed pattern"));
    VERSION.find(text).ok().flatten().map(|found| found.as_str().to_owned())
}

pub async fn agent_program(file: &Path, env: &Environment) -> AgentProgram {
    let version = read_version(&run(file, &["--version"], env, VERSION_TIMEOUT).await.unwrap_or_default());
    AgentProgram { version, updates: update_command(file).is_some() }
}

/// What `agy usage` prints of the plan, since the version that has the command: an older one would take it for a question.
pub async fn antigravity_usage(file: &Path, env: &Environment) -> Option<String> {
    let version = read_version(&run(file, &["--version"], env, VERSION_TIMEOUT).await.ok()?)?;
    let numbers: Vec<u32> = version.split(['.', '-']).take(3).map_while(|part| part.parse().ok()).collect();
    if numbers.as_slice() < [1, 5, 22].as_slice() {
        return None;
    }
    run(file, &["usage", "--json"], env, USAGE_TIMEOUT).await.ok()
}

pub async fn update_agent(file: &Path, env: &Environment) -> Result<(), String> {
    match update_command(file) {
        Some(args) => run(file, args, env, UPDATE_TIMEOUT).await.map(drop),
        None => Ok(()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use shared::types::Secret;

    use super::*;

    fn env() -> Environment {
        Environment::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned())])
    }

    /// A stand-in that says its version, and writes down what else it was asked and what it could read.
    fn place(name: &str) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(name);
        let ran = folder.path().join("ran");
        let script = format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo \"{name}-cli 1.2.3\"; else echo \"$@\" > \"{ran}\"; cat >> \"{ran}\"; fi\n", ran = ran.display());
        fs::write(&file, script).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        (folder, file)
    }

    #[test]
    fn reads_the_version_whatever_is_written_around_it() {
        assert_eq!(read_version("codex-cli 0.144.6").as_deref(), Some("0.144.6"));
        assert_eq!(read_version("v2.0.0-beta.1 (build)").as_deref(), Some("2.0.0-beta.1"));
        assert_eq!(read_version("unknown"), None);
    }

    #[tokio::test]
    async fn runs_the_update_command_of_an_agent_it_knows_without_waiting_for_an_answer() {
        let (folder, file) = place("kimi");
        assert_eq!(agent_program(&file, &env()).await, AgentProgram { version: Some("1.2.3".into()), updates: true });
        update_agent(&file, &env()).await.unwrap();
        assert_eq!(fs::read_to_string(folder.path().join("ran")).unwrap().trim(), "upgrade -y");
    }

    #[tokio::test]
    async fn asks_antigravity_for_its_usage_only_when_it_has_the_command() {
        let folder = tempfile::tempdir().unwrap();
        for (version, said) in [("1.5.21", None), ("1.5.22", Some("usage --json")), ("1.10.0", Some("usage --json")), ("2.0", Some("usage --json"))] {
            let file = folder.path().join(format!("agy-{version}"));
            fs::write(&file, format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo {version}; else echo \"$@\"; fi\n")).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(antigravity_usage(&file, &env()).await.as_deref(), said, "{version}");
        }
    }

    #[tokio::test]
    async fn never_updates_a_program_it_does_not_know_nor_looks_at_a_command_of_the_users_own() {
        let (folder, file) = place("mine");
        assert_eq!(agent_program(&file, &env()).await, AgentProgram { version: Some("1.2.3".into()), updates: false });
        update_agent(&file, &env()).await.unwrap();
        assert!(!folder.path().join("ran").exists());
        let own = AddedAgent { id: "acp-own-1".into(), name: "Mine".into(), command: Some(Secret::from(file.to_string_lossy().into_owned())), on: true, model: String::new() };
        assert_eq!(agent_file("acp-own-1", &[own], &env()).await, None);
    }
}
