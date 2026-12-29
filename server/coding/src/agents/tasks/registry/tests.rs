//! The old `workers/registry.test.ts` and registry-images.test.ts, carried over.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use serde_json::{Value, json};
use shared::accounts::providers::image_order;
use shared::types::{ImageAgentChoice, ImageType, ImageUpload, Relay};
use tokio::task::{LocalSet, yield_now};

use super::*;
use crate::agents::acp::types::{WorkerRun, WorkerRunOptions};
use crate::agents::tasks::run::EventQueue;
use crate::base::json::Json;

async fn run<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(test).await
}

struct FakeRun {
    cli: WorkerCli,
    options: WorkerRunOptions,
    queue: EventQueue,
    stopped: Cell<bool>,
}

impl FakeRun {
    fn push(&self, event: WorkerEvent) {
        self.queue.push(event);
    }
}

type Runs = Rc<RefCell<Vec<Rc<FakeRun>>>>;

struct FakeDriver {
    cli: WorkerCli,
    runs: Runs,
    broken: bool,
}

impl WorkerDriver for FakeDriver {
    fn cli(&self) -> WorkerCli {
        self.cli.clone()
    }

    fn run(&self, options: WorkerRunOptions) -> WorkerRun {
        assert!(!self.broken, "spawn ENOENT");
        let (queue, events) = EventQueue::new();
        let run = Rc::new(FakeRun { cli: self.cli.clone(), options, queue, stopped: Cell::default() });
        self.runs.borrow_mut().push(run.clone());
        let stop = move || {
            run.stopped.set(true);
            run.push(end(false, "", Some("stopped")));
        };
        WorkerRun { events, stop: Box::new(stop) }
    }
}

fn end(ok: bool, text: &str, error: Option<&str>) -> WorkerEvent {
    WorkerEvent::End { ok, text: text.to_owned(), error: error.map(str::to_owned), cause: None, files: Vec::new(), denied: 0, cost: None }
}

fn done(text: &str, files: &[&str]) -> WorkerEvent {
    WorkerEvent::End { ok: true, text: text.to_owned(), error: None, cause: None, files: files.iter().map(|&file| file.to_owned()).collect(), denied: 0, cost: None }
}

#[derive(Default)]
struct FakeHost {
    recorded: RefCell<Vec<OfficeEvent>>,
    sent: RefCell<Vec<(String, bool)>>,
    workers: RefCell<Vec<WorkerInfo>>,
    untrusted: bool,
    names: Vec<String>,
    send_fails: bool,
}

impl FakeHost {
    fn kinds(&self) -> Vec<String> {
        self.recorded.borrow().iter().map(|event| serde_json::to_value(event).unwrap()["k"].as_str().unwrap().to_owned()).collect()
    }

    fn events(&self, kind: &str) -> Vec<Value> {
        self.recorded.borrow().iter().map(|event| serde_json::to_value(event).unwrap()).filter(|event| event["k"] == kind).collect()
    }

    fn left(&self) -> bool {
        !self.events("leave").is_empty()
    }

    fn texts(&self) -> Vec<String> {
        self.sent.borrow().iter().map(|(text, _)| text.clone()).collect()
    }
}

impl WorkerHost for FakeHost {
    fn info(&self) -> Option<HostInfo> {
        Some(HostInfo { cwd: "/work".into(), untrusted: self.untrusted, workers: self.workers.borrow().clone(), names: self.names.clone() })
    }
    fn record(&self, event: OfficeEvent) {
        self.recorded.borrow_mut().push(event);
    }
    fn set_workers(&self, workers: Vec<WorkerInfo>) {
        *self.workers.borrow_mut() = workers;
    }
    fn send(&self, text: &str, quiet: bool) {
        assert!(!self.send_fails, "socket closed");
        self.sent.borrow_mut().push((text.to_owned(), quiet));
    }
}

#[derive(Default)]
struct Deps {
    host: Rc<FakeHost>,
    gone: Cell<bool>,
    runs: Runs,
    clis: Vec<&'static str>,
    broken: bool,
    model: &'static str,
    model_fails: bool,
    fingerprints: RefCell<VecDeque<&'static str>>,
    snapshots: RefCell<VecDeque<BTreeMap<String, String>>>,
    control: Option<BTreeMap<String, String>>,
    order: Vec<Relay>,
    chosen: Option<ImageAgentChoice>,
    no_relay: bool,
    saved: RefCell<Vec<ImageUpload>>,
    finished: RefCell<Vec<String>>,
    no_node: bool,
    ids: Cell<u32>,
}

