//! The tests of the old `sessions.test.ts` on limits, relays and changes of agent, on one session.

use std::cell::{Cell, RefCell};
use std::ops::Deref;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::{LocalBoxFuture, ready};
use serde_json::{Value, json};
use shared::types::{
    AttentionKind, ImageUpload, Num, OfficeEvent, PermissionMode, Quota, RunEnd, ServerMessage, SessionInfo, SlashCommand, SwitchReason, TuneChange, WorkerOption,
};

use super::Switched;
use crate::base::json::Json;
use crate::claude::process::{ElicitationAnswer, LaunchOptions, PermissionAnswer, ProcessHandle, ProcessHandlers};
use crate::claude::stream::normalizer::AgentLaunch;
use crate::i18n::st;
use crate::sessions::session::core::tests::{Context, Deps, FakeProcess, init, local, result, text_message, wait};
use crate::sessions::session::{Session, SessionDeps, TurnEnd, new_session_info};
use crate::sessions::store::log::SessionLog;

/// When the limit of the rate-limit-hit fixture resets.
const RESET: f64 = 1_794_002_400_000.0;
const NOW: f64 = 1_790_000_000_000.0;
const HOUR: f64 = 3_600_000.0;

/// The fake deps of the session's tests, with what the limits and the changes of agent ask.
struct Rig {
    base: Rc<Deps>,
    off: RefCell<Vec<&'static str>>,
    known_reset: Cell<Option<f64>>,
    pauses_changed: Cell<u32>,
    /// the control requests its processes refuse
    refused: Rc<RefCell<Vec<&'static str>>>,
}

/// A scripted process that refuses some control requests, as an agent does a mode it takes only at start.
struct Refusing(Rc<dyn ProcessHandle>, Rc<RefCell<Vec<&'static str>>>);

impl ProcessHandle for Refusing {
    fn alive(&self) -> bool {
        self.0.alive()
    }
    fn send(&self, text: &str, images: &[ImageUpload]) -> bool {
        self.0.send(text, images)
    }
    fn answer_permission(&self, request_id: &str, answer: PermissionAnswer) {
        self.0.answer_permission(request_id, answer);
    }
    fn answer_elicitation(&self, request_id: &str, answer: ElicitationAnswer) {
        self.0.answer_elicitation(request_id, answer);
    }
    fn refuse_control(&self, request_id: &str) {
        self.0.refuse_control(request_id);
    }
    fn interrupt(&self) {
        self.0.interrupt();
    }
    fn control(&self, request: Json) -> LocalBoxFuture<'static, Result<Json, String>> {
        let no = self.1.borrow().iter().any(|subtype| request.get("subtype") == Some(&json!(subtype)));
        let answer = self.0.control(request);
        if no { Box::pin(ready(Err("refused".to_owned()))) } else { answer }
    }
    fn stop(&self, grace: Duration) -> LocalBoxFuture<'static, ()> {
        self.0.stop(grace)
    }
}

struct Shared(Rc<Rig>);

impl SessionDeps for Shared {
    fn spawn_process(&self, launch: LaunchOptions, handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String> {
        Ok(Rc::new(Refusing(self.0.base.spawn_process(launch, handlers)?, self.0.refused.clone())))
    }
    fn log(&self) -> SessionLog {
        self.0.base.log()
    }
    fn broadcast(&self, message: ServerMessage) {
        self.0.base.broadcast(message);
    }
    fn persist(&self) {}
    fn on_init_commands(&self, _names: Vec<String>) {}
    fn on_command_details(&self, _commands: Vec<SlashCommand>) {}
    fn on_quota(&self, _quota: Quota) {}
    fn allowed_directory(&self, cwd: &str) -> Option<String> {
        self.0.base.allowed_directory(cwd)
    }
    fn save_image(&self, image: &ImageUpload) -> Result<String, String> {
        self.0.base.save_image(image)
    }
    fn live_count(&self) -> usize {
        self.0.base.live_count()
    }
    fn max_live(&self) -> usize {
        self.0.base.max_live()
    }
    fn idle_ms(&self) -> u64 {
        self.0.base.idle_ms()
    }
    fn agent_launch(&self, _cwd: &str, _conversation: &str, _agent: &str) -> Option<AgentLaunch> {
        None
    }
    fn upload_path(&self, id: &str) -> Option<PathBuf> {
        self.0.base.upload_path(id)
    }
    fn on_attention(&self, kind: AttentionKind, session: &SessionInfo) {
        self.0.base.on_attention(kind, session);
    }
    fn on_turn_end(&self, session: &SessionInfo, how: TurnEnd) {
        self.0.base.on_turn_end(session, how);
    }
    fn now(&self) -> f64 {
        self.0.base.now()
    }
    fn grace_ms(&self) -> u64 {
        self.0.base.grace_ms()
    }
    fn agent_off(&self, provider: &str) -> bool {
        self.0.off.borrow().contains(&provider)
    }
    fn known_reset(&self) -> Option<f64> {
        self.0.known_reset.get()
    }
    fn on_pause_changed(&self) {
        self.0.pauses_changed.set(self.0.pauses_changed.get() + 1);
    }
}

struct Test {
    context: Context,
    rig: Rc<Rig>,
}

impl Deref for Test {
    type Target = Context;
    fn deref(&self) -> &Context {
        &self.context
    }
}

fn open(rig: &Rc<Rig>, id: &str) -> Rc<Session> {
    let folder = rig.base.dir.path().join("project-a");
    let info = new_session_info(id, "Ada", &folder.to_string_lossy(), "", "auto", rig.base.now());
    Session::new(info, Rc::new(Shared(rig.clone())))
}

impl Test {
    fn at(now: f64) -> Self {
        let base = Context::new().deps;
        base.clock.set(Some(now));
        let rig = Rc::new(Rig { base: base.clone(), off: RefCell::default(), known_reset: Cell::default(), pauses_changed: Cell::default(), refused: Rc::default() });
        let session = open(&rig, "s1");
        Self { context: Context { deps: base, session }, rig }
    }

