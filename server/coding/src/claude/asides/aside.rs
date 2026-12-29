//! A side question, like Claude Code's /btw: asked while a session works, answered from its conversation without
//! interrupting it and without entering it. A second `claude -p` resumes the conversation as a fork that is never saved
//! (--fork-session --no-session-persistence): the session's own process and transcript are left alone.
//! Checked with a real run: the fork answers from the conversation in a few seconds, and leaves no session file.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::task::spawn_local;
use tokio::time::timeout;

use crate::base::environment::Environment;
use crate::base::json::{self, Value};
use crate::base::lines::Lines;
use crate::base::process_tree::{self, Signal, Tree};
use crate::base::text;
use crate::claude::process::{ClaudeBinary, claude_command};
use crate::i18n::st;

pub struct AsideRequest {
    pub cwd: PathBuf,
    /// the session's conversation, resumed (forked) when it exists on disk
    pub session_id: String,
    pub resume: bool,
    pub model: String,
    pub untrusted: bool,
    pub question: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AsideResult {
    pub ok: bool,
    pub text: String,
}

pub type OnEnd = Box<dyn FnOnce(AsideResult)>;

pub struct AsideHandlers {
    /// the answer so far, while it is written
    pub on_text: Box<dyn FnMut(&str)>,
    pub on_end: OnEnd,
}

/// What one line of the fork's stream brings.
#[derive(Debug, Default, PartialEq)]
pub struct AsideRead {
    pub text: Option<String>,
    pub result: Option<AsideResult>,
}

/// Withdraws the question. `on_end` is called before it returns when it had not been yet: hold no borrow it needs.
pub type AsideStop = Box<dyn Fn()>;

/// Asks a side question; called on the server's `LocalSet`, its handlers are never called before it returns.
pub type AsideRunner = Rc<dyn Fn(AsideRequest, AsideHandlers) -> AsideStop>;

/// A side question that takes longer than this is given up.
const TIME_LIMIT: Duration = Duration::from_secs(3 * 60);
/// The end of what it wrote on its error output that is kept, in UTF-16 units.
const STDERR_KEPT: i64 = 2000;

/// Without --permission-prompt-tool, whatever would need a permission is refused at once: the fork can only read. The
/// question goes after "--", so one starting with a dash is not taken for an option.
pub fn build_aside_args(request: &AsideRequest) -> Vec<String> {
    let mut args = vec!["-p"];
    if request.resume {
        args.extend(["--resume", &request.session_id, "--fork-session"]);
    }
    args.extend(["--no-session-persistence", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--permission-mode", "default"]);
    if !request.model.is_empty() {
        args.extend(["--model", &request.model]);
    }
    if request.untrusted {
        args.extend(["--setting-sources", "user"]);
    }
    args.extend(["--append-system-prompt", st().prompt.aside, "--", &request.question]);
    args.into_iter().map(str::to_owned).collect()
}

/// Reads the fork's stream: the text of its answer as it is written, then its result.
pub fn read_aside_line(message: &Value, written: &str) -> AsideRead {
    let text = |text| AsideRead { text: Some(text), result: None };
    if message["type"] == "stream_event" && message["parent_tool_use_id"].as_str().is_none_or(str::is_empty) {
        let event = &message["event"];
        if event["type"] == "content_block_start" && event["content_block"]["type"] == "text" && !written.is_empty() {
            return text(format!("{written}\n\n"));
        }
        if event["type"] == "content_block_delta" && event["delta"]["type"] == "text_delta" {
            return text(format!("{written}{}", event["delta"]["text"].as_str().unwrap_or_default()));
        }
    }
    if message["type"] != "result" {
        return AsideRead::default();
    }
    let ok = message["subtype"] == "success" && !message["is_error"].as_bool().unwrap_or(false);
    AsideRead { text: None, result: Some(AsideResult { ok, text: message["result"].as_str().unwrap_or_default().to_owned() }) }
}

/// One side question under way: what its stop and its task share.
struct Asked {
    /// taken by the first end, the only one told
    on_end: RefCell<Option<OnEnd>>,
    /// None once the process is over, or when it could not start
    tree: RefCell<Option<Tree>>,
}

impl Asked {
    fn end(&self, ok: bool, text: String) {
        let on_end = self.on_end.borrow_mut().take();
        if let Some(on_end) = on_end {
            on_end(AsideResult { ok, text });
        }
    }

    /// SIGTERM to the fork and all it started.
    fn stop(&self) {
        if let Some(tree) = &*self.tree.borrow() {
            tree.signal(Signal::Term);
        }
    }

    /// Reads the fork to its end.
    async fn listen(&self, mut child: Child, mut on_text: Box<dyn FnMut(&str)>) {
        let mut lines = Lines::new(BufReader::new(child.stdout.take().expect("stdout is piped")));
        let mut stderr = child.stderr.take().expect("stderr is piped");
        let answer = async {
            let mut written = String::new();
            while let Ok(Some(line)) = lines.next().await {
                let Some(message) = json::parse(&line) else { continue };
                let read = read_aside_line(&message, &written);
                if let Some(text) = read.text.filter(|text| *text != written) {
                    written = text;
                    let waited_for = self.on_end.borrow().is_some();
                    if waited_for {
                        on_text(&written);
                    }
                }
                if let Some(AsideResult { ok, text }) = read.result {
                    self.end(ok, if text.is_empty() { written.clone() } else { text });
                }
            }
        };
        let complaint = async {
            let (mut kept, mut chunk) = (Vec::new(), [0; 4096]);
            while let Ok(read @ 1..) = stderr.read(&mut chunk).await {
                kept.extend_from_slice(&chunk[..read]);
                // a UTF-16 unit takes three bytes at most: what is cut here is past what is kept
                kept.drain(..kept.len().saturating_sub(4 * STDERR_KEPT as usize));
            }
            text::slice(&String::from_utf8_lossy(&kept), -STDERR_KEPT, None)
        };
        let ((), complaint, _) = tokio::join!(answer, complaint, child.wait());
        self.tree.take();
        let lines: Vec<&str> = text::trim(&complaint).split('\n').collect();
        let last = lines[lines.len().saturating_sub(2)..].join(" ");
        self.end(false, if last.is_empty() { st().aside.stopped_without_answer.to_owned() } else { last });
    }
}

pub fn create_aside_runner(binary: ClaudeBinary, environment: Environment) -> AsideRunner {
    Rc::new(move |request, handlers| {
        let AsideHandlers { on_text, on_end } = handlers;
        // as for a session: npm's shim on Windows is not run as it is, what it points to is
        let (program, args) = claude_command(&binary.path, build_aside_args(&request));
        let mut command = Command::new(&program);
        command.args(args).current_dir(&request.cwd).env_clear().envs(&environment).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let asked = Rc::new(Asked { on_end: RefCell::new(Some(on_end)), tree: RefCell::default() });
        let task = asked.clone();
        match process_tree::spawn_bound(command) {
            Err(error) => {
                let said = format!("Error: spawn {program}: {error}");
                spawn_local(async move { task.end(false, said) });
            }
            Ok((child, tree)) => {
                asked.tree.replace(Some(tree));
                spawn_local(async move {
                    if timeout(TIME_LIMIT, task.listen(child, on_text)).await.is_err() {
                        task.stop();
                        task.end(false, st().aside.too_long.to_owned());
                    }
                });
            }
        }
        Box::new(move || {
            asked.stop();
            asked.end(false, st().aside.withdrawn.to_owned());
        })
    })
}
