//! Who takes part in a run and what its conversation tells, before any drawing (`peopleOf`, `eventText` and what
//! `Thread` leaves out in `src/command/TeamSalon.tsx`).

use snowkite_core::help::format::without_marks;
use snowkite_core::protocol::{KoPolicy, LibraryAgent, MemberStep, PostKind, Session, Team, TeamMember, TeamPost, TeamRun, TeamRunMember, TeamWait, Verdict};
use snowkite_core::rules::plain_formats::without_formats;
use snowkite_core::rules::search::fold_query;
use snowkite_core::rules::teams::{MAX_RECRUIT_KOS, can_skip};
use snowkite_core::state::list::labels::{is_running, state_label};
use snowkite_core::state::list::queue::{AttentionKind, Seen, attention_kind};
use snowkite_core::state::teams::agents::agent_of;
use snowkite_core::state::teams::graph::LEAD;
use snowkite_core::state::teams::runs::ko_taken_by;
use snowkite_core::words::t;

use crate::screens::pipelines::graph::wait_name;

/// `MAX_SEND_BACKS`, shared/teams.ts: a step sent back more often is left where it is.
const MOST_SENT_BACK: u64 = 10;
/// Messages of the same author this close are drawn as one, in milliseconds.
const FOLLOWS: f64 = 5.0 * 60_000.0;
/// A step that starts this soon after another ended takes over from it.
const RELAYS: f64 = 60_000.0;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub job: String,
    /// none for the lead
    pub step: Option<MemberStep>,
    pub session: Option<String>,
    /// what it was asked to do
    pub part: String,
    pub after: Vec<String>,
    /// what the wait before it is called
    pub pause: Option<String>,
    /// its agent of the library
    pub agent: Option<String>,
    pub blocked: Vec<String>,
    /// what blocks it was told before
    pub blocked_again: bool,
    /// why it gave a KO
    pub ko: Option<String>,
    /// an agent is on its KO
    pub taken: bool,
    /// the names of the steps its KO holds, with nobody on it
    pub holds: Vec<String>,
    /// a script step, with no session: its command, empty once the run's copy of it is gone
    pub script: Option<String>,
    /// it waits for the user's own go
    pub asks_go: bool,
    /// added during the run and stopped: the user may go on without it
    pub skippable: bool,
    pub skipped: bool,
    /// its KO sent recruits back as many times as it can
    pub worn_out: bool,
}

impl Person {
    pub fn own<'a>(&self, sessions: &'a [Session]) -> Option<&'a Session> {
        let id = self.session.as_ref()?;
        sessions.iter().find(|session| session.id == *id)
    }

    pub fn is(&self, step: MemberStep) -> bool {
        self.step == Some(step)
    }

    /// What pressing it does, in words.
    pub fn opens(&self) -> String {
        let words = &t().teams.flow;
        if self.script.is_some() { (words.open_script)(&self.name) } else { (words.open_of)(&self.name) }
    }
}

