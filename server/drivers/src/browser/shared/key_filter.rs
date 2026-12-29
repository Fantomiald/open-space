//! The filter Snowkite puts around each Playwright server it gives a session, `snowkite-server playwright-filter COMMAND
//! ARGS`: the server's answers, and the text files it writes, with the session's keys replaced by <secret>NAME</secret>. A
//! key typed into a page (`os-secret type`) is in its snapshots (Playwright writes out every field's value, passwords
//! included), and Playwright's own --secrets reads its keys once, at its start, before the session asks for any.

use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncWrite, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::task::spawn_local;
use url::Url;

use crate::base::environment::{self, Environment};
use crate::base::json::{self, Value};
use crate::base::lines::Lines;

const ASK_TIMEOUT: Duration = Duration::from_secs(10);
/// A file written during a scan is looked at again by the next one.
const SCAN_SLACK: Duration = Duration::from_secs(2);
const TEXT_FILES: [&str; 6] = ["yaml", "yml", "md", "txt", "log", "json"];
const BATCH: usize = 4_000_000;

struct Filter<'a> {
    endpoint: Option<&'a str>,
    holds: bool,
}

struct Unreachable;

fn withheld(message: &Value) -> Option<String> {
    let id = message.get("id").filter(|_| message.get("method").is_none())?;
    let why = "Snowkite did not answer, so the session's keys could not be hidden: what the browser said is withheld. Try again.";
    Some(json::stringify(&serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32000, "message": why } })))
}

fn texts_of<'a>(node: &'a mut Value, found: &mut Vec<&'a mut String>) {
    match node {
        Value::String(text) => found.push(text),
        Value::Array(items) => items.iter_mut().for_each(|item| texts_of(item, found)),
        Value::Object(fields) => {
            // an image's base64 is left whole: a match in it is chance, and replacing it breaks the picture
            let image = fields.get("type").and_then(Value::as_str) == Some("image");
            fields.iter_mut().filter(|(name, _)| !(image && *name == "data")).for_each(|(_, field)| texts_of(field, found));
        }
        _ => {}
    }
}

fn changed_since(path: &Path, since: SystemTime) -> bool {
    std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).and_then(|file| file.modified().ok()).is_some_and(|at| at >= since)
}

// ponytail: one walk of the folder per answer, a watcher if it ever holds thousands of files
fn text_files(folder: &Path, since: SystemTime, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // a link to a folder is not walked
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            text_files(&path, since, found);
        } else if path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| TEXT_FILES.iter().any(|text| extension.eq_ignore_ascii_case(text)))
            && changed_since(&path, since)
        {
            found.push(path);
        }
    }
}

