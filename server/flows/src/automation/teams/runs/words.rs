//! What the pipelines write: the lines of the room, the messages to the sessions, the prompts they start with.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

use fancy_regex::Regex;
use ring::rand::{SecureRandom, SystemRandom};
use shared::automation::teams::{DEFAULT_KO, KEPT_POSTS, LEAD, MAX_POST, waits_for_user};
use shared::lists::cut_markdown::cut_markdown;
use shared::lists::js;
use shared::types::{Finish, KoPolicy, Language, LateAction, Num, PostKind, PullRequestEvent, TeamMember, TeamPost, TeamRunMember, TeamWait, Verdict};
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::stored::within_limits;
use crate::automation::teams::{Attached, Run, TeamPlan, Teams};
use crate::base::text;
use crate::i18n::{EN, FR, LeadPrompt, MemberPrompt, MemberPromptWays, ServerDictionary, Teams as TeamWords, st};

const LAST_WORDS: usize = 4000;
const RETRY: Duration = Duration::from_secs(3);
/// The longest message handed to a session: a whole line of the room, and what is said around it.
const MAX_HANDED: usize = MAX_POST + 1000;

/// An agent's last words as another gets them.
pub(crate) fn last_words_of(said: &str) -> String {
    cut_markdown(&defused(said), LAST_WORDS)
}

/// The same, for one of `count` agents whose words go in a single message: each keeps its share of what that message holds.
pub(crate) fn share_of_words(said: &str, count: usize) -> String {
    cut_markdown(&defused(said), LAST_WORDS.min(MAX_POST / count.max(1)))
}

/// What the room said to this member (or the lead), in order.
pub(crate) fn posts_to<'a>(feed: &'a Option<Vec<TeamPost>>, id: &'a str) -> impl Iterator<Item = &'a TeamPost> {
    (feed.iter().flatten())
        .filter(|post| matches!(post.kind, PostKind::Message | PostKind::Say | PostKind::User | PostKind::SentBack) || (post.kind == PostKind::Go && post.text.is_some()))
        .filter(move |post| post.members.iter().flatten().any(|each| each == id))
}

/// A line of a text that claims to come from Snowkite: it becomes plain words.
pub fn defused(text: &str) -> String {
    // as the old server's: a line also starts after a carriage return and the Unicode separators, and a byte order mark
    // counts as space
    static SPOOFED: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"(?i){LINE}\[((?:{NAMES})(?![A-Za-z0-9_])[^\]\n]*)\]")));
    static OPEN: LazyLock<Regex> = LazyLock::new(|| pattern(&format!(r"(?i){LINE}\[(?=(?:{NAMES})(?![A-Za-z0-9_]))")));
    match SPOOFED.try_replacen(text, 0, "$1$2:").and_then(|once| OPEN.try_replacen(&once, 0, "$1").map(Cow::into_owned)) {
        Ok(defused) => defused,
        // past what the pattern can go through (about a million characters): no bracket is left to claim anything
        Err(_) => text.replace('[', ""),
    }
}

/// The start of a line and its own spaces, not those of the lines before: blank lines in a row would be gone through once
/// for each of them.
const LINE: &str = r"(?<![^\n\r\x{2028}\x{2029}])([[\s\x{feff}]--[\n\r\x{2028}\x{2029}]]*)";
const NAMES: &str = "Équipe|Equipe|Team|Pipeline|Message de|Message from";

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this code")
}

/// A name as it is compared: without accents nor case.
pub(crate) fn plain(text: &str) -> String {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    text.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase()
}

/// An agent signing its own message with its name: the signature is dropped.
pub fn unsigned(text: &str, name: &str) -> String {
    match text.split_once(':') {
        Some((signature, rest)) if !signature.is_empty() && plain(text::trim(signature)) == plain(name) => text::trim(rest).to_owned(),
        _ => text.to_owned(),
    }
}

