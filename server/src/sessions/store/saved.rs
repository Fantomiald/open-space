//! sessions.json: the list of sessions, read back field by field and written whole (`readStoredState`,
//! `parseStoredSession` and the parse functions after it, `saveNow`). What is read is what the old server reads: a value
//! that does not fit is left out, a field it does not know is not written again.

use shared::automation::triggers::is_account_id;
use shared::lists::tickets::parse_ticket;
use std::collections::HashMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::accounts::agents::{is_agent_id, stored_choices, stored_options};
use shared::accounts::cache::parse_cache;
use shared::accounts::providers::is_worker_cli;
use shared::automation::teams::{LEAD, is_member_id, is_team_id};
use shared::automation::triggers::{RUN_ENDS, is_restricted, is_role_name, is_trigger_id, no_restrict, parse_allow_rules, parse_restrict};
use shared::lists::pending::{MAX_DISMISSED, clean_pending};
use shared::lists::session_names::is_numbered_name;
use shared::lists::tags::{parse_tags_by_hand, stored_tags};
use shared::types::{
    AccountsBrowser, AgentsPlace, AnswerVersion, AnswerVersions, BranchStatus, CodeRepo, ContextFill, ConversationPlace, Effort, Handoff, LimitOrigin, Manual, MergeProblem,
    MergeState, Num, PendingItem, PendingSwitch, PermissionMode, QueueReturn, QueueStage, QueuedMessage, Quota, QuotaWindow, Record, Rewound, SessionInfo, SessionResult,
    SessionSender, SessionState, SlashCommand, SwitchReason, TeamTag, TriggerTag, WorktreeInfo,
};

use crate::base::json::{self, Value, as_array, as_json, as_number, as_string};
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::base::text;
use crate::files::guard::attachments::is_attachment_name;
use crate::files::guard::uploads::is_upload_id;
use crate::git::changes::pull_requests::parse_pull_request_links;

const MAX_FIRST_MESSAGE: i64 = 300;

/// What sessions.json holds. `limit_questions` is handed on as it was read, to what keeps the questions.
#[derive(Debug, Default)]
pub struct StoredState {
    pub sessions: Vec<SessionInfo>,
    pub commands: Vec<SlashCommand>,
    pub quota: Option<Quota>,
    pub quotas: Record<Quota>,
    pub limit_questions: Value,
    pub stopped: Vec<String>,
    pub resumes: HashMap<String, u32>,
    pub runs: Vec<SavedRun>,
}

/// What a trigger's run and all it launched share of its caps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedRun {
    pub id: String,
    pub at: f64,
    pub max_cost: f64,
    pub max_minutes: f64,
    pub spent: f64,
    pub left_ms: f64,
    pub over: bool,
    pub sessions: Vec<String>,
}

/// The saved list, empty when there is none. A file that cannot be read or is no list is moved aside, not to be written
/// over, and `log` told where. `now`: in ms.
pub fn read_state(file: &Path, now: f64, log: impl FnOnce(&str)) -> StoredState {
    let Some(parsed) = read_stored_json(file, Value::is_object, log) else { return StoredState::default() };
    StoredState {
        sessions: as_array(&parsed["sessions"]).iter().filter_map(parse_stored_session).collect(),
        commands: stored_commands(&parsed["commands"]),
        quota: stored_quota(&parsed["quota"], now),
        quotas: as_json(&parsed["quotas"])
            .iter()
            .filter(|(id, _)| !id.is_empty() && is_account_id(id))
            .filter_map(|(id, raw)| stored_quota(raw, now).map(|quota| (id.clone(), quota)))
            .collect(),
        limit_questions: parsed["limitQuestions"].clone(),
        stopped: as_array(&parsed["stopped"]).iter().filter_map(word).collect(),
        resumes: as_json(&parsed["resumes"]).iter().filter_map(|(id, tries)| Some((id.clone(), u32::try_from(tries.as_u64()?).ok()?))).collect(),
        runs: as_array(&parsed["runs"]).iter().filter_map(|run| serde_json::from_value(run.clone()).ok()).collect(),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedState<'a, Q: Serialize> {
    pub sessions: Vec<SessionInfo>,
    pub commands: &'a [SlashCommand],
    pub quota: Option<&'a Quota>,
    pub quotas: &'a Record<Quota>,
    pub limit_questions: &'a Q,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    pub stopped: &'a [String],
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub resumes: &'a HashMap<String, u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<SavedRun>,
}

#[derive(Serialize)]
struct Versioned<'a, Q: Serialize> {
    version: u8,
    #[serde(flatten)]
    state: SavedState<'a, Q>,
}

