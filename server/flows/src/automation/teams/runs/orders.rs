//! What the user, the lead and the agents order on a run.

use std::rc::Rc;

use shared::automation::teams::{LEAD, MAX_VERDICT, MEMBER_ENDS, asks_user, can_relaunch, can_send_back, held_by_ko, is_downstream, unknown_tags, waits_for_user};
use shared::lists::js;
use shared::lists::tags::{renamed_tags, renamed_tags_by_hand, stored_tags, tags_by_hand};
use shared::types::{GeneratedPicture, Manual, MemberStep, Num, PostKind, PostPage, ResultInfo, SentFile, SessionState, TagsByHand, TeamMember, TeamPost, TeamRunMember, Verdict};

use super::recruits::{judged_by, worn_out};
use super::stored::{alive, blocked_of, run_key};
use super::words::{agents_of, defused, member_mut, note};
use crate::automation::teams::{Run, TeamPlan, Teams};
use crate::base::text;
use crate::claude::stream::result_card::short_result;
use crate::i18n::st;

/// Before a member's id in `cut`: its send back was written down in a stopped run, and its note has not left.
const UNSENT: &str = "unsent ";

/// Why a member cannot be sent back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendBackError {
    Unknown,
    Ended,
    /// by itself
    Own,
    NotDone,
    TooMany,
    /// by the one that judges it, whose verdict does it
    ByVerdict,
}

/// Why a verdict is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerdictError {
    NotInTeam,
    Ended,
    Lead,
    /// a KO once the part is done, which would route nothing
    Done,
    /// a KO that names none of the recruits it judges, whose names these are
    Unnamed(Vec<String>),
}

pub(crate) fn working(state: Option<SessionState>) -> bool {
    matches!(state, Some(SessionState::Work | SessionState::Perm | SessionState::Starting))
}

/// What a message carries, kept from passing for Snowkite: whole, a line of the room cuts it to what it holds.
fn said(text: &str) -> String {
    defused(text::trim(text))
}

fn optional(text: String) -> Option<String> {
    Some(text).filter(|text| !text.is_empty())
}

pub(crate) fn sessions_of(run: &Run) -> Vec<String> {
    let run = run.borrow();
    let lead = run.lead_session_id.iter();
    lead.chain(run.members.iter().filter_map(|member| member.session_id.as_ref())).cloned().collect()
}

pub(crate) fn member_of(run: &Run, id: &str) -> Option<TeamRunMember> {
    run.borrow().members.iter().find(|member| member.member_id == id).cloned()
}

impl Teams {
    /// The run with this id, when it goes on: neither closed nor stopped.
    fn going(&self, run_id: &str) -> Option<Run> {
        self.run(run_id).filter(|run| run.borrow().ended != Some(true) && run.borrow().halted != Some(true))
    }

    /// The user's go for a member that waits for it; `words`: what they said with it, kept in the room and given to the
    /// member.
    pub async fn approve(self: &Rc<Self>, run_id: &str, member_id: &str, words: &str) -> bool {
        let Some(run) = self.going(run_id) else { return false };
        {
            let mut held = run.borrow_mut();
            let Some(member) = member_mut(&mut held, member_id).filter(|member| matches!(member.step, MemberStep::Waiting | MemberStep::Ready)) else {
                return false;
            };
            member.approved = Some(true);
        }
        self.post(&run, TeamPost { members: Some(vec![member_id.to_owned()]), text: optional(said(words)), ..note(PostKind::Go) });
        self.advance(run).await;
        true
    }

    /// The user's no for a member that waits for their go: it keeps waiting, and the lead hears it with their words.
    pub fn decline(self: &Rc<Self>, run_id: &str, member_id: &str, words: &str) -> bool {
        let Some(run) = self.run(run_id).filter(|run| run.borrow().ended != Some(true)) else { return false };
        let Some(plan) = self.plan_of(&run) else { return false };
        if !member_of(&run, member_id).is_some_and(|member| member.step == MemberStep::Ready) {
            return false;
        }
        let said = said(words);
        self.post(&run, TeamPost { members: Some(vec![member_id.to_owned()]), text: optional(said.clone()), ..note(PostKind::Declined) });
        let told = (self.words(&run).declined)(&self.name_of(&plan, member_id), &self.host.user(), &said);
        self.tell_lead(&run, &told, true);
        self.store();
        true
    }

