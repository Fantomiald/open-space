//! What each agent is and can do.

pub mod agent_accounts;
pub mod agent_usage;
pub mod agents;
pub mod codex_info;
pub mod handoff;
pub mod labels;
pub mod limit_question;
pub mod quota;
pub mod worker_models;

use std::sync::LazyLock;

use fancy_regex::Regex;

static MODEL_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9_.:/-]{0,99}$").expect("a pattern"));

/// Whether a CLI can take this model name after its model flag: never read as an option of its own.
pub fn is_model_name(model: &str) -> bool {
    MODEL_NAME.is_match(model).unwrap_or(false)
}
