//! The pipeline being edited: its draft, the steps back, and how it saves itself (`TeamDetail` of
//! `src/command/TeamsDialog.tsx`, `src/command/TeamFlow.tsx`).

use rune::Tx;
use snowkite_core::protocol::{PermissionMode, TeamInput, TeamMember, TeamSpot};
use snowkite_core::rules::folders::default_folder;
use snowkite_core::rules::teams::{MAX_MEMBERS, TeamError, places_taken};
use snowkite_core::state::teams::edit;
use snowkite_core::state::teams::{NotSaved, Teams};
use snowkite_core::state::{Effects, State};
use snowkite_core::words::t;

use crate::kit::autosave::{Autosave, Saving, Status};
use crate::kit::undo::Undo;

/// The id of the pipeline that is not created yet.
pub const NEW: &str = "new";

pub struct Draft {
    /// none until it is created
    pub id: Option<String>,
    pub input: TeamInput,
    pub undo: Undo<TeamInput>,
    pub save: Autosave<TeamInput>,
    /// what `input` was read at: a save made elsewhere since moves it
    pub revision: u32,
    /// why the last change was not taken, or why it cannot be created
    pub problem: Option<String>,
}

impl Draft {
    pub fn of(teams: &Teams, id: &str) -> Option<Self> {
        let input = teams.pipelines().teams.iter().find(|team| team.id == id)?.input.clone();
        Some(Self { id: Some(id.to_owned()), save: Autosave::new(input.clone()), input, undo: Undo::default(), revision: teams.revision(id), problem: None })
    }

    pub fn blank(state: &State) -> Self {
        let preferences = state.store.preferences().cloned().unwrap_or_default();
        let folder = default_folder(&state.store.home(None).roots, preferences.default_folder.as_deref().unwrap_or_default());
        let mode = preferences.permission_mode.unwrap_or(PermissionMode::Auto);
        let input = edit::new_team_input(folder, mode);
        Self { id: None, save: Autosave::new(input.clone()), input, undo: Undo::default(), revision: 0, problem: None }
    }

    /// False when there is no room for one more step.
    pub fn change(&mut self, next: TeamInput, field: Option<&str>, tx: &mut Tx) -> bool {
        if places_taken(&next.members) > MAX_MEMBERS.max(places_taken(&self.input.members)) {
            self.problem = Some(t().teams.errors.too_many.to_owned());
            return false;
        }
        self.undo.change(&mut self.input, next, field, tx.clock());
        self.changed(tx);
        true
    }

    pub fn step(&mut self, back: bool, tx: &mut Tx) -> bool {
        let moved = if back { self.undo.undo(&mut self.input) } else { self.undo.redo(&mut self.input) };
        if moved {
            self.changed(tx);
        }
        moved
    }

    fn changed(&mut self, tx: &mut Tx) {
        self.problem = None;
        if self.id.is_some() {
            self.save.changed(&self.input, tx);
        }
    }

    /// The server holds another one, saved elsewhere: it is shown, a step back gives this one again. True when what was
    /// changed here was not saved.
    pub fn follow(&mut self, teams: &Teams, tx: &mut Tx) -> bool {
        let Some(id) = &self.id else { return false };
        let revision = teams.revision(id);
        let Some(team) = teams.pipelines().teams.iter().find(|team| team.id == *id).filter(|_| self.revision != revision) else { return false };
        let unsaved = *self.save.status() != Status::Saved;
        self.revision = revision;
        self.undo.change(&mut self.input, team.input.clone(), None, tx.clock());
        self.save.start(team.input.clone());
        self.problem = None;
        unsaved
    }

    /// Sends what waits, when its time has come or `now`. `heard`: the pipelines of this connection are known, without
    /// which what was saved elsewhere meanwhile would be written over. The answer: whether what is shown changed.
    pub fn send(&mut self, state: &mut State, heard: bool, now: bool, effects: &mut Effects, tx: &mut Tx) -> bool {
        let Self { id: Some(id), input, save, revision, .. } = self else { return false };
        let send = |input: &TeamInput| {
            let answer = if heard { saved(state, Some(id), *revision, input, effects) } else { Err(NotSaved::NoServer) };
            match answer {
                Ok(()) => Saving::Sent,
                // the server's one is on its way here: `follow` tells it
                Err(NotSaved::Elsewhere) => Saving::Sent,
                Err(NotSaved::NoServer) => Saving::Away(t().teams.no_server.to_owned()),
                Err(why) => Saving::Refused(said(&why)),
            }
        };
        if now { !save.flush(input, tx, send) } else { save.poll(input, tx, send) }
    }

    /// Asks the server for this new pipeline. False when it cannot be made as it is: `problem` says why.
    pub fn create(&mut self, state: &mut State, effects: &mut Effects) -> bool {
        self.problem = saved(state, None, 0, &self.input, effects).err().map(|why| said(&why));
        self.problem.is_none()
    }
}