    /// Sends a done (or failed) member back to work with a note, the room's chatter cap left aside: its session goes on
    /// with the note (or starts again when it is gone), and once done again its work goes back to `from` (LEAD or a
    /// member; none: the user). At most MAX_SEND_BACKS times per member and run.
    pub async fn send_back(self: &Rc<Self>, run_id: &str, member_id: &str, words: &str, from: Option<&str>) -> Result<(), SendBackError> {
        let run = self.run(run_id).ok_or(SendBackError::Unknown)?;
        let plan = self.plan_of(&run).ok_or(SendBackError::Unknown)?;
        let member = member_of(&run, member_id).ok_or(SendBackError::Unknown)?;
        if run.borrow().ended == Some(true) {
            return Err(SendBackError::Ended);
        }
        if from == Some(member_id) {
            return Err(SendBackError::Own);
        }
        // as through MCP: an agent or the lead that sends a script back would run it at will, past the user's go
        if from.is_some() && plan.crew.members.iter().any(|each| each.id == member_id && each.script.is_some()) {
            return Err(SendBackError::Unknown);
        }
        if !MEMBER_ENDS.contains(&member.step) {
            return Err(SendBackError::NotDone);
        }
        let judging = |from: &str| member_of(&run, from).is_some_and(|from| from.step == MemberStep::Started);
        if from.is_some_and(|from| judging(from) && judged_by(&plan, from).contains(&member_id.to_owned())) {
            return Err(SendBackError::ByVerdict);
        }
        if !can_send_back(&member) {
            return Err(SendBackError::TooMany);
        }
        self.rework(&plan, &run, member_id, words, from).await;
        Ok(())
    }

    /// `send_back` once it is allowed, as also a KO does for those the pipeline links to it.
    pub(crate) async fn rework(self: &Rc<Self>, plan: &TeamPlan, run: &Run, member_id: &str, words: &str, from: Option<&str>) {
        let Some(text) = self.note_send_back(plan, run, member_id, words, from) else { return };
        let message = self.sent_back_text(plan, run, &text, from);
        self.wake(plan, run, member_id, &message).await;
        self.advance(run.clone()).await;
    }

    /// Writes a send back down, in the run and in its room; the note as it goes to the member.
    fn note_send_back(&self, plan: &TeamPlan, run: &Run, member_id: &str, words: &str, from: Option<&str>) -> Option<String> {
        let text = said(words);
        {
            let mut held = run.borrow_mut();
            let member = member_mut(&mut held, member_id)?;
            member.sent_back = Some(Num(member.sent_back.map_or(0.0, |times| times.0) + 1.0));
            member.return_to = from.map(str::to_owned);
            member.error = None;
        }
        let post = TeamPost { members: Some(vec![member_id.to_owned()]), from: from.map(str::to_owned), text: optional(text.clone()), ..note(PostKind::SentBack) };
        self.post(run, post);
        // before anything is awaited: a script after it, running or cut, works on what is about to change
        self.rewind_after(plan, run, member_id, None, false);
        Some(text)
    }

    /// A send back in a run stopped before its note left: it waits, interrupted, for the run to go on.
    pub(crate) fn hold_send_back(&self, plan: &TeamPlan, run: &Run, member_id: &str, words: &str, from: &str) {
        if self.note_send_back(plan, run, member_id, words, Some(from)).is_none() {
            return;
        }
        let held = &mut *run.borrow_mut();
        if let Some(member) = member_mut(held, member_id) {
            member.step = MemberStep::Interrupted;
        }
        held.cut.get_or_insert_default().extend([member_id.to_owned(), format!("{UNSENT}{member_id}")]);
    }

