//! Pipelines and automations: what their messages mean for the screens, and what an edit sends.
//!
//! An edit is saved with the revision its draft was read at ([`Teams::revision`]): what was saved elsewhere since is
//! told ([`Change::Rewritten`]) and a draft read before is refused, so that it never overwrites it.

pub mod agents;
pub mod board;
pub mod edit;
pub mod graph;
pub mod live;
pub mod run_list;
pub mod runs;
pub mod sections;
pub mod templates;
pub mod triggers;
pub mod writer;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};

use serde_json::json;

use super::Effects;
use super::store::{Connection, Store};
use crate::protocol::{
    Agent, AgentRole, AutomataState, Background, ClientMessage, Dashboard, LibraryAgent, LogLevel, Logged, Message, Session, SessionOptions, TeamInput, TeamsState, TriggerInput,
    TriggersState,
};
use crate::rules::teams::{TeamError, parse_team_input};
use crate::rules::triggers::{TriggerError, default_trigger, parse_trigger_input};
use crate::words::t;
use agents::{MAX_RUN_EVENTS, RunLog, append_run_events};
use writer::{Sent, Step, TeamWriter, busy, last_said, writer_end, written_agent, written_team};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    Success,
    Info,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// the pipelines or their runs
    Pipelines,
    /// the triggers or their runs
    Automations,
    /// the runs of another program
    Automata,
    RunLog(String),
    Agents,
    Roles,
    /// this pipeline was saved elsewhere: its draft is to be read again
    Rewritten(String),
    TriggerRewritten(String),
    /// the run just launched is there, with this session for its lead: to be shown
    Launched(String),
    /// the launch of this pipeline was refused
    LaunchRefused(String),
    /// an agent of the library was written up, to review ([`Teams::written_agent`])
    AgentWritten,
    /// what an agent was asked to write for this pipeline ("" for a new one, [`NEW_AUTOMATION`] for an automation) moved
    Writer(String),
    /// something to say once, in a toast
    Notice(NoticeKind, String),
}

/// The automation an agent is asked to make, among what it writes: by pipeline else.
pub const NEW_AUTOMATION: &str = ":automation";

/// The agent of the library an agent is asked to write up: it saves nothing, its answer is read and reviewed first.
pub const NEW_AGENT: &str = ":agent";

/// The dashboard an agent is asked to make, and before its id ([`dashboard_key`]) the one it is asked to change.
pub const NEW_DASHBOARD: &str = ":dashboard";

pub fn dashboard_key(id: &str) -> String {
    format!("{NEW_DASHBOARD}:{id}")
}

/// What the session that writes it is started for.
pub fn background_of(team: &str) -> Background {
    match team {
        NEW_AUTOMATION => Background::Automation,
        team if team.starts_with(NEW_DASHBOARD) => Background::Dashboard,
        _ => Background::Pipeline,
    }
}

/// Why a save was not sent. Nothing is lost: the draft stays in its editor.
#[derive(Debug, PartialEq, Eq)]
pub enum NotSaved {
    Pipeline(TeamError),
    Trigger(TriggerError),
    /// saved or removed elsewhere since the draft was read
    Elsewhere,
    NoServer,
}

/// How many times each thing was saved elsewhere, and what was saved here.
#[derive(Default)]
struct Saves<T> {
    sent: Sent<T>,
    revisions: BTreeMap<String, u32>,
    /// the connection was cut: what was sent may never have arrived
    cut: bool,
}

impl<T: PartialEq + Clone> Saves<T> {
    fn revision(&self, id: &str) -> u32 {
        self.revisions.get(id).copied().unwrap_or(0)
    }

    /// Records what was saved elsewhere and gives its ids.
    fn heard<'a>(&mut self, before: impl IntoIterator<Item = (&'a str, &'a T)>, after: impl IntoIterator<Item = (&'a str, &'a T)>) -> Vec<String>
    where
        T: 'a,
    {
        let elsewhere = self.sent.changed_elsewhere(before, after);
        for id in &elsewhere {
            self.moved(id);
        }
        elsewhere
    }

    fn moved(&mut self, id: &str) {
        *self.revisions.entry(id.to_owned()).or_default() += 1;
    }

