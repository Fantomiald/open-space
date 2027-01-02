//! teams.json (0600, written whole): the pipelines with their last runs, read field by field.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use serde::Serialize;
use serde_json::{Value, json};
use shared::automation::scripts::MAX_SCRIPT_OUTPUT;
use shared::automation::teams::{
    KEPT_ENDED_POSTS, KEPT_POSTS, KEPT_TEAM_RUNS, LEAD, MAX_POST, MAX_TEAMS, MAX_VERDICT, MEMBER_STEPS, POST_KINDS, is_team_id, parse_crew_input, parse_team_input,
};
use shared::automation::triggers::spawned_policy_of;
use shared::lists::cut_markdown::cut_markdown;
use shared::lists::js;
use shared::lists::tags::{parse_tags_by_hand, stored_tags};
use shared::types::{
    Effort, Language, Manual, MemberStep, Num, OrEmpty, PostKind, PostPage, Record, ScriptOutcome, SentFile, SessionState, Team, TeamPost, TeamRun, TeamRunAgent, TeamRunCrew,
    TeamRunMember, TeamsState, UploadedFile, Verdict,
};

use super::words::note;
use crate::automation::teams::{Run, Teams};
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::base::{json, text};
use crate::claude::stream::normalizer::generated_of;
use crate::claude::stream::result_card::stored_result;
use crate::files::guard::uploads::is_upload_id;
use crate::i18n::st;

/// How many files a line of the room shows.
pub(super) const MAX_POST_FILES: usize = 50;

/// A line of the room cut to what it holds, saying so when something was left out.
pub(super) fn within_limits(mut post: TeamPost) -> TeamPost {
    if let Some(text) = &post.text {
        let cut = cut_markdown(text, MAX_POST);
        if cut != *text {
            (post.text, post.cut) = (Some(cut), true);
        }
    }
    if let Some(files) = post.files.as_mut().filter(|files| files.len() > MAX_POST_FILES) {
        files.truncate(MAX_POST_FILES);
        post.cut = true;
    }
    post
}

