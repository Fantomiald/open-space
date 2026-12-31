//! Where the runs of the pipelines stand (`src/state/teams.ts`): what each waits for, which sessions they are, and
//! what the room tells of them.

use std::collections::{BTreeMap, HashSet};

use super::edit::shape;
use super::graph::{self, LEAD};
use crate::help::format::without_marks;
use crate::protocol::PostKind::{Done, Event, Go, Ko, Message, Resumed, Say, SentBack, Unlock};
use crate::protocol::{MemberStep, PullRequestState, ScriptOutcome, Session, SessionState, TeamPost, TeamRun, TeamRunMember, TeamWait, Verdict};
use crate::rules::cut_markdown::fence_after;
use crate::rules::mentions::Names;
use crate::rules::teams::{MAX_RECRUIT_KOS, can_skip};
use crate::rules::{js, once, plain_formats::without_formats};
use crate::state::thread::feed::{PublishedPage, page_copy};

/// The last event of each session the user has seen.
pub type Seen = BTreeMap<String, u64>;

/// Why a session needs the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attention {
    Permission,
    Question,
    Finished,
    Error,
}

/// `attentionKind` of `src/state/queue.ts`.
pub fn attention_kind(session: &Session, seen: &Seen) -> Option<Attention> {
    let asked = session.permissions.first();
    if session.state == SessionState::Perm || asked.is_some() {
        let question = asked.is_some_and(|asked| asked.questions.is_some() || asked.secrets.is_some());
        return Some(if question { Attention::Question } else { Attention::Permission });
    }
    let unseen = session.unread || session.quiet_from.unwrap_or(session.last_seq) > seen.get(&session.id).copied().unwrap_or(0);
    let paused = session.state == SessionState::Wait && session.paused_until.is_some();
    match session.state {
        SessionState::Error => unseen.then_some(Attention::Error),
        SessionState::Wait if session.turns > 0 && !paused && unseen => Some(if session.turn_failed { Attention::Error } else { Attention::Finished }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Working,
    Asking,
    Waiting,
    Failed,
    Resting,
    Halted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunReason {
    Permission,
    Question,
    Go,
    Blocked,
    Interrupted,
    Answer,
    Ko,
    Halted,
    Working,
    Failed,
    Waiting,
    Finished,
    Resting,
}

impl RunReason {
    pub fn needs_user(self) -> bool {
        matches!(self, Self::Permission | Self::Question | Self::Go | Self::Blocked | Self::Interrupted | Self::Answer | Self::Ko)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunProgress {
    pub reason: RunReason,
    /// the steps concerned, `LEAD` for the lead
    pub members: Vec<String>,
}

fn ended(run: &TeamRun) -> bool {
    run.ended == Some(true)
}

pub fn failed_member(run: &TeamRun) -> Option<&TeamRunMember> {
    run.members.iter().find(|member| member.step == MemberStep::Failed)
}

/// A script step at work: it has no session to read, its step says it.
pub fn script_runs(member: &TeamRunMember) -> bool {
    member.step == MemberStep::Started && member.script.is_some()
}

/// How the last run of a script step ended; none while it runs, or when it was cut or could not start.
pub fn script_end(member: Option<&TeamRunMember>) -> Option<&ScriptOutcome> {
    let member = member.filter(|member| member.step != MemberStep::Started)?;
    // a run is recorded from its start with no code and no time: an outcome has one of the two
    member.script.as_ref().filter(|outcome| outcome.code.is_some() || outcome.ms > 0.0)
}

/// What an agent said last, whole: not the caption of a file or a card it sent after.
pub fn handed_in<'a>(run: &'a TeamRun, member: &str) -> Option<&'a str> {
    let said =
        |post: &&TeamPost| matches!(post.kind, Say | Message) && post.from.as_deref() == Some(member) && post.files.as_ref().is_none_or(Vec::is_empty) && post.result.is_none();
    run.feed.iter().flatten().rev().filter(said).find_map(|post| post.text.as_deref().filter(|text| !text.is_empty()))
}

/// The pages the agents of a run published in its room, the latest first.
pub fn room_pages(posts: &[TeamPost]) -> Vec<PublishedPage> {
    let pages = posts.iter().rev().filter_map(|post| post.page.as_ref());
    pages.map(|page| PublishedPage { url: page.url.clone(), title: page.title.clone(), copy: page_copy(page.bundle.as_deref(), page.stored.as_deref(), "") }).collect()
}

/// What a message says to each: a paragraph that opens on a name starts a part of its own.
pub fn addressed_parts(text: &str, names: &Names) -> Vec<String> {
    let mut parts = vec![vec![]];
    let (mut fence, mut after_blank) = ("", false);
    for line in text.split('\n') {
        if fence.is_empty() && after_blank && line.starts_with('@') && names.find(line).first().is_some_and(|named| named.start == 0) {
            parts.push(vec![]);
        }
        parts.last_mut().expect("never empty").push(line);
        fence = fence_after(fence, line);
        after_blank = js::trim(line).is_empty();
    }
    parts.into_iter().map(|lines| js::trim(&lines.join("\n")).to_owned()).filter(|part| !part.is_empty()).collect()
}

/// How the run a script's post tells of ended: only its last run is kept, so an earlier post is its words alone.
pub fn post_outcome<'a>(run: &'a TeamRun, post: &TeamPost) -> Option<&'a ScriptOutcome> {
    let last = run.feed.iter().flatten().rfind(|each| each.kind == Say && each.from == post.from)?;
    let outcome = script_end(run.members.iter().find(|each| Some(&each.member_id) == post.from.as_ref()))?;
    (last.id == post.id && Some(js::trim(&outcome.output)) == post.text.as_deref()).then_some(outcome)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct LiveCounts {
    pub live: usize,
    pub asking: usize,
    pub failed: usize,
}

pub fn live_counts(team: &str, runs: &[TeamRun], sessions: &[Session], seen: &Seen) -> LiveCounts {
    let mut counts = LiveCounts::default();
    for run in runs.iter().filter(|run| run.team_id == team && !ended(run)) {
        counts.live += 1;
        match run_state(Some(run), sessions, seen) {
            RunState::Asking => counts.asking += 1,
            RunState::Failed => counts.failed += 1,
            _ => {}
        }
    }
    counts
}

fn by_id<'a>(sessions: &'a [Session], id: Option<&str>) -> Option<&'a Session> {
    sessions.iter().find(|session| Some(session.id.as_str()) == id)
}

