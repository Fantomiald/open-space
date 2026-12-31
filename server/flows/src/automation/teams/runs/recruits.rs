//! The agents a member adds to the crew of its run (pipeline_recruit), once it has split the work: who may, how many, on
//! what, and who judges them. The saved pipeline never changes.

use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use shared::automation::teams::{MAX_MEMBER_NAME, MAX_MEMBERS, MAX_RECRUIT_KOS, MAX_TEAM_PROMPT, with_recruits};
use shared::lists::js;
use shared::types::{MemberStep, Num, OrEmpty, PermissionMode, PostKind, TeamMember, TeamPost, TeamRecruit, TeamRunAgent, TeamRunMember};

use super::VerdictError;
use super::launch::waiting;
use super::orders::member_of;
use super::pipelines::new_id;
use super::words::{defused, member_mut, note};
use crate::automation::teams::{Run, TeamPlan, Teams};
use crate::base::text;
use crate::i18n::st;

/// One part of the work, for one agent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lot {
    pub name: String,
    pub task: String,
    pub folders: Vec<String>,
    pub model: String,
}

/// The recruits whose work this member judges: its KO sends those it names back.
pub(crate) fn judged_by(plan: &TeamPlan, judge: &str) -> Vec<String> {
    let judged = |member: &&TeamMember| member.recruited_by.is_some() && member.after_ko.iter().flatten().any(|id| id == judge);
    plan.crew.members.iter().filter(judged).map(|member| member.id.clone()).collect()
}

/// Whether its KO sent recruits back as many times as it can: the user decides what comes next.
pub(crate) fn worn_out(member: &TeamRunMember) -> bool {
    member.kos.is_some_and(|kos| kos.0 >= MAX_RECRUIT_KOS)
}

/// A folder or a file as a lot gives it, from the folder of the one that splits; None outside of it, or for a pattern.
fn place_of(cwd: &Path, given: &str) -> Option<PathBuf> {
    let given = text::trim(given);
    if given.is_empty() || given.contains(['*', '?', '[', '{']) {
        return None;
    }
    let mut place = PathBuf::new();
    for part in cwd.join(given).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                place.pop();
            }
            part => place.push(part),
        }
    }
    place.starts_with(cwd).then_some(place)
}

/// The same place on a disk that tells no case apart.
fn overlap(one: &Path, other: &Path) -> bool {
    let plain = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let (one, other) = (plain(one), plain(other));
    one.starts_with(&other) || other.starts_with(&one)
}

/// The model a lot asks for among those allowed; the only one there is when it says none.
fn model_of(asked: &str, allowed: &[String]) -> Option<String> {
    let asked = text::trim(asked);
    match allowed {
        [] if asked.is_empty() => Some(String::new()),
        [only] if asked.is_empty() => Some(only.clone()),
        _ => allowed.iter().find(|model| model.eq_ignore_ascii_case(asked)).cloned(),
    }
}

/// `wanted`, numbered when it is taken, within the length of a name.
fn free_name(wanted: &str, taken: &[String]) -> String {
    let wanted = js::head(wanted, MAX_MEMBER_NAME);
    let names = std::iter::once(wanted.clone()).chain((2..).map(|count| {
        let number = format!(" {count}");
        format!("{}{number}", js::trim(&js::head(&wanted, MAX_MEMBER_NAME - number.len())))
    }));
    let free = |name: &String| !taken.iter().any(|other| other.to_lowercase() == name.to_lowercase());
    names.into_iter().find(free).unwrap_or(wanted)
}

fn rank(mode: &PermissionMode) -> u8 {
    match mode {
        PermissionMode::Plan => 0,
        PermissionMode::Manual => 1,
        PermissionMode::AcceptEdits => 2,
        _ => 3,
    }
}

