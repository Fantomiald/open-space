//! The command line of a session's `claude`, and what it is launched with.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::{Value, json};
use shared::accounts::browser::SHARED_SERVER;
use shared::automation::triggers::{ALL_PLUGINS, ALWAYS_ASKED_TOOLS, MCP_SERVER_NAME, no_restrict};
use shared::types::{AddedAgent, ClaudeSettings, Effort, PermissionMode, TriggerRestrict, WorkerCli, WorktreeInfo};

use crate::base::environment::Environment;
use crate::base::json::{self, Json};
use crate::files::guard::hidden::hidden_rules;

use super::{Identity, Ways, identity_prompt, user_plugins};

/// A session that runs on an ACP agent instead of claude: which one, and its own conversation.
#[derive(Clone)]
pub struct AcpLaunch {
    pub provider: WorkerCli,
    pub conversation: Option<String>,
    /// that conversation is another session's: it goes on in a copy of it
    pub fork: bool,
    pub on_conversation: Rc<dyn Fn(String)>,
    pub history: Option<Rc<dyn Fn() -> String>>,
}

#[derive(Clone)]
pub struct LaunchOptions {
    pub cwd: String,
    pub acp: Option<AcpLaunch>,
    /// Claude Code session id: created with --session-id, reopened with --resume
    pub session_id: String,
    pub resume: bool,
    /// "" is Claude Code's own
    pub model: String,
    pub effort: Option<Effort>,
    pub ultracode: bool,
    /// fast mode, as a flag setting: in claude -p it is also its opt-in (else fast_mode_disabled_reason "sdk_opt_in_required", 2.1.323)
    pub fast_mode: bool,
    pub permission_mode: PermissionMode,
    /// the session's name, given to Claude when the conversation starts, with the user's name and their note (Preferences)
    pub name: String,
    pub user: String,
    pub note: String,
    pub ways: Option<Ways>,
    /// without the folder's own settings (see trust)
    pub untrusted: bool,
    /// the Claude Code settings the user chose for Snowkite's sessions
    pub settings: Option<ClaudeSettings>,
    /// a duplicate's first launch: the conversation it goes on from, copied under `session_id`
    pub fork_of: Option<String>,
    /// with `fork_of`: the message it stops at, what follows left out
    pub fork_at: Option<String>,
    /// folders the session may read besides its own (--add-dir): where the files the user sends are kept
    pub add_dirs: Vec<String>,
    /// its Playwright server, pointed at the browser Snowkite shows
    pub mcp_config: Option<String>,
    /// its sub-agents with a browser of their own
    pub agents: Option<String>,
    /// the open-space MCP server, a second --mcp-config apart from the browser's
    pub open_space_mcp: Option<String>,
    /// the tools Snowkite is signed in to (tools/relay.rs), a third one
    pub tools_mcp: Option<String>,
    /// the MCP servers its account does not see, denied with those of `restrict`
    pub hidden_servers: Vec<String>,
    /// a push from its shell asks the user first (Session::hold_pushes)
    pub hold_pushes: bool,
    /// the role of Claude Code it runs as (.claude/agents/<role>.md), --agent
    pub agent: Option<String>,
    /// a trigger's run: told to name itself and to say when it is done
    pub run: bool,
    /// a trigger's run: the trigger's name, which its identity gives instead of the run's numbered session name, so every
    /// run of the trigger starts with the same system prompt and reuses its prompt cache
    pub run_of: Option<String>,
    /// permission rules it uses without asking (a trigger's), --allowedTools
    pub allowed_tools: Vec<String>,
    pub always_allowed: Vec<String>,
    /// what it starts without (a trigger's), merged into --settings
    pub restrict: Option<TriggerRestrict>,
    /// the user's home, whose settings say which plugins a restriction's ALL_PLUGINS turns off; None is theirs
    pub home: Option<PathBuf>,
    /// files it may not read nor change (Snowkite's keys), --disallowedTools
    pub hidden: Vec<String>,
    /// the user's own Chrome through the Claude in Chrome extension, for their accounts
    pub chrome: bool,
    /// a prompt_suggestion message after each turn Claude Code predicts the next message for
    pub prompt_suggestions: bool,
    /// where its memory really is, on an account whose folder only links to it (`linked_memory`)
    pub memory: Option<PathBuf>,
    /// the rules the user wrote for the other agents, told to a new conversation
    pub shared_rules: String,
    /// variables of this session only, on top of the shared environment (os-secret's address)
    pub env: Environment,
    /// it works on a branch of its own, in a worktree: its conversation is told so when it starts
    pub worktree: Option<WorktreeInfo>,
    /// the Codex and Gemini workers it may delegate to with the open-space tools
    pub workers: Vec<WorkerCli>,
    pub image_workers: Vec<WorkerCli>,
    /// the agents the user added, whose names the workers are called by
    pub added_agents: Vec<AddedAgent>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            cwd: String::new(),
            acp: None,
            session_id: String::new(),
            resume: false,
            model: String::new(),
            effort: None,
            ultracode: false,
            fast_mode: false,
            permission_mode: PermissionMode::Auto,
            name: String::new(),
            user: String::new(),
            note: String::new(),
            ways: None,
            untrusted: false,
            settings: None,
            fork_of: None,
            fork_at: None,
            add_dirs: Vec::new(),
            mcp_config: None,
            agents: None,
            open_space_mcp: None,
            tools_mcp: None,
            hold_pushes: false,
            hidden_servers: Vec::new(),
            agent: None,
            run: false,
            run_of: None,
            allowed_tools: Vec::new(),
            always_allowed: Vec::new(),
            restrict: None,
            home: None,
            hidden: Vec::new(),
            chrome: false,
            prompt_suggestions: false,
            memory: None,
            shared_rules: String::new(),
            env: Environment::new(),
            worktree: None,
            workers: Vec::new(),
            image_workers: Vec::new(),
            added_agents: Vec::new(),
        }
    }
}

