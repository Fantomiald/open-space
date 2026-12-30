//! One `claude -p` process per session, talking stream-json on stdin/stdout: we write user messages and permission answers,
//! it writes everything it does, and asks for permissions with control_request messages. The process leads its own process
//! group, so stopping it also stops the commands its Bash tool started.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::ready;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::{ExitStatus, Stdio};
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde_json::json;
use shared::types::ImageUpload;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStderr, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{spawn_local, yield_now};
use tokio::time::timeout;

use crate::base::environment::Environment;
use crate::base::json::{self, Json, Value};
use crate::base::lines::{Lines, Utf8Pieces};
use crate::base::process_tree::{self, Signal, Tree};
use crate::base::secrets::random_id;
use crate::base::{now_ms, text};
use crate::i18n::st;

use super::{ClaudeBinary, LaunchOptions, build_claude_args, claude_command};

#[derive(Debug, Clone, PartialEq)]
pub struct ExitInfo {
    pub code: Option<i32>,
    /// "SIGTERM", "SIGKILL"…
    pub signal: Option<String>,
    pub stderr: String,
}

pub struct ProcessHandlers {
    pub on_message: Box<dyn FnMut(Json)>,
    pub on_exit: Box<dyn FnOnce(ExitInfo)>,
}

pub enum PermissionAnswer {
    Allow { input: Json, updates: Vec<Value> },
    Deny { reason: Option<String> },
}

/// The user's answer to an MCP server's elicitation, as the server receives it.
pub enum ElicitationAnswer {
    Accept { content: Json },
    Decline,
}

/// What a session needs from a process: the real one below, the bridge of another agent, or a scripted one in tests.
pub trait ProcessHandle {
    fn alive(&self) -> bool;
    /// the program started, while it runs
    fn pid(&self) -> Option<u32> {
        None
    }
    /// a user message: its text (may be empty when pictures go alone) and its pictures
    fn send(&self, text: &str, images: &[ImageUpload]) -> bool;
    fn steer(&self, _id: &str, _text: &str, _images: &[ImageUpload]) -> bool {
        false
    }
    fn unsteer(&self, _id: &str) {}
    fn answer_permission(&self, request_id: &str, answer: PermissionAnswer);
    fn answer_elicitation(&self, request_id: &str, answer: ElicitationAnswer);
    fn refuse_control(&self, request_id: &str);
    fn interrupt(&self);
    /// A control request of ours (Remote Control, the MCP servers, the context…), written at once: gives Claude Code's answer.
    fn control(&self, request: Json) -> LocalBoxFuture<'static, Result<Json, String>>;
    /// Ends stdin, then SIGTERM to the process group after `grace`, SIGKILL 3 s later, whether the answer is awaited or not.
    /// Ready once the process is gone.
    fn stop(&self, grace: Duration) -> LocalBoxFuture<'static, ()>;
}

/// Starts a session's process; called on the server's `LocalSet`, its handlers are never called before it returns.
pub type ProcessFactory = Rc<dyn Fn(LaunchOptions, ProcessHandlers) -> Rc<dyn ProcessHandle>>;

pub fn create_process_factory(binary: ClaudeBinary, environment: Environment) -> ProcessFactory {
    Rc::new(move |launch, handlers| Rc::new(ClaudeProcess::start(&binary, &environment, &launch, handlers)))
}

/// How long after SIGTERM it is killed.
const KILL_AFTER_TERM: Duration = Duration::from_secs(3);
/// How long one of our control requests waits for its control_response before it fails.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(60);
/// The end of what it wrote on its error output that is kept, in UTF-16 units.
const STDERR_KEPT: i64 = 4000;

struct Inner {
    /// None once stdin is to be closed, after what is already written
    input: RefCell<Option<mpsc::UnboundedSender<String>>>,
    /// None when it could not start
    tree: Option<Tree>,
    gone: watch::Sender<bool>,
    /// our own control requests waiting for their control_response, by request id (`requests` numbers them)
    requests: Cell<u64>,
    replies: RefCell<HashMap<String, oneshot::Sender<Result<Json, String>>>>,
    stderr: RefCell<String>,
}