    /// The first news after a cut, once [`Self::heard`]: the ids of what was saved here and that the server does not
    /// hold, each to be read again.
    fn lost<'a>(&mut self, now: impl IntoIterator<Item = (&'a str, &'a T)>) -> Vec<String>
    where
        T: 'a,
    {
        if !std::mem::take(&mut self.cut) {
            return Vec::new();
        }
        let now: BTreeMap<&str, &T> = now.into_iter().collect();
        let unheard = self.sent.unheard().filter(|(id, sent)| now.get(id.as_str()).is_some_and(|held| *held != sent));
        let lost: Vec<String> = unheard.map(|(id, _)| id).collect();
        for id in &lost {
            self.moved(id);
        }
        lost
    }

    /// Refuses a draft read before another save; else `next` goes.
    fn sending(&mut self, id: &str, read_at: u32, current: Option<&T>, next: &T) -> Result<(), NotSaved> {
        let current = current.filter(|_| self.revision(id) == read_at).ok_or(NotSaved::Elsewhere)?;
        self.sent.sending(id, current, next);
        Ok(())
    }
}

fn team_inputs(state: &TeamsState) -> impl Iterator<Item = (&str, &TeamInput)> {
    state.teams.iter().map(|each| (each.id.as_str(), &each.input))
}

fn trigger_inputs(state: &TriggersState) -> impl Iterator<Item = (&str, &TriggerInput)> {
    state.triggers.iter().map(|each| (each.id.as_str(), &each.input))
}

fn not_saved(name: &str, effects: &mut Effects) {
    effects.changed(Change::Notice(NoticeKind::Error, format!("{name}: {}", t().session.explorer.unsaved)));
}

#[derive(Default)]
pub struct Teams {
    written_agent: Option<Agent>,
    pipelines: TeamsState,
    automations: Box<TriggersState>,
    automata: AutomataState,
    logs: BTreeMap<String, RunLog>,
    agents: Vec<LibraryAgent>,
    /// as the settings last said them
    dashboards: Vec<Dashboard>,
    roles: (String, Vec<AgentRole>),
    team_error: Option<String>,
    trigger_error: Option<String>,
    /// the pipeline whose launch was asked and not seen yet
    launching: Option<String>,
    /// by pipeline, "" for one being created
    writers: BTreeMap<String, TeamWriter>,
    team_saves: Saves<TeamInput>,
    trigger_saves: Saves<TriggerInput>,
}

impl Teams {
    /// The agent an agent wrote up, which nothing holds yet.
    pub fn written_agent(&self) -> Option<&Agent> {
        self.written_agent.as_ref()
    }

    pub fn pipelines(&self) -> &TeamsState {
        &self.pipelines
    }

    pub fn automations(&self) -> &TriggersState {
        &self.automations
    }

    pub fn automata(&self) -> &AutomataState {
        &self.automata
    }

    /// The thread of an external run, once read.
    pub fn run_log(&self, run: &str) -> Option<&RunLog> {
        self.logs.get(run)
    }

    pub fn agents(&self) -> &[LibraryAgent] {
        &self.agents
    }

    /// The roles of this folder, when they are those last told.
    pub fn roles_in(&self, cwd: &str) -> &[AgentRole] {
        if self.roles.0 == cwd { &self.roles.1 } else { &[] }
    }

    /// Why the last save or launch of a pipeline was refused.
    pub fn team_error(&self) -> Option<&str> {
        self.team_error.as_deref()
    }

    pub fn trigger_error(&self) -> Option<&str> {
        self.trigger_error.as_deref()
    }

    pub fn writer(&self, team: &str) -> Option<&TeamWriter> {
        self.writers.get(team)
    }

    /// What a draft of this pipeline is read at: given back to [`Self::save_team`].
    pub fn revision(&self, team: &str) -> u32 {
        self.team_saves.revision(team)
    }

    pub fn trigger_revision(&self, trigger: &str) -> u32 {
        self.trigger_saves.revision(trigger)
    }

    /// Sends what a button asks. False while the server is away: nothing is kept for later.
    pub fn tell(&mut self, store: &Store, message: ClientMessage, effects: &mut Effects) -> bool {
        if store.connection() != Connection::Live {
            return false;
        }
        if matches!(message, ClientMessage::RestoreTrigger { .. }) {
            self.trigger_error = None;
        }
        // a message of the protocol always writes
        effects.send.push(json!(message));
        true
    }