/// Writes the list whole or not at all. The workers of a session die with the server: they are not kept.
pub fn write_state(file: &Path, mut state: SavedState<'_, impl Serialize>) -> io::Result<()> {
    for session in &mut state.sessions {
        session.workers = None;
    }
    write_whole(file, &json::stringify(&Versioned { version: 1, state }))
}

/// `^[\w-]{1,max}$`
fn is_word(text: &str, max: usize) -> bool {
    (1..=max).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// workers/registry.ts `isModelName`: `^[A-Za-z0-9][\w.:/-]{0,99}$`.
fn is_model_name(model: &str) -> bool {
    model.len() <= 100 && model.starts_with(|first: char| first.is_ascii_alphanumeric()) && model.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.:/-".contains(&byte))
}

/// `path.isAbsolute`.
fn is_absolute(path: &str) -> bool {
    #[cfg(windows)]
    {
        let rooted = |rest: &str| rest.starts_with(['/', '\\']);
        rooted(path) || path.split_once(':').is_some_and(|(drive, rest)| drive.len() == 1 && drive.starts_with(|c: char| c.is_ascii_alphabetic()) && rooted(rest))
    }
    #[cfg(not(windows))]
    path.starts_with('/')
}

/// A text that is there and not empty.
fn said(raw: &Value) -> Option<String> {
    raw.as_str().filter(|text| !text.is_empty()).map(str::to_owned)
}

/// `true`, else left out.
fn set(raw: &Value) -> Option<bool> {
    (*raw == true).then_some(true)
}

fn number_where(raw: &Value, fits: impl Fn(f64) -> bool) -> Option<Num> {
    raw.as_f64().filter(|number| fits(*number)).map(Num)
}

fn whole(number: f64) -> bool {
    number.fract() == 0.0
}

/// The agent a session may run on: Claude or another.
fn provider(raw: &Value) -> Option<String> {
    raw.as_str().filter(|name| *name == "claude" || is_worker_cli(name)).map(str::to_owned)
}

fn worker(raw: &Value) -> Option<String> {
    raw.as_str().filter(|name| is_worker_cli(name)).map(str::to_owned)
}

fn stored_commands(raw: &Value) -> Vec<SlashCommand> {
    as_array(raw)
        .iter()
        .filter_map(|command| {
            Some(SlashCommand { name: said(&command["name"])?, description: said(&command["description"]), argument_hint: said(&command["argumentHint"]), aliases: None })
        })
        .collect()
}

/// The last usage Claude Code reported, unless its five-hour window has reset since, or, on a plan without one, all its
/// windows. `resetsAt` may be in seconds or milliseconds.
fn stored_quota(raw: &Value, now: f64) -> Option<Quota> {
    let five_hour = match raw.as_object()?.get("fiveHour")? {
        Value::Null => None,
        number => Some(Num(number.as_f64()?)),
    };
    let passed = |at: Option<Num>| at.is_some_and(|Num(at)| (if at < 1e12 { at * 1000.0 } else { at }) <= now);
    let resets_at = raw["resetsAt"].as_f64().map(Num);
    let windows: Vec<QuotaWindow> = as_array(&raw["windows"])
        .iter()
        .filter_map(|window| {
            Some(QuotaWindow { name: window["name"].as_str()?.to_owned(), utilization: Num(window["utilization"].as_f64()?), resets_at: window["resetsAt"].as_f64().map(Num) })
        })
        .collect();
    let over = if five_hour.is_none() { windows.iter().all(|window| passed(window.resets_at)) } else { passed(resets_at) };
    (!over).then(|| Quota { five_hour, resets_at, windows, seen_at: raw["seenAt"].as_f64().map(Num) })
}

/// A saved session, None when it lacks what it cannot do without. What is computed (permissions, the last seq) is empty.
pub fn parse_stored_session(raw: &Value) -> Option<SessionInfo> {
    let id = raw["id"].as_str().filter(|id| is_word(id, 100))?.to_owned();
    let cwd = said(&raw["cwd"])?;
    let state = raw["state"].as_str().filter(|state| !matches!(SessionState::from(*state), SessionState::Other(_))).map(SessionState::from)?;
    let name = as_string(&raw["name"], &text::slice(&id, 0, Some(8))).to_owned();
    let stray_title = raw["titleDraft"] == true && !is_numbered_name(&name);
    let title = Some(text::slice(text::trim(as_string(&raw["title"], "")), 0, Some(120))).filter(|title| !stray_title && !title.is_empty());
    let count = |raw: &Value| number_where(raw, |number| whole(number) && number > 0.0);
    let index = |raw: &Value| number_where(raw, |number| whole(number) && number >= 0.0);
    let turns = Num(as_number(&raw["turns"], 0.0));
    let worker_provider = worker(&raw["provider"]);
    let tags = stored_tags(raw);
    let context = &raw["context"];
    let manual = &raw["manual"];
    let result = &raw["result"];
    Some(SessionInfo {
        machine: None,
        r#ref: None,
        cwd,
        state,
        model: as_string(&raw["model"], "").to_owned(),
        active_model: as_string(&raw["activeModel"], "").to_owned(),
        fork_of: word(&raw["forkOf"]),
        claude_version: None,
        compacting: None,
        quiet_from: index(&raw["quietFrom"]),
        effort: raw["effort"].as_str().map(Effort::from).filter(|effort| !matches!(effort, Effort::Other(_))),
        ultracode: set(&raw["ultracode"]),
        fast_mode: set(&raw["fastMode"]),
        fast_mode_blocked: None,
        // sessions saved before the mode was selectable were all launched in manual mode
        permission_mode: raw["permissionMode"].as_str().map(PermissionMode::from).filter(|mode| !matches!(mode, PermissionMode::Other(_))).unwrap_or(PermissionMode::Manual),
        introduced_as: said(&raw["introducedAs"]),
        title_draft: title.is_some() && raw["titleDraft"] == true,
        named: raw["named"] == true || (title.is_none() && turns.0 > 0.0),
        title,
        tags: (!tags.is_empty()).then_some(tags),
        suggested_tag: stored_tags(&json!({ "tag": raw["suggestedTag"] })).into_iter().next(),
        untrusted: set(&raw["untrusted"]),
        pending: parse_pending(&raw["pending"]),
        dismissed_pending: parse_dismissed(&raw["dismissedPending"]),
        git: None,
        pull_requests: parse_pull_request_links(&raw["pullRequests"]),
        ticket: parse_ticket(raw.get("ticket").unwrap_or(&Value::Null)),
        repo: parse_code_repo(&raw["repo"]),
        first_message: Some(text::slice(as_string(&raw["firstMessage"], ""), 0, Some(MAX_FIRST_MESSAGE))).filter(|message| !message.is_empty()),
        manual: (manual["tags"] == true || manual["section"] == true).then(|| Manual {
            tags: manual["tags"] == true,
            section: manual["section"] == true,
            by_hand: parse_tags_by_hand(manual),
        }),
        auto_tag: None,
        resting: set(&raw["resting"]),
        queued: parse_queue(&raw["queued"]),
        state_since: Num(as_number(&raw["stateSince"], 0.0)),
        busy_since: None,
        remote_session: raw["remoteSession"]
            .as_str()
            .filter(|session| session.strip_prefix("cse_").is_some_and(|rest| is_word(rest, 100) && !rest.contains('-')))
            .map(str::to_owned),
        created_at: Num(as_number(&raw["createdAt"], 0.0)),
        turns,
        permissions: Vec::new(),
        secrets: None,
        inherited_secrets: None,
        project: raw["project"].as_str().filter(|path| is_absolute(path)).map(str::to_owned),
        spawned: raw["spawned"] == true,
        spawned_by: word(&raw["spawnedBy"]),
        from_run: raw["fromRun"] == true,
        strict_modes: raw["strictModes"] == true,
        rest_when_done: raw["restWhenDone"] == true,
        hidden: raw["hidden"] == true,
        subagents: Vec::new(),
        workers: None,
        background: None,
        scheduled: None,
        paused_until: number_where(&raw["pausedUntil"], |until| until > 0.0),
        paused_crons: count(&raw["pausedCrons"]),
        command: as_string(&raw["command"], "").to_owned(),
        last_message: as_string(&raw["lastMessage"], "").to_owned(),
        last_words: said(&raw["lastWords"]),
        result: said(&result["text"]).map(|said| SessionResult { text: text::slice(&said, 0, Some(400)), turn: Num(as_number(&result["turn"], 0.0)) }),
        error: said(&raw["error"]),
        turn_failed: false,
        resumable: raw["resumable"] == true,
        last_seq: Num(0.0),
        seen_seq: count(&raw["seenSeq"]),
        conversation_id: word(&raw["conversationId"]),
        context: (as_number(&context["max"], 0.0) > 0.0).then(|| ContextFill { used: Num(as_number(&context["used"], 0.0)), max: Num(as_number(&context["max"], 0.0)) }),
        agent_cost_usd: None,
        cache: parse_cache(&raw["cache"]),
        remote: None,
        chrome: None,
        suggestion: None,
        accounts_browser: match raw["accountsBrowser"].as_str() {
            Some("chrome") => Some(AccountsBrowser::Chrome),
            Some("shared") => Some(AccountsBrowser::Shared),
            _ => None,
        },
        account: said(&raw["account"]).filter(|account| is_account_id(account)),
        // an agent's own commands (a session on Claude has its folder's): offered before its process starts again
        commands: (worker_provider.is_some() && !as_array(&raw["commands"]).is_empty()).then(|| stored_commands(&raw["commands"])),
        provider_conversations: stored_conversations(&raw["providerConversations"]),
        provider_seen: stored_seen(&raw["providerSeen"]),
        provider_fork: raw["providerFork"].as_str().filter(|cli| is_worker_cli(cli)).map(str::to_owned),
        provider_models: stored_by_cli(&raw["providerModels"], is_worker_cli, |value| value.as_str().filter(|model| is_model_name(model)).map(str::to_owned)),
        provider_options: stored_by_cli(&raw["providerOptions"], is_worker_cli, stored_choices),
        agent_options: worker_provider.is_some().then(|| stored_options(&raw["agentOptions"])).filter(|options| !options.is_empty()),
        provider: worker_provider,
        limit_origin: parse_limit_origin(raw),
        agent_limits: stored_by_cli(&raw["agentLimits"], is_worker_cli, |value| number_where(value, |at| at > 0.0)),
        pending_handoff: parse_relay(&raw["pendingHandoff"]),
        pending_switch: parse_switch(&raw["pendingSwitch"]),
        account_chosen: raw["accountChosen"] == true,
        worktree: parse_worktree(&raw["worktree"]),
        checkout: None,
        told_place: said(&raw["toldPlace"]),
        told_shared_browser: raw["toldSharedBrowser"] == true,
        told_chrome: raw["toldChrome"] == true,
        told_secrets: raw["toldSecrets"] == true,
        told_workers: raw["toldWorkers"] == true,
        told_mods: raw["toldMods"] == true,
        trigger: parse_trigger_tag(&raw["trigger"]),
        team: parse_team_tag(&raw["team"]),
        agent: None,
        run_end: RUN_ENDS.iter().find(|end| raw["runEnd"] == end.as_str()).cloned(),
        role: raw["role"].as_str().filter(|role| is_role_name(role)).map(str::to_owned),
        allowed_tools: parse_allow_rules(&raw["allowedTools"]).filter(|rules| !rules.is_empty()),
        always_allowed: Some(as_array(&raw["alwaysAllowed"]).iter().filter_map(Value::as_str).filter(|rule| !rule.is_empty()).map(str::to_owned).collect::<Vec<_>>())
            .filter(|rules| !rules.is_empty()),
        steers: false,
        restrict: parse_restrict(&raw["restrict"], &no_restrict()).ok().filter(is_restricted),
        id,
        name,
        checkpoint_from: turn(&raw["checkpointFrom"]),
        files_moved_on: raw["filesMovedOn"] == true,
        fork_at: word(&raw["forkAt"]),
        left_conversations: Some(as_array(&raw["leftConversations"]).iter().filter_map(word).collect::<Vec<_>>()).filter(|left| !left.is_empty()),
        rewound: stored_rewound(&raw["rewound"]),
        unread: raw["unread"] == true,
        versions: stored_versions(&raw["versions"]),
        signed_out: raw["signedOut"] == true,
    })
}

fn word(raw: &Value) -> Option<String> {
    raw.as_str().filter(|text| is_word(text, 100)).map(str::to_owned)
}

/// A stored checkpoint or event number: a whole number from 1.
fn turn(raw: &Value) -> Option<Num> {
    number_where(raw, |number| whole(number) && number >= 1.0)
}

fn stored_conversations(raw: &Value) -> Option<Record<String>> {
    stored_by_cli(raw, is_worker_cli, |value| value.as_str().filter(|id| (1..=200).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_graphic())).map(str::to_owned))
}

