//! What a click asks of the server, and why it may not leave (the `send` of `src/net/connection.ts`).

use std::collections::BTreeMap;

use serde_json::Value;

use super::{Change, Click, MachineStart, SearchResults};
use crate::protocol::{ClientMessage, InspectView, LogLevel, MachineState, PermissionDecision, SessionOptions, Trust};
use crate::rules::js;
use crate::rules::machines::{QUIET, machine_of, named_machine};
use crate::rules::providers::{Capability, provider_can};
use crate::state::store::{Connection, scope};
use crate::state::thread::composer::MAX_TEXT;
use crate::words::t;

/// After an answer, every answer button ignores clicks this long: a double click must not answer the next request, in
/// this session or another.
const ANSWER_GUARD_MS: f64 = 400.0;

/// The text the user typed or pasted in a message, which the server bounds.
fn typed_text(message: &Value) -> &str {
    let text = match message["t"].as_str() {
        Some("send") => &message["text"],
        Some("create") => &message["options"]["text"],
        Some("aside") => &message["question"],
        _ => return "",
    };
    text.as_str().unwrap_or_default()
}

impl Click<'_> {
    fn refuse(&mut self, why: &str) -> bool {
        self.toast(LogLevel::Error, why);
        false
    }

    /// Sends what a click asks. False, and the reason said, when it cannot leave: what was typed stays in its field.
    pub fn send(&mut self, message: &ClientMessage) -> bool {
        let Ok(value) = serde_json::to_value(message) else { return false };
        let kind = value["t"].as_str().unwrap_or_default();
        let words = &t().common.notices;
        // longer, the server would drop it without a word
        if js::len(typed_text(&value)) > MAX_TEXT {
            return self.refuse(&(words.too_long)(MAX_TEXT as f64));
        }
        // the server refuses it anyway: said here without the round trip
        if !scope::can(self.store.scope(), kind, None) {
            return self.refuse(words.not_from_phone);
        }
        if self.store.connection() != Connection::Live {
            return self.refuse(words.not_connected);
        }
        let away = named_machine(&value).and_then(|id| self.store.machine(&id)).filter(|machine| machine.listed.state != MachineState::Online);
        if let Some(name) = away.map(|machine| machine.listed.name.clone()) {
            if !QUIET.contains(&kind) {
                self.toast(LogLevel::Error, &(words.machine_offline)(&name));
            }
            return false;
        }
        self.effects.send.push(value);
        true
    }

    /// Asks the server for the events of every session that hold `query`.
    pub fn search_threads(&mut self, query: &str) {
        self.desk.search_id += 1;
        let id = self.desk.search_id;
        // not sent: no result, rather than searching for ever
        if !self.send(&ClientMessage::Search { id, query: query.to_owned() }) {
            self.desk.ui.search_results = Some(SearchResults { id, query: query.to_owned(), hits: vec![] });
            self.changed(Change::Search);
        }
    }

    /// Asks Claude Code one of its views of a session; false, and nothing sent, for a session on an agent without it.
    pub fn inspect(&mut self, session: &str, view: InspectView) -> bool {
        let provider = self.session(session).and_then(|session| session.provider.as_deref());
        provider_can(provider, Capability::Views) && self.send(&ClientMessage::Inspect { session_id: session.to_owned(), view })
    }

    /// A new session, on this computer or a machine. False when it could not leave: the launcher keeps what was typed.
    pub fn create(&mut self, mut options: SessionOptions, machine: Option<String>) -> bool {
        if let Some(machine) = machine {
            // the machine tells it back: what tells its session and its refusal from anyone else's
            let reference = js::random_id(16);
            options.extras.r#ref = Some(reference.clone());
            if !self.send(&ClientMessage::Create { options: Box::new(options.clone()), machine: Some(machine.clone()) }) {
                return false;
            }
            self.open_mod_page(None);
            self.desk.ui.machine_start = Some(MachineStart { machine, reference, options });
            self.changed(Change::Dialogs);
            return true;
        }
        if !self.send(&ClientMessage::Create { options: Box::new(options.clone()), machine: None }) {
            return false;
        }
        if options.extras.background.is_none() {
            self.open_mod_page(None);
            self.desk.awaited_on = None;
            self.desk.ui.awaiting_new = true;
        }
        self.desk.last_create = Some(options);
        true
    }

    /// A new session going on from this one's conversation; it opens like a new one.
    pub fn duplicate(&mut self, session: &str) {
        if !self.send(&ClientMessage::Duplicate { session_id: session.to_owned() }) {
            return;
        }
        self.desk.awaited_on = machine_of(session).map(str::to_owned);
        self.desk.ui.awaiting_new = true;
        let sections = self.store.preferences().and_then(|preferences| preferences.list_sections.as_ref());
        self.desk.ui.new_session_section = sections.and_then(|sections| sections.placed.get(session).cloned());
    }

    /// The answer to the folder that asked for trust (none: give up).
    pub fn answer_trust(&mut self, choice: Option<Trust>) {
        let Some(request) = self.desk.ui.trust.take() else { return };
        self.changed(Change::Dialogs);
        // a machine's question ends its own wait, and leaves this computer's alone
        if request.machine.is_some() {
            self.desk.ui.machine_start = None;
        } else if choice.is_none() {
            self.desk.ui.awaiting_new = false;
        }
        let Some(choice) = choice else { return };
        let mut options = request.options;
        let agent = options.extras.provider.as_ref().is_some_and(|provider| provider != "claude");
        // without the folder's settings, an agent cannot run: Claude does
        if agent && choice == Trust::Restricted {
            (options.extras.provider, options.extras.provider_model) = (Some("claude".into()), None);
        }
        options.extras.trust = Some(choice);
        self.create(options, request.machine);
    }

    fn may_answer(&mut self, now: f64) -> bool {
        if self.desk.answered_at.is_some_and(|at| now - at < ANSWER_GUARD_MS) {
            return false;
        }
        self.desk.answered_at = Some(now);
        true
    }

    pub fn answer_permission(&mut self, session: &str, request: &str, decision: PermissionDecision, now: f64) -> bool {
        self.may_answer(now) && self.send(&ClientMessage::Answer { session_id: session.to_owned(), request_id: request.to_owned(), decision })
    }

    pub fn answer_questions(&mut self, session: &str, request: &str, answers: BTreeMap<String, String>, now: f64) -> bool {
        self.may_answer(now) && self.send(&ClientMessage::Reply { session_id: session.to_owned(), request_id: request.to_owned(), answers })
    }

    /// Launches a pipeline: its page closes, and its lead's window opens once the run is there.
    pub fn launch_team(&mut self, team: &str, task: &str, account: Option<&str>) -> bool {
        self.desk.ui.team_error = None;
        let sent = self.send(&ClientMessage::LaunchTeam { id: team.to_owned(), task: task.to_owned(), account: account.map(str::to_owned) });
        if sent {
            self.desk.ui.launching = Some(team.to_owned());
            self.open_teams(false, None);
        }
        sent
    }

    /// Empties Settings > Logs, only once the server has the order: else both lists stay as they are.
    pub fn clear_logs(&mut self) {
        if self.send(&ClientMessage::ClearLogs) {
            self.desk.ui.shown_toasts.clear();
            self.desk.ui.server_logs = Some(vec![]);
            self.changed(Change::Logs);
        }
    }
}
