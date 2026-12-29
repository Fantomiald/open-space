//! The agent a messenger's plain words go to, a `claude -p` of its own, Haiku by default, whose
//! only tools are Snowkite's MCP server, reached as that bot (it follows the sessions, writes to them, stops them, starts
//! sessions and triggers, sends files to the chat, never answers a permission). It runs in a folder of its own under
//! OFFICE_DIR, without the folder settings, hooks, plugins nor other MCP servers, and resumes its conversation from one
//! message to the next so that "tell him" knows who.

use std::{
    cell::{Cell, RefCell},
    fs::DirBuilder,
    path::PathBuf,
    process::Stdio,
    rc::Rc,
    time::Duration,
};

use ring::rand::{SecureRandom, SystemRandom};
use shared::accounts::messengers::MESSENGER_MODEL;
use tokio::{io::AsyncReadExt, process::Command, sync::oneshot, task::spawn_local};

use crate::{
    base::{
        environment::Environment,
        json::{self, Value},
        process_tree::{self, Signal, Tree},
        text,
    },
    claude::process::claude_command,
    files::guard::hidden::hidden_rules,
    i18n::st,
    mcp::server::open_space_mcp_config,
};

const TIME_LIMIT: Duration = Duration::from_secs(180);
const MAX_MESSAGE: i64 = 16_000;

const BUILT_IN_TOOLS: [&str; 44] = [
    "Task",
    "Agent",
    "Artifact",
    "ArtifactComments",
    "ArtifactData",
    "AskUserQuestion",
    "Bash",
    "BashOutput",
    "KillShell",
    "CronCreate",
    "CronDelete",
    "CronList",
    "DesignSync",
    "Edit",
    "MultiEdit",
    "EnterPlanMode",
    "EnterWorktree",
    "ExitPlanMode",
    "ExitWorktree",
    "Glob",
    "Grep",
    "ListAgents",
    "LSP",
    "McpTaskCheck",
    "Monitor",
    "NotebookEdit",
    "PublishPlugin",
    "PushNotification",
    "Read",
    "RemoteTrigger",
    "ReportFindings",
    "SavePlugin",
    "ScheduleWakeup",
    "SendMessage",
    "ShareOnboardingGuide",
    "Skill",
    "SlashCommand",
    "TaskStop",
    "TodoWrite",
    "ToolSearch",
    "WebFetch",
    "WebSearch",
    "Workflow",
    "Write",
];

