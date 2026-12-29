//! The connection to an ACP agent: JSON-RPC over its stdin and stdout.
//!
//! What it borrows from parts of the server not carried yet is given to it by its caller: how a call's output is cut for the
//! thread (actions.ts, [`agent::AcpHost::output`]) and how a change is shown as a diff (diffs.ts, [`lines::edit_result`]).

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
