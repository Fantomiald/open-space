//! The tools (MCP servers), as the server last told them: the `tools` of `src/state/sessions.ts`, and what the page of
//! the tools reads from them (`src/state/tools.ts`).

mod ask;
mod shown;
#[cfg(test)]
mod tests;

use super::Effects;
use crate::protocol::{ForgeStatus, Message, ToolsState};

pub use ask::{ToolAsk, tool_ask};
pub use shown::{Github, GithubProblem, ShownTool, accounts_with, github_state, in_language, is_github, matches_tool, opens_for, shown_tools};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// the tools, their connections, or what is being done to one
    Told,
}

#[derive(Default)]
pub struct Tools {
    state: Option<ToolsState>,
    forges: Option<Vec<ForgeStatus>>,
}

impl Tools {
    /// None until the server told them: they are asked for with `ClientMessage::Tools`.
    pub fn state(&self) -> Option<&ToolsState> {
        self.state.as_ref()
    }

    /// The command lines of GitHub and Gitea found here, none until the server told them (`ClientMessage::Forges`).
    pub fn forges(&self) -> Option<&[ForgeStatus]> {
        self.forges.as_deref()
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Tools { state } => self.state = Some(state.clone()),
            Message::Forges { forges } => self.forges = Some(forges.clone()),
            _ => return,
        }
        effects.changed(Change::Told);
    }
}
