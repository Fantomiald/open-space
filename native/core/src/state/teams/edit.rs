//! What the editor does to a pipeline being written (`src/state/teams.ts`): each change gives a new one. Where the
//! cards go and which links may be made are the drawing's rules, in [`graph`].

use std::collections::HashSet;

use serde::Serialize;
use serde::de::DeserializeOwned;

use super::agents::free_agent_name;
use super::graph::{self, LEAD, NODE_WIDTH, Refusal, START};
use crate::protocol::{Finish, PermissionMode, PullRequestEvent, Script, SpawnedPolicy, TeamInput, TeamLead, TeamMember, TeamSpot, TeamWait};
use crate::rules::scripts::DEFAULT_SCRIPT_MINUTES;
use crate::rules::teams::{is_downstream, members_without, new_member_id};

const COLUMN: f64 = 380.0;
const ROW: f64 = 110.0;

/// A pipeline as the drawing reads it, the draft being edited included: the two are written alike.
pub fn shape<T: DeserializeOwned + Default>(of: &impl Serialize) -> T {
    serde_json::to_value(of).and_then(serde_json::from_value).unwrap_or_default()
}

fn flow_spots(team: &TeamInput) -> impl Fn(&str) -> TeamSpot {
    let spots = graph::flow_spots(&shape(team));
    move |id| spots.get(id).map_or_else(TeamSpot::default, |&[x, y]| TeamSpot { x: x.into(), y: y.into() })
}

/// The same pipeline with this done to one of its steps.
fn changed(team: &TeamInput, id: &str, change: impl Fn(&mut TeamMember)) -> TeamInput {
    let mut next = team.clone();
    next.members.iter_mut().filter(|member| member.id == id).for_each(change);
    next
}

fn step(team: &TeamInput, name: &str) -> TeamMember {
    let taken: Vec<String> = team.members.iter().map(|member| member.id.clone()).collect();
    TeamMember { id: new_member_id(&taken), name: name.to_owned(), ..TeamMember::default() }
}

pub fn new_member(team: &TeamInput, name: &str) -> TeamMember {
    TeamMember { finish: Some(Finish::Verdict), ..step(team, name) }
}

pub fn new_script_step(team: &TeamInput, name: &str) -> TeamMember {
    TeamMember { script: Some(Script { minutes: DEFAULT_SCRIPT_MINUTES, ..Script::default() }), ..step(team, name) }
}

/// A name nobody of the pipeline has, numbered when the one wanted is taken.
pub fn free_name(team: &TeamInput, wanted: &str) -> String {
    let used = std::iter::once(&team.lead.name).chain(team.members.iter().map(|member| &member.name));
    free_agent_name(used.map(String::as_str), wanted)
}

/// The pipeline with an agent of the library in it, and the step it is.
pub fn with_agent(team: &TeamInput, agent: &str, name: &str) -> (TeamInput, String) {
    let member = TeamMember { agent: Some(agent.to_owned()), ..new_member(team, &free_name(team, name)) };
    let id = member.id.clone();
    let mut next = team.clone();
    next.members.push(member);
    (next, id)
}

pub fn new_team_input(cwd: &str, model: &str, permission_mode: PermissionMode) -> TeamInput {
    let lead = TeamLead { model: model.to_owned(), ..TeamLead::default() };
    TeamInput { cwd: cwd.to_owned(), permission_mode, spawned: Some(SpawnedPolicy::Close), lead, ..TeamInput::default() }
}

pub fn without_member(team: &TeamInput, id: &str) -> TeamInput {
    TeamInput { members: members_without(&team.members, &HashSet::from([id.to_owned()])), ..team.clone() }
}

pub fn toggle_after(team: &TeamInput, id: &str, other: &str) -> TeamInput {
    changed(team, id, |member| {
        if member.after.iter().any(|each| each == other) {
            member.after.retain(|each| each != other);
        } else {
            member.after.push(other.to_owned());
        }
    })
}

/// `id` is `other`, or waits for it, directly or not.
pub fn waits_on(team: &TeamInput, id: &str, other: &str) -> bool {
    id == other || is_downstream(&team.members, other, id)
}

/// Why an OK link, or a KO link, cannot be made from one step to another.
pub fn link_refusal(team: &TeamInput, from: &str, to: &str, ko: bool) -> Option<Refusal> {
    graph::refusal(&shape(team), from, to, ko)
}

pub fn link_after(team: &TeamInput, from: &str, to: &str) -> Option<TeamInput> {
    if link_refusal(team, from, to, false).is_some() {
        return None;
    }
    Some(if from == START { changed(team, to, |member| member.after.clear()) } else { toggle_after(team, to, from) })
}

pub fn link_ko(team: &TeamInput, from: &str, to: &str) -> Option<TeamInput> {
    if link_refusal(team, from, to, true).is_some() {
        return None;
    }
    let next = changed(team, to, |member| member.after_ko.get_or_insert_default().push(from.to_owned()));
    // the link says where the KO goes: the choice made before no longer does
    Some(changed(&next, from, |member| member.on_ko = None))
}