    fn new() -> Self {
        Self::at(NOW)
    }

    /// A session on Claude whose first message has left.
    fn on_claude(now: f64, message: &str) -> Self {
        let test = Self::at(now);
        test.send(message);
        test
    }

    /// A session on an agent whose first message has left.
    fn on_agent(agent: &str, message: &str) -> Self {
        let test = Self::new();
        test.session.set().info.provider = Some(agent.to_owned());
        test.send(message);
        test
    }

    fn clock(&self, now: f64) {
        self.deps.clock.set(Some(now));
    }

    /// Everything the processes were sent, in the order they were started.
    fn all_sent(&self) -> Vec<String> {
        self.deps.processes.borrow().iter().flat_map(|process| process.sent()).collect()
    }

    /// The button that moves it to another agent (SessionManager.switchByHand).
    fn by_hand(&self, to: &str) -> Switched {
        let reason = if self.session.paused() { SwitchReason::Limit } else { SwitchReason::User };
        self.session.switch_provider(to, reason, true)
    }

    fn notes(&self) -> Vec<String> {
        self.events().into_iter().filter_map(|ev| if let OfficeEvent::Note { text } = ev { Some(text) } else { None }).collect()
    }

    fn takes_over(&self) -> Vec<String> {
        self.notes().into_iter().filter(|note| note.contains("prend la suite")).collect()
    }
}

/// The agent a process was launched for ("claude" for Claude Code).
fn provider_of(process: &FakeProcess) -> &str {
    process.launch.acp.as_ref().map_or("claude", |acp| acp.provider.as_str())
}

/// The agent says which conversation of its own it holds.
fn conversation(process: &FakeProcess, id: &str) {
    (process.launch.acp.as_ref().expect("an agent").on_conversation)(id.to_owned());
}

/// A whole turn that answers `text`.
fn turn(process: &FakeProcess, conversation: &str, text: &str) {
    process.emit(init(conversation));
    process.emit(text_message(text));
    process.emit(result(text));
}

fn failed(process: &FakeProcess) {
    process.emit(json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": "boom", "duration_ms": 5 }));
}

/// The turn under way stops on the agent's own limit, which resets at `resets_at` (seconds) when it says.
fn limit(process: &FakeProcess, resets_at: Option<f64>) {
    process.emit(init("s1"));
    let mut info = json!({ "status": "rejected", "rateLimitType": "five_hour" });
    if let Some(resets_at) = resets_at {
        info["resetsAt"] = json!(resets_at);
    }
    process.emit(json!({ "type": "rate_limit_event", "rate_limit_info": info }));
    process.emit(json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": "429 Too Many Requests", "duration_ms": 5, "limit": true }));
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({ "type": "assistant", "parent_tool_use_id": null, "message": { "id": "a", "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }] } })
}

fn tool_result(id: &str) -> Value {
    json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": id, "content": "ok" }] } })
}

fn sub_agent() -> Value {
    tool_use("task-1", "Agent", json!({ "subagent_type": "general-purpose", "description": "look", "prompt": "p", "run_in_background": true }))
}

fn wake_up(process: &FakeProcess) {
    process.emit(tool_use("w1", "ScheduleWakeup", json!({ "delaySeconds": 1200, "prompt": "/loop check the deploy", "reason": "r" })));
    process.emit(tool_result("w1"));
}

fn run(test: &Test) {
    test.session.set().info.trigger = Some(serde_json::from_value(json!({ "id": "abcdef1234", "name": "Nightly" })).unwrap());
}

fn resume(text: &str) -> bool {
    text.starts_with("La limite est repartie à zéro: reprends où tu en étais.")
}

// The usage limit.

/// resumes once only when the limit is hit again during the pause, and tells the wake-ups it had planned
#[tokio::test(start_paused = true)]
async fn resumes_once_only_when_the_limit_is_hit_again() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "/loop check the deploy");
        wake_up(&test.process(0));
        test.process(0).feed_part("rate-limit-hit", 1, None);
        test.process(0).feed_part("rate-limit-hit", 1, None);
        assert_eq!(test.session.paused_until(), Some(RESET));
        assert_eq!(test.info().paused_crons, Some(Num(1.0)));
        // the process went away during the pause, and its wake-ups with it
        test.process(0).exit(Some(0), None, "");
        test.session.resume_after_limit();
        test.session.resume_after_limit();
        let resumes: Vec<String> = test.all_sent().into_iter().filter(|text| resume(text)).collect();
        assert_eq!(resumes.len(), 1);
        assert!(resumes[0].ends_with("Tu avais 1 réveil prévu (CronCreate, /loop): recrée ceux qui servent encore."), "{}", resumes[0]);
    })
    .await;
}

/// resumes at once when the user asks, and sends the queue with it
#[tokio::test(start_paused = true)]
async fn resumes_at_once_when_the_user_asks() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.process(0).feed("rate-limit-hit");
        assert_eq!(test.state(), "wait");
        test.send("now please");
        assert_eq!(test.all_sent().len(), 1, "nothing reaches Claude during the pause");
        assert_eq!(test.queued(), ["now please"]);
        test.session.send_now().unwrap();
        let last = test.all_sent().pop().unwrap();
        assert!(resume(&last) && last.ends_with("\n\nnow please"), "{last}");
        assert_eq!(test.session.paused_until(), None);
        assert_eq!(test.rig.pauses_changed.get(), 2, "the timer is set again when it pauses and when it is lifted");
    })
    .await;
}

/// asks for no wake-up again when its process lived through the pause
#[tokio::test(start_paused = true)]
async fn asks_for_no_wake_up_again_when_its_process_lived() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "/loop check the deploy");
        wake_up(&test.process(0));
        test.process(0).feed_part("rate-limit-hit", 1, None);
        test.session.resume_after_limit();
        assert_eq!(test.all_sent().pop().unwrap(), "La limite est repartie à zéro: reprends où tu en étais.");
    })
    .await;
}

