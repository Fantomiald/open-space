//! The Codex and Gemini workers the sessions delegated to (registry.ts): at most [`MAX_WORKERS`] per session and one writing
//! task at a time.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use agent_client_protocol_schema::v1::Cost;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::{FutureExt, LocalBoxFuture};
use serde::Serialize;
use serde_json::{Value, json};
use shared::accounts::providers::is_worker_cli;
use shared::types::{GeneratedPicture, ImageFailure, ImageFailureCause, ImageUpload, Num, OfficeEvent, SayRelay, SentFile, WorkerCli, WorkerInfo, WorkerKind};
use tokio::task::spawn_local;

use super::git::is_git_ref;
use super::guard::{changed_control_files, control_files, folder_fingerprint, is_control_file};
use crate::agents::acp::pictures::picture_size;
use crate::agents::acp::types::{WorkerDriver, WorkerEvent, WorkerRunOptions, WorkerScope};
use crate::agents::session::says_quota;
use crate::agents::specs::agents::image_agents;
use crate::agents::specs::is_model_name;
use crate::agents::specs::labels::agent_label;
use crate::base::json::Json;
use crate::base::secrets::random_id;
use crate::base::text;
use crate::i18n::st;

pub const MAX_WORKERS: usize = 3;
pub const REPORT_MAX: usize = 8_000;
/// how much of an image's description the thread keeps with it (its alt text)
const PROMPT_KEPT: i64 = 2_000;
const REASON_KEPT: i64 = 600;
const FILES_SHOWN: usize = 30;

/// What a session hands to an external agent.
#[derive(Debug, Clone, PartialEq)]
pub struct DelegateRequest {
    pub worker: WorkerCli,
    pub kind: WorkerKind,
    pub task: String,
    pub model: Option<String>,
    pub scope: WorkerScope,
}

/// The external agent a task was handed to.
#[derive(Debug, Clone, Serialize)]
pub struct Delegated {
    pub id: String,
    pub name: String,
}

/// What the registry knows of a session.
pub struct HostInfo {
    pub cwd: PathBuf,
    pub untrusted: bool,
    pub workers: Vec<WorkerInfo>,
    /// the sub-agent names already in use there
    pub names: Vec<String>,
}

/// The session a worker reports to.
pub trait WorkerHost {
    fn info(&self) -> Option<HostInfo>;
    fn record(&self, event: OfficeEvent);
    fn set_workers(&self, workers: Vec<WorkerInfo>);
    /// `quiet`: the thread already shows what it says (an image run's picture): Claude reads it, the thread does not show it
    fn send(&self, text: &str, quiet: bool);
}

/// A picture kept: its name under /attachments/ (the thread shows it) and its path on disk (the report gives it).
pub struct SavedImage {
    pub name: String,
    pub path: String,
    pub size: u64,
}

pub trait WorkersDeps {
    fn host(&self, session_id: &str) -> Option<Rc<dyn WorkerHost>>;
    /// the agents found on this computer
    fn drivers(&self) -> Vec<Rc<dyn WorkerDriver>>;
    /// the model of the settings, "" for none
    fn model(&self, cli: &str) -> String;
    /// an agent that is here but cannot run for want of Node
    fn lacks_node(&self, _cli: &str) -> bool {
        false
    }
    fn fingerprint(&self, cwd: &Path) -> LocalBoxFuture<'static, String> {
        let cwd = cwd.to_owned();
        async move { folder_fingerprint(&cwd).await }.boxed_local()
    }
    fn control_files(&self, cwd: &Path) -> LocalBoxFuture<'static, BTreeMap<String, String>> {
        let cwd = cwd.to_owned();
        async move { control_files(&cwd).await }.boxed_local()
    }
    /// in milliseconds since 1970
    fn now(&self) -> f64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
    }
    fn new_id(&self) -> String {
        format!("w{}", &random_id()[..8])
    }
    /// a worker run of that agent is over: its usage moved
    fn on_finished(&self, _cli: &str) {}
    /// keeps a picture a worker generated
    fn save_image(&self, _image: &ImageUpload) -> Option<SavedImage> {
        None
    }
    /// the agents an image run tries, first one first, of the available ones; by default those that draw in their usual order
    fn image_order(&self, available: Vec<WorkerCli>) -> Vec<WorkerCli> {
        available
    }
}

