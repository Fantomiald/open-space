//! A new session, a resumed one, a copy, and the messages that go to them.

use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;

use shared::accounts::providers::{is_worker_cli, provider_can, sign_in_command};
use shared::automation::triggers::is_restricted;
use shared::lists::session_names::is_numbered_name;
use shared::types::{
    ConversationPlace, Effort, FolderCode, ImageUpload, LoggedEvent, MergeState, Num, OfficeEvent, OwnMessage, PermissionMode, ProviderCapability, Record, SessionInfo,
    SessionOptions, SessionSender, SpawnedPolicy, Trust, WorkerCli,
};
use tokio::task::spawn_local;

use super::names::MAX_NAME;
use crate::agents::specs::labels::agent_label;
use crate::agents::specs::limit_question::random_id;
use crate::base::text;
use crate::files::guard::trust::{folder_code, runs_code, trusted_in_claude_code};
use crate::git::worktrees::{borrowed_place, folder_repo, is_made, kept_branch_of, kept_folder_of, project_of};
use crate::i18n::st;
use crate::sessions::manager::{Refused, SessionManager, Started};
use crate::sessions::session::{Session, new_session_info};
use crate::sessions::store::conversations::{Reach, Who, codex_conversation, import_conversation, last_exchanges, last_name, last_use, list_conversations, worktree_transcript};
use crate::sessions::store::log::switched_off_folder;
use crate::settings::names::{draft_title, pick_session_name};

/// The permission mode of a session that was asked none (shared/protocol.ts).
const DEFAULT_PERMISSION_MODE: &str = "auto";
/// A session in Remote Control keeps its process: those on by default leave this many live slots for the others.
const REMOTE_FREE_SLOTS: u64 = 2;
/// How many exchanges of a conversation are shown when it is taken up again.
const HISTORY: usize = 8;

/// What a folder would run, to tell whether two folders run the same.
fn code_of(folder: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let FolderCode { hooks, mcp_servers, settings, .. } = folder_code(Path::new(folder));
    (hooks, mcp_servers, settings)
}

impl SessionManager {
    /// Whether a folder may run with its own settings: it runs no code, or the user trusted it (here or in Claude Code).
    pub(crate) fn folder_trusted(&self, cwd: &str) -> bool {
        !runs_code(&folder_code(Path::new(cwd))) || trusted_in_claude_code(cwd, &self.deps.home()) || self.state.borrow().trusted.has(cwd)
    }

    pub(crate) fn session_trusted(&self, info: &SessionInfo) -> bool {
        if self.folder_trusted(&info.cwd) {
            return true;
        }
        info.worktree.as_ref().is_some_and(|worktree| self.folder_trusted(&worktree.home) && code_of(&info.cwd) == code_of(&worktree.home))
    }

    /// The folder of a session whose code may be run for it: one still trusted now, not only when it started.
    pub fn code_folder(&self, id: &str) -> Option<String> {
        let info = self.list().into_iter().find(|info| info.id == id)?;
        (info.untrusted != Some(true) && self.session_trusted(&info)).then_some(info.cwd)
    }

    /// Why a session cannot start on this agent now (not installed, signed out), or None when it can.
    pub fn agent_refused(&self, provider: &str) -> Option<String> {
        let factory = self.deps.spawn_acp_process().is_some();
        if factory && self.deps.agents_ready().iter().any(|ready| ready == provider) {
            return None;
        }
        let label = agent_label(provider);
        if self.deps.agent_off(provider) {
            return Some((st().sessions.provider_off)(&label));
        }
        let found = factory && self.deps.agents_found().iter().any(|found| found == provider);
        if found {
            return Some((st().sessions.provider_signed_out)(&label, &sign_in_command(provider)));
        }
        let missing = if self.deps.lacks_node(provider) { st().sessions.provider_needs_node } else { st().sessions.provider_missing };
        Some(missing(&label))
    }

    /// The agent a new session runs on instead of Claude: one asked for that is ready, in a trusted folder, for a
    /// conversation of its own that no run or pipeline starts.
    fn start_provider(&self, options: &SessionOptions, started: &Started, restricted: bool) -> Option<WorkerCli> {
        let provider = options.provider.as_deref().filter(|provider| *provider != "claude")?;
        if restricted || (options.resume_id.is_some() && provider != "codex") || started.trigger.is_some() || started.team.is_some() || self.deps.spawn_acp_process().is_none() {
            return None;
        }
        self.deps.agents_ready().into_iter().find(|ready| ready == provider)
    }

