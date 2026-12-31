//! What the timer does: waits that are met, agents past their limit, and runs that are over.

use std::rc::Rc;
use std::time::Duration;

use shared::automation::teams::DEFAULT_KO;
use shared::types::{KoPolicy, LateAction, MemberStep, Num, PostKind, SessionState, TeamPost, TeamWait, Verdict};
use tokio::task::spawn_local;
use tokio::time::sleep;

use crate::automation::teams::runs::orders::{sessions_of, working};
use crate::automation::teams::runs::stored::run_key;
use crate::automation::teams::runs::words::{member_mut, note};
use crate::automation::teams::{Run, TeamPlan, Teams};
use crate::base::text;

const SWEEP: Duration = Duration::from_secs(5);
/// how long an automaton's finished run stays quiet before it closes by itself: the lead's last turn comes first
const AUTO_CLOSE_MS: f64 = 60_000.0;

impl Teams {
    /// Starts the sweep of the runs.
    pub fn start(self: &Rc<Self>) {
        let teams = Rc::downgrade(self);
        let timer = spawn_local(async move {
            loop {
                sleep(SWEEP).await;
                let Some(teams) = teams.upgrade() else { return };
                teams.sweep();
            }
        });
        if let Some(before) = self.timer.borrow_mut().replace(timer) {
            before.abort();
        }
    }

    pub fn stop(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.abort();
        }
    }

    /// A run whose sessions are all gone or closed is over, and an automaton's that has nothing left to do.
    pub(crate) fn sweep(self: &Rc<Self>) {
        let mut saved = false;
        for run in self.all_runs() {
            let going = run.borrow().ended != Some(true) && run.borrow().halted != Some(true);
            if let Some(plan) = going.then(|| self.plan_of(&run)).flatten() {
                self.watch_waits(&plan, &run);
                if self.meet_waits(&plan, &run) {
                    spawn_local(self.advance(run));
                    continue;
                }
                saved |= self.late(&plan, &run);
            }
            if run.borrow().ended == Some(true) || run.borrow().reopened == Some(true) {
                continue;
            }
            if self.finished_alone(&run) {
                let resting = self.close(&run);
                self.host.rest(&resting);
                saved = true;
            } else if self.gone(&run) {
                self.close(&run);
                saved = true;
            }
        }
        if saved {
            self.store();
        }
    }

    fn watch_waits(&self, plan: &TeamPlan, run: &Run) {
        let ready: Vec<String> = run.borrow().members.iter().filter(|member| member.step == MemberStep::Ready).map(|member| member.member_id.clone()).collect();
        for own in plan.crew.members.iter().filter(|own| ready.contains(&own.id)) {
            if let Some(wait @ TeamWait::PullRequest { .. }) = &own.wait {
                self.watch_for(run, wait);
            }
        }
    }

    /// Tells once about each agent past its limit, and stops the run when its pipeline says so; whether any was.
    fn late(self: &Rc<Self>, plan: &TeamPlan, run: &Run) -> bool {
        let now = self.host.now() as f64;
        let mut found = false;
        let ids: Vec<String> = run.borrow().members.iter().map(|member| member.member_id.clone()).collect();
        for id in ids {
            self.count_from_its_seat(run, &id);
            let Some(own) = plan.crew.members.iter().find(|own| own.id == id) else { continue };
            let Some(limit) = &own.limit else { continue };
            {
                let held = &mut *run.borrow_mut();
                let Some(member) = member_mut(held, &own.id) else { continue };
                let over = member.started_at.is_some_and(|at| now - at.0 >= limit.minutes.0 * 60_000.0);
                if member.late == Some(true) || member.step != MemberStep::Started || !over {
                    continue;
                }
                member.late = Some(true);
            }
            found = true;
            let halt = limit.action == LateAction::Halt;
            self.post(run, TeamPost { from: Some(own.id.clone()), text: Some(text::number(limit.minutes.0)), ..note(PostKind::Late) });
            if !halt {
                self.tell_lead(run, &(self.words(run).member_late)(&own.name, limit.minutes.0, &self.host.user()), true);
            }
            self.host.on_late(&run.borrow().clone(), &own.name, limit.minutes.0, halt);
            if halt {
                let id = run.borrow().id.clone();
                self.halt(&id);
            }
        }
        found
    }

    /// The time spent waiting for a place among the live sessions is not work: its limit counts from the place.
    fn count_from_its_seat(&self, run: &Run, id: &str) {
        let starting = self.starting.borrow().contains(&run_key(&run.borrow().id, id));
        let session = run.borrow().members.iter().find(|member| member.member_id == id).and_then(|member| member.session_id.clone());
        if (starting || session.is_some_and(|session| self.host.in_line(&session)))
            && let Some(member) = member_mut(&mut run.borrow_mut(), id).filter(|member| member.step == MemberStep::Started)
        {
            member.started_at = Some(Num(self.host.now() as f64));
        }
    }

    /// An automaton's run with nothing left to do: every agent done, or still waiting on a branch that was not taken (an
    /// agent after a KO when all went well: with nobody at work, nothing can start it), nobody at work, nothing asked of
    /// the user, and quiet for a minute. A failed or blocked agent keeps it open, as does a user who wrote in its room.
    fn finished_alone(&self, run: &Run) -> bool {
        let plan = self.plan_of(run);
        {
            let held = run.borrow();
            let settled = held.members.iter().all(|member| matches!(member.step, MemberStep::Done | MemberStep::Waiting))
                && held.members.iter().any(|member| member.step == MemberStep::Done);
            if held.auto != Some(true) || held.halted == Some(true) || !settled || held.reply_due.as_ref().is_some_and(|due| !due.is_empty()) {
                return false;
            }
            let stops = |id: &str| {
                let own = plan.iter().flat_map(|plan| &plan.crew.members).find(|each| each.id == id);
                own.and_then(|own| own.on_ko.clone()).unwrap_or(DEFAULT_KO) != KoPolicy::Continue
            };
            if held.members.iter().any(|member| member.verdict == Some(Verdict::Ko) && stops(&member.member_id)) {
                return false;
            }
            let last = held.feed.as_ref().and_then(|feed| feed.last()).map_or(held.at, |post| post.at);
            if (self.host.now() as f64) - last.0 < AUTO_CLOSE_MS {
                return false;
            }
        }
        // what blocks one the user went on without waits for nobody
        let skipped: Vec<String> = run.borrow().members.iter().filter(|member| member.skipped == Some(true)).filter_map(|member| member.session_id.clone()).collect();
        sessions_of(run).iter().filter(|session| !skipped.contains(session)).all(|session| {
            let state = self.host.session_state(session);
            !working(state.clone()) && state != Some(SessionState::Error) && self.host.pending(session).is_empty()
        })
    }

    /// Every session of the run is gone or closed, and nothing of it is left to go on.
    fn gone(&self, run: &Run) -> bool {
        let ids = sessions_of(run);
        let (lead, waiting, stuck, run_id) = {
            let held = run.borrow();
            let stuck = held.members.iter().any(|member| matches!(member.step, MemberStep::Interrupted | MemberStep::Blocked));
            let waiting = held.members.iter().any(|member| matches!(member.step, MemberStep::Waiting | MemberStep::Ready));
            (held.lead_session_id.clone(), waiting, stuck, held.id.clone())
        };
        if ids.is_empty() || self.has_step_running(&run_id) || stuck {
            return false;
        }
        let gone = ids.iter().all(|id| matches!(self.host.session_state(id), None | Some(SessionState::Closed)));
        gone && !(waiting && lead.is_some_and(|lead| self.host.session_state(&lead).is_some()))
    }
}