impl WorkersDeps for Deps {
    fn host(&self, session_id: &str) -> Option<Rc<dyn WorkerHost>> {
        (session_id == "s1" && !self.gone.get()).then(|| self.host.clone() as Rc<dyn WorkerHost>)
    }
    fn drivers(&self) -> Vec<Rc<dyn WorkerDriver>> {
        let driver = |&cli: &&str| Rc::new(FakeDriver { cli: cli.to_owned(), runs: self.runs.clone(), broken: self.broken }) as Rc<dyn WorkerDriver>;
        self.clis.iter().map(driver).collect()
    }
    fn lacks_node(&self, _cli: &str) -> bool {
        self.no_node
    }
    fn model(&self, _cli: &str) -> String {
        assert!(!self.model_fails, "settings unreadable");
        self.model.to_owned()
    }
    fn fingerprint(&self, _cwd: &Path) -> LocalBoxFuture<'static, String> {
        let print = self.fingerprints.borrow_mut().pop_front().unwrap_or_default().to_owned();
        std::future::ready(print).boxed_local()
    }
    fn control_files(&self, _cwd: &Path) -> LocalBoxFuture<'static, BTreeMap<String, String>> {
        let files = self.snapshots.borrow_mut().pop_front().or_else(|| self.control.clone()).unwrap_or_default();
        std::future::ready(files).boxed_local()
    }
    fn now(&self) -> f64 {
        1000.0
    }
    fn new_id(&self) -> String {
        self.ids.set(self.ids.get() + 1);
        format!("w{}", self.ids.get())
    }
    fn on_finished(&self, cli: &str) {
        self.finished.borrow_mut().push(cli.to_owned());
    }
    fn save_image(&self, image: &ImageUpload) -> Option<SavedImage> {
        self.saved.borrow_mut().push(image.clone());
        let name = format!("p{}.png", self.saved.borrow().len());
        Some(SavedImage { path: format!("/data/attachments/{name}"), name, size: 24 })
    }
    fn image_order(&self, available: Vec<WorkerCli>) -> Vec<WorkerCli> {
        image_order(self.chosen.as_ref(), Some(!self.no_relay), &self.order, &available)
    }
}

struct Setup {
    workers: Workers,
    deps: Rc<Deps>,
    host: Rc<FakeHost>,
}

fn setup_with(mut deps: Deps) -> Setup {
    if deps.clis.is_empty() {
        deps.clis = vec!["codex", "gemini"];
    }
    let deps = Rc::new(deps);
    Setup { workers: Workers::new(deps.clone()), host: deps.host.clone(), deps }
}

fn setup() -> Setup {
    setup_with(Deps::default())
}

impl Setup {
    fn delegate(&self, request: DelegateRequest) -> Delegated {
        self.workers.delegate("s1", request).expect("handed over")
    }

    fn run(&self, at: usize) -> Rc<FakeRun> {
        self.deps.runs.borrow()[at].clone()
    }

    fn runs_of(&self, cli: &str) -> usize {
        self.deps.runs.borrow().iter().filter(|run| run.cli == cli).count()
    }

    async fn runs(&self, count: usize) {
        until(|| self.deps.runs.borrow().len() == count).await;
    }

    fn listed(&self) -> usize {
        self.workers.list("s1").len()
    }
}

async fn until(condition: impl Fn() -> bool) {
    for _ in 0..500 {
        if condition() {
            return;
        }
        yield_now().await;
    }
    panic!("condition never met");
}

fn asked(worker: &str, kind: WorkerKind, task: &str) -> DelegateRequest {
    DelegateRequest { worker: worker.to_owned(), kind, task: task.to_owned(), model: None, scope: WorkerScope::Uncommitted }
}

fn review(worker: &str) -> DelegateRequest {
    asked(worker, WorkerKind::Review, "relis")
}

fn task(worker: &str) -> DelegateRequest {
    asked(worker, WorkerKind::Task, "écris")
}

