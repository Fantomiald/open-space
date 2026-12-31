//! A message leaving: the process started when there is none, and what Claude is told along with the text.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use shared::lists::cuts::visible_events;
use shared::lists::js;
use shared::types::{Handoff, ImageUpload, Num, OfficeEvent, UploadedFile};

use crate::agents::specs::handoff::{HandoffOptions, handoff_text};
use crate::agents::specs::labels::agent_label;
use crate::claude::process::{AcpLaunch, LaunchOptions, ProcessHandlers, chrome_note, mods_note, place_note, rename_note, secrets_note, shared_browser_note, workers_note};
use crate::claude::stream::normalizer::{Normalizer, Tally};
use crate::i18n::st;
use crate::sessions::session::{Author, LastAsk, Session};
use crate::sessions::store::state::MachineInput;
use crate::settings::names::draft_title;

/// How much of a line left pending its agent is reminded of: enough to know it, with every message.
const MAX_REMINDED: usize = 80;

/// The name of the slash command a message starts with.
fn command_of(message: &str) -> Option<String> {
    let name: String = message.strip_prefix('/')?.chars().take_while(|&c| !shared::lists::js::is_space(c)).collect();
    (!name.is_empty()).then_some(name)
}

impl Session {
    /// `shown`: what the thread shows instead of the text; `handoff`: the text is the thread handed over, from there;
    /// The sessions it names with "@" are woken
    /// once it is starting or at work, so the room one of them needs never takes its process. An error, the session left as
    /// it was, when no process can start (too many alive).
    pub(crate) fn deliver(&self, clean: &str, images: Vec<ImageUpload>, files: Vec<String>, shown: Option<String>, handoff: Option<Handoff>, author: Author) -> Result<(), String> {
        let spawning = !self.alive();
        let again_after = self.set().again_after.take();
        if let Some(refused) = self.deps.over_budget().filter(|_| !spawning) {
            return Err(refused);
        }
        if spawning {
            // a new conversation gets the name in its system prompt, where it works, and the browsers its process was
            // launched with
            let fresh = !self.get().info.resumable && self.get().info.fork_of.is_none();
            self.start_process()?;
            if fresh {
                let told_secrets = self.deps.secret_names().is_some();
                let told_workers = !self.deps.workers().is_empty();
                let told_mods = self.deps.claude_mods().is_some();
                let (shared, chrome) = (self.deps.shared_browser(), self.deps.chrome());
                let mut inner = self.set();
                inner.info.introduced_as = Some(inner.info.name.clone());
                inner.info.told_place = Some(inner.info.cwd.clone());
                inner.info.told_secrets = told_secrets;
                inner.info.told_workers = told_workers;
                inner.info.told_mods = told_mods;
                inner.info.told_shared_browser = shared;
                inner.info.told_chrome = chrome;
            }
            self.set().info.error = None;
        }
        self.clear_idle_timer();
        let command = if author.sender().is_some() { None } else { command_of(clean) };
        {
            let mut inner = self.set();
            inner.retry_timer = None;
            inner.suggestion = None;
            inner.turn_output = false;
            inner.interrupted = false;
            // a new turn: what it ends with may be for the user again
            inner.quiet_finish = false;
            inner.finishing = false;
            // a message calls a resting session back from the break room, and is news to read again
            inner.info.resting = None;
            inner.info.quiet_from = None;
            // it goes on from here: nothing to undo nor another answer to show
            inner.info.rewound = None;
            inner.info.versions = None;
            inner.info.unread = false;
            if let Some(command) = &command {
                inner.info.command.clone_from(command);
            }
            if command.as_deref() == Some("compact") {
                inner.info.compacting = Some(shared::types::Compacting::Manual);
            }
        }
        let untitled = {
            let info = &self.get().info;
            info.title.as_ref().is_none_or(String::is_empty) && !info.named
        };
        let wordless = crate::base::text::trim(clean).is_empty();
        if !author.quiet() && untitled && command.is_none() {
            self.set().titled_by_answer = wordless && !(images.is_empty() && files.is_empty());
        }
        if !author.quiet() && untitled && command.is_none() && !wordless {
            {
                let mut inner = self.set();
                inner.info.title = Some(draft_title(clean)).filter(|title| !title.is_empty());
                inner.info.title_draft = inner.info.title.is_some();
            }
            self.ask_title(clean);
        }
        let told = author.sender().map_or_else(|| clean.to_owned(), |sender| (st().prompt.from_session)(&sender.name, &sender.id) + clean);
        let outgoing = self.with_notes(&told, command.is_some());
        let provider = self.provider_id();
        let pending = if command.is_some() || handoff.is_some() {
            None
        } else {
            let kept = self.get().info.pending_handoff.clone();
            kept.or_else(|| self.lost_thread(&provider))
        };
        self.set().carried = handoff.clone().or_else(|| pending.clone());
        let mut outgoing = outgoing;
        if let Some(pending) = pending {
            let log = self.deps.log();
            let options =
                HandoffOptions { since: pending.since.map(|num| num.0), from: &pending.from, until: again_after, lost: Some(log.dropped_up_to()), ..HandoffOptions::default() };
            let thread = handoff_text(&visible_events(&log.in_memory()), options);
            if !thread.is_empty() {
                outgoing = format!("{thread}\n\n{outgoing}");
            }
        }
        self.set().last_ask = (shown.is_none() || handoff.is_some()).then(|| LastAsk {
            text: clean.to_owned(),
            images: images.clone(),
            files: files.clone(),
            handoff: handoff.as_ref().map(|_| provider.clone()),
            relay: handoff.clone(),
            author: author.clone(),
        });
        let switched = self.set().switched_from.take();
        if switched.is_some_and(|from| from != provider) {
            self.note((st().sessions.provider_takes)(&agent_label(&provider)));
        }
        let names = images.iter().map(|image| self.deps.save_image(image)).collect::<Result<Vec<_>, _>>()?;
        // like a file dropped in the terminal: its path in the message, Claude opens it with its tools
        let uploaded = self.uploaded(&files);
        let attached = if uploaded.is_empty() { String::new() } else { (st().prompt.attached)(&uploaded.iter().map(|(_, path)| path.clone()).collect::<Vec<_>>()) };
        self.set().asked_after = again_after.unwrap_or_else(|| self.deps.log().last_seq());
        let missing = files.len() - uploaded.len();
        let shown_files: Vec<_> = uploaded.into_iter().map(|(file, _)| file).collect();
        if again_after.is_none() {
            self.record(OfficeEvent::Start {
                text: shown.unwrap_or_else(|| clean.to_owned()),
                images: (!names.is_empty()).then_some(names),
                files: (!shown_files.is_empty()).then_some(shown_files),
                handoff: handoff.is_some(),
                quiet: author.quiet(),
                sender: author.sender().cloned(),
                steered: false,
            });
        }
        if missing > 0 {
            self.note((st().sessions.uploads_gone)(missing as f64));
        }
        // the files as they are before its first turn, to go back before its first message
        let untouched = self.get().info.turns.0 == 0.0 && self.get().info.checkpoint_from.is_none();
        if untouched {
            self.deps.on_checkpoint(0.0);
        }
        self.apply(if spawning { MachineInput::Spawn } else { MachineInput::Send }, None);
        let mentioned = if command.is_some() { String::new() } else { self.deps.mentioned(clean) };
        self.prompted();
        if !mentioned.is_empty() {
            outgoing = format!("{outgoing}\n\n{mentioned}");
        }
        let message = [outgoing, attached].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
        let process = self.get().process.clone();
        if let Some(process) = process {
            process.send(&message, &images);
        }
        Ok(())
    }