fn stored_seen(raw: &Value) -> Option<Record<Num>> {
    let index = |raw: &Value| number_where(raw, |number| whole(number) && number >= 0.0);
    stored_by_cli(raw, |key| key == "claude" || is_worker_cli(key), index)
}

fn stored_place(raw: &Value) -> ConversationPlace {
    let agents = &raw["agents"];
    let agents = agents.is_object().then(|| AgentsPlace {
        conversations: stored_conversations(&agents["conversations"]),
        seen: stored_seen(&agents["seen"]),
        handoff: parse_relay(&agents["handoff"]),
    });
    ConversationPlace { conversation_id: word(&raw["conversationId"]), fork_of: word(&raw["forkOf"]), fork_at: word(&raw["forkAt"]), resumable: raw["resumable"] == true, agents }
}

fn stored_rewound(raw: &Value) -> Option<Rewound> {
    Some(Rewound { cut: turn(&raw["cut"])?, place: stored_place(&raw["place"]), checkpoint: turn(&raw["checkpoint"]) })
}

fn stored_versions(raw: &Value) -> Option<AnswerVersions> {
    let list: Vec<AnswerVersion> = as_array(&raw["list"])
        .iter()
        .filter(|version| version.is_object())
        .map(|version| AnswerVersion {
            from: Num(as_number(&version["from"], 0.0)),
            to: Num(as_number(&version["to"], 0.0)),
            model: as_string(&version["model"], "").to_owned(),
            place: stored_place(&version["place"]),
            cut: turn(&version["cut"]),
            checkpoint: turn(&version["checkpoint"]),
        })
        .collect();
    let shown = as_number(&raw["shown"], 0.0);
    (list.len() > 1 && whole(shown) && shown >= 0.0 && shown < list.len() as f64).then_some(AnswerVersions { shown: Num(shown), list })
}

