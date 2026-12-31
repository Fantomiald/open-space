//! The room of a run: what is said in it, who gets it, and what a session is told of its pipeline.

use std::rc::Rc;

use serde_json::{Map, Value, json};
use shared::automation::teams::{DEFAULT_KO, LEAD, MAX_CHATTER, MEMBER_ENDS, held_by_ko, tagged_names, waits_for_user};
use shared::types::{Finish, MemberStep, Num, PostKind, TeamPost};

use crate::automation::teams::runs::orders::member_of;
use crate::automation::teams::runs::words::{member_mut, note};
use crate::automation::teams::runs::{defused, unsigned};
use crate::automation::teams::{Attached, Run, TeamPlan, Teams};
use crate::automation::teams::{TeamGone, TeamSaid};
use crate::base::text;

fn add(list: &mut Option<Vec<String>>, id: &str) {
    let list = list.get_or_insert_default();
    if !list.iter().any(|each| each == id) {
        list.push(id.to_owned());
    }
}

impl Teams {
    /// A pipeline's session speaks in the room (pipeline_say), as in a chat: those it tags with @Name get it (an agent not
    /// started yet, when it starts); with no tag, an agent's words go to the lead. `news`: a progress update, sent to
    /// nobody it does not tag.
    pub async fn say(self: &Rc<Self>, from_session: &str, words: &str, news: bool) -> Result<TeamSaid, TeamGone> {
        let (run, from) = self.run_of(from_session).ok_or(TeamGone::NotInTeam)?;
        let plan = self.plan_of(&run).ok_or(TeamGone::NotInTeam)?;
        if run.borrow().ended == Some(true) {
            return Err(TeamGone::Ended);
        }
        let name = self.name_of(&plan, &from);
        let said = defused(&unsigned(text::trim(words), &name));
        let halted = run.borrow().halted == Some(true);
        let update = news && from != LEAD && self.tagged(&plan, words).is_empty();
        let message =
            |to: &[String]| TeamPost { from: Some(from.clone()), text: Some(said.clone()), members: Some(to.to_vec()).filter(|to| !to.is_empty()), ..note(PostKind::Message) };
        if update || halted {
            self.post(&run, message(&[]));
            if update {
                add(&mut run.borrow_mut().updated, &from);
            }
            self.store();
            return Ok(TeamSaid { halted, ..TeamSaid::default() });
        }
        let chatter = {
            let held = &mut *run.borrow_mut();
            let chatter = held.chatter.map_or(0.0, |count| count.0) + 1.0;
            held.chatter = Some(Num(chatter));
            chatter
        };
        if chatter > f64::from(MAX_CHATTER) {
            self.post(&run, message(&[]));
            self.store();
            return Ok(TeamSaid { paused: true, ..TeamSaid::default() });
        }
        let mut to: Vec<String> = self.tagged(&plan, &said).into_iter().filter(|id| *id != from).collect();
        if to.is_empty() && from != LEAD {
            to.push(LEAD.to_owned());
        }
        self.post(&run, message(&to));
        add(&mut run.borrow_mut().spoke, &from);
        for id in &to {
            let finished = member_of(&run, id).is_some_and(|member| MEMBER_ENDS.contains(&member.step));
            if finished {
                run.borrow_mut().asked_by.get_or_insert_default().insert(id.clone(), from.clone());
            }
            self.deliver(&run, id, &(self.words(&run).message)(&name, &said), finished, None);
        }
        if chatter == f64::from(MAX_CHATTER) {
            self.tell_lead(&run, &(self.words(&run).paused)(f64::from(MAX_CHATTER), &self.host.user()), true);
        }
        self.store();
        Ok(TeamSaid { to: to.iter().map(|id| self.name_of(&plan, id)).collect(), ..TeamSaid::default() })
    }

