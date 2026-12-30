//! What waits for the user: permissions, questions, an MCP server's elicitations, key boxes, and their answers.

use std::future::Future;
use std::rc::Weak;

use crate::sessions::activity::{cut, permission_detail};
use serde_json::json;
use shared::types::{AttentionKind, KeysCard, OfficeEvent, PermissionDecision, PermissionPrompt, Question, QuestionOption};
use tokio::sync::oneshot;

use crate::agents::specs::labels::agent_label;
use crate::agents::specs::limit_question::random_id;
use crate::base::json::{Json, Value, as_array, as_json};
use crate::base::text;
use crate::claude::process::{ElicitationAnswer, PermissionAnswer};
use crate::claude::stream::diffs::{WholeRequest, whole_change};
use crate::claude::stream::requests::{ElicitationRequest, ToolRequest, describe_request, elicitation_content};
use crate::i18n::st;
use crate::sessions::session::{PendingRequest, Session};
use crate::sessions::store::state::MachineInput;

const REASON_LENGTH: usize = 600;
/// The tools whose request is a change of files: its whole text is the change.
const FILE_TOOLS: [&str; 4] = ["Write", "Edit", "MultiEdit", "NotebookEdit"];

const MAX_ALWAYS_ALLOWED: usize = 200;

fn rule_text(rule: &Value) -> Option<String> {
    let tool = rule["toolName"].as_str().filter(|tool| !tool.is_empty())?;
    let content = rule["ruleContent"].as_str().filter(|content| !content.is_empty());
    Some(content.map_or_else(|| tool.to_owned(), |content| format!("{tool}({})", content.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)"))))
}

struct Withdrawn {
    session: Weak<Session>,
    request_id: String,
}

impl Drop for Withdrawn {
    fn drop(&mut self) {
        if let Some(session) = self.session.upgrade() {
            session.settle(&self.request_id, false, true);
        }
    }
}

impl Session {
    /// Keeps a request, shows it, and tells the user they are waited for.
    fn ask(&self, pending: PendingRequest, call_id: Option<String>) {
        let prompt = pending.prompt.clone();
        let kind = if prompt.questions.is_some() || prompt.secrets.is_some() { AttentionKind::Question } else { AttentionKind::Permission };
        {
            let mut inner = self.set();
            inner.requests.retain(|(id, _)| *id != prompt.request_id);
            inner.requests.push((prompt.request_id.clone(), pending));
        }
        self.expire_unanswered(&prompt.request_id);
        self.record(OfficeEvent::Ask { prompt, call_id });
        self.apply(MachineInput::PermissionRequested, None);
        self.deps.on_attention(kind, &self.snapshot());
    }

    pub(crate) fn on_request(&self, request: ToolRequest) {
        let folder = self.get().folder.clone();
        let said = self.get().last_say.get(&request.who).filter(|(_, acts)| *acts <= 1).map(|(said, _)| cut(text::trim(said), REASON_LENGTH));
        let OfficeEvent::Ask { mut prompt, call_id } = describe_request(&request, &folder) else { return };
        // what the agent said just before is the reason, when the call gives none
        if prompt.reason.is_none() {
            prompt.reason = said.filter(|said| !said.is_empty());
        }
        self.ask(PendingRequest { input: request.input, suggestions: request.suggestions, prompt, given: None, fields: None }, call_id);
    }

    /// An MCP server asks the user something: a yes or no when it wants no value (a confirmation, a page to open), else a
    /// question per value, which the user may also refuse.
    pub(crate) fn on_elicitation(&self, request: ElicitationRequest) {
        let url = request.url.clone().unwrap_or_default();
        let detail = [request.title, request.message, url].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n");
        let questions: Vec<Question> = request
            .fields
            .iter()
            .map(|field| Question {
                question: field.label.clone(),
                header: field.label.clone(),
                hint: Some(field.description.clone()).filter(|hint| !hint.is_empty()),
                options: field.options.iter().map(|label| QuestionOption { label: label.clone(), description: String::new() }).collect(),
                multi_select: false,
            })
            .collect();
        let asks = !questions.is_empty();
        let prompt = PermissionPrompt {
            request_id: request.request_id,
            who: "chef".to_owned(),
            tool: request.server,
            detail,
            can_always: false,
            always: None,
            questions: asks.then_some(questions),
            secrets: None,
            keys: None,
            declinable: asks.then_some(true),
            diff: None,
            reason: None,
            cause: None,
        };
        self.ask(PendingRequest { input: Json::new(), suggestions: Vec::new(), prompt, given: None, fields: Some(request.fields) }, None);
    }

    fn expire_unanswered(&self, request_id: &str) {
        let ms = if self.get().info.trigger.is_some() { self.deps.run_permission_ms() } else { 0 };
        if ms == 0 {
            return;
        }
        let id = request_id.to_owned();
        let timer = self.timer(ms, move |session| session.refuse_unanswered(&id, ms));
        self.set().request_timers.insert(request_id.to_owned(), timer);
    }

    fn refuse_unanswered(&self, request_id: &str, ms: u64) {
        self.set().request_timers.remove(request_id);
        let Some(process) = self.live() else { return };
        let (elicitation, given) = {
            let mut inner = self.set();
            let Some((_, request)) = inner.requests.iter_mut().find(|(id, _)| id == request_id) else { return };
            (request.fields.is_some(), request.given.take())
        };
        self.note((st().sessions.refused_unanswered)((ms as f64 / 60_000.0).round()));
        if elicitation {
            process.answer_elicitation(request_id, ElicitationAnswer::Decline);
        } else if let Some(given) = given {
            // the command that asked may be gone
            let _ = given.send(None);
        } else {
            process.answer_permission(request_id, PermissionAnswer::Deny { reason: None });
        }
        self.settle(request_id, false, false);
    }

    pub(crate) fn settle(&self, request_id: &str, allow: bool, cancelled: bool) {
        self.settle_because(request_id, allow, cancelled, None);
    }

    /// Removes one request (answered or withdrawn) and records how it ended.
    fn settle_because(&self, request_id: &str, allow: bool, cancelled: bool, reason: Option<String>) {
        let (gone, remaining): (Vec<_>, usize) = {
            let mut inner = self.set();
            inner.request_timers.remove(request_id);
            let gone = inner.requests.extract_if(.., |(id, _)| id == request_id).collect();
            (gone, inner.requests.len())
        };
        if gone.is_empty() {
            return;
        }
        for (_, request) in gone {
            if let Some(given) = request.given {
                let _ = given.send(None);
            }
        }
        self.record(OfficeEvent::AskDone { request_id: request_id.to_owned(), allow, cancelled: cancelled.then_some(true), reason });
        self.apply(MachineInput::PermissionResolved { remaining }, None);
    }

    /// Requests nobody can answer any more (the turn ended, or the process is gone). The caller applies the next state.
    pub(crate) fn cancel_requests(&self) {
        let requests = {
            let mut inner = self.set();
            inner.request_timers.clear();
            std::mem::take(&mut inner.requests)
        };
        for (request_id, request) in requests {
            self.record(OfficeEvent::AskDone { request_id, allow: false, cancelled: Some(true), reason: None });
            if let Some(given) = request.given {
                let _ = given.send(None);
            }
        }
    }

    /// `os-secret ask`, run by the agent's Bash during its turn: a box asks the user for the keys `names` (`why`: what they
    /// are for) and for those of the vault in `keys`, as a permission would. Gives the names given, or None when the user
    /// refuses or the turn ends.
    pub fn ask_secrets(&self, names: Vec<String>, why: &str, keys: Option<KeysCard>) -> Result<impl Future<Output = Option<Vec<String>>> + use<>, String> {
        let working = matches!(self.get().context, shared::types::SessionState::Work | shared::types::SessionState::Perm);
        if !self.alive() || !working {
            return Err(st().sessions.secrets_outside_turn.to_owned());
        }
        let prompt = PermissionPrompt {
            request_id: format!("secrets-{}", random_id()),
            who: "chef".to_owned(),
            tool: "os-secret".to_owned(),
            detail: why.to_owned(),
            can_always: false,
            always: None,
            questions: None,
            secrets: Some(names),
            keys,
            declinable: None,
            diff: None,
            reason: None,
            cause: None,
        };
        let (given, answer) = oneshot::channel();
        self.ask(PendingRequest { input: Json::new(), suggestions: Vec::new(), prompt, given: Some(given), fields: None }, None);
        Ok(async move { answer.await.unwrap_or(None) })
    }

    pub fn ask_command(&self, command: &str, cwd: &str, names: &[String]) -> Result<impl Future<Output = bool> + use<>, String> {
        let working = matches!(self.get().context, shared::types::SessionState::Work | shared::types::SessionState::Perm);
        if !self.alive() || !working {
            return Err(st().sessions.command_outside_turn.to_owned());
        }
        let agent = agent_label(self.get().info.provider.as_deref().unwrap_or("claude"));
        let input = json!({ "command": command });
        let request_id = format!("command-{}", random_id());
        let prompt = PermissionPrompt {
            request_id: request_id.clone(),
            who: "chef".to_owned(),
            tool: "Bash".to_owned(),
            detail: permission_detail("Bash", &input, "", true),
            can_always: false,
            always: None,
            questions: None,
            secrets: None,
            keys: None,
            declinable: None,
            diff: None,
            reason: Some((st().sessions.leaves_the_sandbox)(&agent, cwd, &names.join(", "))),
            cause: None,
        };
        let (given, answer) = oneshot::channel();
        self.ask(PendingRequest { input: as_json(&input).clone(), suggestions: Vec::new(), prompt, given: Some(given), fields: None }, None);
        let withdrawn = Withdrawn { session: self.this.clone(), request_id };
        Ok(async move {
            let _withdrawn = withdrawn;
            answer.await.is_ok_and(|allowed| allowed.is_some())
        })
    }

    /// The user gave keys in the box of an `os-secret ask` (already kept by the caller): the agent's command goes on.
    pub fn secrets_given(&self, request_id: &str) -> Result<(), String> {
        let given = {
            let mut inner = self.set();
            inner.requests.iter_mut().find(|(id, _)| id == request_id).and_then(|(_, request)| request.given.take())
        };
        let Some(given) = given else { return Err(st().sessions.request_gone.to_owned()) };
        let _ = given.send(Some(self.deps.secret_names().unwrap_or_default()));
        self.settle(request_id, true, false);
        Ok(())
    }

    /// The names of the keys changed (given, forgotten, expired): the page shows them.
    pub fn secrets_changed(&self) {
        self.tell(shared::types::OwnMessage::Session { session: Box::new(self.snapshot()) });
    }

    /// All that a permission still waiting asks for, where the prompt cuts it or names only a file. None for a question,
    /// keys or an elicitation: their prompt is never cut.
    pub fn whole_request(&self, request_id: &str) -> Option<WholeRequest> {
        let inner = self.get();
        let (_, request) = inner.requests.iter().find(|(id, _)| id == request_id)?;
        if request.prompt.questions.is_some() || request.prompt.secrets.is_some() || request.fields.is_some() {
            return None;
        }
        let input = Value::Object(request.input.clone());
        let tool = request.prompt.tool.as_str();
        Some(if FILE_TOOLS.contains(&tool) {
            whole_change(tool, &input, &inner.folder)
        } else {
            WholeRequest { text: permission_detail(tool, &input, &inner.folder, true), whole: true }
        })
    }

    pub fn answer(&self, request_id: &str, decision: &PermissionDecision) -> Result<(), String> {
        self.answer_because(request_id, decision, None)
    }

    pub fn answer_because(&self, request_id: &str, decision: &PermissionDecision, reason: Option<String>) -> Result<(), String> {
        let gone = || st().sessions.request_gone.to_owned();
        let process = self.live().ok_or_else(gone)?;
        // anything but a yes is a no
        let allow = matches!(decision, PermissionDecision::Allow | PermissionDecision::Always);
        let reason = reason.filter(|_| !allow);
        let mut told = false;
        let (questions, elicitation, keys, command) = {
            let inner = self.get();
            let (_, request) = inner.requests.iter().find(|(id, _)| id == request_id).ok_or_else(gone)?;
            (request.prompt.questions.is_some(), request.fields.is_some(), request.prompt.secrets.is_some(), request.given.is_some())
        };
        if questions && (allow || !elicitation) {
            return Err(st().sessions.question_not_yes_no.to_owned());
        }
        if elicitation {
            let answer = if allow { ElicitationAnswer::Accept { content: Json::new() } } else { ElicitationAnswer::Decline };
            process.answer_elicitation(request_id, answer);
        } else if keys {
            // a box for keys is only refused this way: they are given with secrets_given
            self.settle(request_id, false, false);
            return Ok(());
        } else if command {
            let given = self.set().requests.iter_mut().find(|(id, _)| id == request_id).and_then(|(_, request)| request.given.take());
            if let Some(given) = given {
                let _ = given.send(allow.then(Vec::new));
            }
        } else if !allow {
            told = self.get().info.provider.is_none();
            process.answer_permission(request_id, PermissionAnswer::Deny { reason: reason.clone() });
        } else {
            let (input, updates) = {
                let inner = self.get();
                let (_, request) = inner.requests.iter().find(|(id, _)| id == request_id).ok_or_else(gone)?;
                // "always" sends back the rules Claude Code suggested, scoped to this session only (nothing is written to
                // settings files)
                let updates = if *decision == PermissionDecision::Always {
                    request
                        .suggestions
                        .iter()
                        .map(|suggestion| {
                            let mut rule = suggestion.clone();
                            if let Value::Object(rule) = &mut rule {
                                rule.insert("destination".to_owned(), json!("session"));
                            }
                            rule
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                (request.input.clone(), updates)
            };
            self.keep_allowed(&updates);
            process.answer_permission(request_id, PermissionAnswer::Allow { input, updates });
        }
        self.settle_because(request_id, allow, false, reason.clone());
        match reason.filter(|_| !told) {
            Some(reason) => self.send_typed(&reason, Vec::new(), Vec::new()),
            None => Ok(()),
        }
    }

    fn keep_allowed(&self, updates: &[Value]) {
        let rules: Vec<String> = updates.iter().flat_map(|update| as_array(&update["rules"])).filter_map(rule_text).collect();
        if rules.is_empty() {
            return;
        }
        let mut inner = self.set();
        let kept = inner.info.always_allowed.get_or_insert_default();
        for rule in rules {
            if !kept.contains(&rule) {
                kept.push(rule);
            }
        }
        kept.drain(..kept.len().saturating_sub(MAX_ALWAYS_ALLOWED));
    }

    pub fn forget_allowed(&self, rule: &str) {
        {
            let mut inner = self.set();
            let Some(kept) = inner.info.always_allowed.as_mut() else { return };
            let before = kept.len();
            kept.retain(|each| each != rule);
            if kept.len() == before {
                return;
            }
            if kept.is_empty() {
                inner.info.always_allowed = None;
            }
        }
        if self.alive() && !self.release(st().sessions.stopped.rules, None) {
            self.set().release_after_turn = Some(st().sessions.stopped.rules);
        }
        self.publish();
    }

    /// Answers an AskUserQuestion call: the original input plus `answers` (question text -> chosen labels or own text).
    pub fn reply(&self, request_id: &str, answers: &Json) -> Result<(), String> {
        let gone = || st().sessions.request_gone.to_owned();
        let process = self.live().ok_or_else(gone)?;
        let (questions, fields, input) = {
            let inner = self.get();
            let (_, request) = inner.requests.iter().find(|(id, _)| id == request_id).ok_or_else(gone)?;
            (request.prompt.questions.clone(), request.fields.clone(), request.input.clone())
        };
        let Some(questions) = questions else { return Err(st().sessions.request_yes_no.to_owned()) };
        let kept: Json = questions
            .iter()
            .filter_map(|question| {
                let answer = text::trim(answers.get(&question.question)?.as_str()?);
                (!answer.is_empty()).then(|| (question.question.clone(), json!(answer)))
            })
            .collect();
        if kept.is_empty() {
            return Err(st().sessions.choose_answer.to_owned());
        }
        if let Some(fields) = fields {
            let content = elicitation_content(&fields, &questions, &kept)?;
            process.answer_elicitation(request_id, ElicitationAnswer::Accept { content });
        } else {
            let mut input = input;
            input.insert("answers".to_owned(), Value::Object(kept));
            process.answer_permission(request_id, PermissionAnswer::Allow { input, updates: Vec::new() });
        }
        self.settle(request_id, true, false);
        Ok(())
    }

    pub fn interrupt(&self) {
        let working = matches!(self.get().context, shared::types::SessionState::Work | shared::types::SessionState::Perm);
        let Some(process) = self.live().filter(|_| working) else { return };
        self.recall_steered();
        self.set().interrupted = true;
        process.interrupt();
    }
}