fn parse_code_repo(raw: &Value) -> Option<CodeRepo> {
    let (root, main, branch) = (as_string(&raw["root"], ""), as_string(&raw["main"], ""), as_string(&raw["branch"], ""));
    (is_absolute(root) && is_absolute(main)).then(|| CodeRepo {
        root: root.to_owned(),
        main: main.to_owned(),
        branch: (!branch.is_empty()).then(|| text::slice(branch, 0, Some(200))),
    })
}

fn stored_by_cli<V>(raw: &Value, known: impl Fn(&str) -> bool, valid: impl Fn(&Value) -> Option<V>) -> Option<Record<V>> {
    let kept: Record<V> = as_json(raw).iter().filter(|(key, _)| known(key)).filter_map(|(key, value)| valid(value).map(|value| (key.clone(), value))).collect();
    (!kept.is_empty()).then_some(kept)
}

/// The pending lines of a saved session, with their ids and ages.
fn parse_pending(raw: &Value) -> Option<Vec<PendingItem>> {
    let previous: Vec<PendingItem> = as_array(raw)
        .iter()
        .filter(|item| is_word(as_string(&item["id"], ""), 40) && as_number(&item["since"], 0.0) > 0.0)
        .map(|item| PendingItem { id: as_string(&item["id"], "").to_owned(), text: as_string(&item["text"], "").to_owned(), since: Num(as_number(&item["since"], 0.0)) })
        .collect();
    let lines: Vec<&str> = previous.iter().map(|item| item.text.as_str()).collect();
    let kept = clean_pending(&json!(lines), 0.0, &previous);
    (!kept.is_empty()).then_some(kept)
}

