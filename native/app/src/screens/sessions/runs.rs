//! What the line of a pipeline run says: its name, what it is at, who waits for a go.

use std::collections::BTreeMap;

use atrium_core::help::format::without_marks;
use atrium_core::protocol::{MemberStep, PostKind, PullRequestLink, Session, SessionState, Team, TeamRun, TeamRunMember, TeamWait};
use atrium_core::rules::plain_formats::without_formats;
use atrium_core::state::list::labels::state_label;
use atrium_core::state::list::queue::attention_kind;
use atrium_core::state::list::status::{Status, session_status};
use atrium_core::state::teams::graph::LEAD;
use atrium_core::state::teams::runs::{RunReason, run_progress};
use atrium_core::words::t;

use crate::Atrium;

pub struct Face<'a> {
    pub name: String,
    pub status: Option<Status>,
    pub state: String,
    /// the last thing said, on hover
    pub last: String,
    /// the session a click opens
    pub target: String,
    /// those that have not ended
    pub own: Vec<&'a Session>,
    pub tags: Vec<String>,
    pub pull_requests: Vec<PullRequestLink>,
    /// the steps that wait for the user's go, and what the button says
    pub ready: Vec<String>,
    pub go: String,
    /// there is a run to show, not only its agents
    pub known: bool,
}

pub fn run<'a>(app: &'a Atrium, id: &str) -> Option<&'a TeamRun> {
    app.state.teams.pipelines().runs.iter().find(|run| run.id == id)
}

fn filled<'a>(words: impl IntoIterator<Item = Option<&'a str>>) -> Option<&'a str> {
    words.into_iter().flatten().find(|words| !words.is_empty())
}

/// The lead or a member, by the name the run froze, else the pipeline's.
fn name_of(run: &TeamRun, team: Option<&Team>, id: &str) -> String {
    let (lead, members) = match &run.crew {
        Some(crew) => (Some(&crew.lead), crew.members.as_slice()),
        None => (team.map(|team| &team.input.lead), team.map(|team| team.input.members.as_slice()).unwrap_or_default()),
    };
    if id == LEAD {
        return filled([lead.map(|lead| lead.name.as_str()), run.lead_name.as_deref()]).unwrap_or(t().teams.list.lead).to_owned();
    }
    let known = members.iter().find(|member| member.id == id).map(|member| member.name.as_str());
    let Some(member) = run.members.iter().find(|member| member.member_id == id) else { return String::new() };
    filled([known, member.name.as_deref()]).unwrap_or(&member.member_id).to_owned()
}

/// It waits for the user, not for a time or a command (`asksUser`, shared/teams.ts).
fn asks_user(run: &TeamRun, member: &TeamRunMember) -> bool {
    member.step == MemberStep::Ready
        && run
            .crew
            .as_ref()
            .and_then(|crew| crew.members.iter().find(|each| each.id == member.member_id))
            .and_then(|each| each.wait.as_ref())
            .is_none_or(|wait| matches!(wait, TeamWait::You { .. }))
}

fn plain(text: &str) -> String {
    without_marks(&without_formats(text))
}

/// A preview cut at its start begins at the next sentence (`fromSentence`, shared/activity.ts).
fn from_sentence(text: &str) -> &str {
    if !text.starts_with('…') {
        return text;
    }
    let mut ends = text.char_indices().filter(|(_, c)| matches!(c, '.' | '!' | '?' | ':'));
    ends.find_map(|(at, _)| {
        let rest = &text[at + 1..];
        let next = rest.trim_start();
        (next.len() < rest.len() && !next.is_empty()).then_some(next)
    })
    .unwrap_or(text)
}

fn said(reason: RunReason, names: &str) -> String {
    let words = &t().teams.list.progress;
    match reason {
        RunReason::Permission => (words.permission)(names),
        RunReason::Question => (words.question)(names),
        RunReason::Go => (words.go)(names),
        RunReason::Blocked => (words.blocked)(names),
        RunReason::Interrupted => (words.interrupted)(names),
        RunReason::Answer => (words.answer)(names),
        RunReason::Ko => (words.ko)(names),
        RunReason::Failed => (words.failed)(names),
        RunReason::Halted => (words.halted)(),
        RunReason::Waiting => (words.waiting)(names),
        RunReason::Working => (words.working)(),
        RunReason::Finished => (words.finished)(),
        RunReason::Resting => (words.resting)(),
    }
}

