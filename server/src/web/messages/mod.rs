//! Checking what a page sends. Nothing from the network is trusted: an unknown or malformed message
//! is dropped (`None`), and a string is bounded, counted in UTF-16 units as the page counts it.

use crate::devices::rules::device_name;
use serde_json::Value;
use shared::accounts::agents::{MAX_CUSTOM_COMMAND, choice_changes, is_agent_id, parse_agent, parse_custom_command};
use shared::accounts::api::{MAX_KEY, api_key_for, is_account_color, parse_account_api};
use shared::accounts::machines::is_machine_id;
use shared::accounts::messengers::{is_messenger_id, parse_messenger_input};
use shared::accounts::mods::{MAX_MOD_CALL, MAX_MOD_FILES, MAX_MOD_REQUEST, MAX_MOD_STORE, is_command_account, is_mod_call_name, is_mod_id, is_mod_store_name};
use shared::accounts::providers::{account_base, is_worker_cli};
use shared::accounts::secrets::{MAX_SECRETS, is_secret_name};
use shared::accounts::tools::{ADDABLE_TOOLS, clean_label, is_connection_id, is_header_name, is_server_name, server_url};
use shared::automation::automata::is_run_id;
use shared::automation::scripts::MAX_SCRIPT_COMMAND;
use shared::automation::teams::{MAX_TEAM_TASK, is_member_id, is_team_id, parse_team_input};
use shared::automation::triggers::{MAX_HOOK_BODY, default_trigger, is_account_id, is_own_server, is_trigger_id, parse_trigger_input};
use shared::lists::journal::{MAX_NOTE, is_note_name};
use shared::lists::js::head;
use shared::lists::tags::{MAX_TAG, stored_tags};
use shared::types::{
    AccountColor, AccountsBrowser, BranchAction, ClientMessage, ComputerAnswer, ComputerCommand, ConnectionDo, DeviceKind, DeviceVia, ForgetBranch, InspectView, McpAction, Num,
    OpenTarget, OrEmpty, OwnMessage, PermissionDecision, ProjectCommand, PushKeys, PushSubscription, SendWhen, ServerMessage, ToastKind, TuneChange, TypedText,
};

use crate::agents::specs::limit_question::is_limit_choice;
use crate::base::{json, text};
use crate::devices::push::apns::{parse_activity_token, parse_apns_registration};
use crate::devices::push::web::parse_push_subscription;
use crate::files::explorer::files::MAX_SESSION_FILE;
use crate::sessions::store::shared_memory::{MAX_NOTE as MAX_MEMORY_NOTE, is_note_file};
use crate::settings::preferences::parse_preferences;

mod fields;
mod git;
#[cfg(test)]
mod tests;

pub use fields::relative_path;
use fields::*;

pub const MAX_NAME: usize = 40;
/// shared/protocol.ts `MAX_TEXT`: what a message of a session may hold.
pub const MAX_TEXT: usize = 500_000;
/// Pictures per message.
pub const MAX_IMAGES: usize = 8;
/// A machine's link as printed: an address and the offer after it.
const MAX_COMMAND_NAME: usize = 100;
const MAX_LINK: usize = 500;
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
/// The search over every session's threads takes a few words.
const MAX_QUERY: usize = 200;
const MAX_NOTE_QUERY: usize = 200;
/// What follows an "@" in the message field: a path from the session's folder, as long as the explorer takes one.
const MAX_PATH_QUERY: usize = 1024;
const MAX_TEXT_QUERY: usize = 200;
/// How many branches the cleaning panel may remove at once.
const MAX_CLEANED: usize = 200;
const MAX_REASON: usize = 2000;
const MAX_ALWAYS_RULE: usize = 10_000;
/// AskUserQuestion takes at most 4 questions.
const MAX_ANSWERS: usize = 4;
/// shared/terminal.ts: what one message types in a terminal, a paste included.
const MAX_TERMINAL_INPUT: usize = 65_536;