fn image(worker: &str) -> DelegateRequest {
    asked(worker, WorkerKind::Image, "un carré bleu")
}

fn parsed(args: Value) -> Result<DelegateRequest, String> {
    parse_delegate(args.as_object().unwrap_or(&Json::new()))
}

/// defaults to uncommitted, refuses a bad ref, an unknown worker or an empty task
#[test]
fn parse_delegate_defaults_and_refuses() {
    assert_eq!(parsed(json!({ "worker": "codex", "kind": "review", "task": "x" })), Ok(asked("codex", WorkerKind::Review, "x")));
    for refused in [
        json!({ "worker": "codex", "kind": "review", "task": "x", "scope": { "base": "--output=/tmp/a" } }),
        json!({ "worker": "claude", "kind": "task", "task": "x" }),
        json!({ "worker": "gemini", "kind": "task", "task": "  " }),
    ] {
        assert!(parsed(refused.clone()).is_err(), "{refused}");
    }
}

/// keeps a model and a valid base or commit, refuses an unknown kind
#[test]
fn parse_delegate_keeps_a_model_and_a_scope() {
    let based = parsed(json!({ "worker": "gemini", "kind": "review", "task": "x", "model": "m", "scope": { "base": "main" } })).unwrap();
    assert_eq!((based.model.as_deref(), based.scope), (Some("m"), WorkerScope::Base("main".into())));
    let commit = parsed(json!({ "worker": "codex", "kind": "review", "task": "x", "scope": { "commit": "abc123" } })).unwrap();
    assert_eq!(commit.scope, WorkerScope::Commit("abc123".into()));
    for (kind, model) in [("deploy", json!("m")), ("task", json!(3)), ("task", json!("--dangerously-bypass-approvals-and-sandbox")), ("task", json!("m x")), ("task", Value::Null)]
    {
        assert!(parsed(json!({ "worker": "codex", "kind": kind, "task": "x", "model": model })).is_err(), "{kind} {model}");
    }
    assert_eq!(parsed(json!({ "worker": "codex", "kind": "task", "task": "x", "model": "gpt-5.1-codex" })).unwrap().model.as_deref(), Some("gpt-5.1-codex"));
}

/// refuses an untrusted session, a missing worker, a 4th worker, a 2nd write task
#[tokio::test]
async fn refuses_what_a_session_may_not_delegate() {
    run(async {
        let untrusted = setup_with(Deps { host: Rc::new(FakeHost { untrusted: true, ..FakeHost::default() }), ..Deps::default() });
        assert!(untrusted.workers.delegate("s1", review("codex")).is_err());
        let nodeless = setup_with(Deps { clis: vec!["gemini"], no_node: true, ..Deps::default() });
        assert_eq!(nodeless.workers.delegate("s1", review("codex")).err(), Some((st().sessions.provider_needs_node)("Codex")));
        let missing = setup_with(Deps { clis: vec!["codex"], ..Deps::default() });
        assert!(missing.workers.delegate("s1", review("gemini")).is_err());
        assert!(setup().workers.delegate("nope", review("codex")).is_err());

        let full = setup();
        for _ in 0..MAX_WORKERS {
            full.delegate(review("codex"));
        }
        assert!(full.workers.delegate("s1", review("gemini")).is_err());
        assert_eq!(full.listed(), MAX_WORKERS);

        let writer = setup();
        writer.delegate(task("codex"));
        assert!(writer.workers.delegate("s1", task("gemini")).is_err());
        writer.runs(1).await;
        assert_eq!((writer.runs_of("gemini"), untrusted.deps.runs.borrow().len()), (0, 0));
    })
    .await;
}

/// a review and a task can run together, two reviews too
#[tokio::test]
async fn a_review_and_a_task_run_together() {
    run(async {
        let all = setup();
        all.delegate(task("codex"));
        all.delegate(review("gemini"));
        all.delegate(review("gemini"));
        all.runs(3).await;
        assert_eq!((all.runs_of("codex"), all.runs_of("gemini"), all.listed()), (1, 2, 3));
    })
    .await;
}