/// What a session's shell could send to GitHub by itself: asked first while a fix waits for the user (git/changes/pilot.rs).
const PUSHES: [&str; 6] = ["Bash(git push)", "Bash(git push *)", "Bash(git -C * push *)", "Bash(gh pr merge *)", "Bash(gh pr comment *)", "Bash(gh pr review *)"];

/// The tools that always wait for the user's yes, then those that do for now.
pub fn asked_tools(hold_pushes: bool) -> Vec<&'static str> {
    let held: &[&str] = if hold_pushes { &PUSHES } else { &[] };
    ALWAYS_ASKED_TOOLS.iter().chain(held).copied().collect()
}

/// Every session with Snowkite's server is asked to say what it leaves pending at the end of a turn, and to link the pull
/// requests it opens: never a permission prompt for that.
pub fn session_tools() -> Vec<String> {
    let tools = [
        "pull_request_points",
        "review_points",
        "read_memory",
        "save_memory",
        "set_pending",
        "show_result",
        "tag_session",
        "move_to_section",
        "list_section",
        "link_pull_request",
        "watch_pull_request",
        "unwatch_pull_request",
    ];
    let own = tools.iter().map(|tool| format!("mcp__{MCP_SERVER_NAME}__{tool}"));
    own.chain(["Bash(os-secret ask *)".to_owned(), "Bash(os-secret list)".to_owned()]).collect()
}

/// What a trigger's run does to its own session without asking: name itself, say it is done, and the above.
pub fn run_tools() -> Vec<String> {
    let own = ["rename_session", "finish_run"].iter().map(|tool| format!("mcp__{MCP_SERVER_NAME}__{tool}"));
    own.chain(session_tools()).collect()
}

/// The command line.
pub fn build_claude_args(options: &LaunchOptions) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut push = |words: &[&str]| args.extend(words.iter().map(|word| (*word).to_owned()));
    push(&["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--forward-subagent-text"]);
    push(&["--permission-prompt-tool", "stdio", "--permission-mode", options.permission_mode.as_str()]);
    // a duplicate copies the conversation it comes from under its own id (checked with 2.1.305: --resume then knows it)
    match options.fork_of.as_deref().filter(|id| !id.is_empty()) {
        Some(from) => {
            push(&["--resume", from, "--fork-session", "--session-id", &options.session_id]);
            if let Some(at) = options.fork_at.as_deref().filter(|at| !at.is_empty()) {
                push(&["--resume-session-at", at]);
            }
        }
        None => push(&[if options.resume { "--resume" } else { "--session-id" }, &options.session_id]),
    }
    push(&["--name", &options.name]);
    if !options.model.is_empty() {
        push(&["--model", &options.model]);
    }
    if let Some(effort) = &options.effort {
        push(&["--effort", effort.as_str()]);
    }
    let open_space = given(&options.open_space_mcp);
    let mcp_configs: Vec<&str> = [given(&options.mcp_config), open_space, given(&options.tools_mcp)].into_iter().flatten().collect();
    let settings = settings_argument(options, &mcp_configs);
    if !settings.is_empty() {
        push(&["--settings", &json::stringify(&settings)]);
    }
    for directory in &options.add_dirs {
        push(&["--add-dir", directory]);
    }
    // a server of the same name in the user's settings gives way to this one (checked with 2.1.306)
    // --mcp-config takes several configurations after it
    if !mcp_configs.is_empty() {
        push(&["--mcp-config"]);
        push(&mcp_configs);
    }
    if let Some(agent) = given(&options.agent) {
        push(&["--agent", agent]);
    }
    // a run names itself and says it is done without asking (st().prompt.run)
    let mut allowed = options.allowed_tools.clone();
    if options.run {
        allowed.extend(run_tools());
    } else if open_space.is_some() {
        allowed.extend(session_tools());
    }
    if !allowed.is_empty() {
        push(&["--allowedTools", &allowed.join(",")]);
    }
    // one flag for the files it may not touch and the built-in tools it starts without
    let mut denied = hidden_rules(&options.hidden);
    denied.extend(options.restrict.iter().flat_map(|restrict| restrict.tools.iter().cloned()));
    if !denied.is_empty() {
        push(&["--disallowedTools", &denied.join(",")]);
    }
    if let Some(agents) = given(&options.agents) {
        push(&["--agents", agents]);
    }
    if options.chrome {
        push(&["--chrome"]);
    }
    if options.prompt_suggestions {
        push(&["--prompt-suggestions"]);
    }
    // the user's own settings only: none of the folder's hooks nor MCP servers (see trust)
    if options.untrusted {
        push(&["--setting-sources", "user"]);
    }
    if !options.resume && given(&options.fork_of).is_none() {
        let pending = open_space.is_some();
        let prompt = identity_prompt(&Identity {
            name: options.run_of.as_deref().unwrap_or(&options.name),
            user: &options.user,
            note: &options.note,
            worktree: options.worktree.as_ref(),
            browser: given(&options.mcp_config).is_some(),
            shared: has_shared_browser(given(&options.mcp_config)),
            chrome: options.chrome,
            run: options.run,
            pending,
            workers: if pending { &options.workers } else { &[] },
            ways: options.ways.as_ref(),
            rules: &options.shared_rules,
            image_workers: if pending { &options.image_workers } else { &[] },
            added_agents: &options.added_agents,
        });
        push(&["--append-system-prompt", &prompt]);
    }
    args
}