/// The sessions of a run: its lead's, then its agents'.
pub fn run_sessions<'a>(run: &TeamRun, sessions: &'a [Session]) -> Vec<&'a Session> {
    let ids = std::iter::once(&run.lead_session_id).chain(run.members.iter().map(|member| &member.session_id));
    ids.filter_map(|id| by_id(sessions, id.as_deref())).collect()
}

pub fn run_state(run: Option<&TeamRun>, sessions: &[Session], seen: &Seen) -> RunState {
    let Some(run) = run.filter(|run| !ended(run)) else { return RunState::Resting };
    if run.halted == Some(true) {
        return RunState::Halted;
    }
    match run_progress(run, sessions, seen).reason {
        reason if reason.needs_user() => RunState::Asking,
        RunReason::Working => RunState::Working,
        RunReason::Waiting => RunState::Waiting,
        RunReason::Failed => RunState::Failed,
        _ => RunState::Resting,
    }
}

fn watches_pull_request(session: &Session) -> bool {
    session.pull_requests.iter().flatten().any(|link| link.watched && link.state != PullRequestState::Merged && link.state != PullRequestState::Closed)
}

/// The steps a KO holds with nobody on it (`koPending`).
fn ko_pending(run: &TeamRun) -> Vec<String> {
    let Some(crew) = &run.crew else { return Vec::new() };
    let team: graph::Team = shape(crew);
    let drawn = drawn(run);
    // one whose KO sends nobody back any more waits for the user, whether it holds a step or not
    let worn_out = run.members.iter().filter(|member| member.verdict == Some(Verdict::Ko) && member.kos.unwrap_or(0) >= MAX_RECRUIT_KOS).map(|member| member.member_id.clone());
    let holding = once(drawn.members.iter().flat_map(|member| graph::held_by_ko(&team, &drawn, &member.member_id)).chain(worn_out));
    holding.into_iter().filter(|id| !graph::ko_taken(&team, &drawn, id)).collect()
}