impl Filter<'_> {
    async fn hide(&mut self, texts: &[&str]) -> Result<Vec<String>, Unreachable> {
        let same = || Ok(texts.iter().map(|text| (*text).to_owned()).collect());
        let Some(endpoint) = self.endpoint else { return same() };
        let answer = tokio::time::timeout(ASK_TIMEOUT, post(&format!("{endpoint}/hide"), json::stringify(&texts))).await.ok().flatten();
        match answer.and_then(|answer| serde_json::from_str::<Option<Vec<String>>>(&answer).ok()) {
            Some(Some(hidden)) if hidden.len() == texts.len() => {
                self.holds = true;
                Ok(hidden)
            }
            Some(None) => same(),
            _ if self.holds => Err(Unreachable),
            _ => same(),
        }
    }

    async fn hide_in_files(&mut self, files: Vec<(PathBuf, String)>) -> Result<(), Unreachable> {
        let mut files = files.into_iter().peekable();
        while files.peek().is_some() {
            let mut size = 0;
            let mut batch = Vec::new();
            while let Some(file) = files.next_if(|(_, text)| size == 0 || size + text.len() <= BATCH) {
                size += file.1.len().max(1);
                batch.push(file);
            }
            let texts: Vec<&str> = batch.iter().map(|(_, text)| text.as_str()).collect();
            for ((path, text), hidden) in batch.iter().zip(self.hide(&texts).await?) {
                if hidden != *text {
                    let _ = std::fs::write(path, hidden);
                }
            }
        }
        Ok(())
    }

    /// A message of the server (a line of JSON): the keys replaced in its strings, so that it stays valid JSON, and in the
    /// files of `cwd` it links to that were written since `since`.
    async fn hide_in_message(&mut self, line: String, cwd: &Path, since: SystemTime) -> Option<String> {
        let Some(mut message) = json::parse(&line) else {
            return self.hide(&[&line]).await.ok()?.pop();
        };
        let mut linked = Vec::new();
        links(&message, &mut linked);
        // text only: a picture rewritten would be broken
        let linked = linked.into_iter().map(|file| cwd.join(file)).filter(|file| changed_since(file, since));
        let files = linked.filter_map(|file| std::fs::read(&file).ok().and_then(|bytes| String::from_utf8(bytes).ok()).map(|text| (file, text))).collect();
        if self.hide_in_files(files).await.is_err() {
            return withheld(&message);
        }
        let hidden = {
            let mut texts = Vec::new();
            texts_of(&mut message, &mut texts);
            let shown: Vec<&str> = texts.iter().map(|text| text.as_str()).collect();
            let hidden = self.hide(&shown).await;
            hidden.map(|hidden| texts.into_iter().zip(hidden).for_each(|(text, hidden)| *text = hidden))
        };
        match hidden {
            Ok(()) => Some(json::stringify(&message)),
            Err(Unreachable) => withheld(&message),
        }
    }
}

/// The files a message links to, inside the project: what Playwright wrote where a call's `filename` said is beside the
/// project, not in its output folder, and named so (`- [Snapshot](./name)`).
fn links(node: &Value, found: &mut Vec<PathBuf>) {
    match node {
        Value::String(text) => found.extend(text.lines().filter(|line| line.starts_with("- [")).filter_map(|line| {
            let path = Path::new(line.split_once("](")?.1.strip_suffix(')')?);
            path.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir)).then(|| path.to_path_buf())
        })),
        Value::Array(items) => items.iter().for_each(|item| links(item, found)),
        Value::Object(fields) => fields.values().for_each(|field| links(field, found)),
        _ => {}
    }
}

async fn post(address: &str, body: String) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let host = format!("{}:{}", url.host_str()?, url.port_or_known_default()?);
    let stream = TcpStream::connect(&host).await.ok()?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.ok()?;
    spawn_local(connection);
    let request = hyper::Request::post(url.path()).header(hyper::header::HOST, host).body(Full::new(Bytes::from(body))).ok()?;
    let answer = sender.send_request(request).await.ok()?;
    if answer.status() != hyper::StatusCode::OK {
        return None;
    }
    let body = answer.into_body().collect().await.ok()?.to_bytes();
    Some(String::from_utf8_lossy(&body).into_owned())
}

/// Where Playwright writes its files, and its arguments: told where when not chosen, so that both agree.
fn output_folder(given: &[String], env: &Environment, cwd: &Path) -> (PathBuf, Vec<String>) {
    let at = given.iter().position(|arg| arg == "--output-dir" || arg.starts_with("--output-dir="));
    let chosen = match at {
        None => env.get("PLAYWRIGHT_MCP_OUTPUT_DIR"),
        Some(at) => match given[at].split_once('=') {
            Some(_) => None,
            None => given.get(at + 1),
        },
    };
    let chosen = at.and_then(|at| given[at].strip_prefix("--output-dir=")).or(chosen.map(String::as_str)).filter(|chosen| !chosen.is_empty());
    let folder = cwd.join(chosen.unwrap_or(".playwright-mcp"));
    let mut args = given.to_vec();
    if chosen.is_none() {
        args.extend(["--output-dir".to_owned(), folder.display().to_string()]);
    }
    (folder, args)
}

#[cfg(unix)]
fn hand_on(child: &mut Child, signal: i32) {
    if let Some(pid) = child.id().and_then(|pid| libc::pid_t::try_from(pid).ok()) {
        // SAFETY: kill takes two numbers and touches no memory
        unsafe { libc::kill(pid, signal) };
    }
}