/// is lifted by a turn that went through meanwhile, which resumes the work the limit cut
#[tokio::test(start_paused = true)]
async fn is_lifted_by_a_turn_that_went_through_meanwhile() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.process(0).feed("rate-limit-hit");
        test.process(0).feed("simple-turn");
        assert_eq!(test.session.paused_until(), None);
        assert!(resume(&test.all_sent().pop().unwrap()));
    })
    .await;
}

/// is lifted when the session is closed, and what it queued leaves with the next message
#[tokio::test(start_paused = true)]
async fn is_lifted_when_the_session_is_closed() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.process(0).feed("rate-limit-hit");
        test.send("queued");
        test.session.clone().close(None).await;
        assert_eq!(test.session.paused_until(), None);
        test.send("back");
        assert_eq!(test.all_sent().pop().unwrap(), "queued\n\nback");
    })
    .await;
}

/// sends no resume before a /clear queued during the pause
#[tokio::test(start_paused = true)]
async fn sends_no_resume_before_a_queued_clear() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.process(0).feed("rate-limit-hit");
        test.send("/clear");
        test.session.resume_after_limit();
        assert_eq!(test.all_sent().pop().unwrap(), "/clear");
        assert!(!test.all_sent().iter().any(|text| resume(text)));
        assert_eq!(test.info().queued, None);
    })
    .await;
}

/// pauses again for a minute when no process can start at the reset
#[tokio::test(start_paused = true)]
async fn pauses_again_when_no_process_can_start() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "/loop check the deploy");
        test.deps.max_live.set(1);
        wake_up(&test.process(0));
        test.process(0).feed_part("rate-limit-hit", 1, None);
        test.process(0).exit(Some(0), None, "");
        let other = open(&test.rig, "s2");
        other.send("busy elsewhere", Vec::new(), Vec::new(), false).unwrap();
        test.session.resume_after_limit();
        assert_eq!(test.processes(), 2);
        assert_eq!(test.session.paused_until(), Some(RESET - HOUR));
        assert_eq!(test.info().paused_crons, Some(Num(1.0)), "its wake-ups are still to be made again");
        assert_eq!(test.info().queued, None);
        assert!(!test.notes().is_empty(), "the thread says why");
    })
    .await;
}

/// stops a trigger’s time cap during the pause
#[tokio::test(start_paused = true)]
async fn stops_a_time_cap_during_the_pause() {
    local(async {
        let start = RESET - 2.0 * HOUR;
        let test = Test::at(start);
        run(&test);
        test.session.limit(0.0, 30.0);
        test.send("go");
        let minutes = async |from: &mut f64, minutes: u64| {
            *from += (minutes * 60_000) as f64;
            test.clock(*from);
            wait(minutes * 60_000).await;
        };
        let mut now = start;
        minutes(&mut now, 10).await;
        test.process(0).feed("rate-limit-hit");
        minutes(&mut now, 60).await;
        assert_ne!(test.state(), "closed", "the pause is not time worked");
        test.session.resume_after_limit();
        minutes(&mut now, 19).await;
        assert_ne!(test.state(), "closed");
        minutes(&mut now, 2).await;
        assert_eq!(test.state(), "closed");
    })
    .await;
}

/// waits five hours when the reset is unknown
#[tokio::test(start_paused = true)]
async fn waits_five_hours_when_the_reset_is_unknown() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.process(0).feed_part("rate-limit-hit", 2, None);
        assert_eq!(test.session.paused_until(), Some(RESET - HOUR + 5.0 * HOUR));
    })
    .await;
}

/// waits a quarter of an hour when the reset it is given has already passed
#[tokio::test(start_paused = true)]
async fn waits_a_quarter_of_an_hour_when_the_reset_has_passed() {
    local(async {
        let test = Test::on_claude(RESET + HOUR, "go");
        test.process(0).feed("rate-limit-hit");
        assert_eq!(test.session.paused_until(), Some(RESET + HOUR + 15.0 * 60_000.0));
    })
    .await;
}

/// keeps a trigger’s run open through the pause, and tells no one it finished
#[tokio::test(start_paused = true)]
async fn keeps_a_run_open_through_the_pause() {
    local(async {
        let test = Test::at(RESET - 2.0 * HOUR);
        run(&test);
        test.send("go");
        test.process(0).feed("rate-limit-hit");
        wait(3_601_000).await;
        assert_ne!(test.state(), "closed");
        assert!(!test.deps.attention.borrow().contains(&AttentionKind::Finished));
    })
    .await;
}

/// takes the five-hour reset of the last usage known when the limit does not say it
#[tokio::test(start_paused = true)]
async fn takes_the_reset_of_the_last_usage_known() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.rig.known_reset.set(Some(RESET));
        test.process(0).feed_part("rate-limit-hit", 2, None);
        assert_eq!(test.session.paused_until(), Some(RESET));
    })
    .await;
}

/// cut by the usage limit, and by its cap
#[tokio::test(start_paused = true)]
async fn a_run_says_it_was_cut_by_the_limit_or_by_its_cap() {
    local(async {
        let test = Test::at(RESET - HOUR);
        run(&test);
        test.send("go");
        test.process(0).feed("rate-limit-hit");
        assert!(test.session.paused());
        assert_eq!(test.info().run_end, Some(RunEnd::Limited));
        let capped = Test::at(RESET - HOUR);
        run(&capped);
        capped.session.limit(0.0, 1.0);
        capped.send("go");
        wait(60_001).await;
        assert_eq!((capped.state(), capped.info().run_end), ("closed".to_owned(), Some(RunEnd::Capped)));
    })
    .await;
}