/// A run as the drawing reads it. Written out, field by field: what a run does not say is `null`, which the drawing's
/// yes or no would not read.
pub fn drawn(run: &TeamRun) -> graph::Run {
    let members = run.members.iter().map(|member| graph::RunMember {
        member_id: member.member_id.clone(),
        step: member.step.as_str().to_owned(),
        verdict: member.verdict.as_ref().map(|verdict: &Verdict| verdict.as_str().to_owned()),
        reason: member.reason.clone(),
        late: member.late == Some(true),
        approved: member.approved == Some(true),
        return_to: member.return_to.clone(),
        takes_back: member.takes_back.clone(),
    });
    graph::Run {
        id: run.id.clone(),
        team_id: run.team_id.clone(),
        team_name: run.team_name.clone(),
        members: members.collect(),
        crew: run.crew.as_ref().map(shape),
        ended: ended(run),
        halted: run.halted == Some(true),
    }
}

/// Whether a step that is ready waits for the user's go.
fn asks_user(run: &TeamRun, member: &TeamRunMember) -> bool {
    if member.step != MemberStep::Ready {
        return false;
    }
    let wait = run.crew.iter().flat_map(|crew| &crew.members).find(|each| each.id == member.member_id).and_then(|each| each.wait.as_ref());
    matches!(wait, None | Some(TeamWait::You { .. }))
}

pub fn run_progress(run: &TeamRun, sessions: &[Session], seen: &Seen) -> RunProgress {
    let own = run_sessions(run, sessions);
    let at = |reason, members: Vec<&TeamRunMember>| RunProgress { reason, members: members.iter().map(|member| member.member_id.clone()).collect() };
    let such = |test: &dyn Fn(&TeamRunMember) -> bool| run.members.iter().filter(|member| test(member)).collect::<Vec<_>>();
    for (kind, reason) in [(Attention::Permission, RunReason::Permission), (Attention::Question, RunReason::Question)] {
        let id_of = |session: &&Session| {
            let member = run.members.iter().find(|member| member.session_id.as_ref() == Some(&session.id));
            member.map_or_else(|| LEAD.to_owned(), |member| member.member_id.clone())
        };
        let asking: Vec<String> = own.iter().filter(|session| attention_kind(session, seen) == Some(kind)).map(id_of).collect();
        if !asking.is_empty() {
            return RunProgress { reason, members: asking };
        }
    }
    let ko = ko_pending(run);
    let by_ko = || RunProgress { reason: RunReason::Ko, members: ko.clone() };
    if run.halted == Some(true) {
        return if ko.is_empty() { at(RunReason::Halted, vec![]) } else { by_ko() };
    }
    let ready = such(&|member| asks_user(run, member));
    if !ready.is_empty() {
        return at(RunReason::Go, ready);
    }
    for (step, reason) in [(MemberStep::Blocked, RunReason::Blocked), (MemberStep::Interrupted, RunReason::Interrupted)] {
        // a recruit that failed holds what follows until the user says what to do, as one that was cut
        let failed =
            |member: &TeamRunMember| step == MemberStep::Interrupted && member.step == MemberStep::Failed && run.crew.as_ref().is_some_and(|crew| can_skip(&crew.members, member));
        let stuck = such(&|member| member.step == step || failed(member));
        if !stuck.is_empty() {
            return at(reason, stuck);
        }
    }
    let lead = by_id(sessions, run.lead_session_id.as_deref());
    if !lead.is_some_and(Session::working) {
        if !ko.is_empty() {
            return by_ko();
        }
        let silent = such(&|member| {
            let session = by_id(sessions, member.session_id.as_deref());
            member.step == MemberStep::Started
                && member.nudged == Some(true)
                && session.is_some_and(|session| session.state == SessionState::Wait && !session.working() && !watches_pull_request(session))
        });
        if !silent.is_empty() {
            return at(RunReason::Answer, silent);
        }
    }
    if own.iter().any(|session| session.working()) || run.members.iter().any(script_runs) {
        return at(RunReason::Working, vec![]);
    }
    let failed = such(&|member| member.step == MemberStep::Failed);
    if !failed.is_empty() {
        return at(RunReason::Failed, failed);
    }
    if run.members.iter().any(|member| !matches!(member.step, MemberStep::Done | MemberStep::Failed)) {
        return at(RunReason::Waiting, such(&|member| matches!(member.step, MemberStep::Ready | MemberStep::Started)));
    }
    let finished = lead.is_some_and(|lead| attention_kind(lead, seen) == Some(Attention::Finished));
    at(if finished { RunReason::Finished } else { RunReason::Resting }, vec![])
}

