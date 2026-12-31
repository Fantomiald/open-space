//! The old `teams.test.ts` and the old `teams-scripts.test.ts`, what they say of the end of a turn or of a script.

mod arrived;
mod recruits;
mod room;
mod scripts;
mod sweep;
mod turns;
mod woken;

pub(crate) use std::cell::RefCell;
pub(crate) use std::rc::Rc;

pub(crate) use futures_util::FutureExt;
pub(crate) use serde_json::{Value, json};
pub(crate) use shared::types::{MemberStep, PostKind, SessionState, TeamPost, TeamRunMember, Verdict};
pub(crate) use tokio::sync::oneshot;
pub(crate) use tokio::task::spawn_local;

pub(crate) use crate::automation::teams::runs::tests::*;
pub(crate) use crate::automation::teams::*;
pub(crate) use crate::claude::TurnEnd;

pub(crate) use MemberStep::{Blocked, Done, Failed, Interrupted, Ready, Started, Waiting};

impl Made {
    /// The turn of a session ends well.
    pub(crate) async fn turn(&self, session_id: &str) {
        self.teams.turn_ended(session_id, TurnEnd::Done).await;
    }
    /// The same, after it said this.
    pub(crate) async fn reply(&self, session_id: &str, words: &str) {
        self.fake.said.borrow_mut().insert(session_id.to_owned(), words.to_owned());
        self.turn(session_id).await;
    }
    pub(crate) fn state(&self, session_id: &str, state: SessionState) {
        self.fake.states.borrow_mut().insert(session_id.to_owned(), state);
    }
    pub(crate) fn pending(&self, session_id: &str, items: &[&str]) {
        self.fake.pending.borrow_mut().insert(session_id.to_owned(), items.iter().map(|each| (*each).to_owned()).collect());
    }
    pub(crate) fn sent_count(&self) -> usize {
        self.fake.sent.borrow().len()
    }
    pub(crate) fn sent_from(&self, at: usize) -> Vec<(String, String)> {
        self.fake.sent.borrow()[at..].to_vec()
    }
    pub(crate) fn last_sent(&self) -> (String, String) {
        self.fake.sent.borrow().last().cloned().expect("a message")
    }
    pub(crate) fn was_sent(&self, session_id: &str, part: &str) -> bool {
        self.sent_to(session_id).iter().any(|text| text.contains(part))
    }
    pub(crate) fn started_last(&self) -> String {
        self.names().pop().expect("a start")
    }
    pub(crate) fn started_times(&self, name: &str) -> usize {
        self.names().iter().filter(|each| *each == name).count()
    }
    /// What the sweep of the timer does, `seconds` later.
    pub(crate) async fn later(&self, seconds: i64) {
        self.fake.now.set(self.fake.now.get() + seconds * 1000);
        self.teams.sweep();
        settle().await;
    }
}

pub(crate) fn id_of(run: &Run) -> String {
    run.borrow().id.clone()
}

pub(crate) fn now_of(run: &Run, id: &str) -> TeamRunMember {
    run.borrow().members.iter().find(|member| member.member_id == id).cloned().expect("a member")
}

pub(crate) fn feed(run: &Run) -> Vec<TeamPost> {
    run.borrow().feed.clone().unwrap_or_default()
}

pub(crate) fn last_post(run: &Run) -> TeamPost {
    feed(run).pop().expect("a post")
}

/// The texts this member left in the room.
pub(crate) fn texts_of(run: &Run, from: &str) -> Vec<String> {
    feed(run).into_iter().filter(|post| post.from.as_deref() == Some(from)).filter_map(|post| post.text).collect()
}

pub(crate) fn halted(run: &Run) -> bool {
    run.borrow().halted == Some(true)
}

pub(crate) async fn crew(members: Value) -> (Made, String, Run) {
    launched(json!({ "members": members })).await
}

pub(crate) fn status_of(made: &Made, run: &Run, agent: usize) -> Value {
    made.teams.status(&id_of(run)).expect("a status")["agents"][agent].clone()
}
