//! The tag rules at work, on each session and each pipeline run as what they read changes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use ring::rand::{SecureRandom, SystemRandom};
use shared::lists::list_sections::{add_section, place_run, place_session, run_key};
use shared::lists::tag_rules::{rule_outcome, run_state_of};
use shared::lists::tags::fold_tag;
use shared::types::{BranchName, ListSections, RuleCondition, RulePrState, RulePullRequest, RuleSubject, SessionInfo, SessionState, TagRule, TagRules, TeamRun};
use tokio::task::spawn_local;

pub trait TagRuleDeps {
    fn rules(&self) -> Option<TagRules>;
    fn sessions(&self) -> Vec<SessionInfo>;
    fn set_tags(&self, session_id: &str, tags: Vec<String>);
    fn runs(&self) -> Vec<TeamRun> {
        Vec::new()
    }
    fn set_run_tags(&self, _run_id: &str, _tags: Vec<String>) {}
    /// One run, without copying the others.
    fn run(&self, run_id: &str) -> Option<TeamRun>;
    /// The sessions of one run, without copying the others.
    fn members(&self, run_id: &str) -> Vec<SessionInfo>;
    fn sections(&self) -> Option<ListSections>;
    fn save_sections(&self, sections: ListSections) -> LocalBoxFuture<'_, Result<(), String>>;
    fn relative(&self, folder: &str) -> String;
    fn log(&self, message: &str, error: &str);
}

fn subject_of(info: &SessionInfo) -> RuleSubject {
    let requests = info.pull_requests.as_ref().map(|links| {
        links.iter().map(|link| RulePullRequest { state: link.state.clone(), review: link.review.clone(), base: link.base.clone(), head: link.head.clone(), shipped: link.shipped })
    });
    RuleSubject {
        name: info.name.clone(),
        title: info.title.clone(),
        first_message: info.first_message.clone(),
        repo: info.repo.clone(),
        worktree: info.worktree.as_ref().map(|worktree| BranchName { branch: worktree.branch.clone() }),
        pull_requests: requests.map(Iterator::collect),
        state: info.state.clone(),
        resting: info.resting,
        manual: info.manual.clone(),
    }
}

/// A pipeline as the rules see it: one session of its own, made of its members.
fn run_subject(run: &TeamRun, sessions: &[SessionInfo]) -> RuleSubject {
    let members: Vec<RuleSubject> =
        sessions.iter().filter(|each| each.team.as_ref().is_some_and(|team| team.run_id == run.id) && each.state != SessionState::Closed).map(subject_of).collect();
    let coded = members.iter().find(|each| each.repo.is_some()).or_else(|| members.iter().find(|each| each.worktree.is_some()));
    let state = [SessionState::Work, SessionState::Starting, SessionState::Perm, SessionState::Wait]
        .into_iter()
        .find(|wanted| members.iter().any(|each| each.state == *wanted && each.resting != Some(true)))
        .unwrap_or(SessionState::Done);
    RuleSubject {
        name: run.team_name.clone(),
        title: Some(run.team_name.clone()),
        first_message: Some(run.task.clone()),
        resting: Some(run.ended == Some(true) || state == SessionState::Done),
        state,
        repo: coded.and_then(|coded| coded.repo.clone()),
        worktree: coded.and_then(|coded| coded.worktree.clone()),
        pull_requests: Some(members.iter().filter_map(|each| each.pull_requests.clone()).flatten().collect()),
        manual: run.manual.clone(),
    }
}

/// What the rules read of a subject: while it says the same, they need no second look.
fn facts_of(subject: &RuleSubject) -> String {
    let read = (
        &subject.repo,
        &subject.title,
        &subject.name,
        &subject.first_message,
        subject.worktree.as_ref().map(|worktree| &worktree.branch),
        run_state_of(subject),
        &subject.manual,
        &subject.pull_requests,
    );
    serde_json::to_string(&read).expect("JSON")
}

pub fn uses_pull_requests(rules: Option<&TagRules>) -> bool {
    rules.is_some_and(|rules| {
        rules.status.as_ref().is_some_and(|status| status.on)
            || rules.rules.iter().any(|rule| rule.on && rule.when.iter().any(|condition| matches!(condition, RuleCondition::Pr { .. })))
    })
}

/// Whether a rule waits for the merged pull requests to reach main or master.
pub fn uses_shipped(rules: Option<&TagRules>) -> bool {
    let waits = |rule: &TagRule| rule.on && rule.when.iter().any(|condition| matches!(condition, RuleCondition::Pr { state: RulePrState::Shipped, .. }));
    rules.is_some_and(|rules| rules.status.as_ref().is_some_and(|status| status.on && status.rows.iter().any(waits)) || rules.rules.iter().any(waits))
}

/// The rules, when there is one to apply.
fn some_rules(rules: Option<TagRules>) -> Option<TagRules> {
    rules.filter(|rules| !rules.rules.is_empty() || rules.status.is_some())
}

struct Inner {
    deps: Rc<dyn TagRuleDeps>,
    /// the facts of each session (by id) and run (by its list key) when it was last looked at
    seen: RefCell<HashMap<String, String>>,
    /// one filing at a time, in the order asked: each reads what the one before saved
    filing: tokio::sync::Mutex<()>,
    random: SystemRandom,
}

