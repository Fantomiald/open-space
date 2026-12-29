//! Where the work of a place stands, from its files to its merge (`src/state/git-steps.ts`).

use super::PrEntry;
use super::places::{Place, Tone};
use crate::protocol::{
    CheckState, ChecksState, Event, FlightStep, Forge, GitFileStatus, GitOperation, GitRepo, GitState, Logged, PilotMode, PilotStop, PrDetail, PrReviewState, PullRequestLink,
    PullRequestState,
};
use crate::rules::git::{PrStage, board_of, checks_state, stage_of};
use crate::words::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Changes,
    Review,
    Pull,
    Feedback,
    Merge,
}

pub const STEPS: [Step; 5] = [Step::Changes, Step::Review, Step::Pull, Step::Feedback, Step::Merge];

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Nothing,
    Merging,
    Review,
    Reviewing,
    FixingReview,
    Pull,
    Reading,
    FixReady,
    Pushing,
    Draft,
    Merged,
    Closed,
    Moved,
    Committing,
    Repairing,
    Opening,
    Files(usize),
    Unpushed(u64),
    Conflicts(usize),
    Found(usize),
    Fixing(usize),
    Decide(usize),
    Comments(usize),
    Red(usize),
    /// with this base
    Conflict(String),
    /// red on this base too
    Elsewhere(String),
    Asks(String),
    Checking {
        done: usize,
        total: usize,
    },
    Waiting {
        names: Vec<String>,
        asked: Vec<String>,
    },
    Ready {
        approved: Vec<String>,
    },
    Stopped {
        why: PilotStop,
        problem: Option<String>,
    },
}