    /// Saves a pipeline (`id` none: a new one), read at `read_at`, checked as the server checks it.
    pub fn save_team(&mut self, store: &Store, id: Option<&str>, read_at: u32, input: &TeamInput, effects: &mut Effects) -> Result<(), NotSaved> {
        self.team_error = None;
        let input = parse_team_input(&json!(input)).map_err(NotSaved::Pipeline)?;
        if store.connection() != Connection::Live {
            return Err(NotSaved::NoServer);
        }
        if let Some(id) = id {
            let current = self.pipelines.teams.iter().find(|team| team.id == id).map(|team| &team.input);
            self.team_saves.sending(id, read_at, current, &input)?;
        }
        // said even when it is the default one, or the server keeps the old account; remembered as it says it back
        let input = TeamInput { account: Some(input.account.unwrap_or_default()), ..input };
        self.tell(store, ClientMessage::SaveTeam { id: id.map(str::to_owned), team: Box::new(input) }, effects);
        Ok(())
    }

    /// Saves a trigger (`id` none: a new one), as [`Self::save_team`] does a pipeline.
    pub fn save_trigger(&mut self, store: &Store, id: Option<&str>, read_at: u32, input: &TriggerInput, effects: &mut Effects) -> Result<(), NotSaved> {
        self.trigger_error = None;
        let input = parse_trigger_input(&json!(input), &default_trigger()).map_err(NotSaved::Trigger)?;
        if store.connection() != Connection::Live {
            return Err(NotSaved::NoServer);
        }
        if let Some(id) = id {
            let current = self.automations.triggers.iter().find(|trigger| trigger.id == id).map(|trigger| &trigger.input);
            self.trigger_saves.sending(id, read_at, current, &input)?;
        }
        self.tell(store, ClientMessage::SaveTrigger { id: id.map(str::to_owned), trigger: Box::new(input) }, effects);
        Ok(())
    }

    /// Launches a pipeline from its page, which shows the run itself: its lead is not shown in its place.
    pub fn launch_from_page(&mut self, store: &Store, id: &str, task: &str, account: Option<&str>, effects: &mut Effects) -> bool {
        self.team_error = None;
        let message = ClientMessage::LaunchTeam { id: id.to_owned(), task: task.to_owned(), account: account.map(str::to_owned) };
        self.tell(store, message, effects)
    }

    /// Launches a pipeline; its lead is shown once the run is there.
    pub fn launch_team(&mut self, store: &Store, id: &str, task: &str, account: Option<&str>, effects: &mut Effects) -> bool {
        let sent = self.launch_from_page(store, id, task, account, effects);
        if sent {
            self.launching = Some(id.to_owned());
        }
        sent
    }

    /// Answers the go a step waits for (`go` false: not this time), with what to tell it.
    pub fn approve_member(&mut self, store: &Store, run: &str, member: &str, words: &str, go: bool, effects: &mut Effects) -> bool {
        let words = Some(words.trim().to_owned()).filter(|words| !words.is_empty());
        let message = ClientMessage::ApproveTeamMember { run_id: run.to_owned(), member_id: member.to_owned(), go: (!go).then_some(false), words };
        self.tell(store, message, effects)
    }

    /// Asks an agent, in a session of its own, to write or change a pipeline ("" for a new one), or to make an automation
    /// ([`NEW_AUTOMATION`]). False when it is at it already, or the server is away.
    pub fn describe_team(&mut self, store: &Store, team: &str, request: &str, mut options: SessionOptions, effects: &mut Effects) -> bool {
        if self.writers.get(team).is_some_and(|writer| writer.step == Step::Writing) {
            return false;
        }
        options.extras.background = Some(background_of(team));
        if !self.tell(store, ClientMessage::Create { options: Box::new(options), machine: None }, effects) {
            return false;
        }
        let writer = TeamWriter {
            session_id: None,
            request: request.to_owned(),
            step: Step::Writing,
            known_teams: match background_of(team) {
                Background::Automation => self.automations.triggers.iter().map(|each| each.id.clone()).collect(),
                Background::Dashboard => self.dashboards.iter().map(|each| each.id.clone()).collect(),
                _ => self.pipelines.teams.iter().map(|each| each.id.clone()).collect(),
            },
            made: None,
            known_sessions: store.sessions().iter().map(|session| session.id.clone()).collect(),
            busy: false,
            changed: false,
        };
        self.writers.insert(team.to_owned(), writer);
        effects.changed(Change::Writer(team.to_owned()));
        true
    }

    /// Forgets what was asked and has no session: it could not start, or the user refused its folder.
    pub fn give_up_writing(&mut self, effects: &mut Effects) {
        self.drop_writers(|writer| writer.step == Step::Writing && writer.session_id.is_none(), effects);
    }

