//! Open, save, close.

mod close;
pub(super) mod cut;
pub(super) mod names;
mod open;
mod places;
mod seat;
pub(crate) use seat::account_env;
#[cfg(test)]
mod tests;

use crate::base::stored_file::make_private;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::join_all;
use shared::lists::cuts::visible_events;
use shared::types::{
    LimitQuestion, LoggedEvent, ModelChoice, Num, OfficeEvent, OwnMessage, PermissionDecision, ServerMessage, SessionInfo, SessionState, SlashCommand, ToastKind, WorkerInfo,
};
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::{Alarm, ManagerDeps, Place, SessionManager, SessionWorkers, State};
use crate::agents::specs::limit_question::{LimitQuestions, random_id};
use crate::base::json::Json;
use crate::claude::stream::diffs::WholeRequest;
use crate::files::guard::attachments::{ATTACHMENT_PATTERN, attachments_folder, named_in_logs_and, sweep_attachments};
use crate::files::guard::trust::TrustedFolders;
use crate::files::guard::uploads::{UPLOAD_PATTERN, sweep_uploads, uploads_folder};
use crate::git::worktrees::project_of;
use crate::i18n::st;
use crate::mods::mods_folder;
use crate::sessions::session::{Session, TurnEnd};
use crate::sessions::store::conversations::{LastUse, last_use};
use crate::sessions::store::log::{SessionLog, Since, switched_off_folder};
use crate::sessions::store::saved::{SavedState, read_state, write_state};
use crate::sessions::store::tags::ConversationTags;

const SAVE_DELAY_MS: u64 = 5_000;
const LOG_RELEASE_EVERY_MS: u64 = 60_000;
const LOG_IDLE_MS: f64 = 10.0 * 60_000.0;
/// how long the thread of a switched off session is kept to come back with it
const SWITCHED_OFF_KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// What a worker is told of the session it works for.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkerSeat {
    pub cwd: String,
    pub untrusted: bool,
    pub workers: Vec<WorkerInfo>,
    /// its sub-agents
    pub names: Vec<String>,
}

