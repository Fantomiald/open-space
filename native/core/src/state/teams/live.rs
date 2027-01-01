//! Agents at work, drawn without a canvas: where each is, the lines between them, and where a run stands
//! (`src/state/team-live.ts`). The same rules on both sides.

use std::collections::{HashMap, HashSet};

use super::graph;
use super::runs::last_sentence;
use crate::protocol::{LibraryAgent, MemberStep, Session, SessionState, TeamInput, TeamMember, TeamRun, TeamRunMember, TeamWait, Verdict};
use crate::rules::teams::is_downstream;
use crate::words::t;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LiveState {
    #[default]
    Wait,
    Work,
    Ok,
    Ko,
    /// it waits for the user's own go
    Go,
    /// it waits for something else of the user, an answer in its conversation
    Ask,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LiveAgent {
    pub id: String,
    pub name: String,
    /// under its name: what it does
    pub role: String,
    /// what its mark is drawn from, beside its name
    pub about: Vec<String>,
    pub script: bool,
    pub state: LiveState,
    /// what it is doing, in a few words
    pub says: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// the agents of one step work at the same time
    pub steps: Vec<Vec<LiveAgent>>,
    /// who starts after whom; none: each step after all of the one before
    pub links: Option<Vec<[String; 2]>>,
    /// who sends the work back when it is refused, and to whom
    pub ko: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveSize {
    Page,
    Tour,
    Mini,
}

pub struct Measure {
    pub width: f32,
    pub height: f32,
    pub across: f32,
    pub step: f32,
    pub sideways: bool,
}

impl LiveSize {
    pub const fn measure(self) -> Measure {
        match self {
            Self::Page => Measure { width: 232.0, height: 74.0, across: 30.0, step: 42.0, sideways: false },
            Self::Tour => Measure { width: 206.0, height: 76.0, across: 22.0, step: 44.0, sideways: false },
            Self::Mini => Measure { width: 30.0, height: 30.0, across: 8.0, step: 24.0, sideways: true },
        }
    }
}

/// Sideways, a step holds no more one over the other: the next ones are beside them.
const MOST_ABREAST: usize = 3;
/// How far beside the cards a KO goes back, and how far from each other two of them are.
const BACK: f32 = 40.0;
const BACK_STEP: f32 = 16.0;
/// The room of the words on a KO link, past it.
const BACK_WORDS: f32 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Rest,
    Run,
    Done,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveLink {
    pub from: String,
    pub to: String,
    pub state: LinkState,
    /// a curve: where it starts, its two handles, where it ends
    pub points: [[f32; 2]; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct LiveBack {
    pub from: String,
    pub lit: bool,
    pub side: f32,
    pub start: [f32; 2],
    pub end: [f32; 2],
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    pub width: f32,
    pub height: f32,
    pub spots: HashMap<String, [f32; 2]>,
    pub links: Vec<LiveLink>,
    pub backs: Vec<LiveBack>,
}

pub fn link_state(from: LiveState, to: LiveState) -> LinkState {
    match (from, to) {
        (LiveState::Ok, LiveState::Work | LiveState::Go | LiveState::Ask) => LinkState::Run,
        (LiveState::Ok, LiveState::Ok | LiveState::Ko) => LinkState::Done,
        _ => LinkState::Rest,
    }
}

/// Where each agent is, and the lines between them.
pub fn draw(plan: &Plan, size: LiveSize) -> Drawing {
    let Measure { width, height, across, step, sideways } = size.measure();
    let (along, over) = if sideways { (width, height) } else { (height, width) };
    let spread = |count: usize| count as f32 * over + count.saturating_sub(1) as f32 * across;
    let ranks = |agents: &[LiveAgent]| if sideways { agents.len().div_ceil(MOST_ABREAST).max(1) } else { 1 };
    let abreast = |agents: &[LiveAgent]| agents.len().div_ceil(ranks(agents)).max(1);
    let full = plan.steps.iter().map(|agents| spread(abreast(agents))).fold(0.0, f32::max);
    let (mut long, mut starts) = (0.0, Vec::new());
    for agents in &plan.steps {
        let ranks = ranks(agents) as f32;
        starts.push(long);
        long += ranks * along + (ranks - 1.0) * across + step;
    }
    let mut drawing = Drawing::default();
    let mut rows = HashMap::new();
    let mut states = HashMap::new();
    for (row, agents) in plan.steps.iter().enumerate() {
        let most = abreast(agents);
        for (place, agent) in agents.iter().enumerate() {
            let rank = place / most;
            let far = starts[row] + rank as f32 * (along + across);
            let beside = (full - spread((agents.len() - rank * most).min(most))) / 2.0 + (place % most) as f32 * (over + across);
            drawing.spots.insert(agent.id.clone(), if sideways { [far, beside] } else { [beside, far] });
            rows.insert(agent.id.as_str(), row);
            states.insert(agent.id.as_str(), agent.state);
        }
    }
    let state = |id: &str| states.get(id).copied().unwrap_or_default();
    let pairs = plan.links.clone().unwrap_or_else(|| {
        let pair = |steps: &[Vec<LiveAgent>]| steps[0].iter().flat_map(|from| steps[1].iter().map(|to| [from.id.clone(), to.id.clone()])).collect::<Vec<_>>();
        plan.steps.windows(2).flat_map(pair).collect()
    });
    for [from, to] in pairs {
        let (Some(one), Some(two)) = (drawing.spots.get(&from), drawing.spots.get(&to)) else { continue };
        let points = if sideways {
            let (start, end) = ([one[0] + width, one[1] + height / 2.0], [two[0], two[1] + height / 2.0]);
            let bend = (end[0] - start[0]) * 0.55;
            [start, [start[0] + bend, start[1]], [end[0] - bend, end[1]], end]
        } else {
            let (start, end) = ([one[0] + width / 2.0, one[1] + height], [two[0] + width / 2.0, two[1]]);
            let bend = (end[1] - start[1]) * 0.55;
            [start, [start[0], start[1] + bend], [end[0], end[1] - bend], end]
        };
        drawing.links.push(LiveLink { state: link_state(state(&from), state(&to)), from, to, points });
    }
    for (from, to) in plan.ko.iter().filter(|_| !sideways) {
        let Some(judge) = drawing.spots.get(from) else { continue };
        let target = to.iter().filter(|id| drawing.spots.contains_key(*id)).max_by(|one, two| drawing.spots[*one][0].total_cmp(&drawing.spots[*two][0]));
        let Some(target) = target else { continue };
        let (first, last) = (rows[target.as_str()].min(rows[from.as_str()]), rows[target.as_str()].max(rows[from.as_str()]));
        let edge = plan.steps[first..=last].iter().flatten().map(|agent| drawing.spots[&agent.id][0] + width).fold(0.0, f32::max);
        let end = drawing.spots[target];
        drawing.backs.push(LiveBack {
            lit: state(from) == LiveState::Ko,
            side: edge + BACK + drawing.backs.len() as f32 * BACK_STEP,
            start: [judge[0] + width, judge[1] + height / 2.0],
            end: [end[0] + width, end[1] + height / 2.0],
            from: from.clone(),
        });
    }
    let long = (long - step).max(0.0);
    let (wide, high) = if sideways { (long, full) } else { (full, long) };
    drawing.width = drawing.backs.iter().map(|back| back.side + BACK_WORDS).fold(wide, f32::max);
    drawing.height = high;
    drawing
}

/// Who a step starts after: those it waits for, and those whose KO it takes over.
fn starts_after(members: &[TeamMember], member: &TeamMember) -> Vec<String> {
    if let Some(inviter) = &member.recruited_by {
        return vec![inviter.clone()];
    }
    let before = member.after.iter().flat_map(|id| {
        let recruits: Vec<String> = members.iter().filter(|other| other.recruited_by.as_ref() == Some(id)).map(|other| other.id.clone()).collect();
        if recruits.is_empty() { vec![id.clone()] } else { recruits }
    });
    let taken = member.after_ko.iter().flatten().filter(|other| !is_downstream(members, &member.id, other));
    before.chain(taken.cloned()).collect()
}

/// The steps of a pipeline: each agent under the last of those it waits for.
pub fn steps_of(members: &[TeamMember]) -> Vec<Vec<&TeamMember>> {
    fn depth(id: &str, before: &HashMap<&str, Vec<String>>, known: &mut HashMap<String, usize>, trail: &mut HashSet<String>) -> usize {
        if let Some(found) = known.get(id) {
            return *found;
        }
        if !trail.insert(id.to_owned()) {
            return 0;
        }
        let own = before[id].iter().filter(|other| before.contains_key(other.as_str())).map(|other| 1 + depth(other, before, known, trail)).max();
        trail.remove(id);
        let own = own.unwrap_or(0);
        known.insert(id.to_owned(), own);
        own
    }
    let before: HashMap<&str, Vec<String>> = members.iter().map(|member| (member.id.as_str(), starts_after(members, member))).collect();
    let mut known = HashMap::new();
    let mut steps: Vec<Vec<&TeamMember>> = Vec::new();
    for member in members {
        let at = depth(&member.id, &before, &mut known, &mut HashSet::new());
        if steps.len() <= at {
            steps.resize_with(at + 1, Vec::new);
        }
        steps[at].push(member);
    }
    steps.retain(|step| !step.is_empty());
    steps
}

/// A run to draw a pipeline with.
pub struct LiveRun<'a> {
    pub run: &'a TeamRun,
    pub sessions: &'a [Session],
}

fn label_of(wait: &TeamWait) -> Option<String> {
    match wait {
        TeamWait::You { label } => label.clone().filter(|label| !label.is_empty()),
        _ => None,
    }
}

fn asks(team: &TeamInput, live: &TeamRunMember) -> bool {
    let wait = team.members.iter().find(|member| member.id == live.member_id).and_then(|member| member.wait.as_ref());
    live.step == MemberStep::Ready && matches!(wait, None | Some(TeamWait::You { .. }))
}

fn state_of(team: &TeamInput, live: Option<&TeamRunMember>, run: Option<&LiveRun>) -> LiveState {
    let Some((live, run)) = live.zip(run) else { return LiveState::Wait };
    let asking = run.sessions.iter().any(|session| Some(session.id.as_str()) == live.session_id.as_deref() && session.state == SessionState::Perm);
    match live.step {
        MemberStep::Started if run.run.halted == Some(true) || run.run.ended == Some(true) => LiveState::Wait,
        MemberStep::Started if asking => LiveState::Ask,
        MemberStep::Done if live.verdict == Some(Verdict::Ko) => LiveState::Ko,
        MemberStep::Done => LiveState::Ok,
        MemberStep::Started => LiveState::Work,
        MemberStep::Failed | MemberStep::Interrupted => LiveState::Ko,
        MemberStep::Blocked => LiveState::Ask,
        _ if asks(team, live) && run.run.ended != Some(true) => LiveState::Go,
        _ => LiveState::Wait,
    }
}

/// What the lead last said.
fn told(live: &LiveRun) -> String {
    let session = live.sessions.iter().find(|session| Some(session.id.as_str()) == live.run.lead_session_id.as_deref());
    session.map(words_of).unwrap_or_default()
}

fn words_of(session: &Session) -> String {
    last_sentence(session.last_words.as_deref().unwrap_or(&session.last_message), 140)
}

fn says(live: &TeamRunMember, sessions: &[Session]) -> String {
    if live.step == MemberStep::Done && live.verdict == Some(Verdict::Ko) {
        return live.reason.clone().unwrap_or_default();
    }
    let session = sessions.iter().find(|session| Some(session.id.as_str()) == live.session_id.as_deref());
    session.map(words_of).unwrap_or_default()
}

/// A pipeline as a drawing, and where its run stands when it has one.
pub fn plan_of(team: &TeamInput, agents: &[LibraryAgent], live: Option<&LiveRun>) -> Plan {
    let members = &team.members;
    let begun = live.is_some_and(|live| live.run.members.iter().any(|member| member.step != MemberStep::Waiting));
    let lead = LiveAgent {
        id: graph::LEAD.to_owned(),
        name: if team.lead.name.is_empty() { t().teams.lead.to_owned() } else { team.lead.name.clone() },
        role: t().teams.flow.lead.to_owned(),
        about: vec!["lead".to_owned()],
        says: live.map(told).unwrap_or_default(),
        state: if live.is_none() {
            LiveState::Wait
        } else if begun || live.is_some_and(|live| live.run.ended == Some(true)) {
            LiveState::Ok
        } else {
            LiveState::Work
        },
        ..LiveAgent::default()
    };
    let drawn = |member: &TeamMember| {
        let role = super::agents::agent_of(agents, member.agent.as_deref()).map(|agent| agent.agent.role.clone()).filter(|role| !role.is_empty());
        let role = role.unwrap_or_else(|| member.job.clone());
        let found = live.and_then(|live| live.run.members.iter().find(|each| each.member_id == member.id));
        let state = state_of(team, found, live);
        let asked = match state {
            LiveState::Go => Some(member.wait.as_ref().and_then(label_of).unwrap_or_else(|| t().teams.live.publish.to_owned())),
            LiveState::Ask => Some(t().teams.live.asks.to_owned()),
            _ => None,
        };
        LiveAgent {
            id: member.id.clone(),
            name: member.name.clone(),
            about: vec![member.job.clone(), role.clone(), member.command.clone()],
            role,
            script: member.script.is_some(),
            state,
            says: asked.or_else(|| found.zip(live).map(|(found, live)| says(found, live.sessions))).unwrap_or_default(),
        }
    };
    let shape: graph::Team = super::edit::shape(team);
    let links = members.iter().flat_map(|member| {
        let before = starts_after(members, member);
        let before = if before.is_empty() { vec![graph::LEAD.to_owned()] } else { before };
        before.into_iter().map(|other| [other, member.id.clone()])
    });
    let ko = members.iter().map(|member| (member.id.clone(), graph::sends_to(&shape.members, &member.id).0.iter().map(|other| other.id.clone()).collect::<Vec<_>>()));
    Plan {
        steps: std::iter::once(vec![lead]).chain(steps_of(members).into_iter().map(|step| step.into_iter().map(drawn).collect())).collect(),
        links: Some(links.collect()),
        ko: ko.filter(|(_, to)| !to.is_empty()).collect(),
    }
}
