//! A delegated run on an ACP agent, and how the agents' programs are found (run.ts). `findAddedAgent`, `findCatalog` and
//! `unshimmed` of that file are in `agents::session::added`.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use agent_client_protocol_schema::v1::{ContentBlock, TextContent, ToolCallUpdate, ToolCallUpdateFields, ToolKind};
use futures_util::future::join_all;
use serde_json::Value;
use shared::accounts::providers::BUILT_IN_CLIS;
use shared::types::{ImageFailureCause, PermissionMode, ToolOutput, WorkerCli, WorkerKind};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::{AbortHandle, spawn_local};

use super::git::{PLAIN_DIFF, is_git_ref, worker_git};
use crate::agents::acp::AcpError;
use crate::agents::acp::agent::{AcpAgent, AcpHost, AgentSetup, Call, ClientInfo, OpenOptions, SignIn};
use crate::agents::acp::calls::{call_paths, inside_folder, writes};
use crate::agents::acp::options::{current_mode, offered_modes, pick_mode};
use crate::agents::acp::pictures::{PICTURE_WAIT, PictureRef, resolve_pictures, text_pictures};
use crate::agents::acp::transport::{Transport, spawn_transport};
use crate::agents::acp::types::{WorkerDriver, WorkerEvent, WorkerRun, WorkerRunOptions, WorkerScope};
use crate::agents::session::added::unshimmed;
use crate::agents::session::{is_quota_error, touches_key_file};
use crate::agents::specs::agents::{AgentLaunch, AgentSpec, Binary, Images, LaunchTools, forbidden_mode, spec_of};
use crate::agents::specs::labels::agent_label;
use crate::base::environment::Environment;
use crate::base::text;
use crate::claude::stream::actions::tool_output;
use crate::git::changes::run::run as run_program;
use crate::i18n::st;

pub const WORKER_TIMEOUT: Duration = Duration::from_secs(30 * 60);
pub const REVIEW_DIFF_MAX: usize = 200_000;

const VERSION_TIMEOUT: Duration = Duration::from_secs(5);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(20);
const PICTURE_EVERY: Duration = Duration::from_secs(1);
/// what a program may print when asked its version
const VERSION_MAX: u64 = 1024 * 1024;

/// The events of one run: nothing is added after its end.
#[derive(Clone)]
pub struct EventQueue {
    events: UnboundedSender<WorkerEvent>,
    ended: Rc<Cell<bool>>,
}

impl EventQueue {
    pub fn new() -> (Self, UnboundedReceiver<WorkerEvent>) {
        let (events, heard) = unbounded_channel();
        (Self { events, ended: Rc::default() }, heard)
    }

    pub fn push(&self, event: WorkerEvent) {
        if self.ended.get() {
            return;
        }
        self.ended.set(matches!(event, WorkerEvent::End { .. }));
        // nobody listens any more: there is nothing to tell
        let _ = self.events.send(event);
    }
}

/// What `file --version` prints, when it ends well.
async fn version_of(file: &Path) -> Option<String> {
    let ran = run_program(&file.to_string_lossy(), &["--version".to_owned()], None, &[], VERSION_TIMEOUT, VERSION_MAX).await;
    (ran.code == 0).then(|| text::trim(&ran.stdout).to_owned())
}

async fn answers_version(file: &Path) -> bool {
    file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("cmd")) || version_of(file).await.is_some_and(|said| !said.is_empty())
}

pub const NODE_MIN: u32 = 18;
/// Where Homebrew and the installers put programs, searched after the PATH. None in the unit tests, which would find the
/// Node of whoever runs them.
const USUAL_FOLDERS: &[&str] = if cfg!(any(test, feature = "testing")) { &[] } else { &["/opt/homebrew/bin", "/usr/local/bin"] };
const NODE_NAME: &str = if cfg!(windows) { "node.exe" } else { "node" };

async fn recent_node(file: &Path, min: u32) -> bool {
    let major = |said: String| said.strip_prefix('v').and_then(|rest| rest.split_once('.')).and_then(|(major, _)| major.parse::<u32>().ok());
    version_of(file).await.and_then(major).is_some_and(|major| major >= min)
}

