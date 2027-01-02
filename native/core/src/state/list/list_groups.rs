//! The list in groups (src/state/list-groups.ts): the sessions in no section first, then the user's own sections in
//! their order, the triggers' runs last. In each: the pinned ones, then the order the user picked, by state at first:
//! what waits for the user, who works, then the others.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use super::queue::{AttentionKind, Seen, attention_kind, by_latest, display_name, is_working};
use super::status::{RunReason, RunStatuses, SessionPlace, Status, attention_of, outside_ended_runs, run_statuses, state_groups};
use super::text_key;
use crate::protocol::SessionState::Closed;
use crate::protocol::{ListSections, SavedTag, Session, TeamRun};
use crate::rules::list_sections::{Listed, filed_runs, is_pinned, placement_of};
use crate::rules::tags::fold_tag;

/// What a group asks of the user, the most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    Ask,
    Error,
    Finished,
}

impl From<AttentionKind> for Need {
    fn from(kind: AttentionKind) -> Self {
        match kind {
            AttentionKind::Permission | AttentionKind::Question => Self::Ask,
            AttentionKind::Error => Self::Error,
            AttentionKind::Finished => Self::Finished,
        }
    }
}

const WORKING_RANK: u8 = 3;
const IDLE_RANK: u8 = 4;

pub fn most_urgent(needs: impl IntoIterator<Item = Option<Need>>) -> Option<Need> {
    needs.into_iter().flatten().min()
}

/// A pipeline run speaks for its own status, not for the agent in front of it.
fn run_status_of(session: &Session, runs: Option<&RunStatuses>) -> Option<Option<Status>> {
    let team = session.team.as_ref().filter(|_| session.trigger.is_none())?;
    runs?.get(&team.run_id).copied()
}

fn kind_of(session: &Session, seen: &Seen, runs: Option<&RunStatuses>) -> Option<AttentionKind> {
    match run_status_of(session, runs) {
        Some(status) => attention_of(status),
        None => attention_kind(session, seen),
    }
}

pub fn need_of(session: &Session, seen: &Seen, runs: Option<&RunStatuses>) -> Option<Need> {
    kind_of(session, seen, runs).map(Need::from)
}

pub fn list_rank(session: &Session, seen: &Seen, runs: Option<&RunStatuses>) -> u8 {
    if let Some(kind) = kind_of(session, seen, runs) {
        return kind.rank();
    }
    let at_work = run_status_of(session, runs).map_or_else(|| is_working(session), |status| status.is_some());
    if at_work { WORKING_RANK } else { IDLE_RANK }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    Unsorted,
    Section,
    Automata,
}

#[derive(Debug)]
pub struct ListGroup<'a> {
    pub key: String,
    pub kind: GroupKind,
    pub section: Option<&'a str>,
    pub label: Option<&'a str>,
    pub sessions: Vec<&'a Session>,
    pub waiting: usize,
    pub need: Option<Need>,
}

/// A session just opened, or just left, kept at the rank it had: it would jump away under the pointer.
#[derive(Debug, Clone, Copy)]
pub struct Kept<'a> {
    pub id: &'a str,
    pub rank: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ListSort {
    #[default]
    State,
    Tag,
    Name,
    Created,
}

/// What a pipeline run shows of itself in the list.
#[derive(Debug, Clone, Default)]
pub struct RunFace {
    pub name: String,
    pub tags: Vec<String>,
}

#[derive(Clone, Copy, Default)]
pub struct ListOptions<'a> {
    pub sections: Option<&'a ListSections>,
    pub kept: &'a [Kept<'a>],
    pub runs: Option<&'a RunStatuses>,
    pub by_tag: bool,
    pub sort: ListSort,
    /// by section id, those sorted their own way
    pub section_sorts: Option<&'a HashMap<String, ListSort>>,
    /// by run id
    pub faces: Option<&'a HashMap<String, RunFace>>,
    pub saved_tags: &'a [SavedTag],
}

/// A session with what it is sorted and filed by, worked out once: a full desk is sorted at each change.
struct Entry<'a> {
    session: &'a Session,
    pinned: bool,
    rank: u8,
    need: Option<Need>,
    /// for the sorts by name and by tag
    key: (usize, String),
}

fn face_of<'a>(session: &Session, options: &ListOptions<'a>) -> Option<&'a RunFace> {
    options.faces?.get(&session.team.as_ref()?.run_id)
}

fn tags_of<'a>(session: &'a Session, options: &ListOptions<'a>) -> &'a [String] {
    face_of(session, options).map(|face| face.tags.as_slice()).or(session.tags.as_deref()).unwrap_or_default()
}

fn listed<'a>(session: &'a Session, tags: &'a [String]) -> Listed<'a> {
    Listed { id: &session.id, run_id: session.team.as_ref().map(|team| team.run_id.as_str()), tags }
}

fn name_of<'a>(session: &'a Session, options: &ListOptions<'a>) -> &'a str {
    match &session.team {
        Some(team) => face_of(session, options).map(|face| face.name.as_str()).filter(|name| !name.is_empty()).unwrap_or(&team.name),
        None => display_name(&session.name, session.title.as_deref()),
    }
}

