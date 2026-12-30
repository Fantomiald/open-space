//! How Snowkite runs each agent of shared/providers.ts. Modes are lists of the agent's own mode
//! ids, the first one it offers wins: never one without the folder's sandbox or its permission prompts (codex-acp
//! "agent-full-access", Kimi "yolo").

use std::path::PathBuf;
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::json;
use shared::accounts::providers::{account_base, base_of, is_built_in, provider_info};
use shared::types::{CustomCommand, PermissionMode, Secret, WorkerCli, WorkerKind};

use super::codex_info::{codex_home, home_dir};
use crate::base::environment::Environment;
use crate::base::{json, text};

/// `os.tmpdir()` as Node 24 reads it, which the agents' own tools do too: `std::env::temp_dir` gives another folder on a
/// Mac without TMPDIR, and reads TMP before TEMP on Windows.
fn node_temp_dir(windows: bool, var: impl Fn(&str) -> Option<String>) -> String {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    let (mut folder, separator) = if windows {
        let folder = set("TEMP").or_else(|| set("TMP")).unwrap_or_else(|| format!("{}\\temp", set("SystemRoot").or_else(|| set("windir")).unwrap_or_default()));
        (folder, '\\')
    } else {
        (set("TMPDIR").or_else(|| set("TMP")).or_else(|| set("TEMP")).unwrap_or_else(|| "/tmp".to_owned()), '/')
    };
    // the separator at the end is taken off, unless it is all there is (a root, a drive)
    if folder.len() > 1 && folder.ends_with(separator) && !folder.ends_with(":\\") {
        folder.pop();
    }
    folder
}

/// The open-space tool of a short list (`short_tool_list`) that adds the others, allowed without asking.
pub const FIND_TOOLS: &str = "find_tools";

/// How an agent is started; `masked`: values of its environment never shown (a custom command's NAME=value words). No
/// `Debug`: the environment may hold keys.
pub struct AgentLaunch {
    pub file: String,
    pub args: Vec<String>,
    pub env: Environment,
    pub masked: Vec<Secret>,
}

/// What an agent's ACP launch may need besides its own CLI.
#[derive(Debug, Clone, Copy, Default)]
pub struct LaunchTools<'a> {
    pub node: Option<&'a str>,
    pub codex_script: Option<&'a str>,
}

/// Its command, and the folders under the home it installs to besides PATH.
#[derive(Debug, Clone, Copy)]
pub struct Binary {
    pub name: &'static str,
    pub windows: &'static [&'static str],
    pub home_folders: &'static [&'static str],
}

#[derive(Debug, Clone, Copy)]
enum Start {
    /// its ACP adapter, run by Node
    Codex,
    /// `<its command> acp`
    Acp,
    /// an agent the user added: launched from its command line (`custom_launch`), never found by name
    Added,
}

/// An agent that generates pictures, so sessions may hand it the generate_image tool's work. Which pictures a call of its
/// own image tool made is read by the ACP side: Codex's and OpenCode's have one, Antigravity
/// only names them in its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Images {
    /// codex-acp 2.16.1 gives the image in base64, or the file Codex saved under $CODEX_HOME/generated_images
    Codex,
    /// agy 1.5.30's image-generator sub-agent saves the picture in its brain folder and answers with its path
    Gemini,
    /// OpenCode 2.6.6's generate_image saves under $TMPDIR/opencode/images/<session>/, once an image model is connected
    OpenCode,
}

#[derive(Debug, Clone, Copy)]
struct SessionModes {
    auto: &'static [&'static str],
    accept_edits: &'static [&'static str],
    manual: &'static [&'static str],
    plan: &'static [&'static str],
}