/// What a trigger's restrictions add to a session's --settings.
pub fn restriction_settings(restrict: &TriggerRestrict, home: Option<&Path>, kept: &HashSet<String>) -> Json {
    let mut plugins: Vec<String> = Vec::new();
    for plugin in &restrict.plugins {
        let named = if plugin == ALL_PLUGINS { user_plugins(home) } else { vec![plugin.clone()] };
        for name in named {
            if !plugins.contains(&name) {
                plugins.push(name);
            }
        }
    }
    let servers: Vec<Value> = restrict.mcp_servers.iter().filter(|name| !kept.contains(*name)).map(|name| json!({ "serverName": name })).collect();
    let mut settings = Json::new();
    let mut set = |key: &str, value: Value| settings.insert(key.to_owned(), value);
    if !plugins.is_empty() {
        set("enabledPlugins", Value::Object(plugins.into_iter().map(|plugin| (plugin, Value::Bool(false))).collect()));
    }
    if !servers.is_empty() {
        set("deniedMcpServers", Value::Array(servers));
    }
    if !restrict.claude_md.is_empty() {
        set("claudeMdExcludes", json!(restrict.claude_md));
    }
    if !restrict.skills.is_empty() {
        set("skillOverrides", Value::Object(restrict.skills.iter().map(|skill| (skill.clone(), json!("off"))).collect()));
    }
    if restrict.auto_memory_off {
        set("autoMemoryEnabled", Value::Bool(false));
    }
    settings
}

/// A trigger's restrictions, or none, with the servers its account does not see.
fn without_servers(restrict: Option<&TriggerRestrict>, servers: &[String]) -> Option<TriggerRestrict> {
    if servers.is_empty() {
        return restrict.cloned();
    }
    let mut restrict = restrict.cloned().unwrap_or_else(no_restrict);
    for server in servers {
        if !restrict.mcp_servers.contains(server) {
            restrict.mcp_servers.push(server.clone());
        }
    }
    Some(restrict)
}

/// An option that is there and says something, as JavaScript took a string for a yes.
fn given(option: &Option<String>) -> Option<&str> {
    option.as_deref().filter(|text| !text.is_empty())
}

/// What --settings holds: the user's choices, what a trigger turns off, the rules that always ask, and the two switches of
/// the session.
fn settings_argument(options: &LaunchOptions, mcp_configs: &[&str]) -> Json {
    let mut settings = match options.settings.as_ref().and_then(|settings| serde_json::to_value(settings).ok()) {
        Some(Value::Object(settings)) => settings,
        _ => Json::new(),
    };
    if let Some(restrict) = without_servers(options.restrict.as_ref(), &options.hidden_servers) {
        // a server the session is given under a name keeps it: a tool of Snowkite's takes the place of Claude Code's own
        settings.extend(restriction_settings(&restrict, options.home.as_deref(), &config_servers(mcp_configs)));
    }
    // ultracode is a settings key of its own, so that it holds at any effort (`--effort ultracode` would replace the level)
    // switch_browser and keep_signed_in always wait for the user's yes, whatever the mode or the rules that allow it: an ask
    // rule wins over both (checked with 2.1.325, in auto mode and with the tool in --allowedTools), and the yes can come from
    // Telegram or Remote Control, since it is a permission of Claude Code's
    let mut permissions = Json::new();
    if given(&options.open_space_mcp).is_some() || options.hold_pushes {
        permissions.insert("ask".to_owned(), json!(asked_tools(options.hold_pushes)));
    }
    if !options.always_allowed.is_empty() {
        permissions.insert("allow".to_owned(), json!(options.always_allowed));
    }
    if !permissions.is_empty() {
        settings.insert("permissions".to_owned(), Value::Object(permissions));
    }
    if let Some(memory) = &options.memory {
        settings.insert("autoMemoryDirectory".to_owned(), json!(memory));
    }
    if options.ultracode {
        settings.insert("ultracode".to_owned(), Value::Bool(true));
    }
    if options.fast_mode {
        settings.insert("fastMode".to_owned(), Value::Bool(true));
    }
    settings
}

