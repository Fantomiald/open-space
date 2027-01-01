//! The chat bots: what they ask of the server, and who reaches them.
//!
//! The bots themselves are in `messengers/bots`, their agent among them; here they are given the sessions, the triggers
//! and the pipelines, and the tools, the keys and the pipelines are given the bots.

use std::cell::OnceCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::Value;
use shared::accounts::messengers::messenger_name;
use shared::types::{
    ClientMessage, FollowMode, LimitChoice, LimitQuestion, LoggedEvent, PermissionDecision, PermissionMode, RunTune, SecretEntry, SessionInfo, SessionOptions, Trigger, TriggerRun,
    TriggerRunSource,
};
use tokio::task::spawn_local;

use super::sessions::usual_agent;
use super::{Area, Asker};
use crate::app::App;
use crate::app::hub::Hub;
use crate::base::environment::build_claude_environment;
use crate::claude::stream::diffs::WholeRequest;
use crate::files::guard::attachments::attachments_folder;
use crate::files::guard::hidden::hidden_paths;
use crate::files::guard::paths::{list_project_directories, resolve_inside};
use crate::files::guard::uploads::{save_upload, uploads_folder};
use crate::i18n::st;
use crate::keys::secrets::KeyConsent;
use crate::mcp::server::{ApiFuture, Bot};
use crate::messengers::bots::{self, Apps, BotsHost, talk::agent::MessengerAgent};
use crate::messengers::outside::Network;
use crate::messengers::telegram::voice::{Transcriber, VoiceError, create_transcriber, find_binary};
use crate::messengers::telegram::{Https, Telegram, Wire};
use crate::sessions::manager::{Refused, Started};
use crate::web::security::messenger_mcp_key;

pub struct Messengers {
    hub: Rc<Hub>,
    /// made at their first use, which may be before `start`: the user is told of what happens while the rest starts
    bots: OnceCell<Rc<bots::Messengers>>,
    /// answers the bots' plain words; none without Claude Code
    agent: OnceCell<Rc<MessengerAgent>>,
    transcriber: Transcriber,
}

impl Messengers {
    pub fn new(hub: &Rc<Hub>) -> Self {
        let search = hub.env.get("PATH").or_else(|| hub.env.get("Path")).cloned().unwrap_or_default();
        let transcriber = create_transcriber(move |name| find_binary(name, &search));
        Self { hub: hub.clone(), bots: OnceCell::new(), agent: OnceCell::new(), transcriber }
    }

    /// Tells the chat bots what the user is told.
    pub fn tell(&self, text: &str, session_id: &str) {
        let (bots, text) = (self.bots().clone(), text.to_owned());
        let session_id = Some(session_id.to_owned()).filter(|id| !id.is_empty());
        spawn_local(async move { bots.broadcast(&text, session_id.as_deref()).await });
    }

    /// What writes down a recording of the page.
    pub fn web(&self) -> Option<Transcriber> {
        Some(self.transcriber.clone())
    }

    /// What reaches Telegram, when a test stands in for it: given before anything else.
    #[cfg(test)]
    pub(crate) fn over(&self, wire: Rc<dyn Wire>) {
        assert!(self.bots.set(self.made(wire)).is_ok(), "the bots are made already");
    }

    fn bots(&self) -> &Rc<bots::Messengers> {
        self.bots.get_or_init(|| self.made(Rc::new(Https::new(&self.hub.env))))
    }

    fn made(&self, wire: Rc<dyn Wire>) -> Rc<bots::Messengers> {
        let file = self.hub.config().data_dir.join("messengers.json");
        let apps = Apps::new(Telegram::new(wire), Rc::new(Network::new(&self.hub.env)));
        bots::Messengers::new(Rc::new(Host { hub: self.hub.clone() }), file, apps)
    }

