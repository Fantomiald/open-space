//! The connection to an ACP agent: JSON-RPC over its stdin and stdout.
//!
//! What it borrows from other parts of the server is given to it by its host ([`agent::AcpHost`]): how a call's output is
//! cut for the thread (actions.ts), where the pictures of a call are (agents.ts), what its meter means (quota.ts).

pub mod agent;
pub mod calls;
pub mod lines;
pub mod options;
pub mod pictures;
#[cfg(test)]
pub mod replay;
mod rpc;
pub mod rules;
pub mod transport;
pub mod types;

pub use rpc::AcpError;
