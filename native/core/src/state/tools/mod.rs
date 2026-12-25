//! The tools (MCP servers), as the server last told them: the `tools` of `src/state/sessions.ts`.

use super::Effects;
use crate::protocol::{Message, ToolsState};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Change {
    /// the tools, their connections, or what is being done to one
    Told,
}

#[derive(Default)]
pub struct Tools {
    state: Option<ToolsState>,
}

impl Tools {
    /// None until the server told them: they are asked for with `ClientMessage::Tools`.
    pub fn state(&self) -> Option<&ToolsState> {
        self.state.as_ref()
    }

    pub fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::Tools { state } = message {
            self.state = Some(state.clone());
            effects.changed(Change::Told);
        }
    }
}
