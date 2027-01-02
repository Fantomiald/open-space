//! What the process says, read by the normalizer and acted on.

use shared::types::PostPage;
use std::cell::RefCell;
use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::sessions::activity::{cut, tail};
use futures_util::future::join_all;
use serde_json::json;
use shared::accounts::cache::add_request;
use shared::types::{
    BackgroundTask, CheckStatus, ChromePicture, ChromeView, Compacting, ContextFill, ImageUpload, Num, OfficeEvent, OwnMessage, ResultCheck, ResultInfo, SentFile, SubagentInfo,
    UsageReport,
};
use tokio::task::spawn_local;

use crate::base::json::{Json, Value};
use crate::base::text;
use crate::claude::stream::inspect::{parse_usage_report, quota_from_usage};
use crate::claude::stream::normalizer::{AgentLaunch, Artifact, ChromeSight, Host, InitInfo, Normalizer, Output, SentFiles, SentPath};
use crate::claude::stream::result_card::{AskedCheck, ResultRefusal, ResultRequest};
use crate::claude::stream::schedules::{ScheduleChange, apply_schedule, pending_schedules};
use crate::files::guard::attachments::VIDEO_EXTENSIONS;
use crate::files::guard::page_files::page_files;
use crate::sessions::session::{Session, SessionDeps};
use crate::sessions::store::state::MachineInput;

const LAST_MESSAGE_LENGTH: usize = 400;
const LAST_WORDS_LENGTH: usize = 240;
/// The text being written is sent at most this often: one message per chunk would flood the clients.
const PARTIAL_EVERY_MS: u64 = 150;
const PARTIAL_LONG: usize = 4000;
const PARTIAL_LONG_EVERY_MS: u64 = 500;
/// get_usage calls claude.ai: asked at most this often per session.
const USAGE_EVERY_MS: f64 = 5.0 * 60_000.0;

/// Claude Code deletes the conversations left alone long enough (cleanupPeriodDays): asked for one, it says so and exits.
/// The reason has a field of its own since 2.1.358; before, it is only said in words.
fn resume_target_gone(message: &Json) -> bool {
    let said = |error: &Value| error.as_str().is_some_and(|error| error.starts_with("No conversation found with session ID"));
    message.get("type").is_some_and(|kind| kind == "result")
        && (message.get("startup_failure_reason").is_some_and(|reason| reason == "resume_target_not_found")
            || message.get("errors").and_then(Value::as_array).is_some_and(|errors| errors.iter().any(said)))
}

fn basename(path: &str) -> String {
    Path::new(path).file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// What the normalizer asks of its session while it reads: nothing here changes the session.
struct Reader<'a>(&'a Session);

impl Host for Reader<'_> {
    fn settles(&self) -> bool {
        self.0.deps.settles()
    }
    fn takes_elicitations(&self) -> bool {
        true
    }
    fn save_image(&self, image: &ImageUpload) -> Option<String> {
        self.0.deps.save_image(image).ok()
    }
    fn peer_name(&self, address: &str) -> Option<String> {
        self.0.deps.peer_name(address)
    }
    fn agent_launch(&self, agent_id: &str) -> Option<AgentLaunch> {
        let folder = self.0.get().folder.clone();
        self.0.deps.agent_launch(&folder, &self.0.conversation_id(), agent_id)
    }
    fn now(&self) -> f64 {
        self.0.now()
    }
}

impl Session {
    /// A message of the user's goes to Claude Code now.
    pub(crate) fn prompted(&self) {
        let normalizer = self.get().normalizer.clone();
        if let Some(normalizer) = normalizer {
            normalizer.borrow_mut().prompted(&Reader(self));
        }
    }

    pub(crate) fn on_message(&self, generation: u64, normalizer: &Rc<RefCell<Normalizer>>, message: Json) {
        let process = {
            let inner = self.get();
            // a previous process still talking
            if inner.generation != generation {
                return;
            }
            inner.process.clone()
        };
        let Some(process) = process else { return };
        if resume_target_gone(&message) {
            self.set().conversation_gone = true;
            return;
        }
        if self.hear_lifecycle(&message) {
            return;
        }
        let message = Value::Object(message);
        // nothing is called back while the line is read, so what it says may use the reader again
        let handled = normalizer.borrow_mut().handle(&Reader(self), &message);
        for output in handled.out {
            self.act(output);
        }
        if let Some(request) = handled.refuse {
            process.refuse_control(&request);
        }
    }