/// The `mcpServers` of a --mcp-config configuration (JSON text), empty when it is none.
fn servers_of(config: &str) -> Json {
    let config = json::parse(config).unwrap_or_default();
    json::as_json(&config["mcpServers"]).clone()
}

/// The servers named in --mcp-config configurations.
fn config_servers(configs: &[&str]) -> HashSet<String> {
    configs.iter().flat_map(|config| servers_of(config).keys().cloned().collect::<Vec<_>>()).collect()
}

/// Whether a session's --mcp-config gives it the shared browser.
fn has_shared_browser(mcp_config: Option<&str>) -> bool {
    mcp_config.is_some_and(|config| servers_of(config).contains_key(SHARED_SERVER))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    fn base() -> LaunchOptions {
        LaunchOptions { session_id: ID.into(), name: "Iris".into(), ..Default::default() }
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    /// what follows `flag`
    fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
        &args[args.iter().position(|arg| arg == flag).unwrap_or_else(|| panic!("no {flag} in {args:?}")) + 1]
    }

    fn has(args: &[String], flag: &str) -> bool {
        args.iter().any(|arg| arg == flag)
    }

    fn settings_of(args: &[String]) -> Value {
        serde_json::from_str(after(args, "--settings")).unwrap()
    }

    /// names the real folder of a linked memory, and says nothing of the others
    #[test]
    fn names_the_real_folder_of_a_linked_memory() {
        let memory = "/home/me/.claude/projects/-work-app/memory";
        let args = build_claude_args(&LaunchOptions { memory: Some(memory.into()), ..base() });
        assert_eq!(settings_of(&args), json!({ "autoMemoryDirectory": memory }));
        assert!(!has(&build_claude_args(&base()), "--settings"));
    }

    #[test]
    fn gives_what_was_always_allowed_beside_what_always_asks() {
        let rules = words(&["Bash(npm test *)"]);
        let alone = build_claude_args(&LaunchOptions { always_allowed: rules.clone(), ..base() });
        assert_eq!(settings_of(&alone), json!({ "permissions": { "allow": rules } }));
        let both = settings_of(&build_claude_args(&LaunchOptions { always_allowed: rules.clone(), hold_pushes: true, open_space_mcp: Some("{}".to_owned()), ..base() }));
        assert_eq!(both["permissions"]["allow"], json!(rules));
        assert!(both["permissions"]["ask"].as_array().is_some_and(|ask| !ask.is_empty()));
    }

    /// the servers its account does not see join those of the trigger, and never the session's own
    #[test]
    fn denies_the_servers_its_account_does_not_see_beside_those_of_the_trigger() {
        let open_space = Some(r#"{"mcpServers":{"open-space":{}}}"#.to_owned());
        let denied = |options: LaunchOptions| {
            let args = build_claude_args(&LaunchOptions { open_space_mcp: open_space.clone(), ..options });
            settings_of(&args).get("deniedMcpServers").cloned()
        };
        let hidden = |names: &[&str]| LaunchOptions { hidden_servers: words(names), ..base() };
        assert_eq!(denied(hidden(&["linear", "open-space"])), Some(json!([{ "serverName": "linear" }])));
        let restrict = Some(TriggerRestrict { mcp_servers: words(&["github", "linear"]), ..no_restrict() });
        let both = denied(LaunchOptions { restrict, ..hidden(&["linear", "notion"]) });
        assert_eq!(both, Some(json!([{ "serverName": "github" }, { "serverName": "linear" }, { "serverName": "notion" }])));
        assert_eq!(denied(hidden(&[])), None, "nothing hidden, nothing denied");
    }

    /// the tools Snowkite is signed in to come in a configuration of their own, after the others
    #[test]
    fn gives_the_tools_snowkite_is_signed_in_to_in_a_third_configuration() {
        let tools = r#"{"mcpServers":{"linear":{"type":"http","url":"http://127.0.0.1:1/relay/s/c/k"}}}"#;
        let options = LaunchOptions {
            mcp_config: Some("{}".to_owned()),
            open_space_mcp: Some("{}".to_owned()),
            tools_mcp: Some(tools.to_owned()),
            hidden_servers: words(&["linear"]),
            ..base()
        };
        let args = build_claude_args(&options);
        let at = args.iter().position(|arg| arg == "--mcp-config").unwrap();
        assert_eq!(args[at + 1..at + 4], ["{}".to_owned(), "{}".to_owned(), tools.to_owned()]);
        assert_eq!(settings_of(&args).get("deniedMcpServers"), None, "a server of the same name here is Snowkite's own");
    }

    fn told(name: &str) -> Identity<'_> {
        Identity { name, ..Default::default() }
    }

    /// gives every run of a trigger the same system prompt: its identity names the trigger, not the numbered run
    #[test]
    fn every_run_of_a_trigger_has_the_same_prompt() {
        let run = |name: &str| build_claude_args(&LaunchOptions { name: name.into(), run: true, run_of: Some("Chiffres".into()), ..base() });
        let prompt = |name| after(&run(name), "--append-system-prompt").to_owned();
        assert_eq!(prompt("Chiffres 12"), prompt("Chiffres 13"), "two runs share the prompt, so the second reuses the cache of the first");
        assert_eq!(prompt("Chiffres 12"), identity_prompt(&Identity { run: true, ..told("Chiffres") }));
        assert_eq!(after(&run("Chiffres 12"), "--name"), "Chiffres 12", "the session keeps its own name");
    }

    /// starts a new session with --session-id, asking for permissions through stdio
    #[test]
    fn starts_a_new_session() {
        let prompt = identity_prompt(&told("Iris"));
        assert_eq!(
            build_claude_args(&base()),
            words(&[
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--forward-subagent-text",
                "--permission-prompt-tool",
                "stdio",
                "--permission-mode",
                "auto",
                "--session-id",
                ID,
                "--name",
                "Iris",
                "--append-system-prompt",
                &prompt
            ])
        );
        assert!(prompt.contains("« Iris »"));
        assert!(!prompt.contains("finish_run"));
        let run = identity_prompt(&Identity { run: true, ..told("Iris") });
        assert!(run.find("rename_session").unwrap() < run.find("finish_run").unwrap(), "a trigger's run names itself and says when it is done");
        assert!(!prompt.contains("set_pending"));
        assert!(identity_prompt(&Identity { pending: true, ..told("Iris") }).contains("set_pending"), "a session with the open-space tools says what is left pending");
        let workers = words(&["codex", "gemini"]);
        let chef = identity_prompt(&Identity { pending: true, workers: &workers, ..told("Iris") });
        assert!(chef.contains("delegate") && chef.contains("Codex") && chef.contains("Gemini"), "{chef}");
        assert!(!identity_prompt(&Identity { pending: true, ..told("Iris") }).contains("delegate"), "no worker, no word of them");
        let with_tools = build_claude_args(&LaunchOptions { open_space_mcp: Some("{}".into()), ..base() });
        assert!(after(&with_tools, "--append-system-prompt").contains("set_pending"));
        let appended = after(&with_tools, "--append-system-prompt");
        assert!(appended.contains("create_mod") && appended.contains("plugin-authoring"), "a mod asked for here is one of Snowkite's: {appended}");
        assert!(!prompt.contains("create_mod"));
        assert!(prompt.contains("sois concis"));
        let noted = identity_prompt(&Identity { user: "Max", note: "tutoie-moi", ..told("Iris") });
        assert!(noted.contains("Snowkite de Max") && noted.ends_with("Ce que Max demande à tous ses agents: tutoie-moi"), "{noted}");
        assert!(!identity_prompt(&Identity { user: "Max", ..told("Iris") }).contains("demande à tous"));
    }

    /// while a fix waits for the user, what its shell could send to GitHub asks first, with or without the open-space server
    #[test]
    fn asks_before_a_push_while_one_is_held() {
        let asked = |options| settings_of(&build_claude_args(&options))["permissions"]["ask"].clone();
        let held = asked(LaunchOptions { hold_pushes: true, ..base() });
        for rule in [
            "mcp__open-space__switch_browser",
            "Bash(git push)",
            "Bash(git push *)",
            "Bash(git -C * push *)",
            "Bash(gh pr merge *)",
            "Bash(gh pr comment *)",
            "Bash(gh pr review *)",
        ] {
            assert!(held.as_array().unwrap().iter().any(|each| each == rule), "{rule}: {held}");
        }
        let free = asked(LaunchOptions { open_space_mcp: Some("{}".into()), ..base() });
        assert!(!free.to_string().contains("git push"), "{free}");
    }

    /// gives the open-space MCP server after the browser's, and the role with --agent
    #[test]
    fn gives_the_servers_and_the_role() {
        let browser = json!({ "mcpServers": { "playwright": { "command": "npx" } } }).to_string();
        let open_space = json!({ "mcpServers": { "open-space": { "type": "http", "url": "http://127.0.0.1:1/mcp/s/k" } } }).to_string();
        let args =
            build_claude_args(&LaunchOptions { mcp_config: Some(browser.clone()), open_space_mcp: Some(open_space.clone()), agent: Some("security-reviewer".into()), ..base() });
        let at = args.iter().position(|arg| arg == "--mcp-config").unwrap();
        assert_eq!(args[at..at + 3], ["--mcp-config".to_owned(), browser, open_space.clone()]);
        assert_eq!(after(&args, "--agent"), "security-reviewer");
        let allowed = build_claude_args(&LaunchOptions { allowed_tools: words(&["Edit", "Bash(git push *)"]), ..base() });
        assert_eq!(after(&allowed, "--allowedTools"), "Edit,Bash(git push *)");
        let said = "mcp__open-space__pull_request_points,mcp__open-space__review_points,mcp__open-space__read_memory,mcp__open-space__save_memory,mcp__open-space__set_pending,mcp__open-space__show_result,mcp__open-space__tag_session,mcp__open-space__move_to_section,mcp__open-space__list_section,mcp__open-space__link_pull_request,mcp__open-space__watch_pull_request,mcp__open-space__unwatch_pull_request,Bash(os-secret ask *),Bash(os-secret list)";
        assert_eq!(after(&args, "--allowedTools"), said, "a session with the open-space server says what is left pending and links its PRs without a prompt");
        assert!(!has(&build_claude_args(&base()), "--allowedTools"));
        let run = build_claude_args(&LaunchOptions { allowed_tools: words(&["Edit"]), run: true, ..base() });
        assert_eq!(after(&run, "--allowedTools"), format!("Edit,mcp__open-space__rename_session,mcp__open-space__finish_run,{said}"));
        // the open-space server alone does not tell the session it has a browser
        let alone = build_claude_args(&LaunchOptions { open_space_mcp: Some(open_space), ..base() });
        assert_eq!(after(&alone, "--append-system-prompt"), identity_prompt(&Identity { pending: true, ..told("Iris") }));
        assert!(after(&alone, "--append-system-prompt").contains(crate::i18n::st().prompt.show_result));
        // switch_browser always waits for the user's yes, even in auto mode or allowed by the trigger
        assert_eq!(
            settings_of(&alone)["permissions"],
            json!({ "ask": ["mcp__open-space__switch_browser", "mcp__open-space__keep_signed_in", "mcp__open-space__with_approval", "mcp__open-space__use_mac_apps", "mcp__open-space__connect_tool"] })
        );
        assert!(!has(&build_claude_args(&base()), "--settings"), "no open-space server, no rule");
    }

    /// tells a session with the shared browser what it is for, and only then
    #[test]
    fn tells_of_the_shared_browser() {
        let with_shared = identity_prompt(&Identity { user: "Max", browser: true, shared: true, ..told("Iris") });
        assert!(with_shared.contains("shared-browser") && with_shared.contains("mot de passe"));
        assert!(!identity_prompt(&Identity { user: "Max", browser: true, ..told("Iris") }).contains("shared-browser"));
        let config = json!({ "mcpServers": { "playwright": { "command": "npx" }, "shared-browser": { "command": "npx" } } }).to_string();
        let args = build_claude_args(&LaunchOptions { session_id: "s1".into(), name: "Iris".into(), mcp_config: Some(config), ..Default::default() });
        assert!(after(&args, "--append-system-prompt").contains("shared-browser"));
        let untrusted = build_claude_args(&LaunchOptions { untrusted: true, ..base() });
        assert_eq!(after(&untrusted, "--setting-sources"), "user", "a folder not trusted: its settings stay out");
        let reading = build_claude_args(&LaunchOptions { add_dirs: words(&["/data/uploads"]), ..base() });
        assert_eq!(after(&reading, "--add-dir"), "/data/uploads", "the files the user sends are readable");
    }

    /// lets a session drive the user’s own Chrome through Claude in Chrome, and tells it what for
    #[test]
    fn lets_a_session_drive_chrome() {
        let args = build_claude_args(&LaunchOptions { chrome: true, ..base() });
        assert!(has(&args, "--chrome"));
        let prompt = after(&args, "--append-system-prompt");
        assert!(prompt.contains("claude-in-chrome") && prompt.contains("mot de passe") && !prompt.contains("shared-browser"), "{prompt}");
        assert!(!has(&build_claude_args(&base()), "--chrome"));
        assert!(!identity_prompt(&Identity { user: "Max", ..told("Iris") }).contains("claude-in-chrome"));
    }

    /// asks Claude Code for the next message it predicts, only when the user wants suggestions
    #[test]
    fn asks_for_suggestions_only_when_wanted() {
        assert!(has(&build_claude_args(&LaunchOptions { prompt_suggestions: true, ..base() }), "--prompt-suggestions"));
        assert!(!has(&build_claude_args(&base()), "--prompt-suggestions"));
    }

    /// passes the session permission mode
    #[test]
    fn passes_the_permission_mode() {
        let args = build_claude_args(&LaunchOptions { permission_mode: PermissionMode::Manual, ..base() });
        assert_eq!(after(&args, "--permission-mode"), "manual");
    }

    /// resumes with --resume, never both flags
    #[test]
    fn resumes_with_resume_alone() {
        let args = build_claude_args(&LaunchOptions { resume: true, ..base() });
        assert!(has(&args, "--resume") && !has(&args, "--session-id"));
        assert_eq!(after(&args, "--resume"), ID);
        // the name was recorded with the conversation; a resume keeps it as is
        assert!(!has(&args, "--append-system-prompt"));
        assert_eq!(after(&args, "--name"), "Iris", "other sessions still find it by its name");
    }

    /// adds the model only when asked, and never --tools, --restricted or the unsafe permission flags
    #[test]
    fn adds_the_model_only_when_asked() {
        assert!(!has(&build_claude_args(&base()), "--model"));
        let args = build_claude_args(&LaunchOptions { model: "haiku".into(), ..base() });
        assert_eq!(after(&args, "--model"), "haiku");
        for forbidden in ["--tools", "--restricted", "--dangerously-skip-permissions", "--allowedTools", "--permission-prompts"] {
            assert!(!has(&args, forbidden), "{forbidden}");
        }
    }

    /// passes the effort at launch
    #[test]
    fn passes_the_effort() {
        let args = build_claude_args(&LaunchOptions { resume: true, model: "opus".into(), effort: Some(Effort::High), ..base() });
        assert_eq!(after(&args, "--effort"), "high");
    }

    /// a fork from before a message stops at the answer before it
    #[test]
    fn stops_a_fork_at_the_message_it_goes_on_from() {
        let args = build_claude_args(&LaunchOptions { session_id: "copy".into(), fork_of: Some("original".into()), fork_at: Some("uuid-a".into()), ..base() });
        assert_eq!(after(&args, "--resume-session-at"), "uuid-a");
    }

    /// starts a duplicate as a fork of the conversation it comes from, under its own id
    #[test]
    fn starts_a_duplicate_as_a_fork() {
        let args = build_claude_args(&LaunchOptions { session_id: "copy".into(), fork_of: Some("original".into()), ..base() });
        let at = args.iter().position(|arg| arg == "--resume").unwrap();
        assert_eq!(args[at..at + 5], words(&["--resume", "original", "--fork-session", "--session-id", "copy"])[..]);
        assert!(!has(&args, "--append-system-prompt"), "the conversation has its prompt already; the new name is told in the next message");
    }

    fn chosen(value: Value) -> Option<ClaudeSettings> {
        Some(serde_json::from_value(value).unwrap())
    }

    /// hands the Claude Code settings chosen in Snowkite over as --settings, with ultracode
    #[test]
    fn hands_the_settings_over() {
        let args = build_claude_args(&LaunchOptions { ultracode: true, settings: chosen(json!({ "alwaysThinkingEnabled": false, "outputStyle": "Concis" })), ..base() });
        assert_eq!(settings_of(&args), json!({ "alwaysThinkingEnabled": false, "outputStyle": "Concis", "ultracode": true }));
        assert!(!has(&build_claude_args(&LaunchOptions { settings: chosen(json!({})), ..base() }), "--settings"), "nothing chosen: Claude Code’s own files");
    }

    /// passes fast mode as a setting: in claude -p, its own opt-in
    #[test]
    fn passes_fast_mode_as_a_setting() {
        let args = build_claude_args(&LaunchOptions { resume: true, model: "opus".into(), fast_mode: true, ultracode: true, ..base() });
        assert_eq!(settings_of(&args), json!({ "ultracode": true, "fastMode": true }));
    }

    /// passes ultracode as a setting, next to the effort
    #[test]
    fn passes_ultracode_next_to_the_effort() {
        let args = build_claude_args(&LaunchOptions { resume: true, model: "opus".into(), effort: Some(Effort::High), ultracode: true, ..base() });
        assert_eq!(after(&args, "--settings"), r#"{"ultracode":true}"#);
        assert!(has(&args, "--effort"));
        assert!(!has(&build_claude_args(&LaunchOptions { resume: true, model: "opus".into(), ..base() }), "--settings"));
    }

    #[test]
    fn keeps_files_closed_to_the_file_tools() {
        let args = build_claude_args(&LaunchOptions { hidden: words(&["/home/ada/.open-space/secret"]), ..base() });
        assert_eq!(after(&args, "--disallowedTools"), "Read(//home/ada/.open-space/secret),Edit(//home/ada/.open-space/secret)");
    }

    /// keeps the files closed and takes the excluded built-in tools away with one flag, there for either
    #[test]
    fn takes_excluded_tools_away_beside_the_closed_files() {
        let restrict = Some(TriggerRestrict { tools: words(&["Workflow", "CronCreate"]), ..no_restrict() });
        let hidden = words(&["/home/ada/.open-space/secret"]);
        let args = build_claude_args(&LaunchOptions { hidden, restrict: restrict.clone(), ..base() });
        assert_eq!(args.iter().filter(|arg| *arg == "--disallowedTools").count(), 1);
        assert_eq!(after(&args, "--disallowedTools"), "Read(//home/ada/.open-space/secret),Edit(//home/ada/.open-space/secret),Workflow,CronCreate");
        assert_eq!(after(&build_claude_args(&LaunchOptions { restrict, ..base() }), "--disallowedTools"), "Workflow,CronCreate");
        assert!(!has(&build_claude_args(&LaunchOptions { restrict: Some(no_restrict()), ..base() }), "--disallowedTools"));
    }

    #[test]
    fn gives_the_sub_agents() {
        assert_eq!(after(&build_claude_args(&LaunchOptions { agents: Some("{}".into()), ..base() }), "--agents"), "{}");
    }

    /// A home whose Claude Code settings turn two plugins on and one off.
    fn home() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join(".claude")).unwrap();
        let settings = json!({ "enabledPlugins": { "docs@market": true, "old@market": false, "review@market": true }, "model": "opus" });
        std::fs::write(home.path().join(".claude").join("settings.json"), settings.to_string()).unwrap();
        home
    }

    /// merges what they turn off into the --settings Snowkite already gives, keeping its keys
    #[test]
    fn merges_what_a_trigger_turns_off() {
        let home = home();
        let restrict = TriggerRestrict {
            plugins: words(&["*", "review@market", "extra@market"]),
            mcp_servers: words(&["github", "plugin:ecc:chrome-devtools"]),
            claude_md: words(&["/tmp/work/CLAUDE.md", "/tmp/notes/**"]),
            skills: words(&["deploy", "anthropic-skills:pdf"]),
            auto_memory_off: true,
            tools: Vec::new(),
        };
        let args = build_claude_args(&LaunchOptions {
            home: Some(home.path().into()),
            settings: chosen(json!({ "autoCompactEnabled": false })),
            fast_mode: true,
            open_space_mcp: Some(r#"{"mcpServers":{"open-space":{}}}"#.into()),
            restrict: Some(restrict),
            ..base()
        });
        assert_eq!(
            settings_of(&args),
            json!({
                "autoCompactEnabled": false,
                "enabledPlugins": { "docs@market": false, "review@market": false, "extra@market": false },
                "deniedMcpServers": [{ "serverName": "github" }, { "serverName": "plugin:ecc:chrome-devtools" }],
                "claudeMdExcludes": ["/tmp/work/CLAUDE.md", "/tmp/notes/**"],
                "skillOverrides": { "deploy": "off", "anthropic-skills:pdf": "off" },
                "autoMemoryEnabled": false,
                "permissions": { "ask": ["mcp__open-space__switch_browser", "mcp__open-space__keep_signed_in", "mcp__open-space__with_approval", "mcp__open-space__use_mac_apps", "mcp__open-space__connect_tool"] },
                "fastMode": true,
            })
        );
        assert_eq!(args.iter().filter(|arg| *arg == "--settings").count(), 1);
    }

    /// expands "*" to the plugins the home's settings turn on, and never turns one on
    #[test]
    fn expands_every_plugin() {
        let home = home();
        let nobody = home.path().join("nobody");
        let of = |plugins: &[&str], home: &Path| Value::Object(restriction_settings(&TriggerRestrict { plugins: words(plugins), ..no_restrict() }, Some(home), &HashSet::new()));
        assert_eq!(of(&["*"], home.path()), json!({ "enabledPlugins": { "docs@market": false, "review@market": false } }), "one already off is left alone");
        assert_eq!(of(&["*"], &nobody), json!({}), "no settings file: nothing to turn off");
        assert_eq!(of(&["solo@market"], &nobody), json!({ "enabledPlugins": { "solo@market": false } }), "named plugins need no file");
    }

    /// gives no --settings for nothing restricted, and never denies a server of the session's own --mcp-config
    #[test]
    fn never_denies_a_server_of_its_own() {
        let home = home();
        let launch = LaunchOptions { home: Some(home.path().into()), ..base() };
        assert!(!has(&build_claude_args(&LaunchOptions { restrict: Some(no_restrict()), ..launch.clone() }), "--settings"));
        // the session's browser takes the name of the user's Playwright server: denying it would cut the run off its browser
        let mcp_config = json!({ "mcpServers": { "playwright-bridge": { "command": "npx" } } }).to_string();
        let restrict = TriggerRestrict { mcp_servers: words(&["playwright-bridge", "github"]), ..no_restrict() };
        let args = build_claude_args(&LaunchOptions { mcp_config: Some(mcp_config), restrict: Some(restrict), ..launch });
        assert_eq!(settings_of(&args)["deniedMcpServers"], json!([{ "serverName": "github" }]));
    }
}