/// The pending lines the user removed from a saved session.
fn parse_dismissed(raw: &Value) -> Option<Vec<String>> {
    let mut lines: Vec<String> = as_array(raw).iter().filter_map(said).collect();
    lines.drain(..lines.len().saturating_sub(MAX_DISMISSED));
    (!lines.is_empty()).then_some(lines)
}

/// What a saved session keeps of the trigger that started it.
fn parse_trigger_tag(raw: &Value) -> Option<TriggerTag> {
    let id = raw["id"].as_str().filter(|id| is_trigger_id(id))?.to_owned();
    let role = as_string(&raw["role"], "");
    Some(TriggerTag { id, name: text::slice(as_string(&raw["name"], ""), 0, Some(60)), role: is_role_name(role).then(|| role.to_owned()) })
}

fn parse_team_tag(raw: &Value) -> Option<TeamTag> {
    let team_id = |key: &str| raw[key].as_str().filter(|id| is_team_id(id)).map(str::to_owned);
    let (run_id, team_id) = (team_id("runId")?, team_id("teamId")?);
    let member = as_string(&raw["member"], "");
    if member != LEAD && !is_member_id(member) {
        return None;
    }
    let copy = as_number(&raw["copy"], 0.0);
    Some(TeamTag {
        run_id,
        team_id,
        name: text::slice(as_string(&raw["name"], ""), 0, Some(60)),
        member: member.to_owned(),
        agent: raw["agent"].as_str().filter(|agent| is_agent_id(agent)).map(str::to_owned),
        copy: (copy > 0.0).then(|| Num(copy.floor().min(99.0))),
    })
}

