//! A script step: a command and no session, its exit code the verdict.

use std::rc::Rc;

use serde_json::json;
use shared::automation::teams::MAX_POST;
use shared::lists::js;
use shared::types::{MemberStep, Num, ScriptOutcome, TeamMember, Verdict};
use tokio::sync::watch;
use tokio::task::spawn_local;

use super::Ending;
use crate::automation::teams::runs::defused;
use crate::automation::teams::runs::orders::member_of;
use crate::automation::teams::runs::stored::run_key;
use crate::automation::teams::runs::words::{LAST_WORDS, dictionary_of, member_mut};
use crate::automation::teams::{Run, TeamPlan, Teams};
use crate::base::text;
use crate::scripts::run::{ScriptOwner, ScriptRefused, ScriptRequest, ScriptResult};

impl Teams {
    /// Runs a script step without holding the caller: the pipeline goes on when it ends.
    pub(crate) fn start_script(self: &Rc<Self>, plan: &TeamPlan, run: &Run, member_id: &str, own: &TeamMember) {
        let stopped = run.borrow().ended == Some(true) || run.borrow().halted == Some(true);
        {
            let held = &mut *run.borrow_mut();
            let Some(member) = member_mut(held, member_id) else { return };
            member.script = Some(ScriptOutcome { code: None, ms: Num(0.0), output: String::new(), timed_out: false, stopped: false });
            member.error = None;
            // stopped while its caller went on: nothing runs, and continue starts it, as a session that is cut
            if stopped {
                member.step = MemberStep::Interrupted;
                if held.halted == Some(true) {
                    let cut = held.cut.get_or_insert_default();
                    if !cut.iter().any(|each| each == member_id) {
                        cut.push(member_id.to_owned());
                    }
                }
                return;
            }
        }
        let Some(script) = own.script.clone() else { return };
        let (stop, stopping) = watch::channel(false);
        self.stop_script(run, member_id);
        let key = run_key(&run.borrow().id, member_id);
        self.running.borrow_mut().insert(key.clone(), stop.clone());
        let cwd = own.cwd.clone().filter(|cwd| !cwd.is_empty()).unwrap_or_else(|| plan.crew.cwd.clone());
        let owner = ScriptOwner::Run(run.borrow().id.clone());
        let request = ScriptRequest { script, cwd, input: Some(self.script_input(plan, run, own)), stop: Some(stopping), owner };
        let running = self.host.run_script(request);
        let (teams, plan, run, own) = (self.clone(), plan.clone(), run.clone(), own.clone());
        spawn_local(async move {
            let result = running.await;
            // stopped or started again meanwhile: what this run of it gives changes nothing
            if !teams.running.borrow().get(&key).is_some_and(|current| current.same_channel(&stop)) {
                return;
            }
            // stopped by no one here: Atrium is quitting, and load says it was interrupted
            if result.as_ref().is_ok_and(|result| result.outcome.stopped) {
                return;
            }
            teams.running.borrow_mut().remove(&key);
            match result {
                Ok(result) => {
                    let plan = teams.plan_of(&run).unwrap_or(plan);
                    teams.script_ended(&plan, &run, &own, result).await;
                }
                Err(refused) => {
                    let words = &dictionary_of(&teams.language_of(&run)).scripts;
                    let message = match &refused {
                        ScriptRefused::Key(name) => (words.missing_key)(name),
                        ScriptRefused::Folder(_) => words.folder.to_owned(),
                        ScriptRefused::Linked(why) => why.clone(),
                    };
                    teams.step_failed(&run, &own.id, &own.name, &message, &refused.to_string());
                    teams.store();
                }
            }
        });
    }

    /// The one line a script step reads on its standard input: the run's task and the last words of the steps before it.
    fn script_input(&self, plan: &TeamPlan, run: &Run, own: &TeamMember) -> String {
        let before: Vec<_> = (own.after.iter())
            .filter_map(|id| {
                let done = member_of(run, id)?;
                let output = match (done.script, done.session_id) {
                    (Some(script), _) => done.verdict.map(|_| script.output)?,
                    (None, session) => js::head(&self.host.last_words(&session?), LAST_WORDS),
                };
                Some(json!({ "name": self.name_of(plan, id), "output": output }))
            })
            .collect();
        format!("{}\n", json!({ "task": run.borrow().task, "before": before }))
    }

    /// Exit code 0 is OK; any other, or no time left, is KO.
    async fn script_ended(self: &Rc<Self>, plan: &TeamPlan, run: &Run, own: &TeamMember, result: ScriptResult) {
        let words = self.words(run);
        let mut outcome = result.outcome;
        let code = outcome.code.map(|code| code.0);
        let ko = outcome.timed_out || code != Some(0.0);
        outcome.output = defused(&outcome.output);
        let said = text::slice(text::trim(&outcome.output), -(MAX_POST as i64), None);
        {
            let held = &mut *run.borrow_mut();
            let Some(member) = member_mut(held, &own.id) else { return };
            member.verdict = Some(if ko { Verdict::Ko } else { Verdict::Ok });
            if ko {
                let minutes = own.script.as_ref().map_or(0.0, |script| script.minutes.0);
                member.reason = Some(if outcome.timed_out { (words.script_timed_out)(minutes) } else { (words.script_reason)(code, js::round(outcome.ms.0 / 1000.0)) });
            }
            member.script = Some(outcome);
        }
        self.end_step(Some(plan), run, &own.id, Ending { said, answered: false, spoke: false, replying: false }).await;
    }
}