/// Where a version manager installs its versions, and where `node` is inside one.
fn version_folders(home: &Path) -> [(PathBuf, &'static str); 6] {
    let fnm = "installation/bin";
    [
        (home.join(".nvm/versions/node"), "bin"),
        (home.join(".local/share/fnm/node-versions"), fnm),
        (home.join("Library/Application Support/fnm/node-versions"), fnm),
        (home.join(".volta/tools/image/node"), "bin"),
        (home.join(".asdf/installs/nodejs"), "bin"),
        (home.join(".local/share/mise/installs/node"), "bin"),
    ]
}

/// `20.19.4` or `v20.19.4` as numbers.
fn version_numbers(name: &str) -> Option<[u64; 3]> {
    let mut parts = name.strip_prefix('v').unwrap_or(name).split('.');
    let mut number = || parts.next().filter(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))?.parse().ok();
    let numbers = [number()?, number()?, number()?];
    parts.next().is_none().then_some(numbers)
}

/// The folders of `PATH` (`Path` under Windows).
fn path_folders(env: &Environment) -> impl Iterator<Item = PathBuf> {
    let search = env.get("PATH").or_else(|| env.get("Path")).map(String::as_str).unwrap_or_default();
    std::env::split_paths(search).collect::<Vec<_>>().into_iter()
}

/// A recent Node of this computer: the one of the PATH (or of the usual folders, or `system`'s), else the newest a version
/// manager installed. None is shipped nor fetched.
pub async fn find_node(env: &Environment, home: &Path, system: &[PathBuf]) -> Option<PathBuf> {
    find_node_at_least(env, home, system, NODE_MIN).await
}

/// [`find_node`] for what needs a later major than the rest.
pub async fn find_node_at_least(env: &Environment, home: &Path, system: &[PathBuf], min: u32) -> Option<PathBuf> {
    let usual = USUAL_FOLDERS.iter().map(PathBuf::from);
    let on_path = path_folders(env).chain(system.iter().cloned()).chain(usual).filter(|folder| folder.has_root()).map(|folder| folder.join(NODE_NAME));
    let mut installed: Vec<([u64; 3], PathBuf)> = version_folders(home)
        .into_iter()
        .flat_map(|(folder, bin)| {
            let versions = fs::read_dir(&folder).into_iter().flatten().flatten();
            versions.filter_map(move |version| {
                let numbers = version_numbers(&version.file_name().to_string_lossy())?;
                Some((numbers, version.path().join(bin).join(NODE_NAME)))
            })
        })
        .collect();
    installed.sort_by_key(|(numbers, _)| Reverse(*numbers));
    let mut tried = HashSet::new();
    for file in on_path.chain(installed.into_iter().map(|(_, file)| file)) {
        if tried.insert(file.clone()) && file.exists() && recent_node(&file, min).await {
            return Some(file);
        }
    }
    None
}

/// An agent's program: on the PATH, else where it installs itself; with `verify`, one that says its version.
pub async fn find_cli(binary: Binary, env: &Environment, verify: bool) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { binary.windows } else { &[binary.name] };
    let home = std::env::home_dir().unwrap_or_default();
    let usual = USUAL_FOLDERS.iter().map(PathBuf::from);
    let folders = path_folders(env).chain(binary.home_folders.iter().map(|folder| home.join(folder))).chain(usual);
    let mut tried = HashSet::new();
    for candidate in folders.filter(|folder| folder.has_root()).flat_map(|folder| names.iter().map(move |name| folder.join(name))) {
        if tried.insert(candidate.clone()) && candidate.exists() && (!verify || answers_version(&candidate).await) {
            return Some(candidate);
        }
    }
    None
}

/// Where each agent found on this computer is launched from, by the registry (agents/specs), in their usual order.
pub async fn find_agents(tools: LaunchTools<'_>, env: &Environment) -> Vec<(WorkerCli, AgentLaunch)> {
    let found = join_all(BUILT_IN_CLIS.map(async |cli| {
        let spec = spec_of(cli);
        let file = find_cli(spec.binary, env, true).await?;
        let launch = spec.launch(&file.to_string_lossy(), tools, env)?;
        Some((cli.to_owned(), unshimmed(launch, cfg!(windows))))
    }));
    found.await.into_iter().flatten().collect()
}

/// The adapter of Codex that Snowkite ships, a script of Node; in the app, beside its archive.
pub fn codex_acp_script(root: &Path) -> Option<PathBuf> {
    let candidates = [root.join("codex-acp.mjs"), root.join("node_modules/@agentclientprotocol/codex-acp/dist/index.js")];
    let unpacked = |file: PathBuf| {
        let said = file.to_string_lossy();
        match ["app.asar/", "app.asar\\"].iter().filter_map(|packed| said.find(packed)).min() {
            Some(at) => PathBuf::from(format!("{}app.asar.unpacked{}", &said[..at], &said[at + "app.asar".len()..])),
            None => file,
        }
    };
    candidates.into_iter().map(unpacked).find(|file| file.exists())
}