/// A saved session's worktree; a merge that was asked when the server stopped is told as stopped (its turn was cut).
fn parse_worktree(raw: &Value) -> Option<WorktreeInfo> {
    let [branch, base, root, main_root, home] = ["branch", "base", "root", "mainRoot", "home"].map(|key| as_string(&raw[key], "").to_owned());
    if branch.is_empty() || base.is_empty() || !is_absolute(&root) || !is_absolute(&main_root) || !is_absolute(&home) {
        return None;
    }
    let status = &raw["status"];
    let number = |key: &str| Num(as_number(&status[key], 0.0));
    let status = status.is_object().then(|| BranchStatus {
        ahead: number("ahead"),
        behind: number("behind"),
        files: number("files"),
        dirty: number("dirty"),
        head: as_string(&status["head"], "").to_owned(),
        local_files: status["localFiles"].as_array().into_iter().flatten().filter_map(|file| file.as_str().map(str::to_owned)).collect(),
    });
    let merge = &raw["merge"];
    let merge = merge.is_object().then(|| parse_merge(merge));
    Some(WorktreeInfo {
        branch,
        base,
        root,
        main_root,
        home,
        status,
        can_pr: set(&raw["canPr"]),
        can_check: None,
        borrowed: raw["borrowed"] == true,
        own: raw["own"] == true,
        setting_up: false,
        merge,
    })
}