#[derive(Clone)]
pub struct TagRuleRunner(Rc<Inner>);

impl TagRuleRunner {
    pub fn new(deps: Rc<dyn TagRuleDeps>) -> Self {
        Self(Rc::new(Inner { deps, seen: RefCell::default(), filing: tokio::sync::Mutex::new(()), random: SystemRandom::new() }))
    }

    /// Whether what is known under `key` changed since the last call.
    fn changed(&self, key: String, facts: String) -> bool {
        let mut seen = self.0.seen.borrow_mut();
        if seen.get(&key) == Some(&facts) {
            return false;
        }
        seen.insert(key, facts);
        true
    }

    /// Looks at a session, once the one asking is done with it (within a LocalSet, as `consider_run` and `all`).
    pub fn consider(&self, info: &SessionInfo) {
        if let Some(team) = &info.team {
            self.consider_run(&team.run_id);
            return;
        }
        if self.changed(info.id.clone(), facts_of(&subject_of(info))) {
            let (runner, id) = (self.clone(), info.id.clone());
            spawn_local(async move { runner.apply(&id) });
        }
    }

    pub fn consider_run(&self, run_id: &str) {
        // at every step of a member: this run and its sessions alone
        let Some(run) = self.0.deps.run(run_id) else { return };
        if self.changed(run_key(run_id), facts_of(&run_subject(&run, &self.0.deps.members(run_id)))) {
            let (runner, id) = (self.clone(), run_id.to_owned());
            spawn_local(async move { runner.apply_run(&id) });
        }
    }

    pub fn forget(&self, session_id: &str) {
        self.0.seen.borrow_mut().remove(session_id);
    }

    pub fn all(&self) {
        self.0.seen.borrow_mut().clear();
        for info in self.0.deps.sessions() {
            self.consider(&info);
        }
        for run in self.0.deps.runs() {
            self.consider_run(&run.id);
        }
    }

    fn apply_run(&self, run_id: &str) {
        let deps = &self.0.deps;
        let Some(rules) = some_rules(deps.rules()) else { return };
        let Some(run) = deps.run(run_id).filter(|run| run.ended != Some(true)) else { return };
        let sessions = deps.members(run_id);
        let tags = run.tags.clone().unwrap_or_default();
        let outcome = rule_outcome(&rules, &run_subject(&run, &sessions), &tags, &|folder| deps.relative(folder));
        if outcome.tags != tags {
            deps.set_run_tags(&run.id, outcome.tags);
        }
        let by_hand = run.manual.as_ref().is_some_and(|manual| manual.section);
        if let Some(section) = outcome.section.filter(|section| !section.is_empty() && !by_hand) {
            let members: Vec<String> = sessions.into_iter().filter(|each| each.team.as_ref().is_some_and(|team| team.run_id == run.id)).map(|each| each.id).collect();
            self.file(run_key(&run.id), section, move |current, target| place_run(current, &run.id, &members, Some(target)));
        }
    }

    fn apply(&self, session_id: &str) {
        let deps = &self.0.deps;
        let Some(rules) = some_rules(deps.rules()) else { return };
        let Some(info) = deps.sessions().into_iter().find(|each| each.id == session_id) else { return };
        let tags = info.tags.clone().unwrap_or_default();
        let outcome = rule_outcome(&rules, &subject_of(&info), &tags, &|folder| deps.relative(folder));
        if outcome.tags != tags {
            deps.set_tags(&info.id, outcome.tags);
        }
        let by_hand = info.manual.as_ref().is_some_and(|manual| manual.section);
        if let Some(section) = outcome.section.filter(|section| !section.is_empty() && !by_hand) {
            let id = info.id.clone();
            self.file(info.id, section, move |current, target| place_session(current, &id, Some(target)));
        }
    }

    /// Puts `key` in the section `name`, made when there is none of it.
    fn file(&self, key: String, name: String, place: impl FnOnce(&ListSections, &str) -> ListSections + 'static) {
        let runner = self.clone();
        spawn_local(async move {
            let _turn = runner.0.filing.lock().await;
            let deps = &runner.0.deps;
            let mut next = deps.sections().unwrap_or(ListSections { sections: Vec::new(), placed: Default::default(), pinned: None });
            let found = |sections: &ListSections| sections.sections.iter().find(|section| fold_tag(&section.name) == fold_tag(&name)).map(|section| section.id.clone());
            let target = match found(&next) {
                Some(target) if next.placed.get(&key) == Some(&target) => return,
                Some(target) => target,
                None => {
                    let mut bytes = [0; 4];
                    if runner.0.random.fill(&mut bytes).is_err() {
                        return deps.log("cannot file a session by its rules", "no random bytes");
                    }
                    next = add_section(&next, &format!("{:08x}", u32::from_be_bytes(bytes)), &name);
                    let Some(target) = found(&next) else { return };
                    target
                }
            };
            if let Err(error) = deps.save_sections(place(&next, &target)).await {
                deps.log("cannot file a session by its rules", &error);
            }
        });
    }
}