/// `front`: the agent the list chose.
pub fn face<'a>(app: &'a Atrium, id: &str, front: &'a Session) -> Face<'a> {
    let (sessions, seen) = (app.state.sessions(), app.state.store.seen());
    let words = &t().teams.list;
    let run = run(app, id);
    let tag = front.team.as_ref();
    let team = tag.and_then(|tag| app.state.teams.pipelines().teams.iter().find(|team| team.id == tag.team_id));
    let of = |id: &str| sessions.iter().find(|session| session.id == id);
    let all: Vec<&Session> = run
        .into_iter()
        .flat_map(|run| run.lead_session_id.as_deref().into_iter().chain(run.members.iter().filter_map(|member| member.session_id.as_deref())))
        .filter_map(of)
        .collect();
    let lead = run.and_then(|run| run.lead_session_id.as_deref()).and_then(of).filter(|lead| lead.state != SessionState::Closed);
    let names = |run: &TeamRun, ids: &[String]| ids.iter().map(|id| name_of(run, team, id)).filter(|name| !name.is_empty()).collect::<Vec<_>>().join(", ");
    let live = run.filter(|run| run.ended != Some(true));
    let ready: Vec<String> = live.into_iter().flat_map(|run| run.members.iter().filter(|member| asks_user(run, member)).map(|member| member.member_id.clone())).collect();
    let waiting = run.map(|run| names(run, &ready)).unwrap_or_default();
    let own_state = state_label(front, attention_kind(front, seen));
    let progress = live.map(|run| (run, run_progress(run, sessions, seen)));
    let state = progress.as_ref().map_or_else(|| own_state.to_owned(), |(run, progress)| said(progress.reason, &names(run, &progress.members)));
    let status = match &progress {
        Some(_) => app.sessions.statuses.get(id).copied().flatten(),
        None => session_status(front, seen),
    };
    let spoken = run.and_then(|run| {
        let mut posts = run.feed.iter().flatten().rev();
        posts
            .find(|post| matches!(post.kind, PostKind::Say | PostKind::Message | PostKind::User) && post.text.as_ref().is_some_and(|text| !text.is_empty()))
            .map(|post| (run, post))
    });
    let last = match spoken {
        _ if !ready.is_empty() => (words.waits_for_you)(&waiting),
        Some((run, post)) => {
            let who = if post.kind == PostKind::User { words.you.to_owned() } else { post.from.as_deref().map(|from| name_of(run, team, from)).unwrap_or_default() };
            format!("{who}: {}", plain(post.text.as_deref().unwrap_or_default()))
        }
        None => {
            let message = plain(&front.last_message);
            let message = from_sentence(&message);
            if message.is_empty() { own_state.to_owned() } else { message.to_owned() }
        }
    };
    // each once, the latest news of it
    let mut links: Vec<PullRequestLink> = vec![];
    let mut at: BTreeMap<&str, usize> = BTreeMap::new();
    for link in all.iter().flat_map(|session| session.pull_requests.iter().flatten()) {
        match at.get(link.url.as_str()) {
            Some(&at) => links[at] = link.clone(),
            None => {
                at.insert(&link.url, links.len());
                links.push(link.clone());
            }
        }
    }
    let name = filled([run.map(|run| run.team_name.as_str()), tag.map(|tag| tag.name.as_str()), team.map(|team| team.input.name.as_str())]);
    let goes = run.is_some_and(|run| run.halted != Some(true));
    Face {
        name: name.unwrap_or_default().to_owned(),
        status,
        state,
        last,
        target: lead.unwrap_or(front).id.clone(),
        own: all.into_iter().filter(|session| session.state != SessionState::Closed).collect(),
        tags: run.and_then(|run| run.tags.clone()).unwrap_or_default(),
        pull_requests: links,
        ready: if goes { ready } else { vec![] },
        go: (t().focus.go_on_title)(&waiting),
        known: run.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::from_sentence;

    /// starts a text cut at its start on its next sentence
    #[test]
    fn a_preview_cut_at_its_start_begins_at_the_next_sentence() {
        assert_eq!(from_sentence("Whole. Two."), "Whole. Two.");
        assert_eq!(from_sentence("…of it. Then this."), "Then this.");
        assert_eq!(from_sentence("…v1.2 only"), "…v1.2 only");
    }
}
