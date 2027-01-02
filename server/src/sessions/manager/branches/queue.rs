//! The merge queue: the sessions asked to merge when ready, one at a time per repository and base. Snowkite rebases the
//! branch, runs the project's check on that commit and lands it if green; a session is only asked for what needs judgement
//! (a conflict, a red check, work not in one clean commit). The queue is the sessions themselves (`MergeState::Queued`),
//! saved with them: each look at a branch starts from git.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::types::{AttentionKind, BranchStatus, MergeProblem, MergeState, Num, OfficeEvent, QueueReturn, QueueStage, SessionInfo, SessionState, WorktreeInfo};
use tokio::sync::watch;
use tokio::task::spawn_local;

use super::chosen::Checked;
use super::is_busy;
use crate::base::{random_hex, text};
use crate::git::worktrees::rebase::{Rebased, put_back, put_back_left, rebase_branch};
use crate::git::worktrees::starts::BaseRefs;
use crate::git::worktrees::{Landing, branch_status, is_from_fork, land_branch, project_of};
use crate::i18n::{Merge, QueueFix, st};
use crate::sessions::manager::SessionManager;
use crate::sessions::session::{Session, TurnEnd};

/// One queue: the main repository and the base its sessions land on.
pub(in crate::sessions::manager) type Line = (PathBuf, String);

/// Sent back that many times, a branch leaves the queue.
const RETURNS: f64 = 3.0;
/// Found moved that many times after its check, it is given up: a check that commits would be run for ever.
const MOVES: u32 = 3;
/// The end of the check's output: what the session is told of it, and what its card keeps.
const OUTPUT_TOLD: i64 = 4000;
const OUTPUT_KEPT: i64 = 2000;

/// A session's place in its queue: still the same one while `at` is.
#[derive(Clone)]
struct Place {
    stage: QueueStage,
    at: Num,
    returns: Option<Num>,
    why: Option<QueueReturn>,
}

/// A rebase or a landing under way, which quitting waits for.
struct Step(watch::Sender<usize>);

impl Drop for Step {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

fn place_of(info: &SessionInfo) -> Option<Place> {
    match info.worktree.as_ref()?.merge.clone()? {
        MergeState::Queued { stage, at, returns, why } => Some(Place { stage, at, returns, why }),
        _ => None,
    }
}

fn queued(session: &Session) -> bool {
    session.get().info.worktree.as_ref().is_some_and(|worktree| matches!(worktree.merge, Some(MergeState::Queued { .. })))
}

fn line_of(session: &Session) -> Option<Line> {
    if !queued(session) {
        return None;
    }
    let inner = session.get();
    let worktree = inner.info.worktree.as_ref()?;
    Some((project_of(Path::new(&worktree.main_root)), worktree.base.clone()))
}

/// At rest: not at work, no message waiting, its setup script over.
fn ready(session: &Session) -> bool {
    let info = session.snapshot();
    !is_busy(&info) && !session.is_preparing() && info.queued.is_none() && !info.worktree.is_some_and(|worktree| worktree.setting_up)
}

fn set_merge(session: &Session, merge: Option<MergeState>) {
    if let Some(worktree) = session.snapshot().worktree {
        session.set_worktree(Some(WorktreeInfo { merge, ..worktree }));
    }
}

fn set_place(session: &Session, place: &Place, stage: QueueStage) {
    let Place { at, returns, why, .. } = place.clone();
    set_merge(session, Some(MergeState::Queued { stage, at, returns, why }));
}

/// The branch is still the commit that was checked, and its base has commits it lacks.
async fn base_moved_alone(worktree: &WorktreeInfo, head: &str) -> bool {
    let status = branch_status(Path::new(&worktree.root), &worktree.base).await;
    status.is_ok_and(|status| status.head == head && status.behind.0 > 0.0)
}

/// What a program wrote, in a block of its own whose fence carries a random word.
fn block(name: &str, body: &str) -> String {
    let tag = format!("{name}-{}", random_hex(6));
    format!("\n\n{}\n<{tag}>\n{body}\n</{tag}>", (st().prompt.script_output)(&tag))
}

impl SessionManager {
    /// Puts a session's branch in the queue of its base: also while its agent works, the queue then waits for it.
    pub async fn queue_branch(&self, id: &str) -> Result<(), String> {
        let (session, worktree) = self.isolated(id)?;
        self.may_queue(&session)?;
        // its place is taken at the press, whatever the order git answers in
        let at = Num(self.deps.now());
        let main_root = Path::new(&worktree.main_root);
        if is_from_fork(main_root, &worktree.branch).await {
            return Err(st().worktree.queue_fork.to_owned());
        }
        if !self.can_check(main_root) {
            return Err(st().worktree.no_check.to_owned());
        }
        // preparing: a rebase of a place just left is still running, it is not one left behind
        if !session.is_preparing() {
            put_back_left(Path::new(&worktree.root), &worktree.branch).await.map_err(|error| error.0)?;
        }
        let status = branch_status(Path::new(&worktree.root), &worktree.base).await.map_err(|error| error.0)?;
        // read again: another click (another tab) may have asked meanwhile, or it was switched off
        let now = self.may_queue(&session)?;
        // one at work may still commit something
        if status.ahead.0 == 0.0 && status.dirty.0 == 0.0 && !is_busy(&session.snapshot()) && !session.is_preparing() {
            session.set_worktree(Some(WorktreeInfo { status: Some(status), merge: None, ..now }));
            return Err(st().worktree.nothing_to_merge.to_owned());
        }
        self.state.borrow_mut().moves.remove(id);
        let merge = Some(MergeState::Queued { stage: QueueStage::Waiting, at, returns: None, why: None });
        session.set_worktree(Some(WorktreeInfo { status: Some(status), merge, ..now }));
        // a server killed right after the press keeps the place
        self.save_now();
        self.wake_queues();
        Ok(())
    }

