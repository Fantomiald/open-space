//! The MCP servers the user's Claude Code has (the Tools page, server/tools.ts), through `claude mcp` alone: it adds and
//! removes them, signs an account in to one, and says how each stands. Those Snowkite signs in to itself, for every agent,
//! are connections.rs's. A server is defined once, in the main account's .claude.json, which the others follow at every
//! launch; its sign-in is each account's.
//! Only names leave this file: a definition may hold keys (address, headers, variables, arguments), and what `claude mcp
//! get` prints of it is thrown away but for its Status line. Nothing polls: the states are read when the page asks and
//! after each action.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::{Rc, Weak};
use std::time::Duration;

use fancy_regex::Regex;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, join_all};
use shared::accounts::tools::is_server_name;
use shared::automation::triggers::is_own_server;
use shared::lists::redact::redact;
use shared::types::{Record, ToolBusy, ToolOnAccount, ToolProblem, ToolServer, ToolServerKind, ToolStatus};
use tokio::process::Command;
use tokio::sync::{Mutex, Notify, Semaphore, oneshot};
use tokio::task::spawn_local;
use tokio::time::timeout;

use super::catalog::{catalog_tool, known_logo, tool_of_url};
use super::connections::Ask;
use crate::base::environment::Environment;
use crate::base::json::{self, as_json};
use crate::base::text;
use crate::claude::process::claude_command;
use crate::i18n::st;
use crate::terminal::manager::{Pty, PtyEvent, Ptys, Spawn};
use crate::terminal::pty::{NativePtys, end_tree};

const STATUS_TIMEOUT: Duration = Duration::from_secs(20);
const CHANGE_TIMEOUT: Duration = Duration::from_secs(30);
/// A sign-in left open in the browser stops waiting after this.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// A state read this recently is not read again when the page opens, in ms.
const FRESH_MS: i64 = 60_000;
/// `claude mcp get` running at once.
const CHECKS_AT_ONCE: usize = 4;
const MAX_REASON: i64 = 200;
/// A sign-in told to stop that is still there is killed after this.
const STOP_GRACE: Duration = Duration::from_secs(2);

/// How `claude mcp get` says a server stands, from its Status line alone; None when it says nothing known.
pub fn read_status(output: &str) -> Option<ToolStatus> {
    let pattern = Regex::new(r"(?m)^\s*Status:[ \t]*(.+)$").expect("a pattern");
    let line = pattern.captures(output).ok().flatten().and_then(|found| found.get(1)).map_or(String::new(), |line| line.as_str().to_lowercase());
    let says = |words: &str| Regex::new(words).expect("a pattern").is_match(&line).unwrap_or(false);
    if says("needs auth") {
        return Some(ToolStatus::SignedOut);
    }
    if says("fail|error|not connected|disconnected") {
        return Some(ToolStatus::Failed);
    }
    says(r"\bconnected\b").then_some(ToolStatus::Connected)
}

fn definitions(file: &Path) -> json::Json {
    let read = std::fs::read(file).ok().and_then(|bytes| json::parse(&String::from_utf8_lossy(&bytes)));
    read.map(|read| as_json(&read["mcpServers"]).clone()).unwrap_or_default()
}

/// The user's servers as their .claude.json defines them, by name, but Snowkite's own and the browsers'; none when it cannot
/// be read.
pub fn read_servers(file: &Path) -> Vec<ToolServer> {
    let shown = definitions(file).into_iter().filter(|(name, raw)| is_server_name(name) && !is_own_server(name) && raw.is_object());
    shown
        .map(|(name, raw)| {
            let url = raw["url"].as_str().filter(|url| !url.is_empty());
            let tool = url.and_then(tool_of_url).map(str::to_owned);
            let logo = tool.is_none().then(|| known_logo(&name, url)).flatten().map(str::to_owned);
            let keyed = url.is_some() && (!as_json(&raw["headers"]).is_empty() || raw["headersHelper"].is_string());
            let kind = if url.is_some() { ToolServerKind::Remote } else { ToolServerKind::Local };
            ToolServer { name, kind, tool, logo, keyed, accounts: Record::default() }
        })
        .collect()
}

/// Why a command ended without an exit code of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    TimedOut,
    NoTerminal,
}

