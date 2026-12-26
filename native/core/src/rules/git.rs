//! The rules that sort a pull request's points, for the Git panel and the server's automatic mode alike
//! (shared/git.ts).

use std::sync::LazyLock;

use fancy_regex::Regex;
use unicode_normalization::UnicodeNormalization;

use super::js;
use crate::protocol::{
    CheckState, ChecksState, FixStatus, PilotMode, PilotOption, PilotOptions, PointVerdict, PrCheck, PrDetail, PrPilot, PrReviewState, PrThread, PrVerdict, PullRequestState,
};

pub const PILOT_OPTIONS: [PilotOption; 5] = [PilotOption::Review, PilotOption::Checks, PilotOption::Comments, PilotOption::Conflicts, PilotOption::Merge];
pub const DEFAULT_PILOT_OPTIONS: PilotOptions = PilotOptions { review: true, checks: true, comments: true, conflicts: true, merge: false };
/// Where the automatic mode stops for one pull request and tells the user.
pub const PILOT_ATTEMPTS: u64 = 3;
pub const PILOT_BUDGET_USD: f64 = 2.0;

pub const CONFLICT: &str = "conflict";

pub fn check_id(name: &str) -> String {
    format!("check:{name}")
}

/// A pilot nothing was asked of yet.
pub fn new_pilot() -> PrPilot {
    PrPilot { mode: PilotMode::Manual, options: DEFAULT_PILOT_OPTIONS, ..PrPilot::default() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointKind {
    Conflict,
    Check,
    Thread,
}

/// Something of a pull request that waits, or is settled.
#[derive(Debug, Clone, PartialEq)]
pub struct PrPoint {
    pub id: String,
    pub kind: PointKind,
    pub thread: Option<PrThread>,
    pub check: Option<PrCheck>,
    pub verdict: Option<PrVerdict>,
    pub choice: Option<String>,
}

impl PrPoint {
    fn new(id: String, kind: PointKind) -> Self {
        Self { id, kind, thread: None, check: None, verdict: None, choice: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrBoard {
    pub ask: Vec<PrPoint>,
    pub blocks: Vec<PrPoint>,
    pub elsewhere: Vec<PrPoint>,
    pub fix: Vec<PrPoint>,
    pub unsorted: Vec<PrPoint>,
    pub leave: Vec<PrPoint>,
    pub done: Vec<PrPoint>,
}

/// The checks taken together, the skipped ones left out.
pub fn checks_state(checks: &[PrCheck]) -> ChecksState {
    let counted = || checks.iter().filter(|check| check.state != CheckState::Skipped);
    if counted().next().is_none() {
        if checks.is_empty() { ChecksState::None } else { ChecksState::Success }
    } else if counted().any(|check| check.state == CheckState::Failure) {
        ChecksState::Failure
    } else if counted().any(|check| check.state == CheckState::Pending) {
        ChecksState::Pending
    } else {
        ChecksState::Success
    }
}

/// Whether the pull request's author has the last word in a thread.
fn answered(thread: &PrThread, author: &str) -> bool {
    thread.comments.len() > 1 && thread.comments.last().is_some_and(|last| last.author == author)
}

/// Every point of a pull request in its group: what the user decides, what blocks the merge, what to fix, what to leave,
/// what is settled.
pub fn board_of(detail: &PrDetail, pilot: &PrPilot) -> PrBoard {
    let mut board = PrBoard::default();
    if detail.conflicts {
        let verdict = pilot.verdicts.get(CONFLICT).cloned();
        let choice = pilot.choices.get(CONFLICT).cloned();
        let decide = verdict.as_ref().is_some_and(|verdict| verdict.verdict == PointVerdict::Ask) && choice.is_none();
        let point = PrPoint { verdict, choice, ..PrPoint::new(CONFLICT.to_owned(), PointKind::Conflict) };
        if decide { &mut board.ask } else { &mut board.blocks }.push(point);
    }
    for check in detail.checks.iter().filter(|check| check.state == CheckState::Failure) {
        let id = check_id(&check.name);
        let point = PrPoint { verdict: pilot.verdicts.get(&id).cloned(), check: Some(check.clone()), ..PrPoint::new(id, PointKind::Check) };
        if check.red_on_base { &mut board.elsewhere } else { &mut board.blocks }.push(point);
    }
    for thread in &detail.threads {
        // a comment more than it had then, and it is read again
        let verdict = pilot.verdicts.get(&thread.id).filter(|known| known.heard >= thread.comments.len() as u64).cloned();
        let choice = verdict.as_ref().and_then(|_| pilot.choices.get(&thread.id).cloned());
        let group = match verdict.as_ref().map(|verdict| &verdict.verdict) {
            _ if thread.resolved || answered(thread, &detail.author) => &mut board.done,
            None => &mut board.unsorted,
            Some(PointVerdict::Ask) if choice.is_none() => &mut board.ask,
            Some(PointVerdict::Leave) => &mut board.leave,
            Some(_) => &mut board.fix,
        };
        group.push(PrPoint { thread: Some(thread.clone()), verdict, choice, ..PrPoint::new(thread.id.clone(), PointKind::Thread) });
    }
    board
}

/// What a fix may take on: the conflict, the checks that fail because of this pull request, the comments to deal with.
pub fn fixable(board: &PrBoard) -> Vec<&PrPoint> {
    board.blocks.iter().chain(&board.fix).chain(&board.unsorted).collect()
}

/// Ticked from the start: all of it but what a stranger to the repository wrote.
pub fn ticked_first<'a>(points: &[&'a PrPoint]) -> Vec<&'a str> {
    points.iter().filter(|point| point.thread.as_ref().is_none_or(|thread| thread.trusted)).map(|point| point.id.as_str()).collect()
}

/// The one thing a pull request is at now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrStage {
    Merged,
    Closed,
    Pushing,
    Fixing,
    Ready,
    Decide,
    Broken,
    Comments,
    Draft,
    Checking,
    Waiting,
    Mergeable,
}

/// The most pressing first.
pub fn stage_of(detail: &PrDetail, pilot: &PrPilot) -> PrStage {
    match detail.state {
        PullRequestState::Merged => return PrStage::Merged,
        PullRequestState::Closed => return PrStage::Closed,
        _ => {}
    }
    if let Some(fix) = &pilot.fix {
        return match fix.status {
            FixStatus::Ready => PrStage::Ready,
            FixStatus::Pushing => PrStage::Pushing,
            _ => PrStage::Fixing,
        };
    }
    let board = board_of(detail, pilot);
    if !board.ask.is_empty() {
        PrStage::Decide
    } else if !board.blocks.is_empty() {
        PrStage::Broken
    } else if !board.fix.is_empty() || !board.unsorted.is_empty() {
        PrStage::Comments
    } else if detail.state == PullRequestState::Draft {
        PrStage::Draft
    } else if detail.computing || checks_state(&detail.checks) == ChecksState::Pending {
        PrStage::Checking
    } else if detail.needs_review || detail.held || detail.reviewers.iter().any(|reviewer| reviewer.state == PrReviewState::ChangesRequested) {
        PrStage::Waiting
    } else {
        PrStage::Mergeable
    }
}

/// What the automatic mode takes on now, from what its options allow; only what the repository's people and known review
/// bots wrote.
pub fn auto_items<'a>(board: &'a PrBoard, options: &PilotOptions, checks: &[PrCheck]) -> Vec<&'a str> {
    let running = checks.iter().any(|check| check.state == CheckState::Pending);
    fixable(board)
        .into_iter()
        .filter(|point| match point.kind {
            PointKind::Conflict => options.conflicts,
            // a fix waits for all the checks: one push for everything they say
            PointKind::Check => options.checks && !running,
            PointKind::Thread => options.comments && point.thread.as_ref().is_some_and(|thread| thread.trusted),
        })
        .map(|point| point.id.as_str())
        .collect()
}