/// a worker writes hire, acts and leave into the host, and sends one report
#[tokio::test]
async fn a_worker_writes_into_the_thread_and_sends_one_report() {
    run(async {
        let all = setup();
        let Delegated { id, name } = all.delegate(task("codex"));
        assert_eq!(name, "Codex");
        assert_eq!(all.host.workers.borrow().len(), 1);
        all.runs(1).await;
        let worker = all.run(0);
        worker.push(WorkerEvent::Act { id: "i1".into(), tool: "Bash".into(), detail: "ls".into() });
        worker.push(WorkerEvent::ActDone { id: "i1".into(), ok: true, output: None, pictures: Vec::new() });
        worker.push(WorkerEvent::Say { text: "je regarde".into() });
        let cost = serde_json::from_value(json!({ "amount": 0.0312, "currency": "USD" })).unwrap();
        worker.push(WorkerEvent::End { ok: true, text: "fait".into(), error: None, cause: None, files: vec!["calc.py".into()], denied: 0, cost: Some(cost) });
        until(|| all.host.left()).await;
        assert_eq!(all.host.kinds(), ["hire", "act", "act_done", "say", "report", "leave"]);
        assert_eq!(all.host.events("hire")[0]["worker"], "codex");
        assert_eq!(all.host.events("leave"), [json!({ "k": "leave", "who": id, "ok": true, "tokens": 0, "tools": 1, "ms": 0 })]);
        let sent = all.host.texts();
        assert_eq!(sent.len(), 1);
        for part in ["calc.py", "fait", "0.03 USD"] {
            assert!(sent[0].contains(part), "{part}: {}", sent[0]);
        }
        assert!(all.host.workers.borrow().is_empty());
        assert_eq!(*all.deps.finished.borrow(), ["codex"]);
    })
    .await;
}

/// act ids are prefixed with the worker id so two workers never collide
#[tokio::test]
async fn act_ids_are_prefixed_with_the_worker() {
    run(async {
        let all = setup();
        let Delegated { id, .. } = all.delegate(review("codex"));
        all.runs(1).await;
        all.run(0).push(WorkerEvent::Act { id: "item_1".into(), tool: "Bash".into(), detail: "ls".into() });
        all.run(0).push(WorkerEvent::ActDone { id: "item_1".into(), ok: true, output: None, pictures: Vec::new() });
        until(|| !all.host.events("act_done").is_empty()).await;
        let (act, done) = (&all.host.events("act")[0], &all.host.events("act_done")[0]);
        assert_eq!(act["id"], format!("{id}:item_1"));
        assert_eq!(done["id"], format!("{id}:item_1"));
        assert_eq!(act["who"], id);
    })
    .await;
}

/// passes the model of the request, else the settings one
#[tokio::test]
async fn passes_the_model_asked_else_the_settings_one() {
    run(async {
        let all = setup_with(Deps { model: "from-settings", ..Deps::default() });
        all.delegate(DelegateRequest { model: Some("asked".into()), ..review("codex") });
        all.delegate(review("codex"));
        all.runs(2).await;
        assert_eq!([all.run(0).options.model.clone(), all.run(1).options.model.clone()], [Some("asked".into()), Some("from-settings".into())]);

        let bad = setup_with(Deps { model: "--yolo", ..Deps::default() });
        bad.delegate(review("codex"));
        bad.runs(1).await;
        assert_eq!(bad.run(0).options.model, None, "a setting that reads as an option is not passed");
    })
    .await;
}

/// a failed run sends a failure report
#[tokio::test]
async fn a_failed_run_sends_a_failure_report() {
    run(async {
        let all = setup();
        all.delegate(task("codex"));
        all.runs(1).await;
        all.run(0).push(end(false, "", Some("boom")));
        until(|| all.host.left()).await;
        assert!(all.host.texts()[0].contains("boom"));
        assert_eq!(all.host.events("leave")[0]["ok"], false);
    })
    .await;
}

/// a driver that throws at start still sends a failure report and leaves
#[tokio::test]
async fn a_driver_that_panics_at_start_still_reports_and_leaves() {
    run(async {
        let all = setup_with(Deps { broken: true, ..Deps::default() });
        all.delegate(task("codex"));
        until(|| all.host.left()).await;
        let sent = all.host.texts();
        assert!(sent.len() == 1 && sent[0].contains("spawn ENOENT"), "{sent:?}");
        assert_eq!(all.listed(), 0);
    })
    .await;
}