    fn act(&self, output: Output) {
        match output {
            Output::Event(ev) => self.on_event(ev),
            Output::File(file) => self.learn_repo(|| self.deps.code_repo(&file)),
            Output::Command(command) => self.learn_repo(|| self.deps.code_repo_of_command(&command)),
            Output::Init(init) => self.on_init(init),
            // an agent's commands are its session's own: Claude Code's are the folder's
            Output::Options(options) => {
                if self.get().info.provider.is_some() {
                    self.set().info.agent_options = (!options.is_empty()).then_some(options);
                    self.publish();
                }
            }
            Output::Commands(commands) => {
                if self.get().info.provider.is_some() {
                    self.set().info.commands = Some(commands);
                    self.publish();
                } else {
                    self.deps.on_command_details(commands);
                }
            }
            Output::Quota(quota) => {
                self.deps.on_quota(quota);
                self.ask_usage();
            }
            Output::Spend { dollars, model, uncounted } => self.on_spend(dollars, &model, uncounted),
            Output::TurnTokens(tokens) => self.set().agent_tokens += tokens,
            // kept whether the cache timer is shown or not: turned on, it has the session's last answers at once
            Output::Answer { request, compacted } => {
                let cache = add_request(self.get().info.cache.as_ref(), request, compacted);
                self.set().info.cache = Some(cache);
                self.publish();
            }
            Output::Compacting => {
                self.set().info.compacting.get_or_insert(Compacting::Auto);
                self.publish();
            }
            Output::Result(result) => self.on_result(&result),
            Output::FastMode(blocked) => self.on_fast_mode(blocked),
            Output::Request(request) => self.on_request(request),
            Output::Elicitation(request) => self.on_elicitation(request),
            Output::Cancel(request_id) => self.settle(&request_id, false, true),
            Output::Partial { who, text } => self.on_partial(who, text),
            Output::RemoteState(state) => self.on_remote_state(&state),
            Output::Chrome(sight) => self.on_chrome(sight),
            Output::Suggestion(suggestion) => self.on_suggestion(suggestion),
            Output::Background(tasks) => self.on_background(tasks),
            Output::Schedule(change) => self.on_schedule(&change),
            Output::LimitHit(hit) => self.on_limit_hit(hit),
            Output::Context { used, max } => {
                let mut inner = self.set();
                let before = inner.info.context.as_ref();
                let used = used.or(before.map(|fill| fill.used.0)).unwrap_or(0.0);
                let max = max.or(before.map(|fill| fill.max.0)).unwrap_or(0.0);
                inner.info.context = Some(ContextFill { used: Num(used), max: Num(max) });
            }
            Output::Files(sent) => self.on_files(sent),
            Output::Artifact { who, artifact } => self.on_artifact(who, artifact),
        }
    }

    fn on_init(&self, init: InitInfo) {
        // /clear: Claude Code goes on in a new conversation, the one a release must resume afterwards
        if !init.conversation_id.is_empty() && init.conversation_id != self.conversation_id() {
            {
                let mut inner = self.set();
                let info = &mut inner.info;
                info.conversation_id = (init.conversation_id != info.id).then(|| init.conversation_id.clone());
                info.context = None;
                info.cache = None;
                // the rules of the shared browser went with the old conversation when they were told in a message: told again
                info.told_shared_browser = false;
                info.told_chrome = false;
                info.told_secrets = false;
                info.told_workers = false;
                info.told_mods = false;
                info.tags = None;
                info.auto_tag = None;
                info.suggested_tag = None;
                info.pending = None;
                info.dismissed_pending = None;
                info.provider_seen = None;
                info.provider_conversations = None;
                info.provider_fork = None;
                info.pending_handoff = None;
                info.result = None;
            }
            self.deps.on_cleared();
            self.record(OfficeEvent::Cleared);
            self.set().cleared = true;
        }
        let claude = {
            let mut inner = self.set();
            inner.socket = init.socket;
            inner.info.active_model = init.model;
            inner.info.claude_version = Some(init.version).filter(|version| !version.is_empty());
            inner.info.fork_of = None;
            inner.info.fork_at = None;
            let claude = inner.info.provider.is_none();
            if claude {
                inner.info.resumable = true;
            }
            claude
        };
        if claude {
            self.deps.on_init_commands(init.commands);
        }
        self.apply(MachineInput::Init, None);
    }