/// Workers hired in a saved thread that never left: their process died with the server.
fn orphan_worker_ids(events: &[LoggedEvent]) -> Vec<String> {
    let left: HashSet<&str> = events.iter().filter_map(|logged| if let OfficeEvent::Leave { who, .. } = &logged.ev { Some(who.as_str()) } else { None }).collect();
    events
        .iter()
        .filter_map(|logged| match &logged.ev {
            OfficeEvent::Hire { id, worker: Some(_), .. } if !left.contains(id.as_str()) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

impl SessionManager {
    pub fn new(deps: Rc<dyn ManagerDeps>) -> Rc<Self> {
        let data_dir = deps.config().data_dir.clone();
        Rc::new_cyclic(|this| Self {
            checkpoints: Default::default(),
            state_file: data_dir.join("sessions.json"),
            logs_dir: data_dir.join("logs"),
            state: RefCell::new(State {
                shared_caps: Default::default(),
                cut: Default::default(),
                sessions: Default::default(),
                logs: HashMap::new(),
                git_reads: HashMap::new(),
                command_names: Vec::new(),
                command_details: Default::default(),
                folder_commands: Default::default(),
                models: Vec::new(),
                probes: HashMap::new(),
                commands: Vec::new(),
                quota: None,
                quotas: Default::default(),
                launched_accounts: HashMap::new(),
                idle_compact_paused: false,
                save_timer: None,
                loading: false,
                sweeping: false,
                sweep_again: false,
                release_timer: None,
                limit_timer: None,
                limit_questions: LimitQuestions::default(),
                stopping: false,
                asides: HashMap::new(),
                awaiting_tag: HashSet::new(),
                writing_results: false,
                result_tries: HashMap::new(),
                agent_spent: HashMap::new(),
                launched_browsers: HashMap::new(),
                shared_notes: HashMap::new(),
                switching_browsers: HashSet::new(),
                relaunch_requests: HashMap::new(),
                too_big: HashSet::new(),
                refused_accounts: HashSet::new(),
                workers: None,
                trusted: TrustedFolders::new(data_dir.join("trusted-folders.json")),
                conversation_tags: ConversationTags::new(data_dir.join("conversation-tags.json")),
                setups: HashMap::new(),
                lines: HashSet::new(),
                moves: HashMap::new(),
                steps: Default::default(),
            }),
            deps,
            this: this.clone(),
        })
    }

    pub(super) fn rc(&self) -> Rc<Self> {
        self.this.upgrade().expect("the list is there while one of its methods runs")
    }

    /// Runs `then` in `ms`, unless the list is gone by then or the alarm is dropped.
    pub(super) fn later(&self, ms: u64, then: impl FnOnce(Rc<Self>) + 'static) -> Alarm {
        let manager = self.this.clone();
        let task = spawn_local(async move {
            sleep(Duration::from_millis(ms)).await;
            if let Some(manager) = manager.upgrade() {
                then(manager);
            }
        });
        Alarm(task.abort_handle())
    }

    /// Reads the saved list back. A stop that comes meanwhile ends it there, the file as it was.
    pub async fn init(&self) -> io::Result<()> {
        let data_dir = self.deps.config().data_dir.clone();
        // --add-dir needs them to exist
        for folder in [self.logs_dir.clone(), uploads_folder(&data_dir), mods_folder(&data_dir)] {
            make_private(&folder)?;
        }
        let (stored, runs) = {
            let mut state = self.state.borrow_mut();
            state.trusted.load();
            state.conversation_tags.load();
            let stored = read_state(&self.state_file, self.deps.now(), |message| self.deps.log(message));
            state.commands = stored.commands;
            state.quota = stored.quota;
            state.quotas = stored.quotas;
            state.limit_questions = LimitQuestions::from(&stored.limit_questions, Box::new(random_id));
            state.cut.stopped = stored.stopped;
            state.cut.resumes = stored.resumes;
            state.loading = true;
            (stored.sessions, stored.runs)
        };
        self.restore_runs(runs, &stored);
        for mut info in stored {
            // saved before the vault: its project is read once, then kept (see create)
            if info.project.is_none() {
                let home = info.worktree.as_ref().map_or(info.cwd.as_str(), |worktree| worktree.home.as_str());
                info.project = Some(project_of(Path::new(home)).to_string_lossy().into_owned());
            }
            let id = info.id.clone();
            let log = self.open_log(&id).await;
            if self.stopping() {
                return Ok(());
            }
            let session = self.create_session(info, log.clone());
            session.restore_attachments();
            self.restore_run_of(&session);
            self.after_a_stop(&session, &log);
            if session.state() == SessionState::Closed {
                log.release();
            }
            let signed_out = session.snapshot().signed_out;
            {
                let mut state = self.state.borrow_mut();
                state.logs.insert(id.clone(), log);
                state.sessions.insert(id.clone(), session);
            }
            if signed_out {
                let account = self.account_of(&id);
                self.state.borrow_mut().refused_accounts.insert(account);
            }
        }
        {
            let mut state = self.state.borrow_mut();
            state.loading = false;
            state.cut.stopped.clear();
        }
        self.arm_release_timer();
        self.save();
        self.sweep();
        self.check_worktrees().await;
        self.restore_queues().await;
        spawn_local(self.rc().refresh_open_git());
        let manager = self.rc();
        spawn_local(async move { manager.fill_contexts().await });
        self.probe_all();
        // Remote Control was on when the server stopped: back on, on the same session of claude.ai
        for session in self.all() {
            if session.snapshot().remote_session.is_some() {
                self.remote_on(&session);
            }
        }
        self.resume_due();
        Ok(())
    }

    fn arm_release_timer(&self) {
        let alarm = self.later(LOG_RELEASE_EVERY_MS, |manager| {
            manager.release_idle_logs();
            manager.arm_release_timer();
        });
        // the alarm that rang is dropped here, its task done but for this line
        self.state.borrow_mut().release_timer = Some(alarm);
    }

    fn release_idle_logs(&self) {
        let now = self.deps.now();
        let logs: Vec<(String, SessionLog)> = self.state.borrow().logs.iter().map(|(id, log)| (id.clone(), log.clone())).collect();
        for (id, log) in logs {
            if self.state_of(&id) == Some(SessionState::Closed) && now - log.used_at() > LOG_IDLE_MS {
                log.release();
            }
        }
    }

    /// How full the context of the sessions saved without it is, and their prompt cache, from their conversation on disk.
    /// The window's size is not there: it is taken from a session with the same model.
    async fn fill_contexts(&self) {
        let windows: HashMap<String, Num> = self
            .list()
            .into_iter()
            .filter_map(|info| info.context.filter(|context| context.max.0 > 0.0 && !info.active_model.is_empty()).map(|context| (info.active_model, context.max)))
            .collect();
        for session in self.all() {
            let info = session.snapshot();
            if (info.context.is_some() && info.cache.is_some()) || !info.resumable {
                continue;
            }
            let (cwd, conversation, home) = (info.cwd.clone(), session.conversation_id(), self.deps.home());
            // a whole conversation is read: not on the server's thread
            let Ok(LastUse { context, cache }) = tokio::task::spawn_blocking(move || last_use(&cwd, &conversation, &home)).await else { continue };
            if let Some(last) = context {
                let model = if last.model.is_empty() { &info.active_model } else { &last.model };
                if let Some(max) = windows.get(model) {
                    session.recall_context(shared::types::ContextFill { used: Num(last.used), max: *max });
                }
            }
            if let Some(cache) = cache {
                session.recall_cache(cache);
            }
        }
    }

    pub(super) async fn open_log(&self, id: &str) -> SessionLog {
        let (manager, session) = (self.this.clone(), id.to_owned());
        let log = SessionLog::new(self.logs_dir.join(format!("{id}.jsonl")), move |error| {
            if let Some(manager) = manager.upgrade() {
                manager.log_failed(&session, error);
            }
        });
        log.load().await;
        for who in orphan_worker_ids(&log.in_memory()) {
            let zero = Num(0.0);
            log.append(self.deps.now(), OfficeEvent::Leave { who, ok: false, tokens: zero, tools: zero, ms: zero, failure: None });
        }
        log
    }

    fn log_failed(&self, id: &str, error: &io::Error) {
        self.deps.log(&format!("log write failed for session {id}: {error}"));
        // told from inside a write: nothing that may be borrowed by then is waited for
        let session = self.state.try_borrow().ok().and_then(|state| state.sessions.get(id).cloned());
        let name = session.map_or_else(|| crate::base::text::slice(id, 0, Some(8)), |session| session.snapshot().name);
        self.tell(OwnMessage::Toast { kind: ToastKind::Error, text: (st().sessions.log_failed)(&name, &error.to_string()), r#ref: None, back: None });
    }

    pub(super) fn tell(&self, message: OwnMessage) {
        self.deps.broadcast(ServerMessage { message, machine: None });
    }

    pub(super) fn all(&self) -> Vec<Rc<Session>> {
        self.state.borrow().sessions.iter().map(|(_, session)| session.clone()).collect()
    }

    pub(super) fn get(&self, id: &str) -> Option<Rc<Session>> {
        self.state.borrow().sessions.get(id).cloned()
    }

    pub(crate) fn session(&self, id: &str) -> Result<Rc<Session>, String> {
        self.get(id).ok_or_else(|| st().sessions.not_found.to_owned())
    }

    pub(super) fn stopping(&self) -> bool {
        self.state.borrow().stopping
    }

    pub(super) fn workers(&self) -> Option<Rc<dyn SessionWorkers>> {
        self.state.borrow().workers.clone()
    }

    pub fn list(&self) -> Vec<SessionInfo> {
        self.all().iter().map(|session| session.snapshot()).collect()
    }

    /// `list`, of the sessions of one pipeline run alone: the others are not copied.
    pub fn list_of_run(&self, run_id: &str) -> Vec<SessionInfo> {
        let member = |session: &Rc<Session>| session.get().info.team.as_ref().is_some_and(|team| team.run_id == run_id);
        self.all().iter().filter(|session| member(session)).map(|session| session.snapshot()).collect()
    }

    // ── persistence ──
    /// Writes sessions.json a little later, once for all that changed meanwhile.
    pub(crate) fn save(&self) {
        if self.state.borrow().save_timer.is_some() {
            return;
        }
        let alarm = self.later(SAVE_DELAY_MS, |manager| {
            manager.state.borrow_mut().save_timer = None;
            manager.save_now();
        });
        self.state.borrow_mut().save_timer = Some(alarm);
    }

    pub(super) fn save_now(&self) {
        // only a part of the file is in memory
        if self.state.borrow().loading {
            return;
        }
        let sessions = self.list();
        let runs = self.saved_runs();
        let state = self.state.borrow();
        let saved = SavedState {
            sessions,
            commands: &state.commands,
            quota: state.quota.as_ref(),
            quotas: &state.quotas,
            limit_questions: &state.limit_questions.saved(),
            stopped: &state.cut.stopped,
            resumes: &state.cut.resumes,
            runs,
        };
        if let Err(error) = write_state(&self.state_file, saved) {
            drop(state);
            self.deps.log(&format!("cannot save sessions.json: {error}"));
        }
    }

    /// Removes in the background the threads of sessions switched off too long ago, then the stored pictures and files no
    /// thread names any more.
    pub(super) fn sweep(&self) {
        {
            let mut state = self.state.borrow_mut();
            if state.sweeping {
                state.sweep_again = true;
                return;
            }
            state.sweeping = true;
        }
        let manager = self.rc();
        spawn_local(async move {
            loop {
                manager.sweep_once().await;
                let mut state = manager.state.borrow_mut();
                if !std::mem::take(&mut state.sweep_again) {
                    state.sweeping = false;
                    return;
                }
            }
        });
    }

    async fn sweep_once(&self) {
        self.drop_old_threads().await;
        let data_dir = self.deps.config().data_dir.clone();
        let mut named = match named_in_logs_and(&self.logs_dir, &[&ATTACHMENT_PATTERN, &UPLOAD_PATTERN], &[data_dir.join("teams.json")]).await {
            Ok(named) => named,
            Err(error) => return self.deps.log(&format!("cannot sweep the attachments: {error}")),
        };
        // the last screenshots of the user's Chrome are shown in their Browser view, named by no log
        let shown: HashSet<String> = self.list().into_iter().filter_map(|info| info.chrome?.picture.map(|picture| picture.name)).collect();
        for message in self.list().into_iter().flat_map(|info| info.queued.unwrap_or_default()) {
            named[0].extend(message.kept_images);
            named[1].extend(message.kept_files.iter().filter_map(|id| id.split_once('/')).map(|(folder, _)| folder.to_owned()));
        }
        let now = self.deps.now() as i64;
        if let Err(error) = sweep_attachments(&attachments_folder(&data_dir), &named[0], now, &shown).await {
            self.deps.log(&format!("cannot sweep the attachments: {error}"));
        }
        if let Err(error) = sweep_uploads(&uploads_folder(&data_dir), &named[1], now).await {
            self.deps.log(&format!("cannot sweep the uploads: {error}"));
        }
    }

    async fn drop_old_threads(&self) {
        let Ok(mut files) = tokio::fs::read_dir(switched_off_folder(&self.logs_dir)).await else { return };
        while let Ok(Some(file)) = files.next_entry().await {
            let written = file.metadata().await.and_then(|metadata| metadata.modified());
            let age = written.ok().and_then(|written| written.elapsed().ok());
            if age.is_some_and(|age| age > SWITCHED_OFF_KEPT)
                && let Err(error) = tokio::fs::remove_file(file.path()).await
            {
                self.deps.log(&format!("cannot drop the old threads: {error}"));
            }
        }
    }

    /// Stops every process (waiting ones stay waiting, working ones are marked closed), then writes everything to disk.
    pub async fn shutdown(&self) {
        let asides: Vec<String> = {
            let mut state = self.state.borrow_mut();
            state.stopping = true;
            state.save_timer = None;
            state.limit_timer = None;
            state.release_timer = None;
            state.asides.keys().cloned().collect()
        };
        if let Some(workers) = self.workers() {
            workers.stop_all();
        }
        for id in asides {
            self.close_aside(&id);
        }
        self.note_cut();
        self.stop_setups().await;
        self.queue_steps_over().await;
        let sessions = self.all();
        join_all(sessions.iter().map(|session| session.shutdown())).await;
        // the stops above asked for a save: this one is it
        self.state.borrow_mut().save_timer = None;
        self.save_now();
        for log in self.state.borrow().logs.values() {
            log.close();
        }
    }

    /// Puts a side question away, withdrawing it if it is still asked.
    pub fn close_aside(&self, id: &str) {
        let Some(entry) = self.state.borrow_mut().asides.remove(id) else { return };
        if let Some(stop) = entry.stop {
            stop();
        }
        self.tell(OwnMessage::Aside { session_id: id.to_owned(), aside: None });
    }

    // ── read side ──
    /// Its state, None when it is gone. Pipelines and triggers ask it for many sessions every two seconds: list() copies
    /// every session at each call.
    pub fn state_of(&self, id: &str) -> Option<SessionState> {
        self.get(id).map(|session| session.state())
    }

    /// The program of each session that has one running.
    pub fn agent_pids(&self) -> Vec<(String, u32)> {
        let sessions = self.state.borrow().sessions.clone();
        sessions.iter().filter_map(|(id, session)| Some((id.to_owned(), session.pid()?))).collect()
    }

    pub fn folder_of(&self, id: &str) -> Option<String> {
        self.get(id).map(|session| session.snapshot().cwd)
    }

    /// What a client missed: the events after `after`.
    pub fn log_since(&self, id: &str, after: f64) -> Since {
        let log = self.state.borrow().logs.get(id).cloned();
        log.map_or_else(|| Since { events: Vec::new(), truncated: false }, |log| log.since(after))
    }

    pub async fn read_log(&self, id: &str, after: f64) -> Since {
        let log = self.state.borrow().logs.get(id).cloned();
        match log {
            Some(log) => log.read(after, self.deps.now()).await,
            None => Since { events: Vec::new(), truncated: false },
        }
    }

    pub async fn read_earlier(&self, id: &str, before: f64) -> Since {
        let log = self.state.borrow().logs.get(id).cloned();
        match log {
            Some(log) => log.earlier(before).await,
            None => Since { events: Vec::new(), truncated: false },
        }
    }

    pub fn last_said(&self, id: &str) -> String {
        let log = self.state.borrow().logs.get(id).cloned();
        let events = log.map(|log| log.in_memory()).unwrap_or_default();
        // its own agent's, not those of a sub-agent still talking
        let said = |logged: LoggedEvent| match logged.ev {
            OfficeEvent::Say { who, text, .. } if who == "chef" => Some(text),
            _ => None,
        };
        visible_events(&events).into_iter().rev().find_map(said).unwrap_or_default()
    }

    /// The name other Claude Code sessions reach a session by, when it is not its `name`.
    pub fn address(&self, id: &str) -> Option<String> {
        self.get(id)?.other_address()
    }

    pub fn commands(&self) -> Vec<SlashCommand> {
        self.state.borrow().commands.clone()
    }

    pub fn folder_commands(&self) -> Vec<(String, Vec<SlashCommand>)> {
        self.state.borrow().folder_commands.iter().map(|(folder, commands)| (folder.to_owned(), commands.clone())).collect()
    }

    pub fn models(&self) -> Vec<ModelChoice> {
        self.state.borrow().models.clone()
    }

    pub fn open_limit_questions(&self) -> Vec<LimitQuestion> {
        self.state.borrow().limit_questions.open()
    }

    /// Read field by field, never through a copy of the session: the key store asks this while it lists that session's
    /// keys, and a copy lists them.
    pub fn place_of(&self, id: &str) -> Option<Place> {
        let session = self.get(id)?;
        let info = &session.get().info;
        Some(Place {
            name: info.name.clone(),
            cwd: info.cwd.clone(),
            project: info.project.clone(),
            trigger: info.trigger.is_some(),
            untrusted: info.untrusted == Some(true),
            spawned: info.spawned,
        })
    }

    // ── what is asked of one session ──
    pub fn answer(&self, id: &str, request_id: &str, decision: &PermissionDecision) -> Result<(), String> {
        self.session(id)?.answer(request_id, decision)
    }

    pub fn answer_because(&self, id: &str, request_id: &str, decision: &PermissionDecision, reason: Option<String>) -> Result<(), String> {
        self.session(id)?.answer_because(request_id, decision, reason)
    }

    pub fn forget_allowed(&self, id: &str, rule: &str) -> Result<(), String> {
        self.session(id)?.forget_allowed(rule);
        Ok(())
    }

    pub fn whole_request(&self, id: &str, request_id: &str) -> Option<WholeRequest> {
        self.get(id)?.whole_request(request_id)
    }

    pub fn reply(&self, id: &str, request_id: &str, answers: &Json) -> Result<(), String> {
        self.session(id)?.reply(request_id, answers)
    }

    pub fn interrupt(&self, id: &str) -> Result<(), String> {
        self.session(id)?.interrupt();
        Ok(())
    }

    pub fn unqueue(&self, id: &str, queue_id: &str) -> Result<(), String> {
        self.session(id)?.unqueue(queue_id);
        self.wake_queues();
        Ok(())
    }

    /// The user writes to the session: what a failed or stopped turn held back leaves with it.
    pub fn let_queue_go(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.let_queue_go();
        }
    }

    pub fn send_now(&self, id: &str) -> Result<(), String> {
        self.session(id)?.send_now()
    }

    pub fn finish_after_turn(&self, id: &str, quiet: bool) -> Result<(), String> {
        self.session(id)?.finish_after_turn(quiet);
        Ok(())
    }

    /// finish_run said the session's last turn had nothing for the user
    pub fn finishes_quietly(&self, id: &str) -> bool {
        self.get(id).is_some_and(|session| session.finishes_quietly())
    }

    /// The user saw the session up to `seq`, on one of their screens.
    pub fn mark_seen(&self, id: &str, seq: f64) {
        if let Some(session) = self.get(id) {
            session.mark_seen(seq);
        }
    }

    /// The names of a session's keys changed: the page is told.
    pub fn secrets_changed(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.secrets_changed();
        }
    }

    pub async fn rest(&self, id: &str) -> Result<(), String> {
        self.session(id)?.rest().await;
        Ok(())
    }

    pub fn call_back(&self, id: &str) -> Result<(), String> {
        self.session(id)?.call_back()
    }

    pub fn release(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.release(st().sessions.stopped.idle, None);
        }
    }

    /// The user writes to the session from the page: it is followed now.
    pub fn take_over(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.take_over();
        }
    }

    /// News calls it back from rest with nobody left to put it there again: it rests once it has answered.
    pub fn rest_again(&self, id: &str) {
        if let Some(session) = self.get(id) {
            session.rest_again();
        }
    }

    // ── workers ──
    /// Set once the registry of workers exists: it needs the sessions, and they stop its workers with them.
    pub fn attach_workers(&self, workers: Rc<dyn SessionWorkers>) {
        self.state.borrow_mut().workers = Some(workers);
    }

    /// What a worker is told of its session; None for an unknown one. Trust is read again at each call: a folder that came
    /// to run code since the launch (a worker may write it) gets no worker until the user trusts it.
    pub fn worker_info(&self, id: &str) -> Option<WorkerSeat> {
        let info = self.get(id)?.snapshot();
        let untrusted = info.untrusted == Some(true) || !self.session_trusted(&info);
        Some(WorkerSeat { cwd: info.cwd, untrusted, workers: info.workers.unwrap_or_default(), names: info.subagents.into_iter().map(|subagent| subagent.name).collect() })
    }

    /// What a worker does, in the thread of its session.
    pub fn record_worker(&self, id: &str, ev: OfficeEvent) {
        use OfficeEvent as Ev;
        let shown = matches!(ev, Ev::Hire { .. } | Ev::Act { .. } | Ev::ActDone { .. } | Ev::Say { .. } | Ev::Report { .. } | Ev::Leave { .. } | Ev::Files { .. });
        if shown && let Some(session) = self.get(id) {
            session.announce(ev);
        }
    }

    pub fn set_workers(&self, id: &str, list: Vec<WorkerInfo>) {
        if let Some(session) = self.get(id) {
            session.set_workers(list);
        }
    }

    pub(crate) fn turn_ended(&self, id: &str, how: TurnEnd) {
        self.deps.on_turn_end(id, how);
        if how == TurnEnd::Done {
            self.state.borrow_mut().cut.resumes.remove(id);
            self.rest_when_done(id);
            self.state.borrow_mut().idle_compact_paused = false;
        }
        if self.state.borrow().switching_browsers.contains(id) {
            self.switch_browsers(id);
        }
        self.fall_back(id);
        self.refresh_git(id);
        self.turn_ended_on_branch(id, how);
    }
}