/// Another account takes over a paused session: its process stops first, and it goes on on a new one.
#[tokio::test(start_paused = true)]
async fn goes_on_elsewhere_once_its_process_is_gone() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        assert!(!test.session.resume_elsewhere("Other account."), "not paused");
        test.process(0).feed("rate-limit-hit");
        test.process(0).emit(sub_agent());
        assert!(!test.session.resume_elsewhere("Other account."), "a sub-agent would die with the process");
        test.process(0).emit(tool_result("task-1"));
        test.process(0).emit(result("done"));
        // that turn went through: the limit cuts the next one again
        test.process(0).feed_part("rate-limit-hit", 1, None);
        test.process(0).lingers.set(true);
        let sent = test.all_sent().len();
        assert!(test.session.resume_elsewhere("Other account."));
        assert_eq!(test.all_sent().len(), sent, "nothing is written to the process that goes");
        test.process(0).exit(Some(0), None, "");
        assert_eq!(test.processes(), 2);
        assert!(resume(&test.process(1).last_sent()));
        assert_eq!(test.session.paused_until(), None);
    })
    .await;
}

/// The same when its process was released meanwhile: the thread says where it goes on.
#[tokio::test(start_paused = true)]
async fn goes_on_elsewhere_at_once_without_a_process() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.process(0).feed("rate-limit-hit");
        test.process(0).exit(Some(0), None, "");
        assert!(test.session.resume_elsewhere("Other account."));
        assert!(test.notes().contains(&"Other account.".to_owned()));
        assert!(resume(&test.process(1).last_sent()));
        test.session.clone().close(None).await;
        assert!(!test.session.resume_elsewhere("Other account."), "closed");
    })
    .await;
}

// A session handed over to another provider.

/// switch while waiting: Claude stops, Codex starts with the conversation so far
#[tokio::test(start_paused = true)]
async fn switch_while_waiting() {
    local(async {
        let test = Test::on_claude(NOW, "Fix the login form");
        turn(&test.process(0), "s1", "I fixed it.");
        assert_eq!(test.session.switch_provider("codex", SwitchReason::Limit, false), Switched::Now);
        assert!(!test.process(0).alive.get());
        let info = test.info();
        assert_eq!(info.provider.as_deref(), Some("codex"));
        assert_eq!(info.limit_origin.map(|origin| (origin.agent, origin.back_at)), Some(("claude".to_owned(), None)));
        assert_eq!(provider_of(&test.process(1)), "codex");
        let told = test.process(1).last_sent();
        assert!(told.starts_with("Tu reprends une session commencée avec Claude"), "{told}");
        assert!(told.contains("Utilisateur : Fix the login form") && told.contains("Claude : I fixed it."), "{told}");
        assert_eq!(test.takes_over().len(), 1);
    })
    .await;
}

/// switch during a turn waits for its end
#[tokio::test(start_paused = true)]
async fn switch_during_a_turn_waits_for_its_end() {
    local(async {
        let test = Test::on_claude(NOW, "go");
        test.process(0).emit(init("s1"));
        assert_eq!(test.session.switch_provider("codex", SwitchReason::Limit, false), Switched::AfterTurn);
        wait(30).await;
        assert_eq!((test.processes(), test.process(0).alive.get()), (1, true));
        test.process(0).emit(result("done"));
        assert_eq!(test.processes(), 2);
        assert_eq!(provider_of(&test.process(1)), "codex");
    })
    .await;
}

/// a switch waiting for a sub-agent happens once the sub-agent is gone
#[tokio::test(start_paused = true)]
async fn a_switch_waits_for_a_sub_agent() {
    local(async {
        let test = Test::on_claude(NOW, "go");
        test.process(0).emit(init("s1"));
        test.process(0).emit(sub_agent());
        test.process(0).emit(result("working on it"));
        assert_eq!(test.info().subagents.len(), 1);
        test.session.switch_provider("codex", SwitchReason::Limit, false);
        wait(30).await;
        assert_eq!(test.processes(), 1, "waits for the sub-agent");
        test.process(0).emit(tool_result("task-1"));
        assert_eq!(test.processes(), 2);
    })
    .await;
}

/// a session started on Codex runs on it from its first message, and goes to Claude in a new conversation with the whole thread
#[tokio::test(start_paused = true)]
async fn a_session_started_on_an_agent_goes_to_claude_with_the_thread() {
    local(async {
        let test = Test::on_agent("codex", "Fix the login form");
        assert_eq!(provider_of(&test.process(0)), "codex", "Claude never started");
        assert_eq!(test.process(0).sent(), ["Fix the login form"]);
        turn(&test.process(0), "s1", "codex fixed it");
        assert!(!test.info().resumable, "no Claude conversation yet");
        assert_eq!(test.by_hand("claude"), Switched::Now);
        test.send("go on");
        assert!(!test.process(1).launch.resume);
        let told = test.process(1).last_sent();
        assert!(told.starts_with("Tu reprends une session commencée avec Codex"), "{told}");
        assert!(told.contains("Utilisateur : Fix the login form") && told.contains("Codex : codex fixed it"), "{told}");
    })
    .await;
}

/// untrusted is refused
#[tokio::test(start_paused = true)]
async fn untrusted_is_refused() {
    local(async {
        let test = Test::new();
        test.session.set().info.untrusted = Some(true);
        assert_eq!(test.session.switch_provider("codex", SwitchReason::Limit, false), Switched::Refused);
        assert_eq!((test.info().provider, test.processes()), (None, 0));
    })
    .await;
}