/// The groups of the list. `all`: every session of the desk, resting ones included.
pub fn list_groups<'a>(all: impl IntoIterator<Item = &'a Session>, seen: &Seen, options: &ListOptions<'a>) -> Vec<ListGroup<'a>> {
    let all: Vec<&Session> = all.into_iter().collect();
    let fronts: HashSet<&str> = team_fronts(all.iter().copied(), seen).values().map(|session| session.id.as_str()).collect();
    let shown: Vec<&Session> = all.into_iter().filter(|session| session.team.is_none() || fronts.contains(session.id.as_str())).collect();
    let tag_ranks: HashMap<String, usize> = options.saved_tags.iter().enumerate().map(|(index, tag)| (fold_tag(&tag.name), index)).collect();

    let group = |key: String, kind: GroupKind, section: Option<&'a str>, label: Option<&'a str>, sessions: Vec<&'a Session>| {
        let own_name = fold_tag(label.unwrap_or_default());
        let sort = section.and_then(|id| options.section_sorts?.get(id)).copied().unwrap_or(options.sort);
        let mut entries: Vec<Entry> = sessions
            .into_iter()
            .map(|session| {
                let rank = list_rank(session, seen, options.runs);
                let rank = options.kept.iter().find(|kept| rank == IDLE_RANK && kept.id == session.id).map_or(rank, |kept| kept.rank);
                let key = match sort {
                    ListSort::Tag => match tags_of(session, options).iter().find(|tag| fold_tag(tag) != own_name) {
                        Some(tag) => (tag_ranks.get(&fold_tag(tag)).copied().unwrap_or(options.saved_tags.len()), text_key(tag, true)),
                        None => (options.saved_tags.len() + 1, String::new()),
                    },
                    ListSort::Name => (0, text_key(name_of(session, options), true)),
                    ListSort::State | ListSort::Created => (0, String::new()),
                };
                let pinned = options.sections.is_some_and(|sections| is_pinned(sections, listed(session, &[])));
                Entry { session, pinned, rank, need: need_of(session, seen, options.runs), key }
            })
            .collect();
        entries.sort_by(|a, b| {
            let by_state = || a.rank.cmp(&b.rank).then_with(|| by_latest(a.session, b.session));
            let order = match sort {
                ListSort::State => by_state(),
                ListSort::Tag => a.key.cmp(&b.key).then_with(by_state),
                ListSort::Name => a.key.cmp(&b.key).then_with(|| by_latest(a.session, b.session)),
                ListSort::Created => b.session.created_at.partial_cmp(&a.session.created_at).unwrap_or(Ordering::Equal),
            };
            b.pinned.cmp(&a.pinned).then(order)
        });
        let waiting = entries.iter().filter(|entry| entry.need.is_some()).count();
        let need = most_urgent(entries.iter().map(|entry| entry.need));
        ListGroup { key, kind, section, label, sessions: entries.into_iter().map(|entry| entry.session).collect(), waiting, need }
    };

    let sections = options.sections.map(|sections| sections.sections.as_slice()).unwrap_or_default();
    let known: HashSet<&str> = sections.iter().map(|section| section.id.as_str()).collect();
    let (in_run, alone): (Vec<&Session>, Vec<&Session>) = shown.iter().copied().partition(|session| run_status_of(session, options.runs).is_some());
    let mut placed: HashMap<Option<&str>, Vec<&Session>> = HashMap::new();
    let active = state_groups(alone, seen, SessionPlace::Active).into_iter().flatten();
    for session in active.chain(in_run.into_iter().filter(|each| run_status_of(each, options.runs).flatten().is_some() || !each.resting)) {
        let wanted = options.sections.and_then(|sections| placement_of(sections, listed(session, tags_of(session, options)), options.by_tag));
        placed.entry(wanted.filter(|id| known.contains(id))).or_default().push(session);
    }

    let mut groups = Vec::with_capacity(sections.len() + 2);
    if let Some(unsorted) = placed.remove(&None) {
        groups.push(group("section:".into(), GroupKind::Unsorted, None, None, unsorted));
    }
    for section in sections {
        let sessions = placed.remove(&Some(section.id.as_str())).unwrap_or_default();
        groups.push(group(format!("section:{}", section.id), GroupKind::Section, Some(&section.id), Some(&section.name), sessions));
    }
    let automata: Vec<&Session> = state_groups(shown, seen, SessionPlace::Automata).into_iter().flatten().collect();
    if !automata.is_empty() {
        groups.push(group("automata".into(), GroupKind::Automata, None, None, automata));
    }
    groups
}

/// The sessions the list shows, a pipeline run once: what the rail counts when nothing waits. Neither the ended runs
/// (but those filed in a section) nor the triggers' runs.
pub fn listed_count<'a>(
    all: impl IntoIterator<Item = &'a Session>,
    runs: &[TeamRun],
    seen: &Seen,
    sections: Option<&ListSections>,
    reason: impl Fn(&TeamRun) -> RunReason,
) -> usize {
    let kept = sections.map(|sections| filed_runs(sections).into_iter().collect()).unwrap_or_default();
    let statuses = run_statuses(runs, reason);
    let options = ListOptions { sections, runs: Some(&statuses), ..ListOptions::default() };
    let groups = list_groups(outside_ended_runs(all, runs, &kept), seen, &options);
    groups.iter().filter(|group| group.kind != GroupKind::Automata).map(|group| group.sessions.len()).sum()
}

/// The agent each open run shows: one that needs the user, else one at work, the lead first, then the latest.
pub fn team_fronts<'a>(all: impl IntoIterator<Item = &'a Session>, seen: &Seen) -> HashMap<&'a str, &'a Session> {
    let mut fronts: HashMap<&str, ((u8, bool, f64), &Session)> = HashMap::new();
    for session in all {
        let Some(team) = session.team.as_ref().filter(|_| session.state != Closed) else { continue };
        let weight = if attention_kind(session, seen).is_some() {
            0
        } else if is_working(session) {
            1
        } else {
            2
        };
        let order = (weight, team.member != "lead", -session.state_since);
        let front = fronts.entry(&team.run_id).or_insert((order, session));
        if order < front.0 {
            *front = (order, session);
        }
    }
    fronts.into_iter().map(|(run, (_, session))| (run, session)).collect()
}