/// a run that fails inside the registry is stopped and still reports its failure
#[tokio::test]
async fn a_failure_inside_the_registry_is_still_reported() {
    run(async {
        let all = setup_with(Deps { model_fails: true, ..Deps::default() });
        all.delegate(task("codex"));
        until(|| all.host.left()).await;
        assert_eq!(all.deps.runs.borrow().len(), 0);
        let sent = all.host.texts();
        assert!(sent.len() == 1 && sent[0].contains("settings unreadable"), "{sent:?}");
        assert_eq!(all.host.kinds(), ["hire", "report", "leave"]);
        assert_eq!(all.listed(), 0);
    })
    .await;
}

/// stopSession kills the run and sends nothing
#[tokio::test]
async fn stop_session_kills_the_run_and_sends_nothing() {
    run(async {
        let all = setup();
        all.delegate(task("codex"));
        all.runs(1).await;
        all.workers.stop_session("s1");
        assert!(all.run(0).stopped.get());
        until(|| all.host.left()).await;
        assert!(all.host.texts().is_empty());
        assert_eq!(all.listed(), 0);
    })
    .await;
}

#[tokio::test]
async fn a_worker_stopped_before_its_program_started_starts_none() {
    run(async {
        let all = setup();
        all.delegate(task("codex"));
        all.workers.stop_session("s1");
        until(|| all.host.left()).await;
        assert!(all.deps.runs.borrow().is_empty() && all.host.texts().is_empty());
    })
    .await;
}

/// stop ends one worker by id, and says false for an unknown one
#[tokio::test]
async fn stop_ends_one_worker_by_id() {
    run(async {
        let all = setup();
        let first = all.delegate(review("codex"));
        all.delegate(review("codex"));
        all.runs(2).await;
        assert!(!all.workers.stop("s1", "nope"));
        assert!(!all.workers.stop("s2", &first.id), "not another session's");
        assert!(all.workers.stop("s1", &first.id));
        until(|| all.listed() == 1).await;
        assert_eq!([all.run(0).stopped.get(), all.run(1).stopped.get()], [true, false]);
        assert!(all.host.texts().is_empty());
        all.workers.stop_all();
        assert!(all.run(1).stopped.get());
    })
    .await;
}

/// a host that vanished mid-run (session forgotten) gets nothing and nothing throws
#[tokio::test]
async fn a_vanished_host_gets_nothing() {
    run(async {
        let all = setup();
        all.delegate(task("codex"));
        all.runs(1).await;
        let before = all.host.recorded.borrow().len();
        all.deps.gone.set(true);
        all.run(0).push(WorkerEvent::Say { text: "seul".into() });
        all.run(0).push(done("fini", &[]));
        until(|| all.listed() == 0).await;
        assert_eq!(all.host.recorded.borrow().len(), before);
        assert!(all.host.texts().is_empty());
    })
    .await;
}

/// a send that throws is caught
#[tokio::test]
async fn a_send_that_panics_is_caught() {
    run(async {
        let all = setup_with(Deps { host: Rc::new(FakeHost { send_fails: true, ..FakeHost::default() }), ..Deps::default() });
        all.delegate(task("codex"));
        all.runs(1).await;
        all.run(0).push(done("fini", &[]));
        until(|| all.host.left()).await;
        assert_eq!((all.host.kinds(), all.listed()), (vec!["hire".to_owned(), "report".to_owned(), "leave".to_owned()], 0));
    })
    .await;
}

fn moved(first: &'static str, then: &'static str) -> Deps {
    Deps { fingerprints: RefCell::new([first, then].into()), ..Deps::default() }
}

async fn report_of(all: &Setup, last: WorkerEvent) -> Vec<String> {
    all.runs(1).await;
    all.run(0).push(last);
    until(|| !all.host.texts().is_empty()).await;
    all.host.texts()[0].split("\n\n").map(str::to_owned).collect()
}

/// the review fingerprint warning tops the report when the folder moved
#[tokio::test]
async fn warns_first_when_a_reviewed_folder_moved() {
    run(async {
        let all = setup_with(moved("a", "b"));
        all.delegate(review("codex"));
        let sections = report_of(&all, done("rien à signaler", &[])).await;
        assert_eq!(sections[1], st().workers.moved);
        assert_eq!(sections[2], "rien à signaler");
    })
    .await;
}