/// What a run of this kind lets its agent do without asking anyone: read and search, and for a task write inside its folder.
pub fn allows(kind: &WorkerKind, cwd: &Path, call: &ToolCallUpdate) -> bool {
    let Some(asked) = call.fields.kind else { return false };
    if matches!(asked, ToolKind::Read | ToolKind::Search | ToolKind::Think) {
        return true;
    }
    if *kind != WorkerKind::Task || !writes(asked) {
        return false;
    }
    let paths = call_paths(&call.fields);
    !paths.is_empty() && paths.iter().all(|file| inside_folder(cwd, file))
}

fn scope_label(scope: &WorkerScope) -> String {
    let words = &st().workers.scope;
    match scope {
        WorkerScope::Base(base) => (words.base)(base),
        WorkerScope::Commit(commit) => (words.commit)(commit),
        WorkerScope::Uncommitted => words.uncommitted.to_owned(),
    }
}

pub fn review_prompt(task: &str, scope: &WorkerScope, diff: &str) -> String {
    let words = &st().workers;
    let length = text::len(diff);
    let shown = if length > REVIEW_DIFF_MAX {
        format!("{}\n{}", text::slice(diff, 0, Some(REVIEW_DIFF_MAX as i64)), (words.diff_cut)(REVIEW_DIFF_MAX as f64, length as f64))
    } else {
        diff.to_owned()
    };
    (words.review_prompt)(task, &scope_label(scope), &shown)
}

fn read_start(file: &Path, size: u64) -> io::Result<Vec<u8>> {
    let mut start = Vec::new();
    fs::File::open(file)?.take(size).read_to_end(&mut start)?;
    Ok(start)
}

/// An untracked file as a "new file" diff block; links are left out, so nothing outside the folder is read.
fn untracked_block(cwd: &Path, name: &str, room: usize) -> io::Result<Option<String>> {
    let file = cwd.join(name);
    let stats = fs::symlink_metadata(&file)?;
    if !stats.is_file() {
        return Ok(None);
    }
    let header = format!("diff --git a/{name} b/{name}\nnew file mode 100644\n");
    let content = read_start(&file, stats.len().min(room as u64))?;
    if content.contains(&0) {
        return Ok(Some(format!("{header}Binary files /dev/null and b/{name} differ\n")));
    }
    let said = String::from_utf8_lossy(&content);
    let mut lines: Vec<&str> = said.split('\n').collect();
    lines.pop_if(|last| last.is_empty());
    let added: String = lines.iter().map(|line| format!("+{line}\n")).collect();
    Ok(Some(format!("{header}--- /dev/null\n+++ b/{name}\n@@ -0,0 +1,{} @@\n{added}", lines.len())))
}

async fn uncommitted_diff(cwd: &Path) -> Result<String, String> {
    let has_commit = worker_git(cwd, &["rev-parse", "--verify", "--quiet", "HEAD"]).await.is_ok();
    let mut diff = if has_commit { worker_git(cwd, &[["diff"].as_slice(), &PLAIN_DIFF, &["HEAD"]].concat()).await? } else { String::new() };
    let untracked = worker_git(cwd, &["ls-files", "--others", "--exclude-standard", "-z"]).await?;
    let mut length = text::len(&diff);
    for name in untracked.split('\0').filter(|name| !name.is_empty()) {
        if length >= REVIEW_DIFF_MAX {
            break;
        }
        if let Some(block) = untracked_block(cwd, name, REVIEW_DIFF_MAX - length + 1).map_err(|error| error.to_string())? {
            length += text::len(&block);
            diff.push_str(&block);
        }
    }
    Ok(diff)
}

/// What a review covers, as a diff: the uncommitted work with its untracked files, a branch against its base, or a commit.
pub async fn scope_diff(cwd: &Path, scope: &WorkerScope) -> Result<String, String> {
    let checked = |name: &str| if is_git_ref(name) { Ok(()) } else { Err(format!("invalid git ref: {name}")) };
    match scope {
        WorkerScope::Base(base) => {
            checked(base)?;
            worker_git(cwd, &[["diff"].as_slice(), &PLAIN_DIFF, &[&format!("{base}...HEAD")]].concat()).await
        }
        WorkerScope::Commit(commit) => {
            checked(commit)?;
            worker_git(cwd, &[["show"].as_slice(), &PLAIN_DIFF, &[commit]].concat()).await
        }
        WorkerScope::Uncommitted => uncommitted_diff(cwd).await,
    }
}