/// What is told when `message` is refused: a request for a session is named, so that the page stops waiting for that one.
pub fn refusal(message: &ClientMessage, text: &str) -> ServerMessage {
    let named = match message {
        ClientMessage::Create { options, .. } => options.r#ref.clone(),
        _ => None,
    };
    ServerMessage { message: OwnMessage::Toast { kind: ToastKind::Error, text: text.to_owned(), r#ref: named, back: None }, machine: None }
}

/// What the user typed in a message to a session, as its field takes it back.
pub fn typed_in(message: &ClientMessage) -> Option<TypedText> {
    let (session_id, text) = match message {
        ClientMessage::Send { session_id, text, .. } if !text.is_empty() => (session_id, text.clone()),
        ClientMessage::Aside { session_id, question, .. } => (session_id, format!("/btw {question}")),
        ClientMessage::Shell { session_id, command } => (session_id, format!("!{command}")),
        _ => return None,
    };
    Some(TypedText { session_id: session_id.clone(), text })
}

/// The message a page sent, checked field by field; `None` when it is dropped. `home`: the user's folder, for the settings.
pub fn parse_client_message(raw: &Value, home: &str) -> Option<ClientMessage> {
    use ClientMessage as M;
    let t = raw.get("t")?.as_str()?;
    let session = || identifier(&raw["sessionId"]);
    // for a message about a folder: the machine it names; refused when that is none, without the field it would run here
    let machine = || optional(raw, "machine", |value| matching(value, is_machine_id));
    let run = || matching(&raw["runId"], is_team_id);
    let member = || matching(&raw["memberId"], is_member_id);
    let team = || matching(&raw["id"], is_team_id);
    let trigger = || matching(&raw["id"], is_trigger_id);
    let account = || matching(&raw["id"], is_account_id);
    let mod_id = || matching(&raw["id"], is_mod_id);
    let terminal = || identifier(&raw["terminalId"]);
    let preferences = || parse_preferences(&raw["preferences"], home);
    // the number of a message in its thread: whole, one or more, as far as JavaScript counts exactly
    let seq = |value: &Value| whole(value).filter(|seq| (1.0..=MAX_SAFE_INTEGER).contains(seq)).map(Num);
    let url = || bounded(&raw["url"], 2000).filter(|url| !url.is_empty());
    let server = || matching(&raw["name"], |name| is_server_name(name) && !is_own_server(name));
    let connection = || matching(&raw["id"], is_connection_id);
    let server_account = || matching(&raw["account"], is_account_id);
    let simulator = || simulator_at(&raw["sessionId"]);
    Some(match t {
        "create" => M::Create { options: Box::new(session_options(&raw["options"])?), machine: machine()? },
        "send" => M::Send {
            session_id: session()?,
            text: bounded(&raw["text"], MAX_TEXT)?,
            images: images(raw.get("images"))?,
            files: files(raw.get("files"))?,
            when: optional(raw, "when", |when| word::<SendWhen>(when, &["steer", "cut"]))?,
        },
        "answer" => M::Answer {
            session_id: session()?,
            request_id: identifier(&raw["requestId"])?,
            decision: word::<PermissionDecision>(&raw["decision"], &["allow", "deny", "always"])?,
            reason: optional(raw, "reason", |reason| trimmed(reason, MAX_REASON))?,
        },
        "forgetAllowed" => M::ForgetAllowed { session_id: session()?, rule: filled(&raw["rule"], MAX_ALWAYS_RULE)? },
        "reply" => M::Reply { session_id: session()?, request_id: identifier(&raw["requestId"])?, answers: answers(&raw["answers"], MAX_ANSWERS)? },
        "secrets" => {
            let session_id = session()?;
            let request_id = optional(raw, "requestId", identifier)?;
            let entries = list_of(&raw["entries"], MAX_SECRETS, secret_entry)?;
            let stored = optional(raw, "stored", secret_names)?.unwrap_or_default();
            if entries.is_empty() && stored.is_empty() {
                return None;
            }
            M::Secrets { session_id, request_id, entries, stored: (!stored.is_empty()).then_some(stored), always: raw["always"] == true }
        }
        "forgetSecrets" => M::ForgetSecrets { session_id: session()?, names: optional(raw, "names", secret_names)? },
        "interrupt" => M::Interrupt { session_id: session()? },
        "unqueue" => M::Unqueue { session_id: session()?, queue_id: identifier(&raw["queueId"])? },
        "sendNow" => M::SendNow { session_id: session()? },
        "resumeNow" => M::ResumeNow { session_id: session()? },
        "limitAnswer" => M::LimitAnswer {
            question_id: filled(&raw["questionId"], 100)?,
            choice: matching(&raw["choice"], is_limit_choice)?,
            sessions: optional(raw, "sessions", |value| Some(json::as_array(value).iter().take(1000).filter_map(identifier).collect::<Vec<_>>()).filter(|ids| !ids.is_empty()))?,
        },
        "switchProvider" => M::SwitchProvider { session_id: session()?, to: matching(&raw["to"], |to| to == "claude" || is_worker_cli(to))? },
        "aside" => M::Aside { session_id: session()?, question: trimmed(&raw["question"], MAX_TEXT)?, follow: (raw["follow"] == true).then_some(true) },
        "asideClose" => M::AsideClose { session_id: session()? },
        "unread" => M::Unread { session_id: session()? },
        "fork" => {
            let before = raw.get("before")?;
            M::Fork { session_id: session()?, before: if before.is_null() { None } else { Some(seq(before)?) } }
        }
        "previewRewind" => M::PreviewRewind { session_id: session()?, before: seq(&raw["before"])? },
        "rewind" => M::Rewind { session_id: session()?, before: seq(&raw["before"])?, files: raw["files"].as_bool()? },
        "undoRewind" => M::UndoRewind { session_id: session()? },
        "retry" => M::Retry { session_id: session()?, model: optional(raw, "model", model)? },
        "showVersion" => M::ShowVersion { session_id: session()?, version: Num(whole(&raw["version"]).filter(|version| *version <= MAX_SAFE_INTEGER)?) },
        "git" => M::Git { session_id: session()? },
        "gitFiles" => M::GitFiles { session_id: session()?, root: git::git_root(&raw["root"])?, range: git::git_range(&raw["range"])? },
        "gitAct" => M::GitAct { session_id: session()?, id: identifier(&raw["id"])?, action: git::git_action(&raw["action"])? },
        "pr" => M::Pr { session_id: session()?, url: url()?, known: raw["known"] == true },
        "prFiles" => M::PrFiles { session_id: session()?, url: url()? },
        "prAct" => M::PrAct { session_id: session()?, url: url()?, id: identifier(&raw["id"])?, action: git::pr_action(&raw["action"])? },
        "tools" => M::Tools { again: raw["again"] == true, list: raw["list"] == true },
        "addTool" => {
            M::AddTool { tool: matching(&raw["tool"], |tool| ADDABLE_TOOLS.contains(&tool))?, account: optional(raw, "account", |account| matching(account, is_account_id))? }
        }
        "addServer" => {
            let key = optional(raw, "key", |key| trimmed(key, MAX_KEY))?.map(Into::into);
            let header = optional(raw, "header", |header| matching(header, is_header_name))?;
            M::AddServer { name: server()?, url: server_url(&raw["url"])?.into(), key, header }
        }
        "addCommand" => {
            let command = trimmed(&raw["command"], MAX_CUSTOM_COMMAND).filter(|line| parse_custom_command(line).ok)?;
            M::AddCommand { name: server()?, command: command.into() }
        }
        "shareProject" => M::ShareProject { root: filled(&raw["root"], 4096)? },
        "importServer" => M::ImportServer { from: matching(&raw["from"], |from| from == "claude" || is_worker_cli(from))?, name: server()? },
        "connection" => M::Connection { id: connection()?, r#do: word::<ConnectionDo>(&raw["do"], &["login", "cancel", "remove"])? },
        "nameConnection" => M::NameConnection { id: connection()?, label: clean_label(raw["label"].as_str()?) },
        "removeServer" => M::RemoveServer { name: server()? },
        "serverLogin" => M::ServerLogin { name: server()?, account: server_account()? },
        "serverLoginCancel" => M::ServerLoginCancel { name: server()?, account: server_account()? },
        "serverLogout" => M::ServerLogout { name: server()?, account: server_account()? },
        "installMod" => M::InstallMod { entry: matching(&raw["entry"], is_mod_id)?, another: raw["another"] == true },
        "updateMod" => M::UpdateMod { id: mod_id()? },
        "connectMod" => {
            // with a connection of the Tools page, else with the variables it asked for
            let (env, connection) = match raw.get("connection") {
                Some(connection) => (None, Some(matching(connection, |found| is_command_account(found) || is_connection_id(found))?)),
                None => (Some(mod_variables(&raw["env"])?), None),
            };
            M::ConnectMod { id: mod_id()?, env, connection }
        }
        "disconnectMod" => M::DisconnectMod { id: mod_id()? },
        "allowModFiles" => M::AllowModFiles { id: mod_id()?, files: list_of(&raw["files"], MAX_MOD_FILES, mod_file)?, allow: raw["allow"].as_bool()? },
        "modCall" => {
            let args = raw.get("args").filter(|args| args.is_object() && text::len(&json::stringify(args)) <= MAX_MOD_CALL)?;
            let call = |key: &str| matching(&raw[key], is_mod_call_name);
            M::ModCall { id: mod_id()?, call: call("call")?, operation: call("operation")?, args: args.clone() }
        }
        "linkTriggerKeys" => {
            let keys = list_of(&raw["keys"], MAX_SECRETS, |key| matching(key, is_key_id)).filter(|keys| !keys.is_empty())?;
            M::LinkTriggerKeys { id: trigger()?, keys }
        }
        "simulator" => M::Simulator { session_id: simulator()?, action: simulator_action(&raw["action"])?, all: raw["all"] == true },
        "simulatorInput" => M::SimulatorInput { session_id: simulator()?, input: simulator_input(&raw["input"])?, all: raw["all"] == true },
        "simulatorApp" => M::SimulatorApp { session_id: simulator()?, action: simulator_app_action(&raw["action"])? },
        "simulatorSettings" => M::SimulatorSettings { session_id: simulator()?, action: simulator_settings_action(&raw["action"])? },
        "computerForget" => M::ComputerForget { bundle_id: filled(&raw["bundleId"], 200)? },
        "presence" => M::Presence { active: raw["active"].as_bool()?, input: raw["input"] == true, in_browser: raw["inBrowser"] == true },
        "pushSubscribe" => {
            // an address of the push services we send to, and the phone's keys, checked field by field
            let kept = parse_push_subscription(&raw["subscription"])?;
            M::PushSubscribe { subscription: PushSubscription { endpoint: kept.endpoint, keys: PushKeys { p256dh: kept.p256dh, auth: kept.auth } } }
        }
        "pushUnsubscribe" => M::PushUnsubscribe,
        "apnsRegister" => {
            let registration = parse_apns_registration(raw)?;
            M::ApnsRegister { token: registration.token, sandbox: registration.sandbox }
        }
        "apnsUnregister" => M::ApnsUnregister,
        "apnsActivity" => {
            let token = raw.get("token")?;
            M::ApnsActivity { token: if token.is_null() { None } else { Some(parse_activity_token(token)?) } }
        }
        "renameTag" => {
            let tag = |key: &str| raw[key].as_str().map(|tag| head(text::trim(tag), MAX_TAG)).filter(|tag| !tag.is_empty());
            let (from, to) = (tag("from")?, tag("to")?);
            if from == to {
                return None;
            }
            M::RenameTag { from, to }
        }
        "preferences" => M::Preferences { preferences: Box::new(preferences()) },
        "suggestRoots" => M::SuggestRoots,
        "findApps" => M::FindApps,
        "forges" => M::Forges,
        "checkSetup" => M::CheckSetup,
        "testNotification" => M::TestNotification,
        "onboard" => M::Onboard { preferences: Box::new(over_the_defaults(home, &preferences())?) },
        "close" => M::Close { session_id: session()? },
        "forget" => M::Forget { session_id: session()?, branch: optional(raw, "branch", |value| word::<ForgetBranch>(value, &["merge", "keep", "discard"]))? },
        "folderInfo" => M::FolderInfo { cwd: filled(&raw["cwd"], 4096)?, machine: machine()? },
        "startPoints" => M::StartPoints { cwd: filled(&raw["cwd"], 4096)?, machine: machine()? },
        "branch" => M::Branch { session_id: session()?, action: word::<BranchAction>(&raw["action"], &["merge", "pr", "discard", "refresh", "dismiss"])? },
        "branches" => M::Branches { cwd: filled(&raw["cwd"], 4096)?, machine: machine()? },
        "cleanBranches" => M::CleanBranches { cwd: filled(&raw["cwd"], 4096)?, branches: list_of(&raw["branches"], MAX_CLEANED, cleaned_branch)?, machine: machine()? },
        "rename" => M::Rename { session_id: session()?, name: bounded(&raw["name"], MAX_NAME)? },
        "rest" => M::Rest { session_id: session()? },
        "wake" => M::Wake { session_id: session()? },
        "tags" => M::Tags { session_id: session()?, tags: raw["tags"].is_array().then(|| stored_tags(raw))? },
        "seen" => M::Seen { session_id: session()?, seq: Num(whole(&raw["seq"])?) },
        "pullRequest" => {
            if raw["watched"] != false {
                return None;
            }
            M::PullRequest { session_id: session()?, url: filled(&raw["url"], 2000)?, watched: false, unlink: raw["unlink"] == true }
        }
        "dismissSuggestedTag" => M::DismissSuggestedTag { session_id: session()? },
        "dismissPending" => M::DismissPending { session_id: session()?, id: filled(&raw["id"], 40)? },
        "accountsBrowser" => M::AccountsBrowser { session_id: session()?, browser: word::<AccountsBrowser>(&raw["browser"], &["shared", "chrome"])? },
        "log" => M::Log { session_id: session()?, after: Num(json::as_number(&raw["after"], 0.0).floor().max(0.0)), before: optional(raw, "before", seq)? },
        "directories" => M::Directories { machine: machine()? },
        "getLogs" => M::GetLogs,
        "stopLogs" => M::StopLogs,
        "clearLogs" => M::ClearLogs,
        "updateClaude" => M::UpdateClaude,
        "updateAgent" => M::UpdateAgent { cli: matching(&raw["cli"], is_worker_cli)? },
        "claudeLogin" => M::ClaudeLogin,
        "claudeLogout" => M::ClaudeLogout,
        "addAccount" => M::AddAccount { name: trimmed(&raw["name"], MAX_NAME)? },
        "renameAccount" => {
            let id = account()?;
            let name = trimmed(&raw["name"], MAX_NAME).unwrap_or_default();
            if !id.is_empty() && name.is_empty() {
                return None;
            }
            M::RenameAccount { id, name }
        }
        "accountColor" => M::AccountColor { id: account()?, color: AccountColor::from(matching(&raw["color"], is_account_color)?.as_str()) },
        "addApiAccount" => {
            let name = trimmed(&raw["name"], MAX_NAME)?;
            let typed = optional(raw, "key", |key| bounded(key, MAX_KEY))?.unwrap_or_default();
            let api = parse_account_api(&raw["api"]).ok()?;
            // a model on this computer is sent a placeholder token: no key is asked for it
            let key = api_key_for(&api.provider, &api.url, &typed);
            if key.expose().is_empty() {
                return None;
            }
            M::AddApiAccount { name, api, key }
        }
        "updateApiAccount" => {
            let id = account().filter(|id| !id.is_empty())?;
            let typed = optional(raw, "key", |key| bounded(key, MAX_KEY))?.unwrap_or_default();
            let api = parse_account_api(&raw["api"]).ok()?;
            let key = Some(text::trim(&typed)).filter(|key| !key.is_empty()).map(|key| key.to_owned().into());
            M::UpdateApiAccount { id, api, key }
        }
        "accountLogin" => M::AccountLogin { id: account().filter(|id| !id.is_empty())? },
        "removeAccount" => M::RemoveAccount { id: account().filter(|id| !id.is_empty())? },
        "agentAccountKey" => {
            let key = trimmed(&raw["key"], MAX_KEY)?;
            M::AgentAccountKey { cli: matching(&raw["cli"], |cli| account_base(cli).is_some())?, key: key.into() }
        }
        "removeAgentAccount" => M::RemoveAgentAccount { cli: matching(&raw["cli"], |cli| account_base(cli).is_some())? },
        "confirmAccount" => M::ConfirmAccount { id: account()? },
        "sessionAccount" => M::SessionAccount { session_id: session()?, account: matching(&raw["account"], is_account_id)? },
        "duplicate" => M::Duplicate { session_id: session()? },
        "restartOutdated" => M::RestartOutdated,
        "restartApp" => M::RestartApp,
        "checkApp" => M::CheckApp,
        "changes" => M::Changes { session_id: session()? },
        "listFolder" => M::ListFolder { session_id: session()?, folder: folder(&raw["folder"])? },
        "readFile" => M::ReadFile { session_id: session()?, path: path_of(&raw["path"])? },
        "revealFile" => M::RevealFile { session_id: session()?, path: path_of(&raw["path"])? },
        "openIn" => {
            M::OpenIn { session_id: session()?, target: word::<OpenTarget>(&raw["target"], &["folder", "vscode", "cursor", "zed"])?, file: optional(raw, "file", opened_file)? }
        }
        "findPaths" => {
            let query = bounded(&raw["query"], MAX_PATH_QUERY)?;
            let id = Num(whole(&raw["id"])?);
            let files_only = raw["filesOnly"] == true;
            // a session's folder (its own, on the server) or a folder of the launcher, never both;
            // a session's id says its machine itself
            if raw.get("sessionId").is_some() {
                if raw.get("cwd").is_some() || raw.get("machine").is_some() {
                    return None;
                }
                M::FindPaths { id, query, session_id: Some(session()?), cwd: None, machine: None, files_only }
            } else {
                M::FindPaths { id, query, session_id: None, cwd: Some(filled(&raw["cwd"], 4096)?), machine: machine()?, files_only }
            }
        }
        "searchText" => M::SearchText { id: Num(whole(&raw["id"])?), query: bounded(&raw["query"], MAX_TEXT_QUERY)?, session_id: session()? },
        "writeFile" => {
            M::WriteFile { session_id: session()?, path: path_of(&raw["path"])?, text: bounded(&raw["text"], MAX_SESSION_FILE)?, version: matching(&raw["version"], is_version)? }
        }
        "fileAction" => M::FileAction { session_id: session()?, action: file_action(&raw["action"])? },
        "tune" => {
            if ["model", "effort", "ultracode", "fastMode", "permissionMode", "options"].iter().all(|key| raw.get(key).is_none()) {
                return None;
            }
            let change = TuneChange {
                model: optional(raw, "model", model)?,
                effort: optional(raw, "effort", |value| if value == "" { Some(OrEmpty(None)) } else { effort(value).map(|effort| OrEmpty(Some(effort))) })?,
                ultracode: optional(raw, "ultracode", Value::as_bool)?,
                fast_mode: optional(raw, "fastMode", Value::as_bool)?,
                permission_mode: optional(raw, "permissionMode", permission_mode)?,
                options: match choice_changes(raw.get("options")) {
                    Some(changes) => Some(changes?),
                    None => None,
                },
            };
            M::Tune { session_id: session()?, change }
        }
        "remoteControl" => M::RemoteControl { session_id: session()?, enabled: raw["enabled"].as_bool()? },
        "openTerminal" => M::OpenTerminal { session_id: optional(raw, "sessionId", identifier)? },
        "shell" => M::Shell { session_id: session()?, command: trimmed(&raw["command"], 10_000)? },
        "stopShell" => M::StopShell { session_id: session()?, shell_id: filled(&raw["shellId"], 100)? },
        "stopTask" => M::StopTask { session_id: session()?, task_id: filled(&raw["taskId"], 100)? },
        "stopWorker" => M::StopWorker { session_id: session()?, worker_id: filled(&raw["workerId"], 100)? },
        "inspect" => M::Inspect { session_id: session()?, view: word::<InspectView>(&raw["view"], &["mcp", "context", "usage"])? },
        "mcpAction" => M::McpAction {
            session_id: session()?,
            server: filled(&raw["server"], 200)?,
            action: word::<McpAction>(&raw["action"], &["reconnect", "enable", "disable", "authenticate"])?,
        },
        "conversations" => M::Conversations { cwd: filled(&raw["cwd"], 4096)?, query: filled(&raw["query"], 200), machine: machine()?, everywhere: raw["everywhere"] == true },
        "saveAgent" => M::SaveAgent { agent: parse_agent(&raw["agent"])? },
        "removeAgent" => M::RemoveAgent { id: matching(&raw["id"], is_agent_id)? },
        "resetAgent" => M::ResetAgent { id: matching(&raw["id"], is_agent_id)? },
        "notes" => M::Notes,
        "readNote" => M::ReadNote { name: matching(&raw["name"], is_note_name)? },
        "writeNote" => {
            let version = raw.get("version")?;
            M::WriteNote {
                name: matching(&raw["name"], is_note_name)?,
                text: bounded(&raw["text"], MAX_NOTE)?,
                version: if version.is_null() { None } else { Some(matching(version, is_version)?) },
            }
        }
        "renameNote" => {
            let (name, new_name) = (matching(&raw["name"], is_note_name)?, matching(&raw["newName"], is_note_name)?);
            if name == new_name {
                return None;
            }
            M::RenameNote { name, new_name }
        }
        "deleteNote" => M::DeleteNote { name: matching(&raw["name"], is_note_name)? },
        "searchNotes" => M::SearchNotes { query: bounded(&raw["query"], MAX_NOTE_QUERY)? },
        "automatonLog" => M::AutomatonLog { run_id: matching(&raw["runId"], is_run_id)? },
        "saveTrigger" => M::SaveTrigger {
            id: optional(raw, "id", |id| matching(id, is_trigger_id))?,
            // the page checks the same rules first and says what does not fit
            trigger: Box::new(parse_trigger_input(&raw["trigger"], &default_trigger()).ok()?),
        },
        "deleteTrigger" => M::DeleteTrigger { id: trigger()? },
        "restoreTrigger" => M::RestoreTrigger { id: trigger()?, at: Num(raw["at"].as_f64()?) },
        "saveTeam" => M::SaveTeam { id: optional(raw, "id", |id| matching(id, is_team_id))?, team: Box::new(parse_team_input(&raw["team"]).ok()?) },
        "deleteTeam" => M::DeleteTeam { id: team()? },
        "launchTeam" => M::LaunchTeam {
            id: team()?,
            task: head(raw["task"].as_str()?, MAX_TEAM_TASK),
            account: matching(&raw["account"], |account| account.is_empty() || account == "main" || is_account_id(account)),
        },
        "approveTeamMember" => M::ApproveTeamMember {
            run_id: run()?,
            member_id: member()?,
            go: (raw["go"] == false).then_some(false),
            words: raw["words"].as_str().map(|words| head(text::trim(words), MAX_TEAM_TASK)).filter(|words| !words.is_empty()),
        },
        "sendBackTeamMember" => M::SendBackTeamMember { run_id: run()?, member_id: member()?, note: head(raw["note"].as_str()?, MAX_TEAM_TASK) },
        "teamSay" => {
            let (said, images, files) = (raw["text"].as_str()?, images(raw.get("images"))?, files(raw.get("files"))?);
            // words, or else something attached
            if text::trim(said).is_empty() && images.is_none() && files.is_none() {
                return None;
            }
            M::TeamSay { run_id: run()?, text: head(said, MAX_TEAM_TASK), images, files }
        }
        "forgetTeamRun" => M::ForgetTeamRun { run_id: run()? },
        "tagTeamRun" => M::TagTeamRun { run_id: run()?, tags: raw["tags"].is_array().then(|| stored_tags(raw))? },
        "renameTeamRun" => M::RenameTeamRun { run_id: run()?, name: trimmed(&raw["name"], 60)? },
        "teamSecrets" => M::TeamSecrets { run_id: run()?, entries: list_of(&raw["entries"], MAX_SECRETS, secret_entry).filter(|entries| !entries.is_empty())? },
        "teamAccount" => M::TeamAccount { run_id: run()?, account: matching(&raw["account"], is_account_id)? },
        "stopTeamRun" => M::StopTeamRun { run_id: run()? },
        "haltTeamRun" => M::HaltTeamRun { run_id: run()? },
        "continueTeamRun" => M::ContinueTeamRun { run_id: run()? },
        "reopenTeamRun" => M::ReopenTeamRun { run_id: run()? },
        "relaunchTeamMember" => M::RelaunchTeamMember { run_id: run()?, member_id: member()? },
        "skipTeamMember" => M::SkipTeamMember { run_id: run()?, member_id: member()? },
        "triggerKeys" => M::TriggerKeys { id: trigger()?, entries: list_of(&raw["entries"], MAX_SECRETS, secret_entry).filter(|entries| !entries.is_empty())? },
        "saveMessenger" => {
            let id = optional(raw, "id", |id| matching(id, is_messenger_id))?;
            let messenger = parse_messenger_input(&raw["messenger"], id.is_none()).ok()?;
            M::SaveMessenger { id, messenger }
        }
        "testMessenger" => M::TestMessenger { id: matching(&raw["id"], is_messenger_id)? },
        "relinkMessenger" => M::RelinkMessenger { id: matching(&raw["id"], is_messenger_id)? },
        "deleteMessenger" => M::DeleteMessenger { id: matching(&raw["id"], is_messenger_id)? },
        "saveKey" => M::SaveKey { name: matching(&raw["name"], is_secret_name)?, value: key_value(&raw["value"])?, scope: vault_scope(&raw["scope"])? },
        "replaceKey" => M::ReplaceKey { id: matching(&raw["id"], is_key_id)?, value: key_value(&raw["value"])? },
        "memory" => M::Memory { project: optional(raw, "project", |project| filled(project, 4096))? },
        "memoryNote" => M::MemoryNote { project: filled(&raw["project"], 4096)?, name: matching(&raw["name"], is_note_file)? },
        "saveMemoryNote" => {
            M::SaveMemoryNote { project: filled(&raw["project"], 4096)?, name: matching(&raw["name"], is_note_file)?, text: trimmed(&raw["text"], MAX_MEMORY_NOTE as usize)? }
        }
        "deleteMemoryNote" => M::DeleteMemoryNote { project: filled(&raw["project"], 4096)?, name: matching(&raw["name"], is_note_file)? },
        "deleteKey" => M::DeleteKey { id: matching(&raw["id"], is_key_id)? },
        "forgetTriggerKey" => M::ForgetTriggerKey { id: trigger()?, name: matching(&raw["name"], is_secret_name)? },
        "runTrigger" => M::RunTrigger { id: trigger()?, test: (raw["test"] == true).then_some(true), body: raw["body"].as_str().map(|body| head(body, MAX_HOOK_BODY)) },
        "cancelTriggerRun" => M::CancelTriggerRun { id: trigger()? },
        "agentRoles" => M::AgentRoles { cwd: filled(&raw["cwd"], 1000)? },
        "externalMcp" => M::ExternalMcp { enabled: raw["enabled"].as_bool()? },
        "createMod" => M::CreateMod { text: trimmed(&raw["text"], MAX_MOD_REQUEST)?, background: raw["background"] == true, banner: raw["banner"] == true },
        "changeMod" => M::ChangeMod { id: mod_id()?, text: trimmed(&raw["text"], MAX_MOD_REQUEST)? },
        "deleteMod" => M::DeleteMod { id: mod_id()? },
        "modSeen" => M::ModSeen { id: mod_id()? },
        "modEnv" => M::ModEnv { id: mod_id()? },
        "modStoreGet" => M::ModStoreGet { id: mod_id()?, name: matching(&raw["name"], is_mod_store_name)? },
        "modStoreSet" => {
            let value = raw.get("value").filter(|value| text::len(&json::stringify(value)) <= MAX_MOD_STORE)?;
            M::ModStoreSet { id: mod_id()?, name: matching(&raw["name"], is_mod_store_name)?, value: value.clone() }
        }
        "configureMod" => M::ConfigureMod { id: mod_id()?, settings: mod_settings(&raw["settings"])? },
        "search" => M::Search { id: Num(whole(&raw["id"])?), query: bounded(&raw["query"], MAX_QUERY)? },
        "costs" => M::Costs { fresh: (raw["fresh"] == true).then_some(true) },
        "browser" => M::Browser { session_id: session()?, lane: lane(&raw["lane"]), action: browser_action(&raw["action"])? },
        "browserInput" => M::BrowserInput { session_id: session()?, lane: lane(&raw["lane"]), input: browser_input(&raw["input"])? },
        "pointElement" => {
            let [x, y] = ["x", "y"].map(|side| raw[side].as_f64().filter(|at| (0.0..=1.0).contains(at)).map(Num));
            M::PointElement { session_id: session()?, lane: lane(&raw["lane"]), x: x?, y: y?, pick: raw["pick"].as_bool()? }
        }
        "computer" => M::Computer {
            session_id: session()?,
            action: word::<ComputerCommand>(&raw["action"], &["on", "off", "install", "check", "askScreen", "askAccessibility", "openScreen", "openAccessibility"])?,
        },
        "computerAnswer" => M::ComputerAnswer {
            session_id: session()?,
            card_id: identifier(&raw["cardId"])?,
            answer: word::<ComputerAnswer>(&raw["answer"], &["allow", "always", "session", "refuse"])?,
        },
        "computerStop" => M::ComputerStop { session_id: session()? },
        "deviceOffer" => M::DeviceOffer { via: word::<DeviceVia>(&raw["via"], &["tailscale"])?, kind: word::<DeviceKind>(&raw["kind"], &["mobile", "computer"])? },
        "deviceOfferCancel" => M::DeviceOfferCancel,
        "deviceRevokeAll" => M::DeviceRevokeAll,
        "accessRetry" => M::AccessRetry,
        "unlinkMe" => M::UnlinkMe,
        "deviceDecide" => M::DeviceDecide { request_id: matching(&raw["requestId"], |id| is_drawn(id, 43))?, allow: raw["allow"].as_bool()? },
        "deviceRename" => M::DeviceRename { id: matching(&raw["id"], |id| is_drawn(id, 12))?, name: device_name(&raw["name"])? },
        "deviceRevoke" => M::DeviceRevoke { id: matching(&raw["id"], |id| is_drawn(id, 12))? },
        "machineLink" => M::MachineLink { address: filled(&raw["address"], MAX_LINK)?.into() },
        "machineLinkCancel" => M::MachineLinkCancel,
        "machineRename" => M::MachineRename { id: matching(&raw["id"], is_machine_id)?, name: device_name(&raw["name"])? },
        "machineRemove" => M::MachineRemove { id: matching(&raw["id"], is_machine_id)? },
        "machineRetry" => M::MachineRetry { id: matching(&raw["id"], is_machine_id)? },
        "terminalOpen" => {
            let (cols, rows) = terminal_size(raw)?;
            let run = match &raw["run"] {
                Value::Null => None,
                run => Some(ProjectCommand { name: trimmed(&run["name"], MAX_COMMAND_NAME)?, command: trimmed(&run["command"], MAX_SCRIPT_COMMAND)? }),
            };
            M::TerminalOpen { session_id: session()?, cols, rows, request_id: identifier(&raw["requestId"])?, run }
        }
        "projectCommands" => M::ProjectCommands { session_id: session()? },
        "stopServer" => M::StopServer { session_id: session()?, port: raw["port"].as_u64().filter(|port| (1..=65_535).contains(port)).map(|port| Num(port as f64))? },
        "terminalResize" => {
            let (cols, rows) = terminal_size(raw)?;
            M::TerminalResize { terminal_id: terminal()?, cols, rows }
        }
        "terminalAttach" => M::TerminalAttach { terminal_id: terminal()? },
        "terminalDetach" => M::TerminalDetach { terminal_id: terminal()? },
        "terminalClose" => M::TerminalClose { terminal_id: terminal()? },
        "terminalInput" => M::TerminalInput { terminal_id: terminal()?, data: filled(&raw["data"], MAX_TERMINAL_INPUT)? },
        _ => return None,
    })
}
