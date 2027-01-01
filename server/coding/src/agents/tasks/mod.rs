//! Tasks handed to another agent (server/workers/: registry.ts, run.ts, guard.ts, git.ts, worker-details.ts, reread.ts).
//!
//! An agent's program is run as it is, found on this computer; codex-acp alone is a script of Node, run by the Node found
//! there too ([`run::find_node`]). Without one, Codex is not offered.

pub mod ask;
pub mod git;
pub mod guard;
pub mod registry;
pub mod reread;
pub mod run;
pub mod updates;
pub mod worker_details;

#[cfg(test)]
mod testing;
