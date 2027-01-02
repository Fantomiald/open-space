//! Who is on the Swarm page: the pipelines under way, the sessions beside them and their sub-agents, each with how it
//! goes; and what passed from one to another since it was last looked at.

use std::collections::{HashMap, HashSet};

use super::layout;
use crate::protocol::{Session, TeamInput, TeamRun};
use crate::rules::session_names::display_name;
use crate::state::State;
use crate::state::list::status::{Status, is_at_rest, outside_ended_runs, session_status};
use crate::state::teams::agents::{MarkKind, mark_kind};
use crate::state::teams::graph::LEAD;
use crate::state::teams::live::{LiveAgent, LiveRun, LiveState, plan_of};
use crate::state::teams::runs::run_sessions;
use crate::words::t;

/// Idle for longer, in milliseconds, a session steps back.
const CALM_AFTER: f64 = 600_000.0;
/// The most shown at once: those at work first, then the latest.
const MOST_SESSIONS: usize = 90;
const MOST_RUNS: usize = 16;
const MOST_HELPERS: usize = 16;
/// How wide words are at the least and at the most, so that a new name never moves the others.
const WORDS: (f32, f32) = (92.0, 146.0);
/// The name of a pipeline goes along its stages: as much for each.
const TITLE: f32 = 96.0;
const LEAST_TITLE: f32 = 190.0;
/// The mark of what its agents say together.
const TALK: f32 = 20.0;
/// With fewer sessions than that at work or just done, the latest at rest come among them.
const SOME: usize = 6;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Rest,
    Work,
    Ask,
    Ok,
    Ko,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    /// apart from the others of the page
    pub id: String,
    /// the session it opens, once it has one
    pub session: Option<String>,
    /// the sub-agent of that session it is
    pub helper: Option<String>,
    pub name: String,
    pub kind: MarkKind,
    pub script: bool,
    pub tone: Tone,
    /// why it stopped, when it did
    pub says: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub id: String,
    pub name: String,
    pub lead: Option<String>,
    pub calm: bool,
    pub stages: Vec<Vec<Agent>>,
}

impl Run {
    pub fn agents(&self) -> impl Iterator<Item = &Agent> {
        self.stages.iter().flatten()
    }