    fn holds_agent_conversation(&self, provider: &str, id: &str) -> bool {
        self.all().iter().any(|session| session.get().info.provider_conversations.as_ref().is_some_and(|kept| kept.get(provider).is_some_and(|held| held == id)))
    }

    fn names(&self) -> HashSet<String> {
        self.all().iter().map(|session| session.get().info.name.clone()).collect()
    }

    fn insert(&self, info: SessionInfo, log: crate::sessions::store::log::SessionLog) -> Rc<Session> {
        let id = info.id.clone();
        let session = self.create_session(info, log.clone());
        let mut state = self.state.borrow_mut();
        state.logs.insert(id.clone(), log);
        state.sessions.insert(id, session.clone());
        session
    }

    fn publish_new(&self, session: &Session) {
        self.tell(OwnMessage::Session { session: Box::new(session.snapshot()) });
        self.save();
    }

    /// A new session. `started`: what only the server sets, for a session a trigger, a pipeline or another one starts.
    pub async fn create(&self, options: SessionOptions, started: Started) -> Result<SessionInfo, Refused> {
        if self.stopping() {
            return Err(Refused::Said(st().sessions.stopping_no_create.to_owned()));
        }
        let run = started.run.clone().or_else(|| self.run_of(started.spawned_by.as_deref()?));
        if let Some(refused) = run.as_deref().and_then(|run| self.run_refusal(run)) {
            return Err(Refused::Said(refused));
        }
        let cwd = self.allowed(&options.cwd).ok_or_else(|| Refused::Said(st().sessions.outside_roots.to_owned()))?;
        // a folder running code of its own (hooks, MCP servers, settings) needs the user's word once (see trust.rs)
        let trusted = self.folder_trusted(&cwd);
        if !trusted && options.trust.is_none() {
            let code = folder_code(Path::new(&cwd));
            return Err(Refused::TrustNeeded { cwd, code });
        }
        if !trusted && options.trust == Some(Trust::Folder) {
            self.state.borrow_mut().trusted.add(&cwd).map_err(|error| Refused::Said(error.to_string()))?;
        }
        let restricted = !trusted && options.trust == Some(Trust::Restricted);
        let provider = self.start_provider(&options, &started, restricted);
        // without Claude Code only an agent can run a session
        if self.deps.spawn_process().is_none() && provider.is_none() && started.provider.is_none() {
            let said = &st().sessions;
            return Err(Refused::Said(if options.provider.is_none() && self.deps.agents_ready().is_empty() { said.no_agent } else { said.claude_missing }.to_owned()));
        }
        let on_codex = options.resume_id.clone().filter(|_| options.provider.as_deref() == Some("codex"));
        if on_codex.is_some() && provider.is_none() {
            let label = agent_label("codex");
            return Err(Refused::Said(if restricted {
                (st().sessions.agent_untrusted)(&label)
            } else {
                self.agent_refused("codex").unwrap_or_else(|| (st().sessions.provider_missing)(&label))
            }));
        }
        if on_codex.as_ref().is_some_and(|id| self.holds_agent_conversation("codex", id)) {
            return Err(Refused::Said(st().sessions.already_open.to_owned()));
        }
        let resume = options.resume_id.clone().filter(|_| on_codex.is_none());
        if resume.as_deref().is_some_and(|id| self.get(id).is_some()) {
            return Err(Refused::Said(st().sessions.already_open.to_owned()));
        }
        let home = self.deps.home();
        let taken = self.names();
        // one of Claude Desktop's, kept under the key of a worktree of the folder: its custom title is not a name
        let borrowed_from = resume.as_deref().filter(|_| options.isolate.is_none()).and_then(|id| worktree_transcript(&cwd, id, &home));
        let asked = options.name.as_deref().map(text::trim).unwrap_or_default();
        // a resumed conversation keeps the name its session had, unless someone else was asked for or took it since
        let former = resume.as_deref().filter(|_| borrowed_from.is_none() && asked.is_empty()).and_then(|id| last_name(&cwd, id, &home));
        let former_name = former.filter(|former| !self.taken_names("").contains(&former.to_lowercase())).map(|former| text::slice(&former, 0, Some(MAX_NAME)));
        let name = Some(text::slice(asked, 0, Some(MAX_NAME)))
            .filter(|asked| !asked.is_empty())
            .map(|asked| self.free_name(&asked, ""))
            .or_else(|| former_name.clone())
            .unwrap_or_else(|| pick_session_name(&taken));
        // a resumed conversation keeps its id: the session goes on with it through --resume
        let id = resume.clone().unwrap_or_else(random_id);
        let mode = options.permission_mode.as_ref().map_or(DEFAULT_PERMISSION_MODE, PermissionMode::as_str);
        let mut info = new_session_info(&id, &name, &cwd, options.model.as_deref().unwrap_or_default(), mode, self.deps.now());
        info.named = !asked.is_empty() || former_name.as_deref().is_some_and(|former| !is_numbered_name(former));
        info.resumable = resume.is_some();
        info.introduced_as = former_name;
        let mut found = None;
        if let Some(resume) = &resume {
            let (tags, title) = {
                let state = self.state.borrow();
                (state.conversation_tags.get(resume).cloned(), state.conversation_tags.title(resume).map(str::to_owned))
            };
            info.tags = tags;
            found = list_conversations(Reach::folder(&cwd), HashSet::new(), home.clone()).await.into_iter().find(|conversation| conversation.id == *resume);
            info.title = title.or_else(|| {
                let found = found.as_ref().filter(|_| !info.named)?;
                let title = if found.preview.starts_with(&found.title) { draft_title(&found.title) } else { found.title.clone() };
                Some(title).filter(|title| !title.is_empty())
            });
        }
        // switched off, its session left its thread aside (see forget): it comes back whole
        let restored = match &resume {
            Some(resume) => tokio::fs::rename(switched_off_folder(&self.logs_dir).join(format!("{resume}.jsonl")), self.logs_dir.join(format!("{resume}.jsonl"))).await.is_ok(),
            None => false,
        };
        info.effort = options.effort.clone().filter(|effort| !matches!(effort, Effort::Other(_)));
        info.ultracode = (options.ultracode == Some(true)).then_some(true);
        info.fast_mode = (options.fast_mode == Some(true)).then_some(true);
        info.untrusted = restricted.then_some(true);
        info.provider = provider;
        // a run or a pipeline's agent named on an agent works there or not at all: never on Claude instead, without a word
        if let Some(provider) = &started.provider {
            let refused = if restricted { Some((st().sessions.agent_untrusted)(&agent_label(provider))) } else { self.agent_refused(provider) };
            if let Some(refused) = refused {
                return Err(Refused::Said(refused));
            }
            info.provider = Some(provider.clone());
        }
        if let Some(provider) = info.provider.clone() {
            // ultracode is Claude Code's alone; an effort and fast mode go to the agent's options of those kinds
            info.ultracode = None;
            info.provider_models = options.provider_model.clone().map(|model| one(&provider, model));
            info.provider_options = options.provider_options.clone().map(|chosen| one(&provider, chosen));
        }
        let codex_talk = match &on_codex {
            Some(id) => Some(
                codex_conversation(id.clone(), home.clone(), HISTORY)
                    .await
                    .filter(|(folder, ..)| self.allowed(folder).as_deref() == Some(cwd.as_str()))
                    .ok_or_else(|| Refused::Said(st().sessions.codex_conversation_gone.to_owned()))?,
            ),
            None => None,
        };
        if let (Some(id), Some((_, title, _))) = (&on_codex, &codex_talk) {
            info.provider_conversations = Some(one("codex", id.clone()));
            info.title = Some(draft_title(title)).filter(|title| !title.is_empty() && !info.named);
        }
        // the project of its keys (keys/vault.rs), read now from the folder the user chose and kept: never read again from
        // files its agent could write; its worktrees are of the same repository
        info.project = Some(project_of(Path::new(&cwd)).to_string_lossy().into_owned());
        info.ticket.clone_from(&options.ticket);
        info.spawned = started.spawned;
        info.spawned_by = started.spawned_by;
        info.from_run = started.from_run;
        info.strict_modes = info.spawned_by.is_some() && info.provider.is_some();
        info.rest_when_done = matches!(started.afterwards, Some(SpawnedPolicy::Close | SpawnedPolicy::Hide));
        info.hidden = started.afterwards == Some(SpawnedPolicy::Hide);
        info.trigger = started.trigger;
        info.team = started.team;
        info.agent = options.agent.clone();
        info.role = started.role;
        info.allowed_tools = Some(started.allowed_tools).filter(|tools| !tools.is_empty());
        info.restrict = started.restrict.filter(is_restricted);
        info.accounts_browser = started.accounts_browser.filter(|browser| *browser != self.deps.accounts_browser());
        let preferred = self.deps.default_account();
        let account = options.account.clone().unwrap_or_else(|| {
            let spare = (self.full(&preferred) && self.deps.account_fallback()).then(|| self.spare_account(&preferred)).flatten();
            spare.unwrap_or(preferred)
        });
        info.account = Some(account).filter(|account| !account.is_empty() && self.deps.accounts().is_some_and(|accounts| accounts.has(account)));
        let log = self.open_log(&id).await;
        let session = self.insert(info, log);
        if let Some(run) = run.or_else(|| started.caps.map(|_| id.clone())) {
            self.count_in_run(&session, &run, started.caps);
        }
        if resume.is_none() && on_codex.is_none() {
            self.state.borrow_mut().awaiting_tag.insert(id.clone());
        }
        self.publish_new(&session);
        let info = session.snapshot();
        let untrusted = info.untrusted == Some(true);
        if self.state.borrow().folder_commands.get(&cwd).is_none() {
            self.probe_folder(&cwd, untrusted);
        }
        if untrusted
            && info.provider.is_none()
            && let Some(asked) = options.provider.as_deref().filter(|asked| is_worker_cli(asked))
        {
            session.announce(OfficeEvent::Note { text: (st().sessions.agent_untrusted_start)(&agent_label(asked)) });
        }
        if let Some((_, title, exchanges)) = codex_talk {
            let exchanges: Vec<(bool, String)> = exchanges.into_iter().map(|exchange| (matches!(exchange.who, Who::User), exchange.text)).collect();
            session.show_history(if title.is_empty() { st().sessions.untitled_conversation } else { &title }, &exchanges);
        }
        if let Some(resume) = &resume {
            let title = info.title.clone().or_else(|| found.as_ref().map(|found| found.title.clone()));
            let exchanges = if restored { Vec::new() } else { last_exchanges(&cwd, resume, HISTORY, &home) };
            let exchanges: Vec<(bool, String)> = exchanges.into_iter().map(|exchange| (matches!(exchange.who, Who::User), exchange.text)).collect();
            session.show_history(title.as_deref().unwrap_or(st().sessions.untitled_conversation), &exchanges);
            // its prompt cache as the conversation left it: the first message tells whether it expired meanwhile
            if let Some(cache) = last_use(&cwd, resume, &home).cache {
                session.recall_cache(cache);
            }
        }
        // on a branch of its own: the worktree is made while the first message waits in the queue; a conversation that
        // was switched off with its branch kept gets that branch's worktree back
        let repo = if options.isolate.is_some() || resume.is_some() { folder_repo(Path::new(&cwd)).await.ok().flatten() } else { None };
        let kept = match (&resume, &repo) {
            (Some(resume), Some(repo)) => {
                let folder = kept_folder_of(Path::new(&repo.root), resume).await.ok().flatten().filter(|(folder, ..)| !self.is_taken(folder));
                match folder {
                    Some((folder, branch, note)) => Some((Some(folder), branch, note)),
                    None => kept_branch_of(Path::new(&repo.root), resume).await.ok().flatten().map(|(branch, note)| (None, branch, note)),
                }
            }
            _ => None,
        };
        // Claude Desktop's goes on in its worktree, or on its branch in a folder made again; else in the main folder, its
        // transcripts copied where --resume looks for them
        let borrowed = match (&resume, &borrowed_from, &repo) {
            (Some(resume), Some(from), Some(repo)) if kept.is_none() => borrowed_place(Path::new(&repo.root), from, resume, &home).await.ok().flatten(),
            _ => None,
        };
        // it merges back into the branch its Desktop session started from, when that one is still there
        let desktop_base = match (&resume, &borrowed, &repo) {
            (Some(resume), Some(_), Some(repo)) => {
                let source = self.desktop_source_branch(resume).await;
                Some(source).filter(|source| !source.is_empty() && repo.branches.contains(source))
            }
            _ => None,
        };
        if let Some(resume) = &resume
            && borrowed_from.is_some()
            && borrowed.as_ref().is_none_or(|borrowed| borrowed.root.is_none())
            && let Err(error) = import_conversation(&cwd, resume, &home).await
        {
            self.deps.log(&format!("cannot copy the conversation {resume}: {error}"));
        }
        if options.isolate.is_some() || kept.is_some() || borrowed.is_some() {
            session.start_preparing(st().worktree.preparing);
        }
        self.first_message(&session, &options).await?;
        // only once its first message is taken: the page that asked reads its id as « started » and lets go of what was typed
        if let Some(reference) = &options.r#ref {
            session.asked_by(reference);
        }
        let made = session.snapshot();
        let (manager, asked_remote) = (self.rc(), started.remote);
        // Remote Control needs the process, which waits for the worktree; there is none on another agent
        let remote = move |session: Rc<Session>| {
            if session.snapshot().provider.is_some() {
            } else if asked_remote {
                manager.remote_on(&session);
            } else {
                manager.remote_by_default(&session);
            }
        };
        if let (Some((folder, branch, note)), Some(repo)) = (kept, repo.clone()) {
            let manager = self.rc();
            spawn_local(async move {
                let own = folder.is_some() && !is_made(&branch, &note);
                manager.revive_worktree(&id, repo, folder, &branch, note.base, own).await;
                remote(session);
            });
        } else if let (Some(borrowed), Some(repo)) = (borrowed, repo.clone()) {
            let manager = self.rc();
            spawn_local(async move {
                match borrowed.root {
                    Some(root) => manager.borrow_worktree(&id, repo, root, &borrowed.branch, desktop_base).await,
                    None => manager.revive_worktree(&id, repo, None, &borrowed.branch, desktop_base, false).await,
                }
                remote(session);
            });
        } else if let Some(isolate) = options.isolate {
            let (manager, about) = (self.rc(), options.text.unwrap_or_default());
            spawn_local(async move {
                manager.prepare_worktree(&id, &cwd, repo, isolate, &about).await;
                remote(session);
            });
        } else {
            remote(session);
        }
        Ok(made)
    }

    /// The first message of a new session: one that is refused takes the session with it.
    async fn first_message(&self, session: &Session, options: &SessionOptions) -> Result<(), Refused> {
        let text = options.text.clone().unwrap_or_default();
        let images: Vec<ImageUpload> = options.images.clone().unwrap_or_default();
        let files = options.files.clone().unwrap_or_default();
        if text::trim(&text).is_empty() && images.is_empty() && files.is_empty() {
            return Ok(());
        }
        if let Err(error) = session.send(&text, images, files, false) {
            self.forget(&session.id(), None).await.map_err(Refused::Said)?;
            return Err(Refused::Said(error));
        }
        self.tag_from_first_message(session, &text);
        Ok(())
    }

    /// A trigger's run in Remote Control, so that it can be followed and answered from the phone.
    pub(crate) fn remote_on(&self, session: &Rc<Session>) {
        if self.get(&session.id()).is_none() {
            return;
        }
        let (manager, session) = (self.rc(), session.clone());
        spawn_local(async move {
            if let Err(error) = session.set_remote(true).await {
                manager.deps.log(&format!("cannot turn Remote Control on for {}: {error}", session.snapshot().name));
            }
        });
    }

    /// A new session in Remote Control when the settings say so; past the slots it keeps free, it stays off.
    pub(crate) fn remote_by_default(&self, session: &Rc<Session>) {
        if !self.deps.remote_by_default() || self.get(&session.id()).is_none() {
            return;
        }
        let others = self.all().iter().filter(|other| !Rc::ptr_eq(other, session) && other.alive()).count() as u64;
        if others + 1 > self.deps.config().max_live.saturating_sub(REMOTE_FREE_SLOTS) {
            return;
        }
        self.remote_on(session);
    }

    /// A new session that goes on from `id`'s conversation as it is now, in the same folder and with the same settings,
    /// under another name. It waits for a message. `recheck` (a linked device's copy): its folder must still be in the
    /// roots, as for `create`, and a folder no longer trusted runs without its settings.
    pub async fn duplicate(&self, id: &str, name: Option<&str>, recheck: bool) -> Result<SessionInfo, String> {
        let source = self.session(id)?.snapshot();
        let from = if source.provider.is_some() || source.pending_handoff.is_some() { Some(self.whole_thread(&source).await) } else { None };
        self.copy_of(id, name, recheck, from).await
    }

    /// A title no session shows yet: "Fix 2", "Fix 3".
    fn next_title(&self, title: &str) -> String {
        let numbered = title.rsplit_once(' ').filter(|(_, number)| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
        let base = numbered.map_or(title, |(base, _)| base);
        let taken: HashSet<String> = self.all().iter().map(|session| session.title_shown()).collect();
        (2..).map(|number| format!("{base} {number}")).find(|title| !taken.contains(title)).unwrap_or_default()
    }

    /// `duplicate`, or with `from` a fork: the place its conversation goes on from, and the thread up to there.
    pub(crate) async fn copy_of(&self, id: &str, name: Option<&str>, recheck: bool, from: Option<(ConversationPlace, Vec<LoggedEvent>)>) -> Result<SessionInfo, String> {
        if self.stopping() {
            return Err(st().sessions.stopping_no_create.to_owned());
        }
        self.require_can(id, &ProviderCapability::Duplicate)?;
        let source = self.session(id)?.snapshot();
        if from.is_none() && !source.resumable && source.fork_of.is_none() {
            return Err(st().sessions.nothing_to_duplicate.to_owned());
        }
        let cwd = if recheck { self.allowed(&source.cwd).ok_or_else(|| st().sessions.outside_roots.to_owned())? } else { source.cwd.clone() };
        let untrusted = source.untrusted == Some(true) || (recheck && !self.folder_trusted(&cwd));
        let conversation = source.fork_of.clone().or_else(|| source.conversation_id.clone()).unwrap_or_else(|| source.id.clone());
        let taken = self.names();
        let chosen = name.map(text::trim).filter(|name| !name.is_empty()).map(|name| self.free_name(&text::slice(name, 0, Some(MAX_NAME)), ""));
        let named = chosen.is_some();
        let new = random_id();
        let name = chosen.unwrap_or_else(|| pick_session_name(&taken));
        let mut info = new_session_info(&new, &name, &cwd, &source.model, source.permission_mode.as_str(), self.deps.now());
        info.named = named;
        info.fork_of = Some(conversation.clone());
        info.fork_at = source.fork_at.clone();
        info.introduced_as = Some(source.introduced_as.unwrap_or_else(|| source.name.clone()));
        info.context = source.context;
        (info.told_shared_browser, info.told_chrome, info.told_secrets, info.told_workers) =
            (source.told_shared_browser, source.told_chrome, source.told_secrets, source.told_workers);
        info.told_mods = source.told_mods;
        (info.effort, info.ultracode, info.fast_mode) = (source.effort, source.ultracode, source.fast_mode);
        info.untrusted = untrusted.then_some(true);
        (info.project, info.spawned, info.from_run) = (source.project, source.spawned, source.from_run);
        (info.tags, info.role, info.allowed_tools, info.restrict) = (source.tags, source.role, source.allowed_tools, source.restrict);
        let title = source.title.as_ref().filter(|title| !title.is_empty()).unwrap_or(&source.name).clone();
        (info.provider, info.provider_models, info.provider_options, info.agent_options) = (source.provider, source.provider_models, source.provider_options, source.agent_options);
        info.strict_modes = source.strict_modes;
        if let Some((place, _)) = &from {
            info.fork_of.clone_from(&place.fork_of);
            info.fork_at.clone_from(&place.fork_at);
            info.files_moved_on = true;
            info.context = None;
            info.title = Some(self.next_title(&title));
            (info.told_shared_browser, info.told_chrome, info.told_secrets, info.told_workers) = (false, false, false, false);
            info.told_mods = false;
        }
        let log = self.open_log(&new).await;
        // what only means something in the thread of its own session stays there: a cut names events by number
        for LoggedEvent { at, ev, .. } in from.iter().flat_map(|(_, events)| events) {
            if !matches!(ev, OfficeEvent::State { .. } | OfficeEvent::Checkpoint { .. } | OfficeEvent::Cut { .. } | OfficeEvent::Uncut { .. }) {
                log.append(at.0, ev.clone());
            }
        }
        if let Some(agents) = from.as_ref().and_then(|(place, _)| place.agents.clone()) {
            // the numbers of its own thread: an agent whose conversation is copied has seen all of it
            let seen: Record<Num> = agents.conversations.iter().flat_map(Record::iter).map(|(cli, _)| (cli.to_owned(), Num(log.last_seq()))).collect();
            info.provider_fork = info.provider.clone().filter(|cli| seen.get(cli).is_some());
            info.provider_seen = (!seen.is_empty()).then_some(seen);
            (info.provider_conversations, info.pending_handoff) = (agents.conversations, agents.handoff);
        }
        let session = self.insert(info, log);
        if source.from_run {
            self.count_copy(&source.id, &session);
        }
        self.publish_new(&session);
        if from.is_some() {
            session.forked_from(&source.id, &title);
        } else {
            let exchanges: Vec<(bool, String)> =
                last_exchanges(&source.cwd, &conversation, HISTORY, &self.deps.home()).into_iter().map(|exchange| (matches!(exchange.who, Who::User), exchange.text)).collect();
            session.show_history(&(st().sessions.duplicate_of)(&source.name), &exchanges);
        }
        self.remote_by_default(&session);
        Ok(session.snapshot())
    }

    pub fn send(&self, id: &str, message: &str, images: Vec<ImageUpload>, files: Vec<String>, quiet: bool) -> Result<(), String> {
        self.send_by(id, message, quiet, |session| session.send(message, images, files, quiet))
    }

    pub fn send_from(&self, id: &str, sender: SessionSender, message: &str) -> Result<(), String> {
        self.send_by(id, message, false, |session| session.send_from(sender, message))
    }

    /// [`send`](Self::send) for what a page's user typed (`Session::send_typed`).
    pub fn send_typed(&self, id: &str, message: &str, images: Vec<ImageUpload>, files: Vec<String>) -> Result<(), String> {
        self.send_by(id, message, false, |session| session.send_typed(message, images, files))
    }

    pub fn steer(&self, id: &str, message: &str, images: Vec<ImageUpload>, files: Vec<String>) -> Result<(), String> {
        self.send_by(id, message, false, |session| session.steer(message, images, files))
    }

    pub fn cut_in(&self, id: &str, message: &str, images: Vec<ImageUpload>, files: Vec<String>) -> Result<(), String> {
        self.send_by(id, message, false, |session| session.cut_in(message, images, files))
    }

    fn send_by(&self, id: &str, message: &str, quiet: bool, send: impl FnOnce(&Session) -> Result<(), String>) -> Result<(), String> {
        let session = self.session(id)?;
        // writing to the session again moves on from a failed merge: its card would stay over the new work
        let failed = session.snapshot().worktree.is_some_and(|worktree| matches!(worktree.merge, Some(MergeState::Failed { .. })));
        if failed {
            if let Some(worktree) = session.set().info.worktree.as_mut() {
                worktree.merge = None;
            }
            session.publish();
        }
        // what it is about to change must be checked again: the session keeps its place
        self.stop_check(&session);
        send(&session)?;
        if !quiet {
            self.tag_from_first_message(&session, message);
        }
        Ok(())
    }

    /// What only Claude Code does is refused for a session on an agent: a toast says so.
    pub(crate) fn require_can(&self, id: &str, capability: &ProviderCapability) -> Result<(), String> {
        let provider = self.session(id)?.snapshot().provider;
        if provider_can(provider.as_deref(), capability) {
            return Ok(());
        }
        Err((st().sessions.claude_only)(&agent_label(&provider.unwrap_or_default())))
    }
}

fn one<V>(key: &str, value: V) -> shared::types::Record<V> {
    let mut record = shared::types::Record::default();
    record.insert(key.to_owned(), value);
    record
}