impl Teams {
    /// Adds an agent for each lot to the crew of the calling member's run, which start once its part is done: their names.
    /// `mode`: the one its session is in now, which they never go above. `Err`: what the agent is told, nothing being added.
    pub fn recruit(self: &Rc<Self>, session_id: &str, lots: &[Lot], mode: Option<&PermissionMode>) -> Result<Vec<String>, String> {
        let said = &st().teams.mcp;
        let words = &said.recruit;
        let (run, id) = self.run_of(session_id).ok_or(said.not_in_team)?;
        if run.borrow().ended == Some(true) {
            return Err(said.ended.to_owned());
        }
        if run.borrow().halted == Some(true) {
            return Err(said.halted_start.to_owned());
        }
        let plan = self.plan_of(&run).ok_or(said.not_in_team)?;
        let own = plan.crew.members.iter().find(|member| member.id == id).filter(|own| own.script.is_none() && own.recruited_by.is_none());
        let (Some(own), Some(recruit)) = (own, own.and_then(|own| own.recruit.as_ref())) else { return Err(words.not_allowed.to_owned()) };
        let before = self.recruits_of(&plan, &id);
        if !before.is_empty() {
            return Err((words.already)(&before));
        }
        if !member_of(&run, &id).is_some_and(|live| matches!(live.step, MemberStep::Started | MemberStep::Blocked)) {
            return Err(words.not_at_work.to_owned());
        }
        let follows = |live: &TeamRunMember| plan.crew.members.iter().any(|member| member.id == live.member_id && member.after.contains(&id));
        if run.borrow().members.iter().any(|live| follows(live) && !matches!(live.step, MemberStep::Waiting | MemberStep::Ready)) {
            return Err(words.too_late.to_owned());
        }
        if lots.is_empty() || lots.len() > recruit.max.0 as usize || plan.crew.members.len() + lots.len() > MAX_MEMBERS {
            return Err((words.how_many)(recruit.max.0));
        }
        let mode = mode.filter(|mode| rank(mode) < rank(own.permission_mode.as_ref().unwrap_or(&plan.crew.permission_mode)));
        let recruits = self.members_for(&run, &plan, own, recruit, lots, mode)?;
        let names: Vec<String> = recruits.iter().map(|recruit| recruit.name.clone()).collect();
        let kind = kind_of(recruit.agent.as_ref().and_then(|agent| plan.crew.agents.get(agent)));
        let ids: Vec<String> = recruits.iter().map(|recruit| recruit.id.clone()).collect();
        {
            let run = &mut *run.borrow_mut();
            // a run saved without its own copy of the pipeline takes one now
            let crew = run.crew.get_or_insert_with(|| plan.crew.clone());
            let at = run.members.iter().position(|member| member.member_id == id).map_or(run.members.len(), |at| at + 1);
            run.members.splice(at..at, recruits.iter().map(waiting));
            crew.members = with_recruits(&crew.members, &id, recruits);
        }
        self.post(&run, TeamPost { from: Some(id), members: Some(ids), text: kind, ..note(PostKind::Recruited) });
        self.tell_lead(&run, &(self.words(&run).recruited)(&own.name, &names), false);
        self.store();
        Ok(names)
    }

    pub(crate) fn recruits_of(&self, plan: &TeamPlan, inviter: &str) -> Vec<String> {
        plan.crew.members.iter().filter(|member| member.recruited_by.as_deref() == Some(inviter)).map(|member| member.name.clone()).collect()
    }