/// A branch's name from what a commit says: "Export des factures" gives "export-des-factures".
pub fn branch_from(message: &str) -> String {
    static TICKET: LazyLock<Regex> = LazyLock::new(|| js::regex("^[A-Za-z][A-Za-z0-9]+-[0-9]+"));
    let plain: String = message.split('\n').next().unwrap_or_default().nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect();
    let ticket = TICKET.find(&plain).ok().flatten().map_or("", |found| found.as_str());
    let words = plain[ticket.len()..].to_lowercase();
    let rest: Vec<&str> = words.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).filter(|word| !word.is_empty()).take(6).collect();
    let name = [ticket, &rest.join("-")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
    // what is left is ASCII
    let name = name[..name.len().min(60)].trim_end_matches('-');
    if name.is_empty() { "work".to_owned() } else { name.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{
        CheckState, FixStatus, MergeMethod, PilotOptions, PointVerdict, PrCheck, PrComment, PrDetail, PrFix, PrPilot, PrReviewState, PrReviewer, PrThread, PrVerdict,
        PullRequestState,
    };

    fn comment(id: u64, author: &str) -> PrComment {
        PrComment { id, author: author.into(), body: "why?".into(), at: id as f64, ..Default::default() }
    }

    fn thread(id: &str) -> PrThread {
        PrThread { id: id.into(), path: "src/a.ts".into(), line: Some(3), trusted: true, comments: vec![comment(1, "nadia")], ..Default::default() }
    }

    fn check(name: &str, state: CheckState) -> PrCheck {
        PrCheck { name: name.into(), state, ..Default::default() }
    }

    fn detail() -> PrDetail {
        PrDetail { state: PullRequestState::Open, author: "alex".into(), methods: vec![MergeMethod::Squash], ..Default::default() }
    }

    fn ids(points: &[PrPoint]) -> Vec<&str> {
        points.iter().map(|point| point.id.as_str()).collect()
    }

    /// every point goes to one group: decide, blocking, elsewhere, fix, leave, settled, or not sorted yet
    #[test]
    fn every_point_goes_to_one_group() {
        let verdict = |verdict| PrVerdict { verdict, heard: 1, ..Default::default() };
        let pilot = PrPilot {
            verdicts: [("ask", PointVerdict::Ask), ("chosen", PointVerdict::Ask), ("fix", PointVerdict::Fix), ("leave", PointVerdict::Leave), ("old", PointVerdict::Leave)]
                .map(|(id, given)| (id.to_owned(), verdict(given)))
                .into(),
            choices: [("chosen".to_owned(), "Yes".to_owned())].into(),
            ..new_pilot()
        };
        let mut threads: Vec<PrThread> = ["ask", "chosen", "fix", "leave"].map(thread).into();
        threads.push(PrThread { comments: vec![comment(1, "nadia"), comment(2, "nadia")], ..thread("old") });
        threads.push(thread("new"));
        threads.push(PrThread { resolved: true, ..thread("done") });
        threads.push(PrThread { comments: vec![comment(1, "nadia"), comment(3, "alex")], ..thread("told") });
        let checks = vec![check("tests", CheckState::Failure), PrCheck { red_on_base: true, ..check("e2e", CheckState::Failure) }, check("lint", CheckState::Success)];
        let board = board_of(&PrDetail { conflicts: true, checks, threads, ..detail() }, &pilot);
        assert_eq!(ids(&board.ask), ["ask"]);
        assert_eq!(ids(&board.blocks), [CONFLICT, &check_id("tests")]);
        assert_eq!(ids(&board.elsewhere), [check_id("e2e")]);
        assert_eq!(ids(&board.fix), ["chosen", "fix"]);
        assert_eq!(ids(&board.unsorted), ["old", "new"]);
        assert_eq!(ids(&board.leave), ["leave"]);
        assert_eq!(ids(&board.done), ["done", "told"]);
        assert_eq!(fixable(&board).len(), 6);
    }

    /// the stage says the most pressing thing
    #[test]
    fn the_stage_says_the_most_pressing_thing() {
        let at = |detail: PrDetail| stage_of(&detail, &new_pilot());
        assert_eq!(at(detail()), PrStage::Mergeable);
        assert_eq!(at(PrDetail { state: PullRequestState::Merged, conflicts: true, ..detail() }), PrStage::Merged);
        assert_eq!(at(PrDetail { conflicts: true, ..detail() }), PrStage::Broken);
        assert_eq!(at(PrDetail { checks: vec![PrCheck { red_on_base: true, ..check("e2e", CheckState::Failure) }], ..detail() }), PrStage::Mergeable);
        assert_eq!(at(PrDetail { checks: vec![check("tests", CheckState::Pending)], ..detail() }), PrStage::Checking);
        assert_eq!(at(PrDetail { needs_review: true, ..detail() }), PrStage::Waiting);
        assert_eq!(at(PrDetail { reviewers: vec![PrReviewer { login: "nadia".into(), state: PrReviewState::ChangesRequested }], ..detail() }), PrStage::Waiting);
        assert_eq!(at(PrDetail { threads: vec![thread("x")], ..detail() }), PrStage::Comments);
        let fix = PrFix { status: FixStatus::Ready, items: vec![CONFLICT.into()], ..Default::default() };
        assert_eq!(stage_of(&PrDetail { conflicts: true, ..detail() }, &PrPilot { fix: Some(fix), ..new_pilot() }), PrStage::Ready);
    }

    /// the automatic mode leaves out strangers, what its options turn off, and checks while some still run
    #[test]
    fn the_automatic_mode_leaves_out() {
        let given = PrDetail {
            conflicts: true,
            checks: vec![check("tests", CheckState::Failure)],
            threads: vec![thread("team"), PrThread { trusted: false, ..thread("stranger") }],
            ..detail()
        };
        let board = board_of(&given, &new_pilot());
        let tests = check_id("tests");
        assert_eq!(auto_items(&board, &DEFAULT_PILOT_OPTIONS, &given.checks), [CONFLICT, &tests, "team"]);
        let options = PilotOptions { comments: false, conflicts: false, ..DEFAULT_PILOT_OPTIONS };
        assert_eq!(auto_items(&board, &options, &given.checks), [tests.as_str()]);
        let running: Vec<PrCheck> = given.checks.iter().cloned().chain([check("build", CheckState::Pending)]).collect();
        assert_eq!(auto_items(&board, &DEFAULT_PILOT_OPTIONS, &running), [CONFLICT, "team"]);
        assert_eq!(ticked_first(&fixable(&board)), [CONFLICT, &tests, "team"]);
    }

    /// checks together, and a branch named after a message
    #[test]
    fn checks_together_and_a_branch_named() {
        assert_eq!(checks_state(&[]), ChecksState::None);
        assert_eq!(checks_state(&[check("a", CheckState::Skipped)]), ChecksState::Success);
        assert_eq!(checks_state(&[check("a", CheckState::Success), check("b", CheckState::Pending)]), ChecksState::Pending);
        assert_eq!(branch_from("APP-85 exporter les factures en CSV, à la fin\n\nbody"), "APP-85-exporter-les-factures-en-csv-a");
        assert_eq!(branch_from("✨"), "work");
    }
}