/// a review whose folder did not move has no warning
#[tokio::test]
async fn says_nothing_of_a_folder_that_did_not_move() {
    run(async {
        let all = setup_with(moved("a", "a"));
        all.delegate(review("codex"));
        assert_eq!(report_of(&all, done("rien à signaler", &[])).await[1], "rien à signaler");
    })
    .await;
}

fn files(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
    entries.iter().map(|&(name, digest)| (name.to_owned(), digest.to_owned())).collect()
}

/// a task that touched the git hooks or the agent settings says so right under the title
#[tokio::test]
async fn names_the_control_files_a_task_touched_under_the_title() {
    run(async {
        let snapshots = [files(&[(".git/config", "a")]), files(&[(".git/config", "b"), (".git/hooks/pre-commit", "c")])];
        let all = setup_with(Deps { snapshots: RefCell::new(snapshots.into()), ..Deps::default() });
        all.delegate(task("codex"));
        let warning = report_of(&all, done("fait", &["calc.py", ".claude/settings.json"])).await[1].clone();
        for file in [".claude/settings.json", ".git/config", ".git/hooks/pre-commit"] {
            assert!(warning.contains(file), "{file}: {warning}");
        }
        assert!(!warning.contains("calc.py"), "{warning}");
    })
    .await;
}

/// a task that left the control files alone has no such warning
#[tokio::test]
async fn has_no_warning_for_control_files_left_alone() {
    run(async {
        let all = setup_with(Deps { control: Some(files(&[(".git/config", "a")])), ..Deps::default() });
        all.delegate(task("codex"));
        assert_eq!(report_of(&all, done("fait", &[])).await[1], "fait");
    })
    .await;
}

/// names skip the sub-agents and workers already in the session
#[tokio::test]
async fn names_skip_those_taken() {
    run(async {
        let all = setup_with(Deps { host: Rc::new(FakeHost { names: vec!["Codex".into()], ..FakeHost::default() }), ..Deps::default() });
        assert_eq!(all.delegate(review("codex")).name, "Codex 2");
        assert_eq!(all.delegate(review("codex")).name, "Codex 3");
    })
    .await;
}

/// clips at 8000 characters and counts denied commands
#[test]
fn the_report_is_clipped_and_counts_denied_commands() {
    let long = "x".repeat(20_000);
    let report = Report { name: "Ada", kind: Some(&WorkerKind::Task), ok: true, text: &long, files: &["a.ts".to_owned()], denied: 2, ..Report::default() };
    let text = worker_report(report);
    assert!(text::len(&text) <= REPORT_MAX + 500);
    for part in ["2", "a.ts", "Ada"] {
        assert!(text.contains(part), "{part}");
    }
}

/// finds worker hires without a leave
#[test]
fn finds_the_workers_that_never_left() {
    let hire = |id: &str, worker: Option<&str>| OfficeEvent::Hire {
        id: id.into(),
        r#type: "review".into(),
        name: "Bob".into(),
        task: "t".into(),
        prompt: "t".into(),
        workflow: None,
        worker: worker.map(str::to_owned),
    };
    let leave = OfficeEvent::Leave { who: "w2".into(), ok: true, tokens: Num(0.0), tools: Num(0.0), ms: Num(0.0), failure: None };
    assert_eq!(orphan_worker_ids(&[hire("w1", Some("codex")), hire("w2", Some("gemini")), leave, hire("s1", None)]), ["w1"]);
}

fn picture() -> WorkerEvent {
    let header = [&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13][..], b"IHDR", &[0, 0, 4, 0xe6, 0, 0, 4, 0xe6]].concat();
    WorkerEvent::Picture { picture: ImageUpload { media_type: ImageType::Png, data: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, header) } }
}

fn refusal_of(by: &str, cause: &str, reason: &str) -> Value {
    json!({ "by": by, "cause": cause, "reason": reason })
}