    /// The note of a send back that waited for the run to go on.
    async fn send_held_note(self: &Rc<Self>, plan: &TeamPlan, run: &Run, member: &TeamRunMember) {
        let note = (run.borrow().feed.iter().flatten())
            .rfind(|post| post.kind == PostKind::SentBack && post.members.iter().flatten().any(|id| *id == member.member_id))
            .and_then(|post| post.text.clone())
            .unwrap_or_default();
        let message = self.sent_back_text(plan, run, &note, member.return_to.as_deref());
        self.wake(plan, run, &member.member_id, &message).await;
    }

    /// A script's run that no longer counts stops: the step waits to run again, after the user's go when it is behind one.
    fn rewind(&self, run: &Run, own: &TeamMember) {
        self.stop_script(run, &own.id);
        if let Some(member) = member_mut(&mut run.borrow_mut(), &own.id) {
            (member.verdict, member.reason) = (None, None);
            member.step = MemberStep::Waiting;
            if waits_for_user(own) {
                member.approved = None;
            }
        }
    }

    /// The scripts after a step that redoes its work run again once it is redone, not on the work as it was: when it is
    /// sent back, and when it is done (`done`), for those started meanwhile and those that had ended on the old work.
    /// `except`: the one that takes the work back, started again by that.
    pub(crate) fn rewind_after(&self, plan: &TeamPlan, run: &Run, redone: &str, except: Option<&str>, done: bool) {
        let members = &plan.crew.members;
        let stale: Vec<String> = (run.borrow().members.iter())
            .filter(|member| Some(member.member_id.as_str()) != except)
            .filter(|member| matches!(member.step, MemberStep::Started | MemberStep::Interrupted) || (done && member.step == MemberStep::Done))
            .map(|member| member.member_id.clone())
            .collect();
        for own in members.iter().filter(|own| own.script.is_some() && stale.contains(&own.id)) {
            if is_downstream(members, redone, &own.id) {
                self.rewind(run, own);
            }
        }
    }

    /// Starts a done member's turn again with a message: in its session when Snowkite still has it, else in a new one
    /// (its prompt reads the room).
    pub(crate) async fn wake(self: &Rc<Self>, plan: &TeamPlan, run: &Run, member_id: &str, message: &str) {
        {
            let mut held = run.borrow_mut();
            let Some(member) = member_mut(&mut held, member_id) else { return };
            (member.verdict, member.reason, member.takes_back) = (None, None, None);
            (member.redo, member.skipped) = (None, None);
        }
        // behind the user's go, each run of a script asks for it again: advance then says it waits
        if let Some(own) = plan.crew.members.iter().find(|own| own.id == member_id && own.script.is_some() && waits_for_user(own)) {
            self.rewind(run, own);
            return;
        }
        let session = member_of(run, member_id).and_then(|member| member.session_id).filter(|session| self.host.session_state(session).is_some());
        let Some(session) = session else {
            self.start_member(plan, run, member_id).await;
            return;
        };
        let now = self.host.now() as f64;
        {
            let mut held = run.borrow_mut();
            if let Some(member) = member_mut(&mut held, member_id) {
                (member.step, member.started_at) = (MemberStep::Started, Some(Num(now)));
                (member.late, member.nudged) = (None, None);
            }
            if let Some(spoke) = &mut held.spoke {
                spoke.retain(|each| each != member_id);
            }
        }
        self.hand(&session, message, None);
    }

    /// Starts a member that waits, on the lead's or the user's word.
    pub async fn start_now(self: &Rc<Self>, run_id: &str, member_id: &str) -> bool {
        let Some(run) = self.going(run_id) else { return false };
        let Some(plan) = self.plan_of(&run) else { return false };
        let Some(member) = member_of(&run, member_id).filter(|member| matches!(member.step, MemberStep::Waiting | MemberStep::Ready)) else { return false };
        // the lead's signal, which a script step takes only when that is what it waits for
        if let Some(own) = plan.crew.members.iter().find(|own| own.id == member_id && own.script.is_some()) {
            let for_lead = matches!(own.wait, Some(shared::types::TeamWait::Lead { .. }));
            if !(for_lead && member.step == MemberStep::Ready) {
                return false;
            }
        }
        self.start_member(&plan, &run, member_id).await;
        self.store();
        true
    }

