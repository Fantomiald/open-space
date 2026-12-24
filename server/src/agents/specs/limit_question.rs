//! server/limit-question.ts: the questions the usage limit asks.

use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use shared::accounts::providers::is_worker_cli;
use shared::types::{LimitDirection, LimitQuestion, Num};

use super::labels::agent_label;
use crate::base::json::as_array;
use crate::i18n::st;

/// An agent's id, "claude", "wait", "stay" or `account:<id>`.
pub fn is_limit_choice(value: &str) -> bool {
    // `ACCOUNT_ID` of shared/protocol.ts
    let account = |id: &str| id.len() <= 24 && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    is_worker_cli(value) || matches!(value, "claude" | "wait" | "stay") || value.strip_prefix("account:").is_some_and(account)
}

/// `relays`: who may take over; `running`: who the sessions run on meanwhile; `name`: the session's, when it is alone.
#[derive(Debug, Clone, Default)]
pub struct LimitDetails {
    pub relays: Vec<String>,
    pub running: Vec<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LimitText {
    pub title: String,
    pub body: String,
}

/// What a limit question says, for the messengers and the phones: who is at its limit or back, then what is asked.
pub fn limit_question_text(question: &LimitQuestion, details: &LimitDetails) -> LimitText {
    let words = &st().messengers;
    let agent = agent_label(question.agent.as_deref().unwrap_or("claude"));
    let count = question.sessions.len();
    let alone = details.name.as_deref().filter(|_| count == 1);
    if question.direction == LimitDirection::Back {
        return LimitText { title: (words.limit_back_title)(&agent), body: (words.limit_back)(&agent, &details.running, count as f64, alone) };
    }
    LimitText { title: (words.limit_title)(&agent), body: (words.limit_away)(&details.relays, count as f64, alone) }
}

/// The API-key account a choice names (`account:<id>`), if it names one.
pub fn choice_account(choice: Option<&str>) -> Option<&str> {
    choice?.strip_prefix("account:")
}

/// The questions the usage limit asks, one per account and direction: the sessions it stopped join the open one, and once
/// it is answered a session stopped later by the same limit follows that answer (`answered`) until it is forgotten. An
/// answer for some of the sessions only holds for them: a later one asks again (`forget`).
pub struct LimitQuestions {
    questions: Vec<LimitQuestion>,
    new_id: Box<dyn Fn() -> String>,
}

/// `crypto.randomUUID()`.
pub fn random_id() -> String {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    // a UUID of version 4
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

impl Default for LimitQuestions {
    fn default() -> Self {
        Self::new(Box::new(random_id))
    }
}

impl LimitQuestions {
    pub fn new(new_id: Box<dyn Fn() -> String>) -> Self {
        Self { questions: Vec::new(), new_id }
    }

    /// The questions as saved, the well-formed ones.
    pub fn from(raw: &Value, new_id: Box<dyn Fn() -> String>) -> Self {
        let session = |id: &str| (1..=100).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        let question = |item: &Value| {
            let id = item["id"].as_str().filter(|id| !id.is_empty())?;
            let account = item["account"].as_str()?;
            let direction = match item["direction"].as_str()? {
                "away" => LimitDirection::Away,
                "back" => LimitDirection::Back,
                _ => return None,
            };
            let sessions: Vec<String> = as_array(&item["sessions"]).iter().filter_map(Value::as_str).filter(|id| session(id)).map(str::to_owned).collect();
            if sessions.is_empty() {
                return None;
            }
            Some(LimitQuestion {
                id: id.to_owned(),
                account: account.to_owned(),
                direction,
                resets_at: item["resetsAt"].as_f64().filter(|at| *at != 0.0).map(Num),
                sessions,
                answer: item["answer"].as_str().filter(|answer| is_limit_choice(answer)).map(str::to_owned),
                agent: item["agent"].as_str().filter(|agent| is_worker_cli(agent)).map(str::to_owned),
            })
        };
        Self { questions: as_array(raw).iter().filter_map(question).collect(), new_id }
    }

    pub fn add(&mut self, account: &str, direction: LimitDirection, session_id: &str, resets_at: Option<Num>, agent: Option<&str>) -> LimitQuestion {
        let same = |each: &LimitQuestion| each.account == account && each.direction == direction;
        self.questions.retain(|each| !(same(each) && each.answer.is_some()));
        let at = self.questions.iter().position(same).unwrap_or_else(|| {
            self.questions.push(LimitQuestion {
                id: (self.new_id)(),
                account: account.to_owned(),
                direction: direction.clone(),
                resets_at,
                sessions: Vec::new(),
                answer: None,
                agent: agent.map(str::to_owned),
            });
            self.questions.len() - 1
        });
        let question = &mut self.questions[at];
        if !question.sessions.iter().any(|id| id == session_id) {
            question.sessions.push(session_id.to_owned());
        }
        question.clone()
    }

    /// None when it is gone or already answered.
    pub fn answer(&mut self, id: &str, choice: &str) -> Option<LimitQuestion> {
        let question = self.questions.iter_mut().find(|each| each.id == id && each.answer.is_none())?;
        question.answer = Some(choice.to_owned());
        Some(question.clone())
    }

    /// The answer still holding for this limit: none once the limit it was given for has reset (`now` past its resetsAt).
    pub fn answered(&self, account: &str, direction: &LimitDirection, now: f64) -> Option<&LimitQuestion> {
        self.questions.iter().find(|each| each.account == account && each.direction == *direction && each.answer.is_some() && each.resets_at.is_none_or(|resets| now <= resets.0))
    }

    /// The limit reset or hit again later: its answer no longer holds.
    pub fn forget(&mut self, account: &str, direction: &LimitDirection) {
        self.questions.retain(|each| !(each.account == account && each.direction == *direction));
    }

    pub fn drop_session(&mut self, session_id: &str) {
        for question in &mut self.questions {
            question.sessions.retain(|id| id != session_id);
        }
        self.questions.retain(|question| !question.sessions.is_empty());
    }

    /// Those still waiting for an answer.
    pub fn open(&self) -> Vec<LimitQuestion> {
        self.questions.iter().filter(|question| question.answer.is_none()).cloned().collect()
    }

    /// `toJSON()`: what is saved.
    pub fn saved(&self) -> &[LimitQuestion] {
        &self.questions
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use serde_json::json;
    use shared::types::LimitDirection::{Away, Back};

    use super::*;

    const RESET: f64 = 1_800_000_000_000.0;

    fn same_id(id: &'static str) -> Box<dyn Fn() -> String> {
        Box::new(move || id.to_owned())
    }

    fn counted() -> LimitQuestions {
        let count = Cell::new(0);
        LimitQuestions::new(Box::new(move || {
            count.set(count.get() + 1);
            format!("q{}", count.get())
        }))
    }

    fn add(questions: &mut LimitQuestions, account: &str, direction: LimitDirection, session: &str, reset: f64) -> LimitQuestion {
        questions.add(account, direction, session, Some(Num(reset)), None)
    }

    /// sessions stopped by the same limit share one question
    #[test]
    fn shares_one_question_for_the_same_limit() {
        let mut questions = LimitQuestions::new(same_id("q1"));
        let first = add(&mut questions, "main", Away, "s1", RESET);
        let second = add(&mut questions, "main", Away, "s2", RESET);
        assert_eq!(first.id, second.id);
        assert_eq!(questions.open().iter().map(|question| question.sessions.clone()).collect::<Vec<_>>(), [["s1", "s2"]]);
        add(&mut questions, "main", Away, "s2", RESET);
        assert_eq!(questions.open()[0].sessions, ["s1", "s2"], "no session twice");
    }

    /// another account or the way back is another question
    #[test]
    fn asks_again_for_another_account_or_the_way_back() {
        let mut questions = counted();
        add(&mut questions, "main", Away, "s1", RESET);
        add(&mut questions, "work", Away, "s2", RESET);
        questions.add("main", Back, "s3", None, None);
        assert_eq!(questions.open().len(), 3);
    }

    /// answered, it is no longer open, and a session stopped later follows the same choice
    #[test]
    fn closes_once_answered() {
        let mut questions = LimitQuestions::new(same_id("q1"));
        add(&mut questions, "main", Away, "s1", RESET);
        assert_eq!(questions.answer("q1", "codex").unwrap().sessions, ["s1"]);
        assert!(questions.open().is_empty());
        assert_eq!(questions.answered("main", &Away, RESET - 1.0).unwrap().answer.as_deref(), Some("codex"));
        assert_eq!(questions.answer("q1", "gemini"), None, "answered once");
        assert_eq!(questions.answer("nope", "codex"), None);
    }

    /// a session gone leaves its question, an empty question goes
    #[test]
    fn drops_a_session_and_an_empty_question() {
        let mut questions = LimitQuestions::new(same_id("q1"));
        add(&mut questions, "main", Away, "s1", RESET);
        add(&mut questions, "main", Away, "s2", RESET);
        questions.drop_session("s1");
        assert_eq!(questions.open()[0].sessions, ["s2"]);
        questions.drop_session("s2");
        assert!(questions.open().is_empty());
    }

    /// a new limit after the reset asks again
    #[test]
    fn asks_again_for_a_new_limit_after_the_reset() {
        let mut questions = counted();
        add(&mut questions, "main", Away, "s1", RESET);
        questions.answer("q1", "wait");
        questions.forget("main", &Away);
        assert_eq!(questions.answered("main", &Away, RESET - 1.0), None);
        assert_eq!(add(&mut questions, "main", Away, "s1", RESET + 1.0).id, "q2");
    }

    /// an answer holds only until its limit resets
    #[test]
    fn holds_an_answer_only_until_the_reset() {
        let mut questions = LimitQuestions::new(same_id("q1"));
        add(&mut questions, "main", Away, "s1", RESET);
        questions.answer("q1", "account:router");
        assert_eq!(questions.answered("main", &Away, RESET - 1.0).unwrap().answer.as_deref(), Some("account:router"));
        assert_eq!(questions.answered("main", &Away, RESET + 1.0), None, "a later limit asks again: no paid account chosen for it");
        assert!(questions.open().is_empty());
    }

    fn question(account: &str, direction: LimitDirection, sessions: &[&str], agent: Option<&str>) -> LimitQuestion {
        LimitQuestion {
            id: "q".into(),
            account: account.into(),
            direction,
            resets_at: None,
            sessions: sessions.iter().map(|&id| id.to_owned()).collect(),
            answer: None,
            agent: agent.map(str::to_owned),
        }
    }

    fn details(relays: &[&str], running: &[&str], name: Option<&str>) -> LimitDetails {
        let words = |list: &[&str]| list.iter().map(|&each| each.to_owned()).collect();
        LimitDetails { relays: words(relays), running: words(running), name: name.map(str::to_owned) }
    }

    /// says who is at its limit: Claude, or the agent
    #[test]
    fn says_who_is_at_its_limit() {
        let text = |title: &str, body: &str| LimitText { title: title.into(), body: body.into() };
        assert_eq!(
            limit_question_text(&question("", Away, &["a", "b"], None), &details(&["Codex", "Gemini"], &["Claude"], None)),
            text("Claude a atteint sa limite", "2 sessions arrêtées. Continuer avec Codex ou Gemini ?")
        );
        assert_eq!(
            limit_question_text(&question("agent:codex", Away, &["a"], Some("codex")), &details(&["Claude"], &["Codex"], Some("Tests"))),
            text("Codex a atteint sa limite", "« Tests » est arrêtée. Continuer avec Claude ?")
        );
        assert_eq!(
            limit_question_text(&question("agent:codex", Back, &["a", "b"], Some("codex")), &details(&[], &["Claude", "Gemini"], None)),
            text("Codex est de retour", "2 sessions continuent sur Claude et Gemini. Revenir sur Codex ?")
        );
        let mut questions = LimitQuestions::new(same_id("q9"));
        questions.add("agent:gemini", Away, "s1", None, Some("gemini"));
        let again = LimitQuestions::from(&serde_json::to_value(questions.saved()).unwrap(), same_id("q2"));
        assert_eq!(again.open()[0].agent.as_deref(), Some("gemini"), "kept across a restart");
    }

    /// kept across a restart, invalid entries left out
    #[test]
    fn keeps_the_valid_entries_across_a_restart() {
        let mut questions = LimitQuestions::new(same_id("q1"));
        add(&mut questions, "main", Away, "s1", RESET);
        let mut saved = serde_json::to_value(questions.saved()).unwrap();
        saved.as_array_mut().unwrap().extend([json!({ "id": "bad", "account": "main", "direction": "sideways", "sessions": [] }), json!(42)]);
        assert_eq!(LimitQuestions::from(&saved, same_id("q2")).open(), questions.open());
    }

    #[test]
    fn keeps_only_well_formed_sessions_answers_and_agents() {
        let long = "a".repeat(101);
        let raw = json!([
            { "id": "q1", "account": "", "direction": "back", "resetsAt": 0, "sessions": ["s_1-x", "", "no space", long, 4], "answer": "account:no/slash", "agent": "claude" },
            { "id": "", "account": "", "direction": "back", "sessions": ["s1"] },
            { "id": "q3", "direction": "back", "sessions": ["s1"] },
            { "id": "q4", "account": "", "direction": "back", "sessions": ["é"] },
        ]);
        let kept = LimitQuestions::from(&raw, same_id("q"));
        assert_eq!(serde_json::to_value(kept.saved()).unwrap(), json!([{ "id": "q1", "account": "", "direction": "back", "resetsAt": null, "sessions": ["s_1-x"] }]));
        assert!(LimitQuestions::from(&json!({}), same_id("q")).saved().is_empty());
    }

    #[test]
    fn takes_the_choices_the_old_server_takes() {
        for choice in ["claude", "wait", "stay", "codex", "acp-goose", "custom", "account:", "account:router-2"] {
            assert!(is_limit_choice(choice), "{choice}");
        }
        for choice in ["", "nope", "account", "account:Big", "account:abcdefghijklmnopqrstuvwxy"] {
            assert!(!is_limit_choice(choice), "{choice}");
        }
        assert_eq!(choice_account(Some("account:router")), Some("router"));
        assert_eq!(choice_account(Some("claude")), None);
        assert_eq!(choice_account(None), None);
    }

    #[test]
    fn makes_ids_that_are_uuids() {
        let (first, second) = (random_id(), random_id());
        assert_ne!(first, second);
        let groups: Vec<&str> = first.split('-').collect();
        assert_eq!(groups.iter().map(|group| group.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert!(groups.concat().bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()));
        assert!(groups[2].starts_with('4') && groups[3].starts_with(['8', '9', 'a', 'b']));
    }
}
