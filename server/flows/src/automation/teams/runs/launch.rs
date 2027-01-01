//! A launch, and what starts the steps whose turn it is.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use shared::automation::teams::{LEAD, agent_copy, is_model_name, is_recruit_of, next_steps, repo_matches, starts_at_launch};
use shared::lists::js;
use shared::types::{
    ChecksState, Effort, LaunchChoice, MemberStep, Num, OrEmpty, PostKind, PullRequestEvent, PullRequestLink, PullRequestState, ReviewState, Team, TeamLead, TeamMember, TeamPost,
    TeamRun, TeamRunAgent, TeamRunCrew, TeamRunMember, TeamWait,
};
use tokio::sync::oneshot;
use tokio::task::spawn_local;

use super::pipelines::new_id;
use super::stored::run_key;
use super::words::{agents_of, current_language, member_mut, note, posts_to};
use crate::automation::teams::{Attached, OnWait, Run, StartAsked, TeamPlan, Teams};
use crate::base::text;
use crate::i18n::st;

/// Runs `work` as a promise of the old server runs: at once up to its first wait, and then to its end even if nobody
/// waits for it any more.
pub(crate) fn whole(work: impl Future<Output = ()> + 'static) -> LocalBoxFuture<'static, ()> {
    async move {
        let mut work = Box::pin(work);
        if futures_util::poll!(work.as_mut()).is_pending() {
            // it ends in an error only when it panicked, which the runtime already said
            let _ = spawn_local(work).await;
        }
    }
    .boxed_local()
}

/// The lead and members of a run: copies, with a launch's own model, effort and account for some of them, by first name.
fn with_choices(team: &Team, choices: &[LaunchChoice]) -> Result<(TeamLead, Vec<TeamMember>), String> {
    let mut lead = team.input.lead.clone();
    let mut members = team.input.members.clone();
    for choice in choices {
        let wanted = text::trim(&choice.name).to_lowercase();
        let is_lead = lead.name.to_lowercase() == wanted;
        let member = members.iter_mut().find(|member| member.script.is_none() && member.name.to_lowercase() == wanted);
        if !is_lead && member.is_none() {
            let names: Vec<String> = std::iter::once(lead.name.clone()).chain(agents_of(&team.input.members).map(|member| member.name.clone())).collect();
            return Err((st().teams.mcp.no_teammate)(&names));
        }
        let model = choice.model.as_deref().filter(|model| !model.is_empty());
        if model.is_some_and(|model| !is_model_name(model)) {
            return Err(st().teams.errors.model.to_owned());
        }
        let effort = choice.effort.as_ref().and_then(|effort| effort.0.clone());
        if matches!(effort, Some(Effort::Other(_))) {
            return Err(st().teams.errors.effort.to_owned());
        }
        let account = choice.account.as_deref();
        let fits = |id: &str| id == "main" || (id.len() <= 24 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
        if account.is_some_and(|account| !fits(account)) {
            return Err(st().teams.errors.account.to_owned());
        }
        let (own_model, own_effort, own_account) = match member {
            Some(member) if !is_lead => (&mut member.model, &mut member.effort, &mut member.account),
            _ => (&mut lead.model, &mut lead.effort, &mut lead.account),
        };
        if let Some(model) = model {
            model.clone_into(own_model);
        }
        if effort.is_some() {
            *own_effort = OrEmpty(effort);
        }
        if let Some(account) = account.filter(|account| !account.is_empty()) {
            *own_account = Some(account.to_owned());
        }
    }
    Ok((lead, members))
}

fn pull_request_met(link: &PullRequestLink, event: &PullRequestEvent) -> bool {
    match event {
        PullRequestEvent::Opened => true,
        _ if link.state == PullRequestState::Merged => true,
        PullRequestEvent::ChecksPassed => link.checks == ChecksState::Success,
        PullRequestEvent::Approved => link.review == ReviewState::Approved,
        _ => false,
    }
}

impl Teams {
    /// Why a launch's choices do not fit this pipeline, None when they do: checked before anything starts.
    pub fn check_choices(&self, team_id: &str, choices: &[LaunchChoice]) -> Option<String> {
        match self.get(team_id) {
            Some(team) => with_choices(&team, choices).err(),
            None => Some(st().teams.unknown.to_owned()),
        }
    }

    /// Launches a pipeline on a task; `choices`: this run's own model, effort and account for some of them; `auto`: an
    /// automaton launches it, so it closes by itself once done. When its lead has to wait for a place among the live
    /// sessions, it gives the run back at once and the lead starts later, unless `on_wait` is given: then it is told and
    /// the launch waits for the lead.
    pub async fn launch(self: &Rc<Self>, team_id: &str, task: &str, account: Option<&str>, choices: &[LaunchChoice], auto: bool, on_wait: Option<OnWait>) -> Result<Run, String> {
        let run = self.new_run(team_id, task, account, choices, auto)?;
        self.open_run(&run, on_wait).await;
        Ok(run)
    }

    pub async fn launch_from(self: &Rc<Self>, automaton_run: Option<String>, team_id: &str, task: &str, account: Option<&str>, choices: &[LaunchChoice]) -> Result<Run, String> {
        let run = self.new_run(team_id, task, account, choices, true)?;
        if let Some(automaton_run) = automaton_run {
            self.launched_in.borrow_mut().insert(run.borrow().id.clone(), automaton_run);
        }
        self.open_run(&run, None).await;
        Ok(run)
    }

    pub fn automaton_run_of(&self, run_id: &str) -> Option<String> {
        self.launched_in.borrow().get(run_id).cloned()
    }

    pub fn leave_automaton_run(&self, run_id: &str) {
        self.launched_in.borrow_mut().remove(run_id);
    }

    fn new_run(&self, team_id: &str, task: &str, account: Option<&str>, choices: &[LaunchChoice], auto: bool) -> Result<Run, String> {
        let team = self.get(team_id).ok_or_else(|| st().teams.unknown.to_owned())?;
        let members = &team.input.members;
        let together = agents_of(members).filter(|member| starts_at_launch(member, members)).count() + 1;
        if let Some(capacity) = self.host.capacity().filter(|capacity| together > *capacity) {
            return Err((st().teams.too_big)(together as f64, capacity as f64));
        }
        let (lead, chosen) = with_choices(&team, choices)?;
        let crew = TeamRunCrew {
            cwd: team.input.cwd.clone(),
            permission_mode: team.input.permission_mode.clone(),
            language: current_language(),
            lead,
            members: chosen,
            agents: self.resolve_agents(members).into_iter().collect(),
        };
        let account = account.or(team.input.account.as_deref()).filter(|account| !account.is_empty());
        let task = text::trim(task).to_owned();
        let run = Rc::new(RefCell::new(TeamRun {
            id: new_id(),
            team_id: team.id.clone(),
            team_name: team.input.name.clone(),
            lead_name: Some(team.input.lead.name.clone()),
            at: Num(self.host.now() as f64),
            task: task.clone(),
            crew: Some(crew),
            auto: auto.then_some(true),
            account: account.map(|account| if account == "main" { String::new() } else { account.to_owned() }),
            spawned: team.input.spawned.clone(),
            members: members.iter().map(waiting).collect(),
            lead_session_id: None,
            error: None,
            ended: None,
            reopened: None,
            halted: None,
            cut: None,
            feed: None,
            reply_due: None,
            spoke: None,
            updated: None,
            asked_by: None,
            chatter: None,
            tags: None,
            manual: None,
        }));
        self.runs.borrow_mut().insert(0, run.clone());
        if !task.is_empty() {
            self.post(&run, TeamPost { text: Some(task), ..note(PostKind::User) });
        }
        Ok(run)
    }

    async fn open_run(self: &Rc<Self>, run: &Run, on_wait: Option<OnWait>) {
        // it was just made with its own copy
        if let Some(plan) = self.plan_of(run) {
            let (teams, started) = (self.clone(), run.clone());
            self.until_waiting(run, LEAD, on_wait, |on_wait| teams.start_lead(plan, started, on_wait)).await;
        }
    }

    async fn start_lead(self: Rc<Self>, plan: TeamPlan, run: Run, on_wait: OnWait) {
        let lead = &plan.crew.lead;
        let asked = StartAsked {
            run: run.borrow().clone(),
            member: LEAD.to_owned(),
            name: lead.name.clone(),
            model: lead.model.clone(),
            effort: lead.effort.0.clone(),
            prompt: self.lead_prompt(&plan, &run),
            attached: None,
            cwd: plan.crew.cwd.clone(),
            account: lead.account.clone().filter(|account| !account.is_empty()),
            agent: None,
            copy: None,
            role: None,
            allowed_tools: None,
            restrict: lead.restrict.clone(),
            permission_mode: None,
            fast_mode: false,
            ultracode: false,
            provider: lead.provider.clone(),
            team: plan.clone(),
        };
        match self.host.start(asked, on_wait).await {
            Ok(session_id) => {
                run.borrow_mut().lead_session_id = Some(session_id.clone());
                if self.drop_session(&run, &session_id) {
                    return;
                }
                // what the user wrote while it waited for a place
                let waiting: Vec<(String, Option<Attached>)> = (posts_to(&run.borrow().feed, LEAD).filter(|post| post.kind == PostKind::User))
                    .map(|post| (post.text.clone().unwrap_or_default(), self.attached_to([post])))
                    .collect();
                for (words, attached) in waiting {
                    self.deliver(&run, LEAD, &words, true, attached);
                }
                if run.borrow().halted == Some(true) {
                    self.cut_later(&run, LEAD, &session_id);
                    self.store();
                    return;
                }
                self.advance(run).await;
            }
            Err(error) => {
                {
                    let mut held = run.borrow_mut();
                    held.error = Some(js::head(&error, 300));
                    held.ended = Some(true);
                }
                self.host.log(&format!("team {}", plan.name), Some(&error));
                self.store();
            }
        }
    }

    /// A session that started once its run was stopped: its turn is cut, to go on with the run.
    fn cut_later(&self, run: &Run, who: &str, session_id: &str) {
        {
            let mut held = run.borrow_mut();
            let cut = held.cut.get_or_insert_default();
            if !cut.iter().any(|each| each == who) {
                cut.push(who.to_owned());
            }
        }
        self.host.interrupt(session_id);
    }

    /// Runs the start of `who` (LEAD or a member id) and waits for it, or only until its session waits for a place among
    /// the live ones, said in the room: the rest goes on by itself, so that a launch or the next agents are not held for
    /// hours. With `told`, it is told of the wait and the whole start is waited for.
    async fn until_waiting<Start: Future<Output = ()> + 'static>(self: &Rc<Self>, run: &Run, who: &str, told: Option<OnWait>, start: impl FnOnce(OnWait) -> Start) {
        let (wake, woken) = oneshot::channel::<()>();
        let wake = Cell::new(Some(wake));
        let (teams, seat_run, who) = (self.clone(), run.clone(), who.to_owned());
        let on_wait: OnWait = Rc::new(move |places| {
            teams.post(&seat_run, TeamPost { from: Some(who.clone()), text: Some(places.to_string()), ..note(PostKind::Seat) });
            teams.store();
            match &told {
                Some(told) => told(places),
                None => {
                    if let Some(wake) = wake.take() {
                        let _ = wake.send(());
                    }
                }
            }
        });
        let started = whole(start(on_wait));
        tokio::select! {
            biased;
            () = started => {}
            Ok(()) = woken => {}
        }
    }

    pub(crate) fn resolve_agents(&self, members: &[TeamMember]) -> HashMap<String, TeamRunAgent> {
        let ids = members.iter().flat_map(|member| [member.agent.as_ref(), member.recruit.as_ref().and_then(|recruit| recruit.agent.as_ref())]).flatten();
        ids.filter_map(|id| Some((id.clone(), self.host.agent(id)?))).collect()
    }

    /// Starts what can start now, says who waits, and saves. It goes on to its end even if the caller no longer waits.
    pub(crate) fn advance(self: &Rc<Self>, run: Run) -> LocalBoxFuture<'static, ()> {
        let teams = self.clone();
        whole(async move { teams.advance_now(run).await })
    }

    async fn advance_now(self: Rc<Self>, run: Run) {
        let held = |run: &Run| run.borrow().ended == Some(true) || run.borrow().halted == Some(true);
        let Some(plan) = self.plan_of(&run).filter(|_| !held(&run)) else {
            self.store();
            return;
        };
        self.take_back(&plan, &run).await;
        let next = next_steps(&plan.crew.members, &run.borrow().members);
        for id in &next.unready {
            if let Some(member) = member_mut(&mut run.borrow_mut(), id) {
                member.step = MemberStep::Waiting;
            }
        }
        for id in &next.ready {
            self.make_ready(&plan, &run, id);
        }
        if self.meet_waits(&plan, &run) {
            self.advance(run).await;
            return;
        }
        let unlocked: Vec<String> = (next.start.iter())
            .filter(|id| {
                let after = plan.crew.members.iter().any(|own| own.id == **id && !own.after.is_empty());
                let approved = run.borrow().members.iter().any(|member| member.member_id == **id && member.approved == Some(true));
                after && !approved
            })
            .cloned()
            .collect();
        if !unlocked.is_empty() {
            self.post(&run, TeamPost { members: Some(unlocked), ..note(PostKind::Unlock) });
        }
        for id in &next.start {
            let due = run.borrow().members.iter().any(|member| member.member_id == *id && matches!(member.step, MemberStep::Waiting | MemberStep::Ready));
            // stopped while the one before was starting: those left start once the run goes on
            if due && run.borrow().halted != Some(true) {
                self.start_member(&plan, &run, id).await;
            }
        }
        self.store();
    }

    /// A member whose turn has come but waits for something: the user's go, the lead, a delay or a pull request.
    fn make_ready(self: &Rc<Self>, plan: &TeamPlan, run: &Run, id: &str) {
        let now = self.host.now() as f64;
        if let Some(member) = member_mut(&mut run.borrow_mut(), id) {
            (member.step, member.ready_at) = (MemberStep::Ready, Some(Num(now)));
        }
        let own = plan.crew.members.iter().find(|each| each.id == id);
        let name = self.name_of(plan, id);
        let words = self.words(run);
        let wait = own.and_then(|own| own.wait.as_ref());
        let text = wait.filter(|wait| !matches!(wait, TeamWait::You { .. })).map(|wait| self.wait_text(plan, wait, words));
        self.post(run, TeamPost { members: Some(vec![id.to_owned()]), text: text.clone(), ..note(PostKind::Waits) });
        match (wait, text) {
            (None | Some(TeamWait::You { .. }), _) => {
                // the lead may start an agent on the user's word, never a script
                let told = match wait.filter(|_| own.is_some_and(|own| own.script.is_some())) {
                    Some(wait) => (words.waits_for)(&name, &self.wait_text(plan, wait, words)),
                    None => (words.waits_for_user)(&name, &self.host.user()),
                };
                self.tell_lead(run, &told, false);
                let last = (run.borrow().feed.iter().flatten())
                    .rfind(|post| post.kind == PostKind::Say && post.from.as_deref().is_some_and(|from| from != LEAD) && post.text.is_some())
                    .and_then(|post| Some((self.name_of(plan, post.from.as_deref()?), post.text.clone()?)));
                let snapshot = run.borrow().clone();
                self.host.on_ready(&snapshot, id, &name, last);
            }
            (Some(wait), text) => {
                self.tell_lead(run, &(words.waits_for)(&name, &text.unwrap_or_default()), matches!(wait, TeamWait::Lead { .. }));
                if let TeamWait::PullRequest { .. } = wait {
                    self.watch_for(run, wait);
                }
            }
        }
    }

    /// Starts a member; one that had to wait for a place started after its caller went on, so its start is saved here.
    pub(crate) async fn start_member(self: &Rc<Self>, plan: &TeamPlan, run: &Run, id: &str) {
        let (teams, plan, started, member) = (self.clone(), plan.clone(), run.clone(), id.to_owned());
        self.until_waiting(run, id, None, move |on_wait| async move {
            let waited = Rc::new(Cell::new(false));
            let seen = waited.clone();
            let told: OnWait = Rc::new(move |places| {
                seen.set(true);
                on_wait(places);
            });
            teams.launch_member(&plan, &started, &member, told).await;
            if waited.get() {
                teams.store();
            }
        })
        .await;
    }

    async fn launch_member(self: &Rc<Self>, plan: &TeamPlan, run: &Run, id: &str, on_wait: OnWait) {
        let key = run_key(&run.borrow().id, id);
        let Some(own) = plan.crew.members.iter().find(|each| each.id == id) else { return };
        if self.starting.borrow().contains(&key) {
            return;
        }
        let now = self.host.now() as f64;
        {
            let mut held = run.borrow_mut();
            let Some(member) = member_mut(&mut held, id) else { return };
            (member.step, member.started_at) = (MemberStep::Started, Some(Num(now)));
            (member.late, member.nudged, member.ready_at, member.takes_back) = (None, None, None, None);
            (member.verdict, member.reason, member.redo, member.skipped) = (None, None, None, None);
        }
        if own.script.is_some() {
            self.start_script(plan, run, id, own);
            return;
        }
        self.starting.borrow_mut().insert(key.clone());
        let agent = own.agent.as_ref().and_then(|agent| plan.crew.agents.get(agent));
        let asked = StartAsked {
            run: run.borrow().clone(),
            member: own.id.clone(),
            name: own.name.clone(),
            model: Some(&own.model)
                .filter(|model| !model.is_empty())
                .or(agent.filter(|_| own.provider.as_deref().is_none_or(|provider| provider == "claude")).map(|agent| &agent.model))
                .cloned()
                .unwrap_or_default(),
            effort: own.effort.0.clone().or_else(|| agent.and_then(|agent| agent.effort.0.clone())),
            prompt: self.member_prompt(plan, run, own),
            attached: self.attached_to(posts_to(&run.borrow().feed, &own.id)),
            agent: agent.and(own.agent.clone()),
            copy: Some(agent_copy(&plan.crew.members, &own.name)).filter(|copy| *copy > 0),
            cwd: own.cwd.clone().filter(|cwd| !cwd.is_empty()).unwrap_or_else(|| plan.crew.cwd.clone()),
            role: own.role.clone().filter(|role| !role.is_empty()),
            allowed_tools: own.allowed_tools.clone().filter(|tools| !tools.is_empty()),
            restrict: own.restrict.clone(),
            account: own.account.clone().filter(|account| !account.is_empty()),
            permission_mode: own.permission_mode.clone(),
            fast_mode: own.fast_mode == Some(true),
            ultracode: own.ultracode == Some(true),
            provider: own.provider.clone(),
            team: plan.clone(),
        };
        match self.host.start(asked, on_wait).await {
            Ok(session_id) => {
                if let Some(member) = member_mut(&mut run.borrow_mut(), id) {
                    member.session_id = Some(session_id.clone());
                }
                let halted = run.borrow().halted == Some(true);
                if !self.drop_session(run, &session_id) && halted {
                    self.cut_later(run, id, &session_id);
                }
            }
            // stopped before it had a place: it starts once the run goes on
            Err(_) if run.borrow().halted == Some(true) => {
                if let Some(member) = member_mut(&mut run.borrow_mut(), id) {
                    (member.step, member.started_at) = (MemberStep::Waiting, None);
                }
            }
            Err(error) => self.step_failed(run, id, &own.name, &error, &error),
        }
        self.starting.borrow_mut().remove(&key);
    }

    /// Whether the run was closed while this session started: it is then put away.
    fn drop_session(&self, run: &Run, session_id: &str) -> bool {
        if run.borrow().ended != Some(true) {
            return false;
        }
        let forgotten = !self.runs.borrow().iter().any(|each| Rc::ptr_eq(each, run));
        self.host.dropped(session_id, forgotten);
        true
    }

    fn pull_requests_for(&self, run: &Run, wait: &TeamWait) -> Vec<PullRequestLink> {
        let TeamWait::PullRequest { from, repo, .. } = wait else { return Vec::new() };
        let wanted = repo.as_deref().unwrap_or_default();
        let links = sessions_from(run, from).into_iter().flat_map(|session| self.host.pull_requests(&session));
        links.filter(|link| link.state != PullRequestState::Closed && repo_matches(&link.repo, wanted)).collect()
    }

    pub(crate) fn watch_for(&self, run: &Run, wait: &TeamWait) {
        let TeamWait::PullRequest { from, repo, event, .. } = wait else { return };
        if *event == PullRequestEvent::Opened {
            return;
        }
        for session in sessions_from(run, from) {
            self.host.watch_pull_requests(&session, repo.as_deref());
        }
    }

    /// Gives their go to those whose delay is over or whose pull requests are there, and says it; whether any was.
    pub(crate) fn meet_waits(&self, plan: &TeamPlan, run: &Run) -> bool {
        let wait_of = |id: &str| plan.crew.members.iter().find(|each| each.id == id).and_then(|each| each.wait.clone());
        let ready: Vec<(String, Option<Num>)> = (run.borrow().members.iter())
            .filter(|member| member.step == MemberStep::Ready && member.approved != Some(true))
            .map(|member| (member.member_id.clone(), member.ready_at))
            .collect();
        let mut met = false;
        for (id, ready_at) in ready {
            let Some(wait) = wait_of(&id) else { continue };
            let mut links = Vec::new();
            let over = match &wait {
                TeamWait::Delay { minutes, .. } => {
                    let now = self.host.now() as f64;
                    now - ready_at.map_or(now, |at| at.0) >= minutes.0 * 60_000.0
                }
                TeamWait::PullRequest { event, all, .. } => {
                    links = self.pull_requests_for(run, &wait);
                    let all = *all == Some(true);
                    let over =
                        !links.is_empty() && if all { links.iter().all(|link| pull_request_met(link, event)) } else { links.iter().any(|link| pull_request_met(link, event)) };
                    links.retain(|link| pull_request_met(link, event));
                    over
                }
                _ => false,
            };
            if !over {
                continue;
            }
            met = true;
            if let Some(member) = member_mut(&mut run.borrow_mut(), &id) {
                member.approved = Some(true);
            }
            let waited = self.wait_text(plan, &wait, self.words(run));
            let lines: Vec<String> =
                std::iter::once(waited).chain(links.iter().map(|link| format!("{}#{} {} {}", link.repo, text::number(link.number.0), link.title, link.url))).collect();
            self.post(run, TeamPost { members: Some(vec![id]), text: Some(lines.join("\n")), ..note(PostKind::Event) });
        }
        met
    }
}

/// The session of a member and those of its recruits, whose pull requests stand for its own.
fn sessions_from(run: &Run, id: &str) -> Vec<String> {
    let run = run.borrow();
    let recruited = |other: &str| run.crew.as_ref().is_some_and(|crew| is_recruit_of(&crew.members, other, id));
    run.members.iter().filter(|each| each.member_id == id || recruited(&each.member_id)).filter_map(|each| each.session_id.clone()).collect()
}

pub(crate) fn waiting(member: &TeamMember) -> TeamRunMember {
    TeamRunMember {
        member_id: member.id.clone(),
        name: Some(member.name.clone()),
        step: MemberStep::Waiting,
        session_id: None,
        approved: None,
        error: None,
        sent_back: None,
        return_to: None,
        takes_back: None,
        blocked: None,
        verdict: None,
        reason: None,
        ready_at: None,
        started_at: None,
        late: None,
        nudged: None,
        script: None,
        blocked_again: None,
        skipped: None,
        redo: None,
        kos: None,
    }
}