    /// Starts again a member that was interrupted or failed: in its session when it is still there.
    pub async fn relaunch(self: &Rc<Self>, run_id: &str, member_id: &str) -> bool {
        let Some(run) = self.going(run_id) else { return false };
        let Some(plan) = self.plan_of(&run) else { return false };
        let Some(member) = member_of(&run, member_id).filter(can_relaunch) else { return false };
        let session = member.session_id.filter(|session| self.host.session_state(session).is_some());
        if let Some(member) = member_mut(&mut run.borrow_mut(), member_id) {
            (member.verdict, member.reason, member.error) = (None, None, None);
            if session.is_some() {
                (member.step, member.blocked) = (MemberStep::Started, None);
            }
        }
        self.post(&run, TeamPost { members: Some(vec![member_id.to_owned()]), ..note(PostKind::Resumed) });
        match session {
            Some(session) => self.hand(&session, self.words(&run).resume, None),
            None => self.start_member(&plan, &run, member_id).await,
        }
        self.store();
        true
    }

    /// Closes a run; the sessions to put to rest.
    pub fn end(&self, run_id: &str) -> Vec<String> {
        let Some(run) = self.run(run_id) else { return Vec::new() };
        let resting = self.close(&run);
        self.store();
        resting
    }

    /// The run goes on another account; the sessions that follow it.
    pub fn set_account(&self, run_id: &str, account: &str) -> Vec<String> {
        let Some(run) = self.run(run_id).filter(|run| run.borrow().ended != Some(true)) else { return Vec::new() };
        run.borrow_mut().account = Some(account.to_owned());
        self.store();
        let run = run.borrow();
        let own = |id: &str| run.crew.iter().flat_map(|crew| &crew.members).any(|member| member.id == id && member.account.is_some());
        let members = run.members.iter().filter(|member| !own(&member.member_id)).filter_map(|member| member.session_id.clone());
        run.lead_session_id.clone().into_iter().chain(members).collect()
    }

    /// Stops a run: the turns and scripts under way are cut, and nothing starts until it goes on.
    pub fn halt(&self, run_id: &str) -> bool {
        let Some(run) = self.going(run_id) else { return false };
        run.borrow_mut().halted = Some(true);
        let at_work: Vec<(String, String)> = {
            let run = run.borrow();
            let lead = run.lead_session_id.iter().map(|session| (LEAD.to_owned(), session.clone()));
            let members = run.members.iter().filter(|member| member.step == MemberStep::Started);
            lead.chain(members.filter_map(|member| Some((member.member_id.clone(), member.session_id.clone()?)))).collect()
        };
        let cut: Vec<(String, String)> = at_work.into_iter().filter(|(_, session)| working(self.host.session_state(session))).collect();
        let scripts = self.stop_scripts(&run);
        {
            let mut held = run.borrow_mut();
            held.cut = Some(cut.iter().map(|(id, _)| id.clone()).chain(scripts).collect());
            drop_last(&mut held.feed, &PostKind::Continued);
        }
        self.post(&run, note(PostKind::Halted));
        for (_, session) in &cut {
            self.host.interrupt(session);
        }
        // one done its part, that a message was about to wake, stays asleep too
        for session in sessions_of(&run) {
            self.host.unline(&session);
        }
        self.store();
        true
    }

