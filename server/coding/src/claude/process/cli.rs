//! The `claude` program itself: finding it, asking its version and who is signed in, signing in and out, updating it.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use shared::types::{ClaudeAccount, LoginStep};
use tokio::process::Command;

use crate::base::environment::{DELIMITER, Environment};
use crate::base::json::{self, Value};
use crate::base::text;
use crate::i18n::st;

/// How long it has to say its version, or who is signed in.
const ASK_TIMEOUT: Duration = Duration::from_secs(15);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(300);
/// a sign-in left open in the browser stops waiting after this
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a program asked to end has before it is killed.
const KILL_AFTER_TERM: Duration = Duration::from_secs(3);

/// Runs what npm's Claude shim points to, keeping JSON arguments out of cmd.exe: the native claude.exe, or cli.js through
/// Node for older versions.
pub fn claude_command(file: &str, args: Vec<String>) -> (String, Vec<String>) {
    if !cfg!(windows) || !file.to_ascii_lowercase().ends_with(".cmd") {
        return (file.to_owned(), args);
    }
    let folder = Path::new(file).parent().unwrap_or(Path::new(""));
    let package = folder.join("node_modules").join("@anthropic-ai").join("claude-code");
    let native = package.join("bin").join("claude.exe");
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    if native.exists() {
        return (text(native), args);
    }
    let node = folder.join("node.exe");
    let node = if node.exists() { text(node) } else { "node.exe".to_owned() };
    (node, [vec![text(package.join("cli.js"))], args].concat())
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeBinary {
    pub path: String,
    pub version: String,
}

/// The version a `claude` executable says it is ("2.1.305"), None when it does not answer.
pub async fn read_version(file: &str) -> Option<String> {
    let ran = run(file, &["--version"], None, ASK_TIMEOUT).await.ok().filter(|ran| ran.success)?;
    text::trim(&ran.stdout).split_whitespace().next().map(str::to_owned)
}

/// Runs `claude update`, which checks and installs (through the package manager for those installs). The only network use is
/// Claude Code's own, asked for by the user. Gives what it printed, its last line when it failed.
pub async fn run_update(file: &str, environment: &Environment) -> Result<String, String> {
    run_claude(file, &["update"], environment, UPDATE_TIMEOUT).await
}

/// `claude auth login` opens the browser and waits for its sign-in (Claude Code's callback on localhost); the credentials it
/// stores are then the ones every new `claude` uses. `claude auth logout` removes them.
// ponytail: no field for the code the CLI asks for when the browser cannot open; the browser on this computer can
pub async fn run_auth(file: &str, environment: &Environment, action: LoginStep) -> Result<String, String> {
    let limit = if action == LoginStep::Login { LOGIN_TIMEOUT } else { LOGOUT_TIMEOUT };
    run_claude(file, &["auth", action.as_str()], environment, limit).await
}

struct Ran {
    success: bool,
    stdout: String,
    stderr: String,
}

/// `execFile`: the program's whole output once it ended; past `limit` it is asked to end, then killed. Err says why there
/// is none.
async fn run(file: &str, args: &[&str], environment: Option<&Environment>, limit: Duration) -> Result<Ran, String> {
    let (program, args) = claude_command(file, args.iter().map(|&arg| arg.to_owned()).collect());
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    if let Some(environment) = environment {
        command.env_clear().envs(environment);
    }
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let not_run = |error: std::io::Error| format!("spawn {file}: {error}");
    let mut child = command.spawn().map_err(not_run)?;
    // held open to the end: `claude auth login` would read an end of input as an answer
    let _input = child.stdin.take();
    let pid = child.id();
    let mut output = std::pin::pin!(child.wait_with_output());
    match tokio::time::timeout(limit, &mut output).await {
        Ok(output) => {
            let output = output.map_err(not_run)?;
            let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            Ok(Ran { success: output.status.success(), stdout: said(&output.stdout), stderr: said(&output.stderr) })
        }
        Err(_) => {
            terminate(pid);
            // dropped after that, it is killed
            let _ = tokio::time::timeout(KILL_AFTER_TERM, output).await;
            Err(st().process.timed_out.to_owned())
        }
    }
}

/// SIGTERM.
#[cfg(unix)]
fn terminate(pid: Option<u32>) {
    if let Some(pid) = pid.and_then(|pid| libc::pid_t::try_from(pid).ok()) {
        // SAFETY: kill takes two numbers and touches no memory
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

/// Windows has none: dropping the child ends it there.
#[cfg(windows)]
fn terminate(_pid: Option<u32>) {}

async fn run_claude(file: &str, args: &[&str], environment: &Environment, limit: Duration) -> Result<String, String> {
    let ran = run(file, args, Some(environment), limit).await?;
    if ran.success {
        return Ok(ran.stdout);
    }
    let said = format!("{}\n{}", ran.stderr, ran.stdout);
    let last = said.split('\n').map(text::trim).rfind(|line| !line.is_empty());
    Err(last.map_or_else(|| format!("Command failed: {file} {}", args.join(" ")), str::to_owned))
}

/// Who Claude Code is signed in as, None when it does not answer (signed out, it prints the same JSON with exit code 1).
pub async fn read_account(file: &str, environment: &Environment) -> Option<ClaudeAccount> {
    let ran = run(file, &["auth", "status", "--json"], Some(environment), ASK_TIMEOUT).await.ok()?;
    parse_account(&json::parse(&ran.stdout)?)
}

pub fn parse_account(status: &Value) -> Option<ClaudeAccount> {
    let status = status.as_object()?;
    let logged_in = status.get("loggedIn")?.as_bool()?;
    let mut account = ClaudeAccount { logged_in, email: None, org: None, org_id: None, plan: None, via: None, busy: None, failed: None, signed_in_until: None };
    if !logged_in {
        return Some(account);
    }
    let word = |key: &str| status.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    // how it reaches Claude: the sign-in (claude.ai, an API key…), or the cloud it goes through when not Anthropic's own
    let provider = word("apiProvider");
    let via = if provider.is_empty() || provider == "firstParty" { word("authMethod") } else { provider };
    account.email = Some(word("email"));
    account.org = Some(word("orgName"));
    account.org_id = Some(word("orgId"));
    account.plan = Some(word("subscriptionType"));
    account.via = Some(via).filter(|via| !via.is_empty());
    account.signed_in_until = Some(word("loginExpiresAt")).filter(|until| !until.is_empty());
    Some(account)
}

/// Where `claude` is looked for, first one first. Relative PATH entries are ignored.
fn candidates(env: &Environment, home: Option<&Path>) -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
    let variable = |name: &str| env.get(name).map(String::as_str).filter(|value| !value.is_empty());
    let search = env.get("PATH").or_else(|| env.get("Path")).map_or("", String::as_str);
    let mut folders: Vec<PathBuf> = search.split(DELIMITER).map(PathBuf::from).collect();
    if let Some(home) = home {
        folders.extend([home.join(".local").join("bin"), home.join(".claude").join("local")]);
    }
    if cfg!(windows) {
        let roaming = variable("APPDATA").map(PathBuf::from).or_else(|| home.map(|home| home.join("AppData").join("Roaming")));
        folders.extend(roaming.map(|roaming| roaming.join("npm")));
    } else {
        folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    let in_folders = folders.iter().filter(|folder| folder.has_root()).flat_map(|folder| names.iter().map(|name| folder.join(name)));
    let mut found: Vec<PathBuf> = Vec::new();
    for candidate in variable("CLAUDE_BIN").map(PathBuf::from).into_iter().chain(in_folders) {
        if !found.contains(&candidate) {
            found.push(candidate);
        }
    }
    found
}

/// Finds the `claude` executable without going through terminal aliases.
pub async fn find_claude(env: &Environment) -> Option<ClaudeBinary> {
    for candidate in candidates(env, std::env::home_dir().as_deref()) {
        if !candidate.has_root() || !candidate.exists() {
            continue;
        }
        let path = candidate.to_string_lossy().into_owned();
        if let Some(version) = read_version(&path).await {
            return Some(ClaudeBinary { path, version });
        }
    }
    None
}

#[cfg(test)]
pub(super) mod tests {
    use serde_json::json;

    use super::*;

    /// A program made of a shell script. A shell of its own writes it: a file this process held open for writing while
    /// another test forks cannot be run on Linux ("text file busy").
    #[cfg(unix)]
    pub(crate) fn script(folder: &Path, name: &str, body: &str) -> String {
        use std::io::Write;

        let file = folder.join(name);
        let mut writer = std::process::Command::new("/bin/sh").args(["-c", "cat > \"$0\" && chmod 755 \"$0\""]).arg(&file).stdin(Stdio::piped()).spawn().unwrap();
        writer.stdin.take().unwrap().write_all(format!("#!/bin/sh\n{body}\n").as_bytes()).unwrap();
        assert!(writer.wait().unwrap().success());
        file.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    fn environment() -> Environment {
        Environment::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned())])
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    /// passes npm Claude arguments directly to Node without shell interpretation on Windows
    #[test]
    fn passes_npm_arguments_to_node() {
        let args = words(&["--settings", &json!({ "text": "spaces & %PATH% \"quotes\"" }).to_string()]);
        let folder = tempfile::tempdir().unwrap().path().join("test prefix");
        let file = folder.join("claude.cmd").to_string_lossy().into_owned();
        let (command, passed) = claude_command(&file, args.clone());
        if !cfg!(windows) {
            assert_eq!((command, passed), (file, args));
            return;
        }
        let script = folder.join("node_modules").join("@anthropic-ai").join("claude-code").join("cli.js");
        assert_eq!(command, "node.exe");
        assert_eq!(passed, [vec![script.to_string_lossy().into_owned()], args].concat());
    }

    #[cfg(windows)]
    #[test]
    fn prefers_the_native_program_and_the_node_next_to_the_shim() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("claude.CMD").to_string_lossy().into_owned();
        let bin = folder.path().join("node_modules").join("@anthropic-ai").join("claude-code").join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(folder.path().join("node.exe"), "").unwrap();
        assert_eq!(claude_command(&file, Vec::new()).0, folder.path().join("node.exe").to_string_lossy());
        std::fs::write(bin.join("claude.exe"), "").unwrap();
        assert_eq!(claude_command(&file, words(&["-p"])), (bin.join("claude.exe").to_string_lossy().into_owned(), words(&["-p"])));
    }

    /// reads who `claude auth status --json` says is signed in, and nothing else
    #[test]
    fn reads_who_is_signed_in() {
        let mut status = json!({ "loggedIn": true, "authMethod": "claude.ai", "email": "ada@example.com", "orgId": "org-1", "orgName": "Example", "subscriptionType": "team", "configDirectory": "/x" });
        let read = |status: &Value| serde_json::to_value(parse_account(status).unwrap()).unwrap();
        assert_eq!(read(&status), json!({ "loggedIn": true, "email": "ada@example.com", "org": "Example", "orgId": "org-1", "plan": "team", "via": "claude.ai" }));
        status["apiProvider"] = json!("bedrock");
        assert_eq!(read(&status)["via"], "bedrock", "the cloud it goes through, when not Anthropic");
        status["apiProvider"] = json!("firstParty");
        assert_eq!(read(&status)["via"], "claude.ai");
        assert_eq!(read(&json!({ "loggedIn": true })), json!({ "loggedIn": true, "email": "", "org": "", "orgId": "", "plan": "" }));
        status["loginExpiresAt"] = json!("2027-01-13T23:24:08.695Z");
        assert_eq!(read(&status)["signedInUntil"], "2027-01-13T23:24:08.695Z", "another one is a new sign-in");
    }

    /// says signed out, and null for an answer it does not know
    #[test]
    fn says_signed_out() {
        assert_eq!(serde_json::to_value(parse_account(&json!({ "loggedIn": false, "authMethod": "none" })).unwrap()).unwrap(), json!({ "loggedIn": false }));
        assert_eq!(parse_account(&json!({ "authMethod": "none" })), None);
        assert_eq!(parse_account(&json!("Not logged in")), None);
    }

    #[test]
    fn looks_in_the_variable_then_the_path_then_the_known_folders() {
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        let at = |parts: &[&str]| parts.iter().fold(PathBuf::from(root), |path, part| path.join(part));
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        let search = [text(at(&["tools"])), "relative".to_owned(), String::new(), text(at(&["tools"]))].join(&DELIMITER.to_string());
        let env = Environment::from([("PATH".to_owned(), search), ("CLAUDE_BIN".to_owned(), text(at(&["chosen", "claude"]))), ("APPDATA".to_owned(), text(at(&["roaming"])))]);
        let home = at(&["home"]);
        let found = candidates(&env, Some(&home));
        let mut expected = vec![at(&["chosen", "claude"])];
        let mut folders = vec![at(&["tools"]), home.join(".local").join("bin"), home.join(".claude").join("local")];
        if cfg!(windows) {
            folders.push(at(&["roaming", "npm"]));
        } else {
            folders.extend([at(&["opt", "homebrew", "bin"]), at(&["usr", "local", "bin"])]);
        }
        let names: &[&str] = if cfg!(windows) { &["claude.exe", "claude.cmd"] } else { &["claude"] };
        expected.extend(folders.iter().flat_map(|folder| names.iter().map(|name| folder.join(name))));
        assert_eq!(found, expected);
        // Windows may name it Path, and a relative CLAUDE_BIN is left where it is for find_claude to refuse
        let env = Environment::from([("Path".to_owned(), text(at(&["tools"])))]);
        assert_eq!(candidates(&env, None).first(), Some(&at(&["tools"]).join(names[0])));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn finds_the_first_one_that_answers() {
        let folder = tempfile::tempdir().unwrap();
        let broken = script(folder.path(), "broken", "exit 1");
        let sound = script(folder.path(), "claude", "echo '2.1.305 (Claude Code)'");
        let env = |chosen: &str| Environment::from([("CLAUDE_BIN".to_owned(), chosen.to_owned()), ("PATH".to_owned(), folder.path().to_string_lossy().into_owned())]);
        let found = Some(ClaudeBinary { path: sound.clone(), version: "2.1.305".to_owned() });
        assert_eq!(find_claude(&env(&broken)).await, found);
        assert_eq!(find_claude(&env("relative/claude")).await, found);
        assert_eq!(find_claude(&env(&sound)).await, found);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reads_the_version_it_says() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read_version(&script(folder.path(), "a", "echo '  2.1.305 (Claude Code)  '")).await.as_deref(), Some("2.1.305"));
        assert_eq!(read_version(&script(folder.path(), "b", "echo 2.1.305; exit 1")).await, None);
        assert_eq!(read_version(&script(folder.path(), "c", "true")).await, None);
        assert_eq!(read_version(&folder.path().join("missing").to_string_lossy()).await, None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn gives_what_the_update_printed_or_its_last_line() {
        let folder = tempfile::tempdir().unwrap();
        let environment = environment();
        let said = script(folder.path(), "a", "echo \"$1 $OFFICE\"");
        let mut with = environment.clone();
        with.insert("OFFICE".to_owned(), "here".to_owned());
        assert_eq!(run_update(&said, &with).await, Ok("update here\n".to_owned()));
        let failed = script(folder.path(), "b", "echo 'Checking'; echo 'No permission ' >&2; echo '' >&2; exit 1");
        assert_eq!(run_update(&failed, &environment).await, Err("Checking".to_owned()), "stdout comes after stderr");
        let silent = script(folder.path(), "c", "exit 1");
        assert_eq!(run_update(&silent, &environment).await, Err(format!("Command failed: {silent} update")));
        assert!(run_update("/nowhere/claude", &environment).await.unwrap_err().contains("/nowhere/claude"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn signs_in_and_out() {
        let folder = tempfile::tempdir().unwrap();
        let said = script(folder.path(), "a", "echo \"$@\"");
        assert_eq!(run_auth(&said, &environment(), LoginStep::Login).await, Ok("auth login\n".to_owned()));
        assert_eq!(run_auth(&said, &environment(), LoginStep::Logout).await, Ok("auth logout\n".to_owned()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stops_a_program_that_takes_too_long() {
        let folder = tempfile::tempdir().unwrap();
        let pid = folder.path().join("pid");
        // as a sign-in waiting for the browser: its stdin stays open, so reading it waits
        let waiting = script(folder.path(), "a", &format!("echo $$ > '{}'; read line; echo ended", pid.display()));
        assert_eq!(run_claude(&waiting, &["auth", "login"], &environment(), Duration::from_millis(500)).await, Err(st().process.timed_out.to_owned()));
        let pid: i32 = std::fs::read_to_string(pid).unwrap().trim().parse().unwrap();
        // SAFETY: signal 0 only asks whether there is such a process
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1, "it is gone");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn reads_the_account_whatever_the_exit_code() {
        let folder = tempfile::tempdir().unwrap();
        let signed_out = script(folder.path(), "a", "[ \"$*\" = 'auth status --json' ] && echo '{\"loggedIn\":false}'; exit 1");
        assert_eq!(read_account(&signed_out, &environment()).await.map(|account| account.logged_in), Some(false));
        assert_eq!(read_account(&script(folder.path(), "b", "echo nonsense"), &environment()).await, None);
        assert_eq!(read_account("/nowhere/claude", &environment()).await, None);
    }
}
