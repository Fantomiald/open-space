//! One short question to Haiku, answered by a `claude -p` of its own, outside any folder so that no settings, hooks,
//! plugins or MCP servers are loaded.

use std::future::ready;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::base::environment::Environment;
use crate::base::json::{self, Value};
use crate::base::process_tree::{self, Signal};
use crate::claude::process::{ClaudeBinary, claude_command};

const TIME_LIMIT: Duration = Duration::from_secs(30);

/// What answers a short question, its instructions first, or None when it failed.
pub type Writer = Rc<dyn Fn(&str, &str) -> LocalBoxFuture<'static, Option<String>>>;

/// Haiku, for who works on Claude.
pub fn claude_writer(binary: ClaudeBinary, environment: Environment) -> Writer {
    Rc::new(move |system, message| {
        let answer = ask_haiku(&binary, &environment, haiku_args(system, message, "haiku"));
        Box::pin(async move { read_haiku_answer(&answer.await?) })
    })
}

/// `model`: "haiku" but for what the user asked another one to write (Preferences.gitModel).
pub fn haiku_args(system_prompt: &str, message: &str, model: &str) -> Vec<String> {
    [
        "-p",
        "--no-session-persistence",
        "--model",
        model,
        "--output-format",
        "json",
        "--setting-sources",
        "project",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--system-prompt",
        system_prompt,
        "--",
        message,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The answer in the output of `claude -p --output-format json`, None for an error or anything else.
pub fn read_haiku_answer(output: &str) -> Option<String> {
    let result = json::parse(output)?;
    let result = result.as_object()?;
    if !matches!(result.get("is_error"), None | Some(Value::Null | Value::Bool(false))) {
        return None;
    }
    Some(result.get("result").and_then(Value::as_str).unwrap_or_default().to_owned())
}

/// What `claude` printed, None when it could not start or took too long. It starts at once, and its time is counted
/// whether the answer is awaited or not.
pub fn ask_haiku(binary: &ClaudeBinary, environment: &Environment, args: Vec<String>) -> LocalBoxFuture<'static, Option<String>> {
    ask_within(binary, environment, args, TIME_LIMIT)
}

/// `ask_haiku` with its own time limit: a larger model takes longer to answer.
pub fn ask_within(binary: &ClaudeBinary, environment: &Environment, args: Vec<String>, limit: Duration) -> LocalBoxFuture<'static, Option<String>> {
    let (program, args) = claude_command(&binary.path, args);
    let mut command = Command::new(program);
    command.args(args).current_dir(std::env::temp_dir()).env_clear().envs(environment).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok((mut child, tree)) = process_tree::spawn_bound(command) else { return Box::pin(ready(None)) };
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let call = spawn_local(async move {
        let mut output = Vec::new();
        if timeout(limit, async { tokio::join!(stdout.read_to_end(&mut output), child.wait()) }).await.is_err() {
            tree.signal(Signal::Term);
            return None;
        }
        Some(String::from_utf8_lossy(&output).into_owned())
    });
    Box::pin(async move { call.await.ok().flatten() })
}