/// back to claude resumes its conversation, told only what happened without it; say is signed
#[tokio::test(start_paused = true)]
async fn back_to_claude_resumes_its_conversation() {
    local(async {
        let test = Test::on_claude(NOW, "first question");
        turn(&test.process(0), "s1", "first answer");
        test.session.switch_provider("codex", SwitchReason::Limit, false);
        conversation(&test.process(1), "codex-thread-1");
        turn(&test.process(1), "s1", "codex did the work");
        let info = test.info();
        assert_eq!(info.provider_conversations.as_ref().and_then(|kept| kept.get("codex")).map(String::as_str), Some("codex-thread-1"));
        let signed = test.events().into_iter().rev().find_map(|ev| if let OfficeEvent::Say { provider, .. } = ev { Some(provider) } else { None });
        assert_eq!(signed.flatten().as_deref(), Some("codex"));
        assert_eq!(info.provider_seen.as_ref().and_then(|seen| seen.get("codex").copied()), Some(info.last_seq));
        test.session.switch_provider("claude", SwitchReason::Limit, false);
        wait(30).await;
        assert_eq!(test.processes(), 2, "nothing was under way: no turn before the next message");
        test.send("what next?");
        let claude = test.process(2);
        assert!(claude.launch.resume);
        assert_eq!(claude.launch.session_id, "s1");
        let told = claude.last_sent();
        assert!(told.starts_with("Pendant ton absence, Codex a pris la suite") && told.ends_with("what next?"), "{told}");
        assert!(told.contains("Codex : codex did the work") && !told.contains("first question"), "{told}");
        assert_eq!((test.info().provider, test.info().limit_origin), (None, None));
        turn(&claude, "s1", "back on it");
        test.session.switch_provider("codex", SwitchReason::User, false);
        test.send("go on");
        assert_eq!(test.process(3).launch.acp.as_ref().unwrap().conversation.as_deref(), Some("codex-thread-1"));
    })
    .await;
}

/// a switch by hand waits for the next message, which carries the thread, and shows only the user’s words
#[tokio::test(start_paused = true)]
async fn a_switch_by_hand_waits_for_the_next_message() {
    local(async {
        let test = Test::on_claude(NOW, "Fix the login form");
        turn(&test.process(0), "s1", "Claude fixed it");
        test.session.set().info.strict_modes = true;
        assert_eq!(test.by_hand("codex"), Switched::Now);
        assert!(!test.info().strict_modes, "moved by hand: the modes are the user's");
        wait(30).await;
        assert_eq!(test.processes(), 1, "no turn of its own");
        assert_eq!(test.info().provider.as_deref(), Some("codex"));
        assert_eq!(test.queued(), Vec::<String>::new(), "the handoff is not shown in the queue");
        test.send("Now add a test");
        assert_eq!(test.process(1).sent().len(), 1);
        let told = test.process(1).last_sent();
        assert!(told.starts_with("Tu reprends une session commencée avec Claude") && told.contains("Claude : Claude fixed it") && told.ends_with("Now add a test"), "{told}");
        let start = test.events().into_iter().rev().find(|ev| matches!(ev, OfficeEvent::Start { .. }));
        assert_eq!(start, Some(OfficeEvent::Start { text: "Now add a test".to_owned(), images: None, files: None, handoff: false, quiet: false, sender: None, steered: false }));
    })
    .await;
}

/// The limit of the agent it left resets: the offer to go back keeps the agent alone, and staying drops it.
#[tokio::test(start_paused = true)]
async fn keeps_where_a_limit_made_it_come_from() {
    local(async {
        let test = Test::on_claude(RESET - HOUR, "go");
        test.process(0).feed("rate-limit-hit");
        test.session.switch_provider("codex", SwitchReason::Limit, false);
        let origin = test.info().limit_origin.expect("it left Claude for its limit");
        assert_eq!((origin.agent.as_str(), origin.back_at), ("claude", Some(Num(RESET))));
        test.session.origin_back();
        assert_eq!(test.info().limit_origin.map(|origin| origin.back_at), Some(None));
        test.session.stay_on_provider();
        assert_eq!(test.info().limit_origin, None);
    })
    .await;
}

// A relay that keeps the thread.

/// Codex, Claude and Codex again with no message, a question to Codex, then Claude: Claude gets the whole thread, under one line saying it takes over
#[tokio::test(start_paused = true)]
async fn claude_gets_the_whole_thread_after_switches() {
    local(async {
        let test = Test::on_agent("codex", "Fix the login form");
        conversation(&test.process(0), "codex-1");
        turn(&test.process(0), "s1", "codex looked at it");
        assert_eq!(test.by_hand("claude"), Switched::Now);
        assert_eq!(test.by_hand("codex"), Switched::Now);
        test.send("What did you change?");
        assert_eq!(test.process(1).sent(), ["What did you change?"], "Codex has seen it all: nothing to tell it");
        turn(&test.process(1), "s1", "codex changed the form");
        assert_eq!(test.by_hand("claude"), Switched::Now);
        test.send("go on");
        let told = test.process(2).last_sent();
        assert!(told.starts_with("Tu reprends une session commencée avec Codex") && told.ends_with("go on"), "{told}");
        for line in ["Utilisateur : Fix the login form", "Codex : codex looked at it", "Utilisateur : What did you change?", "Codex : codex changed the form"] {
            assert!(told.contains(line), "{line}: {told}");
        }
        assert_eq!(test.takes_over(), ["Claude prend la suite."], "the switches with no message between are one line");
    })
    .await;
}

/// a handoff whose first turn on the agent fails goes again with the next message, by the limit or by hand
#[tokio::test(start_paused = true)]
async fn a_failed_handoff_goes_again_with_the_next_message() {
    local(async {
        let test = Test::on_claude(NOW, "Fix the login form");
        turn(&test.process(0), "s1", "Claude fixed it");
        test.session.switch_provider("codex", SwitchReason::Limit, false);
        let codex = test.process(1);
        assert!(codex.last_sent().contains("Claude : Claude fixed it"));
        failed(&codex);
        assert_eq!(test.info().provider_seen.and_then(|seen| seen.get("codex").copied()), None, "it never answered");
        test.send("try again");
        assert_eq!(codex.sent().len(), 2);
        assert!(codex.last_sent().contains("Claude : Claude fixed it") && codex.last_sent().ends_with("try again"), "{}", codex.last_sent());
        turn(&codex, "s1", "codex did it");
        assert_eq!(test.info().pending_handoff, None);
        test.by_hand("claude");
        test.send("Now add a test");
        let claude = test.process(2);
        failed(&claude);
        test.send("once more");
        assert_eq!(claude.sent().len(), 2);
        assert!(claude.last_sent().contains("Codex : codex did it") && claude.last_sent().ends_with("once more"), "{}", claude.last_sent());
    })
    .await;
}