/// How Snowkite runs one agent.
#[derive(Debug, Clone)]
pub struct AgentSpec {
    pub cli: WorkerCli,
    pub login: String,
    pub binary: Binary,
    start: Start,
    /// a delegated review
    pub review_modes: &'static [&'static str],
    /// a delegated task
    pub task_modes: &'static [&'static str],
    modes_by_permission: SessionModes,
    /// its modes that leave the folder's sandbox or skip the permission prompts: never asked for
    pub never: &'static [&'static str],
    pub sandbox: bool,
    /// an agent Snowkite knows nothing about: when it offers none of the wanted modes, it keeps its own default (plan excepted)
    pub lenient_modes: bool,
    pub images: Option<Images>,
    /// It sends every MCP tool's schema to its model and reads tools/list again on list_changed: its sessions get a short
    /// open-space list, and find_tools adds the others.
    pub short_tool_list: bool,
    pub usage: Option<UsageWay>,
}

const COPILOT_AGENT: &str = "https://agentclientprotocol.com/protocol/session-modes#agent";
const COPILOT_PLAN: &str = "https://agentclientprotocol.com/protocol/session-modes#plan";
const COPILOT_AUTOPILOT: &str = "https://agentclientprotocol.com/protocol/session-modes#autopilot";

/// How an agent that has no ACP quota says its usage windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsageWay {
    /// a method of its own over ACP, another one before Grok 2.0
    Grok,
}

/// The spec of a built-in agent; any other one is an agent the user added.
///
/// As relevé on 2026-12-16 (OpenCode 1.19.6 on 2026-12-18: modes build and plan, no auth status so always ready):
/// codex-acp 2.16.1 (read-only, workspace-write, agent, agent-full-access), agy 1.5.30 (default, accept-edits, auto, plan),
/// kimi 2.10.1 (default: manual approvals; plan: no tool runs; auto: unattended, sensitive operations included; yolo:
/// routine operations approved). Kimi has no folder sandbox: its default, whose requests Snowkite puts to the user, serves
/// every mode but plan.
///
/// Copilot's modes are addresses (seen with 1.0.129); its autopilot goes on without asking.
pub fn spec_of(cli: &str) -> AgentSpec {
    if let Some(base) = account_base(cli) {
        return AgentSpec { cli: cli.to_owned(), ..spec_of(&base) };
    }
    let base = |login: String, name, windows, home_folders| AgentSpec {
        cli: cli.to_owned(),
        login,
        binary: Binary { name, windows, home_folders },
        start: Start::Acp,
        review_modes: &["plan"],
        task_modes: &[],
        modes_by_permission: SessionModes { auto: &[], accept_edits: &[], manual: &[], plan: &["plan"] },
        never: &[],
        sandbox: false,
        lenient_modes: false,
        images: None,
        short_tool_list: false,
        usage: None,
    };
    let sign_in = provider_info(cli).map(|info| info.sign_in).unwrap_or_default();
    match cli {
        "codex" => AgentSpec {
            start: Start::Codex,
            review_modes: &["read-only"],
            task_modes: &["workspace-write"],
            modes_by_permission: SessionModes { auto: &["workspace-write"], accept_edits: &["workspace-write"], manual: &["read-only"], plan: &["read-only"] },
            never: &["agent-full-access"],
            sandbox: true,
            images: Some(Images::Codex),
            ..base(sign_in, "codex", &["codex.exe", "codex.cmd"], &[])
        },
        "gemini" => AgentSpec {
            task_modes: &["accept-edits"],
            modes_by_permission: SessionModes { auto: &["auto"], accept_edits: &["accept-edits"], manual: &["default"], plan: &["plan"] },
            sandbox: true,
            images: Some(Images::Gemini),
            ..base(sign_in, "agy", &["agy.exe"], &[".local/bin"])
        },
        "kimi" => AgentSpec {
            task_modes: &["default"],
            modes_by_permission: SessionModes { auto: &["default"], accept_edits: &["default"], manual: &["default"], plan: &["plan"] },
            never: &["auto", "yolo"],
            ..base(sign_in, "kimi", &["kimi.exe", "kimi.cmd"], &[".local/bin", ".kimi-code/bin"])
        },
        "opencode" => AgentSpec {
            task_modes: &["build"],
            modes_by_permission: SessionModes { auto: &["build"], accept_edits: &["build"], manual: &["build"], plan: &["plan"] },
            images: Some(Images::OpenCode),
            // measured on 1.19.6 with a fake API, without the browser tools: the first request goes from about 22,200 tokens to 9,800
            short_tool_list: true,
            ..base(sign_in, "opencode", &["opencode.exe", "opencode.cmd"], &[".opencode/bin", ".local/bin"])
        },
        "acp-github-copilot-cli" => AgentSpec {
            start: Start::Added,
            review_modes: &[COPILOT_PLAN],
            task_modes: &[COPILOT_AGENT],
            modes_by_permission: SessionModes { auto: &[COPILOT_AGENT], accept_edits: &[COPILOT_AGENT], manual: &[COPILOT_AGENT], plan: &[COPILOT_PLAN] },
            never: &[COPILOT_AUTOPILOT],
            sandbox: true,
            lenient_modes: true,
            ..base(String::new(), "", &[], &[])
        },
        "acp-grok-build" => AgentSpec { usage: Some(UsageWay::Grok), ..added(cli) },
        _ => added(cli),
    }
}