    /// The `claude -p` the bots' plain words go to: reached at each bot's own door, kept from the server's own files.
    fn make_agent(&self, app: &App) {
        let Some(claude) = self.hub.claude() else { return };
        let config = self.hub.config();
        let mut hidden = hidden_paths(&config.data_dir);
        hidden.extend(app.mcp.hidden_files());
        let environment = build_claude_environment(&self.hub.env, &config.passthrough);
        let (port, policy) = (config.port, self.hub.policy.clone());
        let url = move |bot_id: &str| format!("http://127.0.0.1:{port}/mcp/messenger/{bot_id}/{}", messenger_mcp_key(&policy.borrow().secret, bot_id).expose());
        let folder = config.data_dir.join("messenger-agent");
        let _ = self.agent.set(MessengerAgent::new(claude.binary.path.clone(), environment, folder, url, hidden, st().messengers.agent_failed.to_owned()));
    }
}

impl Area for Messengers {
    async fn start(&self) -> io::Result<()> {
        let Some(app) = self.hub.app() else { return Ok(()) };
        self.make_agent(&app);
        let bots = self.bots().clone();
        app.mcp.bots_by(Rc::new(Reached(bots.clone())));
        app.automation.bots(bots.list());
        let asked = bots.clone();
        app.automation.ask_go_by(Rc::new(move |run_id: &str, member_id: &str, said: &str| {
            let (bots, run_id, member_id, said) = (asked.clone(), run_id.to_owned(), member_id.to_owned(), said.to_owned());
            spawn_local(async move { bots.ask_go(&run_id, &member_id, &said).await });
        }));
        bots.start();
        Ok(())
    }

    async fn handle(&self, message: ClientMessage, _from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        match message {
            M::SaveMessenger { id, messenger } => {
                self.bots().save(id.as_deref(), messenger);
            }
            M::DeleteMessenger { id } => self.bots().remove(&id),
            M::TestMessenger { id } => self.bots().test(&id).await,
            M::RelinkMessenger { id } => self.bots().relink(&id),
            other => return Ok(Some(other)),
        }
        Ok(None)
    }

    fn secrets(&self) -> Vec<String> {
        // never made from here: the log asks for the keys, and making the bots may log
        let tokens = self.bots.get().map(|bots| bots.tokens()).unwrap_or_default();
        tokens.iter().map(|token| token.expose().to_owned()).collect()
    }

    async fn shutdown(&self) {
        if let Some(bots) = self.bots.get() {
            bots.stop();
        }
        if let Some(agent) = self.agent.get() {
            agent.stop();
        }
    }
}

/// The bots as the MCP tools, the session keys and the pull requests reach them.
struct Reached(Rc<bots::Messengers>);

impl super::mcp::Bots for Reached {
    fn list(&self) -> Vec<Bot> {
        self.0.list().into_iter().map(|bot| Bot { id: bot.id, name: bot.name, username: bot.username }).collect()
    }

    fn relay(&self, bot_id: &str, words: &str) -> String {
        self.0.relay(bot_id, words)
    }

    fn await_reply(&self, bot_id: &str, session_id: &str) {
        self.0.await_reply(bot_id, session_id);
    }

    fn followed(&self, session_id: &str) -> bool {
        self.0.followed_session(session_id)
    }

    fn tell_followers(&self, session_id: &str, text: &str) {
        let (bots, session_id, text) = (self.0.clone(), session_id.to_owned(), text.to_owned());
        spawn_local(async move { bots.tell_followers(&session_id, &text).await });
    }

    fn send_file<'a>(&'a self, bot_id: &'a str, file: &'a Path, caption: &'a str) -> ApiFuture<'a, ()> {
        self.0.send_file(bot_id, file, caption).boxed_local()
    }

    fn set_model(&self, bot_id: &str, model: &str) {
        self.0.set_model(bot_id, model);
    }

    fn notify<'a>(&'a self, bot_id: &'a str, session_id: Option<&'a str>, text: &'a str) -> ApiFuture<'a, ()> {
        self.0.notify(bot_id, session_id, text).boxed_local()
    }

    fn follow(&self, bot_id: &str, session_id: &str, mode: FollowMode) {
        self.0.set_follow(bot_id, session_id, mode);
    }
}