/// The lead, then every step of the run in its order. The run's own copy of the pipeline comes before what the pipeline is now.
pub fn people_of(run: &TeamRun, team: Option<&Team>, agents: &[LibraryAgent]) -> Vec<Person> {
    let crew = run.crew.as_ref();
    let plan: Option<&[TeamMember]> = crew.map(|crew| &crew.members[..]).or(team.map(|team| &team.input.members[..]));
    let lead_name = crew.map(|crew| &crew.lead.name).or(team.map(|team| &team.input.lead.name));
    let words = &t().teams;
    let some = |name: &String| Some(name.clone()).filter(|name| !name.is_empty());
    let beside = |person: Person| if fold_query(&person.job) == fold_query(&person.name) { Person { job: String::new(), ..person } } else { person };
    let lead = Person {
        id: LEAD.to_owned(),
        name: lead_name.and_then(some).or(run.lead_name.as_ref().and_then(some)).unwrap_or_else(|| words.list.lead.to_owned()),
        job: words.list.lead.to_owned(),
        session: run.lead_session_id.clone(),
        ..Person::default()
    };
    let known = |id: &str| plan.and_then(|plan| plan.iter().find(|member| member.id == id));
    let members = run.members.iter().map(|member| {
        let known_as = known(&member.member_id);
        let agent = known_as.and_then(|own| own.agent.clone());
        let role = agent_of(agents, agent.as_deref()).map(|agent| agent.agent.role.clone()).filter(|role| !role.is_empty());
        let frozen = || crew.and_then(|crew| crew.agents.get(agent.as_ref()?)).map(|agent| agent.role.clone()).filter(|role| !role.is_empty());
        let script = known_as.and_then(|own| own.script.as_ref()).map(|script| script.command.clone());
        let job = role.or_else(frozen).or(known_as.and_then(|own| some(&own.job))).or(script.as_ref().map(|_| words.flow.script.to_owned()));
        let ko = (member.step == MemberStep::Done && member.verdict == Some(Verdict::Ko)).then(|| member.reason.clone().unwrap_or_default());
        let taken = ko.is_some() && plan.is_some_and(|plan| takers(plan, &run.members, member));
        let holds = plan.filter(|_| ko.is_some() && !taken).map(|plan| held(plan, run, &member.member_id)).unwrap_or_default();
        // what the pipeline is now does not count: only the run's copy says whom a step waits for
        let wait = crew.and_then(|crew| crew.members.iter().find(|own| own.id == member.member_id)).and_then(|own| own.wait.as_ref());
        Person {
            id: member.member_id.clone(),
            name: known_as.and_then(|own| some(&own.name)).or(member.name.as_ref().and_then(some)).unwrap_or_else(|| member.member_id.clone()),
            job: job.unwrap_or_default(),
            step: Some(member.step.clone()),
            session: member.session_id.clone(),
            part: known_as.map(|own| own.prompt.clone()).unwrap_or_default(),
            after: known_as.map(|own| own.after.clone()).unwrap_or_default(),
            pause: known_as.and_then(|own| own.wait.as_ref()).map(wait_name),
            agent,
            blocked: member.blocked.clone().unwrap_or_default(),
            blocked_again: member.blocked_again == Some(true),
            ko,
            taken,
            holds,
            script: script.or(member.script.as_ref().map(|_| String::new())),
            skippable: plan.is_some_and(|plan| can_skip(plan, member)),
            skipped: member.skipped == Some(true),
            worn_out: member.verdict == Some(Verdict::Ko) && member.kos.unwrap_or(0) >= MAX_RECRUIT_KOS,
            asks_go: member.step == MemberStep::Ready && matches!(wait, None | Some(TeamWait::You { .. })),
        }
    });
    std::iter::once(lead).chain(members).map(beside).collect()
}

/// Whether a step is at work on this one's KO (`koTakers`).
fn takers(plan: &[TeamMember], members: &[TeamRunMember], ko: &TeamRunMember) -> bool {
    if let Some(redone) = &ko.takes_back {
        return !redone.is_empty();
    }
    let id = &ko.member_id;
    members
        .iter()
        .filter(|each| each.member_id != *id && matches!(each.step, MemberStep::Started | MemberStep::Blocked | MemberStep::Interrupted))
        .any(|each| each.return_to.as_ref() == Some(id) || plan.iter().any(|own| own.id == each.member_id && own.after_ko.iter().flatten().any(|from| from == id)))
}

/// The names of the steps this KO keeps from starting (`heldByKo`).
fn held(plan: &[TeamMember], run: &TeamRun, ko: &str) -> Vec<String> {
    if plan.iter().any(|own| own.id == ko && own.on_ko == Some(KoPolicy::Continue)) {
        return vec![];
    }
    let waits = |member: &&TeamRunMember| matches!(member.step, MemberStep::Waiting | MemberStep::Ready) || member.takes_back.is_some();
    run.members
        .iter()
        .filter(waits)
        .filter_map(|member| plan.iter().find(|own| own.id == member.member_id && own.after.iter().any(|after| after == ko)))
        .map(|own| own.name.clone())
        .collect()
}

pub fn can_send_back(member: &TeamRunMember) -> bool {
    matches!(member.step, MemberStep::Done | MemberStep::Failed) && member.sent_back.unwrap_or(0) < MOST_SENT_BACK
}