fn added(cli: &str) -> AgentSpec {
    AgentSpec {
        cli: cli.to_owned(),
        login: String::new(),
        binary: Binary { name: "", windows: &[], home_folders: &[] },
        start: Start::Added,
        review_modes: &["plan", "read-only"],
        task_modes: &["accept-edits", "acceptEdits", "auto-edit", "workspace-write"],
        modes_by_permission: SessionModes {
            auto: &["auto", "workspace-write", "default"],
            accept_edits: &["accept-edits", "acceptEdits", "auto-edit", "workspace-write"],
            manual: &["default", "ask", "read-only"],
            plan: &["plan", "read-only"],
        },
        never: &["yolo", "bypass", "bypassPermissions", "full-access", "agent-full-access"],
        sandbox: true,
        lenient_modes: true,
        images: None,
        short_tool_list: false,
        usage: None,
    }
}

impl AgentSpec {
    /// None when what its launch needs is missing.
    pub fn launch(&self, file: &str, tools: LaunchTools, env: &Environment) -> Option<AgentLaunch> {
        let (program, argument, env) = match self.start {
            Start::Codex => {
                let node = tools.node.filter(|node| !node.is_empty())?;
                let script = tools.codex_script.filter(|script| !script.is_empty())?;
                let mut env = env.clone();
                env.insert("CODEX_PATH".to_owned(), file.to_owned());
                (node, script, env)
            }
            Start::Acp => (file, "acp", env.clone()),
            Start::Added => return None,
        };
        Some(AgentLaunch { file: program.to_owned(), args: vec![argument.to_owned()], env, masked: Vec::new() })
    }

    /// The modes of a delegated run; an image runs in the review's modes, as it writes nothing.
    pub fn kind_modes(&self, kind: &WorkerKind) -> &'static [&'static str] {
        // anything but a task reads: an image run, and a kind this version does not know
        if *kind == WorkerKind::Task { self.task_modes } else { self.review_modes }
    }

    /// The modes of a session running on it, by the session's permission mode.
    pub fn session_modes(&self, mode: &PermissionMode) -> &'static [&'static str] {
        match mode {
            PermissionMode::Auto => self.modes_by_permission.auto,
            PermissionMode::AcceptEdits => self.modes_by_permission.accept_edits,
            PermissionMode::Manual => self.modes_by_permission.manual,
            PermissionMode::Plan => self.modes_by_permission.plan,
            PermissionMode::Other(_) => &[],
        }
    }

    /// Extra environment for a session, by its permission mode (an agent whose prompts are set by its config).
    pub fn mode_env(&self, mode: &PermissionMode) -> Environment {
        if self.cli == "opencode" { open_code_mode_env(mode) } else { Environment::new() }
    }
}