/// A place in the queue of merges keeps its stage: a rebase or a landing cut by the stop is looked at first, a fix goes to
/// the back once over. Only a check cut by the stop waits again.
/// A merge asked of the session is told as stopped.
fn parse_merge(merge: &Value) -> MergeState {
    if merge["step"] == "queued" {
        let stage = match as_string(&merge["stage"], "") {
            "rebasing" => QueueStage::Rebasing,
            "landing" => QueueStage::Landing,
            "fixing" => QueueStage::Fixing,
            "preparing" => QueueStage::Preparing,
            _ => QueueStage::Waiting,
        };
        let why = match as_string(&merge["why"], "") {
            "conflict" => Some(QueueReturn::Conflict),
            "red" => Some(QueueReturn::Red),
            _ => None,
        };
        let returns = merge["returns"].as_f64().map(Num);
        return MergeState::Queued { stage, at: Num(as_number(&merge["at"], 0.0)), returns, why };
    }
    let problem = &merge["problem"];
    let number = |key: &str| Num(as_number(&problem[key], 0.0));
    let said = |key: &str| as_string(&problem[key], "").to_owned();
    let problem = match if merge["step"] == "failed" { as_string(&problem["kind"], "") } else { "" } {
        "dirty" => MergeProblem::Dirty { count: number("count") },
        "behind" => MergeProblem::Behind,
        "overlap" => MergeProblem::Overlap { count: number("count") },
        "elsewhere" => MergeProblem::Elsewhere { folder: said("folder") },
        "git" => MergeProblem::Git { text: said("text") },
        "conflict" => MergeProblem::Conflict { files: as_array(&problem["files"]).iter().filter_map(|file| file.as_str().map(str::to_owned)).collect() },
        "red" => MergeProblem::Red { code: number("code"), output: said("output") },
        "noStart" => MergeProblem::NoStart { code: number("code"), output: said("output") },
        "timedOut" => MergeProblem::TimedOut { minutes: number("minutes"), output: said("output") },
        "noCheck" => MergeProblem::NoCheck,
        _ => MergeProblem::Stopped,
    };
    MergeState::Failed { problem, then_off: merge["thenOff"] == true, queued: merge["queued"] == true }
}

/// Who handed a thread over and from which event.
fn parse_relay(raw: &Value) -> Option<Handoff> {
    Some(Handoff { from: provider(&raw["from"])?, since: number_where(&raw["since"], |since| whole(since) && since >= 0.0) })
}

fn parse_switch(raw: &Value) -> Option<PendingSwitch> {
    let reason = match raw["reason"].as_str()? {
        "limit" => SwitchReason::Limit,
        "user" => SwitchReason::User,
        _ => return None,
    };
    Some(PendingSwitch { to: provider(&raw["to"])?, reason })
}

/// The agent a limit made it leave; before 2.3.1 only Claude, as two fields.
fn parse_limit_origin(raw: &Value) -> Option<LimitOrigin> {
    let (agent, back_at) = if raw["limitOrigin"].is_object() {
        (provider(&raw["limitOrigin"]["agent"]), &raw["limitOrigin"]["backAt"])
    } else {
        ((raw["limitHandoff"] == true).then(|| "claude".to_owned()), &raw["claudeBackAt"])
    };
    Some(LimitOrigin { agent: agent?, back_at: number_where(back_at, |at| at > 0.0) })
}

fn parse_sender(raw: &Value) -> Option<SessionSender> {
    Some(SessionSender { id: said(&raw["id"])?, name: as_string(&raw["name"], "").to_owned() })
}

fn parse_queue(raw: &Value) -> Option<Vec<QueuedMessage>> {
    let queued: Vec<QueuedMessage> = as_array(raw)
        .iter()
        .filter_map(|item| {
            let id = said(&item["id"])?;
            let count = |key: &str| number_where(&item[key], |number| whole(number) && number > 0.0);
            let (images, files) = (count("images"), count("files"));
            let text = as_string(&item["text"], "").to_owned();
            if text.is_empty() && images.is_none() && files.is_none() {
                return None;
            }
            let handoff = provider(&item["handoff"]);
            let relay = handoff.is_some().then(|| parse_relay(&item["relay"])).flatten();
            let names =
                |key: &str, is_right: fn(&str) -> bool| as_array(&item[key]).iter().filter_map(|name| name.as_str().filter(|name| is_right(name)).map(str::to_owned)).collect();
            let (kept_images, kept_files) = (names("keptImages", is_attachment_name), names("keptFiles", is_upload_id));
            Some(QueuedMessage {
                id,
                text,
                images,
                files,
                handoff,
                relay,
                quiet: item["quiet"] == true,
                kept_images,
                kept_files,
                sender: parse_sender(&item["sender"]),
                held: item["held"] == true,
                steering: false,
            })
        })
        .collect();
    (!queued.is_empty()).then_some(queued)
}
