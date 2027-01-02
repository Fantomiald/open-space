//! What the window shows of the sessions on a branch of their own (src/state/worktrees.ts): when the launcher
//! isolates a new one, the card at the end of an isolated session's thread, what switching it off asks, and the cleaning
//! panel's rows.

use std::collections::HashSet;

use super::queue::is_working;
use crate::protocol::SessionState::{Perm, Wait};
use crate::protocol::{BranchRow, BranchStatus, FolderRepo, Isolate, MergeStep, QueueStage, Session};
use crate::rules::worktrees::is_inside;

/// The sessions that work in a repository's main checkout (resting ones too: their folder is the same), the latest first.
pub fn occupants<'a>(sessions: impl IntoIterator<Item = &'a Session>, root: &str, except: Option<&str>) -> Vec<&'a Session> {
    let mut there: Vec<&Session> =
        sessions.into_iter().filter(|session| Some(session.id.as_str()) != except && session.worktree.is_none() && is_inside(&session.cwd, root)).collect();
    there.sort_by(|a, b| b.state_since.total_cmp(&a.state_since));
    there
}

/// Whether a new session starts on a branch of its own: only in a git repository on a branch, when `taken` sessions work
/// in its main checkout or always, as the setting says.
pub fn starts_isolated(mode: &Isolate, repo: Option<&FolderRepo>, taken: usize) -> bool {
    // the server says `busy` when the setting was never written
    repo.is_some_and(|repo| !repo.branch.is_empty()) && (*mode == Isolate::Always || *mode == Isolate::Busy && taken > 0)
}

/// What an isolated session's branch has to show: commits or changes.
pub fn has_news(status: &BranchStatus) -> bool {
    status.ahead > 0 || status.dirty > 0
}

/// What "Later" remembers of a branch: the card comes back once the branch changes.
pub fn branch_signature(status: &BranchStatus) -> String {
    format!("{}:{}:{}:{}", status.head, status.ahead, status.dirty, status.files)
}

/// The card at the end of an isolated session's thread: ready to merge (it waits, its branch has news, not put off
/// with "Later"), its place in the queue of merges (while it works too), or a merge that failed (with Try again).
#[derive(Debug, PartialEq)]
pub enum BranchCard<'a> {
    Ready(&'a BranchStatus),
    Queued,
    Failed,
}

pub fn branch_card<'a>(session: &'a Session, snoozed: Option<&str>) -> Option<BranchCard<'a>> {
    let worktree = session.worktree.as_ref()?;
    match worktree.merge.as_ref().map(|merge| &merge.step) {
        Some(MergeStep::Failed) => return Some(BranchCard::Failed),
        Some(MergeStep::Queued) => return Some(BranchCard::Queued),
        _ => {}
    }
    if worktree.merge.is_some() || session.state != Wait || is_working(session) || session.queued.as_ref().is_some_and(|queued| !queued.is_empty()) {
        return None;
    }
    let status = worktree.status.as_ref().filter(|status| has_news(status) && snoozed != Some(&branch_signature(status)))?;
    Some(BranchCard::Ready(status))
}

/// Busy for the queue: it works, asks something, has a message waiting, or its branch is still being set up.
fn is_busy(session: &Session) -> bool {
    session.state == Perm
        || is_working(session)
        || session.queued.as_ref().is_some_and(|queued| !queued.is_empty())
        || session.worktree.as_ref().is_some_and(|worktree| worktree.setting_up == Some(true))
}

/// What the queue shows of a session, none out of it; "working": its turn cannot come before its own work ends.
pub fn queue_stage(session: &Session) -> Option<&str> {
    let merge = session.worktree.as_ref()?.merge.as_ref().filter(|merge| merge.step == MergeStep::Queued)?;
    let stage = merge.stage.as_ref()?;
    Some(if *stage == QueueStage::Waiting && is_busy(session) { "working" } else { stage.as_str() })
}

/// Whether "Merge when ready" has something to take, now or once the session has finished.
pub fn can_queue(session: &Session) -> bool {
    session
        .worktree
        .as_ref()
        .is_some_and(|worktree| worktree.merge.as_ref().is_none_or(|merge| merge.step == MergeStep::Failed) && (is_busy(session) || worktree.status.as_ref().is_none_or(has_news)))
}

