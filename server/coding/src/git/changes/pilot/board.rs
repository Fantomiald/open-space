//! What waits on a pull request, sorted (the rules of shared/git.ts the server needs).

use shared::types::{CheckState, ChecksState, PilotOptions, PointVerdict, PrCheck, PrDetail, PrPilot, PrReviewState, PrThread, PullRequestState};

use crate::git::panel::autopilot::DEFAULT_PILOT_OPTIONS;

/// The id of the conflict with the base.
pub const CONFLICT: &str = "conflict";

pub fn check_id(name: &str) -> String {
    format!("check:{name}")
}

pub fn new_pilot() -> PrPilot {
    PrPilot {
        mode: shared::types::PilotMode::Manual,
        options: DEFAULT_PILOT_OPTIONS,
        attempts: shared::types::Num(0.0),
        cost_usd: shared::types::Num(0.0),
        stopped: None,
        problem: None,
        verdicts: shared::types::Record::default(),
        choices: shared::types::Record::default(),
        busy: None,
        fix: None,
        points: None,
        heads: Vec::new(),
        method: None,
        told_ready: None,
    }
}

/// A conflict, a failed check or a comment thread.
#[derive(Debug, Clone)]
pub struct Point {
    pub id: String,
    pub conflict: bool,
    pub check: Option<PrCheck>,
    pub thread: Option<PrThread>,
    /// what the user chose, when the session asked
    pub choice: Option<String>,
}

#[derive(Debug, Default)]
pub struct Board {
    pub ask: Vec<Point>,
    pub blocks: Vec<Point>,
    pub elsewhere: Vec<Point>,
    pub fix: Vec<Point>,
    pub unsorted: Vec<Point>,
    pub leave: Vec<Point>,
    pub done: Vec<Point>,
}

/// The checks taken together.
pub fn checks_state(checks: &[PrCheck]) -> ChecksState {
    let counted = || checks.iter().filter(|check| check.state != CheckState::Skipped);
    if counted().next().is_none() {
        return if checks.is_empty() { ChecksState::None } else { ChecksState::Success };
    }
    if counted().any(|check| check.state == CheckState::Failure) {
        ChecksState::Failure
    } else if counted().any(|check| check.state == CheckState::Pending) {
        ChecksState::Pending
    } else {
        ChecksState::Success
    }
}

/// Whether the pull request's author has the last word in a thread: it waits for the other side, not for them.
fn answered(thread: &PrThread, author: &str) -> bool {
    thread.comments.len() > 1 && thread.comments.last().is_some_and(|last| last.author == author)
}

/// Every point of a pull request in its group: what the user decides, what blocks the merge, what to fix, what to leave,
/// what is settled.
pub fn board_of(detail: &PrDetail, pilot: &PrPilot) -> Board {
    let mut board = Board::default();
    let point = |id: String| Point { id, conflict: false, check: None, thread: None, choice: None };
    if detail.conflicts {
        let choice = pilot.choices.get(CONFLICT).cloned();
        let asks = pilot.verdicts.get(CONFLICT).is_some_and(|verdict| verdict.verdict == PointVerdict::Ask) && choice.is_none();
        let group = if asks { &mut board.ask } else { &mut board.blocks };
        group.push(Point { conflict: true, choice, ..point(CONFLICT.to_owned()) });
    }
    for check in detail.checks.iter().filter(|check| check.state == CheckState::Failure) {
        let group = if check.red_on_base { &mut board.elsewhere } else { &mut board.blocks };
        group.push(Point { check: Some(check.clone()), ..point(check_id(&check.name)) });
    }
    for thread in &detail.threads {
        // one comment more than it heard, and it is read again
        let verdict = pilot.verdicts.get(&thread.id).filter(|known| known.heard.0 >= thread.comments.len() as f64).map(|known| known.verdict.clone());
        let choice = verdict.as_ref().and_then(|_| pilot.choices.get(&thread.id).cloned());
        let group = if thread.resolved || answered(thread, &detail.author) {
            &mut board.done
        } else {
            match verdict {
                None => &mut board.unsorted,
                Some(PointVerdict::Ask) if choice.is_none() => &mut board.ask,
                Some(PointVerdict::Leave) => &mut board.leave,
                Some(_) => &mut board.fix,
            }
        };
        group.push(Point { thread: Some(thread.clone()), choice, ..point(thread.id.clone()) });
    }
    board
}

/// What a fix may take on: the conflict, the checks that fail because of this pull request, the comments to deal with.
pub fn fixable(board: &Board) -> impl Iterator<Item = &Point> {
    board.blocks.iter().chain(&board.fix).chain(&board.unsorted)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// merged or closed
    Ended,
    /// a fix under way
    Fix,
    Decide,
    Broken,
    Comments,
    Draft,
    Checking,
    Waiting,
    Mergeable,
}

/// The one thing a pull request is at now, the most pressing first.
pub fn stage_of(detail: &PrDetail, pilot: &PrPilot, board: &Board) -> Stage {
    if matches!(detail.state, PullRequestState::Merged | PullRequestState::Closed) {
        Stage::Ended
    } else if pilot.fix.is_some() {
        Stage::Fix
    } else if !board.ask.is_empty() {
        Stage::Decide
    } else if !board.blocks.is_empty() {
        Stage::Broken
    } else if !board.fix.is_empty() || !board.unsorted.is_empty() {
        Stage::Comments
    } else if detail.state == PullRequestState::Draft {
        Stage::Draft
    } else if detail.computing || checks_state(&detail.checks) == ChecksState::Pending {
        Stage::Checking
    } else if detail.needs_review || detail.held || detail.reviewers.iter().any(|reviewer| reviewer.state == PrReviewState::ChangesRequested) {
        Stage::Waiting
    } else {
        Stage::Mergeable
    }
}

/// What the automatic mode takes on now, from what its options allow; only what the repository's people and known review
/// bots wrote.
pub fn auto_items(board: &Board, options: &PilotOptions, checks: &[PrCheck]) -> Vec<String> {
    let running = checks.iter().any(|check| check.state == CheckState::Pending);
    let taken = |point: &&Point| {
        if point.conflict {
            options.conflicts
        } else if point.check.is_some() {
            // a fix waits for all the checks: one push for everything they say
            options.checks && !running
        } else {
            options.comments && point.thread.as_ref().is_some_and(|thread| thread.trusted)
        }
    };
    fixable(board).filter(taken).map(|point| point.id.clone()).collect()
}