fn parse_scope(value: Option<&Value>) -> Result<WorkerScope, String> {
    let refuse = &st().workers.refuse;
    let Some(value) = value else { return Ok(WorkerScope::Uncommitted) };
    if !value.is_object() {
        return Err(refuse.scope.to_owned());
    }
    if value["uncommitted"] == json!(true) {
        return Ok(WorkerScope::Uncommitted);
    }
    let base = value["base"].as_str();
    let named = base.or_else(|| value["commit"].as_str()).ok_or_else(|| refuse.scope.to_owned())?;
    if !is_git_ref(named) {
        return Err((refuse.r#ref)(named));
    }
    Ok(if base.is_some() { WorkerScope::Base(named.to_owned()) } else { WorkerScope::Commit(named.to_owned()) })
}

/// Checks the arguments of the `delegate` tool; the scope defaults to the work not committed yet.
pub fn parse_delegate(args: &Json) -> Result<DelegateRequest, String> {
    let refuse = &st().workers.refuse;
    let said = |name: &str| args.get(name).and_then(Value::as_str);
    let worker = said("worker").filter(|worker| is_worker_cli(worker)).ok_or_else(|| refuse.worker.to_owned())?;
    let kind = match said("kind") {
        Some("review") => WorkerKind::Review,
        Some("task") => WorkerKind::Task,
        _ => return Err(refuse.kind.to_owned()),
    };
    let task = said("task").map(text::trim).filter(|task| !task.is_empty()).ok_or_else(|| refuse.task.to_owned())?;
    let model = match args.get("model") {
        None => None,
        Some(model) => Some(model.as_str().map(text::trim).filter(|model| is_model_name(model)).ok_or_else(|| refuse.model.to_owned())?.to_owned()),
    };
    let scope = parse_scope(args.get("scope"))?;
    Ok(DelegateRequest { worker: worker.to_owned(), kind, task: task.to_owned(), model, scope })
}

/// What a report says.
#[derive(Default)]
pub struct Report<'a> {
    pub name: &'a str,
    pub kind: Option<&'a WorkerKind>,
    pub ok: bool,
    pub text: &'a str,
    pub error: Option<&'a str>,
    pub files: &'a [String],
    pub denied: u32,
    /// the folder of a review moved
    pub moved: bool,
    pub control: &'a [String],
    pub cost: Option<&'a Cost>,
    pub images: &'a [String],
}

/// The message a worker's session receives when it is done.
pub fn worker_report(report: Report) -> String {
    let words = &st().workers;
    let body = text::trim(report.text);
    let kind = report.kind.map(|kind| words.kind.get(kind.as_str()).unwrap_or(kind.as_str())).unwrap_or_default();
    let body = if text::len(body) > REPORT_MAX {
        format!("{}\n{}", text::slice(body, 0, Some(REPORT_MAX as i64)), (words.report_cut)(REPORT_MAX as f64))
    } else if body.is_empty() && report.ok {
        words.no_report.to_owned()
    } else {
        body.to_owned()
    };
    let shown = &report.files[..report.files.len().min(FILES_SHOWN)];
    let sections = [
        (words.report_title)(report.name, kind),
        if report.control.is_empty() { String::new() } else { (words.control_files)(report.control) },
        if report.moved { words.moved.to_owned() } else { String::new() },
        if report.ok { String::new() } else { (words.report_failed)(report.error.filter(|error| !error.is_empty()).unwrap_or(words.failed)) },
        body,
        if report.images.is_empty() { String::new() } else { (words.images)(report.images) },
        if report.files.is_empty() { String::new() } else { (words.changed_files)(shown, (report.files.len() - shown.len()) as f64) },
        if report.denied == 0 { String::new() } else { (words.denied)(f64::from(report.denied)) },
        report.cost.map(|cost| (words.cost)(cost.amount, &cost.currency)).unwrap_or_default(),
    ];
    sections.into_iter().filter(|section| !section.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// Workers hired in a saved thread that never left: their process died with the server.
pub fn orphan_worker_ids(events: &[OfficeEvent]) -> Vec<String> {
    let left: HashSet<&str> = events.iter().filter_map(|event| if let OfficeEvent::Leave { who, .. } = event { Some(who.as_str()) } else { None }).collect();
    events
        .iter()
        .filter_map(|event| match event {
            OfficeEvent::Hire { id, worker: Some(_), .. } if !left.contains(id.as_str()) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

/// How a run ended.
struct Ended {
    ok: bool,
    text: String,
    error: Option<String>,
    cause: Option<ImageFailureCause>,
    files: Vec<String>,
    denied: u32,
    cost: Option<Cost>,
}

impl Ended {
    fn failed(error: &str) -> Self {
        Self { ok: false, text: String::new(), error: Some(error.to_owned()), cause: None, files: Vec::new(), denied: 0, cost: None }
    }
}

/// Why an agent made no picture.
fn image_failure(by: &str, end: &Ended) -> ImageFailure {
    let words = &st().workers;
    let said = text::trim(&end.text);
    let error = end.error.as_deref().map(text::trim).unwrap_or_default();
    let reason = match () {
        () if end.ok && !said.is_empty() => said,
        () if end.ok => words.no_image,
        () if !error.is_empty() => error,
        () if !said.is_empty() => said,
        () => words.failed,
    };
    let reason = text::slice(reason, 0, Some(REASON_KEPT));
    let cause = end.cause.clone().unwrap_or_else(|| {
        if says_quota(&reason) {
            ImageFailureCause::Limit
        } else if end.ok {
            ImageFailureCause::NoImage
        } else {
            ImageFailureCause::Error
        }
    });
    ImageFailure { by: by.to_owned(), cause, reason }
}

fn free_name(label: &str, taken: &[String]) -> String {
    let mut name = label.to_owned();
    let mut copy = 2;
    while taken.contains(&name) {
        name = format!("{label} {copy}");
        copy += 1;
    }
    name
}

struct Entry {
    session: String,
    info: RefCell<WorkerInfo>,
    /// stops the run under way
    stop: RefCell<Option<Rc<dyn Fn()>>>,
    stopped: Cell<bool>,
    reported: Cell<bool>,
}

impl Entry {
    fn stop_run(&self) {
        let stop = self.stop.borrow().clone();
        if let Some(stop) = stop {
            stop();
        }
    }

    fn halt(&self) {
        self.stopped.set(true);
        self.stop_run();
    }
}

/// How a worker left.
#[derive(Default)]
struct Left {
    ok: bool,
    tools: u32,
    failure: Option<ImageFailure>,
}

struct Inner {
    deps: Rc<dyn WorkersDeps>,
    /// those under way, in the order they were hired
    entries: RefCell<Vec<Rc<Entry>>>,
}

#[derive(Clone)]
pub struct Workers(Rc<Inner>);

impl Workers {
    pub fn new(deps: Rc<dyn WorkersDeps>) -> Self {
        Self(Rc::new(Inner { deps, entries: RefCell::default() }))
    }

    pub fn available(&self) -> Vec<WorkerCli> {
        self.0.deps.drivers().iter().map(|driver| driver.cli()).collect()
    }

    /// The available agents that draw, in the order an image run tries them.
    pub fn image_workers(&self) -> Vec<WorkerCli> {
        self.0.image_workers()
    }

    /// Hands a task to an agent and returns at once; its report reaches the session later. Must be called inside a
    /// `LocalSet`.
    pub fn delegate(&self, session_id: &str, request: DelegateRequest) -> Result<Delegated, String> {
        let inner = &self.0;
        let refuse = &st().workers.refuse;
        let host = inner.deps.host(session_id);
        let Some((host, info)) = host.and_then(|host| host.info().map(|info| (host, info))) else { return Err(refuse.gone.to_owned()) };
        if info.untrusted {
            return Err(refuse.untrusted.to_owned());
        }
        let missing = || {
            let why = if inner.deps.lacks_node(&request.worker) { st().sessions.provider_needs_node } else { refuse.unavailable };
            why(&agent_label(&request.worker))
        };
        let driver = inner.driver(&request.worker).ok_or_else(missing)?;
        let mine = inner.session_entries(session_id);
        if mine.len() >= MAX_WORKERS {
            return Err((refuse.too_many)(MAX_WORKERS as f64));
        }
        if request.kind == WorkerKind::Task && mine.iter().any(|entry| entry.info.borrow().kind == WorkerKind::Task) {
            return Err(refuse.one_task.to_owned());
        }
        let mut taken = info.names;
        taken.extend(info.workers.into_iter().map(|worker| worker.name));
        taken.extend(mine.iter().map(|entry| entry.info.borrow().name.clone()));
        let id = inner.deps.new_id();
        let name = free_name(&agent_label(&request.worker), &taken);
        let worker = WorkerInfo { id: id.clone(), name: name.clone(), worker: request.worker.clone(), kind: request.kind.clone(), since: Num(inner.deps.now()) };
        let entry = Rc::new(Entry { session: session_id.to_owned(), info: RefCell::new(worker), stop: RefCell::default(), stopped: Cell::default(), reported: Cell::default() });
        inner.entries.borrow_mut().push(entry.clone());
        inner.publish(session_id);
        host.record(OfficeEvent::Hire {
            id: id.clone(),
            r#type: request.kind.as_str().to_owned(),
            name: name.clone(),
            task: request.task.clone(),
            prompt: request.task.clone(),
            workflow: None,
            worker: Some(request.worker.clone()),
        });
        let inner = inner.clone();
        spawn_local(async move {
            // what goes wrong inside the run must still free its place and be told
            let driven = spawn_local(inner.clone().drive(entry.clone(), driver, info.cwd, request));
            if let Err(error) = driven.await {
                let said = error.try_into_panic().map(|panic| panic_message(&*panic)).unwrap_or_default();
                inner.fail(&entry, &said);
            }
        });
        Ok(Delegated { id, name })
    }

    pub fn list(&self, session_id: &str) -> Vec<WorkerInfo> {
        self.0.list(session_id)
    }

    /// False when the session has no such worker.
    pub fn stop(&self, session_id: &str, id: &str) -> bool {
        let entry = self.0.session_entries(session_id).into_iter().find(|entry| entry.info.borrow().id == id);
        entry.inspect(|entry| entry.halt()).is_some()
    }

    pub fn stop_session(&self, session_id: &str) {
        self.0.session_entries(session_id).iter().for_each(|entry| entry.halt());
    }

    pub fn stop_all(&self) {
        let all = self.0.entries.borrow().clone();
        all.iter().for_each(|entry| entry.halt());
    }
}

fn panic_message(panic: &(dyn Any + Send)) -> String {
    panic.downcast_ref::<&str>().map(|said| (*said).to_owned()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default()
}

impl Inner {
    fn driver(&self, cli: &str) -> Option<Rc<dyn WorkerDriver>> {
        self.deps.drivers().into_iter().find(|driver| driver.cli() == cli)
    }

    fn image_workers(&self) -> Vec<WorkerCli> {
        let clis: Vec<WorkerCli> = self.deps.drivers().iter().map(|driver| driver.cli()).collect();
        let available = image_agents(&clis);
        let mut ordered = self.deps.image_order(available.clone());
        ordered.retain(|cli| available.contains(cli));
        ordered
    }

    fn session_entries(&self, session_id: &str) -> Vec<Rc<Entry>> {
        self.entries.borrow().iter().filter(|entry| entry.session == session_id).cloned().collect()
    }

    fn list(&self, session_id: &str) -> Vec<WorkerInfo> {
        self.session_entries(session_id).iter().map(|entry| entry.info.borrow().clone()).collect()
    }

    fn publish(&self, session_id: &str) {
        if let Some(host) = self.deps.host(session_id) {
            host.set_workers(self.list(session_id));
        }
    }

    fn record(&self, session_id: &str, event: OfficeEvent) {
        if let Some(host) = self.deps.host(session_id) {
            host.record(event);
        }
    }

    async fn drive(self: Rc<Self>, entry: Rc<Entry>, mut driver: Rc<dyn WorkerDriver>, cwd: PathBuf, mut request: DelegateRequest) {
        let review = request.kind == WorkerKind::Review;
        let before = if review { self.deps.fingerprint(&cwd).await } else { String::new() };
        let control_before = self.deps.control_files(&cwd).await;
        if entry.stopped.get() {
            return self.finish(&entry, Left::default());
        }
        let (mut images, mut relays, mut tools) = (Vec::new(), Vec::new(), 0);
        let mut tried = vec![request.worker.clone()];
        let mut end = self.run_once(&entry, &*driver, &cwd, &request, &mut images, &mut tools).await;
        while let Some(next) = self.next_image_agent(&request, &images, &tried).filter(|_| !entry.stopped.get()) {
            let failure = image_failure(&request.worker, &end);
            let said = text::slice(text::trim(&end.text), 0, Some(REASON_KEPT));
            let why = if !said.is_empty() && said != failure.reason { format!("{} {said}", failure.reason) } else { failure.reason.clone() };
            let cli = next.cli();
            let relay = (st().workers.image_relay)(&agent_label(&request.worker), &why, &agent_label(&cli));
            relays.push(relay.clone());
            tried.push(cli.clone());
            self.deps.on_finished(&request.worker);
            driver = next;
            // a model is the first agent's own
            (request.worker, request.model) = (cli.clone(), None);
            let id = entry.info.borrow().id.clone();
            let mut taken: Vec<String> = self.session_entries(&entry.session).iter().filter(|each| !Rc::ptr_eq(each, &entry)).map(|each| each.info.borrow().name.clone()).collect();
            taken.extend(self.deps.host(&entry.session).and_then(|host| host.info()).map(|info| info.names).unwrap_or_default());
            let name = free_name(&agent_label(&cli), &taken);
            {
                let mut info = entry.info.borrow_mut();
                (info.worker, info.name) = (cli.clone(), name.clone());
            }
            self.record(&entry.session, OfficeEvent::Say { who: id, text: relay, provider: None, renamed: Some(name), relay: Some(SayRelay { to: cli, failure }) });
            self.publish(&entry.session);
            end = self.run_once(&entry, &*driver, &cwd, &request, &mut images, &mut tools).await;
        }

        let after = if review && !before.is_empty() { self.deps.fingerprint(&cwd).await } else { before.clone() };
        let mut control: BTreeSet<String> = changed_control_files(&control_before, &self.deps.control_files(&cwd).await).into_iter().collect();
        control.extend(end.files.iter().filter(|file| is_control_file(file)).cloned());
        let control: Vec<String> = control.into_iter().collect();
        let picture_missing = request.kind == WorkerKind::Image && end.ok && images.is_empty();
        let ok = end.ok && !picture_missing && !entry.stopped.get();
        if !entry.stopped.get() {
            let said: Vec<&str> = relays.iter().map(String::as_str).chain([end.text.as_str()]).filter(|said| !said.is_empty()).collect();
            let name = entry.info.borrow().name.clone();
            let report = worker_report(Report {
                name: &name,
                kind: Some(&request.kind),
                ok: end.ok && !picture_missing,
                text: &said.join("\n\n"),
                error: if picture_missing { Some(st().workers.no_image) } else { end.error.as_deref() },
                files: &end.files,
                denied: end.denied,
                moved: after != before,
                control: &control,
                cost: end.cost.as_ref(),
                images: &images,
            });
            self.report(&entry, report);
        }
        let failure = (request.kind == WorkerKind::Image && !ok && !entry.stopped.get()).then(|| image_failure(&request.worker, &end));
        self.finish(&entry, Left { ok, tools, failure });
    }

    /// One run of one agent, written into the thread; each picture it made is kept and shown at once.
    async fn run_once(&self, entry: &Entry, driver: &dyn WorkerDriver, cwd: &Path, request: &DelegateRequest, images: &mut Vec<String>, tools: &mut u32) -> Ended {
        let settings = self.deps.model(&request.worker);
        let model = request.model.clone().filter(|model| !model.is_empty()).or_else(|| Some(settings).filter(|model| is_model_name(model)));
        let options = WorkerRunOptions { cwd: cwd.to_owned(), kind: request.kind.clone(), task: request.task.clone(), model, scope: request.scope.clone() };
        let mut run = driver.run(options);
        *entry.stop.borrow_mut() = Some(Rc::from(run.stop));
        let who = entry.info.borrow().id.clone();
        while let Some(event) = run.events.recv().await {
            match event {
                WorkerEvent::Act { id, tool, detail } => {
                    *tools += 1;
                    self.record(&entry.session, OfficeEvent::Act { who: who.clone(), id: format!("{who}:{id}"), tool, detail });
                }
                WorkerEvent::ActDone { id, ok, output, .. } => {
                    self.record(&entry.session, OfficeEvent::ActDone { who: who.clone(), id: format!("{who}:{id}"), ok, output, quiet: false });
                }
                WorkerEvent::Say { text } => self.record(&entry.session, OfficeEvent::Say { who: who.clone(), text, provider: None, renamed: None, relay: None }),
                WorkerEvent::Picture { picture } => {
                    let Some(saved) = self.deps.save_image(&picture) else { continue };
                    images.push(saved.path.clone());
                    self.record(&entry.session, shown(&who, request, &picture, saved));
                }
                WorkerEvent::End { ok, text, error, cause, files, denied, cost } => return Ended { ok, text, error, cause, files, denied, cost },
            }
        }
        Ended::failed(st().workers.failed)
    }

    /// The agent that draws next when an image run made no picture: the next of image_workers not tried yet.
    fn next_image_agent(&self, request: &DelegateRequest, images: &[String], tried: &[WorkerCli]) -> Option<Rc<dyn WorkerDriver>> {
        if request.kind != WorkerKind::Image || !images.is_empty() {
            return None;
        }
        self.driver(&self.image_workers().into_iter().find(|cli| !tried.contains(cli))?)
    }

    fn fail(&self, entry: &Entry, said: &str) {
        entry.stop_run();
        let (worker, name, kind, id) = {
            let info = entry.info.borrow();
            (info.worker.clone(), info.name.clone(), info.kind.clone(), info.id.clone())
        };
        let present = self.entries.borrow().iter().any(|each| each.info.borrow().id == id);
        if !entry.stopped.get() && !entry.reported.get() && present {
            let error = if said.is_empty() { st().workers.failed } else { said };
            self.report(entry, worker_report(Report { name: &name, kind: Some(&kind), error: Some(error), ..Report::default() }));
        }
        let failure = (kind == WorkerKind::Image && !entry.stopped.get()).then(|| image_failure(&worker, &Ended::failed(said)));
        self.finish(entry, Left { failure, ..Left::default() });
    }

    fn report(&self, entry: &Entry, text: String) {
        entry.reported.set(true);
        let (who, quiet) = {
            let info = entry.info.borrow();
            (info.id.clone(), info.kind == WorkerKind::Image)
        };
        self.record(&entry.session, OfficeEvent::Report { who, text: text.clone(), provider: None });
        if let Some(host) = self.deps.host(&entry.session) {
            host.send(&text, quiet);
        }
    }

    /// The worker leaves, once.
    fn finish(&self, entry: &Entry, left: Left) {
        let (who, worker, since) = {
            let info = entry.info.borrow();
            (info.id.clone(), info.worker.clone(), info.since.0)
        };
        let at = self.entries.borrow().iter().position(|each| each.info.borrow().id == who);
        let Some(at) = at else { return };
        self.entries.borrow_mut().remove(at);
        self.deps.on_finished(&worker);
        self.publish(&entry.session);
        let ms = Num(self.deps.now() - since);
        self.record(&entry.session, OfficeEvent::Leave { who, ok: left.ok, tokens: Num(0.0), tools: Num(f64::from(left.tools)), ms, failure: left.failure });
    }
}

/// A picture a worker generated, as the thread shows it.
fn shown(run: &str, request: &DelegateRequest, picture: &ImageUpload, saved: SavedImage) -> OfficeEvent {
    let size = STANDARD.decode(&picture.data).ok().and_then(|bytes| picture_size(&bytes));
    let title = Path::new(&saved.path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    OfficeEvent::Files {
        who: "chef".to_owned(),
        caption: Some((st().workers.image_caption)(&agent_label(&request.worker))),
        files: vec![SentFile { title, stored: Some(saved.name), image: true, page: false, video: false, bundle: None, size: Num(saved.size as f64) }],
        generated: Some(GeneratedPicture {
            by: request.worker.clone(),
            prompt: text::slice(&request.task, 0, Some(PROMPT_KEPT)),
            width: size.map(|(width, _)| Num(f64::from(width))),
            height: size.map(|(_, height)| Num(f64::from(height))),
            run: Some(run.to_owned()),
        }),
        result: None,
    }
}

#[cfg(test)]
mod tests;