    pub(crate) fn on_event(&self, mut ev: OfficeEvent) {
        {
            let mut inner = self.set();
            inner.command_log.note(&ev);
            if matches!(ev, OfficeEvent::Start { .. } | OfficeEvent::End { .. }) {
                inner.shown_result = None;
            }
        }
        // what Claude says while Snowkite compacts on its own (an error, the session limit) is not shown
        let compacting_alone = self.get().auto_compaction.is_some();
        if compacting_alone && matches!(ev, OfficeEvent::Say { .. }) {
            return;
        }
        match &mut ev {
            OfficeEvent::Say { who, provider, .. } | OfficeEvent::Report { who, provider, .. } if who == "chef" => {
                if let Some(mine) = self.get().info.provider.clone() {
                    *provider = Some(mine);
                }
            }
            OfficeEvent::Compact { idle, .. } if compacting_alone => *idle = true,
            _ => {}
        }
        if matches!(ev, OfficeEvent::Compact { .. }) {
            {
                let mut inner = self.set();
                inner.info.compacting = None;
                if let Some(compaction) = inner.auto_compaction.as_mut() {
                    compaction.compacted = true;
                }
            }
            self.publish();
        }
        // the whole message is here: what was left of it to send is not needed any more
        if let OfficeEvent::Say { who, .. } = &ev {
            self.set().partials.retain(|(writer, _)| writer != who);
        }
        // Claude Code's init (it opens every turn) is not something happening in it
        if !matches!(ev, OfficeEvent::Init { .. }) {
            let mut inner = self.set();
            inner.turn_output = true;
            inner.empty_result = None;
        }
        // the session's own agent at work while waiting: a queued message or a background task started a new turn (a
        // sub-agent still at work in the background does not, nor a workflow starting its next agents: the session itself
        // waits for the user)
        let own = match &ev {
            OfficeEvent::Say { who, .. } | OfficeEvent::Act { who, .. } | OfficeEvent::Think { who } => who == "chef",
            OfficeEvent::Hire { workflow, .. } => workflow.is_none(),
            _ => false,
        };
        if own && self.get().context == shared::types::SessionState::Wait {
            self.apply(MachineInput::Activity, None);
        }
        let mut gone = None;
        {
            let mut inner = self.set();
            match &ev {
                OfficeEvent::Say { who, text, .. } => {
                    if who == "chef" {
                        inner.info.last_message = cut(text, LAST_MESSAGE_LENGTH);
                        inner.info.last_words = Some(tail(text, LAST_WORDS_LENGTH));
                    }
                    inner.last_say.insert(who.clone(), (text.clone(), 0));
                }
                OfficeEvent::Act { who, .. } => {
                    if let Some((_, acts)) = inner.last_say.get_mut(who) {
                        *acts += 1;
                    }
                }
                OfficeEvent::Start { .. } => inner.last_say.clear(),
                OfficeEvent::Hire { id, name, r#type, task, .. } => {
                    inner.info.subagents.push(SubagentInfo { id: id.clone(), name: name.clone(), r#type: r#type.clone(), task: Some(task.clone()) });
                }
                OfficeEvent::Leave { who, .. } => {
                    gone = inner.info.subagents.iter().find(|subagent| subagent.id == *who).map(|subagent| subagent.r#type.clone());
                    inner.info.subagents.retain(|subagent| subagent.id != *who);
                }
                _ => {}
            }
        }
        if matches!(ev, OfficeEvent::Leave { .. }) {
            if let Some(kind) = gone {
                self.deps.on_subagent_left(&kind);
            }
            // the last sub-agent working in the background is done: the idle process may now be released
            let waiting = self.get().info.subagents.is_empty() && self.get().context == shared::types::SessionState::Wait;
            if waiting {
                self.arm_idle_timer();
            }
        }
        match &ev {
            OfficeEvent::Files { caption, files, result, generated, .. } => {
                self.deps.on_files(caption.as_deref().unwrap_or(""), files, result.as_ref(), generated.as_ref());
            }
            OfficeEvent::Artifact { title, url, stored, bundle, .. } => {
                self.deps.on_page(PostPage { title: title.clone(), url: url.clone(), stored: stored.clone(), bundle: bundle.clone() });
            }
            _ => {}
        }
        let (told, left) = (matches!(ev, OfficeEvent::Hire { .. } | OfficeEvent::Leave { .. } | OfficeEvent::Say { .. }), matches!(ev, OfficeEvent::Leave { .. }));
        self.record(ev);
        if told {
            self.publish();
        }
        if left {
            self.retry_switch(true);
        }
    }

    /// rate_limit_event only carries the five-hour and weekly windows; a model's own weekly limit (Fable) is only in the
    /// get_usage answer, so it is asked when the usage moves, at most every USAGE_EVERY_MS.
    fn ask_usage(&self) {
        let now = self.now();
        if now - self.get().usage_asked_at < USAGE_EVERY_MS {
            return;
        }
        self.set().usage_asked_at = now;
        let process = self.get().process.clone();
        let Some(process) = process else { return };
        let mut request = Json::new();
        request.insert("subtype".to_owned(), json!("get_usage"));
        let answer = process.control(request);
        let session = self.this.clone();
        spawn_local(async move {
            // ponytail: best effort, the header keeps the windows it has; the Usage panel shows the error when asked
            if let (Ok(response), Some(session)) = (answer.await, session.upgrade()) {
                session.report_usage(&parse_usage_report(&Value::Object(response)));
            }
        });
    }

    pub(crate) fn report_usage(&self, report: &UsageReport) {
        if let Some(quota) = quota_from_usage(report) {
            self.deps.on_quota(quota);
        }
    }

    /// A claude-in-chrome call worked on a page of the user's Chrome: the session's Browser view shows it, with the last
    /// screenshot.
    fn on_chrome(&self, sight: ChromeSight) {
        let at = Num(self.now());
        let picture = match &sight.picture {
            Some(picture) => self.deps.save_image(picture).ok().map(|name| ChromePicture { name, url: sight.url.clone(), at }),
            None => self.get().chrome.as_ref().and_then(|view| view.picture.clone()),
        };
        self.set().chrome = Some(ChromeView { url: sight.url, title: sight.title, at, picture });
        self.publish();
    }

    /// Claude Code predicted the next message: offered in the field, unless the user has already written again.
    fn on_suggestion(&self, suggestion: String) {
        if self.busy() || self.get().info.queued.is_some() || self.get().auto_compaction.is_some() {
            return;
        }
        self.set().suggestion = Some(suggestion);
        self.publish();
    }

    fn on_background(&self, tasks: Vec<BackgroundTask>) {
        let done = tasks.is_empty();
        self.set().info.background = (!done).then_some(tasks);
        // the last one is done: the idle process may now be released
        if done && self.get().context == shared::types::SessionState::Wait {
            self.arm_idle_timer();
        }
        self.publish();
        if done {
            self.deps.on_rest();
            self.retry_switch(true);
        }
    }

    fn on_schedule(&self, change: &ScheduleChange) {
        let now = self.now();
        let schedules = apply_schedule(&self.get().schedules, change, now, &jiff::tz::TimeZone::system());
        let pending = pending_schedules(&schedules, now);
        {
            let mut inner = self.set();
            inner.schedules = schedules;
            inner.info.scheduled = (pending > 0).then_some(Num(pending as f64));
        }
        self.publish();
    }

    fn on_partial(&self, who: String, written: String) {
        if self.get().auto_compaction.is_some() {
            return;
        }
        let long = text::len(&written) > PARTIAL_LONG;
        {
            let mut inner = self.set();
            match inner.partials.iter_mut().find(|(writer, _)| *writer == who) {
                Some(partial) => partial.1 = written,
                None => inner.partials.push((who, written)),
            }
            if inner.partial_timer.is_some() {
                return;
            }
        }
        let timer = self.timer(if long { PARTIAL_LONG_EVERY_MS } else { PARTIAL_EVERY_MS }, |session| {
            let partials = {
                let mut inner = session.set();
                inner.partial_timer = None;
                std::mem::take(&mut inner.partials)
            };
            let session_id = session.id();
            for (who, text) in partials {
                session.tell(OwnMessage::Partial { session_id: session_id.clone(), who, text });
            }
        });
        self.set().partial_timer = Some(timer);
    }

    /// Runs `task` once the copies asked before it are done, so that files show in the order they were sent.
    fn after_copies(&self, task: impl Future<Output = ()> + 'static) {
        let before = self.set().copies.take();
        let copies = spawn_local(async move {
            if let Some(before) = before {
                // one that failed does not hold the next ones back
                let _ = before.await;
            }
            task.await;
        });
        self.set().copies = Some(copies);
    }

    /// Shows a result card in the thread, one subject a turn: the same title again replaces the card. Each check is told as
    /// the session's own commands ended; `files`: those of the request's items, in their order, already checked.
    pub async fn show_result(&self, request: ResultRequest, files: Vec<SentPath>) -> Result<Vec<ResultCheck>, ResultRefusal> {
        let subject = request.title.to_lowercase();
        let checks: Vec<ResultCheck> = {
            let inner = self.get();
            if inner.shown_result.as_ref().is_some_and(|shown| *shown != subject) {
                return Err(ResultRefusal::OneCard);
            }
            let of = |asked: &AskedCheck| ResultCheck { label: Some(asked.label.clone()).filter(|label| !label.is_empty()), ..inner.command_log.check(&asked.command) };
            request.checks.iter().map(of).collect()
        };
        if files.is_empty() && checks.iter().all(|check| check.status == CheckStatus::Unseen) {
            return Err(ResultRefusal::NoProof);
        }
        let sent = keep_files(&self.deps, &files, "render").await;
        let kept: Vec<&String> = sent.iter().filter_map(|file| file.stored.as_ref()).collect();
        if kept.iter().collect::<HashSet<_>>().len() < kept.len() {
            return Err(ResultRefusal::SameImage);
        }
        self.set().shown_result = Some(subject);
        let labels = request.items.into_iter().map(|item| item.label).collect();
        let result = ResultInfo { title: request.title.clone(), labels, checks: checks.clone() };
        self.on_event(OfficeEvent::Files { who: "chef".to_owned(), caption: Some(request.title), files: sent, generated: None, result: Some(result) });
        Ok(checks)
    }

    fn on_files(&self, sent: SentFiles) {
        let session = self.this.clone();
        self.after_copies(async move {
            let Some(deps) = session.upgrade().map(|session| session.deps.clone()) else { return };
            let files = keep_files(&deps, &sent.files, &sent.display).await;
            let caption = Some(sent.caption).filter(|caption| !text::trim(caption).is_empty());
            if let Some(session) = session.upgrade() {
                session.on_event(OfficeEvent::Files { who: sent.who, caption, files, generated: sent.generated, result: None });
            }
        });
    }

    fn on_artifact(&self, who: String, artifact: Artifact) {
        let session = self.this.clone();
        self.after_copies(async move {
            let Some(deps) = session.upgrade().map(|session| session.deps.clone()) else { return };
            let stored = if artifact.path.is_empty() { None } else { deps.copy_file(artifact.path.clone()).await };
            let bundle = match &stored {
                Some(stored) if !artifact.files.is_empty() => deps.bundle_page(stored.clone(), artifact.files.clone()).await,
                _ => None,
            };
            let title = if artifact.title.is_empty() { basename(&artifact.path) } else { artifact.title };
            if let Some(session) = session.upgrade() {
                session.on_event(OfficeEvent::Artifact { who, title, url: artifact.url, stored, bundle });
            }
        });
    }
}

/// The copies Snowkite keeps of files Claude sent, as the thread shows them.
async fn keep_files(deps: &Rc<dyn SessionDeps>, files: &[SentPath], display: &str) -> Vec<SentFile> {
    let stored = join_all(files.iter().map(|file| deps.copy_file(file.path.clone()))).await;
    let attached = display == "attach";
    let kept = files.iter().zip(stored).map(async |(file, stored)| {
        let extension = stored.as_deref().and_then(|name| name.rsplit('.').next()).unwrap_or_default().to_owned();
        // a page is previewed unless Claude sent it as a mere attachment ('attach'); an SVG is a picture
        let page = extension == "html" && !attached;
        let bundle = match &stored {
            Some(stored) if page => bundle_of(deps, &file.path, stored).await,
            _ => None,
        };
        SentFile {
            title: basename(&file.path),
            image: file.image || extension == "svg",
            page,
            video: VIDEO_EXTENSIONS.contains(&extension.as_str()) && !attached,
            bundle,
            size: Num(file.size),
            stored,
        }
    });
    join_all(kept).await
}

/// A page with the files beside it that it loads.
async fn bundle_of(deps: &Rc<dyn SessionDeps>, page: &str, stored: &str) -> Option<String> {
    let path = PathBuf::from(page);
    let files = tokio::task::spawn_blocking(move || page_files(&path)).await.ok()?;
    if files.is_empty() {
        return None;
    }
    let files = files.into_iter().map(|(name, path)| (name, path.to_string_lossy().into_owned())).collect();
    deps.bundle_page(stored.to_owned(), files).await
}