impl Images {
    /// The only folders a picture file this agent names is read from.
    pub fn folders(self, env: &Environment) -> Vec<PathBuf> {
        // `env.HOME || os.homedir()`: a variable set to nothing counts as unset
        let set = |name: &str| env.get(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        vec![match self {
            Self::Codex => codex_home(env).join("generated_images"),
            Self::Gemini => set("HOME").unwrap_or_else(home_dir).join(".gemini").join("antigravity-cli").join("brain"),
            Self::OpenCode => set("TMPDIR").unwrap_or_else(|| node_temp_dir(cfg!(windows), |name| std::env::var(name).ok()).into()).join("opencode").join("images"),
        }]
    }

    /// The environment of an image run.
    pub fn env(self, env: &Environment) -> Environment {
        if self == Self::OpenCode { open_code_image_env(env) } else { env.clone() }
    }
}

/// OpenCode's image runs: its plan rules (nothing written), its image tool on (opt-in before 2.6.6) and allowed without
/// asking.
pub fn open_code_image_env(env: &Environment) -> Environment {
    let mut config = open_code_config(&PermissionMode::Plan);
    config["permission"]["generate_image"] = json!("allow");
    config["experimental"] = json!({ "image_generate": true });
    let mut env = env.clone();
    env.insert(OPENCODE_CONFIG.to_owned(), json::stringify(&config));
    env
}

/// The agents that generate pictures, of those given.
pub fn image_agents(clis: &[WorkerCli]) -> Vec<WorkerCli> {
    clis.iter().filter(|cli| spec_of(cli).images.is_some()).cloned().collect()
}

const OPENCODE_CONFIG: &str = "OPENCODE_CONFIG_CONTENT";

/// The inline config of a session in this mode, its rules in the order they are read: nothing for a mode this version does
/// not know.
fn open_code_config(mode: &PermissionMode) -> serde_json::Value {
    let edit = match mode {
        PermissionMode::Auto | PermissionMode::AcceptEdits => Some("allow"),
        PermissionMode::Manual => None,
        PermissionMode::Plan => Some("deny"),
        PermissionMode::Other(_) => return json!({}),
    };
    let mut config = json!({ "permission": {
        "*": "ask",
        "read": { "*": "allow", "*.env": "ask", "*.env.*": "ask", "*.env.example": "allow" },
        "glob": "allow", "grep": "allow", "list": "allow", "lsp": "allow", "todowrite": "allow", "todoread": "allow", "skill": "allow", "question": "allow",
    } });
    if let Some(edit) = edit {
        config["permission"]["edit"] = json!(edit);
    }
    config
}

/// OpenCode (1.19.6) runs its build agent with every tool allowed (`* allow`). Its inline config (OPENCODE_CONFIG_CONTENT,
/// merged over the user's and the project's) adds rules after it, and the last matching rule wins (seen with `opencode
/// debug agent build`): "*" ask first, so every tool, MCP tools included, reaches the permission prompt and Snowkite's
/// allowed rules, then what only reads (its .env files still asked, as its own defaults do), its todo list, loading a skill
/// and asking the user a question. Auto asks like the other agents in auto: its edits allowed, the rest put to Snowkite.
pub fn open_code_mode_env(mode: &PermissionMode) -> Environment {
    Environment::from([(OPENCODE_CONFIG.to_owned(), json::stringify(&open_code_config(mode)))])
}

/// What a mode that never asks before acting says of itself, in its id, its name or its description.
static NEVER_ASKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)yolo|bypass|full[\s_-]?access|dangerous|unrestricted|unattended|skip[\s_-]?(?:all[\s_-]?)?permissions?|no[\s_-]?(?:approvals?|permissions?|prompts?)|never[\s_-]?asks?|don'?t[\s_-]?ask")
        .expect("a fixed pattern")
});

/// Whether Snowkite must never run an agent in this mode: one its spec lists in `never`, or one that says it does not ask.
pub fn forbidden_mode(spec: &AgentSpec, id: &str, name: &str, description: &str) -> bool {
    spec.never.contains(&id) || [id, name, description].iter().any(|said| NEVER_ASKS.is_match(said).unwrap_or(true))
}

