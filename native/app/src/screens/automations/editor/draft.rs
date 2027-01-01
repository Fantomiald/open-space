//! The automation being edited: its draft, how it saves itself, and what is kept of it while it is not saved
//! (`TriggerForm` of `src/command/AutomataDialog.tsx`).

use std::collections::HashSet;

use rune::Tx;
use serde_json::json;
use snowkite_core::protocol::{PermissionMode, RunPlace, TriggerInput, TriggerKind, WorkerSignIn};
use snowkite_core::rules::folders::default_folder;
use snowkite_core::rules::providers::{agent_clis, new_session_provider};
use snowkite_core::rules::triggers::{default_trigger, parse_trigger_input};
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::state::teams::{NotSaved, Teams};
use snowkite_core::state::{Effects, State};
use snowkite_core::words::t;

use crate::kit::autosave::{Autosave, Saving, Status};

/// The key of the draft of an automation that is not created yet.
pub const NEW: &str = "";

/// A creation the server did not answer yet.
struct Asked {
    input: TriggerInput,
    /// those there were when it was asked: its own is a new one
    known: HashSet<String>,
    /// the connection was cut since: it may never have arrived
    cut: bool,
}

pub struct Draft {
    /// none until it is created
    pub id: Option<String>,
    pub input: TriggerInput,
    save: Autosave<TriggerInput>,
    /// what the server holds, as far as this window knows
    held: TriggerInput,
    /// what `input` was read at: a save made elsewhere since moves it
    revision: u32,
    /// why it cannot be created
    pub problem: Option<String>,
    /// a save the server did not say back yet
    waits: bool,
    /// the server refused the last save
    refused: bool,
    asked: Option<Asked>,
}

/// The folder proposed where none is set.
pub fn proposed(state: &State) -> String {
    let chosen = state.store.preferences().and_then(|preferences| preferences.default_folder.as_deref()).unwrap_or_default();
    default_folder(&state.store.home(None).roots, chosen).to_owned()
}

/// What something new works on when nobody says: the user's own choice, else an agent that is ready.
fn usual_agent(state: &State) -> String {
    let home = state.store.home(None);
    let preferences = state.store.preferences().cloned().unwrap_or_default();
    let added = preferences.agents.as_deref().unwrap_or_default();
    let ready: Vec<String> = agent_clis(added).into_iter().filter(|cli| home.worker_status.get(cli) == Some(&WorkerSignIn::Ready) && agent_on(cli, &preferences)).collect();
    let claude = home.claude.as_ref().is_none_or(|claude| claude.found);
    new_session_provider(preferences.default_provider.as_deref(), added, preferences.provider_fallback_order.as_deref().unwrap_or_default(), &ready, claude)
}

/// What the server makes of an input: its texts trimmed, its numbers within bounds.
fn tidied(input: &TriggerInput) -> TriggerInput {
    parse_trigger_input(&json!(input), &default_trigger()).unwrap_or_else(|_| input.clone())
}

impl Draft {
    fn holding(id: Option<&str>, input: TriggerInput, revision: u32) -> Self {
        let save = Autosave::new(input.clone());
        Self { id: id.map(str::to_owned), held: input.clone(), input, save, revision, problem: None, waits: false, refused: false, asked: None }
    }

    pub fn of(teams: &Teams, id: &str) -> Option<Self> {
        let trigger = teams.automations().triggers.iter().find(|trigger| trigger.id == id)?;
        Some(Self::holding(Some(id), trigger.input.clone(), teams.trigger_revision(id)))
    }

    /// A new one, as proposed: on the agent the user works with, and as its template says when there is one.
    pub fn blank(state: &State, from: Option<&str>) -> Self {
        let preferences = state.store.preferences().cloned().unwrap_or_default();
        let agent = Some(usual_agent(state)).filter(|agent| agent != "claude");
        let mut input = TriggerInput { cwd: proposed(state), permission_mode: preferences.permission_mode.unwrap_or(PermissionMode::Auto), ..default_trigger() };
        if agent.is_some() {
            (input.provider, input.remote) = (agent, false);
        } else {
            input.model = preferences.model.unwrap_or_default();
        }
        if let Some(template) = from.and_then(|id| t().automata.board.templates.iter().find(|each| each.id == id)) {
            (input.name, input.prompt) = (template.name.to_owned(), template.prompt.to_owned());
            (input.kind, input.cron) = (if template.cron.is_empty() { TriggerKind::Webhook } else { TriggerKind::Cron }, template.cron.to_owned());
            input.run_in = (template.place == "worktree").then_some(RunPlace::Worktree);
        }
        Self::holding(None, input, 0)
    }

    pub fn change(&mut self, next: TriggerInput, tx: &mut Tx) {
        self.input = next;
        (self.problem, self.refused) = (None, false);
        if self.id.is_some() {
            self.save.changed(&self.input, tx);
        }
    }