pub fn unlink_ko(team: &TeamInput, from: &str, to: &str) -> TeamInput {
    changed(team, to, |member| {
        member.after_ko.get_or_insert_default().retain(|each| each != from);
        member.after_ko.take_if(|left| left.is_empty());
    })
}

/// The KO of a step given to another one, in one change.
pub fn move_ko(team: &TeamInput, from: &str, old: Option<&str>, to: &str) -> Option<TeamInput> {
    match old {
        Some(old) => link_ko(&unlink_ko(team, from, old), from, to),
        None => link_ko(team, from, to),
    }
}

/// The pipeline with this step added after another, or after the launch.
pub fn add_after(team: &TeamInput, from: &str, member: TeamMember) -> TeamInput {
    let mut member = TeamMember { after: if from == START { Vec::new() } else { vec![from.to_owned()] }, ..member };
    if team.members.iter().any(|each| each.spot.is_some()) {
        let at = flow_spots(team);
        let taken: Vec<TeamSpot> = team.members.iter().map(|each| at(&each.id)).collect();
        let source = at(from);
        let mut spot = TeamSpot { x: source.x + COLUMN, y: source.y };
        while taken.iter().any(|each| (each.x - spot.x).abs() < f64::from(NODE_WIDTH) && (each.y - spot.y).abs() < ROW) {
            spot.y += ROW;
        }
        member.spot = Some(spot);
    }
    let mut next = team.clone();
    next.members.push(member);
    next
}

/// The pipeline with this step put on the link from one step (or the launch) to another.
pub fn insert_between(team: &TeamInput, from: &str, to: &str, member: TeamMember) -> TeamInput {
    if !team.members.iter().any(|each| each.id == to) {
        return team.clone();
    }
    let mut member = TeamMember { after: if from == START { Vec::new() } else { vec![from.to_owned()] }, ..member };
    let mut next = changed(team, to, |each| {
        if from == START {
            each.after = vec![member.id.clone()];
        } else {
            each.after.iter_mut().filter(|other| *other == from).for_each(|other| other.clone_from(&member.id));
        }
    });
    // placed by hand: what stands from there on moves right to make room
    if team.members.iter().any(|each| each.spot.is_some()) {
        let at = flow_spots(team);
        let room = at(to);
        for each in &mut next.members {
            let spot = at(&each.id);
            each.spot = Some(if spot.x >= room.x { TeamSpot { x: spot.x + COLUMN, y: spot.y } } else { spot });
        }
        next.start = next.start.or_else(|| Some(at(START)));
        next.lead.spot = next.lead.spot.or_else(|| Some(at(LEAD)));
        member.spot = Some(room);
    }
    next.members.push(member);
    next
}

pub fn with_wait(team: &TeamInput, id: &str, wait: Option<TeamWait>) -> TeamInput {
    changed(team, id, |member| member.wait.clone_from(&wait))
}

/// A wait just chosen ("you", "lead", "delay" or "pullRequest"), with what it starts from.
pub fn new_wait(team: &TeamInput, id: &str, kind: &str) -> TeamWait {
    match kind {
        "delay" => TeamWait::Delay { minutes: 60, label: None },
        "lead" => TeamWait::Lead { label: None },
        "pullRequest" => {
            // a script links no pull request
            let agents = || team.members.iter().filter(|each| each.script.is_none());
            let own = team.members.iter().find(|each| each.id == id);
            let before = own.and_then(|own| own.after.iter().find(|other| agents().any(|each| &each.id == *other)));
            let other = || agents().find(|each| each.id != id && is_downstream(&team.members, &each.id, id)).map(|each| &each.id);
            let from = before.or_else(other).cloned().unwrap_or_default();
            TeamWait::PullRequest { event: PullRequestEvent::Merged, from, all: None, repo: None, label: None }
        }
        _ => TeamWait::You { label: None },
    }
}

/// A card put somewhere in the column of a run seen upright.
pub fn place_upright(team: &TeamInput, id: &str, spot: TeamSpot) -> TeamInput {
    match id {
        START => TeamInput { upright_start: Some(spot), ..team.clone() },
        LEAD => TeamInput { lead: TeamLead { upright_spot: Some(spot), ..team.lead.clone() }, ..team.clone() },
        _ => changed(team, id, |member| member.upright_spot = Some(spot.clone())),
    }
}

/// A card put somewhere: the others are kept where they were.
pub fn place_member(team: &TeamInput, id: &str, spot: TeamSpot) -> TeamInput {
    let at = flow_spots(team);
    let mut next = team.clone();
    next.start = next.start.or_else(|| Some(at(START)));
    next.lead.spot = next.lead.spot.or_else(|| Some(at(LEAD)));
    for member in &mut next.members {
        member.spot = member.spot.take().or_else(|| Some(at(&member.id)));
    }
    match id {
        START => next.start = Some(spot),
        LEAD => next.lead.spot = Some(spot),
        _ => next.members.iter_mut().filter(|member| member.id == id).for_each(|member| member.spot = Some(spot.clone())),
    }
    next
}
