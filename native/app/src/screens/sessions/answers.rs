//! What a line of the list is answered with, under what it asks: only what the line shows whole, the rest is read first.

use std::collections::BTreeMap;
use std::time::Duration;

use rune::{El, Tx, row};
use snowkite_core::protocol::{PermissionDecision, Session};
use snowkite_core::state::list::row_answer::{RowAnswer, choice_label, row_answer};
use snowkite_core::words::t;

use super::rows::is_gone;
use super::runs::Face;
use super::{now, open, part_key};
use crate::Snowkite;
use crate::kit::{Button, Tone};
use crate::theme::sizes;

/// How long the buttons answer nothing once what they answer, or the list, has changed under the pointer.
pub const GUARD: Duration = Duration::from_millis(400);
/// An answer the server said nothing of can be given again after this.
const RETRY: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq)]
enum Act {
    Decide(PermissionDecision),
    Choose { question: String, label: String },
    Go { run: String, members: Vec<String> },
    Open,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// the one that asks
    session: String,
    request: String,
    pub label: String,
    primary: bool,
    act: Act,
}

/// Those of the session that asks, unless it is open: it is answered there.
pub fn of_session(app: &Snowkite, session: &Session) -> Vec<Answer> {
    let Some(prompt) = session.permissions.first().filter(|_| !is_open(app, session) && !is_gone(app, session)) else { return vec![] };
    let answer = |label: &str, primary: bool, act: Act| Answer { session: session.id.clone(), request: prompt.request_id.clone(), label: label.to_owned(), primary, act };
    let words = &t().composer.permission;
    match row_answer(prompt) {
        None => vec![],
        Some(RowAnswer::Permission) => {
            vec![answer(words.yes, true, Act::Decide(PermissionDecision::Allow)), answer(words.no, false, Act::Decide(PermissionDecision::Deny))]
        }
        Some(RowAnswer::Choices(question)) => question
            .options
            .iter()
            .map(|option| answer(choice_label(&option.label), false, Act::Choose { question: question.question.clone(), label: option.label.clone() }))
            .collect(),
        Some(RowAnswer::Open { reads }) => vec![answer(if reads { t().session.list.read_and_answer } else { t().session.list.answer }, false, Act::Open)],
    }
}

/// Those of the agent that asks, else the go its steps wait for.
pub fn of_run(app: &Snowkite, run: &str, face: &Face) -> Vec<Answer> {
    if let Some(asker) = face.asker {
        return of_session(app, asker);
    }
    if face.ready.is_empty() {
        return vec![];
    }
    let act = Act::Go { run: run.to_owned(), members: face.ready.clone() };
    vec![Answer { session: face.target.clone(), request: run.to_owned(), label: t().focus.give_go.to_owned(), primary: true, act }]
}

fn is_open(app: &Snowkite, session: &Session) -> bool {
    app.state.desk.shown().iter().any(|open| open == &session.id)
}

/// What the line shows is all there is to read before answering.
pub fn reads_whole(answers: &[Answer]) -> bool {
    answers.iter().any(|answer| matches!(answer.act, Act::Decide(_) | Act::Choose { .. }))
}

pub fn give(app: &mut Snowkite, answer: &Answer, tx: &mut Tx) {
    let at = now();
    if matches!(answer.act, Act::Open) {
        open(app, &answer.session, false, tx);
        return;
    }
    if at < app.sessions.steady || app.sessions.given.as_ref().is_some_and(|(request, until)| *request == answer.request && at < *until) {
        return;
    }
    let (session, request) = (answer.session.as_str(), answer.request.as_str());
    let sent = match &answer.act {
        Act::Decide(decision) => app.act(tx, |desk| desk.answer_permission(session, request, decision.clone(), at)),
        Act::Choose { question, label } => app.act(tx, |desk| desk.answer_questions(session, request, BTreeMap::from([(question.clone(), label.clone())]), at)),
        Act::Go { run, members } => {
            super::give_go(app, run, members, tx);
            true
        }
        Act::Open => false,
    };
    if sent {
        app.sessions.given = Some((answer.request.clone(), at + RETRY.as_millis() as f64));
    }
}

/// The buttons of the line `key`, `ringed` marking the one the keyboard is on.
pub fn drawn(app: &Snowkite, key: &str, answers: &[Answer], ringed: impl Fn(El, usize) -> El) -> El {
    let buttons = answers.iter().enumerate().map(|(at, answer)| {
        let given = answer.clone();
        let button = Button::new(part_key(key, at + 1), answer.label.clone()).tone(if answer.primary { Tone::Primary } else { Tone::default() }).small();
        let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| give(app, &given, tx)).build(&app.look.theme).focusable(false);
        ringed(button, at + 1)
    });
    row().key(format!("{key}-answers")).w_full().pt(sizes::SPACE_1).gap(6.0).items_center().children(buttons)
}