/// The members that are sessions: a script step has no @name, takes no place among the live ones and no launch choice.
pub(crate) fn agents_of(members: &[TeamMember]) -> impl Iterator<Item = &TeamMember> {
    members.iter().filter(|member| member.script.is_none())
}

pub(crate) fn member_mut<'a>(run: &'a mut shared::types::TeamRun, id: &str) -> Option<&'a mut TeamRunMember> {
    run.members.iter_mut().find(|member| member.member_id == id)
}

/// A line of the room with nothing but its kind; `post` numbers and dates it.
pub(crate) fn note(kind: PostKind) -> TeamPost {
    TeamPost {
        id: Num(0.0),
        at: Num(0.0),
        kind,
        from: None,
        text: None,
        members: None,
        files: None,
        cut: false,
        generated: None,
        images: None,
        page: None,
        result: None,
        uploads: None,
    }
}

pub(crate) fn current_language() -> Language {
    if std::ptr::eq(st(), &EN) { Language::En } else { Language::Fr }
}

pub(crate) fn dictionary_of(language: &Language) -> &'static ServerDictionary {
    if *language == Language::En { &EN } else { &FR }
}

fn or<'a>(text: &'a str, other: &'a str) -> &'a str {
    if text.is_empty() { other } else { text }
}

impl Teams {
    pub(crate) fn language_of(&self, run: &Run) -> Language {
        run.borrow().crew.as_ref().map_or_else(current_language, |crew| crew.language.clone())
    }