    fn drop_writers(&mut self, gone: impl Fn(&TeamWriter) -> bool, effects: &mut Effects) {
        self.writers.retain(|team, writer| {
            let gone = gone(writer);
            if gone {
                effects.changed(Change::Writer(team.clone()));
            }
            !gone
        });
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Teams { state } => self.heard_pipelines(state, effects),
            Message::TeamError { error } => {
                if let Some(team) = self.launching.take() {
                    effects.changed(Change::LaunchRefused(team));
                }
                self.team_error = Some(error.clone());
                effects.changed(Change::Pipelines);
            }
            Message::Triggers { state } => {
                for id in self.trigger_saves.heard(trigger_inputs(&self.automations), trigger_inputs(state)) {
                    effects.changed(Change::TriggerRewritten(id));
                }
                for id in self.trigger_saves.lost(trigger_inputs(state)) {
                    let name = state.triggers.iter().find(|each| each.id == id).map(|each| each.input.name.as_str());
                    not_saved(name.unwrap_or_default(), effects);
                    effects.changed(Change::TriggerRewritten(id));
                }
                self.automations.clone_from(state);
                effects.changed(Change::Automations);
            }
            Message::TriggerError { error } => {
                self.trigger_error = Some(error.clone());
                effects.changed(Change::Automations);
            }
            Message::Automata { state } => {
                self.automata.clone_from(state);
                effects.changed(Change::Automata);
            }
            Message::AutomatonLog { run_id, events, truncated } => {
                self.logs.insert(run_id.clone(), RunLog { events: events.clone(), truncated: *truncated });
                effects.changed(Change::RunLog(run_id.clone()));
            }
            // a run's events only count once its thread was read: they follow it
            Message::AutomatonEvents { run_id, events } => {
                if self.logs.get_mut(run_id).is_some_and(|log| append_run_events(log, events, MAX_RUN_EVENTS)) {
                    effects.changed(Change::RunLog(run_id.clone()));
                }
            }
            Message::Agents { agents } => {
                self.agents.clone_from(agents);
                effects.changed(Change::Agents);
            }
            Message::AgentRoles { cwd, roles } => {
                self.roles = (cwd.clone(), roles.clone());
                effects.changed(Change::Roles);
            }
            Message::Log { session_id, events, before: None, .. } => self.read_agent(session_id, events, effects),
            Message::Session { session } if session.machine.is_none() => self.follow(session, effects),
            Message::Preferences { preferences, .. } => self.heard_dashboards(preferences.dashboards.as_deref()),
            Message::Forgotten { session_id } => self.drop_writers(|writer| writer.session_id.as_ref() == Some(session_id), effects),
            Message::Toast { kind: LogLevel::Error, machine: None, .. } => self.give_up_writing(effects),
            Message::Hello { sessions, preferences, .. } => {
                self.heard_dashboards(preferences.as_ref().and_then(|preferences| preferences.dashboards.as_deref()));
                self.reconnected(sessions, effects);
            }
            _ => {}
        }
    }

    fn heard_dashboards(&mut self, next: Option<&[Dashboard]>) {
        let next = next.unwrap_or_default();
        for each in next.iter().filter(|each| !self.dashboards.contains(each)) {
            if let Some(writer) = self.writers.get_mut(&dashboard_key(&each.id)) {
                writer.changed = true;
            }
        }
        self.dashboards = next.to_vec();
    }

    fn heard_pipelines(&mut self, state: &TeamsState, effects: &mut Effects) {
        for id in self.team_saves.heard(team_inputs(&self.pipelines), team_inputs(state)) {
            if let Some(writer) = self.writers.get_mut(&id).filter(|writer| writer.step == Step::Writing) {
                writer.changed = true;
            }
            effects.changed(Change::Rewritten(id));
        }
        for id in self.team_saves.lost(team_inputs(state)) {
            let name = state.teams.iter().find(|each| each.id == id).map(|each| each.input.name.as_str());
            not_saved(name.unwrap_or_default(), effects);
            effects.changed(Change::Rewritten(id));
        }
        let known: HashSet<&str> = self.pipelines.runs.iter().map(|run| run.id.as_str()).collect();
        let team = self.launching.as_deref();
        let launched = state.runs.iter().find(|run| team == Some(run.team_id.as_str()) && !known.contains(run.id.as_str()));
        if let Some(run) = launched {
            if let Some(lead) = run.lead_session_id.as_ref().filter(|_| run.ended != Some(true)) {
                effects.changed(Change::Launched(lead.clone()));
            }
            self.launching = None;
        }
        self.pipelines.clone_from(state);
        effects.changed(Change::Pipelines);
    }

    /// News of a session: the one of a writer moves it, and ends it with its turn.
    fn follow(&mut self, session: &Session, effects: &mut Effects) {
        let new = session.hidden && session.trigger.is_none() && session.team.is_none() && session.spawned_by.is_none();
        let known = |writer: &TeamWriter| writer.session_id.as_ref() == Some(&session.id);
        let claimed = self.writers.values().any(known);
        let found = self.writers.iter_mut().find(|(_, writer)| {
            writer.step == Step::Writing && if claimed { known(writer) } else { new && writer.session_id.is_none() && !writer.known_sessions.contains(&session.id) }
        });
        let Some((team, writer)) = found else { return };
        writer.session_id = Some(session.id.clone());
        let end = writer_end(writer.busy, session);
        writer.busy = busy(session);
        let Some(end) = end else {
            effects.changed(Change::Writer(team.clone()));
            return;
        };
        if team == NEW_AGENT {
            if end == Step::Failed {
                writer.step = Step::Failed;
                effects.changed(Change::Notice(NoticeKind::Error, t().teams.agents.describe.failed.to_owned()));
            } else {
                effects.send.push(json!(ClientMessage::Log { session_id: session.id.clone(), after: 0, before: None }));
            }
            effects.changed(Change::Writer(team.clone()));
            return;
        }
        let (pipeline, automation) = (&t().teams.describe, &t().automata.board.describe);
        let (made, failed, unchanged) = match team.as_str() {
            NEW_AUTOMATION => {
                let made = self.automations.triggers.iter().find(|each| !writer.known_teams.contains(&each.id));
                (made.map(|made| (automation.created)(&made.input.name)), automation.failed, automation.unchanged)
            }
            key if key.starts_with(NEW_DASHBOARD) => {
                let (words, new) = (&t().mods.dashboards, key == NEW_DASHBOARD);
                let is_made = |each: &&Dashboard| if new { !writer.known_teams.contains(&each.id) } else { writer.changed && dashboard_key(&each.id) == key };
                let made = self.dashboards.iter().find(is_made);
                let said = if new { words.created } else { words.updated };
                writer.made = made.map(|made| made.id.clone());
                (made.map(|made| said(&made.name)), words.failed, words.unchanged)
            }
            _ => {
                let said = if team.is_empty() { pipeline.created } else { pipeline.updated };
                (written_team(team, writer, &self.pipelines.teams).map(|made| said(&made.input.name)), pipeline.failed, pipeline.unchanged)
            }
        };
        let (step, kind, text) = match (end, made) {
            (Step::Failed, _) => (Step::Failed, NoticeKind::Error, failed.to_owned()),
            (_, Some(made)) => (Step::Done, NoticeKind::Success, made),
            (_, None) => (Step::Unchanged, NoticeKind::Info, unchanged.to_owned()),
        };
        writer.step = step;
        effects.changed(Change::Writer(team.clone()));
        effects.changed(Change::Notice(kind, text));
    }

    /// The whole answer of the session that writes up an agent: what it ends with is the agent.
    fn read_agent(&mut self, session: &str, events: &[Logged], effects: &mut Effects) {
        let Some(writer) = self.writers.get_mut(NEW_AGENT).filter(|writer| writer.step == Step::Writing && !writer.busy && writer.session_id.as_deref() == Some(session)) else {
            return;
        };
        if events.is_empty() {
            return;
        }
        let words = &t().teams.agents.describe;
        let written = written_agent(last_said(events));
        writer.step = if written.is_some() { Step::Done } else { Step::Unchanged };
        let notice = match &written {
            Some(agent) => Change::Notice(NoticeKind::Success, (words.created)(&agent.name)),
            None => Change::Notice(NoticeKind::Info, words.unchanged.to_owned()),
        };
        effects.changed(Change::Writer(NEW_AGENT.to_owned()));
        effects.changed(notice);
        if written.is_some() {
            self.written_agent = written;
            effects.changed(Change::AgentWritten);
        }
    }

    /// Everything is said again: what ended or never started while the server was away is closed here.
    fn reconnected(&mut self, sessions: &[Session], effects: &mut Effects) {
        // a launch asked before the cut must not take the window somewhere later
        self.launching = None;
        (self.team_saves.cut, self.trigger_saves.cut) = (true, true);
        for session in sessions {
            self.follow(session, effects);
        }
        self.give_up_writing(effects);
        let there = |id: &String| sessions.iter().any(|session| &session.id == id);
        self.drop_writers(|writer| writer.session_id.as_ref().is_some_and(|id| !there(id)), effects);
    }
}
