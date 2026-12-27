//! shared/claude-settings.ts: Claude Code's own settings (its /config) that Snowkite can set for its sessions only: kept in
//! Snowkite's settings, handed to each `claude` as --settings, so the terminal's Claude Code keeps its own. A key left out
//! runs as Claude Code's settings files say.

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::{Map, Value};

use super::js;
use crate::types::{ClaudeSettings, ClaudeSwitch, InboundPolicy, WorkflowSize};

/// The on/off settings, by their settings.json key.
pub const CLAUDE_SWITCHES: [ClaudeSwitch; 7] = [
    ClaudeSwitch::AlwaysThinkingEnabled,
    ClaudeSwitch::AutoCompactEnabled,
    ClaudeSwitch::AutoContinueAtUsageLimit,
    ClaudeSwitch::EnableWorkflows,
    ClaudeSwitch::WorkflowKeywordTriggerEnabled,
    ClaudeSwitch::EnableArtifact,
    ClaudeSwitch::UseAutoModeDuringPlan,
];
pub const WORKFLOW_SIZES: [WorkflowSize; 4] = [WorkflowSize::Small, WorkflowSize::Medium, WorkflowSize::Large, WorkflowSize::Unrestricted];
/// What a session does with a message from another Claude Code session of the machine.
pub const INBOUND_POLICIES: [InboundPolicy; 3] = [InboundPolicy::Accept, InboundPolicy::Hold, InboundPolicy::Refuse];
/// Claude Code's own output styles; the user's are the files of ~/.claude/output-styles.
pub const BUILT_IN_STYLES: [&str; 3] = ["default", "Explanatory", "Learning"];

fn matches(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(false)
}

/// The settings found in untrusted JSON: what is valid is kept, the rest left out.
pub fn parse_claude_settings(raw: &Value) -> ClaudeSettings {
    static STYLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}\p{N} _.:-]{1,60}$").expect("a pattern of this file"));
    static LANGUAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L} _-]{1,40}$").expect("a pattern of this file"));
    let on = |key: ClaudeSwitch| raw.get(key.as_str()).and_then(Value::as_bool);
    let word = |key| raw.get(key).and_then(Value::as_str);
    ClaudeSettings {
        always_thinking_enabled: on(ClaudeSwitch::AlwaysThinkingEnabled),
        auto_compact_enabled: on(ClaudeSwitch::AutoCompactEnabled),
        auto_continue_at_usage_limit: on(ClaudeSwitch::AutoContinueAtUsageLimit),
        enable_workflows: on(ClaudeSwitch::EnableWorkflows),
        workflow_keyword_trigger_enabled: on(ClaudeSwitch::WorkflowKeywordTriggerEnabled),
        enable_artifact: on(ClaudeSwitch::EnableArtifact),
        use_auto_mode_during_plan: on(ClaudeSwitch::UseAutoModeDuringPlan),
        output_style: word("outputStyle").filter(|style| matches(&STYLE, style)).map(str::to_owned),
        language: word("language").map(js::trim).filter(|language| matches(&LANGUAGE, language)).map(str::to_owned),
        workflow_size_guideline: word("workflowSizeGuideline").map(WorkflowSize::from).filter(|size| WORKFLOW_SIZES.contains(size)),
        cross_session_inbound: word("crossSessionInbound").map(InboundPolicy::from).filter(|policy| INBOUND_POLICIES.contains(policy)),
    }
}

/// What a running session is told when the settings change: each changed key, null for one given back to Claude Code (as
/// `apply_flag_settings` takes it).
pub fn changed_settings(before: &ClaudeSettings, after: &ClaudeSettings) -> Map<String, Value> {
    let keys = |settings: &ClaudeSettings| match serde_json::to_value(settings) {
        Ok(Value::Object(keys)) => keys,
        _ => Map::new(),
    };
    let (before, after) = (keys(before), keys(after));
    let added = after.keys().filter(|key| !before.contains_key(*key));
    before.keys().chain(added).filter(|key| before.get(*key) != after.get(*key)).map(|key| (key.clone(), after.get(key).cloned().unwrap_or_default())).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn read(raw: Value) -> Value {
        serde_json::to_value(parse_claude_settings(&raw)).expect("JSON")
    }

    #[test]
    fn keeps_what_is_valid() {
        let valid = json!({ "alwaysThinkingEnabled": false, "enableArtifact": true, "outputStyle": "Mon style 2", "language": " français ",
            "workflowSizeGuideline": "large", "crossSessionInbound": "hold" });
        let mut expected = valid.clone();
        expected["language"] = json!("français");
        assert_eq!(read(valid), expected);
        let refused = json!({ "autoCompactEnabled": "yes", "outputStyle": "a/b", "language": "fr1", "workflowSizeGuideline": "huge", "crossSessionInbound": 1, "other": true });
        assert_eq!(read(refused), json!({}));
        assert_eq!(read(json!([])), json!({}));
        assert_eq!(read(json!({ "outputStyle": "x".repeat(61) })), json!({}));
    }

    #[test]
    fn tells_a_running_session_what_changed() {
        let before = parse_claude_settings(&json!({ "enableWorkflows": true, "language": "ja", "outputStyle": "default" }));
        let after = parse_claude_settings(&json!({ "enableWorkflows": false, "outputStyle": "default", "crossSessionInbound": "refuse" }));
        assert_eq!(Value::Object(changed_settings(&before, &after)), json!({ "enableWorkflows": false, "language": null, "crossSessionInbound": "refuse" }));
        assert!(changed_settings(&after, &after).is_empty());
    }
}