/// a switch asked during a turn shows as waiting, and happens when Claude dies instead of ending it
#[tokio::test(start_paused = true)]
async fn a_switch_happens_when_claude_dies() {
    local(async {
        let test = Test::on_claude(NOW, "go");
        test.process(0).emit(init("s1"));
        assert_eq!(test.by_hand("codex"), Switched::AfterTurn);
        assert_eq!(test.info().pending_switch.map(|pending| (pending.to, pending.reason)), Some(("codex".to_owned(), SwitchReason::User)));
        test.process(0).exit(Some(1), None, "crashed");
        assert_eq!((test.info().provider.as_deref(), test.info().pending_switch.clone()), (Some("codex"), None));
        test.send("next");
        assert_eq!(test.processes(), 2, "never sent to Claude");
        assert_eq!(provider_of(&test.process(1)), "codex");
    })
    .await;
}

/// a second switch asked while the first one stops the process wins once it is gone
#[tokio::test(start_paused = true)]
async fn a_second_switch_wins_once_the_process_is_gone() {
    local(async {
        let test = Test::on_claude(NOW, "go");
        turn(&test.process(0), "s1", "done");
        test.process(0).lingers.set(true);
        assert_eq!(test.by_hand("codex"), Switched::Now);
        assert!(test.process(0).alive.get(), "still stopping");
        assert_eq!(test.by_hand("gemini"), Switched::AfterTurn);
        assert_eq!(test.info().pending_switch.map(|pending| pending.to).as_deref(), Some("gemini"));
        test.process(0).exit(Some(0), None, "");
        assert_eq!(test.info().provider.as_deref(), Some("gemini"));
        test.send("next");
        assert_eq!(provider_of(&test.process(1)), "gemini");
    })
    .await;
}

/// choosing again the provider it is on calls off a switch still waiting
#[tokio::test(start_paused = true)]
async fn choosing_the_same_provider_calls_off_a_waiting_switch() {
    local(async {
        let test = Test::on_claude(NOW, "go");
        test.process(0).emit(init("s1"));
        assert_eq!(test.by_hand("claude"), Switched::Refused, "nothing waits yet");
        test.by_hand("codex");
        assert_eq!(test.by_hand("claude"), Switched::Now);
        assert_eq!(test.info().pending_switch, None);
        test.process(0).emit(result("ok"));
        wait(30).await;
        assert_eq!((test.processes(), test.info().provider), (1, None));
    })
    .await;
}

/// an agent that lost its conversation is told the thread up to the message it is sent, never that message again
#[tokio::test(start_paused = true)]
async fn an_agent_is_told_the_thread_up_to_its_message() {
    local(async {
        let test = Test::on_agent("codex", "Fix the login form");
        conversation(&test.process(0), "codex-1");
        turn(&test.process(0), "s1", "codex did it");
        test.process(0).exit(Some(0), None, "");
        test.send("Now the signup form");
        let launch = test.process(1).launch.acp.clone().expect("an agent");
        assert_eq!(launch.conversation.as_deref(), Some("codex-1"));
        assert_eq!(test.process(1).sent(), ["Now the signup form"]);
        let history = launch.history.map(|history| history()).unwrap_or_default();
        assert!(history.contains("Utilisateur : Fix the login form") && history.contains("Codex : codex did it"), "{history}");
        assert!(!history.contains("Now the signup form"), "{history}");
    })
    .await;
}

/// an agent whose conversation was dropped gets the whole thread with its next message
#[tokio::test(start_paused = true)]
async fn a_dropped_conversation_gets_the_whole_thread() {
    local(async {
        let test = Test::on_agent("codex", "Fix the login form");
        conversation(&test.process(0), "codex-1");
        turn(&test.process(0), "s1", "codex did it");
        conversation(&test.process(0), "");
        test.process(0).exit(Some(0), None, "");
        test.send("Now the signup form");
        let told = test.process(1).last_sent();
        assert!(told.contains("Utilisateur : Fix the login form") && told.contains("Codex : codex did it") && told.ends_with("Now the signup form"), "{told}");
    })
    .await;
}

/// A switch read back from the saved sessions is done before the next message leaves.
#[tokio::test(start_paused = true)]
async fn a_saved_switch_is_done_before_the_next_message() {
    local(async {
        let test = Test::new();
        test.session.set().info.provider = Some("opencode".to_owned());
        test.session.set().info.pending_switch = Some(shared::types::PendingSwitch { to: "claude".to_owned(), reason: SwitchReason::User });
        test.send("hello again");
        assert_eq!((test.processes(), provider_of(&test.process(0))), (1, "claude"));
        assert_eq!(test.info().provider, None);
        assert_eq!(test.process(0).sent(), ["hello again"]);
    })
    .await;
}

/// a short rate limit of an agent that names no reset sends the message again shortly, then pauses an hour, never until Claude's reset
#[tokio::test(start_paused = true)]
async fn a_short_rate_limit_sends_the_message_again() {
    local(async {
        let test = Test::on_agent("gemini", "Fix the login form");
        test.rig.known_reset.set(Some(NOW + 5.0 * HOUR));
        let gemini = test.process(0);
        conversation(&gemini, "gemini-1");
        for tries in 1..=3 {
            limit(&gemini, None);
            assert_eq!(test.session.paused_until(), None, "not paused after {tries} short limits");
            assert_eq!(test.queued().first().map(String::as_str), Some("Fix the login form"));
            test.session.send_now().unwrap();
            assert_eq!(gemini.sent().len(), tries + 1);
            assert_eq!(gemini.last_sent(), "Fix the login form");
        }
        assert!(test.notes().iter().any(|note| note.contains("Gemini est saturé un instant")));
        limit(&gemini, None);
        assert_eq!(test.session.paused_until(), Some(NOW + HOUR));
        assert_eq!(test.info().agent_limits.and_then(|limits| limits.get("gemini").copied()), Some(Num(NOW + HOUR)));
    })
    .await;
}