/// 64 hex characters, then a short extension: nothing else names a stored file.
fn is_stored(name: &str) -> bool {
    name.split_once('.').is_some_and(|(hash, extension)| {
        hash.len() == 64
            && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && (1..=8).contains(&extension.len())
            && extension.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

fn upload_of(raw: &Value) -> Option<UploadedFile> {
    let (id, name, size) = (raw["id"].as_str().filter(|id| is_upload_id(id))?, raw["name"].as_str()?, raw["size"].as_f64()?);
    Some(UploadedFile { id: id.to_owned(), name: name.to_owned(), size: Num(size) })
}

/// A published page, only at an https address.
fn page_of(raw: &Value) -> Option<PostPage> {
    let url = raw["url"].as_str().filter(|url| url.starts_with("https://"))?;
    let kept = |name: &Value| name.as_str().filter(|name| is_stored(name)).map(str::to_owned);
    Some(PostPage { title: js::head(string(&raw["title"]), 200), url: url.to_owned(), stored: kept(&raw["stored"]), bundle: kept(&raw["bundle"]) })
}

fn list(value: &Value) -> &[Value] {
    json::as_array(value)
}

fn string(value: &Value) -> &str {
    json::as_string(value, "")
}

fn texts(value: &Value) -> Vec<String> {
    list(value).iter().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// The text, cut to `max`, unless it is empty.
fn optional(value: &Value, max: usize) -> Option<String> {
    Some(js::head(string(value), max)).filter(|text| !text.is_empty())
}

/// The number, unless it is 0 or none.
fn number(value: &Value) -> Option<Num> {
    value.as_f64().filter(|number| *number != 0.0).map(Num)
}

fn flag(value: &Value) -> Option<bool> {
    (*value == Value::Bool(true)).then_some(true)
}

fn some<T>(list: Vec<T>) -> Option<Vec<T>> {
    Some(list).filter(|list| !list.is_empty())
}

fn last<T>(mut list: Vec<T>, kept: usize) -> Vec<T> {
    list.drain(..list.len().saturating_sub(kept));
    list
}

/// What a session still waits for, as it says it.
pub(crate) fn blocked_of(items: &[String]) -> Vec<String> {
    items.iter().filter(|each| !text::trim(each).is_empty()).take(10).map(|each| js::head(each, 300)).collect()
}

fn sent_file_of(raw: &Value) -> Option<SentFile> {
    let (title, size, image) = (raw["title"].as_str()?, raw["size"].as_f64()?, raw["image"].as_bool()?);
    let stored = raw["stored"].as_str().filter(|stored| is_stored(stored));
    Some(SentFile {
        title: js::head(title, 200),
        stored: stored.map(str::to_owned),
        image,
        page: raw["page"] == Value::Bool(true),
        video: raw["video"] == Value::Bool(true),
        bundle: raw["bundle"].as_str().filter(|bundle| is_stored(bundle)).map(str::to_owned),
        size: Num(size),
    })
}

fn outcome_of(raw: &Value) -> Option<ScriptOutcome> {
    raw.is_object().then(|| ScriptOutcome {
        code: raw["code"].as_f64().map(Num),
        ms: Num(json::as_number(&raw["ms"], 0.0)),
        output: text::slice(string(&raw["output"]), -(MAX_SCRIPT_OUTPUT as i64), None),
        timed_out: raw["timedOut"] == Value::Bool(true),
        stopped: false,
    })
}

fn member_of(raw: &Value) -> Option<TeamRunMember> {
    let step = MEMBER_STEPS.into_iter().find(|known| raw["step"].as_str() == Some(known.as_str()))?;
    let takes_back = texts(&raw["takesBack"]).into_iter().filter(|each| !each.is_empty()).collect();
    Some(TeamRunMember {
        member_id: string(&raw["memberId"]).to_owned(),
        step,
        session_id: optional(&raw["sessionId"], usize::MAX),
        name: optional(&raw["name"], 40),
        approved: flag(&raw["approved"]),
        error: optional(&raw["error"], 300),
        sent_back: number(&raw["sentBack"]).map(|times| Num(times.0.floor().max(0.0))),
        return_to: optional(&raw["returnTo"], usize::MAX),
        takes_back: some(takes_back),
        blocked: some(blocked_of(&texts(&raw["blocked"]))),
        verdict: raw["verdict"].as_str().map(Verdict::from).filter(|verdict| matches!(verdict, Verdict::Ok | Verdict::Ko)),
        reason: optional(&raw["reason"], MAX_VERDICT),
        ready_at: number(&raw["readyAt"]),
        started_at: number(&raw["startedAt"]),
        late: flag(&raw["late"]),
        nudged: flag(&raw["nudged"]),
        script: outcome_of(&raw["script"]),
        blocked_again: flag(&raw["blockedAgain"]),
        skipped: flag(&raw["skipped"]),
        redo: some(texts(&raw["redo"])),
        kos: number(&raw["kos"]).map(|kos| Num(kos.0.floor().max(0.0))),
    })
}

fn post_of(raw: &Value) -> Option<TeamPost> {
    let kind: PostKind = POST_KINDS.into_iter().find(|known| raw["kind"].as_str() == Some(known.as_str()))?;
    let files: Vec<SentFile> = list(&raw["files"]).iter().filter_map(sent_file_of).collect();
    let images: Vec<String> = texts(&raw["images"]).into_iter().filter(|name| is_stored(name)).collect();
    Some(within_limits(TeamPost {
        id: Num(json::as_number(&raw["id"], 0.0)),
        at: Num(json::as_number(&raw["at"], 0.0)),
        from: optional(&raw["from"], usize::MAX),
        text: optional(&raw["text"], usize::MAX),
        members: some(texts(&raw["members"])),
        files: some(files),
        result: stored_result(&raw["result"]),
        generated: generated_of(&raw["generated"]),
        page: page_of(&raw["page"]),
        images: some(images),
        uploads: some(list(&raw["uploads"]).iter().filter_map(upload_of).collect()),
        cut: raw["cut"] == Value::Bool(true),
        ..note(kind)
    }))
}

fn crew_of(raw: &Value) -> Option<TeamRunCrew> {
    let mode = raw["permissionMode"].as_str().filter(|mode| matches!(*mode, "auto" | "acceptEdits" | "manual" | "plan"))?;
    let language = raw["language"].as_str().map(Language::from).filter(|language| matches!(language, Language::Fr | Language::En))?;
    let input = parse_crew_input(&json!({ "name": "run", "cwd": string(&raw["cwd"]), "permissionMode": mode, "lead": raw["lead"], "members": raw["members"] })).ok()?;
    let agents: Record<TeamRunAgent> = json::as_json(&raw["agents"])
        .iter()
        .filter(|(_, entry)| entry.is_object())
        .map(|(id, entry)| {
            let effort = entry["effort"].as_str().map(Effort::from).filter(|effort| !matches!(effort, Effort::Other(_)));
            let agent = TeamRunAgent {
                name: optional(&entry["name"], 40),
                role: string(&entry["role"]).to_owned(),
                prompt: string(&entry["prompt"]).to_owned(),
                model: string(&entry["model"]).to_owned(),
                effort: OrEmpty(effort),
                skills: texts(&entry["skills"]),
            };
            (id.clone(), agent)
        })
        .collect();
    Some(TeamRunCrew { cwd: input.cwd, permission_mode: input.permission_mode, language, lead: input.lead, members: input.members, agents })
}

fn manual_of(raw: &Value) -> Option<Manual> {
    let manual = Manual { tags: raw["tags"] == Value::Bool(true), section: raw["section"] == Value::Bool(true), by_hand: parse_tags_by_hand(raw) };
    let empty = !manual.tags && !manual.section && manual.by_hand.added.is_none() && manual.by_hand.removed.is_none();
    (raw.is_object() && !empty).then_some(manual)
}

fn run_of(raw: &Value) -> Option<TeamRun> {
    let (id, team_id) = (string(&raw["id"]), string(&raw["teamId"]));
    if !is_team_id(id) || !is_team_id(team_id) {
        return None;
    }
    let ended = raw["ended"] == Value::Bool(true);
    let live = |value| if ended { None } else { flag(value) };
    let feed = list(&raw["feed"]).iter().filter_map(post_of).collect();
    let named = |key: &str| (!list(&raw[key]).is_empty()).then(|| texts(&raw[key]));
    let tags = stored_tags(&json!({ "tags": raw["tags"] }));
    Some(TeamRun {
        id: id.to_owned(),
        team_id: team_id.to_owned(),
        team_name: js::head(string(&raw["teamName"]), 60),
        lead_name: optional(&raw["leadName"], 40),
        at: Num(json::as_number(&raw["at"], 0.0)),
        task: string(&raw["task"]).to_owned(),
        lead_session_id: optional(&raw["leadSessionId"], usize::MAX),
        account: raw["account"].as_str().map(str::to_owned),
        spawned: spawned_policy_of(&raw["spawned"]),
        members: list(&raw["members"]).iter().filter_map(member_of).collect(),
        error: optional(&raw["error"], 300),
        ended: ended.then_some(true),
        reopened: flag(&raw["reopened"]),
        auto: live(&raw["auto"]),
        halted: live(&raw["halted"]),
        cut: if ended { None } else { named("cut") },
        crew: crew_of(&raw["crew"]),
        feed: some(last(feed, if ended { KEPT_ENDED_POSTS } else { KEPT_POSTS })),
        reply_due: named("replyDue"),
        spoke: named("spoke"),
        updated: named("updated"),
        asked_by: None,
        chatter: number(&raw["chatter"]).map(|count| Num(count.0.floor().max(0.0))),
        tags: some(tags),
        manual: manual_of(&raw["manual"]),
    })
}

/// teams.json: what the page gets, and which automaton's run launched each run, whose caps it shares.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Stored<'a> {
    #[serde(flatten)]
    state: TeamsState,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    launched_in: BTreeMap<&'a String, &'a String>,
}

fn parse_stored(raw: &Value) -> (Vec<Team>, Vec<TeamRun>) {
    let teams = list(&raw["teams"])
        .iter()
        .filter_map(|entry| {
            let id = entry["id"].as_str().filter(|id| is_team_id(id))?;
            let input = parse_team_input(entry).ok()?;
            Some(Team { input, id: id.to_owned(), created_at: Num(json::as_number(&entry["createdAt"], 0.0)) })
        })
        .take(MAX_TEAMS)
        .collect();
    (teams, list(&raw["runs"]).iter().filter_map(run_of).collect())
}

/// A session that is still there to go on.
pub(crate) fn alive(state: Option<SessionState>) -> bool {
    !matches!(state, None | Some(SessionState::Closed | SessionState::Error))
}

pub(crate) fn run_key(run_id: &str, member_id: &str) -> String {
    format!("{run_id}:{member_id}")
}

impl Teams {
    pub fn load(&self) {
        // one that cannot be read is moved aside, so that the next save does not write over it
        let Some(raw) = read_stored_json(&self.file, Value::is_object, |message| self.host.log(message, None)) else { return };
        let (teams, runs) = parse_stored(&raw);
        *self.teams.borrow_mut() = teams;
        *self.launched_in.borrow_mut() = json::as_json(&raw["launchedIn"]).iter().filter_map(|(run, by)| Some((run.clone(), by.as_str()?.to_owned()))).collect();
        *self.runs.borrow_mut() = runs.into_iter().map(|run| Rc::new(RefCell::new(run))).collect();
        self.prune();
        let runs = self.all_runs();
        if runs.iter().filter(|run| self.close_without_lead(run) || self.interrupt_gone(run)).count() > 0 {
            self.store();
        }
    }

    fn close_without_lead(&self, run: &Run) -> bool {
        if run.borrow().ended == Some(true) || run.borrow().lead_session_id.is_some() {
            return false;
        }
        run.borrow_mut().error = Some(st().teams.lead_never_started.to_owned());
        self.close(run);
        true
    }

    /// Those at work whose session, or script, is no longer there are interrupted; whether any was.
    pub(crate) fn interrupt_gone(&self, run: &Run) -> bool {
        if run.borrow().ended == Some(true) {
            return false;
        }
        let run_id = run.borrow().id.clone();
        // by place in the list: a damaged file may hold the same member id twice
        let at_work: Vec<(usize, String, Option<String>)> = (run.borrow().members.iter().enumerate())
            .filter(|(_, member)| member.step == MemberStep::Started)
            .map(|(at, member)| (at, member.member_id.clone(), member.session_id.clone()))
            .collect();
        let lost: Vec<(usize, String)> = at_work
            .into_iter()
            .filter(|(_, id, session)| match session {
                Some(session) => !alive(self.host.session_state(session)),
                None => {
                    let key = run_key(&run_id, id);
                    !self.starting.borrow().contains(&key) && !self.running.borrow().contains_key(&key)
                }
            })
            .map(|(at, id, ..)| (at, id))
            .collect();
        if lost.is_empty() {
            return false;
        }
        for (at, _) in &lost {
            run.borrow_mut().members[*at].step = MemberStep::Interrupted;
        }
        let gone = lost.into_iter().map(|(_, id)| id).collect();
        self.post(run, TeamPost { members: Some(gone), ..note(PostKind::Interrupted) });
        true
    }

    /// Whether a session of the run is starting, or a script of it runs.
    pub(crate) fn has_step_running(&self, run_id: &str) -> bool {
        let prefix = run_key(run_id, "");
        self.starting.borrow().iter().chain(self.running.borrow().keys()).any(|key| key.starts_with(&prefix))
    }

    /// Every run going on, and the last closed ones of each pipeline.
    fn prune(&self) {
        let mut counts: HashMap<String, usize> = HashMap::new();
        self.runs.borrow_mut().retain(|run| {
            let run = run.borrow();
            if run.ended != Some(true) {
                return true;
            }
            let count = counts.entry(run.team_id.clone()).or_default();
            *count += 1;
            *count <= KEPT_TEAM_RUNS
        });
    }

    /// Tells what changed, then saves it.
    // ponytail: written here and now, a few milliseconds for a few MB; off the thread if teams.json ever gets large
    pub(crate) fn store(&self) {
        self.prune();
        self.host.on_change();
        let state = TeamsState { teams: self.teams.borrow().clone(), runs: self.runs.borrow().iter().map(|run| run.borrow().clone()).collect() };
        let launched = self.launched_in.borrow();
        let launched_in = launched.iter().filter(|(run, _)| state.runs.iter().any(|kept| kept.id == **run)).collect();
        if let Err(error) = write_whole(&self.file, &json::stringify_pretty(&Stored { state, launched_in })) {
            self.host.log("cannot save the teams", Some(&error.to_string()));
        }
    }

    /// The pipelines and runs as the page gets them.
    pub fn state(&self) -> TeamsState {
        let runs = self.all_runs().into_iter().map(|run| {
            let mut run = run.borrow().clone();
            (run.reply_due, run.spoke, run.updated, run.asked_by) = (None, None, None, None);
            if run.ended == Some(true) {
                run.feed = run.feed.map(|feed| last(feed, KEPT_ENDED_POSTS));
            }
            run
        });
        TeamsState { teams: self.list(), runs: runs.collect() }
    }

    pub fn list(&self) -> Vec<Team> {
        self.teams.borrow().clone()
    }

    pub fn get(&self, id: &str) -> Option<Team> {
        self.teams.borrow().iter().find(|team| team.id == id).cloned()
    }

    pub fn all_runs(&self) -> Vec<Run> {
        self.runs.borrow().clone()
    }

    pub fn run(&self, id: &str) -> Option<Run> {
        self.runs.borrow().iter().find(|run| run.borrow().id == id).cloned()
    }

    pub fn live_runs(&self, team_id: &str) -> Vec<Run> {
        let live = |run: &&Run| run.borrow().team_id == team_id && run.borrow().ended != Some(true);
        self.runs.borrow().iter().filter(live).cloned().collect()
    }

    /// The run a session is in, and as whom: LEAD or a member id.
    pub fn run_of(&self, session_id: &str) -> Option<(Run, String)> {
        self.runs.borrow().iter().find_map(|run| {
            let held = run.borrow();
            let member = if held.lead_session_id.as_deref() == Some(session_id) {
                LEAD.to_owned()
            } else {
                held.members.iter().find(|member| member.session_id.as_deref() == Some(session_id))?.member_id.clone()
            };
            Some((run.clone(), member))
        })
    }
}
