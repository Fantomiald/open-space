//! The MCP server and its list of tools.
//!
//! The server itself (server/mcp.ts): the JSON-RPC messages, the keys, who is given which tool and the short list of an
//! agent that sends every schema to its model. What the tools reach of Atrium is [`OpenSpaceApi`]; what each tool does is
//! in the folders beside this one, plugged in as [`ToolGroup`]s. The tools' words and schemas are in tools.json, written by
//! scripts/convert-mcp-tools.ts from server/mcp.ts.

mod api;
mod call;
mod hook_choices;
mod keys;
mod protocol;
mod short;
mod tools;

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod tests;

pub use api::*;
pub use call::*;
pub use hook_choices::hook_choices;
pub use keys::*;
pub use protocol::*;
pub use short::*;
pub use tools::*;