struct ClaudeProcess(Rc<Inner>);

impl ClaudeProcess {
    fn start(binary: &ClaudeBinary, environment: &Environment, launch: &LaunchOptions, handlers: ProcessHandlers) -> Self {
        // CLAUDE_CODE_ATTACHMENTS_BY_PATH gives Claude its SendUserFile tool and has it hand the files' paths over instead of
        // uploading them (checked with 2.1.302): Snowkite shows them in the thread
        // auto-compact turned off in Claude Code's own /config is kept in ~/.claude.json, which wins over --settings: the
        // variable turns it off whatever that file says
        let mut env = environment.clone();
        env.extend(launch.env.clone());
        let mut set = |name: &str| env.insert(name.to_owned(), "1".to_owned());
        set("CLAUDE_CODE_ATTACHMENTS_BY_PATH");
        if launch.prompt_suggestions {
            set("CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION");
        }
        if launch.settings.as_ref().and_then(|settings| settings.auto_compact_enabled) == Some(false) {
            set("DISABLE_AUTO_COMPACT");
        }
        let (program, args) = claude_command(&binary.path, build_claude_args(launch));
        let mut command = Command::new(&program);
        command.args(args).current_dir(&launch.cwd).env_clear().envs(env).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let spawned = process_tree::spawn_bound(command);
        let inner = |input, tree, stderr| {
            Rc::new(Inner { input: RefCell::new(input), tree, gone: watch::Sender::new(false), requests: Cell::new(0), replies: RefCell::default(), stderr: RefCell::new(stderr) })
        };
        let ProcessHandlers { on_message, on_exit } = handlers;
        match spawned {
            // could not start at all (binary removed, cwd gone...): that is an exit, with an error
            Err(error) => {
                let inner = inner(None, None, format!("Error: spawn {program}: {error}"));
                let told = inner.clone();
                spawn_local(async move { told.finish(Some(1), None, on_exit) });
                Self(inner)
            }
            Ok((mut child, tree)) => {
                let mut stdin = child.stdin.take().expect("stdin is piped");
                let stdout = child.stdout.take().expect("stdout is piped");
                let stderr = child.stderr.take().expect("stderr is piped");
                let (input, mut written) = mpsc::unbounded_channel::<String>();
                let inner = inner(Some(input), Some(tree), String::new());
                // one writer, so that lines go out whole and in order; stdin closes when it ends
                spawn_local(async move {
                    while let Some(line) = written.recv().await {
                        // gone: its exit tells
                        if stdin.write_all(line.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                });
                let run = inner.clone();
                spawn_local(async move {
                    // the exit is told once the output has been fully read
                    let (status, (), ()) = tokio::join!(
                        async {
                            let status = child.wait().await;
                            // whatever the Bash tool left running in the group goes with its parent, and lets go of its output
                            run.signal(Signal::Term);
                            status
                        },
                        run.hear(stdout, on_message),
                        run.keep_errors(stderr),
                    );
                    let (code, signal) = how_it_ended(status);
                    run.finish(code, signal, on_exit);
                });
                Self(inner)
            }
        }
    }

    fn write(&self, payload: &Value) -> bool {
        if !self.alive() {
            return false;
        }
        if let Some(input) = self.0.input.borrow().as_ref() {
            // a writer that stopped is a process that is gone
            let _ = input.send(format!("{}\n", json::stringify(payload)));
        }
        true
    }

    fn respond(&self, response: Value) {
        self.write(&json!({ "type": "control_response", "response": response }));
    }
}

impl Inner {
    fn signal(&self, signal: Signal) {
        if let Some(tree) = &self.tree {
            tree.signal(signal);
        }
    }

    /// Each line of its output: the answer to a request of ours goes to it, the rest to the session.
    async fn hear(&self, stdout: ChildStdout, mut on_message: Box<dyn FnMut(Json)>) {
        let mut lines = Lines::new(BufReader::new(stdout));
        while let Ok(Some(line)) = lines.next().await {
            let Some(Value::Object(message)) = json::parse(&line) else { continue };
            let response = message.get("response").filter(|_| message.get("type").is_some_and(|kind| kind == "control_response"));
            let waiting = response.and_then(|response| Some((self.replies.borrow_mut().remove(response["request_id"].as_str()?)?, response)));
            let Some((reply, response)) = waiting else {
                // the session may fail on a message (the panic is printed as it happens): the next one is still read. Past
                // this task, it would take with it the wait for the process, and the session would stay at work for good
                let _ = catch_unwind(AssertUnwindSafe(|| on_message(message)));
                // what it set in motion goes on before the next line: in a burst the pages are written to as it comes,
                // where it would otherwise pile up until a page that reads is cut off
                yield_now().await;
                continue;
            };
            let answer = if response["subtype"] == "success" {
                Ok(json::as_json(&response["response"]).clone())
            } else {
                Err(response["error"].as_str().filter(|error| !error.is_empty()).unwrap_or(st().process.refused).to_owned())
            };
            // nobody left to tell
            let _ = reply.send(answer);
        }
    }

    async fn keep_errors(&self, mut stderr: ChildStderr) {
        let mut pieces = Utf8Pieces::default();
        let mut chunk = [0; 4096];
        let keep = |said: String| {
            let mut kept = self.stderr.borrow_mut();
            kept.push_str(&said);
            *kept = text::slice(&kept, -STDERR_KEPT, None);
        };
        while let Ok(read @ 1..) = stderr.read(&mut chunk).await {
            keep(pieces.push(&chunk[..read]));
        }
        keep(pieces.finish());
    }

    fn finish(&self, code: Option<i32>, signal: Option<String>, on_exit: Box<dyn FnOnce(ExitInfo)>) {
        self.gone.send_replace(true);
        self.input.borrow_mut().take();
        let waiting: Vec<_> = self.replies.borrow_mut().drain().collect();
        for (_, reply) in waiting {
            let _ = reply.send(Err(st().process.stopped.to_owned()));
        }
        on_exit(ExitInfo { code, signal, stderr: self.stderr.take() });
    }
}

impl ProcessHandle for ClaudeProcess {
    fn alive(&self) -> bool {
        !*self.0.gone.borrow()
    }

    fn pid(&self) -> Option<u32> {
        self.0.tree.as_ref().filter(|_| self.alive()).map(Tree::pid)
    }

    fn send(&self, text: &str, images: &[ImageUpload]) -> bool {
        self.steer(&random_id(), text, images)
    }

    fn steer(&self, id: &str, text: &str, images: &[ImageUpload]) -> bool {
        let text = (!text.is_empty()).then(|| json!({ "type": "text", "text": text }));
        let pictures = images.iter().map(|image| json!({ "type": "image", "source": { "type": "base64", "media_type": image.media_type, "data": image.data } }));
        let content: Vec<Value> = text.into_iter().chain(pictures).collect();
        self.write(&json!({ "type": "user", "uuid": id, "message": { "role": "user", "content": content } }))
    }

    fn unsteer(&self, id: &str) {
        let request = json!({ "subtype": "cancel_async_message", "message_uuid": id });
        self.write(&json!({ "type": "control_request", "request_id": format!("unsteer-{id}"), "request": request }));
    }

    fn answer_permission(&self, request_id: &str, answer: PermissionAnswer) {
        let response = match answer {
            PermissionAnswer::Allow { input, updates } if updates.is_empty() => json!({ "behavior": "allow", "updatedInput": input }),
            PermissionAnswer::Allow { input, updates } => json!({ "behavior": "allow", "updatedInput": input, "updatedPermissions": updates }),
            PermissionAnswer::Deny { reason: None } => json!({ "behavior": "deny", "message": "The user denied this action. Do something else, or ask them." }),
            PermissionAnswer::Deny { reason: Some(reason) } => json!({ "behavior": "deny", "message": format!("The user denied this action and says why: {reason}") }),
        };
        self.respond(json!({ "subtype": "success", "request_id": request_id, "response": response }));
    }

    fn answer_elicitation(&self, request_id: &str, answer: ElicitationAnswer) {
        let response = match answer {
            ElicitationAnswer::Accept { content } => json!({ "action": "accept", "content": content }),
            ElicitationAnswer::Decline => json!({ "action": "decline" }),
        };
        self.respond(json!({ "subtype": "success", "request_id": request_id, "response": response }));
    }

    /// A control request we do not handle: answered at once so Claude Code does not wait for nothing.
    fn refuse_control(&self, request_id: &str) {
        self.respond(json!({ "subtype": "error", "request_id": request_id, "error": "Not supported by Snowkite" }));
    }

    fn interrupt(&self) {
        self.write(&json!({ "type": "control_request", "request_id": format!("interrupt-{}", now_ms()), "request": { "subtype": "interrupt" } }));
    }

    fn control(&self, request: Json) -> LocalBoxFuture<'static, Result<Json, String>> {
        let stopped = || Err(st().process.stopped.to_owned());
        let number = self.0.requests.get() + 1;
        self.0.requests.set(number);
        let id = format!("{}-{number}", request.get("subtype").and_then(Value::as_str).unwrap_or_default());
        let (reply, answer) = oneshot::channel();
        self.0.replies.borrow_mut().insert(id.clone(), reply);
        if !self.write(&json!({ "type": "control_request", "request_id": id, "request": request })) {
            self.0.replies.borrow_mut().remove(&id);
            return Box::pin(ready(stopped()));
        }
        // counted from now, and whether the answer is awaited or not
        let waiting = timeout(CONTROL_TIMEOUT, answer);
        let inner = Rc::downgrade(&self.0);
        let outcome = spawn_local(async move {
            match waiting.await {
                Ok(answer) => answer.unwrap_or_else(|_| stopped()),
                Err(_) => {
                    if let Some(inner) = inner.upgrade() {
                        inner.replies.borrow_mut().remove(&id);
                    }
                    Err(st().process.timed_out.to_owned())
                }
            }
        });
        Box::pin(async move { outcome.await.unwrap_or_else(|_| stopped()) })
    }

    fn stop(&self, grace: Duration) -> LocalBoxFuture<'static, ()> {
        let mut gone = self.0.gone.subscribe();
        if self.alive() {
            self.0.input.borrow_mut().take();
            let inner = self.0.clone();
            let mut ended = gone.clone();
            spawn_local(async move {
                if timeout(grace, ended.wait_for(|gone| *gone)).await.is_ok() {
                    return;
                }
                inner.signal(Signal::Term);
                if timeout(KILL_AFTER_TERM, ended.wait_for(|gone| *gone)).await.is_ok() {
                    return;
                }
                inner.signal(Signal::Kill);
            });
        }
        Box::pin(async move {
            let _ = gone.wait_for(|gone| *gone).await;
        })
    }
}

