//! What Claude Code runs with when Snowkite sets nothing: read from its own files (<home>/.claude/settings.json, and
//! <home>/.claude.json where /config keeps a few rows). Read only: Snowkite never writes Claude Code's files.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;
use shared::accounts::claude_settings::{BUILT_IN_STYLES, parse_claude_settings};
use shared::types::{ClaudeDefaults, ClaudeSettings, WorkflowSize};

use crate::base::json;

async fn read_json(file: &Path) -> Value {
    let Ok(bytes) = tokio::fs::read(file).await else { return Value::Null };
    json::parse(&String::from_utf8_lossy(&bytes)).unwrap_or_default()
}

/// The user's output styles: the name in each file's front matter, else the file's name.
async fn user_styles(folder: PathBuf) -> Vec<String> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^---\n[\s\S]*?^name:\s*(.+?)\s*$").expect("a pattern of this file"));
    let Ok(mut entries) = tokio::fs::read_dir(&folder).await else { return Vec::new() };
    let mut files = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        files.push(entry.file_name().to_string_lossy().into_owned());
    }
    // Node gives a folder's names sorted
    files.sort();
    let mut styles = Vec::new();
    for file in files {
        let Some(stem) = file.strip_suffix(".md") else { continue };
        let text = tokio::fs::read(folder.join(&file)).await.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
        let named = NAME.captures(&text).ok().flatten().and_then(|found| found.get(1)).map(|name| {
            let name = name.as_str();
            let name = name.strip_prefix(['"', '\'']).unwrap_or(name);
            name.strip_suffix(['"', '\'']).unwrap_or(name).to_owned()
        });
        styles.push(named.unwrap_or_else(|| stem.to_owned()));
    }
    styles
}

/// Claude Code's values, its defaults filled in where its files say nothing (as its /config shows them).
pub fn effective_settings(settings: &Value, global: &Value) -> ClaudeSettings {
    let own = parse_claude_settings(settings);
    let kept = parse_claude_settings(global);
    let off = |key: &str| settings.get(key) == Some(&Value::Bool(true));
    ClaudeSettings {
        always_thinking_enabled: Some(own.always_thinking_enabled != Some(false)),
        auto_compact_enabled: Some(kept.auto_compact_enabled.or(own.auto_compact_enabled).unwrap_or(true)),
        auto_continue_at_usage_limit: Some(own.auto_continue_at_usage_limit.unwrap_or(true)),
        enable_workflows: Some(!off("disableWorkflows") && own.enable_workflows.unwrap_or(true)),
        workflow_keyword_trigger_enabled: Some(own.workflow_keyword_trigger_enabled.unwrap_or(true)),
        enable_artifact: Some(!off("disableArtifact") && own.enable_artifact.unwrap_or(true)),
        use_auto_mode_during_plan: Some(own.use_auto_mode_during_plan.unwrap_or(true)),
        output_style: own.output_style.clone().or_else(|| Some("default".to_owned())),
        workflow_size_guideline: own.workflow_size_guideline.clone().or(kept.workflow_size_guideline).or(Some(WorkflowSize::Medium)),
        ..own
    }
}

pub async fn read_claude_defaults(home: &Path) -> ClaudeDefaults {
    let folder = home.join(".claude");
    let (settings_file, global_file) = (folder.join("settings.json"), home.join(".claude.json"));
    let (settings, global, styles) = tokio::join!(read_json(&settings_file), read_json(&global_file), user_styles(folder.join("output-styles")));
    let mut output_styles: Vec<String> = Vec::new();
    for style in BUILT_IN_STYLES.iter().map(|&style| style.to_owned()).chain(styles) {
        if !output_styles.contains(&style) {
            output_styles.push(style);
        }
    }
    ClaudeDefaults { current: effective_settings(&settings, &global), output_styles }
}

fn managed_folder() -> &'static Path {
    Path::new(if cfg!(target_os = "macos") {
        "/Library/Application Support/ClaudeCode"
    } else if cfg!(windows) {
        r"C:\Program Files\ClaudeCode"
    } else {
        "/etc/claude-code"
    })
}

pub fn has_sandbox(config: &Path, cwd: &Path) -> bool {
    sandbox_in(managed_folder(), config, cwd)
}

fn sandbox_in(managed: &Path, config: &Path, cwd: &Path) -> bool {
    let mut files: Vec<PathBuf> = std::fs::read_dir(managed.join("managed-settings.d")).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    files.sort();
    files.reverse();
    files.push(managed.join("managed-settings.json"));
    let project = cwd.ancestors().find(|folder| folder.join(".git").exists()).unwrap_or(cwd);
    for name in ["settings.local.json", "settings.json"] {
        files.extend([cwd, project].map(|folder| folder.join(".claude").join(name)));
    }
    files.push(config.join("settings.json"));
    let enabled = |file: PathBuf| json::parse(&String::from_utf8_lossy(&std::fs::read(file).ok()?))?["sandbox"]["enabled"].as_bool();
    files.into_iter().find_map(enabled).unwrap_or(false)
}

