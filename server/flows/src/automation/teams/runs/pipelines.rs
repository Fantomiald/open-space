//! The saved pipelines: what a launch is made from.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use serde_json::Value;
use shared::automation::teams::{MAX_TEAMS, members_without, parse_team_input};
use shared::lists::js;
use shared::types::{MemberStep, Num, Team, TeamError, TeamMember};

use crate::automation::teams::{Run, Teams};

/// A new id of a pipeline or a run: 16 hex characters.
pub(super) fn new_id() -> String {
    let mut bytes = [0; 8];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).expect("the system gives random bytes");
    format!("{:016x}", u64::from_le_bytes(bytes))
}

impl Teams {
    pub async fn save(self: &Rc<Self>, id: Option<&str>, raw: &Value) -> Result<Team, TeamError> {
        let mut input = parse_team_input(raw)?;
        let cwd = self.host.allowed_folder(&input.cwd).ok_or(TeamError::Folder)?;
        // a member's own folder is checked like the team's; the team's own is not repeated
        for member in &mut input.members {
            let own = match &member.cwd {
                Some(given) => self.host.allowed_folder(given).ok_or(TeamError::Folder)?,
                None => cwd.clone(),
            };
            member.cwd = Some(own).filter(|own| *own != cwd);
        }
        input.cwd = cwd;
        // "" is the default account picked: nothing is stored for it
        let picked = |account: Option<String>| account.filter(|account| !account.is_empty());
        let Some(id) = id else {
            input.account = picked(input.account);
            if self.teams.borrow().len() >= MAX_TEAMS {
                return Err(TeamError::TooMany);
            }
            let team = Team { input, id: new_id(), created_at: Num(self.host.now() as f64) };
            self.teams.borrow_mut().push(team.clone());
            self.store();
            return Ok(team);
        };
        let team = {
            let mut teams = self.teams.borrow_mut();
            let held = teams.iter_mut().find(|team| team.id == id).ok_or(TeamError::Unknown)?;
            // what the new one leaves out stays, as the spread of the old server keeps it
            input.start = input.start.or_else(|| held.input.start.take());
            input.upright_start = input.upright_start.or_else(|| held.input.upright_start.take());
            input.account = picked(input.account.or_else(|| held.input.account.take()));
            input.spawned = input.spawned.or_else(|| held.input.spawned.take());
            held.input = input;
            held.clone()
        };
        let changed: Vec<Run> = self.live_runs(id).into_iter().filter(|run| drop_removed(run, &team)).collect();
        for run in &changed {
            self.advance(run.clone()).await;
        }
        if changed.is_empty() {
            self.store();
        }
        Ok(team)
    }

    /// Closes what still runs of this pipeline, then forgets it; the sessions to put to rest.
    pub fn remove(&self, id: &str) -> Vec<String> {
        if self.get(id).is_none() {
            return Vec::new();
        }
        let resting = self.live_runs(id).iter().flat_map(|run| self.close(run)).collect();
        self.teams.borrow_mut().retain(|team| team.id != id);
        self.store();
        resting
    }

    /// The agents that moved, by their old id.
    pub fn relink_agents(&self, ids: &HashMap<String, String>) {
        let mut changed = false;
        for member in self.teams.borrow_mut().iter_mut().flat_map(|team| &mut team.input.members) {
            let recruited = member.recruit.as_mut().map(|recruit| &mut recruit.agent);
            for agent in [Some(&mut member.agent), recruited].into_iter().flatten() {
                if let Some(id) = agent.as_ref().and_then(|agent| ids.get(agent)) {
                    *agent = Some(id.clone());
                    changed = true;
                }
            }
        }
        if changed {
            self.store();
        }
    }

    /// The agents that were renamed, by id: the old name and the new one. A member named after its agent follows.
    pub fn rename_agents(&self, renamed: &HashMap<String, (String, String)>) {
        let mut changed = false;
        for team in self.teams.borrow_mut().iter_mut() {
            for index in 0..team.input.members.len() {
                let member = &team.input.members[index];
                let Some((from, to)) = member.agent.as_ref().and_then(|agent| renamed.get(agent)) else { continue };
                if base_name(&member.name) != from {
                    continue;
                }
                let others = team.input.members.iter().enumerate().filter(|(other, _)| *other != index).map(|(_, member)| &member.name);
                let taken: HashSet<String> = std::iter::once(&team.input.lead.name).chain(others).map(|name| name.to_lowercase()).collect();
                let mut next = to.clone();
                let mut count = 2;
                while taken.contains(&next.to_lowercase()) {
                    next = format!("{to} {count}");
                    count += 1;
                }
                team.input.members[index].name = js::head(&next, 40);
                changed = true;
            }
        }
        if changed {
            self.store();
        }
    }
}

/// `name.replace(/ \d+$/, '')`.
fn base_name(name: &str) -> &str {
    match name.trim_end_matches(|c: char| c.is_ascii_digit()).strip_suffix(' ') {
        Some(base) if !name.ends_with(' ') => base,
        _ => name,
    }
}

/// Takes out of a run those who had not started and are no longer in its pipeline, not those added since its launch;
/// whether any was.
fn drop_removed(run: &Run, team: &Team) -> bool {
    let mut run = run.borrow_mut();
    let run = &mut *run;
    let Some(crew) = &mut run.crew else { return false };
    let added = |id: &str| crew.members.iter().any(|each| each.id == id && each.recruited_by.is_some());
    let kept = |id: &str| added(id) || team.input.members.iter().any(|each: &TeamMember| each.id == id);
    let gone: HashSet<String> = (run.members.iter())
        .filter(|member| matches!(member.step, MemberStep::Waiting | MemberStep::Ready) && !kept(&member.member_id))
        .map(|member| member.member_id.clone())
        .collect();
    if gone.is_empty() {
        return false;
    }
    run.members.retain(|member| !gone.contains(&member.member_id));
    crew.members = members_without(&crew.members, &gone);
    true
}