/// The exit code, or the name of the signal that ended it.
fn how_it_ended(status: io::Result<ExitStatus>) -> (Option<i32>, Option<String>) {
    let Ok(status) = status else { return (Some(1), None) };
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return (None, Some(signal_name(signal)));
    }
    (status.code(), None)
}

#[cfg(unix)]
fn signal_name(signal: i32) -> String {
    let names = [
        (libc::SIGHUP, "SIGHUP"),
        (libc::SIGINT, "SIGINT"),
        (libc::SIGQUIT, "SIGQUIT"),
        (libc::SIGILL, "SIGILL"),
        (libc::SIGTRAP, "SIGTRAP"),
        (libc::SIGABRT, "SIGABRT"),
        (libc::SIGBUS, "SIGBUS"),
        (libc::SIGFPE, "SIGFPE"),
        (libc::SIGKILL, "SIGKILL"),
        (libc::SIGUSR1, "SIGUSR1"),
        (libc::SIGSEGV, "SIGSEGV"),
        (libc::SIGUSR2, "SIGUSR2"),
        (libc::SIGPIPE, "SIGPIPE"),
        (libc::SIGALRM, "SIGALRM"),
        (libc::SIGTERM, "SIGTERM"),
        (libc::SIGXCPU, "SIGXCPU"),
        (libc::SIGXFSZ, "SIGXFSZ"),
        (libc::SIGSYS, "SIGSYS"),
    ];
    names.iter().find(|(number, _)| *number == signal).map_or_else(|| format!("SIG{signal}"), |(_, name)| (*name).to_owned())
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::PathBuf;

    use futures_util::FutureExt;
    use tokio::task::LocalSet;
    use tokio::time::{Instant, advance, sleep};

    use super::super::cli::tests::script;
    use super::*;

    struct Running {
        handle: Rc<dyn ProcessHandle>,
        messages: mpsc::UnboundedReceiver<Json>,
        exit: oneshot::Receiver<ExitInfo>,
        folder: tempfile::TempDir,
    }

    impl Running {
        async fn exit(&mut self) -> ExitInfo {
            timeout(Duration::from_secs(20), &mut self.exit).await.expect("it ends").unwrap()
        }

        async fn message(&mut self) -> Value {
            Value::Object(timeout(Duration::from_secs(20), self.messages.recv()).await.expect("it says something").unwrap())
        }

        fn file(&self, name: &str) -> String {
            std::fs::read_to_string(self.folder.path().join(name)).unwrap()
        }

        fn pid(&self, name: &str) -> i32 {
            self.file(name).trim().parse().unwrap()
        }
    }

    /// A session whose claude is this shell script, run in the folder of the session.
    fn start_with(body: &str, change: impl FnOnce(&mut LaunchOptions)) -> Running {
        let folder = tempfile::tempdir().unwrap();
        let path = script(folder.path(), "claude", body);
        let factory = create_process_factory(ClaudeBinary { path, version: "0".into() }, Environment::from([("PATH".into(), "/usr/bin:/bin".into())]));
        let mut launch = LaunchOptions {
            cwd: folder.path().to_string_lossy().into_owned(),
            session_id: "11111111-2222-3333-4444-555555555555".into(),
            name: "Iris".into(),
            ..Default::default()
        };
        change(&mut launch);
        let (said, messages) = mpsc::unbounded_channel();
        let (ended, exit) = oneshot::channel();
        let handle = factory(launch, ProcessHandlers { on_message: Box::new(move |message| drop(said.send(message))), on_exit: Box::new(move |info| drop(ended.send(info))) });
        Running { handle, messages, exit, folder }
    }

    fn start(body: &str) -> Running {
        start_with(body, |_| {})
    }

    fn object(value: Value) -> Json {
        value.as_object().unwrap().clone()
    }

    fn alive(pid: i32) -> bool {
        // SAFETY: signal 0 only asks whether there is such a process
        unsafe { libc::kill(pid, 0) == 0 }
    }

    async fn gone(pid: i32) -> bool {
        for _ in 0..200 {
            if !alive(pid) {
                return true;
            }
            sleep(Duration::from_millis(25)).await;
        }
        false
    }

    #[tokio::test]
    async fn goes_on_after_a_message_it_could_not_handle() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let path = script(folder.path(), "claude", "echo '{\"n\":1}'; echo '{\"n\":2}'; exec cat > /dev/null");
                let factory = create_process_factory(ClaudeBinary { path, version: "0".into() }, Environment::from([("PATH".into(), "/usr/bin:/bin".into())]));
                let launch = LaunchOptions { cwd: folder.path().to_string_lossy().into_owned(), ..Default::default() };
                let (said, messages) = mpsc::unbounded_channel();
                let (ended, exit) = oneshot::channel();
                let on_message = move |message: Json| {
                    assert!(message["n"] != 1, "an injected panic");
                    drop(said.send(message));
                };
                let handle = factory(launch, ProcessHandlers { on_message: Box::new(on_message), on_exit: Box::new(move |info| drop(ended.send(info))) });
                let mut running = Running { handle, messages, exit, folder };
                assert_eq!(running.message().await, json!({ "n": 2 }));
                running.handle.stop(Duration::from_secs(10)).await;
                running.exit().await;
                assert!(!running.handle.alive());
            })
            .await;
    }

    /// what a message set in motion (the pages being written to) goes on before the next one of a burst
    #[tokio::test]
    async fn lets_what_a_message_set_in_motion_run_before_the_next() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let path = script(folder.path(), "claude", r#"printf '{"n":1}\n{"n":2}\n'"#);
                let factory = create_process_factory(ClaudeBinary { path, version: "0".into() }, Environment::from([("PATH".into(), "/usr/bin:/bin".into())]));
                let launch = LaunchOptions { cwd: folder.path().to_string_lossy().into_owned(), ..Default::default() };
                let heard = Rc::new(RefCell::new(Vec::new()));
                let (ended, exit) = oneshot::channel();
                let log = heard.clone();
                let on_message = move |message: Json| {
                    log.borrow_mut().push(message["n"].to_string());
                    let log = log.clone();
                    spawn_local(async move { log.borrow_mut().push("in between".into()) });
                };
                factory(launch, ProcessHandlers { on_message: Box::new(on_message), on_exit: Box::new(move |info| drop(ended.send(info))) });
                timeout(Duration::from_secs(20), exit).await.expect("it ends").unwrap();
                yield_now().await;
                assert_eq!(*heard.borrow(), ["1", "in between", "2", "in between"]);
            })
            .await;
    }

    /// gives up on one Claude Code never answers, after a minute
    #[tokio::test(start_paused = true)]
    async fn gives_up_on_a_control_request_never_answered() {
        LocalSet::new()
            .run_until(async {
                let mut running = start("exec cat > /dev/null");
                let mut outcome = running.handle.control(object(json!({ "subtype": "generate_session_title", "description": "hi" })));
                advance(Duration::from_millis(59_999)).await;
                yield_now().await;
                assert!((&mut outcome).now_or_never().is_none(), "still waiting");
                advance(Duration::from_millis(1)).await;
                assert_eq!(outcome.await, Err(st().process.timed_out.to_owned()));
                running.handle.stop(Duration::ZERO).await;
                running.exit().await;
            })
            .await;
    }

    #[tokio::test]
    async fn writes_what_the_user_says_and_answers() {
        LocalSet::new()
            .run_until(async {
                let mut running = start("cat > got");
                let handle = running.handle.clone();
                let image: ImageUpload = serde_json::from_value(json!({ "mediaType": "image/png", "data": "AA==" })).unwrap();
                assert!(handle.send("hi", std::slice::from_ref(&image)));
                assert!(handle.send("", std::slice::from_ref(&image)));
                handle.answer_permission("p1", PermissionAnswer::Allow { input: object(json!({ "command": "ls" })), updates: vec![json!({ "type": "addRules" })] });
                handle.answer_permission("p2", PermissionAnswer::Allow { input: Json::new(), updates: Vec::new() });
                handle.answer_permission("p3", PermissionAnswer::Deny { reason: None });
                handle.answer_elicitation("e1", ElicitationAnswer::Accept { content: object(json!({ "name": "Ada" })) });
                handle.answer_elicitation("e2", ElicitationAnswer::Decline);
                handle.refuse_control("r1");
                handle.interrupt();
                handle.stop(Duration::from_secs(10)).await;
                assert_eq!(running.exit().await, ExitInfo { code: Some(0), signal: None, stderr: String::new() });
                let got = running.file("got");
                let unnamed = |line: &str| {
                    let mut line = line.to_owned();
                    if let Some(at) = line.find(r#""uuid":""#) {
                        line.replace_range(at..at + r#""uuid":"","#.len() + 36, "");
                    }
                    line
                };
                assert_eq!(got.matches(r#"{"type":"user","uuid":""#).count(), 2, "each message has its name");
                let lines: Vec<String> = got.lines().map(unnamed).collect();
                let source = r#"{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AA=="}}"#;
                let said = |content: &str| format!(r#"{{"type":"user","message":{{"role":"user","content":[{content}]}}}}"#);
                let answered = |id: &str, response: &str| format!(r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{id}","response":{response}}}}}"#);
                assert_eq!(
                    lines[..8],
                    [
                        said(&format!(r#"{{"type":"text","text":"hi"}},{source}"#)),
                        said(source),
                        answered("p1", r#"{"behavior":"allow","updatedInput":{"command":"ls"},"updatedPermissions":[{"type":"addRules"}]}"#),
                        answered("p2", r#"{"behavior":"allow","updatedInput":{}}"#),
                        answered("p3", r#"{"behavior":"deny","message":"The user denied this action. Do something else, or ask them."}"#),
                        answered("e1", r#"{"action":"accept","content":{"name":"Ada"}}"#),
                        answered("e2", r#"{"action":"decline"}"#),
                        r#"{"type":"control_response","response":{"subtype":"error","request_id":"r1","error":"Not supported by Snowkite"}}"#.to_owned(),
                    ]
                );
                let interrupt: Value = serde_json::from_str(&lines[8]).unwrap();
                assert!(interrupt["request_id"].as_str().unwrap().starts_with("interrupt-"));
                assert_eq!((&interrupt["type"], &interrupt["request"]), (&json!("control_request"), &json!({ "subtype": "interrupt" })));
                assert_eq!(lines.len(), 9);
            })
            .await;
    }

    #[tokio::test]
    async fn gives_each_answer_to_its_request_and_the_rest_to_the_session() {
        let answer = |id: &str, rest: &str| format!(r#"echo '{{"type":"control_response","response":{{"request_id":"{id}",{rest}}}}}'"#);
        let body = format!(
            "while read -r line; do case \"$line\" in\n*get_context_usage-1*) {};;\n*mcp_toggle-2*) {};;\n*stop_task-3*) {};;\n*) echo ''; echo 'not json'; echo '[1]'; {}; printf '{{\"type\":\"last\"}}'; exit 0;;\nesac; done",
            answer("get_context_usage-1", r#""subtype":"success","response":{"used":1}"#),
            answer("mcp_toggle-2", r#""subtype":"error","error":"no such server""#),
            answer("stop_task-3", r#""subtype":"error""#),
            answer("other", r#""subtype":"success""#),
        );
        LocalSet::new()
            .run_until(async {
                let mut running = start(&body);
                let ask = |subtype: &str| running.handle.control(object(json!({ "subtype": subtype })));
                let (first, second, third) = (ask("get_context_usage"), ask("mcp_toggle"), ask("stop_task"));
                assert_eq!(first.await, Ok(object(json!({ "used": 1 }))));
                assert_eq!(second.await, Err("no such server".to_owned()));
                assert_eq!(third.await, Err(st().process.refused.to_owned()));
                running.handle.send("go", &[]);
                assert_eq!(running.message().await["response"]["request_id"], "other", "an answer to nothing of ours");
                assert_eq!(running.message().await["type"], "last", "a last line without its end still counts");
                running.exit().await;
                assert!(running.messages.try_recv().is_err());
            })
            .await;
    }

    #[tokio::test]
    async fn tells_how_it_ended_and_fails_what_still_waits() {
        LocalSet::new()
            .run_until(async {
                let mut running = start("read -r line; printf 'x' >&2; i=0; while [ $i -lt 1400 ]; do printf 'é😀' >&2; i=$((i+1)); done; exit 3");
                let waiting = running.handle.control(object(json!({ "subtype": "mcp_status" })));
                assert!(running.handle.alive());
                let exit = running.exit().await;
                assert_eq!((exit.code, exit.signal.as_deref()), (Some(3), None));
                // the cut falls inside an emoji: the half left is U+FFFD, as Node wrote it out
                assert_eq!(exit.stderr, format!("\u{fffd}{}", "é😀".repeat(1333)), "the last 4000 units");
                assert_eq!(waiting.await, Err(st().process.stopped.to_owned()));
                assert!(!running.handle.alive());
                assert!(!running.handle.send("too late", &[]));
                assert_eq!(running.handle.control(Json::new()).await, Err(st().process.stopped.to_owned()));
                timeout(Duration::from_secs(1), running.handle.stop(Duration::from_secs(60))).await.expect("already gone");
            })
            .await;
    }

    #[tokio::test]
    async fn names_the_signal_that_ended_it() {
        LocalSet::new()
            .run_until(async {
                let exit = start("kill -9 $$").exit().await;
                assert_eq!((exit.code, exit.signal.as_deref()), (None, Some("SIGKILL")));
            })
            .await;
    }

    #[tokio::test]
    async fn asks_it_to_end_then_kills_it() {
        LocalSet::new()
            .run_until(async {
                // one that reads nothing and leaves when asked
                let mut polite = start("echo '{}'; exec sleep 60");
                polite.message().await;
                polite.handle.stop(Duration::from_millis(100)).await;
                assert_eq!(polite.exit().await.signal.as_deref(), Some("SIGTERM"));
                // one that will not: nobody awaits its stop, which goes on all the same
                let mut deaf = start("trap '' TERM; echo '{}'; while :; do sleep 1; done");
                deaf.message().await;
                let asked = Instant::now();
                drop(deaf.handle.stop(Duration::from_millis(100)));
                assert_eq!(deaf.exit().await.signal.as_deref(), Some("SIGKILL"));
                assert!(asked.elapsed() >= Duration::from_millis(3100), "{:?}", asked.elapsed());
            })
            .await;
    }

    #[tokio::test]
    async fn leaves_nothing_of_what_it_started() {
        LocalSet::new()
            .run_until(async {
                // what the Bash tool left running holds claude's output open
                let mut running = start("sleep 60 & echo $! > child; exit 0");
                assert_eq!(running.exit().await.code, Some(0));
                assert!(gone(running.pid("child")).await);
                // and on a stop, the whole group goes
                let mut stopped = start("sleep 60 & echo $! > child; echo '{}'; wait");
                stopped.message().await;
                stopped.handle.stop(Duration::from_millis(100)).await;
                stopped.exit().await;
                assert!(gone(stopped.pid("child")).await);
            })
            .await;
    }

    #[tokio::test]
    async fn tells_of_one_that_cannot_start_as_of_an_exit() {
        LocalSet::new()
            .run_until(async {
                let mut running = start_with("true", |launch| launch.cwd = "/nowhere/at/all".into());
                assert!(running.exit.try_recv().is_err(), "not before the factory returned");
                let exit = running.exit().await;
                assert_eq!((exit.code, exit.signal), (Some(1), None));
                assert!(exit.stderr.starts_with("Error: spawn ") && exit.stderr.contains("claude"), "{}", exit.stderr);
                assert!(!running.handle.alive());
            })
            .await;
    }

    #[tokio::test]
    async fn starts_it_with_its_command_line_in_its_folder_with_its_variables_alone() {
        LocalSet::new()
            .run_until(async {
                let mut launched = None;
                let mut running = start_with("env > env; pwd > pwd; for arg in \"$@\"; do printf '%s\\0' \"$arg\"; done > args", |launch| {
                    launch.env = Environment::from([("OS_SECRET_URL".into(), "here".into())]);
                    launch.prompt_suggestions = true;
                    launch.settings = Some(serde_json::from_value(json!({ "autoCompactEnabled": false })).unwrap());
                    launched = Some(launch.clone());
                });
                running.exit().await;
                let env = running.file("env");
                for said in ["OS_SECRET_URL=here", "CLAUDE_CODE_ATTACHMENTS_BY_PATH=1", "CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION=1", "DISABLE_AUTO_COMPACT=1", "PATH=/usr/bin:/bin"] {
                    assert!(env.lines().any(|line| line == said), "{said}: {env}");
                }
                assert!(!env.lines().any(|line| line.starts_with("HOME=")), "nothing of the server's own variables");
                assert_eq!(PathBuf::from(running.file("pwd").trim()), running.folder.path().canonicalize().unwrap());
                let args = running.file("args");
                assert_eq!(args.split_terminator('\0').collect::<Vec<_>>(), build_claude_args(&launched.unwrap()));
                let mut plain = start("env > env");
                plain.exit().await;
                let env = plain.file("env");
                assert!(!env.contains("DISABLE_AUTO_COMPACT") && !env.contains("PROMPT_SUGGESTION"), "{env}");
            })
            .await;
    }
}