/// keeps each picture the run made, shows it in the conversation with its size, and gives its path in the report
#[tokio::test]
async fn keeps_and_shows_each_picture() {
    run(async {
        let all = setup();
        all.delegate(image("codex"));
        all.runs(1).await;
        let worker = all.run(0);
        assert_eq!(worker.options.kind, WorkerKind::Image);
        worker.push(WorkerEvent::Act { id: "g1".into(), tool: "Image generation".into(), detail: "Image generation".into() });
        worker.push(WorkerEvent::ActDone { id: "g1".into(), ok: true, output: None, pictures: Vec::new() });
        worker.push(picture());
        worker.push(end(true, "Un carré bleu.", None));
        until(|| all.host.left()).await;
        assert_eq!(all.deps.saved.borrow().len(), 1);
        assert_eq!(
            all.host.events("files"),
            [json!({ "k": "files", "who": "chef", "caption": (st().workers.image_caption)("Codex"),
                "generated": { "run": "w1", "by": "codex", "prompt": "un carré bleu", "width": 1254, "height": 1254 },
                "files": [{ "title": "p1.png", "stored": "p1.png", "image": true, "size": 24 }] })]
        );
        let sent = all.host.sent.borrow().clone();
        assert!(sent[0].0.contains("/data/attachments/p1.png") && sent[0].0.contains("Un carré bleu."));
        assert!(sent[0].1, "Claude reads the report; the thread shows the picture instead");
        assert_eq!(all.host.events("leave"), [json!({ "k": "leave", "who": "w1", "ok": true, "tokens": 0, "tools": 1, "ms": 0 })]);
    })
    .await;
}

/// fails when the run ended without a picture and no other agent draws
#[tokio::test]
async fn fails_without_a_picture_or_another_agent() {
    run(async {
        let all = setup_with(Deps { clis: vec!["codex", "kimi"], ..Deps::default() });
        all.delegate(image("codex"));
        all.runs(1).await;
        all.run(0).push(end(true, "Je ne peux pas.", None));
        until(|| all.host.left()).await;
        assert_eq!(all.deps.runs.borrow().len(), 1, "Kimi draws nothing: no relay to it");
        assert!(all.host.texts()[0].contains(st().workers.no_image));
        let failure = refusal_of("codex", "noImage", "Je ne peux pas.");
        assert_eq!(all.host.events("leave"), [json!({ "k": "leave", "who": "w1", "ok": false, "tokens": 0, "tools": 0, "failure": failure, "ms": 0 })]);
    })
    .await;
}

/// keeps the words of the agent that refused when another takes over, for the session and for the thread
#[tokio::test]
async fn keeps_the_words_of_the_agent_that_refused() {
    run(async {
        let all = setup();
        all.delegate(image("codex"));
        all.runs(1).await;
        let refused = "Ce personnage est protégé, je ne le dessine pas.";
        all.run(0).push(end(true, refused, None));
        all.runs(2).await;
        all.run(1).push(end(false, "", Some("HTTP 429")));
        until(|| all.host.left()).await;
        let sent = &all.host.texts()[0];
        assert!(sent.find("Codex").unwrap() < sent.find(refused).unwrap() && sent.contains("HTTP 429"), "{sent}");
        assert_eq!(all.host.events("say")[0]["relay"], json!({ "to": "gemini", "failure": refusal_of("codex", "noImage", refused) }));
        assert_eq!(all.host.events("leave")[0]["failure"], refusal_of("gemini", "limit", "HTTP 429"));
    })
    .await;
}

/// says nothing failed when the user stopped it
#[tokio::test]
async fn says_nothing_failed_when_stopped() {
    run(async {
        let all = setup();
        all.delegate(image("codex"));
        all.runs(1).await;
        all.workers.stop("s1", "w1");
        until(|| all.host.left()).await;
        assert_eq!(all.host.events("leave"), [json!({ "k": "leave", "who": "w1", "ok": false, "tokens": 0, "tools": 0, "ms": 0 })]);
        assert!(all.host.texts().is_empty());
        assert_eq!(all.deps.runs.borrow().len(), 1, "no other agent takes over");
    })
    .await;
}