/// What the bots ask of the server.
struct Host {
    hub: Rc<Hub>,
}

impl Host {
    fn app(&self) -> Option<Rc<App>> {
        self.hub.app()
    }

    /// The app for what the user asked in a chat: refused in words once the server is gone.
    fn running(&self) -> Result<Rc<App>, String> {
        self.app().ok_or_else(|| st().server.stopping_retry.to_owned())
    }
}

impl BotsHost for Host {
    fn sessions(&self) -> Vec<SessionInfo> {
        self.app().map(|app| app.sessions.manager.list()).unwrap_or_default()
    }

    fn events(&self, session_id: &str, after: f64) -> Vec<LoggedEvent> {
        self.app().map(|app| app.sessions.manager.log_since(session_id, after).events).unwrap_or_default()
    }

    fn last_words(&self, session_id: &str) -> String {
        self.app().map(|app| app.sessions.manager.last_said(session_id)).unwrap_or_default()
    }

    fn quiet(&self, session_id: &str) -> bool {
        self.app().is_some_and(|app| app.sessions.manager.finishes_quietly(session_id))
    }

    fn triggers(&self) -> Vec<Trigger> {
        self.app().map(|app| app.automation.triggers().list()).unwrap_or_default()
    }

    fn run(&self, run_id: &str) -> Option<TriggerRun> {
        self.app()?.automation.triggers().recent_runs().into_iter().find(|run| run.id == run_id)
    }

    fn user(&self) -> String {
        self.hub.crew.borrow().self_name().unwrap_or_default()
    }

    fn whole_request(&self, session_id: &str, request_id: &str) -> Option<WholeRequest> {
        self.app()?.sessions.manager.whole_request(session_id, request_id)
    }

    fn answer(&self, session_id: &str, request_id: &str, decision: PermissionDecision) -> Result<(), String> {
        self.running()?.sessions.manager.answer(session_id, request_id, &decision)
    }

    fn reply(&self, session_id: &str, request_id: &str, answers: &Value) -> Result<(), String> {
        let answers = answers.as_object().cloned().unwrap_or_default();
        self.running()?.sessions.manager.reply(session_id, request_id, &answers)
    }

    fn send(&self, session_id: &str, text: &str, files: Vec<String>) -> Result<(), String> {
        let app = self.running()?;
        app.sessions.manager.let_queue_go(session_id);
        app.sessions.manager.send(session_id, text, Vec::new(), files, false)
    }

    fn interrupt(&self, session_id: &str) {
        if let Some(app) = self.app() {
            // one with nothing to cut is as asked
            let _ = app.sessions.manager.interrupt(session_id);
        }
    }

    fn remote(&self, session_id: &str, enabled: bool) {
        let Some(app) = self.app() else { return };
        let (manager, id) = (app.sessions.manager.clone(), session_id.to_owned());
        // a refusal shows on the session: nothing waits for it
        spawn_local(async move { manager.remote_control(&id, enabled).await });
    }