    pub(crate) fn uploaded(&self, files: &[String]) -> Vec<(UploadedFile, String)> {
        let found = |id: &String| {
            let file = self.deps.upload_path(id)?;
            let name = file.file_name()?.to_string_lossy().into_owned();
            let size = std::fs::metadata(&file).ok()?.len();
            Some((UploadedFile { id: id.clone(), name, size: Num(size as f64) }, file.to_string_lossy().into_owned()))
        };
        files.iter().filter_map(found).collect()
    }

    /// The text with what the conversation has not been told yet. A slash command must stay first in its message: the
    /// notes then go with the next plain message.
    fn with_notes(&self, clean: &str, command: bool) -> String {
        let mut outgoing = clean.to_owned();
        if command {
            return outgoing;
        }
        let (user, _) = self.deps.identity();
        let shown = self.shown_name();
        if self.get().info.introduced_as.as_deref() != Some(shown.as_str()) {
            outgoing = rename_note(&shown) + &outgoing;
            self.set().info.introduced_as = Some(shown);
        }
        // moved since it last worked (into its worktree, back to the main checkout): told where it now is
        let moved = {
            let info = &self.get().info;
            info.told_place.as_ref().is_some_and(|place| *place != info.cwd).then(|| (info.cwd.clone(), info.worktree.clone()))
        };
        if let Some((cwd, worktree)) = moved {
            outgoing = place_note(&cwd, worktree.as_ref()) + &outgoing;
            self.set().info.told_place = Some(cwd);
        }
        // the shared browser or the user's Chrome came after its conversation started, or replaced the other: told what it
        // is for, once
        if !self.get().info.told_shared_browser && self.deps.shared_browser() {
            outgoing = shared_browser_note(&user) + &outgoing;
            let mut inner = self.set();
            inner.info.told_shared_browser = true;
            inner.info.told_chrome = false;
        }
        if !self.get().info.told_chrome && self.deps.chrome() {
            outgoing = chrome_note(&user) + &outgoing;
            let mut inner = self.set();
            inner.info.told_chrome = true;
            inner.info.told_shared_browser = false;
        }
        if !self.get().info.told_secrets && self.deps.secret_names().is_some() {
            outgoing = secrets_note(&user) + &outgoing;
            self.set().info.told_secrets = true;
        }
        let workers = self.deps.workers();
        if !self.get().info.told_workers && !workers.is_empty() {
            outgoing = workers_note(&workers, &self.deps.image_workers(), &self.deps.added_agents()) + &outgoing;
            self.set().info.told_workers = true;
        }
        if !self.get().info.told_mods
            && let Some(found) = self.deps.claude_mods()
        {
            outgoing = mods_note(&user, &found) + &outgoing;
            self.set().info.told_mods = true;
        }
        if let Some(open) = &self.get().info.pending {
            let lines = open.iter().map(|item| js::head(&item.text, MAX_REMINDED)).collect::<Vec<_>>().join(" · ");
            outgoing = (st().prompt.still_pending)(&lines) + &outgoing;
        }
        if std::mem::take(&mut self.set().info.files_moved_on) {
            outgoing = format!("{}{outgoing}", st().prompt.files_moved_on);
        }
        let notes = std::mem::take(&mut self.set().shell_notes);
        if !notes.is_empty() {
            outgoing = format!("{}\n\n{outgoing}", notes.join("\n\n"));
        }
        outgoing
    }