    /// A member for each lot: what it is comes from the library's agent, what it may do from the one that adds it.
    fn members_for(&self, run: &Run, plan: &TeamPlan, own: &TeamMember, recruit: &TeamRecruit, lots: &[Lot], mode: Option<&PermissionMode>) -> Result<Vec<TeamMember>, String> {
        let words = &st().teams.mcp.recruit;
        let cwd = PathBuf::from(own.cwd.as_deref().filter(|cwd| !cwd.is_empty()).unwrap_or(&plan.crew.cwd));
        let mut taken: Vec<String> = std::iter::once(plan.crew.lead.name.clone()).chain(plan.crew.members.iter().map(|member| member.name.clone())).collect();
        let mut places: Vec<(String, PathBuf)> = Vec::new();
        let mut members: Vec<TeamMember> = Vec::with_capacity(lots.len());
        for lot in lots {
            let (wanted, task) = (defused(js::squeeze(&lot.name).trim_start_matches('@')), defused(text::trim(&lot.task)));
            if wanted.is_empty() || task.is_empty() {
                return Err(words.no_name_or_task.to_owned());
            }
            let name = free_name(&wanted, &taken);
            let model = model_of(&lot.model, &recruit.models).ok_or_else(|| (words.model)(&name, &recruit.models))?;
            if lot.folders.is_empty() {
                return Err((words.no_folder)(&name));
            }
            for folder in &lot.folders {
                let place = place_of(&cwd, folder).ok_or_else(|| (words.folder)(&name, folder))?;
                if let Some((other, _)) = places.iter().find(|(other, held)| *other != name && overlap(held, &place)) {
                    return Err((words.same_folder)(other, &name, folder));
                }
                places.push((name.clone(), place));
            }
            let folders: Vec<String> = lot.folders.iter().map(|folder| defused(&js::squeeze(folder))).collect();
            let prompt = (self.words(run).recruit_part)(&task, &folders);
            if js::len(&prompt) > MAX_TEAM_PROMPT {
                return Err((words.too_long)(&name, MAX_TEAM_PROMPT as f64));
            }
            taken.push(name.clone());
            members.push(TeamMember {
                id: format!("r{}", &new_id()[..12]),
                name,
                prompt,
                model,
                agent: recruit.agent.clone(),
                permission_mode: mode.cloned().or_else(|| own.permission_mode.clone()),
                job: String::new(),
                command: String::new(),
                effort: OrEmpty(None),
                after: Vec::new(),
                after_any: None,
                after_ko: None,
                wait: None,
                finish: None,
                spot: None,
                upright_spot: None,
                script: None,
                fast_mode: None,
                ultracode: None,
                recruit: None,
                recruited_by: None,
                ..own.clone()
            });
        }
        Ok(members)
    }

    /// The recruits a KO names, by its list or by the "@" of its reason; none when it judges none.
    pub(super) fn named_recruits(&self, run: &Run, judge: &str, reason: &str, agents: &[String]) -> Result<Vec<String>, VerdictError> {
        let Some(plan) = self.plan_of(run) else { return Ok(Vec::new()) };
        let judged = judged_by(&plan, judge);
        if judged.is_empty() {
            return Ok(Vec::new());
        }
        let unnamed = || VerdictError::Unnamed(judged.iter().map(|id| self.name_of(&plan, id)).collect());
        let named: Vec<String> = if agents.is_empty() {
            self.tagged(&plan, reason).into_iter().filter(|id| judged.contains(id)).collect()
        } else {
            let found = agents.iter().map(|name| {
                let name = text::trim(name).trim_start_matches('@').to_lowercase();
                judged.iter().find(|id| self.name_of(&plan, id).to_lowercase() == name).cloned().ok_or_else(unnamed)
            });
            js::once(found.collect::<Result<Vec<String>, _>>()?)
        };
        if named.is_empty() { Err(unnamed()) } else { Ok(named) }
    }

    /// Counts a KO that sends recruits back.
    pub(crate) fn count_ko(&self, run: &Run, id: &str) {
        if let Some(member) = member_mut(&mut run.borrow_mut(), id).filter(|member| member.redo.is_some()) {
            member.kos = Some(Num(member.kos.map_or(0.0, |kos| kos.0) + 1.0));
        }
    }

    /// What a member that may add agents, or that judges those added, is told of it when it starts.
    pub(crate) fn recruit_brief(&self, plan: &TeamPlan, run: &Run, own: &TeamMember) -> Option<String> {
        let words = self.words(run);
        let judged: Vec<String> = judged_by(plan, &own.id).iter().map(|id| self.name_of(plan, id)).collect();
        if !judged.is_empty() {
            return Some((words.judges)(&judged, MAX_RECRUIT_KOS));
        }
        let recruit = own.recruit.as_ref()?;
        let before = self.recruits_of(plan, &own.id);
        if !before.is_empty() {
            return Some((words.has_recruited)(&before));
        }
        let kind = kind_of(recruit.agent.as_ref().and_then(|agent| plan.crew.agents.get(agent)));
        Some((words.may_recruit)(recruit.max.0, kind.as_deref().unwrap_or_default(), &recruit.models))
    }
}

/// What the agent of the library is called.
fn kind_of(agent: Option<&TeamRunAgent>) -> Option<String> {
    let agent = agent?;
    agent.name.clone().filter(|name| !name.is_empty()).or_else(|| Some(agent.role.clone()).filter(|role| !role.is_empty()))
}
