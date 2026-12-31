use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use shared::types::Secret;
use tempfile::TempPath;
use tokio::io::AsyncWriteExt;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use super::hiding::Mask;
use super::{SecretStore, SecretsDeps, no_key};
use crate::base::environment::Environment;
use crate::base::process_tree::{self, Signal, Tree};

const GRACE: Duration = Duration::from_secs(5);
const CHUNK: usize = 64 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Handing {
    Variables,
    File,
}

#[derive(Serialize, Deserialize)]
pub struct Order {
    pub handing: Handing,
    pub names: Vec<String>,
    pub command: Vec<String>,
    pub bash: String,
    pub cwd: String,
    pub env: Environment,
    pub input: bool,
}

pub enum Told {
    Input(Vec<u8>),
    InputEnd,
    Stop,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Word {
    More,
    Refused(String),
    Ended(i32),
}

#[derive(Debug, PartialEq)]
pub enum Said {
    Output(Vec<u8>),
    Word(Word),
}

struct Running {
    child: Child,
    tree: Tree,
    output: mpsc::Receiver<Vec<u8>>,
    mask: Mask,
    ended: bool,
    _file: Option<TempPath>,
}

impl Drop for Running {
    fn drop(&mut self) {
        if !self.ended {
            self.tree.signal(Signal::Term);
        }
    }
}

fn is_unseen(c: char) -> bool {
    c != '\n' && (c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'))
}

fn quoted(word: &str) -> String {
    if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "_./:@%+=,-".contains(c)) {
        return word.to_owned();
    }
    let shown: String = word.chars().map(|c| if is_unseen(c) { c.escape_unicode().to_string() } else { c.to_string() }).collect();
    format!("'{}'", shown.replace('\'', r"'\''"))
}

fn shown(order: &Order) -> String {
    let words = order.names.iter().map(String::as_str).chain(["--"]).chain(order.command.iter().map(String::as_str));
    let action = if matches!(order.handing, Handing::File) { "file" } else { "run" };
    format!("os-secret {action} {}", words.map(quoted).collect::<Vec<_>>().join(" "))
}

pub async fn allowed(store: &SecretStore, deps: &dyn SecretsDeps, session_id: &str, mut order: Order) -> Result<Order, String> {
    if !deps.sandboxed(session_id) {
        return Ok(order);
    }
    if let Some(name) = order.names.iter().find(|name| store.get(session_id, name, false).is_none()) {
        return Err(no_key(name));
    }
    if deps.unattended(session_id) {
        return Err("Nothing was run: this command would leave your sandbox, so the user must allow it, and nobody can answer in this automatic run.".to_owned());
    }
    if !deps.allow_command(session_id, shown(&order), &order.cwd, &order.names).await? {
        return Err("Nothing was run: the user did not allow this command.".to_owned());
    }
    order.env = deps.clean_environment(session_id);
    order.bash = order.env.get("CLAUDE_CODE_GIT_BASH_PATH").filter(|path| !path.is_empty()).cloned().unwrap_or_else(|| "bash".to_owned());
    Ok(order)
}

fn key_file(env: &Environment, value: &str) -> io::Result<TempPath> {
    let folder = ["TMPDIR", "TEMP", "TMP"].iter().find_map(|name| env.get(*name)).filter(|folder| !folder.is_empty());
    let folder = folder.map_or_else(std::env::temp_dir, PathBuf::from);
    let mut file = tempfile::Builder::new().prefix("os-secret.").tempfile_in(folder)?;
    file.write_all(value.as_bytes())?;
    if value.contains('\n') {
        file.write_all(b"\n")?;
    }
    Ok(file.into_temp_path())
}

#[cfg(any(windows, test))]
fn quoted_for_git_bash(argument: &str) -> Option<String> {
    let misread = argument.starts_with(['~', '@']) || argument.contains(['"', '\'', '\n', '\r', '*', '?', '[', ']', '(', ')', '{', '}']);
    if !misread || argument.contains([' ', '\t']) {
        return None;
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for c in argument.chars() {
        if c == '"' {
            quoted.extend(std::iter::repeat_n('\\', backslashes + 1));
        }
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
        quoted.push(c);
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes));
    quoted.push('"');
    Some(quoted)
}

fn read_output(mut from: io::PipeReader) -> mpsc::Receiver<Vec<u8>> {
    let (send, output) = mpsc::channel(16);
    std::thread::spawn(move || {
        let mut chunk = vec![0; CHUNK];
        loop {
            match from.read(&mut chunk) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => break,
                Ok(read) if send.blocking_send(chunk[..read].to_vec()).is_err() => break,
                Ok(_) => {}
            }
        }
    });
    output
}

