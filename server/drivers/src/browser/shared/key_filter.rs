//! The filter Snowkite puts around each Playwright server it gives a session, `snowkite-server playwright-filter COMMAND
//! ARGS`: the server's answers, and the text files it writes, with the session's keys replaced by <secret>NAME</secret>. A
//! key typed into a page (`os-secret type`) is in its snapshots (Playwright writes out every field's value, passwords
//! included), and Playwright's own --secrets reads its keys once, at its start, before the session asks for any.

use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use http_body_util::{BodyExt as _, Empty};
use hyper_util::rt::TokioIo;
use shared::types::Secret;
use tokio::io::{AsyncWrite, AsyncWriteExt as _, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::task::spawn_local;
use url::Url;

use crate::base::environment::{self, Environment};
use crate::base::json::{self, Value};
use crate::base::lines::Lines;

const ASK_TIMEOUT: Duration = Duration::from_secs(2);
/// A file written during a scan is looked at again by the next one.
const SCAN_SLACK: Duration = Duration::from_secs(2);
const TEXT_FILES: [&str; 6] = ["yaml", "yml", "md", "txt", "log", "json"];
/// As the mask of os-secret run: a shorter value is found by chance everywhere (a screenshot's base64, any word).
const MIN_HIDDEN: usize = 4;

/// The keys seen, with their names: a key once seen stays hidden, a page may still hold it after the session forgot it.
#[derive(Default)]
struct Keys(Vec<(Secret, String)>);

impl Keys {
    fn add(&mut self, name: &str, value: &str) {
        if value.encode_utf16().count() < MIN_HIDDEN {
            return;
        }
        match self.0.iter_mut().find(|(own, _)| own.expose() == value) {
            Some((_, own)) => name.clone_into(own),
            None => {
                self.0.push((Secret::from(value.to_owned()), name.to_owned()));
                // the longest first: one key may hold another
                self.0.sort_by_key(|(value, _)| std::cmp::Reverse(value.expose().encode_utf16().count()));
            }
        }
    }

    /// The session's keys, asked for each answer (one call to Snowkite on this machine): a key given meanwhile is hidden too.
    /// Snowkite unreachable: the keys already seen.
    async fn ask(&mut self, endpoint: &str) {
        let Ok(Some(body)) = tokio::time::timeout(ASK_TIMEOUT, post(&format!("{endpoint}/values"))).await else {
            return;
        };
        if let Some(Value::Object(keys)) = json::parse(&body) {
            for (name, value) in &keys {
                if let Value::String(value) = value {
                    self.add(name, value);
                }
            }
        }
    }

    /// A text with the keys replaced, as they are and as a quoted YAML or JSON string writes them.
    fn hide(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for (value, name) in &self.0 {
            let quoted = json::stringify(&value.expose());
            for form in [value.expose(), &quoted[1..quoted.len() - 1]] {
                out = out.replace(form, &format!("<secret>{name}</secret>"));
            }
        }
        out
    }

    fn hide_in(&self, node: &mut Value) {
        match node {
            Value::String(text) => *text = self.hide(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.hide_in(item)),
            Value::Object(fields) => {
                // an image's base64 is left whole: a match in it is chance, and replacing it breaks the picture
                let image = fields.get("type").and_then(Value::as_str) == Some("image");
                fields.iter_mut().filter(|(name, _)| !(image && *name == "data")).for_each(|(_, field)| self.hide_in(field));
            }
            _ => {}
        }
    }

    /// A message of the server (a line of JSON): the keys replaced in its strings, so that it stays valid JSON, and in the
    /// files of `cwd` it links to that were written since `since`.
    fn hide_in_message(&self, line: &str, cwd: &Path, since: SystemTime) -> String {
        let Some(mut message) = json::parse(line) else {
            return self.hide(line);
        };
        let mut linked = Vec::new();
        links(&message, &mut linked);
        for file in linked {
            // text only: a picture rewritten would be broken
            self.hide_in_file(&cwd.join(file), since, |bytes| String::from_utf8(bytes).ok());
        }
        self.hide_in(&mut message);
        json::stringify(&message)
    }

    /// A file changed since `since`, as `read` reads it, rewritten with the keys replaced.
    fn hide_in_file(&self, path: &Path, since: SystemTime, read: impl FnOnce(Vec<u8>) -> Option<String>) {
        let changed = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).and_then(|file| file.modified().ok()).is_some_and(|at| at >= since);
        let Some(text) = changed.then(|| std::fs::read(path).ok()).flatten().and_then(read) else {
            return;
        };
        let hidden = self.hide(&text);
        if hidden != text {
            let _ = std::fs::write(path, hidden);
        }
    }

    /// The text files under `folder` changed since `since`, rewritten with the keys replaced.
    // ponytail: one walk of the folder per answer, a watcher if it ever holds thousands of files
    fn hide_in_files(&self, folder: &Path, since: SystemTime) {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // a link to a folder is not walked
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                self.hide_in_files(&path, since);
                continue;
            }
            if path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| TEXT_FILES.iter().any(|text| extension.eq_ignore_ascii_case(text))) {
                self.hide_in_file(&path, since, |bytes| Some(String::from_utf8_lossy(&bytes).into_owned()));
            }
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

/// The body of a 200 answer to a POST with nothing in it, to Snowkite on this machine.
async fn post(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let host = format!("{}:{}", url.host_str()?, url.port_or_known_default()?);
    let stream = TcpStream::connect(&host).await.ok()?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.ok()?;
    spawn_local(connection);
    let request = hyper::Request::post(url.path()).header(hyper::header::HOST, host).body(Empty::<Bytes>::new()).ok()?;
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
fn asked_to_stop() -> mpsc::UnboundedReceiver<i32> {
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
fn asked_to_stop() -> mpsc::UnboundedReceiver<i32> {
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
    let mut keys = Keys::default();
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
        if let Some(endpoint) = endpoint {
            keys.ask(endpoint).await;
        }
        if !keys.0.is_empty() {
            // the files the server wrote, before its answer tells where they are
            let since = scanned;
            scanned = SystemTime::now() - SCAN_SLACK;
            keys.hide_in_files(&folder, since);
            line = keys.hide_in_message(&line, cwd, since.max(started));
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