    /// A stopped run goes on: `continue` of the old server.
    pub async fn go_on(self: &Rc<Self>, run_id: &str) -> bool {
        let Some(run) = self.run(run_id).filter(|run| run.borrow().ended != Some(true) && run.borrow().halted == Some(true)) else { return false };
        let words = self.words(&run);
        let cut = {
            let mut held = run.borrow_mut();
            held.halted = None;
            held.cut.take().unwrap_or_default()
        };
        for session in sessions_of(&run) {
            self.host.reline(&session);
        }
        let undone = {
            let mut held = run.borrow_mut();
            held.chatter = Some(Num(0.0));
            held.members.iter_mut().filter(|member| worn_out(member)).for_each(|member| member.kos = None);
            drop_last(&mut held.feed, &PostKind::Halted)
        };
        if !undone {
            self.post(&run, note(PostKind::Continued));
        }
        let plan = self.plan_of(&run);
        let ids: Vec<String> = run.borrow().members.iter().map(|member| member.member_id.clone()).filter(|id| cut.contains(id)).collect();
        for (at, id) in ids.iter().enumerate() {
            // stopped again while a session started: those left wait for the next time
            if run.borrow().halted == Some(true) {
                let left = cut.iter().filter(|each| ids[at..].iter().any(|id| id == each.trim_start_matches(UNSENT))).cloned();
                run.borrow_mut().cut.get_or_insert_default().extend(left);
                self.store();
                break;
            }
            // as it stands now that its turn comes: a script started before it may have waited
            let Some(member) = member_of(&run, id).filter(|member| member.step == MemberStep::Interrupted) else { continue };
            // a script that was cut runs again from its start, after the user's go when it is behind one
            if member.script.is_some() {
                if let Some(plan) = &plan {
                    self.wake(plan, &run, &member.member_id, words.go_on).await;
                }
            } else if cut.contains(&format!("{UNSENT}{id}")) {
                if let Some(plan) = &plan {
                    self.send_held_note(plan, &run, &member).await;
                }
            } else if let Some(session) = member.session_id.filter(|session| alive(self.host.session_state(session))) {
                if let Some(member) = member_mut(&mut run.borrow_mut(), &member.member_id) {
                    member.step = MemberStep::Started;
                }
                self.hand(&session, words.go_on, None);
            }
        }
        self.tell_lead(&run, &(words.continued)(&self.host.user()), false);
        if let Some(plan) = &plan {
            for held in ko_holding(plan, &run) {
                let told = (words.member_ko)(&self.name_of(plan, &held.member_id), held.reason.as_deref().unwrap_or_default(), &self.host.user());
                self.tell_lead(&run, &told, true);
            }
        }
        self.advance(run).await;
        true
    }

    /// An agent's verdict on its part. A KO comes before the part is done: once done, those after it may have started, and
    /// the KO would route nothing; an OK after a KO frees those it held.
    pub async fn verdict(self: &Rc<Self>, session_id: &str, ok: bool, reason: &str) -> Result<(), VerdictError> {
        self.verdict_on(session_id, ok, reason, &[]).await
    }

    /// [`verdict`](Self::verdict) of one that judges recruits: its KO names those who start again, in `agents` or with an
    /// "@" in its reason.
    pub async fn verdict_on(self: &Rc<Self>, session_id: &str, ok: bool, reason: &str, agents: &[String]) -> Result<(), VerdictError> {
        let (run, id) = self.run_of(session_id).ok_or(VerdictError::NotInTeam)?;
        if run.borrow().ended == Some(true) {
            return Err(VerdictError::Ended);
        }
        let done = member_of(&run, &id).is_some_and(|member| member.step == MemberStep::Done);
        let redo = if ok || done { Vec::new() } else { self.named_recruits(&run, &id, reason, agents)? };
        let cleared = {
            let mut held = run.borrow_mut();
            let member = member_mut(&mut held, &id).ok_or(VerdictError::Lead)?;
            let done = member.step == MemberStep::Done;
            if !ok && done && member.verdict != Some(Verdict::Ko) {
                return Err(VerdictError::Done);
            }
            let cleared = ok && done && member.verdict == Some(Verdict::Ko);
            member.verdict = Some(if ok { Verdict::Ok } else { Verdict::Ko });
            member.reason = optional(js::head(&defused(text::trim(reason)), MAX_VERDICT));
            member.redo = Some(redo).filter(|redo| !redo.is_empty());
            cleared
        };
        if cleared {
            self.post(&run, TeamPost { members: Some(vec![id]), ..note(PostKind::Done) });
            self.advance(run).await;
        } else {
            self.store();
        }
        Ok(())
    }