/// Left alone, the message leaves again by itself: after 30 seconds, then a minute.
#[tokio::test(start_paused = true)]
async fn a_short_rate_limit_is_tried_again_by_itself() {
    local(async {
        let test = Test::on_agent("gemini", "Fix the login form");
        let gemini = test.process(0);
        for (sent, delay) in [(1, 30_000), (2, 60_000)] {
            limit(&gemini, None);
            wait(delay - 1).await;
            assert_eq!(gemini.sent().len(), sent);
            wait(2).await;
            assert_eq!(gemini.sent().len(), sent + 1);
        }
    })
    .await;
}

/// What the user writes while it waits leaves with the message tried again, after it, and only once.
#[tokio::test(start_paused = true)]
async fn a_message_written_while_it_waits_leaves_with_the_retry() {
    local(async {
        let test = Test::on_agent("gemini", "Fix the login form");
        let gemini = test.process(0);
        conversation(&gemini, "gemini-1");
        limit(&gemini, None);
        test.send("and the signup one");
        assert_eq!(gemini.last_sent(), "Fix the login form\n\nand the signup one");
        wait(120_000).await;
        assert_eq!(gemini.sent().len(), 2, "the retry is taken back");
    })
    .await;
}

/// A session closed while it waits keeps the message queued and sends nothing by itself.
#[tokio::test(start_paused = true)]
async fn a_session_closed_while_it_waits_tries_nothing() {
    local(async {
        let test = Test::on_agent("gemini", "Fix the login form");
        limit(&test.process(0), None);
        test.session.clone().close(None).await;
        wait(120_000).await;
        assert_eq!((test.processes(), test.all_sent().len()), (1, 1));
        assert_eq!(test.queued(), ["Fix the login form"]);
    })
    .await;
}

/// back on Claude from a paused agent with nothing new to tell: Claude is told to go on
#[tokio::test(start_paused = true)]
async fn back_on_claude_from_a_paused_agent() {
    local(async {
        let test = Test::on_claude(NOW, "Fix the login form");
        turn(&test.process(0), "s1", "Claude fixed it");
        test.session.switch_provider("codex", SwitchReason::Limit, false);
        limit(&test.process(1), Some(NOW / 1000.0 + 3600.0));
        assert!(test.session.paused());
        test.session.switch_provider("claude", SwitchReason::Limit, false);
        assert_eq!(test.process(2).sent(), [(st().limit.resume)(0.0)]);
        assert_eq!(test.session.paused_until(), None);
    })
    .await;
}

/// a switch the limit asked, waiting for a sub-agent, is called off when the limit resets first
#[tokio::test(start_paused = true)]
async fn a_limit_switch_is_called_off_when_the_limit_resets_first() {
    local(async {
        let test = Test::on_claude(NOW, "go");
        test.process(0).emit(init("s1"));
        test.process(0).emit(sub_agent());
        test.process(0).emit(result("working on it"));
        test.send("next");
        test.process(0).feed_part("rate-limit-hit", 1, None);
        assert!(test.session.paused());
        test.session.switch_provider("codex", SwitchReason::Limit, false);
        assert_eq!(test.info().pending_switch.map(|pending| pending.reason), Some(SwitchReason::Limit));
        test.session.resume_after_limit();
        assert_eq!(test.info().pending_switch, None);
        test.process(0).emit(tool_result("task-1"));
        test.process(0).emit(result("went on"));
        wait(30).await;
        assert_eq!((test.processes(), test.info().provider), (1, None));
    })
    .await;
}

/// after /clear, a handoff tells nothing from before it, and an agent seen before starts a new conversation
#[tokio::test(start_paused = true)]
async fn after_clear_a_handoff_tells_nothing_from_before() {
    local(async {
        let test = Test::on_claude(NOW, "Topic A please");
        turn(&test.process(0), "s1", "about A");
        test.by_hand("codex");
        test.send("more on A");
        conversation(&test.process(1), "codex-1");
        turn(&test.process(1), "s1", "codex did A");
        test.by_hand("claude");
        test.send("/clear");
        let claude = test.process(2);
        claude.emit(init("after-clear"));
        claude.emit(result(""));
        assert_eq!((test.state(), test.info().pending_handoff), ("wait".to_owned(), None));
        test.send("Topic B please");
        turn(&claude, "after-clear", "about B");
        assert!(!claude.last_sent().contains("codex did A"));
        test.by_hand("codex");
        test.send("go on");
        let codex = test.process(3);
        assert_eq!(codex.launch.acp.as_ref().unwrap().conversation, None);
        let told = codex.last_sent();
        assert!(told.contains("Topic B please") && told.contains("about B") && told.ends_with("go on"), "{told}");
        assert!(!["Topic A", "about A", "codex did A"].iter().any(|old| told.contains(old)), "{told}");
    })
    .await;
}

/// A switch waiting for an agent turned off meanwhile is called off, and the thread says why.
#[tokio::test(start_paused = true)]
async fn a_switch_to_an_agent_turned_off_is_called_off() {
    local(async {
        let test = Test::on_claude(NOW, "go");
        assert_eq!(test.session.switch_provider("codex", SwitchReason::User, false), Switched::AfterTurn);
        test.rig.off.borrow_mut().push("codex");
        turn(&test.process(0), "s1", "done");
        assert_eq!((test.info().pending_switch.clone(), test.info().provider), (None, None));
        assert!(test.notes().contains(&(st().sessions.provider_off)("Codex")));
    })
    .await;
}

/// a handoff left in the queue for one agent is never sent to the next provider
#[tokio::test(start_paused = true)]
async fn a_queued_handoff_is_dropped_by_the_next_switch() {
    local(async {
        let test = Test::on_claude(NOW, "first");
        test.deps.max_live.set(1);
        turn(&test.process(0), "s1", "first done");
        assert!(test.session.release("Released.", None));
        let other = open(&test.rig, "s2");
        other.send("busy one", Vec::new(), Vec::new(), false).unwrap();
        assert_eq!(test.session.switch_provider("codex", SwitchReason::Limit, false), Switched::Now);
        assert_eq!(test.processes(), 2, "no room for Codex");
        assert_eq!(test.info().queued.and_then(|queued| queued[0].handoff.clone()).as_deref(), Some("codex"));
        assert_eq!(test.by_hand("claude"), Switched::Now);
        assert_eq!(test.info().queued, None, "Claude missed nothing: no thread is told to it");
    })
    .await;
}