/// A session hidden by its automaton or pipeline is shown only while it asks something or has failed.
pub fn not_hidden(session: &Session) -> bool {
    !session.hidden || matches!(session.state, SessionState::Perm | SessionState::Error)
}

/// The sessions the list, the status panel and the "for you" count show: not those of a closed pipeline run, nor the
/// hidden ones. `kept`: the closed runs looked at all the same.
pub fn outside_ended_runs<'a>(sessions: &'a [Session], runs: &[TeamRun], kept: &HashSet<String>) -> Vec<&'a Session> {
    let gone = |run: &TeamRun| ended(run) && !kept.contains(&run.id);
    let listed = |session: &&Session| {
        not_hidden(session)
            && session.team.as_ref().is_none_or(|tag| match runs.iter().find(|run| run.id == tag.run_id) {
                Some(run) => !gone(run),
                None => session.state != SessionState::Closed,
            })
    };
    sessions.iter().filter(listed).collect()
}

/// The steps a KO sent back to work: read from the posts after it, up to the next KO of the same step.
pub fn ko_taken_by(posts: &[TeamPost], index: usize) -> Vec<String> {
    let Some(ko) = posts.get(index).filter(|post| post.kind == Ko) else { return Vec::new() };
    let own = posts[index + 1..].iter().take_while(|post| !(post.kind == Ko && post.from == ko.from));
    once(own.filter(|post| post.kind == SentBack && post.from == ko.from).flat_map(|post| post.members.iter().flatten().cloned()))
}

/// When a step of a run started and ended, as far as the run and its session say.
pub fn member_span(run: &TeamRun, member: &TeamRunMember, session: Option<&Session>) -> (Option<f64>, Option<f64>) {
    if matches!(member.step, MemberStep::Waiting | MemberStep::Ready) {
        return (None, None);
    }
    if let Some(script) = &member.script {
        let started = member.started_at.unwrap_or(run.at);
        return (Some(started), (member.step != MemberStep::Started).then_some(started + script.ms));
    }
    let posts = || run.feed.iter().flatten();
    let names = |post: &TeamPost| post.members.iter().flatten().any(|each| each == &member.member_id);
    let starts = |post: &&TeamPost| matches!(post.kind, Unlock | Go | Event | SentBack | Resumed) && names(post);
    let from = posts().rfind(starts).map_or(run.at, |post| post.at);
    if member.step == MemberStep::Started {
        return (Some(from), None);
    }
    let ends = |post: &&TeamPost| post.at >= from && ((post.kind == Ko && post.from.as_ref() == Some(&member.member_id)) || (post.kind == Done && names(post)));
    let quiet = session.filter(|session| !matches!(session.state, SessionState::Work | SessionState::Starting | SessionState::Perm));
    (Some(from), posts().rfind(ends).map(|post| post.at).or(quiet.map(|session| session.state_since)))
}

/// The last plain sentence of what an agent said, `most` characters at the most.
pub fn last_sentence(text: &str, most: usize) -> String {
    let flat = without_marks(&without_formats(text));
    let mut sentences = Vec::new();
    let mut start = 0;
    for (at, _) in flat.match_indices(' ') {
        if flat[..at].ends_with(['.', '!', '?']) {
            sentences.push(&flat[start..at]);
            start = at + 1;
        }
    }
    sentences.push(&flat[start..]);
    let last = sentences.into_iter().rfind(|each| js::len(each) > 1).unwrap_or(&flat);
    if js::len(last) <= most {
        return last.to_owned();
    }
    format!("{}…", js::head(last, most.saturating_sub(1)).trim_end())
}
