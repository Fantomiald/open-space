//! Whether a failed turn is the agent at its usage limit, not a crash.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::agents::acp::AcpError;

/// ACP's "quota exceeded" error (codex-acp's QuotaExceededError), its data maybe with the meter's `resetsAt`
const QUOTA_EXCEEDED: i64 = -32003;

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a fixed pattern")
}

/// how an agent that does not send it words its quota in the error it answers (agy: Google's RESOURCE_EXHAUSTED, a 429)
static QUOTA_WORDS: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)quota|usage limit|rate.?limit|resource.?exhausted|\b429\b"));
static QUOTA_IN_FRENCH: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)limite d['’](?:utilisation|usage)"));

fn says(words: &Regex, text: &str) -> bool {
    words.is_match(text).unwrap_or(false)
}

pub fn says_quota(text: &str) -> bool {
    says(&QUOTA_WORDS, text) || says(&QUOTA_IN_FRENCH, text)
}

/// Only an error the agent answered to the prompt says so, never a process that died with such words in what it wrote (a
/// disk quota, a tool's 429).
pub fn is_quota_error(error: &AcpError) -> bool {
    matches!(error, AcpError::Agent { code, message, .. } if *code == QUOTA_EXCEEDED || says(&QUOTA_WORDS, message))
}

/// When the agent's quota resets, in epoch seconds as Claude Code says it, when its error tells.
pub(super) fn quota_reset(error: &AcpError) -> Option<f64> {
    let AcpError::Agent { data, .. } = error else { return None };
    let resets_at: jiff::Timestamp = data.get("resetsAt")?.as_str()?.parse().ok()?;
    Some(resets_at.as_millisecond() as f64 / 1000.0)
}
