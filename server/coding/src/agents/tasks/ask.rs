//! One short question to an agent, answered in plain words: a process of its own, without MCP servers, in a mode that only
//! reads, every permission refused.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use agent_client_protocol_schema::v1::{ContentBlock, TextContent};
use shared::types::{PermissionMode, ToolOutput, WorkerKind, WorkerModel};

use super::run::{TransportOf, transport_of};
use crate::agents::acp::agent::{AcpAgent, AcpHost, AgentSetup, Call, ClientInfo, OpenOptions};
use crate::agents::acp::options::{offered_modes, pick_mode};
use crate::agents::acp::types::WorkerEvent;
use crate::agents::specs::agents::{AgentLaunch, AgentSpec, forbidden_mode};

/// An agent takes longer to start than `claude -p`.
const TIME_LIMIT: Duration = Duration::from_secs(90);
/// Codex tells the start of its own MCP servers as a call.
const SERVER_STARTS: &str = "mcp_startup.";
const LIGHT: [&str; 6] = ["mini", "nano", "flash", "lite", "haiku", "small"];

/// The first of an agent's models that says it is a small one: enough for a title, and the cheapest.
pub fn light_model(models: &[WorkerModel]) -> Option<&str> {
    let is_light = |model: &&WorkerModel| model.id.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).any(|word| LIGHT.contains(&word));
    models.iter().find(is_light).map(|model| model.id.as_str())
}

/// It is refused whatever it asks, and what it does is not told. Whether it did anything at all: some read files without asking.
#[derive(Default)]
struct Refused {
    acted: Cell<bool>,
}

impl AcpHost for Refused {
    fn activity(&self, _event: WorkerEvent) {}
    fn output(&self, _text: &str) -> Option<ToolOutput> {
        None
    }
    fn call(&self, id: &str, _call: &Call) {
        if !id.starts_with(SERVER_STARTS) {
            self.acted.set(true);
        }
    }
}

/// What the agent answers, None when it cannot, has no mode that only reads, or takes too long. None too once it called a
/// tool: the words it was given need none, and a file they had it read would end up in a title or a commit.
pub async fn ask_agent(spec: AgentSpec, launch: AgentLaunch, client: ClientInfo, model: Option<String>, question: String, transport: Option<TransportOf>) -> Option<String> {
    let cwd = std::env::temp_dir();
    let transport = transport_of(&launch, transport.as_ref(), &cwd, spec.mode_env(&PermissionMode::Plan));
    let host = Rc::new(Refused::default());
    let acted = host.clone();
    // dropping the agent closes it
    let agent = AcpAgent::new(transport, AgentSetup { cwd, client, images: None, usage: None, host });
    tokio::time::timeout(TIME_LIMIT, async {
        let session = agent.open(OpenOptions::default()).await.ok()?;
        let offered = offered_modes(&session);
        let reads = |id: &&str| !offered.iter().any(|mode| mode.id == **id && forbidden_mode(&spec, id, &mode.name, &mode.description));
        let wanted: Vec<&str> = spec.kind_modes(&WorkerKind::Review).iter().copied().filter(reads).collect();
        let mode = pick_mode(&session, &wanted)?;
        if !agent.set_mode(&session, &mode).await.ok()? {
            return None;
        }
        if let Some(model) = model {
            agent.set_model(&session, &model).await.ok()?;
        }
        let reason = agent.prompt(vec![ContentBlock::Text(TextContent::new(question))], false).await.ok()?;
        (reason == "end_turn" && !acted.acted.get()).then(|| agent.report())
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use tokio::task::LocalSet;

    use super::*;
    use crate::agents::acp::replay::{play, recorded};
    use crate::agents::specs::agents::spec_of;
    use crate::base::environment::Environment;

    /// The answer to a question of the recorded agent, and the mode and the words it was given.
    async fn asked(cli: &str, fixture: &str) -> (Option<String>, String, String) {
        asked_as(cli, fixture, str::to_owned).await
    }

    async fn asked_as(cli: &str, fixture: &str, rewrite: impl Fn(&str) -> String) -> (Option<String>, String, String) {
        LocalSet::new()
            .run_until(async {
                let (transport, played) = play(recorded(fixture, rewrite));
                let transport = RefCell::new(Some(transport));
                let launch = AgentLaunch { file: "unused".to_owned(), args: Vec::new(), env: Environment::new(), masked: Vec::new() };
                let client = ClientInfo { name: "Snowkite".to_owned(), version: "test".to_owned() };
                let given: TransportOf = Rc::new(move |_: &Path| transport.borrow_mut().take().expect("one process"));
                let answer = ask_agent(spec_of(cli), launch, client, None, "Name this.".to_owned(), Some(given)).await;
                let said = |method: &str, at: &str| {
                    let sent = played.methods().iter().any(|each| *each == method);
                    if sent { played.params(method).pointer(at).and_then(|value| value.as_str()).unwrap_or_default().to_owned() } else { String::new() }
                };
                (answer, said("session/set_config_option", "/value"), said("session/prompt", "/prompt/0/text"))
            })
            .await
    }

    #[tokio::test]
    async fn an_agent_answers_a_question_in_a_mode_that_only_reads() {
        let only_starts = |line: &str| line.replace("exec-2701a01b", "mcp_startup.exec-2701a01b");
        let (answer, mode, question) = asked_as("codex", "acp-codex-task.jsonl", only_starts).await;
        assert_eq!(answer.as_deref(), Some("Created `note.txt` containing “hi.”"));
        assert_eq!((mode.as_str(), question.as_str()), ("read-only", "Name this."));
        assert_eq!(asked("codex", "acp-codex-signed-out.jsonl").await.0, None, "signed out");
    }

    #[tokio::test]
    async fn an_agent_that_called_a_tool_has_its_answer_left_out() {
        assert_eq!(asked("codex", "acp-codex-task.jsonl").await, (None, "read-only".to_owned(), "Name this.".to_owned()));
    }

    #[tokio::test]
    async fn an_agent_with_no_mode_that_only_reads_is_asked_nothing() {
        assert_eq!(asked("codex", "acp-opencode-session.jsonl").await, (None, String::new(), String::new()));
    }

    #[test]
    fn the_smallest_model_an_agent_lists_writes_the_titles() {
        let listed = |ids: &[&str]| ids.iter().map(|id| WorkerModel { id: (*id).to_owned(), name: String::new() }).collect::<Vec<_>>();
        assert_eq!(light_model(&listed(&["gpt-5.6", "gpt-5.6-mini", "gpt-5.6-nano"])), Some("gpt-5.6-mini"));
        assert_eq!(light_model(&listed(&["gemini-3-pro", "google/gemini-3-flash"])), Some("google/gemini-3-flash"));
        assert_eq!(light_model(&listed(&["minimax-m2", "kimi-k2"])), None, "a name that only starts like one");
    }
}