    pub fn rename(&self, run_id: &str, name: &str) {
        let Some(run) = self.run(run_id) else { return };
        run.borrow_mut().team_name = js::head(name, 60);
        self.store();
    }

    /// What a member sent the user (its SendUserFile, or a result card): shown in the room too, under its name, sent to
    /// nobody.
    pub fn files_sent(&self, session_id: &str, caption: &str, files: Vec<SentFile>, result: Option<&ResultInfo>, generated: Option<GeneratedPicture>) {
        let Some((run, from)) = self.run_of(session_id) else { return };
        if run.borrow().ended == Some(true) || (files.is_empty() && result.is_none()) {
            return;
        }
        let files = Some(files).filter(|files| !files.is_empty());
        self.post(&run, TeamPost { from: Some(from), text: optional(said(caption)), files, result: result.map(short_result), generated, ..note(PostKind::Message) });
        self.store();
    }

    /// A page a member published: shown in the room once, however often it is published.
    pub fn page_published(&self, session_id: &str, page: PostPage) {
        let Some((run, from)) = self.run_of(session_id) else { return };
        if run.borrow().ended == Some(true) {
            return;
        }
        let url = page.url.clone();
        self.post(&run, TeamPost { from: Some(from), page: Some(page), ..note(PostKind::Message) });
        if let Some(feed) = &mut run.borrow_mut().feed {
            let shown = feed.last().map(|post| post.id);
            feed.retain(|post| Some(post.id) == shown || post.page.as_ref().is_none_or(|page| page.url != url));
        }
        self.store();
    }

    /// An agent changed what it leaves pending (set_pending): a blocked one with nothing left is at work again, without
    /// waiting for its turn to end.
    pub fn pending_changed(&self, session_id: &str) {
        let Some((run, id)) = self.run_of(session_id) else { return };
        if run.borrow().ended == Some(true) || !blocked_of(&self.host.pending(session_id)).is_empty() {
            return;
        }
        {
            let mut held = run.borrow_mut();
            let Some(member) = member_mut(&mut held, &id).filter(|member| member.step == MemberStep::Blocked) else { return };
            (member.step, member.blocked) = (MemberStep::Started, None);
        }
        self.store();
    }

    pub fn set_tags(&self, run_id: &str, tags: &[String], by_hand: bool) {
        let Some(run) = self.run(run_id) else { return };
        {
            let mut held = run.borrow_mut();
            let before = held.tags.take().unwrap_or_default();
            let kept = stored_tags(&serde_json::json!({ "tags": tags }));
            if by_hand {
                let manual = held.manual.get_or_insert_with(untouched);
                manual.tags = true;
                let next = tags_by_hand(Some(&manual.by_hand), &before, &kept);
                // a list that comes out empty leaves the one held, as the spread of the old server does
                manual.by_hand.added = next.added.or_else(|| manual.by_hand.added.take());
                manual.by_hand.removed = next.removed.or_else(|| manual.by_hand.removed.take());
            }
            held.tags = Some(kept).filter(|kept| !kept.is_empty());
        }
        self.store();
    }

    pub fn section_by_hand(&self, run_id: &str) {
        let Some(run) = self.run(run_id) else { return };
        {
            let mut held = run.borrow_mut();
            let manual = held.manual.get_or_insert_with(untouched);
            if manual.section {
                return;
            }
            manual.section = true;
        }
        self.store();
    }

    pub fn rename_tag(&self, from: &str, to: &str) {
        let mut changed = false;
        for run in self.all_runs() {
            let run = &mut *run.borrow_mut();
            if let Some(tags) = run.tags.as_ref().and_then(|tags| renamed_tags(tags, from, to)) {
                run.tags = Some(tags);
                changed = true;
            }
            if let Some(manual) = &mut run.manual
                && let Some(by_hand) = renamed_tags_by_hand(&manual.by_hand, from, to)
            {
                manual.by_hand = by_hand;
                changed = true;
            }
        }
        if changed {
            self.store();
        }
    }