/// The plugins the user's Claude Code settings turn on, read when a run starts: what a trigger's ALL_PLUGINS turns off.
pub fn user_plugins(home: Option<&Path>) -> Vec<String> {
    let Some(home) = home.map(Path::to_path_buf).or_else(std::env::home_dir) else { return Vec::new() };
    let Ok(bytes) = std::fs::read(home.join(".claude").join("settings.json")) else { return Vec::new() };
    let settings = json::parse(&String::from_utf8_lossy(&bytes)).unwrap_or_default();
    json::as_json(&settings["enabledPlugins"]).iter().filter(|(_, on)| **on != Value::Bool(false)).map(|(name, _)| name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shared::accounts::claude_settings::changed_settings;

    use super::*;

    fn as_value(settings: &ClaudeSettings) -> Value {
        serde_json::to_value(settings).unwrap()
    }

    /// keeps what is valid: booleans, known choices, a style or language name
    #[test]
    fn keeps_what_is_valid() {
        let read = parse_claude_settings(&json!({ "autoCompactEnabled": "no", "language": "français", "outputStyle": "rm -rf /", "crossSessionInbound": "maybe" }));
        assert_eq!(as_value(&read), json!({ "language": "français" }));
        assert_eq!(as_value(&parse_claude_settings(&Value::Null)), json!({}));
    }

    /// fills in Claude Code’s defaults, ~/.claude.json winning for auto-compact as in its /config
    #[test]
    fn fills_in_the_defaults() {
        assert_eq!(
            as_value(&effective_settings(&json!({}), &json!({}))),
            json!({ "alwaysThinkingEnabled": true, "autoCompactEnabled": true, "autoContinueAtUsageLimit": true, "enableWorkflows": true, "workflowKeywordTriggerEnabled": true,
                "enableArtifact": true, "useAutoModeDuringPlan": true, "outputStyle": "default", "workflowSizeGuideline": "medium" })
        );
        let found = as_value(&effective_settings(
            &json!({ "autoCompactEnabled": true, "disableWorkflows": true, "outputStyle": "Concis", "language": "french" }),
            &json!({ "autoCompactEnabled": false, "workflowSizeGuideline": "small" }),
        ));
        assert_eq!(
            (&found["autoCompactEnabled"], &found["enableWorkflows"], &found["workflowSizeGuideline"], &found["language"]),
            (&json!(false), &json!(false), &json!("small"), &json!("french"))
        );
        assert_eq!(as_value(&effective_settings(&json!({ "disableArtifact": true, "enableArtifact": true }), &json!(null)))["enableArtifact"], json!(false));
    }

    #[test]
    fn knows_when_its_settings_turn_the_sandbox_on() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        let write = |name: &str, on: &str| {
            std::fs::create_dir_all(at(name).parent().unwrap()).unwrap();
            std::fs::write(at(name), format!(r#"{{"sandbox":{{"enabled":{on}}}}}"#)).unwrap();
        };
        let found = || sandbox_in(&at("managed"), &at("home"), &at("app/web"));
        std::fs::create_dir_all(at("app/web")).unwrap();
        std::fs::create_dir_all(at("app/.git")).unwrap();
        assert!(!found(), "nothing says so");
        write("home/settings.json", "true");
        assert!(found());
        write("app/.claude/settings.json", "false");
        assert!(!found(), "the project over the user");
        write("app/web/.claude/settings.local.json", "true");
        assert!(found(), "its own settings over the project's");
        write("managed/managed-settings.json", "false");
        assert!(!found());
        write("managed/managed-settings.d/10-box.json", "true");
        assert!(found());
    }

    /// reads the files and lists the built-in styles with the user’s
    #[tokio::test]
    async fn reads_the_files_and_the_styles() {
        let home = tempfile::tempdir().unwrap();
        let styles = home.path().join(".claude").join("output-styles");
        std::fs::create_dir_all(&styles).unwrap();
        std::fs::write(home.path().join(".claude").join("settings.json"), json!({ "outputStyle": "Concis", "alwaysThinkingEnabled": false }).to_string()).unwrap();
        std::fs::write(styles.join("concis.md"), "---\nname: Concis\ndescription: short\n---\nBe brief.").unwrap();
        std::fs::write(styles.join("plain.md"), "No front matter.").unwrap();
        std::fs::write(styles.join("quoted.md"), "---\nname:  \"Quoted\"  \n---\n").unwrap();
        std::fs::write(styles.join("notes.txt"), "---\nname: Not a style\n---\n").unwrap();
        let defaults = read_claude_defaults(home.path()).await;
        assert_eq!(defaults.current.output_style.as_deref(), Some("Concis"));
        assert_eq!(defaults.current.always_thinking_enabled, Some(false));
        assert_eq!(defaults.output_styles, ["default", "Explanatory", "Learning", "Concis", "plain", "Quoted"]);
        let none = read_claude_defaults(&home.path().join("missing")).await;
        assert_eq!(none.current.output_style.as_deref(), Some("default"), "no Claude Code files: its defaults");
    }

    /// tells a running session only what changed, null for a key given back to Claude Code
    #[test]
    fn tells_only_what_changed() {
        let read = |value| parse_claude_settings(&value);
        let changed =
            changed_settings(&read(json!({ "outputStyle": "Concis", "enableArtifact": false })), &read(json!({ "outputStyle": "Concis", "alwaysThinkingEnabled": false })));
        assert_eq!(Value::Object(changed), json!({ "enableArtifact": null, "alwaysThinkingEnabled": false }));
        assert!(changed_settings(&read(json!({})), &read(json!({}))).is_empty());
    }
}