#[derive(Debug, Clone)]
pub struct ToolRun {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
    pub ended: Option<Ended>,
}

/// One command of Claude Code's; `terminal`: in a pseudo-terminal, whose output is not kept.
pub struct RunAsk {
    pub file: String,
    pub args: Vec<String>,
    pub env: Environment,
    pub cwd: PathBuf,
    pub limit: Duration,
    pub terminal: bool,
}

/// Dropped, the command does not go on.
pub type Runner = Box<dyn Fn(RunAsk) -> LocalBoxFuture<'static, ToolRun>>;

/// The real runner.
pub fn run_claude() -> Runner {
    Box::new(|ask| if ask.terminal { run_in_terminal(ask).boxed_local() } else { run_quietly(ask).boxed_local() })
}

fn nothing(code: i32, ended: Option<Ended>) -> ToolRun {
    ToolRun { code, stdout: String::new(), stderr: String::new(), ended }
}

/// A sign-in's terminal: told to stop when dropped, killed with all it started if it is still there after that.
struct Terminal {
    pty: Box<dyn Pty>,
    left: Rc<Cell<bool>>,
}

impl Drop for Terminal {
    fn drop(&mut self) {
        if self.left.get() {
            return;
        }
        self.pty.kill();
        let (pid, left) = (self.pty.pid(), self.left.clone());
        spawn_local(async move {
            tokio::time::sleep(STOP_GRACE).await;
            if !left.get() {
                end_tree(pid);
            }
        });
    }
}

/// `claude mcp login` refuses to run outside a terminal (checked with 2.1.354), though the browser does it all.
async fn run_in_terminal(ask: RunAsk) -> ToolRun {
    let (program, args) = claude_command(&ask.file, ask.args);
    let mut env = ask.env;
    env.insert("TERM".to_owned(), "xterm-256color".to_owned());
    let spawn = Spawn { file: program, args, cwd: ask.cwd.to_string_lossy().into_owned(), cols: 120, rows: 30, env };
    let (leave, mut exit) = oneshot::channel();
    let (leave, left) = (RefCell::new(Some(leave)), Rc::new(Cell::new(false)));
    let gone = left.clone();
    let events = Box::new(move |event| {
        if let PtyEvent::Exit(code) = event {
            gone.set(true);
            if let Some(leave) = leave.borrow_mut().take() {
                let _ = leave.send(code);
            }
        }
    });
    let Ok(pty) = NativePtys.spawn(spawn, events) else { return nothing(-1, Some(Ended::NoTerminal)) };
    let _terminal = Terminal { pty, left };
    match timeout(ask.limit, &mut exit).await {
        Ok(code) => nothing(code.unwrap_or(-1), None),
        Err(_) => nothing(-1, Some(Ended::TimedOut)),
    }
}

async fn run_quietly(ask: RunAsk) -> ToolRun {
    let (program, args) = claude_command(&ask.file, ask.args);
    let mut command = Command::new(program);
    command.args(args).env_clear().envs(&ask.env).current_dir(&ask.cwd).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    match timeout(ask.limit, command.output()).await {
        Ok(Ok(output)) => {
            let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            ToolRun { code: output.status.code().unwrap_or(-1), stdout: said(&output.stdout), stderr: said(&output.stderr), ended: None }
        }
        Ok(Err(error)) => ToolRun { stderr: error.to_string(), ..nothing(-1, None) },
        Err(_) => nothing(-1, Some(Ended::TimedOut)),
    }
}

/// The last line a failed `claude mcp` printed, without the addresses nor the keys it may name.
fn reason_of(run: &ToolRun) -> String {
    if run.ended == Some(Ended::TimedOut) {
        return st().process.timed_out.to_owned();
    }
    let said = format!("{}\n{}", run.stdout, run.stderr);
    let line = said.split('\n').map(text::trim).rfind(|line| !line.is_empty()).unwrap_or(st().tools.failed);
    let addresses = Regex::new(r"https?://\S+").expect("a pattern");
    text::slice(&redact(&addresses.replace_all(line, "…"), &[] as &[&str], None), 0, Some(MAX_REASON))
}

/// What of the page's tools is Claude Code's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClaudeServers {
    pub servers: Vec<ToolServer>,
    /// the names Claude Code is adding or removing right now
    pub working: Vec<String>,
}