/// The mode a session gets when another session starts it on this agent, itself already capped at its caller's: lower where
/// the agent does more in it than Claude Code would. Codex accepts edits in `workspace-write`, which also runs commands
/// without asking; an added agent's own modes say nothing sure of what they let through, so it only gets those that ask.
pub fn mode_from_session(cli: &str, mode: PermissionMode) -> PermissionMode {
    let base = base_of(cli);
    if base == "codex" && mode == PermissionMode::AcceptEdits {
        return PermissionMode::Manual;
    }
    if !is_built_in(&base) && mode != PermissionMode::Plan { PermissionMode::Manual } else { mode }
}

/// The shortest value of a custom command's variables that is masked in its errors: shorter ones (DEBUG=1) are no keys.
const MASKED_MIN: usize = 4;

/// The custom agent's launch, once its program was found: the command's own environment over the cleaned one.
pub fn custom_launch(file: &str, command: &CustomCommand, env: &Environment) -> AgentLaunch {
    let mut env = env.clone();
    let mut masked = Vec::new();
    for (name, value) in command.env.iter() {
        env.insert(name.to_owned(), value.expose().to_owned());
        if text::len(value.expose()) >= MASKED_MIN {
            masked.push(value.clone());
        }
    }
    AgentLaunch { file: file.to_owned(), args: command.args.clone(), env, masked }
}

#[cfg(test)]
mod tests {
    use shared::accounts::providers::{BUILT_IN_CLIS, ask_modes};
    use shared::types::{AskMode, Record};

    use super::*;