    /// The user writes in the room: to those tagged with @Name, else to the lead, who dispatches.
    pub async fn user_says(self: &Rc<Self>, run_id: &str, words: &str, attached: Attached) -> bool {
        let Some(run) = self.run(run_id).filter(|run| run.borrow().ended != Some(true)) else { return false };
        let said = !text::trim(words).is_empty();
        let Some(plan) = self.plan_of(&run).filter(|_| said || !attached.images.is_empty() || !attached.files.is_empty()) else { return false };
        let mut to = self.tagged(&plan, words);
        if to.is_empty() {
            to.push(LEAD.to_owned());
        }
        {
            // the user follows it now: they close it
            let held = &mut *run.borrow_mut();
            (held.chatter, held.auto) = (Some(Num(0.0)), None);
        }
        let (images, uploads) = self.host.keep_attached(&attached).unwrap_or_else(|error| {
            self.host.log("teams: cannot keep what the user attached", Some(&error));
            Default::default()
        });
        let post = TeamPost { text: said.then(|| words.to_owned()), members: Some(to.clone()), ..note(PostKind::User) };
        self.post(&run, TeamPost { images: Some(images).filter(|images| !images.is_empty()), uploads: Some(uploads).filter(|uploads| !uploads.is_empty()), ..post });
        for id in &to {
            self.deliver(&run, id, words, true, Some(attached.clone()));
        }
        self.store();
        true
    }

