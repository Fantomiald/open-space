//! The one line under a session's title (src/state/session-line.ts): what it asks, the command in code, the last
//! sentence said, the error.

use super::labels::{permission_title, state_label};
use super::queue::{AttentionKind, Seen, attention_kind};
use crate::help::format::without_marks;
use crate::protocol::{PermissionPrompt, Session};
use crate::rules::js::squeeze;
use crate::rules::plain_formats::without_formats;
use crate::words::t;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LineTone {
    Asks,
    Error,
    Done,
    #[default]
    Quiet,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionLine {
    pub tone: LineTone,
    /// "wants to run", before what it wants
    pub lead: Option<String>,
    pub text: String,
    /// `text` is a command or a path
    pub code: bool,
    /// the questions after the first one
    pub more: Option<usize>,
}

/// A text without its formats nor its Markdown marks, on one line (`plainText`, src/lib/format.ts).
pub fn plain(text: &str) -> String {
    without_marks(&without_formats(text))
}

/// A preview cut at its start begins at the next sentence (`fromSentence`, shared/activity.ts).
pub fn from_sentence(text: &str) -> &str {
    if !text.starts_with('…') {
        return text;
    }
    let mut ends = text.char_indices().filter(|(_, c)| matches!(c, '.' | '!' | '?' | ':'));
    ends.find_map(|(at, _)| {
        let rest = &text[at + 1..];
        let next = rest.trim_start();
        (next.len() < rest.len() && !next.is_empty()).then_some(next)
    })
    .unwrap_or(text)
}

const EDITS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];

fn ask_line(prompt: &PermissionPrompt) -> SessionLine {
    let words = &t().session.list;
    let asks = |text: String| SessionLine { tone: LineTone::Asks, text, ..SessionLine::default() };
    if let Some(secrets) = &prompt.secrets {
        return asks((words.wants_keys)(secrets));
    }
    if let Some([first, others @ ..]) = prompt.questions.as_deref() {
        return SessionLine { more: (!others.is_empty()).then_some(others.len()), ..asks(plain(&first.question)) };
    }
    let lead = match prompt.tool.as_str() {
        "Bash" => words.wants_to_run,
        tool if EDITS.contains(&tool) => words.wants_to_edit,
        tool => permission_title(tool),
    };
    if prompt.detail.is_empty() {
        return asks(lead.to_owned());
    }
    SessionLine { lead: Some(lead.to_owned()), code: true, ..asks(squeeze(&prompt.detail)) }
}

/// What the session asks first, else the last sentence it said, else its state (`sessionLine`).
pub fn session_line(session: &Session, seen: &Seen) -> SessionLine {
    if let Some(prompt) = session.permissions.first() {
        return ask_line(prompt);
    }
    let kind = attention_kind(session, seen);
    let said = plain(&session.last_message);
    let said = from_sentence(&said);
    let tone = match kind {
        Some(AttentionKind::Error) => LineTone::Error,
        Some(AttentionKind::Finished) => LineTone::Done,
        _ => LineTone::Quiet,
    };
    SessionLine { tone, text: if said.is_empty() { state_label(session, kind) } else { said }.to_owned(), ..SessionLine::default() }
}