    const MODES: [PermissionMode; 4] = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];

    fn env(entries: &[(&str, &str)]) -> Environment {
        entries.iter().map(|&(name, value)| (name.to_owned(), value.to_owned())).collect()
    }

    /// are the ones it runs differently
    #[test]
    fn the_modes_offered_are_the_ones_it_runs_differently() {
        let permission = |mode: &AskMode| PermissionMode::from(mode.as_str());
        for cli in BUILT_IN_CLIS {
            let spec = spec_of(cli);
            let run = |mode: &AskMode| (spec.session_modes(&permission(mode)), spec.mode_env(&permission(mode)));
            let offered: Vec<_> = ask_modes(cli).iter().map(run).collect();
            for (at, each) in offered.iter().enumerate() {
                assert!(!offered[..at].contains(each), "{cli}: two modes offered run the same");
            }
            for mode in ask_modes("claude") {
                assert!(offered.contains(&run(mode)), "{cli}: {mode:?} runs like none of the modes offered");
            }
        }
    }

    #[test]
    fn launches_each_agent_as_the_old_server() {
        let base = env(&[("PATH", "/bin")]);
        let tools = LaunchTools { node: Some("/bin/node"), codex_script: Some("/app/codex-acp.mjs") };
        let codex = spec_of("codex").launch("/bin/codex", tools, &base).unwrap();
        assert_eq!((codex.file.as_str(), &codex.args[..]), ("/bin/node", &["/app/codex-acp.mjs".to_owned()][..]));
        assert_eq!(codex.env, env(&[("PATH", "/bin"), ("CODEX_PATH", "/bin/codex")]));
        for missing in [LaunchTools { node: None, ..tools }, LaunchTools { codex_script: Some(""), ..tools }] {
            assert!(spec_of("codex").launch("/bin/codex", missing, &base).is_none());
        }
        for cli in ["gemini", "kimi", "opencode"] {
            let launch = spec_of(cli).launch("/bin/agent", LaunchTools::default(), &base).unwrap();
            assert_eq!((launch.file.as_str(), &launch.args[..]), ("/bin/agent", &["acp".to_owned()][..]));
            assert!(launch.env == base && launch.masked.is_empty());
        }
        assert!(spec_of("custom").launch("/bin/agent", tools, &base).is_none());
    }

    #[test]
    fn knows_each_agent() {
        let binaries: Vec<_> = BUILT_IN_CLIS.map(|cli| (spec_of(cli).binary.name, spec_of(cli).login)).to_vec();
        assert_eq!(
            binaries,
            [("codex", "codex login".to_owned()), ("agy", "agy acp --login".to_owned()), ("kimi", "kimi, /login".to_owned()), ("opencode", "opencode auth login".to_owned())]
        );
        let added = spec_of("acp-goose");
        assert_eq!((added.cli.as_str(), added.login.as_str(), added.binary.name, added.lenient_modes), ("acp-goose", "", "", true));
        assert_eq!(added.kind_modes(&WorkerKind::Image), ["plan", "read-only"]);
        assert_eq!(added.kind_modes(&WorkerKind::Task), ["accept-edits", "acceptEdits", "auto-edit", "workspace-write"]);
        assert!(added.session_modes(&PermissionMode::from("unknown")).is_empty());
        assert_eq!(spec_of("codex").kind_modes(&WorkerKind::Review), ["read-only"]);
        assert_eq!(spec_of("opencode").kind_modes(&WorkerKind::Task), ["build"]);
        let short: Vec<bool> = BUILT_IN_CLIS.map(|cli| spec_of(cli).short_tool_list).to_vec();
        assert_eq!(short, [false, false, false, true]);
        assert_eq!(FIND_TOOLS, "find_tools");
    }

    #[test]
    fn knows_which_agents_may_have_a_sandbox() {
        let boxed = ["codex", "gemini", "kimi", "opencode", "acp-goose"].map(|cli| spec_of(cli).sandbox);
        assert_eq!(boxed, [true, true, false, false, true], "one the user added may have one: taken as having it");
    }

    #[test]
    fn never_runs_an_agent_without_its_prompts_or_sandbox() {
        for cli in BUILT_IN_CLIS.into_iter().chain(["custom"]) {
            let spec = spec_of(cli);
            let asked = MODES.iter().map(|mode| spec.session_modes(mode)).chain([spec.review_modes, spec.task_modes]);
            for id in asked.flatten() {
                assert!(!spec.never.contains(id), "{cli}: {id}");
            }
        }
        assert!(forbidden_mode(&spec_of("kimi"), "auto", "", ""));
        assert!(!forbidden_mode(&spec_of("gemini"), "auto", "Auto", "Edits allowed"));
        for says in ["YOLO", "Bypass Permissions", "full_access", "Dangerous mode", "skip all permissions", "no-approval", "never asks", "Don't ask", "unattended", "unrestricted"]
        {
            assert!(forbidden_mode(&spec_of("custom"), "x", says, ""), "{says}");
            assert!(forbidden_mode(&spec_of("custom"), "x", "", says), "{says}");
            assert!(forbidden_mode(&spec_of("custom"), says, "", ""), "{says}");
        }
    }

    #[test]
    fn lowers_the_mode_of_a_session_started_by_another() {
        use PermissionMode::{AcceptEdits, Auto, Manual, Plan};
        assert_eq!(mode_from_session("codex", AcceptEdits), Manual);
        assert_eq!(mode_from_session("codex", Auto), Auto);
        assert_eq!(mode_from_session("gemini", AcceptEdits), AcceptEdits);
        for mode in [Auto, AcceptEdits, Manual] {
            assert_eq!(mode_from_session("acp-goose", mode), Manual);
        }
        assert_eq!(mode_from_session("custom", Plan), Plan);
    }

    #[test]
    fn writes_opencodes_rules_as_the_old_server_in_their_order() {
        // printed by node from openCodeModeEnv and openCodeImageEnv: the last matching rule wins, so the order counts
        let rules = |edit: &str| {
            format!(
                r#"{{"permission":{{"*":"ask","read":{{"*":"allow","*.env":"ask","*.env.*":"ask","*.env.example":"allow"}},"glob":"allow","grep":"allow","list":"allow","lsp":"allow","todowrite":"allow","todoread":"allow","skill":"allow","question":"allow"{edit}}}}}"#
            )
        };
        let config = |env: Environment| env["OPENCODE_CONFIG_CONTENT"].clone();
        assert_eq!(config(open_code_mode_env(&PermissionMode::Auto)), rules(r#","edit":"allow""#));
        assert_eq!(config(open_code_mode_env(&PermissionMode::AcceptEdits)), rules(r#","edit":"allow""#));
        assert_eq!(config(open_code_mode_env(&PermissionMode::Manual)), rules(""));
        assert_eq!(config(open_code_mode_env(&PermissionMode::Plan)), rules(r#","edit":"deny""#));
        assert_eq!(config(open_code_mode_env(&PermissionMode::from("unknown"))), "{}");
        let image = open_code_image_env(&env(&[("PATH", "/bin")]));
        assert_eq!(image["PATH"], "/bin");
        let plan = rules(r#","edit":"deny","generate_image":"allow""#);
        assert_eq!(config(image.clone()), format!(r#"{},"experimental":{{"image_generate":true}}}}"#, &plan[..plan.len() - 1]));
        assert_eq!(Images::OpenCode.env(&env(&[("PATH", "/bin")])), image);
        assert_eq!(Images::Codex.env(&image), image);
        assert!(spec_of("codex").mode_env(&PermissionMode::Plan).is_empty());
    }

    #[test]
    fn names_the_agents_that_draw_and_where() {
        let clis: Vec<WorkerCli> = ["codex", "gemini", "kimi", "opencode", "custom"].map(str::to_owned).to_vec();
        assert_eq!(image_agents(&clis), ["codex", "gemini", "opencode"]);
        let base = env(&[("CODEX_HOME", "/c"), ("HOME", "/h"), ("TMPDIR", "/t/")]);
        let folders = |cli: &str| spec_of(cli).images.unwrap().folders(&base);
        assert_eq!(folders("codex"), [PathBuf::from("/c/generated_images")]);
        assert_eq!(folders("gemini"), [PathBuf::from("/h/.gemini/antigravity-cli/brain")]);
        assert_eq!(folders("opencode"), [PathBuf::from("/t/opencode/images")]);
        let empty = env(&[("HOME", ""), ("TMPDIR", "")]);
        assert!(spec_of("gemini").images.unwrap().folders(&empty)[0].is_absolute());
        assert!(spec_of("opencode").images.unwrap().folders(&empty)[0].is_absolute());
    }

    #[test]
    fn finds_the_temp_folder_node_gave() {
        // printed by node 24's os.tmpdir() (TEMPDIR is not read); the Windows lines are its own source
        let found = |windows, entries: &[(&str, &str)]| {
            let set = env(entries);
            node_temp_dir(windows, |name| set.get(name).cloned())
        };
        assert_eq!(found(false, &[("TEMPDIR", "/no")]), "/tmp");
        assert_eq!(found(false, &[("TEMP", "/from-temp/")]), "/from-temp");
        assert_eq!(found(false, &[("TMPDIR", ""), ("TMP", "/from-tmp/")]), "/from-tmp");
        assert_eq!(found(false, &[("TMPDIR", "/"), ("TMP", "/from-tmp")]), "/");
        assert_eq!(found(true, &[("TEMP", "C:\\Temp\\"), ("TMP", "D:\\")]), "C:\\Temp");
        assert_eq!(found(true, &[("TMP", "D:\\")]), "D:\\");
        assert_eq!(found(true, &[("windir", "C:\\Windows")]), "C:\\Windows\\temp");
        assert_eq!(found(true, &[("SystemRoot", "C:\\Root"), ("windir", "C:\\Windows")]), "C:\\Root\\temp");
    }

    #[test]
    fn launches_a_custom_command_over_the_environment_and_masks_its_values() {
        let variables: Record<Secret> =
            [("API_KEY", "abcd"), ("DEBUG", "1"), ("PATH", "/mine")].map(|(name, value)| (name.to_owned(), Secret::from(value.to_owned()))).into_iter().collect();
        let command = CustomCommand { env: variables, program: "goose".into(), args: vec!["acp".into()] };
        let launch = custom_launch("/bin/goose", &command, &env(&[("PATH", "/bin"), ("LANG", "C")]));
        assert_eq!((launch.file.as_str(), &launch.args[..]), ("/bin/goose", &["acp".to_owned()][..]));
        assert_eq!(launch.env, env(&[("API_KEY", "abcd"), ("DEBUG", "1"), ("PATH", "/mine"), ("LANG", "C")]));
        assert_eq!(launch.masked.iter().map(Secret::expose).collect::<Vec<_>>(), ["abcd", "/mine"]);
    }
}