fn saved(state: &mut State, id: Option<&str>, revision: u32, input: &TeamInput, effects: &mut Effects) -> Result<(), NotSaved> {
    let (answer, told) = state.edit(|state, effects| state.teams.save_team(&state.store, id, revision, input, effects));
    effects.changes.extend(told.changes);
    effects.send.extend(told.send);
    answer
}

fn said(why: &NotSaved) -> String {
    match why {
        NotSaved::Pipeline(error) => error_words(*error).to_owned(),
        _ => t().teams.no_server.to_owned(),
    }
}

pub fn error_words(error: TeamError) -> &'static str {
    let words = &t().teams.errors;
    match error {
        TeamError::Invalid => words.invalid,
        TeamError::Name => words.name,
        TeamError::Folder => words.folder,
        TeamError::Lead => words.lead,
        TeamError::Member => words.member,
        TeamError::After => words.after,
        TeamError::Cycle => words.cycle,
        TeamError::Model => words.model,
        TeamError::Effort => words.effort,
        TeamError::Mode => words.mode,
        TeamError::Command => words.command,
        TeamError::TooMany => words.too_many,
        TeamError::Role => words.role,
        TeamError::Rules => words.rules,
        TeamError::Restrict => words.restrict,
        TeamError::Script => words.script,
    }
}

/// The same pipeline with this done to one of its steps.
pub fn with_member(team: &TeamInput, id: &str, change: impl FnOnce(&mut TeamMember)) -> TeamInput {
    let mut next = team.clone();
    if let Some(member) = next.members.iter_mut().find(|member| member.id == id) {
        change(member);
    }
    next
}

/// The pipeline without these links (`graph::Link::id`).
pub fn unlink<'a>(team: &TeamInput, ids: impl IntoIterator<Item = &'a str>) -> TeamInput {
    ids.into_iter().fold(team.clone(), |team, id| match id.strip_prefix("ko:") {
        Some(pair) => pair.split_once('>').map_or(team.clone(), |(from, to)| edit::unlink_ko(&team, from, to)),
        None => id.split_once('>').map_or(team.clone(), |(from, to)| with_member(&team, to, |member| member.after.retain(|other| other != from))),
    })
}

/// A copy of a step, with its links, and its id.
pub fn duplicated(team: &TeamInput, id: &str) -> Option<(TeamInput, String)> {
    let source = team.members.iter().find(|member| member.id == id)?;
    let fresh = edit::new_member(team, &edit::free_name(team, &source.name));
    let mut copy = TeamMember { id: fresh.id.clone(), name: fresh.name, ..source.clone() };
    copy.spot = source.spot.as_ref().map(|spot| TeamSpot { x: spot.x + 40.0, y: spot.y + 100.0 });
    let mut next = team.clone();
    next.members.push(copy);
    Some((next, fresh.id))
}

/// Where a step is added: after one (`from`, the launch included), on the link between two, beside one, or at a place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AddAt {
    pub from: Option<String>,
    pub to: Option<String>,
    /// the step it works at the same time as
    pub beside: Option<String>,
    pub spot: Option<[f32; 2]>,
}

impl AddAt {
    pub fn after(from: &str) -> Self {
        Self { from: Some(from.to_owned()), ..Self::default() }
    }

    pub fn between(from: &str, to: &str) -> Self {
        Self { from: Some(from.to_owned()), to: Some(to.to_owned()), ..Self::default() }
    }

    pub fn beside(step: &str) -> Self {
        Self { beside: Some(step.to_owned()), ..Self::default() }
    }

    pub fn put(&self, team: &TeamInput, mut member: TeamMember) -> TeamInput {
        if let Some(beside) = &self.beside {
            return edit::add_beside(team, beside, member);
        }
        match (&self.from, &self.to) {
            (Some(from), Some(to)) => edit::insert_between(team, from, to, member),
            (Some(from), None) => edit::add_after(team, from, member),
            _ => {
                if let Some([x, y]) = self.spot {
                    member.spot = Some(spot([x, y]));
                }
                let mut next = team.clone();
                next.members.push(member);
                next
            }
        }
    }
}

pub fn spot([x, y]: [f32; 2]) -> TeamSpot {
    TeamSpot { x: x.round().into(), y: y.round().into() }
}

/// The step a link let go in the void makes, under the pointer, and its id.
pub fn dropped(team: &TeamInput, from: &str, ko: bool, [x, y]: [f32; 2]) -> (TeamInput, String) {
    let name = (t().teams.new_agent)((team.members.len() + 1) as f64);
    let mut member = edit::new_member(team, &name);
    member.spot = Some(spot([x, y - 28.0]));
    let id = member.id.clone();
    let mut added = team.clone();
    added.members.push(member);
    let linked = if ko { edit::link_ko(&added, from, &id) } else { edit::link_after(&added, from, &id) };
    (linked.unwrap_or(added), id)
}