/// The first of a run's sessions that asks something answered from the list, no key (`askerOf`).
pub fn asker_of<'a>(sessions: &[&'a Session]) -> Option<&'a Session> {
    sessions.iter().copied().find(|session| session.permissions.first().is_some_and(|prompt| prompt.secrets.is_none()))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::words::t;

    fn session(changes: &Value) -> Session {
        let mut session = json!({ "id": "a", "name": "Checkout", "state": "work", "lastMessage": "", "permissions": [], "subagents": [], "turns": 1, "lastSeq": 5 });
        for (key, value) in changes.as_object().expect("an object") {
            session[key] = value.clone();
        }
        serde_json::from_value(session).expect("a session")
    }

    fn asks(prompt: &Value) -> Session {
        let mut whole = json!({ "requestId": "r", "who": "chef", "tool": "Bash", "detail": "", "canAlways": true });
        for (key, value) in prompt.as_object().expect("an object") {
            whole[key] = value.clone();
        }
        session(&json!({ "state": "perm", "permissions": [whole] }))
    }

    fn question(text: &str) -> Value {
        json!({ "question": text, "header": "", "options": [], "multiSelect": false })
    }

    fn line(session: &Session) -> SessionLine {
        session_line(session, &Seen::new())
    }

    fn read() -> Seen {
        Seen::from([("a".to_owned(), 5)])
    }

    /// says the command a session wants to run, on one line
    #[test]
    fn a_command_to_run_is_said_on_one_line() {
        let said = SessionLine { tone: LineTone::Asks, lead: Some(t().session.list.wants_to_run.to_owned()), text: "npm test -- cart".into(), code: true, more: None };
        assert_eq!(line(&asks(&json!({ "detail": "npm test\n  -- cart" }))), said);
    }

    /// says the file a session wants to change
    #[test]
    fn a_file_to_change_is_said() {
        for tool in ["Edit", "MultiEdit", "Write", "NotebookEdit"] {
            let said = line(&asks(&json!({ "tool": tool, "detail": "src/a.ts" })));
            assert_eq!((said.lead.as_deref(), said.text.as_str(), said.code), (Some(t().session.list.wants_to_edit), "src/a.ts", true), "{tool}");
        }
    }

    #[test]
    fn a_tool_with_nothing_to_show_is_said_by_its_name() {
        let said = line(&asks(&json!({ "tool": "mcp__open-space__with_approval" })));
        assert_eq!(said, SessionLine { tone: LineTone::Asks, text: t().composer.permission.with_approval.to_owned(), ..SessionLine::default() });
    }

    /// shows the first question, and how many come after it
    #[test]
    fn the_first_question_shows_with_how_many_come_after() {
        let several = asks(&json!({ "tool": "AskUserQuestion", "questions": [question("**Which** one?"), question("When?"), question("Who?")] }));
        assert_eq!(line(&several), SessionLine { tone: LineTone::Asks, text: "Which one?".into(), more: Some(2), ..SessionLine::default() });
        assert_eq!(line(&asks(&json!({ "tool": "AskUserQuestion", "questions": [question("Which one?")] }))).more, None);
    }

    /// names the keys asked for
    #[test]
    fn the_keys_asked_for_are_named() {
        assert!(line(&asks(&json!({ "secrets": ["STRIPE_KEY"] }))).text.contains("STRIPE_KEY"));
    }

    /// keeps what a session said last, or its state when it said nothing
    #[test]
    fn what_was_said_last_is_kept_else_the_state() {
        let said = session_line(&session(&json!({ "lastMessage": "Running the tests." })), &read());
        assert_eq!(said, SessionLine { text: "Running the tests.".into(), ..SessionLine::default() });
        assert_eq!(session_line(&session(&json!({})), &read()).text, t().session.states.work);
    }

    /// sets apart what just finished, until it is seen
    #[test]
    fn what_just_finished_is_set_apart_until_it_is_seen() {
        let done = session(&json!({ "state": "wait", "lastMessage": "Done." }));
        assert_eq!((line(&done).tone, session_line(&done, &read()).tone), (LineTone::Done, LineTone::Quiet));
        assert_eq!(line(&session(&json!({ "state": "error", "lastMessage": "Refused." }))).tone, LineTone::Error);
    }

    /// the one that asks in a pipeline is the first with a request, never one that asks for a key
    #[test]
    fn the_one_that_asks_is_the_first_with_a_request_and_never_for_a_key() {
        let (quiet, key) = (session(&json!({})), asks(&json!({ "secrets": ["KEY"] })));
        let run = Session { id: "b".into(), ..asks(&json!({ "detail": "ls" })) };
        assert_eq!(asker_of(&[&quiet, &key, &run]).map(|asker| asker.id.as_str()), Some("b"));
        assert_eq!(asker_of(&[&quiet, &key]), None);
    }

    /// starts a text cut at its start on its next sentence
    #[test]
    fn a_preview_cut_at_its_start_begins_at_the_next_sentence() {
        assert_eq!(from_sentence("Whole. Two."), "Whole. Two.");
        assert_eq!(from_sentence("…of it. Then this."), "Then this.");
        assert_eq!(from_sentence("…v1.2 only"), "…v1.2 only");
    }
}