    /// Where its saving stands. `error`: what the server said of the last save.
    pub fn status(&self, error: Option<&str>) -> Status {
        match error.filter(|_| self.refused) {
            Some(error) => Status::Blocked(error_words(error).to_owned()),
            None => self.save.status().clone(),
        }
    }

    pub fn just_saved(&self) -> bool {
        !self.refused && self.save.just_saved()
    }

    /// Nothing of it would be lost without it.
    pub fn is_saved(&self) -> bool {
        match self.id {
            Some(_) => !self.refused && *self.save.status() == Status::Saved,
            None => self.input == self.held,
        }
    }

    pub fn is_refused(&self) -> bool {
        self.refused
    }

    /// Saved, and said back by the server: it can go.
    pub fn is_done(&self) -> bool {
        self.is_saved() && !self.waits && self.asked.is_none()
    }

    /// The server refused something: what was sent last, if it had not said it back.
    pub fn refused(&mut self) {
        self.refused |= std::mem::take(&mut self.waits);
        self.asked = None;
    }

    /// The connection was cut: a creation on its way may never have arrived.
    pub fn cut(&mut self) {
        if let Some(asked) = &mut self.asked {
            asked.cut = true;
        }
    }

    /// Its creation is on its way.
    pub fn is_asked(&self) -> bool {
        self.asked.as_ref().is_some_and(|asked| !asked.cut)
    }

    /// Whether the automation asked for is there now, and whether the draft was changed since it was asked.
    pub fn created(&mut self, teams: &Teams) -> Option<bool> {
        let asked = self.asked.as_ref()?;
        let made = teams.automations().triggers.iter().any(|trigger| !asked.known.contains(&trigger.id) && trigger.input.name == tidied(&asked.input).name);
        if made {
            return Some(self.input != asked.input);
        }
        self.asked.take_if(|asked| asked.cut);
        None
    }

    /// The server said its automations again. An automation paused, or started again, somewhere else is no other version
    /// of what is edited here; a change of the rest is shown in place of the draft. `Some`: it was, with whether something
    /// changed here was not saved.
    pub fn follow(&mut self, teams: &Teams) -> Option<bool> {
        let id = self.id.as_deref()?;
        let held = &teams.automations().triggers.iter().find(|trigger| trigger.id == id)?.input;
        let revision = teams.trigger_revision(id);
        let moved = self.revision != revision;
        let same = TriggerInput { enabled: self.held.enabled, ..held.clone() } == self.held;
        let saved = self.is_saved();
        self.revision = revision;
        self.waits &= !same;
        if !moved || same {
            self.input.enabled = held.enabled;
            self.held.enabled = held.enabled;
            if saved {
                self.save.start(self.input.clone());
            }
            return None;
        }
        *self = Self::holding(Some(id), held.clone(), revision);
        Some(!saved)
    }

    /// Sends what waits, when its time has come or `now`. `heard`: the automations of this connection are known, without
    /// which what was saved elsewhere meanwhile would be written over. The answer: whether what is shown changed.
    pub fn send(&mut self, state: &mut State, heard: bool, now: bool, effects: &mut Effects, tx: &mut Tx) -> bool {
        let Self { id: Some(id), input, save, held, revision, waits, .. } = self else { return false };
        let send = |input: &TriggerInput| {
            let answer = if heard { saved(state, Some(id), *revision, input, effects) } else { Err(NotSaved::NoServer) };
            match answer {
                Ok(()) => {
                    (*held, *waits) = (tidied(input), true);
                    Saving::Sent
                }
                // the server's one is on its way here: `follow` tells it
                Err(NotSaved::Elsewhere) => Saving::Sent,
                Err(NotSaved::NoServer) => Saving::Away(t().settings.no_server.to_owned()),
                Err(why) => Saving::Refused(said(&why)),
            }
        };
        if now { !save.flush(input, tx, send) } else { save.poll(input, tx, send) }
    }

    /// Asks the server for this new automation, once.
    pub fn create(&mut self, state: &mut State, effects: &mut Effects) {
        if self.is_asked() {
            return;
        }
        let known = state.teams.automations().triggers.iter().map(|trigger| trigger.id.clone()).collect();
        self.problem = saved(state, None, 0, &self.input, effects).err().map(|why| said(&why));
        self.asked = self.problem.is_none().then(|| Asked { input: self.input.clone(), known, cut: false });
    }
}

fn saved(state: &mut State, id: Option<&str>, revision: u32, input: &TriggerInput, effects: &mut Effects) -> Result<(), NotSaved> {
    let (answer, told) = state.edit(|state, effects| state.teams.save_trigger(&state.store, id, revision, input, effects));
    effects.changes.extend(told.changes);
    effects.send.extend(told.send);
    answer
}

fn said(why: &NotSaved) -> String {
    match why {
        NotSaved::Trigger(error) => error_words(error.as_str()).to_owned(),
        _ => t().settings.no_server.to_owned(),
    }
}

/// What the page says of an error, the server's or this window's.
pub fn error_words(error: &str) -> &'static str {
    let words = &t().automata.triggers.errors;
    words.get(error).unwrap_or(words.invalid)
}