fn start(store: &SecretStore, session_id: &str, order: Order) -> Result<Running, String> {
    let Order { handing, names, command: asked, bash, cwd, mut env, input } = order;
    if names.is_empty() || asked.is_empty() || (matches!(handing, Handing::File) && names.len() != 1) {
        return Err("Give the name of a key, then -- and a command.".to_owned());
    }
    let mut keys: Vec<(String, Secret)> = Vec::new();
    for name in names {
        let value = store.get(session_id, &name, true).ok_or_else(|| no_key(&name))?;
        keys.push((name, Secret::from(value.expose().trim_end_matches('\n').to_owned())));
    }
    let failed = |error: io::Error| format!("Cannot start the command: {error}");
    let mut file = None;
    for (name, value) in &keys {
        if matches!(handing, Handing::File) {
            let written = key_file(&env, value.expose()).map_err(failed)?;
            let path = written.to_string_lossy();
            env.insert(format!("{name}_FILE"), if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() });
            file = Some(written);
        } else {
            env.insert(name.clone(), value.expose().to_owned());
        }
    }
    let (from, to) = io::pipe().map_err(failed)?;
    let mut command = Command::new(bash);
    for argument in ["-c", "\"$@\"", "os-secret"].into_iter().map(str::to_owned).chain(asked) {
        #[cfg(windows)]
        if let Some(quoted) = quoted_for_git_bash(&argument) {
            command.raw_arg(quoted);
            continue;
        }
        command.arg(argument);
    }
    command.current_dir(cwd).env_clear().envs(env);
    command.stdin(if input { Stdio::piped() } else { Stdio::null() }).stdout(to.try_clone().map_err(failed)?).stderr(to);
    let (child, tree) = process_tree::spawn_bound(command).map_err(failed)?;
    let mask = Mask::of(keys.iter().map(|(_, value)| value.expose()));
    Ok(Running { child, tree, output: read_output(from), mask, ended: false, _file: file })
}

fn code_of(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + signal;
    }
    status.code().unwrap_or(1)
}

async fn write_some(stdin: Option<&mut ChildStdin>, bytes: &[u8]) -> io::Result<usize> {
    match stdin {
        Some(stdin) => stdin.write(bytes).await,
        None => Err(io::ErrorKind::BrokenPipe.into()),
    }
}

pub async fn run_with_keys(store: &SecretStore, session_id: &str, order: Order, mut told: mpsc::UnboundedReceiver<Told>, said: mpsc::Sender<Said>) {
    let mut running = match start(store, session_id, order) {
        Ok(running) => running,
        Err(why) => {
            let _ = said.send(Said::Word(Word::Refused(why))).await;
            return;
        }
    };
    let mut stdin = running.child.stdin.take();
    if stdin.is_some() {
        let _ = said.send(Said::Word(Word::More)).await;
    }
    let (mut code, mut open, mut listening, mut killed) = (None, true, true, false);
    let mut pending: Vec<u8> = Vec::new();
    let mut kill_at: Option<Instant> = None;
    while code.is_none() || (open && !killed) {
        let mut stop = false;
        tokio::select! {
            word = told.recv(), if listening => match word {
                Some(Told::Input(bytes)) if stdin.is_some() => pending = bytes,
                Some(Told::Input(_)) => {}
                Some(Told::InputEnd) => stdin = None,
                Some(Told::Stop) => stop = true,
                None => (listening, stop) = (false, true),
            },
            written = write_some(stdin.as_mut(), &pending), if !pending.is_empty() => match written {
                Ok(written) => {
                    pending.drain(..written);
                    if pending.is_empty() {
                        let _ = said.send(Said::Word(Word::More)).await;
                    }
                }
                Err(_) => {
                    stdin = None;
                    pending.clear();
                }
            },
            chunk = running.output.recv(), if open => {
                open = chunk.is_some();
                let masked = match chunk {
                    Some(chunk) => running.mask.through(&chunk),
                    None => running.mask.rest(),
                };
                if !masked.is_empty() {
                    let _ = said.send(Said::Output(masked)).await;
                }
            }
            status = running.child.wait(), if code.is_none() => code = Some(status.map_or(1, code_of)),
            () = sleep_until(kill_at.unwrap_or_else(Instant::now)), if kill_at.is_some() => {
                running.tree.signal(Signal::Kill);
                (kill_at, killed) = (None, true);
            }
        }
        if stop && !killed && kill_at.is_none() {
            running.tree.signal(Signal::Term);
            kill_at = Some(Instant::now() + GRACE);
        }
    }
    running.ended = true;
    drop(running);
    let _ = said.send(Said::Word(Word::Ended(code.unwrap_or(1)))).await;
}

#[cfg(all(test, unix))]
mod tests;

#[cfg(all(test, windows))]
mod windows_tests;