    pub fn over(&self) -> bool {
        self.agents().all(|agent| agent.tone == Tone::Ok)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seat {
    pub agent: Agent,
    pub calm: bool,
    pub helpers: Vec<Agent>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct People {
    pub runs: Vec<Run>,
    pub seats: Vec<Seat>,
    /// the sessions left alone for long, the latest first: beside the scene, they leave it to the others
    pub resting: Vec<Agent>,
}

impl People {
    pub fn agents(&self) -> impl Iterator<Item = &Agent> {
        self.runs.iter().flat_map(Run::agents).chain(self.seats.iter().flat_map(|seat| std::iter::once(&seat.agent).chain(&seat.helpers)))
    }

    pub fn count(&self, tone: Tone) -> usize {
        self.agents().filter(|agent| agent.tone == tone).count()
    }

    pub fn is_empty(&self) -> bool {
        self.runs.is_empty() && self.seats.is_empty() && self.resting.is_empty()
    }

    /// Those of the scene, then those at rest beside it.
    pub fn everyone(&self) -> impl Iterator<Item = &Agent> {
        self.agents().chain(&self.resting)
    }

    pub fn sessions(&self) -> usize {
        self.seats.len() + self.resting.len()
    }

    /// Its shape, for everyone to be placed. `unnamed`: without the names the user gave; `adds`: with the place where
    /// something new is started.
    pub fn scene(&self, unnamed: bool, adds: bool) -> layout::Scene {
        let words = |agent: &Agent| wide(&agent.name, 12.0).clamp(WORDS.0, WORDS.1);
        let step = |agent: &Agent| layout::Step { id: agent.id.clone(), label: words(agent) };
        let named = |run: &Run| if unnamed { 0.0 } else { wide(&run.name, 13.5).min((run.stages.len() as f32 * TITLE).max(LEAST_TITLE)) + 12.0 };
        let pipelines = self.runs.iter().map(|run| layout::Pipeline {
            id: run.id.clone(),
            title: named(run) + TALK + run.agents().count() as f32 * 8.0,
            calm: run.calm,
            stages: run.stages.iter().map(|stage| stage.iter().map(step).collect()).collect(),
        });
        let sessions = self.seats.iter().map(|seat| layout::Session {
            id: seat.agent.id.clone(),
            label: if unnamed { 0.0 } else { words(&seat.agent) },
            calm: seat.calm,
            helpers: seat.helpers.iter().map(|helper| helper.id.clone()).collect(),
        });
        let new = adds.then(|| layout::Session { id: layout::NEW.to_owned(), calm: true, ..layout::Session::default() });
        layout::Scene { pipelines: pipelines.collect(), sessions: sessions.chain(new).collect(), unnamed }
    }
}

/// About how wide a text is in Geist, in points, a little more rather than less.
fn wide(words: &str, size: f32) -> f32 {
    let of = |letter: char| match letter {
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' | '’' | '|' | '!' => 0.3,
        'f' | 'r' | 't' | ' ' | '(' | ')' | '-' | '/' => 0.42,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.92,
        letter if letter.is_uppercase() => 0.72,
        letter if letter.is_ascii() => 0.6,
        letter if letter.is_alphabetic() && (letter as u32) < 0x0500 => 0.62,
        _ => 1.05,
    };
    words.chars().map(of).sum::<f32>() * size + 4.0
}

fn tone_of(status: Option<Status>) -> Tone {
    match status {
        Some(Status::Permission | Status::Question) => Tone::Ask,
        Some(Status::Error) => Tone::Ko,
        Some(Status::Working | Status::Compacting) => Tone::Work,
        Some(Status::Finished) => Tone::Ok,
        Some(Status::Paused) | None => Tone::Rest,
    }
}

fn said(tone: Tone) -> &'static str {
    match tone {
        Tone::Ask => t().swarm.asks,
        Tone::Ko => t().swarm.failed,
        _ => "",
    }
}

/// The latest `most`, those of `first` before the others, left in the order they came.
fn kept<T>(mut all: Vec<T>, most: usize, first: impl Fn(&T) -> bool, at: impl Fn(&T) -> f64) -> Vec<T> {
    if all.len() <= most {
        return all;
    }
    let mut ranked: Vec<usize> = (0..all.len()).collect();
    ranked.sort_by(|a, b| first(&all[*b]).cmp(&first(&all[*a])).then(at(&all[*b]).total_cmp(&at(&all[*a]))));
    let stays: HashSet<usize> = ranked.into_iter().take(most).collect();
    let mut index = 0;
    all.retain(|_| {
        index += 1;
        stays.contains(&(index - 1))
    });
    all
}

fn step_of(run: &TeamRun, sessions: &[Session], step: LiveAgent) -> Agent {
    let tone = match step.state {
        LiveState::Wait => Tone::Rest,
        LiveState::Work => Tone::Work,
        LiveState::Ok => Tone::Ok,
        LiveState::Ko => Tone::Ko,
        LiveState::Go | LiveState::Ask => Tone::Ask,
    };
    let own =
        if step.id == LEAD { run.lead_session_id.as_ref() } else { run.members.iter().find(|member| member.member_id == step.id).and_then(|member| member.session_id.as_ref()) };
    let session = own.and_then(|id| sessions.iter().find(|session| session.id == *id));
    // the lead is done once the others began, and still talks
    let tone = match session {
        Some(session) if step.id == LEAD && session.working() => Tone::Work,
        _ => tone,
    };
    let says = match tone {
        Tone::Ko => t().swarm.sent_back,
        _ => said(tone),
    };
    Agent {
        id: format!("{}/{}", run.id, step.id),
        session: session.map(|session| session.id.clone()),
        helper: None,
        kind: mark_kind(std::iter::once(step.name.as_str()).chain(step.about.iter().map(String::as_str))),
        name: step.name,
        script: step.script,
        tone,
        says,
    }
}

fn seat_of(session: &Session, tone: Tone, now: f64) -> Seat {
    let name = display_name(&session.name, session.title.as_deref()).to_owned();
    let helper = |info: &crate::protocol::SubagentInfo| Agent {
        id: format!("{}/{}", session.id, info.id),
        session: Some(session.id.clone()),
        helper: Some(info.id.clone()),
        kind: mark_kind([info.name.as_str(), info.r#type.as_str()]),
        name: info.name.clone(),
        script: false,
        tone: Tone::Work,
        says: "",
    };
    Seat {
        calm: tone == Tone::Rest && now - session.state_since > CALM_AFTER,
        helpers: session.subagents.iter().take(MOST_HELPERS).map(helper).collect(),
        agent: Agent { id: session.id.clone(), session: Some(session.id.clone()), helper: None, kind: mark_kind([name.as_str()]), name, script: false, tone, says: said(tone) },
    }
}

/// Who is there now. `plan`: the pipeline a run is of, as it is drawn elsewhere; `now` in milliseconds; `before`: who was
/// there, none as the page opens. A session goes from the scene to those at rest, or back, for what it does itself: never
/// for another that comes or goes.
pub fn people(state: &State, plan: impl Fn(&TeamRun) -> TeamInput, now: f64, before: Option<&People>) -> People {
    let (sessions, seen, all) = (state.sessions(), state.store.seen(), &state.teams.pipelines().runs);
    let there = |id: Option<&String>| id.is_some_and(|id| sessions.iter().any(|session| session.id == *id));
    let live = all.iter().filter(|run| run.ended != Some(true) && (there(run.lead_session_id.as_ref()) || run.members.iter().any(|member| there(member.session_id.as_ref()))));
    let runs: Vec<(f64, Run)> = live
        .map(|run| {
            let drawn = plan_of(&plan(run), state.teams.agents(), Some(&LiveRun { run, sessions }));
            let stages: Vec<Vec<Agent>> = drawn.steps.into_iter().map(|stage| stage.into_iter().map(|step| step_of(run, sessions, step)).collect()).collect();
            // just finished, it keeps its place
            let moved = run_sessions(run, sessions).iter().map(|session| session.state_since).fold(run.at, f64::max);
            let calm = now - moved > CALM_AFTER && !stages.iter().flatten().any(|agent| matches!(agent.tone, Tone::Work | Tone::Ask));
            (run.at, Run { id: run.id.clone(), name: run.team_name.clone(), lead: run.lead_session_id.clone().filter(|lead| there(Some(lead))), calm, stages })
        })
        .collect();
    let runs = kept(runs, MOST_RUNS, |run| !run.1.calm, |run| run.0);
    let known: HashSet<&str> = all.iter().map(|run| run.id.as_str()).collect();
    let alone = outside_ended_runs(sessions.iter(), all, &HashSet::new()).into_iter().filter(|session| {
        let own = session.team.as_ref().is_none_or(|team| !known.contains(team.run_id.as_str()));
        own && !is_at_rest(session, seen)
    });
    let seats = alone.filter_map(|session| {
        let tone = tone_of(session_status(session, seen));
        // an automation with nothing to say is not waited for
        (session.trigger.is_none() || tone != Tone::Rest).then(|| (session, seat_of(session, tone, now)))
    });
    let mut seats: Vec<(&Session, Seat)> = seats.collect();
    seats.sort_by(|a, b| a.0.created_at.total_cmp(&b.0.created_at));
    let seats = kept(seats, MOST_SESSIONS, |seat| !seat.1.calm, |seat| seat.0.state_since);
    let (mut there, mut calm): (Vec<_>, Vec<_>) = seats.into_iter().partition(|seat| !seat.1.calm);
    calm.sort_by(|a, b| b.0.state_since.total_cmp(&a.0.state_since));
    let free = SOME.saturating_sub(there.len());
    let before = before.filter(|before| !before.seats.is_empty());
    let (stay, resting): (Vec<_>, Vec<_>) = if let Some(before) = before {
        let was = |id: &str| before.seats.iter().find(|seat| seat.agent.id == id).map(|seat| seat.calm);
        let (stay, others): (Vec<_>, Vec<_>) = calm.into_iter().partition(|seat| was(&seat.0.id) == Some(true));
        // just left alone for long enough: it stays while there is room
        let mut free = free.saturating_sub(stay.len());
        let (just, resting): (Vec<_>, Vec<_>) = others.into_iter().partition(|seat| {
            let stays = free > 0 && was(&seat.0.id) == Some(false);
            free -= usize::from(stays);
            stays
        });
        (stay.into_iter().chain(just).collect(), resting)
    } else {
        let resting = calm.split_off(free.min(calm.len()));
        (calm, resting)
    };
    there.extend(stay);
    there.sort_by(|a, b| a.0.created_at.total_cmp(&b.0.created_at));
    People {
        runs: runs.into_iter().map(|run| run.1).collect(),
        seats: there.into_iter().map(|seat| seat.1).collect(),
        resting: resting.into_iter().map(|seat| seat.1.agent).collect(),
    }
}

/// While nobody is there: a place for a session over the mark, one for a pipeline at each of its sides.
pub fn to_come() -> layout::Scene {
    let pipeline =
        |id: &str| layout::Pipeline { id: format!("{id}-run"), calm: true, stages: vec![vec![layout::Step { id: id.to_owned(), label: 0.0 }]], ..layout::Pipeline::default() };
    let session = layout::Session { id: layout::NEW.to_owned(), calm: true, ..layout::Session::default() };
    layout::Scene { pipelines: TO_COME.map(pipeline).to_vec(), sessions: vec![session], unnamed: true }
}

/// Where the first pipelines would be.
pub const TO_COME: [&str; 2] = ["left", "right"];

/// A light that runs along a wire.
#[derive(Debug, Clone, PartialEq)]
pub struct Flight {
    /// none: the mark
    pub from: Option<String>,
    pub to: String,
    /// it goes back, from `to`
    pub back: bool,
    pub tone: Tone,
}

/// What passed between `before` and `after`, and whether a pipeline was finished meanwhile.
pub fn flights(before: &People, after: &People) -> (Vec<Flight>, bool) {
    let tones: HashMap<&str, Tone> = before.agents().map(|agent| (agent.id.as_str(), agent.tone)).collect();
    let became = |agent: &Agent, tone: Tone| agent.tone == tone && tones.get(agent.id.as_str()) != Some(&tone);
    let mut all = vec![];
    let mut finished = false;
    for run in &after.runs {
        for (at, stage) in run.stages.iter().enumerate() {
            let previous: Vec<Option<String>> = match at.checked_sub(1) {
                Some(at) => run.stages[at].iter().map(|agent| Some(agent.id.clone())).collect(),
                None => vec![None],
            };
            for agent in stage {
                let (starts, refuses) = (became(agent, Tone::Work), became(agent, Tone::Ko));
                if starts || refuses {
                    let tone = if refuses { Tone::Ko } else { Tone::Ok };
                    all.extend(previous.iter().map(|from| Flight { from: from.clone(), to: agent.id.clone(), back: refuses, tone }));
                }
            }
        }
        if run.over() && before.runs.iter().any(|old| old.id == run.id && !old.over()) {
            finished = true;
            all.extend(run.stages.first().and_then(|stage| stage.first()).map(|lead| Flight { from: None, to: lead.id.clone(), back: true, tone: Tone::Ok }));
        }
    }
    for seat in &after.seats {
        let agent = &seat.agent;
        if became(agent, Tone::Work) {
            all.push(Flight { from: None, to: agent.id.clone(), back: false, tone: Tone::Work });
        } else if became(agent, Tone::Ok) && tones.contains_key(agent.id.as_str()) {
            all.push(Flight { from: None, to: agent.id.clone(), back: true, tone: Tone::Ok });
        }
        let new = seat.helpers.iter().filter(|helper| !tones.contains_key(helper.id.as_str()));
        all.extend(new.map(|helper| Flight { from: Some(agent.id.clone()), to: helper.id.clone(), back: false, tone: Tone::Work }));
    }
    (all, finished)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::protocol;

    const NOW: f64 = 10_000_000.0;

    fn state(sessions: &Value, runs: &Value) -> State {
        let mut state = State::default();
        for message in [json!({ "t": "hello", "sessions": sessions }), json!({ "t": "teams", "state": { "teams": [], "runs": runs } })] {
            state.hear(&protocol::parse(&message.to_string()).expect("a message"));
        }
        state
    }

    fn session(id: &str, changes: &Value) -> Value {
        let mut session =
            json!({ "id": id, "name": id, "state": "wait", "lastMessage": "", "permissions": [], "subagents": [], "turns": 1, "lastSeq": 0, "createdAt": 1, "stateSince": NOW });
        for (key, value) in changes.as_object().expect("an object") {
            session[key] = value.clone();
        }
        session
    }

    fn run(steps: [&str; 2]) -> Value {
        let members: Vec<Value> = ["build", "check"].iter().zip(steps).map(|(id, step)| json!({ "memberId": id, "step": step, "sessionId": format!("s-{id}") })).collect();
        let crew = json!({ "lead": { "name": "Lena" }, "cwd": "/app", "members": [
            { "id": "build", "name": "Builder", "job": "Builds", "after": [] }, { "id": "check", "name": "Checker", "job": "Checks", "after": ["build"] } ] });
        json!([{ "id": "r1", "teamId": "t1", "teamName": "Release", "at": 1, "task": "", "leadSessionId": "s-lead", "members": members, "crew": crew }])
    }

    fn crew() -> Vec<Value> {
        ["lead", "build", "check"]
            .iter()
            .map(|member| session(&format!("s-{member}"), &json!({ "team": { "runId": "r1", "teamId": "t1", "name": "Release", "member": member } })))
            .collect()
    }

    fn seen(state: &State) -> People {
        seen_after(state, None)
    }

    fn seen_after(state: &State, before: Option<&People>) -> People {
        let plan = |run: &TeamRun| {
            let mut plan = TeamInput::default();
            if let Some(crew) = &run.crew {
                (plan.lead, plan.members) = (crew.lead.clone(), crew.members.clone());
            }
            plan
        };
        people(state, plan, NOW, before)
    }

    #[test]
    fn a_pipeline_is_shown_once_with_its_agents_in_order() {
        let mut sessions = crew();
        sessions.push(session("alone", &json!({ "state": "work", "lastMessage": "Reads the code. Runs the tests." })));
        let people = seen(&state(&json!(sessions), &run(["done", "started"])));
        let stages: Vec<Vec<(&str, Tone)>> = people.runs[0].stages.iter().map(|stage| stage.iter().map(|agent| (agent.name.as_str(), agent.tone)).collect()).collect();
        assert_eq!(stages, [vec![("Lena", Tone::Ok)], vec![("Builder", Tone::Ok)], vec![("Checker", Tone::Work)]]);
        assert_eq!(people.seats.len(), 1, "its sessions are not shown beside it");
        assert_eq!((people.seats[0].agent.tone, people.seats[0].agent.says), (Tone::Work, ""), "what it says is read in its session");
        assert_eq!(people.count(Tone::Work), 2);
    }

    #[test]
    fn what_is_put_away_or_closed_is_not_there_and_what_was_left_alone_steps_back() {
        let sessions = json!([
            session("away", &json!({ "resting": true })),
            session("off", &json!({ "state": "closed" })),
            session("old", &json!({ "stateSince": 1 })),
            session("new", &json!({})),
            session("asks", &json!({ "state": "perm", "stateSince": 1, "permissions": [{ "requestId": "r", "tool": "Bash" }] })),
        ]);
        let people = seen(&state(&sessions, &json!([])));
        let calm: HashMap<&str, bool> = people.seats.iter().map(|seat| (seat.agent.id.as_str(), seat.calm)).collect();
        assert_eq!(calm, HashMap::from([("old", true), ("new", false), ("asks", false)]));
        let asks = people.seats.iter().find(|seat| seat.agent.id == "asks").expect("it is there");
        assert_eq!(asks.agent.says, t().swarm.asks);
    }

    #[test]
    fn the_work_passes_from_a_step_to_the_next() {
        let (first, second) = (seen(&state(&json!(crew()), &run(["started", "waiting"]))), seen(&state(&json!(crew()), &run(["done", "started"]))));
        let (all, finished) = flights(&first, &second);
        assert_eq!(all, [Flight { from: Some("r1/build".into()), to: "r1/check".into(), back: false, tone: Tone::Ok }]);
        assert!(!finished);
        let (all, finished) = flights(&second, &seen(&state(&json!(crew()), &run(["done", "done"]))));
        assert!(finished && all == [Flight { from: None, to: "r1/lead".into(), back: true, tone: Tone::Ok }]);
        assert!(!seen(&state(&json!(crew()), &run(["done", "done"]))).runs[0].calm, "it stays where it is for a while");
        assert!(flights(&second, &second).0.is_empty());
    }

    #[test]
    fn a_session_and_its_sub_agents_come_from_where_they_were_started() {
        let helped = session("a", &json!({ "state": "work", "subagents": [{ "id": "h1", "name": "Explorer", "type": "Explore" }] }));
        let (all, _) = flights(&People::default(), &seen(&state(&json!([helped]), &json!([]))));
        let from: Vec<_> = all.iter().map(|flight| (flight.from.as_deref(), flight.to.as_str())).collect();
        assert_eq!(from, [(None, "a"), (Some("a"), "a/h1")]);
    }

    #[test]
    fn a_session_that_comes_or_goes_sends_no_other_to_rest_nor_back() {
        let old = |at: usize| session(&format!("old{at}"), &json!({ "stateSince": at }));
        let look = |more: &[Value], before: Option<&People>| {
            let sessions: Vec<Value> = (0..12).map(old).chain(more.iter().cloned()).collect();
            seen_after(&state(&json!(sessions), &json!([])), before)
        };
        let scene = |people: &People| people.seats.iter().map(|seat| seat.agent.id.clone()).filter(|id| id != "test").collect::<Vec<_>>();
        let first = look(&[], None);
        assert_eq!((first.seats.len(), first.resting.len()), (6, 6));
        let test = session("test", &json!({ "state": "work" }));
        let with = look(std::slice::from_ref(&test), Some(&first));
        assert_eq!((scene(&with), with.seats.len()), (scene(&first), 7), "it comes beside them");
        let without = look(&[], Some(&with));
        assert_eq!(without, first, "nobody takes its place");
        assert_eq!(look(&[test], Some(&without)), with, "it comes back to it");
        let left = look(&[session("test", &json!({ "stateSince": 1 }))], Some(&with));
        assert!(scene(&left) == scene(&first) && left.resting.iter().any(|agent| agent.id == "test"), "left alone, it goes to rest itself");
    }

    #[test]
    fn the_latest_are_kept_and_those_at_work_before_them() {
        let idle = (0..120).map(|at| session(&format!("i{at}"), &json!({ "stateSince": at })));
        let sessions: Vec<Value> = std::iter::once(session("busy", &json!({ "state": "work", "stateSince": 0 }))).chain(idle).collect();
        let people = seen(&state(&json!(sessions), &json!([])));
        assert_eq!((people.sessions(), people.seats.len()), (MOST_SESSIONS, SOME));
        let there = |id: &str| people.everyone().any(|agent| agent.id == id);
        assert!(there("busy") && there("i119") && !there("i3"));
        assert!(people.seats.iter().any(|seat| seat.agent.id == "busy"));
        assert_eq!(people.resting[0].id, "i114", "the latest first, after those of the scene");
    }
}