// What an agent takes of the settings.

fn offered(test: &Test) {
    let options: Vec<WorkerOption> = serde_json::from_value(json!([
        { "id": "reasoning_effort", "name": "Effort", "category": "thought_level", "current": "low", "values": [{ "id": "low", "name": "Low" }, { "id": "high", "name": "High" }] },
        { "id": "speed", "name": "Speed", "category": "speed", "current": "off", "values": [{ "id": "off", "name": "Off" }, { "id": "fast", "name": "Fast" }] },
    ]))
    .expect("the options of an agent");
    test.session.set().info.agent_options = Some(options);
}

fn change(of: Value) -> TuneChange {
    serde_json::from_value(of).expect("a change")
}

/// Effort and fast mode are the agent's own options when it offers them; ultracode and what it does not offer are refused.
#[tokio::test(start_paused = true)]
async fn an_effort_is_the_agents_own_option() {
    local(async {
        let test = Test::on_agent("codex", "go");
        let refused = (st().sessions.claude_only)("Codex");
        assert_eq!(test.session.agent_change("codex", change(json!({ "effort": "high" }))), Err(refused.clone()), "it said no effort option yet");
        offered(&test);
        let mapped = test.session.agent_change("codex", change(json!({ "model": "m", "effort": "high", "fastMode": true, "options": { "other": "x" } })));
        assert_eq!(mapped, Ok(change(json!({ "model": "m", "options": { "reasoning_effort": "high", "speed": "fast", "other": "x" } }))));
        assert_eq!(test.session.agent_change("codex", change(json!({ "fastMode": false }))), Ok(change(json!({ "options": { "speed": "off" } }))));
        for no in [json!({ "effort": "max" }), json!({ "effort": "" }), json!({ "ultracode": true })] {
            assert_eq!(test.session.agent_change("codex", change(no.clone())), Err(refused.clone()), "{no}");
        }
        assert_eq!(test.session.agent_change("codex", change(json!({ "model": "m" }))), Ok(change(json!({ "model": "m" }))));
    })
    .await;
}

/// What `tune` does with a mode: stored, then asked of the agent.
async fn set_mode(test: &Test, mode: PermissionMode) {
    test.session.set().info.permission_mode = mode.clone();
    test.session.tune_agent(test.session.live(), None, Some(mode), None).await.expect("the mode is kept");
}

/// a session on an agent offers that agent's commands, takes its model and mode at once, and relaunches for a mode it takes at start
#[tokio::test(start_paused = true)]
async fn an_agent_takes_its_model_and_mode_at_once() {
    local(async {
        let test = Test::on_agent("codex", "Fix the login form");
        let codex = test.process(0);
        codex.emit(json!({ "type": "system", "subtype": "commands_changed", "commands": [{ "name": "review", "description": "Review the changes" }] }));
        assert_eq!(test.info().commands.map(|commands| commands.into_iter().map(|command| command.name).collect::<Vec<_>>()), Some(vec!["review".to_owned()]));
        turn(&codex, "s1", "done");
        let options = serde_json::from_value(json!({ "speed": "fast" })).unwrap();
        test.session.tune_agent(test.session.live(), Some("gpt-6.2-astra".to_owned()), None, Some(options)).await.unwrap();
        test.session.tune_agent(test.session.live(), Some(String::new()), None, None).await.unwrap();
        assert_eq!(
            *codex.controls.borrow(),
            [
                json!({ "subtype": "set_model", "model": "gpt-6.2-astra" }),
                json!({ "subtype": "set_options", "options": { "speed": "fast" } }),
                json!({ "subtype": "set_model", "model": "default" })
            ]
        );
        test.rig.refused.borrow_mut().push("set_permission_mode");
        set_mode(&test, PermissionMode::Manual).await;
        assert!(!codex.alive.get(), "released: the next message starts it in that mode");
        assert_eq!(codex.stop_calls.borrow().len(), 1);
    })
    .await;
}

/// a mode taken only at start, asked during a turn: a message queued meanwhile waits for the release and runs in the new mode
#[tokio::test(start_paused = true)]
async fn a_mode_taken_at_start_waits_for_the_turns_end() {
    local(async {
        let test = Test::on_agent("codex", "Fix the login form");
        let codex = test.process(0);
        codex.emit(init("s1"));
        test.rig.refused.borrow_mut().push("set_permission_mode");
        set_mode(&test, PermissionMode::Plan).await;
        assert!(codex.stop_calls.borrow().is_empty(), "at work: released at the end of its turn");
        test.send("Now the signup form");
        assert_eq!(test.queued().len(), 1);
        codex.emit(result("ok"));
        assert_eq!(codex.stop_calls.borrow().len(), 1);
        assert!(!codex.sent().iter().any(|text| text.contains("signup")), "never sent to the process still in the old mode");
        assert_eq!(test.process(1).launch.permission_mode, PermissionMode::Plan);
        assert!(test.process(1).last_sent().contains("Now the signup form"));
    })
    .await;
}

/// An agent that dies while it is asked leaves nothing to release: the next one starts in the mode, and stays.
#[tokio::test(start_paused = true)]
async fn an_agent_that_dies_while_asked_for_a_mode_is_not_released_again() {
    local(async {
        let test = Test::on_agent("codex", "Fix the login form");
        let codex = test.process(0);
        test.rig.refused.borrow_mut().push("set_permission_mode");
        let asked = test.session.live();
        codex.exit(Some(1), None, "crashed");
        test.session.tune_agent(asked, None, Some(PermissionMode::Plan), None).await.unwrap();
        test.send("go on");
        turn(&test.process(1), "s1", "ok");
        assert!(test.process(1).stop_calls.borrow().is_empty());
    })
    .await;
}