    /// The session's worktree, when it may join its queue now.
    fn may_queue(&self, session: &Rc<Session>) -> Result<WorktreeInfo, String> {
        let info = session.snapshot();
        let worktree = info.worktree.filter(|_| self.holds(session)).ok_or_else(|| st().worktree.not_isolated.to_owned())?;
        if info.untrusted == Some(true) {
            return Err(st().worktree.queue_untrusted.to_owned());
        }
        if matches!(worktree.merge, Some(MergeState::Asked { .. } | MergeState::Queued { .. })) {
            return Err((st().worktree.queue_merging)(&info.name));
        }
        Ok(worktree)
    }

    /// Takes a session out of its queue, its branch kept: its check stops, a rebase ends first. Not once it is landing.
    pub fn leave_queue(&self, id: &str) -> Result<(), String> {
        let (session, _) = self.isolated(id)?;
        if place_of(&session.snapshot()).is_some_and(|place| place.stage == QueueStage::Landing) {
            return Err(st().worktree.queue_landing.to_owned());
        }
        self.drop_place(&session);
        self.save_now();
        self.wake_queues();
        Ok(())
    }

    /// A session closed at its work leaves the queue, which would otherwise land it half done.
    pub(in crate::sessions::manager) fn leave_if_working(&self, session: &Session) {
        if is_busy(&session.snapshot()) {
            self.drop_place(session);
        }
    }

    fn drop_place(&self, session: &Session) {
        if !queued(session) {
            return;
        }
        self.stop_check(session);
        set_merge(session, None);
    }

    /// Stops the check of this session, if one runs: it keeps its place.
    pub(in crate::sessions::manager) fn stop_check(&self, session: &Session) {
        let info = session.snapshot();
        if place_of(&info).is_some_and(|place| place.stage == QueueStage::Checking)
            && let Some(worktree) = info.worktree
        {
            self.signal_stop(&worktree.root);
        }
    }

    /// Looks at every queue again: something may have freed one.
    pub(in crate::sessions::manager) fn wake_queues(&self) {
        if !self.all().iter().any(|session| queued(session)) {
            return;
        }
        // a task of its own: what wakes them is often in the middle of a change to a session
        let manager = self.rc();
        spawn_local(async move { manager.start_lines() });
    }