    /// Closes a run and takes it out of the list; its sessions.
    pub fn forget(&self, run_id: &str) -> Vec<String> {
        let Some(run) = self.run(run_id) else { return Vec::new() };
        let sessions = self.close(&run);
        self.runs.borrow_mut().retain(|each| !Rc::ptr_eq(each, &run));
        self.store();
        sessions
    }

    /// Opens a closed run again.
    pub async fn reopen(self: &Rc<Self>, run_id: &str) -> Result<(), String> {
        let run = self.run(run_id).filter(|run| run.borrow().ended == Some(true) && self.plan_of(run).is_some());
        let run = run.ok_or_else(|| st().teams.cannot_reopen.to_owned())?;
        {
            let mut held = run.borrow_mut();
            (held.ended, held.reopened, held.chatter, held.error) = (Some(false), Some(true), Some(Num(0.0)), None);
        }
        self.post(&run, note(PostKind::Reopened));
        self.interrupt_gone(&run);
        self.advance(run).await;
        Ok(())
    }

    /// Snowkite stops with messages of these sessions still waiting for a place: they are not kept, so their agents show as
    /// interrupted, to relaunch.
    pub fn cut_off(&self, session_ids: &[String]) {
        for session_id in session_ids {
            let Some((run, id)) = self.run_of(session_id) else { continue };
            {
                let mut held = run.borrow_mut();
                if held.ended == Some(true) {
                    continue;
                }
                let Some(member) = member_mut(&mut held, &id).filter(|member| member.step == MemberStep::Started) else { continue };
                member.step = MemberStep::Interrupted;
            }
            self.post(&run, TeamPost { members: Some(vec![id]), ..note(PostKind::Interrupted) });
        }
        self.store();
    }

    /// A message for this session waits for a place among the live ones: the room says it.
    pub fn waits_for_seat(&self, session_id: &str, places: usize) {
        let Some((run, from)) = self.run_of(session_id).filter(|(run, _)| run.borrow().ended != Some(true)) else { return };
        self.post(&run, TeamPost { from: Some(from), text: Some(places.to_string()), ..note(PostKind::Seat) });
        self.store();
    }

    /// The names that can be tagged in a run: the lead's, then the agents'.
    pub fn names_of(&self, run_id: &str) -> Vec<String> {
        let Some(plan) = self.run(run_id).and_then(|run| self.plan_of(&run)) else { return Vec::new() };
        std::iter::once(plan.crew.lead.name.clone()).chain(agents_of(&plan.crew.members).map(|member| member.name.clone())).collect()
    }

    /// The "@Word" of a message that reach nobody in this run.
    pub fn lost_tags(&self, run_id: &str, text: &str) -> Vec<String> {
        let plan = self.run(run_id).and_then(|run| self.plan_of(&run));
        let mut names: Vec<String> = plan.iter().flat_map(|plan| self.mention_ids(plan)).map(|(name, _)| name).collect();
        names.extend(optional(self.host.user()));
        unknown_tags(text, &names)
    }

    /// The sessions of a run still open.
    pub fn sessions_of_run(&self, run_id: &str) -> Vec<String> {
        self.run(run_id).filter(|run| run.borrow().ended != Some(true)).map_or_else(Vec::new, |run| sessions_of(&run))
    }

    /// Whether something goes on in a run by itself: its lead, an agent or a script at work, starting, or paused by the usage limit,
    /// or an agent waiting for its time (a delay, a pull request, a go). Not one left open on a failed, blocked or
    /// interrupted agent, a KO, or halted: only the user moves it on.
    pub fn is_working(&self, run_id: &str) -> bool {
        let Some(run) = self.going(run_id) else { return false };
        run.borrow().members.iter().any(|member| member.step == MemberStep::Ready) || self.somebody_works(&run)
    }