/// `app`: the chat app the bot is in.
pub fn build_agent_args(mcp_url: &str, model: &str, conversation: &str, resume: bool, hidden: &[String], app: &str, said: &str) -> Vec<String> {
    let denied: Vec<String> = BUILT_IN_TOOLS.iter().map(|tool| (*tool).to_owned()).chain(hidden_rules(hidden)).collect();
    [
        "-p",
        "--output-format",
        "json",
        "--model",
        if model.is_empty() { MESSENGER_MODEL } else { model },
        if resume { "--resume" } else { "--session-id" },
        conversation,
        "--setting-sources",
        "project",
        "--strict-mcp-config",
        "--mcp-config",
        &open_space_mcp_config(mcp_url),
        "--allowedTools",
        &format!("mcp__{}", shared::automation::triggers::MCP_SERVER_NAME),
        "--disallowedTools",
        &denied.join(","),
        "--disable-slash-commands",
        "--system-prompt",
        &st().messengers.agent_prompt.replace("Telegram", app),
        "--",
        &text::slice(said, 0, Some(MAX_MESSAGE)),
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The answer in the output of `claude -p --output-format json`; None when the call failed.
pub fn read_agent_output(output: &str) -> Option<String> {
    let result = json::parse(output).filter(Value::is_object)?;
    let failed = !matches!(result.get("is_error"), None | Some(Value::Null | Value::Bool(false)));
    (!failed).then(|| text::trim(result["result"].as_str().unwrap_or_default()).to_owned())
}

/// A random UUID, as `randomUUID` gives one.
fn new_conversation() -> String {
    let mut bytes = [0; 16];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Why `claude` gave no answer.
enum NoAnswer {
    /// it ended without one
    Failed,
    /// it was stopped, by its time limit or with the server: it is not asked again
    Cut,
}

pub struct MessengerAgent {
    claude: String,
    environment: Environment,
    folder: PathBuf,
    mcp_url: Box<dyn Fn(&str) -> String>,
    hidden: Vec<String>,
    /// what is said when there is no answer
    failed: String,
    running: RefCell<Vec<Rc<Tree>>>,
    stopped: Cell<bool>,
}

impl MessengerAgent {
    /// `claude`: the program; `mcp_url`: the address of Snowkite's MCP server for a bot; `hidden`: the files it never reads.
    pub fn new(claude: String, environment: Environment, folder: PathBuf, mcp_url: impl Fn(&str) -> String + 'static, hidden: Vec<String>, failed: String) -> Rc<Self> {
        Rc::new(Self { claude, environment, folder, mcp_url: Box::new(mcp_url), hidden, failed, running: RefCell::default(), stopped: Cell::new(false) })
    }

    /// Answers plain words; `conversation`: to resume, None for a new one. Gives back the conversation to resume next.
    pub async fn ask(self: &Rc<Self>, (bot_id, app): (&str, &str), model: &str, said: &str, conversation: Option<String>) -> (String, Option<String>) {
        let url = (self.mcp_url)(bot_id);
        if let Some(conversation) = &conversation {
            match self.run(build_agent_args(&url, model, conversation, true, &self.hidden, app, said)).await {
                Ok(answer) => return (answer, Some(conversation.clone())),
                Err(NoAnswer::Cut) => return (self.failed.clone(), Some(conversation.clone())),
                Err(NoAnswer::Failed) => {}
            }
        }
        // a first message, or a conversation that cannot be resumed any more: a new one
        let fresh = new_conversation();
        match self.run(build_agent_args(&url, model, &fresh, false, &self.hidden, app, said)).await {
            Ok(answer) => (answer, Some(fresh)),
            Err(_) => (self.failed.clone(), conversation),
        }
    }

    async fn run(self: &Rc<Self>, args: Vec<String>) -> Result<String, NoAnswer> {
        if self.stopped.get() {
            return Err(NoAnswer::Cut);
        }
        let mut folder = DirBuilder::new();
        folder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(&self.folder).map_err(|_| NoAnswer::Failed)?;
        let (file, args) = claude_command(&self.claude, args);
        let mut command = Command::new(file);
        command.args(args).current_dir(&self.folder).env_clear().envs(&self.environment).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let (mut child, tree) = process_tree::spawn_bound(command).map_err(|_| NoAnswer::Failed)?;
        let tree = Rc::new(tree);
        self.running.borrow_mut().push(tree.clone());
        let (answered, answer) = oneshot::channel();
        let (this, ended) = (self.clone(), tree.clone());
        // waited for on its own: one past its time is still reaped
        spawn_local(async move {
            let mut output = Vec::new();
            if let Some(mut stdout) = child.stdout.take() {
                // what cannot be read makes no answer
                let _ = stdout.read_to_end(&mut output).await;
            }
            let _ = child.wait().await;
            this.running.borrow_mut().retain(|each| !Rc::ptr_eq(each, &ended));
            let _ = answered.send(output);
        });
        let Ok(output) = tokio::time::timeout(TIME_LIMIT, answer).await else {
            tree.signal(Signal::Term);
            return Err(NoAnswer::Cut);
        };
        match output.ok().and_then(|output| read_agent_output(&String::from_utf8_lossy(&output))) {
            Some(answer) => Ok(answer),
            None if self.stopped.get() => Err(NoAnswer::Cut),
            None => Err(NoAnswer::Failed),
        }
    }

    /// Stops the `claude -p` still answering: in a group of their own, they would outlive Snowkite.
    pub fn stop(&self) {
        self.stopped.set(true);
        for tree in self.running.borrow().iter() {
            tree.signal(Signal::Term);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the agent is left no built-in tool, those of the CLI's plugins, onboarding and tool search among them
    #[test]
    fn leaves_the_agent_no_built_in_tool() {
        let args = build_agent_args("http://127.0.0.1:1/mcp/messenger/b/k", "", "c", false, &[], "Telegram", "hi");
        let denied: Vec<&str> = args[args.iter().position(|arg| arg == "--disallowedTools").unwrap() + 1].split(',').collect();
        // what a real claude 2.1.357 still offered with the older list
        for tool in ["McpTaskCheck", "PublishPlugin", "SavePlugin", "ShareOnboardingGuide", "ToolSearch"] {
            assert!(denied.contains(&tool), "{tool}");
        }
    }
}