/// The variables of a process on an account. Err: its folder could not be made ready.
pub type AccountEnv = Box<dyn Fn(&str) -> Result<Environment, String>>;

pub struct ToolsDeps {
    /// Claude Code's executable; None when there is none
    pub claude: Box<dyn Fn() -> Option<String>>,
    /// what a process on this account gets (CLAUDE_CONFIG_DIR made ready with the main one's servers)
    pub env: AccountEnv,
    pub accounts: Box<dyn Fn() -> Vec<String>>,
    /// the main account's .claude.json
    pub file: PathBuf,
    /// an empty folder of Snowkite's: no project's servers, no trust to give
    pub folder: PathBuf,
    pub changed: Box<dyn Fn(ClaudeServers)>,
    /// a server is gone from the user's configuration
    pub removed: Box<dyn Fn(&str)>,
    pub run: Runner,
    /// epoch ms
    pub now: Box<dyn Fn() -> i64>,
}

#[derive(Default)]
struct Known {
    on: Option<ToolOnAccount>,
    at: i64,
}

#[derive(Default)]
struct State {
    /// what was last read, by server and account
    known: HashMap<(String, String), Known>,
    signing: HashMap<(String, String), Rc<Notify>>,
    working: Vec<String>,
}

pub struct Tools {
    this: Weak<Tools>,
    deps: ToolsDeps,
    state: RefCell<State>,
    /// the changes to the configuration, one after the other
    changes: Mutex<()>,
    checks: Semaphore,
    stopped: Cell<bool>,
}

fn on(status: ToolStatus) -> ToolOnAccount {
    ToolOnAccount { status: Some(status), busy: None, problem: None }
}

fn key(name: &str, account: &str) -> (String, String) {
    (name.to_owned(), account.to_owned())
}