/// Starts the agent's process in a folder; a test gives one of its own.
pub type TransportOf = Rc<dyn Fn(&Path) -> Transport>;

pub struct AcpDriverOptions {
    pub spec: AgentSpec,
    pub launch: AgentLaunch,
    pub client: ClientInfo,
    pub on_sign_in: Option<Rc<dyn Fn(SignIn)>>,
    pub transport: Option<TransportOf>,
    /// [`WORKER_TIMEOUT`] when none
    pub timeout: Option<Duration>,
    /// Snowkite's key files: a call that names one ends the run, nothing of it reported
    pub hidden: Vec<String>,
}

pub(super) fn transport_of(launch: &AgentLaunch, transport: Option<&TransportOf>, cwd: &Path, mode_env: Environment) -> Transport {
    if let Some(transport) = transport {
        return transport(cwd);
    }
    let mut env = launch.env.clone();
    env.extend(mode_env);
    spawn_transport(&launch.file, &launch.args, cwd, &env, &launch.masked)
}

/// A delegated review or image runs as a plan session would (nothing written), a task as a manual one (every write asked,
/// then judged by [`allows`]).
fn mode_env_of(spec: &AgentSpec, kind: &WorkerKind) -> Environment {
    match spec.images {
        // the one agent whose image runs have variables of their own
        Some(images @ Images::OpenCode) if *kind == WorkerKind::Image => images.env(&Environment::new()),
        _ => spec.mode_env(if *kind == WorkerKind::Task { &PermissionMode::Manual } else { &PermissionMode::Plan }),
    }
}

async fn prompt_of(options: &WorkerRunOptions) -> Result<String, String> {
    Ok(match options.kind {
        WorkerKind::Review => review_prompt(&options.task, &options.scope, &scope_diff(&options.cwd, &options.scope).await?),
        WorkerKind::Image => (st().workers.image_prompt)(&options.task),
        _ => options.task.clone(),
    })
}

/// An agent's program as a driver of delegated runs.
#[derive(Clone)]
pub struct AcpDriver(Rc<AcpDriverOptions>);

pub fn create_acp_driver(options: AcpDriverOptions) -> AcpDriver {
    AcpDriver(Rc::new(options))
}

impl WorkerDriver for AcpDriver {
    fn cli(&self) -> WorkerCli {
        self.0.spec.cli.clone()
    }

    /// Must be called inside a `LocalSet`.
    fn run(&self, options: WorkerRunOptions) -> WorkerRun {
        let (queue, events) = EventQueue::new();
        let folders = self.0.spec.images.map(|images| images.folders(&self.0.launch.env)).unwrap_or_default();
        let run = Rc::new(Run {
            driver: self.0.clone(),
            options,
            queue,
            folders,
            agent: RefCell::default(),
            timer: RefCell::default(),
            pictures: RefCell::default(),
            finished: Cell::default(),
            prompting: Cell::default(),
            concluding: Cell::default(),
            late: Cell::default(),
        });
        run.start_timer();
        spawn_local(run.clone().drive());
        WorkerRun { events, stop: Box::new(move || run.end(false, Some(st().workers.stopped.to_owned()), None)) }
    }
}

struct Run {
    driver: Rc<AcpDriverOptions>,
    options: WorkerRunOptions,
    queue: EventQueue,
    /// the only folders its pictures are read from
    folders: Vec<PathBuf>,
    agent: RefCell<Option<Rc<AcpAgent>>>,
    timer: RefCell<Option<AbortHandle>>,
    pictures: RefCell<Vec<PictureRef>>,
    finished: Cell<bool>,
    prompting: Cell<bool>,
    concluding: Cell<bool>,
    late: Cell<bool>,
}

impl Run {
    fn label(&self) -> String {
        agent_label(&self.driver.spec.cli)
    }

    fn agent(&self) -> Option<Rc<AcpAgent>> {
        self.agent.borrow().clone()
    }

    fn start_timer(self: &Rc<Self>) {
        let (run, limit) = (self.clone(), self.driver.timeout.unwrap_or(WORKER_TIMEOUT));
        let timer = spawn_local(async move {
            tokio::time::sleep(limit).await;
            run.late.set(true);
            let minutes = (limit.as_secs_f64() / 60.0).ceil();
            run.conclude(false, Some((st().workers.timeout)(minutes)), None).await;
        });
        *self.timer.borrow_mut() = Some(timer.abort_handle());
    }