/// How someone stands, for the head of the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Asking,
    Failed,
    Working,
    Waiting,
    Done,
}

pub fn standing(person: &Person, own: Option<&Session>, seen: &Seen) -> Standing {
    if person.skippable {
        return Standing::Asking;
    }
    if person.is(MemberStep::Failed) || (person.ko.is_some() && !person.taken) {
        return Standing::Failed;
    }
    if person.is(MemberStep::Blocked) || person.is(MemberStep::Interrupted) || person.asks_go {
        return Standing::Asking;
    }
    match own.and_then(|own| attention_kind(own, seen)) {
        Some(AttentionKind::Permission | AttentionKind::Question) => return Standing::Asking,
        Some(AttentionKind::Error) => return Standing::Failed,
        _ => {}
    }
    if own.is_some_and(is_running) || (person.script.is_some() && person.is(MemberStep::Started)) {
        return Standing::Working;
    }
    if person.is(MemberStep::Waiting) || person.is(MemberStep::Ready) { Standing::Waiting } else { Standing::Done }
}

pub fn step_words(step: &MemberStep) -> &'static str {
    let words = &t().teams.run.steps;
    match step {
        MemberStep::Ready => words.ready,
        MemberStep::Started => words.started,
        MemberStep::Blocked => words.blocked,
        MemberStep::Done => words.done,
        MemberStep::Failed => words.failed,
        MemberStep::Interrupted => words.interrupted,
        _ => words.waiting,
    }
}

/// Where someone stands, in words: "" for a lead with no session.
pub fn standing_words(person: &Person, own: Option<&Session>, seen: &Seen) -> String {
    if person.is(MemberStep::Ready) {
        return t().teams.run.steps.ready.to_owned();
    }
    if person.ko.is_some() {
        return t().teams.flow.ko.to_owned();
    }
    if person.skipped {
        return t().teams.flow.skipped.to_owned();
    }
    let started = person.is(MemberStep::Started);
    if person.script.is_some() && started {
        return t().teams.flow.running.to_owned();
    }
    match own {
        Some(own) if person.step.is_none() || started => state_label(own, attention_kind(own, seen)).to_owned(),
        _ => person.step.as_ref().map(step_words).unwrap_or_default().to_owned(),
    }
}

/// Whether an agent writes now: told under the conversation.
pub fn types(own: &Session) -> bool {
    use snowkite_core::protocol::SessionState::{Starting, Work};
    matches!(own.state, Work | Starting) && own.permissions.is_empty()
}

/// A line of the conversation. Numbers are places in the posts of the run.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// something that happened, in the middle
    Event(usize),
    /// a step that ended and those that took over at once
    Relay(usize, Vec<String>),
    /// a KO and those sent back to work on it
    KoTaken(usize, Vec<String>),
    /// steps that may start
    Unlock(usize),
    /// words; `follows`: right after others of the same author
    Message { post: usize, follows: bool },
}

impl Line {
    pub fn post(&self) -> usize {
        match self {
            Self::Event(post) | Self::Relay(post, _) | Self::KoTaken(post, _) | Self::Unlock(post) | Self::Message { post, .. } => *post,
        }
    }
}

pub fn speaks(post: &TeamPost) -> bool {
    match post.kind {
        PostKind::Say | PostKind::Message | PostKind::User => true,
        PostKind::SentBack => post.text.as_ref().is_some_and(|text| !text.is_empty()),
        _ => false,
    }
}

/// The user's own words, those of a work sent back included.
pub fn is_mine(post: &TeamPost) -> bool {
    post.kind == PostKind::User || (post.kind == PostKind::SentBack && post.from.is_none())
}

fn has_text(post: &TeamPost) -> bool {
    post.text.as_ref().is_some_and(|text| !text.is_empty())
}