    /// The whole thread, for an agent that has seen it but holds no conversation of its own any more (seen_by): its next
    /// message carries it, as a handoff would.
    fn lost_thread(&self, provider: &str) -> Option<Handoff> {
        let seen = self.get().info.provider_seen.as_ref().is_some_and(|seen| seen.get(provider).is_some());
        (provider != "claude" && seen && self.seen_by(provider).is_none()).then(|| Handoff { from: provider.to_owned(), since: None })
    }

    /// The thread an agent that lost its own conversation is told before its first message: up to that message, and only up
    /// to what the handoff that message carries does not tell already.
    fn lost_history(&self, provider: &str) -> String {
        let until = match &self.get().carried {
            Some(carried) => carried.since.map(|num| num.0),
            None => Some(self.get().asked_after),
        };
        let Some(until) = until else { return String::new() };
        let log = self.deps.log();
        let options = HandoffOptions { since: None, from: provider, until: Some(until), lost: Some(log.dropped_up_to()), ..HandoffOptions::default() };
        handoff_text(&visible_events(&log.in_memory()), options)
    }

    pub(crate) fn start_process(&self) -> Result<(), String> {
        // as many as it takes: the limit may have been lowered under the number of idle ones
        let mut freed = true;
        while freed && self.deps.live_count() >= self.deps.max_live() {
            freed = self.deps.make_room();
        }
        if self.deps.live_count() >= self.deps.max_live() {
            return Err((st().sessions.too_many)(self.deps.max_live() as f64));
        }
        let info = self.get().info.clone();
        let cwd = self.deps.allowed_directory(&info.cwd).ok_or_else(|| st().sessions.folder_gone.to_owned())?;
        let tally = self.set().tally.get_or_insert_with(|| Rc::new(RefCell::new(Tally::new(info.resumable || info.fork_of.is_some())))).clone();
        let normalizer = Rc::new(RefCell::new(Normalizer::new(Some(cwd.clone()), tally)));
        let launch_name = self.launch_name();
        self.set().launched_name.clone_from(&launch_name);
        let acp = info.provider.clone().map(|provider| {
            let conversation = info.provider_conversations.as_ref().and_then(|kept| kept.get(provider.as_str()).cloned()).filter(|id| !id.is_empty());
            let (session, spoken) = (self.this.clone(), provider.clone());
            let on_conversation = Rc::new(move |id: String| {
                if let Some(session) = session.upgrade() {
                    session.on_provider_conversation(&spoken, id);
                }
            });
            let (session, spoken) = (self.this.clone(), provider.clone());
            let history = Rc::new(move || session.upgrade().map(|session| session.lost_history(spoken.as_str())).unwrap_or_default());
            let fork = info.provider_fork.as_ref() == Some(&provider);
            AcpLaunch { provider, conversation, fork, on_conversation, history: Some(history) }
        });
        let (user, note) = self.deps.identity();
        let launch = LaunchOptions {
            cwd: cwd.clone(),
            acp,
            session_id: self.conversation_id(),
            resume: info.resumable,
            model: info.model,
            effort: info.effort,
            ultracode: info.ultracode == Some(true),
            fast_mode: info.fast_mode == Some(true),
            permission_mode: info.permission_mode,
            name: launch_name,
            user,
            note,
            ways: info.agent.as_deref().and_then(|agent| self.deps.agent_ways(agent)),
            untrusted: info.untrusted == Some(true),
            settings: self.deps.claude_settings(),
            prompt_suggestions: self.deps.prompt_suggestions() && info.trigger.is_none(),
            fork_of: info.fork_of,
            fork_at: info.fork_at,
            worktree: info.worktree,
            agent: info.role,
            run: info.trigger.is_some(),
            run_of: info.trigger.map(|trigger| trigger.name),
            allowed_tools: info.allowed_tools.unwrap_or_default(),
            always_allowed: info.always_allowed.unwrap_or_default(),
            restrict: info.restrict,
            hidden: self.deps.hidden(),
            hold_pushes: self.get().pushes_held,
            ..LaunchOptions::default()
        };
        let generation = {
            let mut inner = self.set();
            inner.generation += 1;
            inner.generation
        };
        let (reader, ended) = (self.this.clone(), self.this.clone());
        let read = normalizer.clone();
        let handlers = ProcessHandlers {
            on_message: Box::new(move |message| {
                if let Some(session) = reader.upgrade() {
                    session.on_message(generation, &read, message);
                }
            }),
            on_exit: Box::new(move |exit| {
                if let Some(session) = ended.upgrade() {
                    session.on_exit(generation, exit);
                }
            }),
        };
        // refused: what a process before this one still has to say is heard
        let process = self.deps.spawn_process(launch, handlers).inspect_err(|_| self.set().generation -= 1)?;
        let mut inner = self.set();
        inner.normalizer = Some(normalizer);
        inner.folder = Path::new(&cwd).to_string_lossy().into_owned();
        inner.stop_request = None;
        inner.process = Some(process);
        Ok(())
    }
}