    /// The end of the run, told once; its process is stopped with it.
    fn end(&self, ok: bool, error: Option<String>, cause: Option<ImageFailureCause>) {
        if self.finished.replace(true) {
            return;
        }
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.abort();
        }
        let agent = self.agent();
        let agent = agent.as_deref();
        self.queue.push(WorkerEvent::End {
            ok,
            text: agent.map(AcpAgent::report).unwrap_or_default(),
            error,
            cause,
            files: agent.map(AcpAgent::files).unwrap_or_default(),
            denied: agent.map(AcpAgent::denied).unwrap_or_default(),
            cost: agent.and_then(AcpAgent::cost),
        });
        if let Some(agent) = agent {
            if self.prompting.get() {
                agent.cancel();
            }
            agent.close();
        }
    }

    /// The pictures the run made so far, read and told; how many. `waits`: a file still being saved is waited for.
    async fn show_pictures(&self, waits: bool) -> usize {
        let named = self.pictures.borrow().clone();
        let stopped = || self.finished.get() || self.late.get() || !waits;
        let mut shown = 0;
        for picture in resolve_pictures(&named, &self.folders, PICTURE_WAIT, PICTURE_EVERY, stopped).await {
            if self.finished.get() {
                break;
            }
            self.queue.push(WorkerEvent::Picture { picture });
            shown += 1;
        }
        shown
    }

    /// Ends the run on its own outcome, not the user's stop nor a key file reached: an image run that made a picture
    /// succeeded, however its turn ended.
    async fn conclude(&self, ok: bool, error: Option<String>, cause: Option<ImageFailureCause>) {
        if self.concluding.replace(true) {
            return;
        }
        if self.options.kind == WorkerKind::Image && self.show_pictures(ok).await > 0 {
            self.end(true, None, None);
        } else {
            self.end(ok, error, cause);
        }
    }

    fn reaches_key(&self, call: &ToolCallUpdateFields) -> bool {
        touches_key_file(call, &self.driver.hidden, &self.options.cwd, &std::env::home_dir().unwrap_or_default())
    }

    fn signed(&self, state: SignIn) {
        if let Some(on_sign_in) = &self.driver.on_sign_in {
            on_sign_in(state);
        }
    }

    async fn drive(self: Rc<Self>) {
        match self.turn().await {
            Ok(()) => {}
            Err(AcpError::SignedOut) => {
                self.signed(SignIn::SignedOut);
                let (words, login) = (&st().workers, &self.driver.spec.login);
                let why = if login.is_empty() { (words.signed_out_own)(&self.label()) } else { (words.signed_out)(&self.label(), login) };
                self.end(false, Some(why), Some(ImageFailureCause::SignedOut));
            }
            Err(error) => {
                let cause = is_quota_error(&error).then_some(ImageFailureCause::Limit);
                self.conclude(false, Some(error.to_string()), cause).await;
            }
        }
    }

    /// The agent's process, its session, its mode and model, then one prompt. Each step looks whether the run was ended
    /// meanwhile.
    async fn turn(self: &Rc<Self>) -> Result<(), AcpError> {
        let prompt = match prompt_of(&self.options).await {
            Ok(prompt) => prompt,
            Err(why) => {
                self.conclude(false, Some(why), None).await;
                return Ok(());
            }
        };
        if self.finished.get() {
            return Ok(());
        }
        let (driver, kind) = (&*self.driver, &self.options.kind);
        let transport = transport_of(&driver.launch, driver.transport.as_ref(), &self.options.cwd, mode_env_of(&driver.spec, kind));
        let setup = AgentSetup {
            cwd: self.options.cwd.clone(),
            client: driver.client.clone(),
            images: driver.spec.images,
            usage: driver.spec.usage,
            host: Rc::new(Host(Rc::downgrade(self))),
        };
        let agent = Rc::new(AcpAgent::new(transport, setup));
        *self.agent.borrow_mut() = Some(agent.clone());
        let session = agent.open(OpenOptions::default()).await?;
        self.signed(SignIn::Ready);
        if self.finished.get() {
            return Ok(());
        }
        let offered = offered_modes(&session);
        let asks = |id: &str| {
            let said = offered.iter().find(|mode| mode.id == id);
            let (name, description) = said.map(|mode| (mode.name.as_str(), mode.description.as_str())).unwrap_or_default();
            !forbidden_mode(&driver.spec, id, name, description)
        };
        let known = driver.spec.kind_modes(kind);
        let wanted: Vec<&str> = known.iter().copied().filter(|id| asks(id)).collect();
        let picked = pick_mode(&session, &wanted);
        let forbidden = st().sessions.agent_forbidden_mode;
        // an agent Snowkite knows nothing about keeps its own default for a task; any other run that cannot take its mode does not run
        if picked.is_none() && driver.spec.lenient_modes && *kind == WorkerKind::Task {
            if let Some(own) = current_mode(&session).filter(|own| !own.is_empty() && !asks(own)) {
                self.end(false, Some(forbidden(&own)), None);
                return Ok(());
            }
        } else {
            let Some(mode) = picked.or_else(|| wanted.first().map(|&mode| mode.to_owned())) else {
                self.end(false, Some(forbidden(known.first().copied().unwrap_or(kind.as_str()))), None);
                return Ok(());
            };
            if !agent.set_mode(&session, &mode).await? {
                let words = &st().workers;
                let refused = if *kind == WorkerKind::Review { words.no_read_only } else { words.no_task_mode };
                self.end(false, Some(refused(&self.label(), &mode)), None);
                return Ok(());
            }
        }
        if let Some(model) = self.options.model.as_deref().filter(|model| !model.is_empty())
            && agent.set_model(&session, model).await?.is_none()
        {
            self.end(false, Some((st().workers.no_model_choice)(&self.label())), None);
            return Ok(());
        }
        if self.finished.get() {
            return Ok(());
        }
        self.prompting.set(true);
        let reason = agent.prompt(vec![ContentBlock::Text(TextContent::new(prompt))], false).await?;
        self.prompting.set(false);
        let ok = reason == "end_turn";
        self.conclude(ok, (!ok).then(|| (st().workers.stop_reason)(&reason)), None).await;
        Ok(())
    }
}