/// Windows has no signals to hand on: asked to stop, the server is ended.
#[cfg(windows)]
fn hand_on(child: &mut Child, _signal: i32) {
    let _ = child.start_kill();
}

/// The signals that ask this program to stop, as they come.
#[cfg(unix)]
pub fn asked_to_stop() -> mpsc::UnboundedReceiver<i32> {
    use tokio::signal::unix::{SignalKind, signal};
    let (send, signals) = mpsc::unbounded_channel();
    for number in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        let send = send.clone();
        if let Ok(mut coming) = signal(SignalKind::from_raw(number)) {
            spawn_local(async move { while coming.recv().await.is_some() && send.send(number).is_ok() {} });
        }
    }
    signals
}

#[cfg(windows)]
pub fn asked_to_stop() -> mpsc::UnboundedReceiver<i32> {
    let (send, signals) = mpsc::unbounded_channel();
    spawn_local(async move { while tokio::signal::ctrl_c().await.is_ok() && send.send(2).is_ok() {} });
    signals
}

/// `snowkite-server playwright-filter COMMAND ARGS`, `args` being what follows the name: the exit code. In a `LocalSet`.
pub async fn playwright_filter(args: &[String]) -> i32 {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    run(args, &environment::current(), &cwd, Stdio::inherit(), &mut tokio::io::stdout(), asked_to_stop()).await
}

pub(super) async fn run(args: &[String], env: &Environment, cwd: &Path, input: Stdio, output: &mut (impl AsyncWrite + Unpin), mut signals: mpsc::UnboundedReceiver<i32>) -> i32 {
    let Some((command, given)) = args.split_first() else {
        eprintln!("usage: snowkite-server playwright-filter COMMAND [ARGS...]");
        return 2;
    };
    let endpoint = env.get("OPEN_SPACE_SECRETS").filter(|endpoint| !endpoint.is_empty());
    let (folder, args) = output_folder(given, env, cwd);
    let spawned = Command::new(command).args(args).current_dir(cwd).stdin(input).stdout(Stdio::piped()).kill_on_drop(true).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            eprintln!("playwright-filter: cannot start {command} (npx comes with Node.js): {error}");
            return 1;
        }
    };
    let mut lines = Lines::new(BufReader::new(child.stdout.take().expect("its output is piped")));
    let mut filter = Filter { endpoint: endpoint.map(String::as_str), holds: false };
    // the first scan takes every file of the output folder; a file linked to is one written since this server started
    let mut scanned = SystemTime::UNIX_EPOCH;
    let started = SystemTime::now() - SCAN_SLACK;
    loop {
        // in order, each once the keys are known
        let line = tokio::select! {
            line = lines.next() => line,
            Some(signal) = signals.recv() => {
                hand_on(&mut child, signal);
                continue;
            }
        };
        let Ok(Some(mut line)) = line else {
            break;
        };
        let _ = filter.hide(&[]).await;
        if filter.holds {
            // the files the server wrote, before its answer tells where they are
            let now = SystemTime::now() - SCAN_SLACK;
            let mut files = Vec::new();
            text_files(&folder, scanned, &mut files);
            let read = files.into_iter().filter_map(|file| std::fs::read(&file).ok().map(|bytes| (file, String::from_utf8_lossy(&bytes).into_owned()))).collect();
            let since = scanned.max(started);
            if filter.hide_in_files(read).await.is_ok() {
                scanned = now;
            }
            let Some(hidden) = filter.hide_in_message(line, cwd, since).await else { continue };
            line = hidden;
        }
        line.push('\n');
        // Claude gone: the server is still read, so that it is never left stuck on a full pipe
        if output.write_all(line.as_bytes()).await.is_ok() {
            let _ = output.flush().await;
        }
    }
    loop {
        tokio::select! {
            status = child.wait() => return status.ok().and_then(|status| status.code()).unwrap_or(1),
            Some(signal) = signals.recv() => hand_on(&mut child, signal),
        }
    }
}
