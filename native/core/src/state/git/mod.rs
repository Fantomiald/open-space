//! The repositories and the pull requests of the sessions, as the server told them, and what was asked of it: the store
//! of `src/state/git.ts`, and the lines of `src/state/sessions.ts` that drop what waits when a connection is lost.

use std::collections::BTreeMap;

use super::Effects;
use super::store::{Connection, Store};
use super::workspace::reach_of;
use crate::protocol::{GitFile, GitOutcome, GitRange, GitState, Message, PrDetail, PrPilot};
use crate::rules::js;
use crate::rules::machines::machine_of;
use crate::words::t;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// the repositories of this session
    State(String),
    /// something moved in them: what shows them asks again
    Stale(String),
    /// the files of a commit, of a branch or of a pull request of this session
    Files(String),
    /// a pull request of this session, or its pilot
    PullRequest(String),
    /// the action of this id ended: `take_done` says how, once
    Done(String),
}

/// A pull request as last read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrEntry {
    /// kept from before when it could not be read again
    pub detail: Option<PrDetail>,
    pub pilot: PrPilot,
    pub error: Option<String>,
}

/// An action whose end is not known: the computer asked, and which connection to it that was.
struct Asked {
    machine: Option<String>,
    reach: Option<u64>,
}

#[derive(Default)]
pub struct Git {
    states: BTreeMap<String, GitState>,
    stale: BTreeMap<String, u64>,
    files: BTreeMap<(String, String), Vec<GitFile>>,
    pull_requests: BTreeMap<(String, String), PrEntry>,
    waiting: BTreeMap<String, Asked>,
    done: BTreeMap<String, GitOutcome>,
}

/// What tells the files of `range` in the repository `root` from the others of a session.
fn range_key(root: &str, range: &GitRange) -> String {
    match range {
        GitRange::Commit { sha } => format!("{root} commit {sha}"),
        GitRange::Since { sha } => format!("{root} since {sha}"),
        GitRange::Branch | GitRange::Other => format!("{root} branch"),
    }
}

fn pr_key(url: &str) -> String {
    format!(" pr {url}")
}

impl Git {
    /// None until asked for, with `ClientMessage::Git`.
    pub fn state(&self, session: &str) -> Option<&GitState> {
        self.states.get(session)
    }

    /// How many times this session's repositories were said to have moved: more than when they were asked, ask again.
    pub fn stale(&self, session: &str) -> u64 {
        self.stale.get(session).copied().unwrap_or(0)
    }

    /// The files of a commit or of a branch, none until asked for with `ClientMessage::GitFiles`.
    pub fn files(&self, session: &str, root: &str, range: &GitRange) -> Option<&[GitFile]> {
        self.files.get(&(session.to_owned(), range_key(root, range))).map(Vec::as_slice)
    }

    /// The files of a pull request, none until asked for with `ClientMessage::PrFiles`.
    pub fn pr_files(&self, session: &str, url: &str) -> Option<&[GitFile]> {
        self.files.get(&(session.to_owned(), pr_key(url))).map(Vec::as_slice)
    }

    /// None until asked for, with `ClientMessage::Pr`.
    pub fn pull_request(&self, session: &str, url: &str) -> Option<&PrEntry> {
        self.pull_requests.get(&(session.to_owned(), url.to_owned()))
    }

    /// A new id for an action of this session, to send it under: its end is waited for from now on.
    pub fn ask(&mut self, session: &str, store: &Store) -> String {
        let id = format!("g{}", js::random_id(16));
        let machine = machine_of(session).map(str::to_owned);
        self.waiting.insert(id.clone(), Asked { reach: reach_of(store, machine.as_deref()), machine });
        id
    }

    /// The action could not be sent: nothing is waited for.
    pub fn unask(&mut self, id: &str) {
        self.waiting.remove(id);
    }

    pub fn is_waiting(&self, id: &str) -> bool {
        self.waiting.contains_key(id)
    }

    /// How an action ended, once.
    pub fn take_done(&mut self, id: &str) -> Option<GitOutcome> {
        self.done.remove(id)
    }

    /// The store has heard `message`.
    pub fn hear(&mut self, message: &Message, store: &Store, effects: &mut Effects) {
        match message {
            Message::Git { session_id, state } => {
                self.states.insert(session_id.clone(), state.clone());
                effects.changed(Change::State(session_id.clone()));
            }
            Message::GitStale { session_id } => {
                *self.stale.entry(session_id.clone()).or_default() += 1;
                effects.changed(Change::Stale(session_id.clone()));
            }
            Message::GitFiles { session_id, root, range, files } => {
                self.files.insert((session_id.clone(), range_key(root, range)), files.clone());
                effects.changed(Change::Files(session_id.clone()));
            }
            Message::PrFiles { session_id, url, files, .. } => {
                self.files.insert((session_id.clone(), pr_key(url)), files.clone());
                effects.changed(Change::Files(session_id.clone()));
            }
            Message::Pr { session_id, url, detail, pilot, error } => {
                let entry = self.pull_requests.entry((session_id.clone(), url.clone())).or_default();
                if let Some(detail) = detail {
                    entry.detail = Some((**detail).clone());
                }
                (entry.pilot, entry.error) = ((**pilot).clone(), error.clone());
                effects.changed(Change::PullRequest(session_id.clone()));
            }
            Message::GitDone { id, outcome, machine } => {
                // an answer counts from the computer asked only
                if self.waiting.get(id).is_some_and(|asked| asked.machine == *machine) {
                    self.end(id, outcome.clone(), effects);
                }
            }
            Message::MachineCut { id } => self.drop_waiting(|asked| asked.machine.as_ref() == Some(id), effects),
            _ => {}
        }
        self.follow(store, effects);
        let gone = |session: &String| matches!(message, Message::Forgotten { session_id } if session_id == session);
        self.states.retain(|session, _| !gone(session));
        self.stale.retain(|session, _| !gone(session));
        self.files.retain(|(session, _), _| !gone(session));
        self.pull_requests.retain(|(session, _), _| !gone(session));
    }

    /// The connection to a computer asked is lost, or is another one: its answer will not come.
    pub(super) fn follow(&mut self, store: &Store, effects: &mut Effects) {
        let live = store.connection() == Connection::Live;
        self.drop_waiting(|asked| !live || reach_of(store, asked.machine.as_deref()) != asked.reach, effects);
    }

    /// What was asked is not known to have been done, and that is what is said.
    fn drop_waiting(&mut self, lost: impl Fn(&Asked) -> bool, effects: &mut Effects) {
        let lost: Vec<String> = self.waiting.iter().filter(|(_, asked)| lost(asked)).map(|(id, _)| id.clone()).collect();
        for id in lost {
            self.end(&id, GitOutcome { why: Some(t().git.offline.to_owned()), ..GitOutcome::default() }, effects);
        }
    }

    fn end(&mut self, id: &str, outcome: GitOutcome, effects: &mut Effects) {
        self.waiting.remove(id);
        self.done.insert(id.to_owned(), outcome);
        effects.changed(Change::Done(id.to_owned()));
    }
}