    /// One runner for each queue that has none.
    fn start_lines(&self) {
        for line in self.all().iter().filter_map(|session| line_of(session)) {
            if self.stopping() || !self.state.borrow_mut().lines.insert(line.clone()) {
                continue;
            }
            let manager = self.rc();
            spawn_local(async move {
                while !manager.stopping()
                    && let Some(session) = manager.next_in(&line)
                {
                    manager.advance(session).await;
                }
                manager.state.borrow_mut().lines.remove(&line);
            });
        }
    }

    /// The first session at rest in the order of the queue; the others keep their place.
    fn next_in(&self, line: &Line) -> Option<Rc<Session>> {
        let waiting = self.all().into_iter().filter(|session| line_of(session).as_ref() == Some(line) && ready(session));
        let placed = waiting.filter_map(|session| place_of(&session.snapshot()).map(|place| (place.at.0, session)));
        placed.min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.id().cmp(&b.1.id()))).map(|(_, session)| session)
    }

    /// It is there and in the same place of its queue.
    fn still(&self, session: &Rc<Session>, place: &Place) -> bool {
        self.holds(session) && place_of(&session.snapshot()).is_some_and(|now| now.at == place.at)
    }

    fn step(&self) -> Step {
        let count = self.state.borrow().steps.clone();
        count.send_modify(|count| *count += 1);
        Step(count)
    }

    /// Resolves once no rebase nor landing is under way (Snowkite is quitting).
    pub(in crate::sessions::manager) async fn queue_steps_over(&self) {
        let mut count = self.state.borrow().steps.subscribe();
        // it cannot fail: the sender is in the state
        let _ = count.wait_for(|count| *count == 0).await;
    }

    /// One look at the branch whose turn it is, from what git says of it now. Each way out changes something: the session
    /// leaves the queue, works, or lands.
    async fn advance(&self, session: Rc<Session>) {
        if self.rehome(&session).await {
            return;
        }
        let info = session.snapshot();
        let (Some(place), Some(worktree)) = (place_of(&info), info.worktree) else { return };
        let (main_root, root) = (PathBuf::from(&worktree.main_root), PathBuf::from(&worktree.root));
        if let Err(error) = put_back_left(&root, &worktree.branch).await {
            return self.stop_there(&session, MergeProblem::Git { text: error.0 });
        }
        let status = branch_status(&root, &worktree.base).await;
        let refs = BaseRefs::of(&root, &worktree.base).await;
        // nothing starts once Snowkite is quitting
        if self.stopping() || !self.still(&session, &place) || !ready(&session) {
            return;
        }
        let status = match status {
            Ok(status) => status,
            Err(error) => return self.stop_there(&session, MergeProblem::Git { text: error.0 }),
        };
        if let Some(now) = session.snapshot().worktree {
            session.set_worktree(Some(WorktreeInfo { status: Some(status.clone()), ..now }));
        }
        if status.ahead.0 == 0.0 && status.dirty.0 == 0.0 {
            // the stop came right after the base moved
            if place.stage == QueueStage::Landing {
                let _step = self.step();
                session.hold();
                self.leave_landed(&session).await;
            } else {
                self.nothing_left(&session);
            }
            return;
        }
        let (tip, bases) = refs.named();
        let merge = Merge { branch: &worktree.branch, base: &worktree.base, tip: &tip, bases: &bases, root: &worktree.root, main_root: &worktree.main_root };
        if status.ahead.0 > 1.0 || status.dirty.0 > 0.0 {
            return self.prepare(&session, &place, &status, merge);
        }
        if session.snapshot().untrusted == Some(true) || !self.can_check(&main_root) {
            return self.stop_there(&session, MergeProblem::NoCheck);
        }
        let mut head = status.head;
        if status.behind.0 > 0.0 {
            let step = self.step();
            set_place(&session, &place, QueueStage::Rebasing);
            self.save_now();
            session.hold();
            let rebased = rebase_branch(&root, &worktree.branch, refs.tip()).await;
            session.finish_preparing(true);
            drop(step);
            if self.stopping() || !self.still(&session, &place) {
                return;
            }
            match rebased {
                Ok(Rebased::Done { head: moved }) => head = moved,
                Ok(Rebased::Conflict { files }) => {
                    let prompt = (st().prompt.queue_fix)(merge, QueueFix::Conflict) + &block("files-in-conflict", &files.join("\n"));
                    return self.send_back(&session, &place, QueueStage::Fixing, Some(QueueReturn::Conflict), MergeProblem::Conflict { files }, &prompt);
                }
                // written to since it was read: read again
                Ok(Rebased::Dirty { .. }) => return set_place(&session, &place, QueueStage::Waiting),
                Err(error) => return self.stop_there(&session, MergeProblem::Git { text: error.0 }),
            }
            // what was sent meanwhile has left
            if !ready(&session) {
                return set_place(&session, &place, QueueStage::Waiting);
            }
        }
        set_place(&session, &place, QueueStage::Checking);
        let turns = session.snapshot().turns;
        let (stop, over) = self.begin_script(&worktree.root);
        let checked = self.run_check(&main_root, &root, &worktree.branch, stop).await;
        let stopped = self.end_script(&worktree.root, over);
        if self.stopping() || !self.still(&session, &place) {
            return;
        }
        // it went to work meanwhile: what was checked may not be what it holds
        if stopped || !ready(&session) || session.snapshot().turns != turns {
            return set_place(&session, &place, QueueStage::Waiting);
        }
        match checked {
            Checked::Green => self.land_checked(&session, &place, &worktree, head, merge).await,
            Checked::Stopped => set_place(&session, &place, QueueStage::Waiting),
            Checked::NotRun => self.stop_there(&session, MergeProblem::NoCheck),
            Checked::NoStart { code, output } => self.stop_there(&session, MergeProblem::NoStart { code, output: text::slice(&output, -OUTPUT_KEPT, None) }),
            Checked::TimedOut { minutes, output } => self.stop_there(&session, MergeProblem::TimedOut { minutes, output: text::slice(&output, -OUTPUT_KEPT, None) }),
            Checked::Red { command, code, output } => {
                let prompt = (st().prompt.queue_fix)(merge, QueueFix::Red { command: &command, code: code.0 }) + &block("check-output", &text::slice(&output, -OUTPUT_TOLD, None));
                let problem = MergeProblem::Red { code, output: text::slice(&output, -OUTPUT_KEPT, None) };
                self.send_back(&session, &place, QueueStage::Fixing, Some(QueueReturn::Red), problem, &prompt);
            }
        }
    }

    /// The work is not one clean commit: the session is asked for it, as for a merge. Still not after that turn: a return.
    fn prepare(&self, session: &Rc<Session>, place: &Place, status: &BranchStatus, merge: Merge<'_>) {
        let prompt = (st().prompt.merge)(merge);
        if place.stage == QueueStage::Preparing {
            let problem =
                if status.dirty.0 > 0.0 { MergeProblem::Dirty { count: status.dirty } } else { MergeProblem::Git { text: (st().worktree.queue_commits)(status.ahead.0) } };
            return self.send_back(session, place, QueueStage::Preparing, place.why.clone(), problem, &prompt);
        }
        set_place(session, place, QueueStage::Preparing);
        if let Err(text) = session.instruct(&prompt, &(st().worktree.merge_bubble)(merge.base)) {
            self.stop_there(session, MergeProblem::Git { text });
        }
    }

    /// Lands the commit the check ran on, and that one only.
    async fn land_checked(&self, session: &Rc<Session>, place: &Place, worktree: &WorktreeInfo, head: String, merge: Merge<'_>) {
        let _step = self.step();
        set_place(session, place, QueueStage::Landing);
        self.save_now();
        session.hold();
        let landing = Landing {
            main_root: PathBuf::from(&worktree.main_root),
            worktree_root: PathBuf::from(&worktree.root),
            branch: worktree.branch.clone(),
            base: worktree.base.clone(),
            checked: Some(head.clone()),
        };
        let Err(problem) = land_branch(landing).await else { return self.leave_landed(session).await };
        session.finish_preparing(true);
        if self.stopping() || !self.still(session, place) {
            return;
        }
        match problem {
            // the base or the branch moved: rebased and checked again. Only what moved the branch itself is counted: other
            // merges may move the base during every check
            MergeProblem::Behind if base_moved_alone(worktree, &head).await || !self.moved_too_often(session) => set_place(session, place, QueueStage::Waiting),
            MergeProblem::Behind => self.stop_there(session, MergeProblem::Git { text: st().worktree.queue_moving.to_owned() }),
            MergeProblem::Dirty { .. } => {
                let prompt = (st().prompt.queue_fix)(merge, QueueFix::Left);
                self.send_back(session, place, QueueStage::Fixing, place.why.clone(), problem, &prompt);
            }
            problem => self.stop_there(session, problem),
        }
    }

    /// Counts that the branch was found moved after its check.
    fn moved_too_often(&self, session: &Session) -> bool {
        let mut state = self.state.borrow_mut();
        let times = state.moves.entry(session.id()).or_default();
        *times += 1;
        *times >= MOVES
    }

    /// Its branch is in the base: it goes home. Called with the session held.
    async fn leave_landed(&self, session: &Rc<Session>) {
        self.landed(session, false, |text| self.stop_there(session, MergeProblem::Git { text })).await;
    }

    /// Wakes the session for what needs its judgement, twice at most.
    fn send_back(&self, session: &Rc<Session>, place: &Place, stage: QueueStage, why: Option<QueueReturn>, problem: MergeProblem, prompt: &str) {
        // a message waiting goes first: the branch is looked at again once the session is at rest
        if !ready(session) {
            return set_place(session, place, QueueStage::Waiting);
        }
        let returns = place.returns.map_or(0.0, |returns| returns.0) + 1.0;
        if returns >= RETURNS {
            return self.stop_there(session, problem);
        }
        set_place(session, &Place { returns: Some(Num(returns)), why, ..place.clone() }, stage);
        let base = session.snapshot().worktree.map(|worktree| worktree.base).unwrap_or_default();
        if session.instruct(prompt, &(st().worktree.queue_bubble)(&base)).is_err() {
            self.stop_there(session, problem);
        }
    }

    /// Out of the queue with what the user has to know.
    fn stop_there(&self, session: &Rc<Session>, problem: MergeProblem) {
        let note = (st().worktree.queue_stopped)(&problem);
        set_merge(session, Some(MergeState::Failed { problem, then_off: false, queued: true }));
        session.announce(OfficeEvent::Note { text: note });
        let info = session.snapshot();
        self.deps.on_attention(AttentionKind::Error, &info);
        self.look_again(&info.id);
    }

    fn nothing_left(&self, session: &Rc<Session>) {
        set_merge(session, None);
        session.announce(OfficeEvent::Note { text: st().worktree.nothing_to_merge.to_owned() });
        self.look_again(&session.id());
    }

    /// A turn of a session is over: what it means for its place, then every queue is looked at again.
    pub(super) fn queue_turn_ended(&self, session: &Rc<Session>, how: TurnEnd) {
        // a stop of the server cuts turns: the next start reads the queue again
        if self.stopping() {
            return;
        }
        if let Some(place) = place_of(&session.snapshot()) {
            let crashed = how == TurnEnd::Exited && session.state() == SessionState::Error;
            if how == TurnEnd::Interrupted {
                self.drop_place(session);
            } else if how == TurnEnd::Failed || crashed {
                self.stop_there(session, MergeProblem::Stopped);
            } else if how == TurnEnd::Done && place.stage == QueueStage::Fixing {
                // fixed: to the end of the queue
                set_place(session, &Place { at: Num(self.deps.now()), ..place }, QueueStage::Waiting);
            }
        }
        self.wake_queues();
    }

    /// At the start: a rebase a stop cut is put back before anything else, a turn it cut says so, then the queues go on.
    pub(in crate::sessions::manager) async fn restore_queues(&self) {
        for session in self.all() {
            let info = session.snapshot();
            let (Some(place), Some(worktree)) = (place_of(&info), info.worktree) else { continue };
            if place.stage == QueueStage::Rebasing {
                if let Err(error) = put_back(Path::new(&worktree.root), &worktree.branch).await {
                    self.stop_there(&session, MergeProblem::Git { text: error.0 });
                    continue;
                }
                set_place(&session, &place, QueueStage::Waiting);
            }
            // cut while it worked and not resumed: what it left may be half done
            if session.state() == SessionState::Error {
                self.stop_there(&session, MergeProblem::Stopped);
            }
        }
        self.wake_queues();
    }
}