/// The queue a session is in, or would join: the queued sessions of its computer, repository and base, the first one
/// first, each with its place.
pub fn queue_of<'a>(sessions: impl IntoIterator<Item = &'a Session>, of: &Session) -> Vec<(&'a Session, usize)> {
    let place = |session: &Session| session.worktree.as_ref().map(|worktree| (worktree.main_root.clone(), worktree.base.clone()));
    let since = |session: &Session| session.worktree.as_ref().and_then(|worktree| worktree.merge.as_ref()).and_then(|merge| merge.at).unwrap_or(0.0);
    let mut queued: Vec<&Session> = sessions.into_iter().filter(|each| queue_stage(each).is_some() && each.machine == of.machine && place(each) == place(of)).collect();
    queued.sort_by(|a, b| since(a).total_cmp(&since(b)).then_with(|| a.id.cmp(&b.id)));
    queued.into_iter().zip(1..).collect()
}

/// Switching off an isolated session asks what becomes of its branch when it has work on it (or when that is not known
/// yet); a folder that was there before it stays.
pub fn asks_before_switching_off(session: &Session) -> bool {
    session
        .worktree
        .as_ref()
        .filter(|worktree| worktree.own != Some(true))
        .is_some_and(|worktree| worktree.status.as_ref().is_none_or(|status| has_news(status) || !status.local_files.is_empty()))
}

pub fn shown_files(files: &[String]) -> String {
    let first = files.iter().take(5).map(String::as_str).collect::<Vec<_>>().join(", ");
    if files.len() > 5 { format!("{first}…") } else { first }
}

/// Where a session's folder is for the user: the main checkout's folder for one in a worktree (made by Snowkite or not),
/// not the worktree.
pub fn shown_folder(session: &Session) -> &str {
    session.worktree.as_ref().map(|worktree| worktree.home.as_str()).or(session.checkout.as_deref()).unwrap_or(&session.cwd)
}

/// How a session on a branch of the cleaning panel is doing: at work, waiting at its desk, resting, or switched off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowSession {
    Working,
    Ready,
    Resting,
    Off,
}

#[derive(Debug)]
pub struct BranchLine<'a> {
    pub row: &'a BranchRow,
    pub session: Option<&'a Session>,
    pub state: RowSession,
    /// who it is for: the session's name, or the one Snowkite noted
    pub name: Option<&'a str>,
    /// a session at work, or a program still using the worktree (Claude Code in a terminal), keeps it: not to be checked
    pub locked: bool,
}

/// The rows of the cleaning panel, the latest first, with the session on each (by its worktree). `machine`: whose
/// repository it is; another computer can have the same paths and branches.
pub fn branch_lines<'a>(rows: &'a [BranchRow], sessions: &'a [Session], machine: Option<&str>) -> Vec<BranchLine<'a>> {
    let there: Vec<&Session> = sessions.iter().filter(|session| session.machine.as_deref() == machine).collect();
    let mut lines: Vec<BranchLine> = rows
        .iter()
        .map(|row| {
            let session = there.iter().copied().find(|candidate| {
                candidate.worktree.as_ref().is_some_and(|worktree| row.folder.as_ref() == Some(&worktree.root) || (!row.branch.is_empty() && worktree.branch == row.branch))
            });
            let state = match session {
                None => RowSession::Off,
                Some(session) if is_working(session) || session.state == Perm => RowSession::Working,
                Some(session) if session.resting => RowSession::Resting,
                Some(_) => RowSession::Ready,
            };
            let name = session.map(|session| session.name.as_str()).or(row.name.as_deref());
            BranchLine { row, session, state, name, locked: state == RowSession::Working || row.in_use == Some(true) }
        })
        .collect();
    lines.sort_by(|a, b| b.row.at.total_cmp(&a.row.at));
    lines
}

pub fn key_of(line: &BranchLine) -> String {
    format!("{}\0{}", line.row.branch, line.row.folder.as_deref().unwrap_or_default())
}

/// Checked when the panel opens: the merged branches no session is working on.
pub fn checked_by_default(lines: &[BranchLine]) -> HashSet<String> {
    lines.iter().filter(|line| line.row.merged && !line.locked).map(key_of).collect()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Loss {
    pub commits: u64,
    pub files: u64,
    pub unknown: bool,
}

pub fn loss(lines: &[BranchLine], checked: &HashSet<String>) -> Loss {
    lines.iter().filter(|line| checked.contains(&key_of(line))).fold(Loss::default(), |loss, line| Loss {
        commits: loss.commits + line.row.ahead,
        files: loss.files + line.row.dirty + line.row.local_files.len() as u64,
        unknown: loss.unknown || line.row.unread,
    })
}