pub fn lines(posts: &[TeamPost], people: &[Person]) -> Vec<Line> {
    let some = |post: &TeamPost| post.members.as_ref().is_some_and(|members| !members.is_empty());
    let relayed = |at: usize| {
        let previous = at.checked_sub(1).and_then(|before| posts.get(before));
        posts.get(at).is_some_and(|post| {
            post.kind == PostKind::Unlock && some(post) && previous.is_some_and(|previous| previous.kind == PostKind::Done && some(previous) && post.at - previous.at < RELAYS)
        })
    };
    let mut lines = vec![];
    for (at, post) in posts.iter().enumerate() {
        // told by the line before, by who takes over, or by the card that asks for the go
        let ready = |id: &String| people.iter().any(|person| person.id == *id && person.is(MemberStep::Ready));
        let told = match post.kind {
            PostKind::Go => !has_text(post),
            PostKind::Returned => true,
            PostKind::Waits => !has_text(post) && post.members.as_ref().is_some_and(|members| members.iter().all(ready)),
            _ => relayed(at),
        };
        if told {
            continue;
        }
        if post.kind == PostKind::Done && some(post) && relayed(at + 1) {
            lines.push(Line::Relay(at, posts[at + 1].members.clone().unwrap_or_default()));
            continue;
        }
        if post.kind == PostKind::Unlock && some(post) {
            lines.push(Line::Unlock(at));
            continue;
        }
        let takers = ko_taken_by(posts, at);
        if !takers.is_empty() {
            lines.push(Line::KoTaken(at, takers));
            continue;
        }
        if !speaks(post) {
            lines.push(Line::Event(at));
            continue;
        }
        let previous = at.checked_sub(1).map(|before| &posts[before]).filter(|previous| speaks(previous));
        let follows = previous.is_some_and(|previous| previous.from == post.from && is_mine(previous) == is_mine(post) && post.at - previous.at < FOLLOWS);
        lines.push(Line::Message { post: at, follows });
    }
    lines
}

fn person<'a>(people: &'a [Person], id: &str) -> Option<&'a Person> {
    people.iter().find(|person| person.id == id)
}

/// The names of these steps, one after the other.
pub fn names(people: &[Person], ids: &[String]) -> String {
    ids.iter().map(|id| person(people, id).map_or(id.as_str(), |person| &person.name)).collect::<Vec<_>>().join(", ")
}

/// What something that happened says.
pub fn event_text(post: &TeamPost, people: &[Person]) -> String {
    let words = &t().teams.salon;
    let own: Vec<String> = post.from.iter().cloned().collect();
    let ids = post.members.as_ref().unwrap_or(&own);
    let who = names(people, ids);
    let who = who.as_str();
    let count = ids.len() as f64;
    let text = post.text.as_deref().unwrap_or_default();
    match post.kind {
        PostKind::Unlock => (words.starts)(who, count),
        PostKind::Waits if text.is_empty() => (words.waits_go)(who),
        PostKind::Waits => (words.waits_for)(who, text),
        PostKind::Event => (words.met)(who, text.split('\n').next().unwrap_or_default()),
        PostKind::Late => (words.late)(who, text),
        PostKind::Done if ids.is_empty() => words.all_done.to_owned(),
        PostKind::Done => (words.part_done)(who, count),
        // a script has no session to be interrupted
        PostKind::Interrupted if ids.iter().all(|id| person(people, id).is_some_and(|person| person.script.is_some())) => (words.cut)(who),
        PostKind::Interrupted => (words.interrupted)(who),
        PostKind::Resumed => (words.resumed)(who),
        PostKind::Reopened => words.reopened.to_owned(),
        PostKind::SentBack => (words.sent_back)(&names(people, post.members.as_deref().unwrap_or_default()), text),
        PostKind::Returned => (words.returned)(&names(people, post.members.as_deref().unwrap_or_default())),
        PostKind::Go => (words.go_with)(who, text),
        PostKind::Declined => (words.declined)(who, text),
        PostKind::Blocked => (words.blocked)(who),
        PostKind::Cut => (words.cut)(who),
        PostKind::Halted => words.halted.to_owned(),
        PostKind::Continued => words.continued.to_owned(),
        PostKind::Ko => (words.ko)(who, text),
        PostKind::Recruited => (words.recruited)(&names(people, &own), count, text),
        PostKind::Skipped => (words.skipped)(who),
        PostKind::Seat => (words.seat)(who, text),
        _ => (words.failed)(who, &without_marks(&without_formats(text))),
    }
}