    /// Whether a run only waits for the user's go: nobody is at work in it, and no agent waits for anything else.
    pub fn only_waits_for_go(&self, run_id: &str) -> bool {
        let Some(run) = self.going(run_id) else { return false };
        let plan = self.plan_of(&run);
        let team = plan.as_ref().map(|plan| plan.crew.members.as_slice());
        let asks = {
            let held = run.borrow();
            let mut ready = held.members.iter().filter(|member| member.step == MemberStep::Ready).peekable();
            ready.peek().is_some() && ready.all(|member| asks_user(&held, member, team))
        };
        asks && !self.somebody_works(&run)
    }

    fn somebody_works(&self, run: &Run) -> bool {
        let id = run.borrow().id.clone();
        self.has_step_running(&id) || sessions_of(run).iter().any(|session| working(self.host.session_state(session)) || self.host.paused(session))
    }

    /// Marks a run closed and stops its scripts; its sessions.
    pub(crate) fn close(&self, run: &Run) -> Vec<String> {
        {
            let mut held = run.borrow_mut();
            held.ended = Some(true);
            (held.reopened, held.auto, held.halted, held.cut) = (None, None, None, None);
        }
        self.stop_scripts(run);
        if let Some(feed) = &mut run.borrow_mut().feed {
            feed.drain(..feed.len().saturating_sub(shared::automation::teams::KEPT_ENDED_POSTS));
        }
        sessions_of(run)
    }

    pub(crate) fn stop_script(&self, run: &Run, member_id: &str) -> bool {
        let key = run_key(&run.borrow().id, member_id);
        let stop = self.running.borrow_mut().remove(&key);
        stop.map(|stop| stop.send_replace(true)).is_some()
    }

    /// Stops the run's scripts, which are then interrupted; their member ids.
    fn stop_scripts(&self, run: &Run) -> Vec<String> {
        let ids: Vec<String> = run.borrow().members.iter().map(|member| member.member_id.clone()).collect();
        let stopped: Vec<String> = ids.into_iter().filter(|id| self.stop_script(run, id)).collect();
        for member in run.borrow_mut().members.iter_mut().filter(|member| stopped.contains(&member.member_id)) {
            member.step = MemberStep::Interrupted;
        }
        stopped
    }

    /// The step waits to be relaunched: its session, or its script, could not start. `error`: what goes in the log.
    pub(crate) fn step_failed(self: &Rc<Self>, run: &Run, member_id: &str, name: &str, message: &str, error: &str) {
        let message = js::head(message, 300);
        if let Some(member) = member_mut(&mut run.borrow_mut(), member_id) {
            (member.step, member.error) = (MemberStep::Failed, Some(message.clone()));
        }
        self.post(run, TeamPost { from: Some(member_id.to_owned()), text: Some(message.clone()), ..note(PostKind::Failed) });
        let team = run.borrow().team_name.clone();
        self.host.log(&format!("team {team}: {name}"), Some(error));
        let told = (self.words(run).member_failed)(name, &message);
        self.tell_lead(run, &told, false);
    }
}

/// Those whose KO holds somebody back.
fn ko_holding(plan: &TeamPlan, run: &Run) -> Vec<TeamRunMember> {
    let run = run.borrow();
    let held: Vec<String> = run.members.iter().flat_map(|member| held_by_ko(&plan.crew.members, &run.members, &member.member_id)).collect();
    run.members.iter().filter(|member| held.contains(&member.member_id)).cloned().collect()
}

/// Takes the last line of the room off when it is of this kind; whether it was.
fn drop_last(feed: &mut Option<Vec<TeamPost>>, kind: &PostKind) -> bool {
    let Some(feed) = feed else { return false };
    let found = feed.last().is_some_and(|post| post.kind == *kind);
    if found {
        feed.pop();
    }
    found
}

fn untouched() -> Manual {
    Manual { tags: false, section: false, by_hand: TagsByHand { added: None, removed: None } }
}