impl Tools {
    pub fn new(deps: ToolsDeps) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            deps,
            state: RefCell::default(),
            changes: Mutex::new(()),
            checks: Semaphore::new(CHECKS_AT_ONCE),
            stopped: Cell::default(),
        })
    }

    pub fn state(&self) -> ClaudeServers {
        let accounts = (self.deps.accounts)();
        let mut servers = read_servers(&self.deps.file);
        let state = self.state.borrow();
        for server in &mut servers {
            for account in &accounts {
                let shown = match server.kind == ToolServerKind::Remote {
                    true => state.known.get(&key(&server.name, account)).and_then(|known| known.on.clone()).unwrap_or_else(|| on(ToolStatus::Checking)),
                    false => ToolOnAccount { status: None, busy: None, problem: None },
                };
                server.accounts.insert(account.clone(), shown);
            }
        }
        ClaudeServers { servers, working: state.working.clone() }
    }

    /// Reads the servers, and how each stands on each account when that was not read just before (or `again`).
    pub async fn refresh(&self, again: bool) {
        let accounts = (self.deps.accounts)();
        let servers = read_servers(&self.deps.file);
        let now = (self.deps.now)();
        let mut due = Vec::new();
        {
            let mut state = self.state.borrow_mut();
            state.known.retain(|(name, _), _| servers.iter().any(|server| server.name == *name));
            for server in servers.iter().filter(|server| server.kind == ToolServerKind::Remote) {
                for account in &accounts {
                    let known = state.known.get(&key(&server.name, account));
                    let busy = known.and_then(|known| known.on.as_ref()).is_some_and(|on| on.busy.is_some());
                    if !busy && (again || known.is_none_or(|known| now - known.at >= FRESH_MS)) {
                        due.push((server.name.clone(), account.clone()));
                    }
                }
            }
        }
        self.tell();
        join_all(due.iter().map(|(name, account)| self.check(name, account))).await;
    }

    /// Adds a server at its address: the catalogue's under its own name, or the next one free. Gives the name, or why not.
    pub async fn add(&self, asked: Ask<'_>) -> Result<String, String> {
        let tool = match asked {
            Ask::Tool(id) => catalog_tool(id),
            Ask::Server { .. } => None,
        };
        let (given, url) = match asked {
            Ask::Server { name, url } => (name, url),
            Ask::Tool(_) => tool.and_then(|tool| Some((tool.id, tool.url?))).ok_or_else(|| st().tools.unknown.to_owned())?,
        };
        self.change(tool.map_or(given, |tool| tool.id), async {
            let servers = read_servers(&self.deps.file);
            if let Some(there) = tool.and_then(|tool| servers.iter().find(|server| server.tool.as_deref() == Some(tool.id))) {
                return Ok(there.name.clone());
            }
            let names = definitions(&self.deps.file);
            let taken = |name: &str| is_own_server(name) || names.contains_key(name);
            let mut name = given.to_owned();
            let mut copy = 2;
            while tool.is_some() && taken(&name) {
                name = format!("{given}-{copy}");
                copy += 1;
            }
            if taken(&name) {
                return Err((st().tools.taken)(&name));
            }
            self.must(&["add", "--transport", "http", "--scope", "user", "--", &name, url]).await?;
            let tools = self.rc();
            spawn_local(async move { tools.refresh(false).await });
            Ok(name)
        })
        .await
    }

    /// Signs every account out of it, then removes it.
    pub async fn remove(&self, name: &str) -> Result<(), String> {
        let Some(server) = self.find(name) else { return Ok(()) };
        let accounts = (self.deps.accounts)();
        for account in &accounts {
            self.cancel(name, account);
        }
        self.change(name, async {
            if server.kind == ToolServerKind::Remote && !server.keyed {
                let logout = ["logout", "--", name];
                join_all(accounts.iter().map(|account| self.claude(&logout, account, CHANGE_TIMEOUT, false))).await;
            }
            self.must(&["remove", "--scope", "user", "--", name]).await?;
            self.state.borrow_mut().known.retain(|(known, _), _| known != name);
            (self.deps.removed)(name);
            Ok(())
        })
        .await
    }

    /// Opens the browser for `account` to sign in to the server, and waits for it to come back.
    pub async fn login(&self, name: &str, account: &str) {
        if !self.signable(name, account) || self.stopped.get() {
            return;
        }
        let stop = Rc::new(Notify::new());
        self.state.borrow_mut().signing.insert(key(name, account), stop.clone());
        self.set(name, account, ToolOnAccount { busy: Some(ToolBusy::Login), ..on(ToolStatus::SignedOut) });
        let login = ["login", "--", name];
        let done = tokio::select! {
            done = self.claude(&login, account, LOGIN_TIMEOUT, true) => Some(done),
            () = stop.notified() => None,
        };
        self.state.borrow_mut().signing.remove(&key(name, account));
        let status = self.read(name, account).await;
        // called off by the user: nothing to say
        let problem = done.filter(|_| status != ToolStatus::Connected).map(|done| match done.ended {
            Some(Ended::TimedOut) => ToolProblem::TimedOut,
            Some(Ended::NoTerminal) => ToolProblem::NoTerminal,
            None => ToolProblem::Refused,
        });
        self.set(name, account, ToolOnAccount { problem, ..on(status) });
    }

    /// Stops waiting for a sign-in the browser never finished.
    pub fn cancel(&self, name: &str, account: &str) {
        if let Some(stop) = self.state.borrow().signing.get(&key(name, account)) {
            stop.notify_one();
        }
    }

    pub async fn logout(&self, name: &str, account: &str) {
        if !self.signable(name, account) {
            return;
        }
        self.set(name, account, ToolOnAccount { busy: Some(ToolBusy::Logout), ..on(ToolStatus::Connected) });
        self.claude(&["logout", "--", name], account, CHANGE_TIMEOUT, false).await;
        let status = self.read(name, account).await;
        let problem = (status == ToolStatus::Connected).then_some(ToolProblem::NoSignIn);
        self.set(name, account, ToolOnAccount { problem, ..on(status) });
    }

    pub fn stop(&self) {
        self.stopped.set(true);
        for stop in self.state.borrow().signing.values() {
            stop.notify_one();
        }
    }

    /// Tells the page which servers there are and what is known of each, reading none again.
    pub fn tell(&self) {
        (self.deps.changed)(self.state());
    }

    fn rc(&self) -> Rc<Self> {
        self.this.upgrade().expect("a method of one still held")
    }

    fn find(&self, name: &str) -> Option<ToolServer> {
        read_servers(&self.deps.file).into_iter().find(|server| server.name == name)
    }

    fn signable(&self, name: &str, account: &str) -> bool {
        let server = self.find(name);
        let busy = self.state.borrow().known.get(&key(name, account)).and_then(|known| known.on.as_ref()).is_some_and(|on| on.busy.is_some());
        server.is_some_and(|server| server.kind == ToolServerKind::Remote && !server.keyed) && (self.deps.accounts)().iter().any(|each| each == account) && !busy
    }

    async fn change<T>(&self, label: &str, act: impl Future<Output = T>) -> T {
        {
            let mut state = self.state.borrow_mut();
            if !state.working.iter().any(|each| each == label) {
                state.working.push(label.to_owned());
            }
        }
        self.tell();
        let turn = self.changes.lock().await;
        let acted = act.await;
        drop(turn);
        self.state.borrow_mut().working.retain(|each| each != label);
        self.tell();
        acted
    }

    async fn must(&self, args: &[&str]) -> Result<(), String> {
        let done = self.claude(args, "", CHANGE_TIMEOUT, false).await;
        if done.code == 0 { Ok(()) } else { Err(reason_of(&done)) }
    }

    async fn claude(&self, args: &[&str], account: &str, limit: Duration, terminal: bool) -> ToolRun {
        let said = |stderr: String| ToolRun { stderr, ..nothing(-1, None) };
        let Some(file) = (self.deps.claude)() else { return said(st().sessions.claude_missing.to_owned()) };
        let mut folder = std::fs::DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        if let Err(error) = folder.create(&self.deps.folder) {
            return said(error.to_string());
        }
        let env = match (self.deps.env)(account) {
            Ok(env) => env,
            Err(error) => return said(error),
        };
        let args = std::iter::once("mcp").chain(args.iter().copied()).map(str::to_owned).collect();
        (self.deps.run)(RunAsk { file, args, env, cwd: self.deps.folder.clone(), limit, terminal }).await
    }

    async fn read(&self, name: &str, account: &str) -> ToolStatus {
        let said = self.claude(&["get", "--", name], account, STATUS_TIMEOUT, false).await;
        read_status(&said.stdout).unwrap_or(ToolStatus::Failed)
    }

    async fn check(&self, name: &str, account: &str) {
        let Ok(_turn) = self.checks.acquire().await else { return };
        let status = self.read(name, account).await;
        let busy = self.state.borrow().known.get(&key(name, account)).and_then(|known| known.on.as_ref()).is_some_and(|on| on.busy.is_some());
        if !busy {
            self.set(name, account, on(status));
        }
    }

    fn set(&self, name: &str, account: &str, shown: ToolOnAccount) {
        let known = Known { on: Some(shown), at: (self.deps.now)() };
        self.state.borrow_mut().known.insert(key(name, account), known);
        self.tell();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashSet;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::Duration;

    use futures_util::FutureExt;
    use serde_json::{Value, json};
    use shared::types::{ToolOnAccount, ToolProblem, ToolStatus};
    use tokio::task::{spawn_local, yield_now};

    use super::*;
    use crate::tools::connections::Ask;
    use crate::tools::connections::tests::{local, until};

    const SECRET: &str = "sk-very-secret";

    fn printed(status: &str) -> String {
        format!(
            "linear:\n  Scope: User config (available in all your projects)\n  Status: {status}\n  Type: http\n  URL: https://mcp.linear.app/mcp?key={SECRET}\n  Headers:\n    Authorization: Bearer {SECRET}\n    X-Note: \n  Status: ✔ Connected\n"
        )
    }

    #[test]
    fn reads_the_status_line_of_claude_code_and_only_the_first() {
        assert_eq!(read_status(&printed("✔ Connected")), Some(ToolStatus::Connected));
        assert_eq!(read_status(&printed("! Needs authentication")), Some(ToolStatus::SignedOut));
        assert_eq!(read_status(&printed("✘ Failed to connect")), Some(ToolStatus::Failed));
        assert_eq!(read_status("No MCP server named \"nope\". Configured servers: a"), None);
        assert_eq!(read_status(&printed("⏸ Pending approval")), None, "never taken for connected");
    }

    /// What `claude mcp login` does in a test.
    #[derive(Clone, Copy, Default)]
    enum Login {
        #[default]
        Yes,
        Denied,
        TimesOut,
        Waits,
    }

    #[derive(Default)]
    struct Fake {
        signed: RefCell<HashSet<String>>,
        calls: RefCell<Vec<Vec<String>>>,
        states: RefCell<Vec<ClaudeServers>>,
        removed: RefCell<Vec<String>>,
        login: Cell<Login>,
        running: Cell<usize>,
        most: Cell<usize>,
    }

    struct World {
        tools: Rc<Tools>,
        fake: Rc<Fake>,
        file: PathBuf,
        _folder: tempfile::TempDir,
    }

    impl World {
        fn on(&self, server: &str, account: &str) -> Option<ToolOnAccount> {
            self.tools.state().servers.into_iter().find(|each| each.name == server)?.accounts.get(account).cloned()
        }

        fn status(&self, server: &str, account: &str) -> Option<ToolStatus> {
            self.on(server, account)?.status
        }

        fn servers(&self) -> Value {
            serde_json::from_str::<Value>(&std::fs::read_to_string(&self.file).unwrap()).unwrap()["mcpServers"].clone()
        }
    }

    /// A `claude mcp` over a real .claude.json.
    fn world(servers: Value) -> World {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(".claude.json");
        let save =
            |file: &PathBuf, servers: &Value| std::fs::write(file, json!({ "mcpServers": servers, "oauthAccount": { "emailAddress": "lea@example.com" } }).to_string()).unwrap();
        save(&file, &servers);
        let fake = Rc::new(Fake::default());
        let (runs, on, told, gone) = (fake.clone(), file.clone(), fake.clone(), fake.clone());
        let run: Runner = Box::new(move |ask| {
            let (fake, file) = (runs.clone(), on.clone());
            async move {
                fake.calls.borrow_mut().push(ask.args.clone());
                let action = ask.args[1].as_str();
                let server = ask.args.iter().position(|arg| arg == "--").map_or(String::new(), |at| ask.args[at + 1].clone());
                let account = ask.env.get("ACCOUNT").cloned().unwrap_or_default();
                fake.running.set(fake.running.get() + 1);
                fake.most.set(fake.most.get().max(fake.running.get()));
                yield_now().await;
                fake.running.set(fake.running.get() - 1);
                let mut known = serde_json::from_str::<Value>(&std::fs::read_to_string(&file).unwrap()).unwrap()["mcpServers"].clone();
                let held = format!("{server} {account}");
                let done = |code, stdout: String, stderr: String| ToolRun { code, stdout, stderr, ended: None };
                match action {
                    "get" => done(0, printed(if fake.signed.borrow().contains(&held) { "✔ Connected" } else { "! Needs authentication" }), String::new()),
                    "add" => {
                        known[&server] = json!({ "type": "http", "url": ask.args.last().unwrap() });
                        save(&file, &known);
                        done(0, String::new(), String::new())
                    }
                    "remove" => {
                        let gone = known.as_object_mut().unwrap().remove(&server);
                        save(&file, &known);
                        match gone {
                            Some(_) => done(0, String::new(), String::new()),
                            None => done(1, String::new(), format!("No MCP server at https://x.com/?k={SECRET}")),
                        }
                    }
                    "logout" => {
                        fake.signed.borrow_mut().remove(&held);
                        done(0, String::new(), String::new())
                    }
                    _ => match fake.login.get() {
                        Login::Yes => {
                            fake.signed.borrow_mut().insert(held);
                            done(0, String::new(), String::new())
                        }
                        Login::Denied => done(1, String::new(), "denied".to_owned()),
                        Login::TimesOut => ToolRun { ended: Some(Ended::TimedOut), ..done(-1, String::new(), String::new()) },
                        Login::Waits => futures_util::future::pending().await,
                    },
                }
            }
            .boxed_local()
        });
        let tools = Tools::new(ToolsDeps {
            claude: Box::new(|| Some("/bin/claude".to_owned())),
            env: Box::new(|account| Ok([("ACCOUNT".to_owned(), account.to_owned())].into_iter().collect())),
            accounts: Box::new(|| vec![String::new(), "work".to_owned()]),
            file: file.clone(),
            folder: folder.path().join("empty"),
            changed: Box::new(move |state| told.states.borrow_mut().push(state)),
            removed: Box::new(move |name| gone.removed.borrow_mut().push(name.to_owned())),
            run,
            now: Box::new(crate::base::now_ms),
        });
        World { tools, fake, file, _folder: folder }
    }

    fn linear() -> Value {
        json!({ "linear": { "type": "http", "url": "https://mcp.linear.app/mcp" } })
    }

    #[tokio::test]
    async fn lists_the_users_servers_by_name_alone() {
        local(async {
            let all = world(json!({
                "linear": { "type": "http", "url": "https://mcp.linear.app/mcp" },
                "my-db": { "command": "npx", "args": ["db", "--key", SECRET], "env": { "DB_KEY": SECRET } },
                "keyed": { "type": "http", "url": format!("https://api.example.com/{SECRET}"), "headers": { "Authorization": format!("Bearer {SECRET}") } },
                "playwright": { "command": "npx" }, "open-space": { "type": "http", "url": "http://127.0.0.1:1/mcp" }, "bad name": { "command": "x" },
            }));
            all.tools.refresh(false).await;
            let rows: Vec<_> =
                all.tools.state().servers.into_iter().map(|server| (server.name, server.tool, server.keyed, server.accounts.get("").map(|on| on.status.is_none()))).collect();
            let row = |name: &str, tool: Option<&str>, keyed, local| (name.to_owned(), tool.map(str::to_owned), keyed, Some(local));
            assert_eq!(rows, [row("linear", Some("linear"), false, false), row("my-db", None, false, true), row("keyed", None, true, false)]);
            let told = format!("{:?}", all.fake.states.borrow());
            assert!(!told.contains(SECRET) && !told.contains("example.com"), "{told}");
            assert!(read_servers(&all.file.with_file_name("missing.json")).is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn asks_how_they_stand_account_by_account_a_few_at_once_never_a_command_of_this_computer() {
        local(async {
            let mut servers = linear();
            for at in 0..6 {
                servers[format!("s{at}")] = json!({ "type": "http", "url": format!("https://s{at}.example.com") });
            }
            servers["local"] = json!({ "command": "npx" });
            let all = world(servers);
            all.fake.signed.borrow_mut().insert("linear work".to_owned());
            all.tools.refresh(false).await;
            assert_eq!([all.status("linear", ""), all.status("linear", "work"), all.status("local", "")], [Some(ToolStatus::SignedOut), Some(ToolStatus::Connected), None]);
            assert!(all.fake.calls.borrow().iter().all(|args| args[0] == "mcp" && args[1] == "get" && args.last().unwrap() != "local"));
            assert_eq!(all.fake.most.get(), 4);
            let before = all.fake.calls.borrow().len();
            all.tools.refresh(false).await;
            assert_eq!(all.fake.calls.borrow().len(), before, "read just before: not read again");
            all.tools.refresh(true).await;
            assert_eq!(all.fake.calls.borrow().len(), before * 2);
        })
        .await;
    }

    #[tokio::test]
    async fn adds_each_once_behind_two_dashes_so_that_no_name_is_taken_for_an_option() {
        local(async {
            let all = world(json!({ "notion": { "command": "npx" } }));
            let add = async |asked| all.tools.add(asked).await;
            assert_eq!(add(Ask::Tool("linear")).await.unwrap(), "linear");
            assert_eq!(add(Ask::Tool("linear")).await.unwrap(), "linear", "already there");
            let added: Vec<_> = all.fake.calls.borrow().iter().filter(|args| args[1] == "add").cloned().collect();
            assert_eq!(added, [["mcp", "add", "--transport", "http", "--scope", "user", "--", "linear", "https://mcp.linear.app/mcp"]]);
            assert_eq!(add(Ask::Tool("notion")).await.unwrap(), "notion-2", "another server has its name");
            assert!(add(Ask::Server { name: "linear", url: "https://x.com" }).await.unwrap_err().contains("linear"));
            assert!(add(Ask::Server { name: "open-space", url: "https://x.com" }).await.is_err());
            assert!(add(Ask::Tool("github")).await.is_err(), "reached through gh");
            let names: Vec<String> = all.servers().as_object().unwrap().keys().cloned().collect();
            assert_eq!(names, ["notion", "linear", "notion-2"]);
            assert!(all.tools.state().working.is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn signs_one_account_in_and_out_and_leaves_the_other_as_it_is() {
        local(async {
            let all = world(linear());
            all.tools.refresh(false).await;
            all.tools.login("linear", "work").await;
            assert_eq!([all.status("linear", ""), all.status("linear", "work")], [Some(ToolStatus::SignedOut), Some(ToolStatus::Connected)]);
            assert!(all.fake.states.borrow().iter().any(|state| state.servers[0].accounts.get("work").is_some_and(|on| on.busy.is_some())));
            all.tools.logout("linear", "work").await;
            assert_eq!(all.status("linear", "work"), Some(ToolStatus::SignedOut));
            let before = all.fake.calls.borrow().len();
            all.tools.login("linear", "nobody").await;
            all.tools.login("nope", "").await;
            assert_eq!(all.fake.calls.borrow().len(), before);
        })
        .await;
    }

    #[tokio::test]
    async fn says_why_a_sign_in_did_not_go_through_but_nothing_when_the_user_called_it_off() {
        local(async {
            let all = world(linear());
            let problem = || all.on("linear", "").and_then(|on| on.problem);
            all.fake.login.set(Login::Denied);
            all.tools.login("linear", "").await;
            assert_eq!(problem(), Some(ToolProblem::Refused));
            all.fake.login.set(Login::TimesOut);
            all.tools.login("linear", "").await;
            assert_eq!(problem(), Some(ToolProblem::TimedOut));
            all.fake.login.set(Login::Waits);
            let (tools, before) = (all.tools.clone(), all.fake.calls.borrow().len());
            let waiting = spawn_local(async move { tools.login("linear", "").await });
            until(|| all.fake.calls.borrow().len() > before).await;
            all.tools.cancel("linear", "");
            tokio::time::timeout(Duration::from_secs(5), waiting).await.unwrap().unwrap();
            assert_eq!(all.on("linear", "").map(|on| (on.status, on.problem)), Some((Some(ToolStatus::SignedOut), None)));
        })
        .await;
    }

    #[tokio::test]
    async fn signs_every_account_out_then_removes_it() {
        local(async {
            let all = world(linear());
            all.fake.signed.borrow_mut().extend(["linear ".to_owned(), "linear work".to_owned()]);
            for name in ["linear", "linear", "open-space"] {
                all.tools.remove(name).await.unwrap();
            }
            assert!(all.fake.signed.borrow().is_empty());
            assert!(all.tools.state().servers.is_empty());
            assert_eq!(*all.fake.removed.borrow(), ["linear"]);
            assert_eq!(all.fake.calls.borrow().last().unwrap(), &["mcp", "remove", "--scope", "user", "--", "linear"]);
        })
        .await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn runs_claude_outside_and_inside_a_terminal_and_stops_it_when_given_up() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let env: crate::base::environment::Environment = [("PATH".to_owned(), "/usr/bin:/bin".to_owned())].into_iter().collect();
            let run = run_claude();
            let ask = |script: &str, terminal, limit| RunAsk {
                file: "/bin/sh".to_owned(),
                args: vec!["-c".to_owned(), script.to_owned()],
                env: env.clone(),
                cwd: folder.path().to_owned(),
                limit,
                terminal,
            };
            let long = Duration::from_secs(20);
            let done = run(ask("echo out; echo err >&2; exit 3", false, long)).await;
            assert_eq!((done.code, done.stdout.as_str(), done.stderr.as_str(), done.ended), (3, "out\n", "err\n", None));
            let done = run(ask("test -t 0 && test -t 1 && test \"$TERM\" = xterm-256color", true, long)).await;
            assert_eq!((done.code, done.ended), (0, None), "it runs in a terminal");
            for terminal in [false, true] {
                let done = run(ask("sleep 30", terminal, Duration::from_millis(200))).await;
                assert_eq!(done.ended, Some(Ended::TimedOut), "terminal: {terminal}");
                // given up by its caller: the program does not go on
                let pid = folder.path().join(format!("pid-{terminal}"));
                let script = format!("echo $$ > {}; exec sleep 30", pid.display());
                let running = spawn_local(run(ask(&script, terminal, long)));
                until(|| std::fs::read_to_string(&pid).is_ok_and(|text| text.ends_with('\n'))).await;
                running.abort();
                let pid: libc::pid_t = std::fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
                // SAFETY: signal 0 only asks whether it is there
                until(|| unsafe { libc::kill(pid, 0) } != 0).await;
            }
        })
        .await;
    }
}