/// What the run hears from its agent; held weakly, or the two never end.
struct Host(Weak<Run>);

impl AcpHost for Host {
    fn activity(&self, event: WorkerEvent) {
        let Some(run) = self.0.upgrade().filter(|run| !run.finished.get()) else { return };
        if run.options.kind == WorkerKind::Image {
            match &event {
                WorkerEvent::ActDone { pictures, .. } => run.pictures.borrow_mut().extend_from_slice(pictures),
                WorkerEvent::Say { text } => {
                    let folders: Vec<String> = run.folders.iter().map(|folder| folder.to_string_lossy().into_owned()).collect();
                    run.pictures.borrow_mut().extend(text_pictures(text, &folders));
                }
                _ => {}
            }
        }
        run.queue.push(event);
    }

    fn output(&self, text: &str) -> Option<ToolOutput> {
        tool_output("Bash", &Value::from(text), &Value::Null)
    }

    fn allow(&self, call: &ToolCallUpdate) -> bool {
        self.0.upgrade().is_some_and(|run| !run.reaches_key(&call.fields) && allows(&run.options.kind, &run.options.cwd, call))
    }

    fn call(&self, id: &str, call: &Call) {
        let Some(run) = self.0.upgrade().filter(|run| !run.finished.get()) else { return };
        if run.reaches_key(&call.fields) {
            run.end(false, Some(st().workers.key_file.to_owned()), None);
        } else if run.options.kind == WorkerKind::Image
            && let Some(agent) = run.agent()
        {
            agent.announce(id);
        }
    }
}

/// An agent nothing is asked of: it is refused whatever it asks, and what it does is not told.
struct Refused;

impl AcpHost for Refused {
    fn activity(&self, _event: WorkerEvent) {}
    fn output(&self, _text: &str) -> Option<ToolOutput> {
        None
    }
}

/// Whether the agent is signed in, asked of a process of its own, stopped once it answered; None when it does not say.
pub async fn sign_in_state(launch: &AgentLaunch, client: &ClientInfo, transport: Option<TransportOf>) -> Option<SignIn> {
    let cwd = std::env::home_dir().unwrap_or_default();
    let transport = transport_of(launch, transport.as_ref(), &cwd, Environment::new());
    let agent = AcpAgent::new(transport, AgentSetup { cwd, client: client.clone(), images: None, usage: None, host: Rc::new(Refused) });
    // dropping the agent closes it
    tokio::time::timeout(SIGN_IN_TIMEOUT, agent.signed_in()).await.ok()?.ok()
}

#[cfg(test)]
mod tests;