/// hands over to the next agent that draws, in the accounts’ order, and says so
#[tokio::test]
async fn hands_over_in_the_accounts_order() {
    run(async {
        let all = setup_with(Deps { clis: vec!["codex", "gemini", "opencode"], order: vec!["opencode".into(), "codex".into()], ..Deps::default() });
        all.delegate(DelegateRequest { model: Some("gpt-5.5".into()), ..image("codex") });
        all.runs(1).await;
        all.run(0).push(end(false, "", None));
        all.runs(2).await;
        assert_eq!(all.run(1).cli, "opencode", "the order says OpenCode before the others");
        assert_eq!(all.run(1).options.model, None, "a model is the first agent's own");
        assert_eq!(all.workers.list("s1")[0].worker, "opencode");
        all.run(1).push(end(true, "rien", None));
        all.runs(3).await;
        assert_eq!(all.run(2).cli, "gemini");
        all.run(2).push(picture());
        all.run(2).push(end(true, "Fait.", None));
        until(|| all.host.left()).await;
        let says = all.host.events("say");
        let text = |at: usize| says[at]["text"].as_str().unwrap().to_owned();
        assert_eq!(says.len(), 2);
        assert!(text(0).find("Codex").unwrap() < text(0).find("OpenCode").unwrap());
        assert!(text(1).find("OpenCode").unwrap() < text(1).find("Gemini").unwrap());
        assert_eq!([&says[0]["renamed"], &says[1]["renamed"]], ["OpenCode", "Gemini"], "its card takes the name of who draws now");
        let sent = &all.host.texts()[0];
        assert!(sent.find("Codex").unwrap() < sent.find("OpenCode").unwrap() && sent.find("OpenCode").unwrap() < sent.find("Fait.").unwrap(), "{sent}");
        assert_eq!(all.host.events("files")[0]["generated"]["by"], "gemini");
        assert_eq!(all.host.events("leave"), [json!({ "k": "leave", "who": "w1", "ok": true, "tokens": 0, "tools": 0, "ms": 0 })]);
        assert_eq!(*all.deps.finished.borrow(), ["codex", "opencode", "gemini"]);
    })
    .await;
}

/// a chosen agent draws first, and alone when the settings say no relay
#[tokio::test]
async fn a_chosen_agent_draws_alone_without_relay() {
    run(async {
        let all = setup_with(Deps { chosen: Some(ImageAgentChoice::Gemini), no_relay: true, ..Deps::default() });
        assert_eq!(all.workers.image_workers(), ["gemini"]);
        all.delegate(image("gemini"));
        all.runs(1).await;
        assert_eq!(all.run(0).cli, "gemini");
        all.run(0).push(end(true, "rien", None));
        until(|| all.host.left()).await;
        assert_eq!(all.deps.runs.borrow().len(), 1, "no relay to Codex");
        assert!(all.host.texts()[0].contains(st().workers.no_image));
    })
    .await;
}

/// a chosen agent hands over to the others when the relay is on
#[test]
fn a_chosen_agent_hands_over_with_relay() {
    let all = setup_with(Deps { clis: vec!["codex", "gemini", "opencode"], chosen: Some(ImageAgentChoice::Opencode), order: vec!["gemini".into()], ..Deps::default() });
    assert_eq!(all.workers.image_workers(), ["opencode", "gemini", "codex"]);
}

/// a task never hands over: only an image does
#[tokio::test]
async fn a_task_never_hands_over() {
    run(async {
        let all = setup();
        all.delegate(task("codex"));
        all.runs(1).await;
        all.run(0).push(end(false, "", None));
        until(|| all.host.left()).await;
        assert_eq!(all.deps.runs.borrow().len(), 1);
        assert!(!all.host.sent.borrow()[0].1, "a task's report shows in the thread, as before");
    })
    .await;
}

/// lists the agents that draw in the accounts’ order, then the others
#[test]
fn lists_the_agents_that_draw_in_order() {
    let all = setup_with(Deps { clis: vec!["codex", "gemini", "kimi", "opencode"], order: vec!["gemini".into()], ..Deps::default() });
    assert_eq!(all.workers.image_workers(), ["gemini", "codex", "opencode"]);
    assert!(setup_with(Deps { clis: vec!["kimi", "custom"], ..Deps::default() }).workers.image_workers().is_empty());
}

/// runs alongside a writing task: it writes nothing
#[tokio::test]
async fn an_image_runs_alongside_a_writing_task() {
    run(async {
        let all = setup();
        all.delegate(task("codex"));
        all.delegate(image("codex"));
        all.runs(2).await;
    })
    .await;
}
