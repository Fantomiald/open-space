//! Reading the transcripts and the records Claude Code keeps of a conversation.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use crate::base::claude_folders::{is_conversation_id, project_folder};
use crate::base::json::{self, Value};

/// Enough of a file's end to find the last exchanges.
pub const TAIL_BYTES: u64 = 768 * 1024;

/// The branch a conversation last worked on (Claude Code writes it on its records as gitBranch), or ''.
pub fn last_branch(folder: &Path, id: &str) -> String {
    if !is_conversation_id(id) {
        return String::new();
    }
    let slice = read_slice(&folder.join(format!("{id}.jsonl")), true, TAIL_BYTES).unwrap_or_default();
    records(&slice).filter_map(|record| record["gitBranch"].as_str().filter(|branch| !branch.is_empty()).map(str::to_owned)).last().unwrap_or_default()
}

/// The Agent call that started a sub-agent, its type and what it was asked.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentLaunch {
    pub call: String,
    pub r#type: String,
    pub description: Option<String>,
}

/// From the record Claude Code keeps next to its transcript (<conversation>/subagents/agent-<agentId>.meta.json, checked
/// with 2.1.303). Read on the spot: the stream waits for it, and the file is a few hundred bytes.
pub fn agent_launch(cwd: &str, conversation: &str, agent: &str, home: &Path) -> Option<AgentLaunch> {
    if agent.is_empty() || !agent.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
        return None;
    }
    let file = project_folder(cwd, home).join(conversation).join("subagents").join(format!("agent-{agent}.meta.json"));
    let meta = json::parse(&String::from_utf8_lossy(&fs::read(file).ok()?))?;
    let text = |key: &str| meta[key].as_str().unwrap_or_default().to_owned();
    let call = text("toolUseId");
    (!call.is_empty()).then(|| AgentLaunch { call, r#type: text("agentType"), description: Some(text("description")) })
}

/// The start or the end of a file, without the line cut in the middle.
pub fn read_slice(file: &Path, from_end: bool, length: u64) -> io::Result<String> {
    let mut file = File::open(file)?;
    let size = file.metadata()?.len();
    let start = if from_end { size.saturating_sub(length) } else { 0 };
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(length).read_to_end(&mut bytes)?;
    let cut_at_the_end = !from_end && start + (bytes.len() as u64) < size;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if from_end && start > 0 {
        lines.remove(0);
    }
    if cut_at_the_end {
        lines.pop();
    }
    Ok(lines.join("\n"))
}

/// The objects of the lines that are some.
pub fn records(text: &str) -> impl Iterator<Item = Value> {
    text.split('\n').filter_map(json::parse).filter(Value::is_object)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const CWD: &str = "/Users/me/code/my_app";
    const A: &str = "0552561c-ed98-44d9-97f9-e8b3abc2bf14";

    fn launched() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        let subagents = project_folder(CWD, home.path()).join(A).join("subagents");
        fs::create_dir_all(&subagents).unwrap();
        fs::write(
            subagents.join("agent-af0bd0a530450e836.meta.json"),
            json!({ "agentType": "opus", "description": "Vidéos", "toolUseId": "toolu_01XrkihB9qTwFQgufxpbKzLp", "requestShape": "background" }).to_string(),
        )
        .unwrap();
        fs::write(subagents.join("agent-a2c808b20819e745d.meta.json"), "not json").unwrap();
        home
    }

    /// reads its Agent call, type and description from the record next to the transcript
    #[test]
    fn reads_how_a_sub_agent_was_launched() {
        let launch = agent_launch(CWD, A, "af0bd0a530450e836", launched().path());
        assert_eq!(launch, Some(AgentLaunch { call: "toolu_01XrkihB9qTwFQgufxpbKzLp".into(), r#type: "opus".into(), description: Some("Vidéos".into()) }));
    }

    /// gives nothing for an unknown, unreadable or suspicious id
    #[test]
    fn gives_nothing_for_an_unknown_or_suspicious_id() {
        let home = launched();
        for id in ["a0000000000000000", "a2c808b20819e745d", "../../x", ""] {
            assert_eq!(agent_launch(CWD, A, id, home.path()), None, "{id}");
        }
    }
}