    /// What these lines of the room came with: the user's pictures and files, once each.
    pub(crate) fn attached_to<'a>(&self, posts: impl IntoIterator<Item = &'a TeamPost>) -> Option<Attached> {
        let (mut names, mut files): (Vec<&String>, Vec<String>) = (Vec::new(), Vec::new());
        for post in posts {
            for name in post.images.iter().flatten() {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            for upload in post.uploads.iter().flatten() {
                if !files.contains(&upload.id) {
                    files.push(upload.id.clone());
                }
            }
        }
        let images: Vec<_> = names.into_iter().filter_map(|name| self.host.kept_image(name)).collect();
        (!images.is_empty() || !files.is_empty()).then_some(Attached { images, files })
    }

    /// Those an answer tags with @Name, `skipped` aside. It counts as the room's chatter: two agents could thank each
    /// other forever.
    pub(super) fn asked_in_reply(self: &Rc<Self>, run: &Run, plan: &TeamPlan, words: &str, skipped: &[&str]) -> Vec<String> {
        let asked: Vec<String> = self.tagged(plan, words).into_iter().filter(|id| !skipped.contains(&id.as_str())).collect();
        if asked.is_empty() || run.borrow().halted == Some(true) {
            return Vec::new();
        }
        let chatter = {
            let held = &mut *run.borrow_mut();
            let chatter = held.chatter.map_or(0.0, |count| count.0) + 1.0;
            held.chatter = Some(Num(chatter));
            chatter
        };
        if chatter == f64::from(MAX_CHATTER) {
            self.tell_lead(run, &(self.words(run).paused)(f64::from(MAX_CHATTER), &self.host.user()), true);
        }
        if chatter > f64::from(MAX_CHATTER) { Vec::new() } else { asked }
    }

    /// Hands a message to a session of the run; an agent's next turn then answers it in the room. One not started gets it
    /// when it starts (its prompt reads the room).
    pub(crate) fn deliver(self: &Rc<Self>, run: &Run, id: &str, words: &str, answer: bool, attached: Option<Attached>) {
        let session = {
            let held = run.borrow();
            if id == LEAD { held.lead_session_id.clone() } else { held.members.iter().find(|member| member.member_id == id).and_then(|member| member.session_id.clone()) }
        };
        let Some(session) = session else { return };
        {
            let held = &mut *run.borrow_mut();
            if let Some(member) = member_mut(held, id).filter(|member| member.step == MemberStep::Blocked) {
                member.step = MemberStep::Started;
            }
            if answer {
                add(&mut held.reply_due, id);
            }
            if let Some(spoke) = &mut held.spoke {
                spoke.retain(|each| each != id);
            }
        }
        self.hand(&session, words, attached);
    }

    /// The members tagged in a text with @Name (any case), the lead as LEAD.
    pub(crate) fn tagged(&self, plan: &TeamPlan, words: &str) -> Vec<String> {
        let ids = self.mention_ids(plan);
        let names: Vec<String> = ids.iter().map(|(name, _)| name.clone()).collect();
        let mut tagged: Vec<String> = Vec::new();
        for name in tagged_names(words, &names) {
            let name = name.to_lowercase();
            if let Some((_, id)) = ids.iter().rev().find(|(each, _)| *each == name)
                && !tagged.contains(id)
            {
                tagged.push(id.clone());
            }
        }
        tagged
    }

    /// What a session of a pipeline is told of it: who is who and where each stands.
    pub fn status(&self, run_id: &str) -> Option<Value> {
        let run = self.run(run_id)?;
        let plan = self.plan_of(&run)?;
        let held = run.borrow().clone();
        let words = self.words(&run);
        let names = |ids: &[String]| ids.iter().map(|id| self.name_of(&plan, id)).collect::<Vec<_>>();
        let agents: Vec<Value> = (held.members.iter())
            .map(|member| {
                let own = plan.crew.members.iter().find(|each| each.id == member.member_id);
                let mut agent = Map::new();
                let mut set = |key: &str, value: Value| agent.insert(key.to_owned(), value);
                set("name", json!(own.map_or(&member.member_id, |own| &own.name)));
                set("job", json!(own.map_or_else(String::new, |own| Self::job_of(&plan, own))));
                if own.is_some_and(|own| own.script.is_some()) {
                    set("script", json!(true));
                    if let Some(code) = member.script.as_ref().and_then(|script| script.code) {
                        set("code", json!(code));
                    }
                }
                set("step", json!(member.step));
                set("waitsFor", json!(own.map_or_else(Vec::new, |own| names(&own.after))));
                set("waitsForUser", json!(own.is_some_and(waits_for_user)));
                if let Some(inviter) = own.and_then(|own| own.recruited_by.as_ref()) {
                    set("recruitedBy", json!(self.name_of(&plan, inviter)));
                }
                if let Some(recruit) = own.and_then(|own| own.recruit.as_ref()) {
                    set("mayRecruit", json!(recruit.max));
                }
                if member.skipped == Some(true) {
                    set("leftOut", json!(true));
                }
                if let Some(wait) = own.and_then(|own| own.wait.as_ref()) {
                    set("wait", json!(self.wait_text(&plan, wait, words)));
                }
                if let Some(after_ko) = own.and_then(|own| own.after_ko.as_ref()).filter(|ids| !ids.is_empty()) {
                    set("startsOnKoOf", json!(names(after_ko)));
                }
                if own.is_some_and(|own| own.finish == Some(Finish::Verdict)) {
                    set("finishesOnVerdict", json!(true));
                }
                set("onKo", json!(own.and_then(|own| own.on_ko.clone()).unwrap_or(DEFAULT_KO)));
                set("sessionId", json!(member.session_id));
                if let Some(blocked) = member.blocked.as_ref().filter(|_| member.step == MemberStep::Blocked) {
                    set("blockedBy", json!(blocked));
                }
                if let Some(verdict) = &member.verdict {
                    set("verdict", json!(verdict));
                    if let Some(reason) = &member.reason {
                        set("reason", json!(reason));
                    }
                }
                let held_by = held_by_ko(&plan.crew.members, &held.members, &member.member_id);
                if !held_by.is_empty() {
                    set("heldByKo", json!(names(&held_by)));
                }
                Value::Object(agent)
            })
            .collect();
        let mut status = json!({ "team": plan.name, "task": held.task, "lead": { "name": plan.crew.lead.name, "sessionId": held.lead_session_id }, "agents": agents });
        if held.halted == Some(true) {
            status["stoppedByUser"] = json!(true);
        }
        Some(status)
    }
}