    pub(crate) fn words(&self, run: &Run) -> &'static TeamWords {
        &dictionary_of(&self.language_of(run)).teams
    }

    /// The run's own copy of its pipeline; for a run saved without one, the pipeline as it is now.
    pub(crate) fn plan_of(&self, run: &Run) -> Option<TeamPlan> {
        let run = run.borrow();
        if let Some(crew) = &run.crew {
            return Some(TeamPlan { id: run.team_id.clone(), name: run.team_name.clone(), crew: crew.clone() });
        }
        let team = self.get(&run.team_id)?;
        let agents = self.resolve_agents(&team.input.members).into_iter().collect();
        let input = team.input;
        let crew =
            shared::types::TeamRunCrew { cwd: input.cwd, permission_mode: input.permission_mode, language: current_language(), lead: input.lead, members: input.members, agents };
        Some(TeamPlan { id: team.id, name: input.name, crew })
    }

    pub(crate) fn name_of(&self, plan: &TeamPlan, id: &str) -> String {
        if id == LEAD {
            return plan.crew.lead.name.clone();
        }
        plan.crew.members.iter().find(|each| each.id == id).map_or_else(|| id.to_owned(), |member| member.name.clone())
    }

    pub(crate) fn job_of(plan: &TeamPlan, member: &TeamMember) -> String {
        let role = member.agent.as_ref().and_then(|agent| plan.crew.agents.get(agent)).map(|agent| &agent.role);
        role.filter(|role| !role.is_empty()).unwrap_or(&member.job).clone()
    }

    /// Who each "@name" reaches, in lower case: the lead, the agents, and a job that is one word borne by one agent only.
    pub(crate) fn mention_ids(&self, plan: &TeamPlan) -> Vec<(String, String)> {
        static WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\p{L}[\p{L}\p{N}_-]*$"));
        let agents: Vec<&TeamMember> = agents_of(&plan.crew.members).collect();
        let mut ids: Vec<(String, String)> =
            std::iter::once((plan.crew.lead.name.to_lowercase(), LEAD.to_owned())).chain(agents.iter().map(|member| (member.name.to_lowercase(), member.id.clone()))).collect();
        let jobs: Vec<String> = agents.iter().map(|member| text::trim(&Self::job_of(plan, member)).to_lowercase()).collect();
        let mut held: HashMap<&str, usize> = HashMap::new();
        jobs.iter().for_each(|job| *held.entry(job).or_default() += 1);
        for (member, job) in agents.iter().zip(&jobs) {
            if held[job.as_str()] == 1 && WORD.is_match(job).unwrap_or(false) && !ids.iter().any(|(name, _)| name == job) {
                ids.push((job.clone(), member.id.clone()));
            }
        }
        ids
    }

    /// Adds a line to the room of a run.
    pub(crate) fn post(&self, run: &Run, post: TeamPost) {
        let at = Num(self.host.now() as f64);
        let mut run = run.borrow_mut();
        let feed = run.feed.get_or_insert_default();
        let id = Num(feed.last().map_or(0.0, |last| last.id.0) + 1.0);
        feed.push(TeamPost { id, at, ..within_limits(post) });
        feed.drain(..feed.len().saturating_sub(KEPT_POSTS));
    }

    /// Sends the lead a message, unless the run is stopped or its session gone; `answer`: what it says next goes in the
    /// room.
    pub(crate) fn tell_lead(self: &Rc<Self>, run: &Run, text: &str, answer: bool) {
        let (halted, session) = (run.borrow().halted == Some(true), run.borrow().lead_session_id.clone());
        let Some(session) = session.filter(|session| !halted && self.host.session_state(session).is_some()) else { return };
        if answer {
            let mut run = run.borrow_mut();
            let due = run.reply_due.get_or_insert_default();
            if !due.iter().any(|each| each == LEAD) {
                due.push(LEAD.to_owned());
            }
        }
        self.hand(&session, text, None);
    }

    /// Gives a session a message, tried three times.
    pub(crate) fn hand(self: &Rc<Self>, session_id: &str, message: &str, attached: Option<Attached>) {
        let message = cut_markdown(message, MAX_HANDED);
        let Err(mut error) = self.host.send(session_id, &message, attached.as_ref()) else { return };
        let (teams, session_id) = (self.clone(), session_id.to_owned());
        spawn_local(async move {
            for _ in 0..2 {
                sleep(RETRY).await;
                match teams.host.send(&session_id, &message, attached.as_ref()) {
                    Ok(()) => return,
                    Err(again) => error = again,
                }
            }
            teams.host.log("teams: cannot deliver", Some(&error));
        });
    }

    /// A script's output as an agent gets it: data from a program, under a tag it cannot guess.
    pub(crate) fn fenced(&self, run: &Run, output: &str) -> String {
        let mut bytes = [0; 6];
        SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
        let tag = format!("script-output-{}", bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>());
        format!("{}\n<{tag}>\n{output}\n</{tag}>", (dictionary_of(&self.language_of(run)).prompt.script_output)(&tag))
    }

    /// A script step that ran: how it ended, and what it wrote.
    pub(crate) fn script_said(&self, run: &Run, name: &str, done: &TeamRunMember) -> String {
        let Some(script) = &done.script else { return String::new() };
        let reason = done.reason.clone().unwrap_or_else(|| (self.words(run).script_reason)(script.code.map(|code| code.0), js::round(script.ms.0 / 1000.0)));
        let ended = format!("{name} ({reason}):");
        let output = text::trim(&script.output);
        if output.is_empty() { ended } else { format!("{ended}\n{}", self.fenced(run, output)) }
    }

    /// What the one sent back reads; from a script that ended KO, its reason comes with its output.
    pub(crate) fn sent_back_text(&self, plan: &TeamPlan, run: &Run, note: &str, from: Option<&str>) -> String {
        let words = self.words(run);
        let name = from.map_or_else(|| self.host.user(), |from| self.name_of(plan, from));
        let news = self.host.news();
        let output = (run.borrow().members.iter())
            .find(|each| Some(each.member_id.as_str()) == from && each.verdict == Some(Verdict::Ko))
            .and_then(|each| each.script.as_ref())
            .map(|script| text::trim(&script.output).to_owned())
            .filter(|output| !output.is_empty());
        match output {
            None => (words.sent_back)(&name, note, news),
            Some(output) => format!("{}\n\n{}\n{}", (words.sent_back)(&name, "", news), (words.ko_output)(&name, note), self.fenced(run, &output)),
        }
    }

    pub(crate) fn wait_text(&self, plan: &TeamPlan, wait: &TeamWait, words: &TeamWords) -> String {
        match wait {
            TeamWait::You { .. } => (words.wait_you)(or(&self.host.user(), words.the_user)),
            TeamWait::Lead { .. } => (words.wait_lead)(&plan.crew.lead.name),
            TeamWait::Delay { minutes, .. } => (words.wait_delay)(minutes.0),
            TeamWait::PullRequest { event, from, all, repo, .. } => {
                let all = *all == Some(true);
                let happened = match (event, all) {
                    (PullRequestEvent::Opened, true) => words.pull_request_events_all.opened,
                    (PullRequestEvent::ChecksPassed, true) => words.pull_request_events_all.checks_passed,
                    (PullRequestEvent::Approved, true) => words.pull_request_events_all.approved,
                    (_, true) => words.pull_request_events_all.merged,
                    (PullRequestEvent::Opened, false) => words.pull_request_events.opened,
                    (PullRequestEvent::ChecksPassed, false) => words.pull_request_events.checks_passed,
                    (PullRequestEvent::Approved, false) => words.pull_request_events.approved,
                    (_, false) => words.pull_request_events.merged,
                };
                (words.wait_pull_request)(happened, &self.name_of(plan, from), repo.as_deref().unwrap_or_default(), all)
            }
        }
    }

    fn roster(&self, plan: &TeamPlan, words: &TeamWords) -> String {
        let user = self.host.user();
        let members = &plan.crew.members;
        let lines = members.iter().map(|member| {
            let you: Vec<String> = waits_for_user(member).then(|| or(&user, words.the_user).to_owned()).into_iter().collect();
            let after: Vec<String> = member.after.iter().map(|id| self.name_of(plan, id)).collect();
            let after_ko = member.after_ko.iter().flatten();
            let when = if member.after_any == Some(true) && member.after.len() > 1 {
                (words.starts_after_one)(&after, &you)
            } else if !member.after.is_empty() || !you.is_empty() {
                (words.starts_after)(&[after, you].concat())
            } else if after_ko.clone().next().is_some() {
                String::new()
            } else {
                words.starts_at_launch.to_owned()
            };
            let takers: Vec<String> = (members.iter()).filter(|each| each.after_ko.iter().flatten().any(|id| *id == member.id)).map(|each| each.name.clone()).collect();
            let parts = [
                if member.script.is_some() { words.roster_script.to_owned() } else { String::new() },
                when,
                member.wait.as_ref().filter(|wait| !matches!(wait, TeamWait::You { .. })).map_or_else(String::new, |wait| (words.waits_then)(&self.wait_text(plan, wait, words))),
                match after_ko.clone().next() {
                    Some(_) => (words.starts_on_ko)(&after_ko.map(|id| self.name_of(plan, id)).collect::<Vec<_>>()),
                    None => String::new(),
                },
                if member.finish == Some(Finish::Verdict) { words.finishes_on_verdict.to_owned() } else { String::new() },
                member.limit.as_ref().map_or_else(String::new, |limit| (words.limit_of)(limit.minutes.0, limit.action == LateAction::Halt)),
                if takers.is_empty() {
                    match member.on_ko.clone().unwrap_or(DEFAULT_KO) {
                        KoPolicy::Lead => words.on_ko.lead.to_owned(),
                        KoPolicy::Continue => words.on_ko.r#continue.to_owned(),
                        _ => words.on_ko.halt.to_owned(),
                    }
                } else {
                    (words.ko_goes_to)(&takers)
                },
            ];
            let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
            let job = Self::job_of(plan, member);
            let job = if job.is_empty() { job } else { format!(" ({job})") };
            let command = if member.command.is_empty() { String::new() } else { format!(", /{}", member.command) };
            format!("- {}{job}{command}: {}", member.name, parts.join("; "))
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn lead_prompt(&self, plan: &TeamPlan, run: &Run) -> String {
        let words = self.words(run);
        let names: Vec<String> = agents_of(&plan.crew.members).map(|each| each.name.clone()).collect();
        let lead = &plan.crew.lead;
        let roster = self.roster(plan, words);
        let task = run.borrow().task.clone();
        (words.lead_prompt)(LeadPrompt {
            mate: names.first().unwrap_or(&lead.name),
            names: &names,
            team: &plan.name,
            lead: &lead.name,
            user: &self.host.user(),
            brief: &lead.prompt,
            roster: &roster,
            task: &task,
        })
    }

    pub(crate) fn member_prompt(&self, plan: &TeamPlan, run: &Run, member: &TeamMember) -> String {
        let words = self.words(run);
        let user = self.host.user();
        let news = self.host.news();
        let held = run.borrow().clone();
        // what the room said to this one before it started
        let mine: Vec<&TeamPost> = posts_to(&held.feed, &member.id).collect();
        let inbox = mine.iter().map(|post| {
            let text = post.text.clone().unwrap_or_default();
            let from = post.from.as_deref();
            match post.kind {
                PostKind::User => text,
                PostKind::Go => (words.go_with)(&user, &text),
                PostKind::SentBack => (words.sent_back)(&from.map_or_else(|| user.clone(), |from| self.name_of(plan, from)), &text, news),
                _ => (words.message)(&self.name_of(plan, from.unwrap_or_default()), &text),
            }
        });
        // recruits come with the one that split the work between them
        let inviters = js::once(member.after.iter().filter_map(|id| plan.crew.members.iter().find(|each| each.id == *id)?.recruited_by.clone()));
        let mut before: Vec<String> = (inviters.iter().chain(&member.after))
            .filter(|id| !mine.iter().any(|post| post.from.as_ref() == Some(id)))
            .filter_map(|id| {
                let live = held.members.iter().find(|each| each.member_id == *id)?;
                if live.skipped == Some(true) {
                    return Some((words.left_out)(&self.name_of(plan, id), &user));
                }
                let session = live.session_id.as_ref()?;
                Some(format!("{}: {}", self.name_of(plan, id), last_words_of(&self.host.last_words(session))))
            })
            .collect();
        // the script steps it waited for, and those whose KO started it
        before.extend(plan.crew.members.iter().filter(|step| step.script.is_some()).filter_map(|step| {
            let done = held.members.iter().find(|each| each.member_id == step.id)?;
            let waited = member.after.contains(&step.id) || (done.verdict == Some(Verdict::Ko) && member.after_ko.iter().flatten().any(|id| *id == step.id));
            (done.verdict.is_some() && waited).then(|| self.script_said(run, &step.name, done))
        }));
        before.extend(inbox);
        let agent = member.agent.as_ref().and_then(|agent| plan.crew.agents.get(agent));
        let lead = &plan.crew.lead;
        let others: Vec<String> = agents_of(&plan.crew.members).filter(|each| each.id != member.id).map(|each| each.name.clone()).collect();
        let names: Vec<String> = std::iter::once(lead.name.clone()).chain(others.iter().cloned()).collect();
        let gate: Vec<String> = (plan.crew.members.iter()).filter(|each| waits_for_user(each) && each.after.contains(&member.id)).map(|each| each.name.clone()).collect();
        let job = Self::job_of(plan, member);
        let roster = self.roster(plan, words);
        let text = (words.member_prompt)(MemberPrompt {
            mate: others.first().unwrap_or(&lead.name),
            names: &names,
            team: &plan.name,
            name: &member.name,
            job: &job,
            lead: &lead.name,
            user: &user,
            brief: &member.prompt,
            roster: &roster,
            task: &held.task,
            before: &before,
            ways: agent.map(|agent| MemberPromptWays { prompt: &agent.prompt, skills: &agent.skills }),
            news,
            gate: &gate,
            verdict: member.finish == Some(Finish::Verdict),
        });
        let text = [Some(text), self.recruit_brief(plan, run, member)].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
        if member.command.is_empty() { text } else { format!("/{} {text}", member.command) }
    }
}
