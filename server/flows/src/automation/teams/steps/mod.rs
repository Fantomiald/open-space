//! What the end of a turn or of a script does: the step is done, blocked or cut, its KO goes where the pipeline says, the
//! work comes back to who sent it back. `room` holds what is said, `scripts` the script steps, `sweep` what the timer does.

mod room;
mod scripts;
mod sweep;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use shared::automation::teams::{DEFAULT_KO, LEAD, MEMBER_ENDS, STUCK_STEPS, can_send_back, can_skip, is_downstream, is_recruit_of, scripts_to_pass};
use shared::lists::js;
use shared::types::{Finish, KoPolicy, MemberStep, Num, PostKind, TeamMember, TeamPost, TeamRunMember, Verdict};

use super::runs::defused;
use super::runs::launch::whole;
use super::runs::orders::member_of;
use super::runs::recruits::{judged_by, worn_out};
use super::runs::stored::blocked_of;
use super::runs::words::{member_mut, note, plain, share_of_words};
use super::{Run, TeamPlan, Teams};
use crate::claude::TurnEnd;

/// How a turn or a script ended, for what comes next. `said`: its last words, or the script's output.
struct Ending {
    said: String,
    answered: bool,
    spoke: bool,
    replying: bool,
}

/// What a finished step passes on. `told`: what the others are told it said; `recheck`: those who look at it again;
/// `targets`: those its KO starts, by id and name; `note`: what it said to them by name.
struct Passed {
    name: String,
    told: String,
    recheck: Vec<String>,
    targets: Vec<(String, String)>,
    note: String,
}

/// Who sent a member back, as it stood when its turn ended.
struct Owed {
    to: Option<String>,
    times: Option<Num>,
}

/// Takes a member out of one of the run's lists; whether it was there.
fn take(list: &mut Option<Vec<String>>, id: &str) -> bool {
    let Some(list) = list else { return false };
    let before = list.len();
    list.retain(|each| each != id);
    list.len() < before
}

/// The text, without the "@Name" it starts with.
fn without_leading_tag<'a>(text: &'a str, name: &str) -> &'a str {
    let tag = format!("@{name}");
    let head = js::head(text, tag.encode_utf16().count());
    let rest = text.strip_prefix(head.as_str()).filter(|_| plain(&head) == plain(&tag));
    match rest {
        Some(rest) if !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '-') => {
            rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c == ',' || c == ':')
        }
        _ => text,
    }
}

/// Whether this agent's part ends on its verdict rather than with its turn.
fn on_verdict(plan: Option<&TeamPlan>, id: &str) -> bool {
    plan.iter().flat_map(|plan| &plan.crew.members).any(|own| own.id == id && own.finish == Some(Finish::Verdict))
}

fn changed(run: &Run, id: &str, change: impl FnOnce(&mut TeamRunMember)) {
    if let Some(member) = member_mut(&mut run.borrow_mut(), id) {
        change(member);
    }
}

/// What the member's recruits still redo: it hands no work back before them.
fn recruits_at_work(plan: &TeamPlan, members: &[TeamRunMember], inviters: &[String]) -> bool {
    let by = |id: &str, inviter: &String| is_recruit_of(&plan.crew.members, id, inviter);
    let owed = |member: &TeamRunMember| member.step != MemberStep::Done || member.return_to.as_ref().is_some_and(|to| inviters.contains(to));
    members.iter().any(|member| inviters.iter().any(|inviter| by(&member.member_id, inviter)) && owed(member))
}

/// The steps done after one that redid its work on its own account: they look at it again.
fn to_recheck(plan: &TeamPlan, run: &Run, member: &TeamRunMember) -> Vec<String> {
    let run = run.borrow();
    let owes = run.members.iter().any(|each| Some(&each.member_id) == member.return_to.as_ref());
    if member.verdict == Some(Verdict::Ko) || member.sent_back.is_none() || owes {
        return Vec::new();
    }
    let members = &plan.crew.members;
    let recruited = |id: &str| is_recruit_of(members, id, &member.member_id);
    // a script among them runs again by itself (rewind_after); its recruits do when it sends them back, and those after
    // them come after it too
    let behind = |own: &TeamMember| own.script.is_none() && !recruited(&own.id) && own.after.iter().any(|id| *id == member.member_id || recruited(id));
    let after = |id: &str| members.iter().any(|own| own.id == id && behind(own));
    run.members.iter().filter(|each| each.step == MemberStep::Done && after(&each.member_id)).map(|each| each.member_id.clone()).collect()
}