impl Status {
    /// The title of the status and the line after it, which may be empty.
    pub fn words(&self) -> (String, String) {
        let words = &t().git.status;
        let pair = |found: &[&str]| {
            let at = |at: usize| found.get(at).copied().unwrap_or_default().to_owned();
            (at(0), at(1))
        };
        let told = |found: Vec<String>| {
            let mut found = found.into_iter();
            (found.next().unwrap_or_default(), found.next().unwrap_or_default())
        };
        match self {
            Self::Nothing => pair(words.nothing),
            Self::Merging => pair(words.merging),
            Self::Review => pair(words.review),
            Self::Reviewing => pair(words.reviewing),
            Self::FixingReview => pair(words.fixing_review),
            Self::Pull => pair(words.pull),
            Self::Reading => pair(words.reading),
            Self::FixReady => pair(words.fix_ready),
            Self::Pushing => pair(words.pushing),
            Self::Draft => pair(words.draft),
            Self::Merged => pair(words.merged),
            Self::Closed => pair(words.closed),
            Self::Moved => pair(words.moved),
            Self::Committing => pair(words.committing),
            Self::Repairing => pair(words.repairing),
            Self::Opening => pair(words.opening),
            Self::Files(count) => told((words.files)(*count as f64)),
            Self::Unpushed(count) => told((words.unpushed)(*count as f64)),
            Self::Conflicts(count) => told((words.conflicts)(*count as f64)),
            Self::Found(count) => told((words.found)(*count as f64)),
            Self::Fixing(count) => told((words.fixing)(*count as f64)),
            Self::Decide(count) => told((words.decide)(*count as f64)),
            Self::Comments(count) => told((words.comments)(*count as f64)),
            Self::Red(count) => told((words.red)(*count as f64)),
            Self::Conflict(base) => told((words.conflict)(base)),
            Self::Elsewhere(base) => told((words.elsewhere)(base)),
            Self::Asks(who) => told((words.asks)(who)),
            Self::Checking { done, total } => told((words.checking)(*done as f64, *total as f64)),
            Self::Waiting { names, asked } => told((words.waiting)(names, asked)),
            Self::Ready { approved } => told((words.ready)(approved)),
            Self::Stopped { why, problem } => {
                let stopped = &words.stopped;
                let (title, reason) = pair(match why {
                    PilotStop::Attempts => stopped.attempts,
                    PilotStop::Budget => stopped.budget,
                    PilotStop::Moved => stopped.moved,
                    PilotStop::Empty => stopped.empty,
                    _ => stopped.failed,
                });
                let first = problem.as_deref().and_then(|problem| problem.split('\n').next()).filter(|line| !line.is_empty());
                (title, first.map_or(reason, str::to_owned))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    pub step: Step,
    pub steps: &'static [Step],
    pub status: Status,
    pub tone: Tone,
    pub busy: bool,
    pub auto: bool,
    /// the autopilot is on it: nothing is asked of the user
    pub driving: bool,
    pub over: bool,
}

/// The step under way and what is said of it, before knowing who drives. `calm`: it may give way to the work done since.
struct Found {
    step: Step,
    status: Status,
    tone: Tone,
    busy: bool,
    calm: bool,
}

fn found(step: Step, status: Status, tone: Tone) -> Found {
    Found { step, status, tone, busy: false, calm: false }
}

fn busy(step: Step, status: Status) -> Found {
    Found { busy: true, ..found(step, status, Tone::Work) }
}

/// The pull request a branch is on now: one that ended says nothing of the work done since.
pub fn live_link<'a>(place: &Place<'a>) -> Option<&'a PullRequestLink> {
    let link = place.link?;
    let open = matches!(link.state, PullRequestState::Open | PullRequestState::Draft);
    let since = |repo: &GitRepo| repo.unpushed > 0 || repo.files.iter().any(|file| file.mine);
    (open || !place.repo.is_some_and(since)).then_some(link)
}

fn local(repo: &GitRepo) -> Option<Found> {
    let conflicts = repo.files.iter().filter(|file| file.status == GitFileStatus::Conflict).count();
    let files = repo.files.iter().filter(|file| file.mine && file.status != GitFileStatus::Conflict).count();
    if conflicts > 0 {
        Some(found(Step::Changes, Status::Conflicts(conflicts), Tone::Warn))
    } else if repo.operation == Some(GitOperation::Merge) && files == 0 {
        Some(found(Step::Changes, Status::Merging, Tone::Warn))
    } else if files > 0 {
        Some(found(Step::Changes, Status::Files(files), Tone::Idle))
    } else {
        (repo.unpushed > 0).then(|| found(Step::Changes, Status::Unpushed(repo.unpushed), Tone::Idle))
    }
}

fn remote(detail: &PrDetail, entry: &PrEntry) -> Found {
    let pilot = &entry.pilot;
    let stage = stage_of(detail, pilot);
    let auto = pilot.mode == PilotMode::Auto;
    let step = Step::Feedback;
    match stage {
        PrStage::Merged => return found(Step::Merge, Status::Merged, Tone::Done),
        PrStage::Closed => return found(step, Status::Closed, Tone::Idle),
        _ if detail.moved => return found(step, Status::Moved, Tone::Warn),
        _ => {}
    }
    if let (true, Some(why), None) = (auto, &pilot.stopped, &pilot.fix) {
        return found(step, Status::Stopped { why: why.clone(), problem: pilot.problem.clone() }, Tone::Warn);
    }
    let board = board_of(detail, pilot);
    let calm = |of: Found| Found { calm: true, ..of };
    let reviewers = |state: PrReviewState| detail.reviewers.iter().filter(|reviewer| reviewer.state == state).map(|reviewer| reviewer.login.clone()).collect::<Vec<_>>();
    match stage {
        PrStage::Fixing => busy(step, Status::Fixing(pilot.fix.as_ref().map_or(1, |fix| fix.items.len()))),
        PrStage::Pushing => busy(step, Status::Pushing),
        PrStage::Ready if auto && pilot.fix.as_ref().is_some_and(|fix| fix.auto) => busy(step, Status::Pushing),
        PrStage::Ready => found(step, Status::FixReady, Tone::Warn),
        PrStage::Decide => {
            let who = match &board.ask[..] {
                [only] => only.thread.as_ref().and_then(|thread| thread.comments.first()).map(|comment| comment.author.clone()),
                _ => None,
            };
            found(step, who.filter(|who| !who.is_empty()).map_or(Status::Decide(board.ask.len()), Status::Asks), Tone::Warn)
        }
        PrStage::Broken => match board.blocks.iter().filter(|point| point.check.is_some()).count() {
            0 => found(step, Status::Conflict(detail.base.clone()), Tone::Warn),
            red => found(step, Status::Red(red), Tone::Bad),
        },
        PrStage::Comments => found(step, Status::Comments(board.fix.len() + board.unsorted.len()), Tone::Warn),
        PrStage::Draft => calm(found(step, Status::Draft, Tone::Idle)),
        PrStage::Checking => {
            let counted = || detail.checks.iter().filter(|check| check.state != CheckState::Skipped);
            calm(busy(step, Status::Checking { done: counted().filter(|check| check.state != CheckState::Pending).count(), total: counted().count() }))
        }
        PrStage::Waiting if checks_state(&detail.checks) == ChecksState::Failure && !detail.needs_review => calm(found(step, Status::Elsewhere(detail.base.clone()), Tone::Warn)),
        PrStage::Waiting => calm(found(step, Status::Waiting { names: reviewers(PrReviewState::Pending), asked: reviewers(PrReviewState::ChangesRequested) }, Tone::Idle)),
        PrStage::Merged | PrStage::Closed | PrStage::Mergeable => calm(found(Step::Merge, Status::Ready { approved: reviewers(PrReviewState::Approved) }, Tone::Good)),
    }
}

/// Where the work of a place stands: the step under way and what is said of it. `entry`: its pull request, once read.
pub fn flow_of(state: &GitState, place: &Place, entry: Option<&PrEntry>) -> Flow {
    let repo = place.repo;
    let link = live_link(place);
    let github = match repo {
        Some(repo) => repo.remote.is_some(),
        None => link.is_some_and(|link| link.forge == Forge::Github),
    };
    let steps = match link {
        _ if !github => &STEPS[..2],
        Some(link) if link.forge != Forge::Github => &STEPS[..3],
        None if repo.and_then(|repo| repo.remote.as_ref()).is_some_and(|remote| remote.forge.is_some()) => &STEPS[..3],
        _ => &STEPS[..],
    };
    // `hands`: the autopilot waits for the user
    let flow = |of: Found, auto: bool, hands: bool| {
        let over = of.status == Status::Merged;
        Flow { step: of.step, steps, status: of.status, tone: of.tone, busy: of.busy, auto, driving: auto && !hands, over }
    };
    let files = repo.and_then(local);
    let in_conflict = |of: &Found| matches!(of.status, Status::Conflicts(_));
    if let Some(link) = link {
        if link.forge != Forge::Github {
            return flow(files.unwrap_or_else(|| found(Step::Pull, Status::Pull, Tone::Idle)), false, false);
        }
        let Some((entry, detail)) = entry.and_then(|entry| Some((entry, entry.detail.as_ref()?))) else {
            return flow(found(Step::Feedback, Status::Reading, Tone::Idle), false, false);
        };
        let of = remote(detail, entry);
        let auto = entry.pilot.mode == PilotMode::Auto && !matches!(of.status, Status::Merged | Status::Closed);
        if let Some(files) = files.filter(|files| of.calm || in_conflict(files)) {
            let hands = in_conflict(&files);
            return flow(files, auto, hands);
        }
        let hands = match of.status {
            Status::Stopped { .. } | Status::Moved | Status::Decide(_) | Status::Asks(_) | Status::Draft => true,
            Status::Ready { .. } => !entry.pilot.options.merge,
            _ => false,
        };
        return flow(of, auto, hands);
    }
    let flight = repo.and_then(|repo| repo.flight.as_ref());
    let auto = flight.is_some();
    if let Some((flight, why)) = flight.and_then(|flight| Some((flight, flight.stopped.clone()?))) {
        let at = files.map(|files| files.step).unwrap_or_else(|| match repo {
            Some(repo) if !repo.on_base && !repo.commits.is_empty() => {
                if repo.reviewed.is_some() {
                    Step::Pull
                } else {
                    Step::Review
                }
            }
            _ => Step::Changes,
        });
        return flow(found(at, Status::Stopped { why, problem: flight.problem.clone() }, Tone::Warn), true, true);
    }
    if state.reviewing {
        return flow(busy(Step::Review, Status::Reviewing), auto, false);
    }
    if state.fixing {
        return flow(busy(Step::Review, Status::FixingReview), auto, false);
    }
    match flight.and_then(|flight| flight.step.as_ref()) {
        Some(FlightStep::Commit) => return flow(busy(Step::Changes, Status::Committing), true, false),
        Some(FlightStep::Repair) => return flow(busy(Step::Changes, Status::Repairing), true, false),
        Some(FlightStep::Open) => return flow(busy(Step::Pull, Status::Opening), true, false),
        _ => {}
    }
    if let Some(files) = files {
        let hands = in_conflict(&files);
        return flow(files, auto, hands);
    }
    if !state.points.is_empty() {
        return flow(found(Step::Review, Status::Found(state.points.len()), Tone::Warn), auto, false);
    }
    match repo {
        Some(repo) if !repo.on_base && !repo.commits.is_empty() => {
            let (step, status) = if repo.reviewed.is_some() { (Step::Pull, Status::Pull) } else { (Step::Review, Status::Review) };
            flow(found(step, status, Tone::Idle), auto, false)
        }
        _ => flow(found(Step::Changes, Status::Nothing, Tone::Idle), auto, false),
    }
}

/// The last three things the session's agent did in the turn under way, the latest last: the tool, and on what.
pub fn last_actions<'a>(events: impl DoubleEndedIterator<Item = &'a Logged>) -> Vec<(&'a str, &'a str)> {
    let turn = events.rev().map(|logged| &logged.ev).take_while(|event| !matches!(event, Event::End { .. }));
    let mut last: Vec<_> = turn
        .filter_map(|event| match event {
            Event::Act { who, tool, detail, .. } if who == "chef" && !detail.is_empty() => Some((tool.as_str(), detail.as_str())),
            _ => None,
        })
        .take(3)
        .collect();
    last.reverse();
    last
}