    fn fire(&self, trigger_id: &str, payload: Option<String>) -> LocalBoxFuture<'static, TriggerRun> {
        let app = self.app().expect("a chat is answered while the server runs");
        let tune = RunTune { model: None, effort: None, provider: None };
        app.automation.triggers().fire(trigger_id, TriggerRunSource::Manual, payload, tune, Vec::new())
    }

    fn start_session(&self, cwd: String, prompt: String) -> LocalBoxFuture<'static, Result<SessionInfo, String>> {
        let app = match self.running() {
            Ok(app) => app,
            Err(why) => return ready(Err(why)).boxed_local(),
        };
        let mut options: SessionOptions = serde_json::from_value(serde_json::json!({ "cwd": cwd })).expect("a session's options");
        {
            let settings = self.hub.settings.borrow();
            let preferences = &settings.preferences;
            options.permission_mode = Some(preferences.permission_mode.clone()).filter(|mode| !matches!(mode, PermissionMode::Other(_)));
            options.model = Some(preferences.model.clone()).filter(|model| !model.is_empty());
        }
        options.provider = Some(usual_agent(&self.hub, &app));
        options.text = Some(prompt);
        let started = Started { remote: true, spawned: true, ..Started::default() };
        async move {
            match app.sessions.start_session(options, started).await {
                Ok((session, _)) => Ok(session),
                Err(Refused::TrustNeeded { cwd, .. }) => Err((st().triggers.trust_needed)(&cwd)),
                Err(Refused::Said(why)) => Err(why),
            }
        }
        .boxed_local()
    }

    fn folders(&self) -> Vec<String> {
        let folders = list_project_directories(&self.hub.config().roots, 1000);
        folders.iter().map(|folder| folder.to_string_lossy().into_owned()).collect()
    }

    fn save_upload(&self, name: &str, bytes: &[u8]) -> Result<String, String> {
        save_upload(&uploads_folder(&self.hub.config().data_dir), name, bytes).map_err(|error| error.to_string())
    }

    fn attachment(&self, stored: &str) -> Option<PathBuf> {
        let name = Path::new(stored).file_name()?.to_string_lossy();
        resolve_inside(&attachments_folder(&self.hub.config().data_dir), &name)
    }

    fn agent(&self, bot_id: String, model: String, text: String, conversation: Option<String>) -> LocalBoxFuture<'static, (String, Option<String>)> {
        let app = self.app();
        let agent = app.as_ref().and_then(|app| app.messengers.agent.get().cloned());
        let bot = app.and_then(|app| app.messengers.bots().list().into_iter().find(|bot| bot.id == bot_id));
        let name = bot.map_or("Telegram", |bot| messenger_name(&bot.kind));
        async move {
            match agent {
                Some(agent) => agent.ask((&bot_id, name), &model, &text, conversation).await,
                None => (st().messengers.agent_needs_claude.to_owned(), conversation),
            }
        }
        .boxed_local()
    }

    // the same path as the box in Snowkite (the page's `secrets` message)
    fn give_secrets(&self, session_id: &str, request_id: &str, entries: &[SecretEntry]) -> Result<Vec<String>, String> {
        self.running()?.sessions.manager.give_secrets(session_id, Some(request_id), entries, &KeyConsent::default())
    }

    fn team_go(&self, run_id: String, member_id: String, go: bool, words: String) -> LocalBoxFuture<'static, Result<bool, String>> {
        let teams = self.running().map(|app| app.automation.teams());
        async move {
            let teams = teams?;
            Ok(if go { teams.approve(&run_id, &member_id, &words).await } else { teams.decline(&run_id, &member_id, &words) })
        }
        .boxed_local()
    }

    fn limit_questions(&self) -> Vec<LimitQuestion> {
        self.app().map(|app| app.sessions.manager.open_limit_questions()).unwrap_or_default()
    }

    fn limit_words(&self, question: &LimitQuestion) -> Option<(String, String)> {
        let words = self.app()?.sessions.manager.limit_words(question);
        Some((words.title, words.body))
    }

    fn limit_options(&self, question: &LimitQuestion) -> Vec<(String, LimitChoice)> {
        self.app().map(|app| app.sessions.manager.limit_options(question, false)).unwrap_or_default()
    }

    fn limit_answer(&self, question_id: &str, choice: &str) -> bool {
        self.app().is_some_and(|app| app.sessions.manager.limit_answer(question_id, choice, None))
    }

    fn on_change(&self) {
        // the pages are told the bots with the triggers, their tokens never
        if let Some(app) = self.app() {
            app.automation.bots(app.messengers.bots().list());
        }
    }

    fn log(&self, message: &str, error: Option<&str>) {
        self.hub.log(message, error);
    }

    fn transcribe(&self, bytes: Vec<u8>, locale: String) -> LocalBoxFuture<'static, Result<String, VoiceError>> {
        match self.app() {
            Some(app) => (app.messengers.transcriber)(bytes, locale),
            None => ready(Err(VoiceError::Unavailable(Vec::new()))).boxed_local(),
        }
    }
}

#[cfg(test)]
mod tests;