impl Teams {
    /// A session's turn ended. It goes on to its end even if the caller no longer waits.
    pub fn turn_ended(self: &Rc<Self>, session_id: &str, how: TurnEnd) -> LocalBoxFuture<'static, ()> {
        let (teams, session_id) = (self.clone(), session_id.to_owned());
        whole(async move { teams.turn_ended_now(&session_id, how).await })
    }

    async fn turn_ended_now(self: Rc<Self>, session_id: &str, how: TurnEnd) {
        let Some((run, id)) = self.run_of(session_id) else { return };
        if run.borrow().ended == Some(true) || (how != TurnEnd::Done && self.host.paused(session_id)) {
            return;
        }
        let plan = self.plan_of(&run);
        let words = self.words(&run);
        let said = defused(&self.host.last_words(session_id));
        let (replying, spoke, updated, asker) = {
            let held = &mut *run.borrow_mut();
            let asker = held.asked_by.as_mut().and_then(|asked| asked.remove(&id));
            (take(&mut held.reply_due, &id), take(&mut held.spoke, &id), take(&mut held.updated, &id), asker)
        };
        let answered = how == TurnEnd::Done && !said.is_empty() && replying && !spoke;
        let repeats = updated && self.only_waits(plan.as_ref(), &run, &id, session_id) && !said.contains(['?', '@']);
        if answered && !repeats {
            // a part still open passes its tags on once it ends (end_step), when it is known who gets the work anyway
            let done = member_of(&run, &id).filter(|_| id != LEAD).is_some_and(|member| member.step != MemberStep::Started && !STUCK_STEPS.contains(&member.step));
            let skipped: Vec<&str> = std::iter::once(id.as_str()).chain(asker.as_deref()).collect();
            let asked = plan.as_ref().filter(|_| done).map_or_else(Vec::new, |plan| self.asked_in_reply(&run, plan, &said, &skipped));
            let members = Some(asked.clone()).filter(|asked| !asked.is_empty());
            self.post(&run, TeamPost { from: Some(id.clone()), text: Some(said.clone()), members, ..note(PostKind::Say) });
            if let Some(plan) = &plan {
                for each in asked {
                    self.deliver(&run, &each, &(words.message)(&self.name_of(plan, &id), &said), true, None);
                }
            }
        }
        if let (Some(asker), true, Some(plan)) = (asker, answered, &plan) {
            self.deliver(&run, &asker, &(words.message)(&self.name_of(plan, &id), &said), false, None);
        }
        let Some(member) = member_of(&run, &id).filter(|_| id != LEAD) else { return self.store() };
        let name = self.step_name(plan.as_ref(), &member);
        let open = member.step == MemberStep::Started || STUCK_STEPS.contains(&member.step);
        if how == TurnEnd::Exited {
            if !open {
                self.rest(&run, &id);
            } else if member.step == MemberStep::Started {
                changed(&run, &id, |member| member.step = MemberStep::Interrupted);
                self.post(&run, TeamPost { members: Some(vec![id]), ..note(PostKind::Interrupted) });
                self.tell_lead(&run, &(words.member_interrupted)(&name, &self.host.user()), false);
            }
            return self.store();
        }
        if !open {
            self.rest(&run, &id);
            return self.store();
        }
        match how {
            TurnEnd::Interrupted => {
                changed(&run, &id, |member| (member.step, member.blocked) = (MemberStep::Interrupted, None));
                if run.borrow().halted != Some(true) {
                    self.post(&run, TeamPost { members: Some(vec![id]), ..note(PostKind::Cut) });
                }
                return self.store();
            }
            TurnEnd::Failed => {
                changed(&run, &id, |member| (member.step, member.blocked) = (MemberStep::Failed, None));
                self.post(&run, TeamPost { from: Some(id), text: Some(said.clone()), ..note(PostKind::Failed) });
                self.tell_lead(&run, &(words.member_failed)(&name, &said), true);
                return self.store();
            }
            _ => {}
        }
        let pending = blocked_of(&self.host.pending(session_id));
        if !pending.is_empty() {
            let again = member.blocked.as_ref().is_some_and(|blocked| blocked.join("\n") == pending.join("\n"));
            changed(&run, &id, |member| (member.step, member.blocked, member.blocked_again) = (MemberStep::Blocked, Some(pending.clone()), again.then_some(true)));
            if !again {
                self.post(&run, TeamPost { from: Some(id), text: Some(pending.join("\n")), ..note(PostKind::Blocked) });
                self.tell_lead(&run, &(words.member_blocked)(&name, &pending, &self.host.user()), false);
            }
            return self.store();
        }
        if on_verdict(plan.as_ref(), &id) && member.verdict.is_none() {
            // one that was blocked and ends its turn clear is at work again
            changed(&run, &id, |member| (member.step, member.blocked, member.error) = (MemberStep::Started, None, None));
            if !said.is_empty() && !answered && !spoke && !repeats {
                self.post(&run, TeamPost { from: Some(id.clone()), text: Some(said.clone()), ..note(PostKind::Say) });
            }
            if member.nudged != Some(true) {
                self.tell_lead(&run, &(words.member_no_verdict)(&name, &said), false);
            }
            changed(&run, &id, |member| member.nudged = Some(true));
            return self.store();
        }
        self.end_step(plan.as_ref(), &run, &id, Ending { said, answered, spoke, replying }).await;
    }

    fn step_name(&self, plan: Option<&TeamPlan>, member: &TeamRunMember) -> String {
        match plan {
            Some(plan) => self.name_of(plan, &member.member_id),
            None => member.name.clone().unwrap_or_else(|| member.member_id.clone()),
        }
    }

    /// An agent that finishes on its verdict ends its turn without one, nothing blocking it: it waits for a pull request
    /// or a task.
    fn only_waits(&self, plan: Option<&TeamPlan>, run: &Run, id: &str, session_id: &str) -> bool {
        let waiting = member_of(run, id).is_some_and(|member| member.step == MemberStep::Started && member.verdict.is_none());
        on_verdict(plan, id) && waiting && blocked_of(&self.host.pending(session_id)).is_empty()
    }

    /// A step is done: an agent's turn ended its part, or a script ended. A script's output is shown, never read for
    /// @names.
    async fn end_step(self: &Rc<Self>, plan: Option<&TeamPlan>, run: &Run, id: &str, ending: Ending) {
        if member_of(run, id).is_some_and(|member| member.verdict == Some(Verdict::Ko)) {
            self.count_ko(run, id);
        }
        let Some(member) = member_of(run, id) else { return };
        let own = plan.and_then(|plan| plan.crew.members.iter().find(|each| each.id == id));
        let name = self.step_name(plan, &member);
        let script = own.is_some_and(|own| own.script.is_some());
        // what the others are told it said: a script's output is data to them
        let told = if script && !ending.said.is_empty() { self.fenced(run, &ending.said) } else { ending.said.clone() };
        let targets = plan.map_or_else(Vec::new, |plan| self.ko_targets(plan, run, &member));
        let recheck = plan.map_or_else(Vec::new, |plan| to_recheck(plan, run, &member));
        let report = reports(run, &member, &ending, script);
        let already: Vec<&String> = recheck.iter().chain(targets.iter().map(|(id, _)| id)).collect();
        if report {
            self.post_report(run, id, &ending.said, plan.filter(|_| !script), &already);
        } else if let Some(plan) = plan.filter(|_| ending.answered) {
            let skipped: Vec<&str> = [id, LEAD].into_iter().chain(already.iter().map(|each| each.as_str())).chain(member.return_to.as_deref()).collect();
            for each in self.asked_in_reply(run, plan, &ending.said, &skipped) {
                self.deliver(run, &each, &(self.words(run).message)(&name, &ending.said), true, None);
            }
        }
        self.post_end(run, id, &ending, report);
        if self.tell_end(run, &member, &name, &told, ending.spoke, script, &targets, own) {
            return;
        }
        match plan {
            // what an agent said to one of them by its name is its note; a script's output is not read for one
            Some(plan) => {
                let note = if report && !script { ending.said } else { String::new() };
                self.pass_on(plan, run, id, Passed { name, told, recheck, targets, note }).await;
            }
            None => self.rest(run, id),
        }
        self.say_all_done(run);
        self.store();
    }

    /// The agents the pipeline starts, or sends back to, because this step ended KO.
    fn ko_targets(&self, plan: &TeamPlan, run: &Run, member: &TeamRunMember) -> Vec<(String, String)> {
        if member.verdict != Some(Verdict::Ko) || worn_out(member) {
            return Vec::new();
        }
        let named = |each: &&TeamMember| each.recruited_by.is_none() || member.redo.as_ref().is_none_or(|redo| redo.contains(&each.id));
        let takes = |id: &str| member_of(run, id).is_some_and(|each| matches!(each.step, MemberStep::Waiting | MemberStep::Ready) || can_send_back(&each));
        let linked = |each: &&TeamMember| each.after_ko.iter().flatten().any(|id| *id == member.member_id);
        plan.crew.members.iter().filter(linked).filter(named).filter(|each| takes(&each.id)).map(|each| (each.id.clone(), each.name.clone())).collect()
    }

    fn post_report(self: &Rc<Self>, run: &Run, id: &str, said: &str, tags: Option<&TeamPlan>, already: &[&String]) {
        let asked: Vec<String> =
            tags.map_or_else(Vec::new, |plan| self.tagged(plan, said).into_iter().filter(|each| each != id && each != LEAD && !already.contains(&each)).collect());
        let members = Some(asked.clone()).filter(|asked| !asked.is_empty());
        self.post(run, TeamPost { from: Some(id.to_owned()), text: Some(said.to_owned()), members, ..note(PostKind::Say) });
        if let Some(plan) = tags {
            for each in asked {
                self.deliver(run, &each, &(self.words(run).message)(&self.name_of(plan, id), said), true, None);
            }
        }
    }

    fn post_end(&self, run: &Run, id: &str, ending: &Ending, report: bool) {
        let reworking = run.borrow().members.iter().any(|each| each.return_to.as_deref() == Some(id));
        let Some(member) = member_of(run, id) else { return };
        if member.verdict == Some(Verdict::Ko) {
            self.post(run, TeamPost { from: Some(id.to_owned()), text: member.reason, ..note(PostKind::Ko) });
        } else if !report && !reworking && !ending.spoke && !ending.replying {
            self.post(run, TeamPost { members: Some(vec![id.to_owned()]), ..note(PostKind::Done) });
        }
        changed(run, id, |member| (member.step, member.blocked, member.error) = (MemberStep::Done, None, None));
    }

    /// Tells the lead how the step ended; true when its KO stops the pipeline, and nothing else follows.
    #[expect(clippy::too_many_arguments, reason = "what end_step worked out, read once")]
    fn tell_end(
        self: &Rc<Self>,
        run: &Run,
        member: &TeamRunMember,
        name: &str,
        told: &str,
        spoke: bool,
        script: bool,
        targets: &[(String, String)],
        own: Option<&TeamMember>,
    ) -> bool {
        let words = self.words(run);
        if member.verdict != Some(Verdict::Ko) {
            let text = if spoke { (words.member_done_said)(name) } else { (words.member_done)(name, told) };
            self.tell_lead(run, &text, false);
            return false;
        }
        let reason = member.reason.clone().unwrap_or_default();
        if !targets.is_empty() {
            let names: Vec<String> = targets.iter().map(|(_, name)| name.clone()).collect();
            self.tell_lead(run, &(words.member_ko_routed)(name, &reason, &names), false);
            return false;
        }
        let policy = own.and_then(|own| own.on_ko.clone()).filter(|_| !worn_out(member)).unwrap_or(DEFAULT_KO);
        // a script's output, as data: the lead has no session of it to read
        let output = if script && !told.is_empty() { format!("\n{told}") } else { String::new() };
        match policy {
            KoPolicy::Lead => {
                self.tell_lead(run, &format!("{}{output}", (words.member_ko)(name, &reason, &self.host.user())), true);
                self.host.on_ko(&run.borrow().clone(), name, &reason, false);
                false
            }
            KoPolicy::Continue => {
                self.tell_lead(run, &format!("{}{output}", (words.member_ko_goes_on)(name, &reason)), false);
                false
            }
            _ => {
                self.rest(run, &member.member_id);
                let id = run.borrow().id.clone();
                self.halt(&id);
                self.host.on_ko(&run.borrow().clone(), name, &reason, true);
                true
            }
        }
    }

    /// What follows a finished step: those who look at it again, those its KO starts, the next ones, and who sent it back.
    async fn pass_on(self: &Rc<Self>, plan: &TeamPlan, run: &Run, id: &str, passed: Passed) {
        let Passed { name, told, recheck, targets, note } = passed;
        let is_script = |id: &str| plan.crew.members.iter().any(|own| own.id == id && own.script.is_some());
        let Some(member) = member_of(run, id) else { return };
        if member.sent_back.is_some() {
            self.rewind_after(plan, run, id, member.return_to.as_deref(), member.verdict != Some(Verdict::Ko));
        }
        // a script that sent the work back but waits to run anyway starts with the others: giving it back would start it twice
        let sender = member.return_to.as_deref().and_then(|to| member_of(run, to));
        if sender.is_some_and(|sender| matches!(sender.step, MemberStep::Waiting | MemberStep::Ready) && is_script(&sender.member_id)) {
            changed(run, id, |member| member.return_to = None);
        }
        // read now: a script that starts below may fail at once and send this member back again before its work is given
        // back, and that send back is answered by its next turn, not by this one
        let Some(member) = member_of(run, id) else { return };
        let owed = Owed { to: member.return_to.clone(), times: member.sent_back };
        for each in recheck {
            if !self.hold_back(plan, run, &each, id) {
                self.wake(plan, run, &each, &(self.words(run).returned)(&name, &told)).await;
            }
        }
        // all of them at once: the first one back does not come back alone
        for (target, _) in &targets {
            changed(run, target, |member| member.return_to = Some(id.to_owned()));
        }
        for (target, target_name) in targets {
            let tagged = !note.is_empty() && self.tagged(plan, &note).contains(&target);
            let whole = if tagged { without_leading_tag(&note, &target_name) } else { "" };
            if run.borrow().ended == Some(true) || !member_of(run, &target).is_some_and(|live| can_send_back(&live)) {
                changed(run, &target, |member| member.return_to = None);
                continue;
            }
            let words = [Some(whole), member.reason.as_deref(), Some(note.as_str())].into_iter().flatten().find(|words| !words.is_empty()).unwrap_or_default();
            // stopped while the one before was starting; a script sent back holds itself (start_script)
            if run.borrow().halted == Some(true) && !is_script(&target) {
                self.hold_send_back(plan, run, &target, words, id);
            } else {
                self.rework(plan, run, &target, words, Some(id)).await;
            }
        }
        self.advance(run.clone()).await;
        self.rest(run, id);
        self.give_back(plan, run, id, &name, &told, owed).await;
    }

    /// A member sent back by another is done again: the sender, when it is a member, takes the work back (the lead already
    /// heard it).
    async fn give_back(self: &Rc<Self>, plan: &TeamPlan, run: &Run, id: &str, name: &str, told: &str, owed: Owed) {
        let again = member_of(run, id).is_none_or(|member| member.sent_back != owed.times);
        if !again {
            changed(run, id, |member| member.return_to = None);
        }
        let Some(sender) = owed.to.filter(|to| to != LEAD).and_then(|to| member_of(run, &to)) else { return };
        // sent back again by that very one: the member's next turn answers it
        if again && member_of(run, id).is_some_and(|member| member.return_to.as_deref() == Some(sender.member_id.as_str())) {
            return self.store();
        }
        let judge = plan.crew.members.iter().find(|own| own.id == sender.member_id).filter(|own| !judged_by(plan, &own.id).is_empty());
        let brief = judge.and_then(|judge| self.recruit_brief(plan, run, judge));
        let text = [Some((self.words(run).returned)(name, told)), brief].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
        self.post(run, TeamPost { from: Some(id.to_owned()), members: Some(vec![sender.member_id.clone()]), ..note(PostKind::Returned) });
        let sender_id = sender.member_id.as_str();
        let script = plan.crew.members.iter().any(|own| own.id == sender_id && own.script.is_some());
        // a script runs once all it sent back are done, not on the first of them
        if script && run.borrow().members.iter().any(|each| each.return_to.as_deref() == Some(sender_id)) {
            return;
        }
        if self.hold_back(plan, run, sender_id, id) {
            return self.store();
        }
        // the last one back: it goes with those that came back before it
        if sender.takes_back.is_some() && !script {
            changed(run, sender_id, |member| member.takes_back.get_or_insert_default().push(id.to_owned()));
            self.take_back(plan, run).await;
            return self.store();
        }
        let Some(sender) = member_of(run, sender_id) else { return };
        // a script cannot be told: one already running starts again, on the work as it now is
        if sender.step == MemberStep::Started && !script {
            return self.deliver(run, sender_id, &text, false, None);
        }
        if sender.step != MemberStep::Started && !MEMBER_ENDS.contains(&sender.step) {
            return;
        }
        self.wake(plan, run, sender_id, &text).await;
        if member_of(run, sender_id).is_some_and(|sender| sender.step == MemberStep::Waiting) {
            self.advance(run.clone()).await;
        }
    }

    /// Whether a member takes a redone work back later (take_back): once all it sent back is done, and what those agents'
    /// own recruits redo; once the scripts between it and that work passed; once the run goes on, when it was stopped or closed
    /// while the next agents were starting.
    fn hold_back(&self, plan: &TeamPlan, run: &Run, id: &str, redone: &str) -> bool {
        let held = &mut *run.borrow_mut();
        let Some(member) = held.members.iter().position(|member| member.member_id == id) else { return false };
        let mut all = held.members[member].takes_back.clone().unwrap_or_default();
        if !all.iter().any(|each| each == redone) {
            all.push(redone.to_owned());
        }
        let stopped = held.halted == Some(true) || held.ended == Some(true);
        let redoing = held.members.iter().any(|each| (each.step != MemberStep::Done && all.contains(&each.member_id)) || each.return_to.as_deref() == Some(id));
        let redoing = redoing || recruits_at_work(plan, &held.members, &all);
        if !stopped && !redoing && scripts_to_pass(&plan.crew.members, &held.members, id, &all).is_empty() {
            return false;
        }
        held.members[member].takes_back = Some(all);
        true
    }

    /// Gives the redone work to those that waited for the scripts before them, with what these scripts say of it.
    pub(crate) async fn take_back(self: &Rc<Self>, plan: &TeamPlan, run: &Run) {
        let ids: Vec<String> = run.borrow().members.iter().map(|member| member.member_id.clone()).collect();
        let members = &plan.crew.members;
        for id in ids {
            // stopped or closed while the one before was starting: the others keep what they are owed
            if run.borrow().halted == Some(true) || run.borrow().ended == Some(true) {
                return;
            }
            let Some(member) = member_of(run, &id) else { continue };
            let Some(own) = members.iter().find(|each| each.id == id) else { continue };
            let Some(redone) = member.takes_back.filter(|_| member.step == MemberStep::Started || MEMBER_ENDS.contains(&member.step)) else { continue };
            if redone.iter().any(|redone| member_of(run, redone).is_some_and(|redone| redone.step != MemberStep::Done)) {
                continue;
            }
            // more of what it sent back is still being redone: it goes on once, on all of it
            if run.borrow().members.iter().any(|each| each.return_to.as_deref() == Some(id.as_str())) || recruits_at_work(plan, &run.borrow().members, &redone) {
                continue;
            }
            if !scripts_to_pass(members, &run.borrow().members, &id, &redone).is_empty() {
                continue;
            }
            changed(run, &id, |member| member.takes_back = None);
            let words = self.words(run);
            let redone_count = redone.len();
            let mut texts: Vec<String> = (redone.iter())
                .filter_map(|redone| {
                    let done = member_of(run, redone)?;
                    if done.skipped == Some(true) {
                        return Some((words.left_out)(&self.name_of(plan, redone), &self.host.user()));
                    }
                    let said = done.session_id.map_or_else(String::new, |session| share_of_words(&self.host.last_words(&session), redone_count));
                    Some((words.returned)(&self.name_of(plan, redone), &said))
                })
                .collect();
            texts.extend(members.iter().filter(|step| step.script.is_some()).filter_map(|step| {
                let ran = member_of(run, &step.id).filter(|ran| ran.verdict.is_some())?;
                let between = is_downstream(members, &step.id, &id) && redone.iter().any(|redone| is_downstream(members, redone, &step.id));
                between.then(|| self.script_said(run, &step.name, &ran))
            }));
            texts.extend(self.recruit_brief(plan, run, own).filter(|_| !judged_by(plan, &id).is_empty()));
            let text = texts.join("\n\n");
            if member.step == MemberStep::Started && own.script.is_none() {
                self.deliver(run, &id, &text, false, None);
            } else {
                self.wake(plan, run, &id, &text).await;
            }
        }
    }

    /// The user goes on without a recruit that stopped before its part was done: those who wait for it do no more.
    pub async fn skip(self: &Rc<Self>, run_id: &str, id: &str) -> bool {
        let Some(run) = self.run(run_id).filter(|run| run.borrow().ended != Some(true) && run.borrow().halted != Some(true)) else { return false };
        let Some(plan) = self.plan_of(&run) else { return false };
        let Some(member) = member_of(&run, id).filter(|member| can_skip(&plan.crew.members, member)) else { return false };
        // back to work after a KO: the one that judges it takes the work back as it is
        if let Some(judge) = member.return_to.filter(|to| to != LEAD) {
            changed(&run, &judge, |judge| judge.takes_back.get_or_insert_default().push(id.to_owned()));
        }
        changed(&run, id, |member| {
            (member.step, member.skipped, member.return_to) = (MemberStep::Done, Some(true), None);
            (member.blocked, member.blocked_again, member.error, member.verdict, member.reason) = (None, None, None, None, None);
        });
        self.post(&run, TeamPost { members: Some(vec![id.to_owned()]), ..note(PostKind::Skipped) });
        let name = self.name_of(&plan, id);
        let told = (self.words(&run).left_out)(&name, &self.host.user());
        self.tell_lead(&run, &told, false);
        self.advance(run.clone()).await;
        self.rest(&run, id);
        self.say_all_done(&run);
        self.store();
        true
    }

    fn say_all_done(self: &Rc<Self>, run: &Run) {
        if !run.borrow().members.iter().all(|each| MEMBER_ENDS.contains(&each.step)) {
            return;
        }
        self.post(run, note(PostKind::Done));
        if lead_has_to_decide(run) {
            self.tell_lead(run, &(self.words(run).all_done)(&self.host.user()), false);
        }
    }

    /// Lets the process of an agent done go, unless it owes an answer.
    fn rest(&self, run: &Run, id: &str) {
        let Some(member) = member_of(run, id).filter(|member| member.step == MemberStep::Done) else { return };
        let owes = run.borrow().reply_due.iter().flatten().any(|each| each == id);
        if let Some(session) = member.session_id.filter(|_| !owes) {
            self.host.release(&session);
        }
    }
}

/// Whether what was said at the end goes in the room. A script's output always does; an agent's words do not when they
/// already are there, or when its note, sending work back, said it.
fn reports(run: &Run, member: &TeamRunMember, ending: &Ending, script: bool) -> bool {
    if ending.said.is_empty() || script {
        return !ending.said.is_empty();
    }
    let run = run.borrow();
    let id = Some(member.member_id.as_str());
    if ending.answered || run.members.iter().any(|each| each.return_to.as_deref() == id) {
        return false;
    }
    let last = run.feed.iter().flatten().rfind(|post| matches!(post.kind, PostKind::Say | PostKind::Message | PostKind::User));
    !(ending.spoke && last.is_some_and(|post| post.kind == PostKind::Message && post.from.as_deref() == id))
}

fn lead_has_to_decide(run: &Run) -> bool {
    let run = run.borrow();
    let last = run.feed.iter().flatten().rfind(|post| matches!(post.kind, PostKind::Say | PostKind::Message | PostKind::User));
    if last.is_some_and(|post| post.kind != PostKind::User && post.from.as_deref() == Some(LEAD)) {
        return false;
    }
    run.members.iter().any(|member| member.step == MemberStep::Failed || member.verdict == Some(Verdict::Ko))
}
