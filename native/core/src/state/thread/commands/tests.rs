//! The cases of `src/state/logic.test.ts` about the slash commands.

use serde_json::{Value, json};

use super::*;

fn commands(raw: Value) -> Vec<SlashCommand> {
    serde_json::from_value(raw).expect("commands")
}

fn listed() -> Vec<SlashCommand> {
    commands(json!([
        { "name": "web-test" }, { "name": "compact", "description": "Free up context" }, { "name": "kit:new", "description": "Start a new project" },
        { "name": "__remote-workflow" }, { "name": "mcp__scrapegraph__quick_start_examples" }, { "name": "clear" }, { "name": "kit:status" }, { "name": "color" },
    ]))
}

fn found(commands: &[SlashCommand], query: &str) -> Vec<String> {
    find_commands(commands, query).into_iter().map(|command| command.name.clone()).collect()
}

fn suggested(commands: &[SlashCommand], text: &str) -> Vec<String> {
    command_suggestions(commands, text).into_iter().map(|command| command.name).collect()
}

fn own(text: &str, provider: Option<&str>) -> Option<(OwnName, String)> {
    own_command(text, provider).map(|own| (own.name, own.argument))
}

fn taken(name: OwnName, argument: &str) -> Option<(OwnName, String)> {
    Some((name, argument.into()))
}

/// puts the plugins' commands first and hides internal and unusable ones
#[test]
fn plugin_commands_come_first_and_internal_ones_are_hidden() {
    assert_eq!(found(&listed(), ""), ["kit:new", "kit:status", "web-test", "compact", "clear"]);
}

/// matches every word in the name or the description
#[test]
fn every_word_is_matched_in_the_name_or_the_description() {
    assert_eq!(found(&listed(), "new project"), ["kit:new"]);
    assert_eq!(found(&listed(), "context"), ["compact"]);
}

/// suggests commands only while a command name is being typed
#[test]
fn commands_are_suggested_while_a_name_is_typed() {
    assert_eq!(suggested(&listed(), "/"), ["kit:new", "kit:status", "web-test", "compact", "clear"]);
    assert_eq!(suggested(&listed(), "/kit"), ["kit:new", "kit:status"]);
    assert_eq!(suggested(&listed(), "/cle"), ["clear"], "/clear works: Atrium follows the new conversation");
    for typed in ["/kit:new mon idée", "kit", " /kit"] {
        assert!(suggested(&listed(), typed).is_empty(), "{typed}");
    }
}

/// puts the command named as typed first, before a plugin that only mentions it
#[test]
fn the_command_named_as_typed_comes_first() {
    let named = commands(
        json!([{ "name": "seo:dataforseo", "description": "Live data via an MCP server" }, { "name": "mcp", "description": "Manage MCP servers" }, { "name": "kit:mcp-setup" }]),
    );
    assert_eq!(found(&named, "mcp"), ["mcp", "kit:mcp-setup", "seo:dataforseo"]);
}

/// hides what does nothing here: /fast, /color, removed and renamed ones
#[test]
fn what_does_nothing_here_is_hidden() {
    let all = commands(json!([{ "name": "fast" }, { "name": "color" }, { "name": "agents" }, { "name": "extra-usage" }, { "name": "usage" }]));
    assert_eq!(found(&all, ""), ["usage"]);
}

/// offers the values of a command once its name is typed, with what each does
#[test]
fn the_values_of_a_command_are_offered() {
    assert_eq!(suggested(&listed(), "/effort "), ["effort low", "effort medium", "effort high", "effort xhigh", "effort max", "effort auto"]);
    assert_eq!(suggested(&listed(), "/model op"), ["model opus", "model opusplan", "model opus[1m]"]);
    let off = command_suggestions(&listed(), "/advisor ").into_iter().find(|command| command.name == "advisor off").expect("off");
    assert_eq!(off.description.as_deref(), Some("Sans conseiller"));
    assert!(suggested(&listed(), "/effort high ").is_empty(), "a value already chosen");
    assert!(suggested(&listed(), "/compact ").is_empty(), "a command without values");
}

/// offers the values a skill lists in its argument hint, under its name or its alias
#[test]
fn the_values_of_an_argument_hint_are_offered() {
    let skills = commands(json!([{ "name": "impeccable:impeccable", "aliases": ["impeccable"], "argumentHint": "[shape · audit|critique · polish|live] [target]" }]));
    assert_eq!(suggested(&skills, "/impeccable "), ["impeccable shape", "impeccable audit", "impeccable critique", "impeccable polish", "impeccable live"]);
    assert_eq!(suggested(&skills, "/impeccable:impeccable po"), ["impeccable:impeccable polish"]);
    assert_eq!(typed_name(&skills[0]), "impeccable");
    assert!(hint_values("<model>").is_empty(), "a hint naming one thing");
    assert!(hint_values("[target]").is_empty());
}

/// finds the command typed under the caret, at the start or in the middle of a message
#[test]
fn the_command_under_the_caret_is_found() {
    let at = |text, caret| command_at(text, caret);
    assert_eq!(at("/kit", 4), Some((0, "/kit")));
    assert_eq!(at("fais-le avec /impec puis dis-moi", 19), Some((13, "/impec")));
    assert_eq!(at("lance /impeccable po", 20), Some((6, "/impeccable po")));
    assert_eq!(at("lance /impeccable polish sur la page", 36), None, "words after the value");
    assert_eq!(at("un chemin src/app", 17), None, "a slash inside a word");
    assert_eq!(at("/kit:new mon idée", 17), None);
    // places are counted as the page does, in UTF-16 units
    assert_eq!(at("😀 é /ki", 8), Some((5, "/ki")));
}

/// reads /model and /effort as a change of the session
#[test]
fn model_and_effort_change_the_session() {
    assert_eq!(tuning("/model sonnet", None), Some(Tuning::Model("sonnet".into())));
    assert_eq!(tuning("/model default", None), Some(Tuning::Model(String::new())));
    assert_eq!(tuning(" /effort high ", None), Some(Tuning::Effort(Some(Effort::High))));
    assert_eq!(tuning("/effort auto", None), Some(Tuning::Effort(None)));
    for other in ["/effort extreme", "/model", "/compact"] {
        assert_eq!(tuning(other, None), None, "{other}");
    }
}

/// does its own commands itself, with what they take, under their name or alias
#[test]
fn its_own_commands_are_read_with_what_they_take() {
    assert_eq!(own(" /login ", None), taken(OwnName::Login, ""));
    assert_eq!(own("/tag front end", None), taken(OwnName::Tag, "front end"));
    assert_eq!(own("/tag", None), taken(OwnName::Tag, ""), "removes the tag");
    assert_eq!(own("/session-tag", None), taken(OwnName::SessionTag, ""));
    assert_eq!(own("/session-tag paroles", None), None, "it picks the tag itself");
    assert_eq!(own("/rc", None), taken(OwnName::RemoteControl, ""));
    assert_eq!(own("/plan corrige le login", None), taken(OwnName::Plan, "corrige le login"));
    assert_eq!(own("/login now", None), None, "a command taking nothing, with something after: Claude Code’s");
    for other in ["/btw", "/loginx", "/compact", "tag", ""] {
        assert_eq!(own(other, None), None, "{other}");
    }
}

fn offered(commands: &[SlashCommand], in_session: bool, provider: Option<&str>) -> Vec<String> {
    with_own_commands(commands, in_session, "⌘K", provider).into_iter().map(|command| command.name).collect()
}

/// offers its own commands before Claude Code’s, which they replace, and only those needing no session without one
#[test]
fn its_own_commands_come_first_and_replace_claude_codes() {
    let named = offered(&commands(json!([{ "name": "rename" }, { "name": "stats" }, { "name": "compact" }])), false, None);
    let has = |name: &str| named.iter().any(|each| each == name);
    assert!(has("stats") && has("compact") && !has("rename") && !has("tag"));
    assert_eq!(named.iter().filter(|name| *name == "stats").count(), 1);
    assert!(offered(&[], true, None).iter().any(|name| name == "tag"));
    let help = with_own_commands(&[], false, "⌘K", None).into_iter().find(|command| command.name == "help").expect("help");
    assert_eq!(help.description.as_deref(), Some("Toutes les commandes et la recherche (⌘K)"));
}

/// opens a view of its own for /mcp, /context and /usage typed alone
#[test]
fn some_commands_open_a_view() {
    assert_eq!(native_view("/mcp", None), Some(InspectView::Mcp));
    assert_eq!(native_view(" /context  ", None), Some(InspectView::Context));
    assert_eq!(native_view("/usage", None), Some(InspectView::Usage));
    assert_eq!(native_view("/mcp add github", None), None);
    assert_eq!(native_view("/compact", None), None);
}

/// keeps what only Claude Code has out of a session on an agent
#[test]
fn what_only_claude_code_has_is_kept_out_of_other_agents() {
    assert_eq!(native_view("/mcp", Some("codex")), None);
    assert_eq!(own("/btw why", Some("codex")), None);
    assert_eq!(own("/rc", Some("gemini")), None);
    assert_eq!(own("/tag front", Some("codex")), taken(OwnName::Tag, "front"));
    assert_eq!(tuning("/model gpt-6", Some("codex")), Some(Tuning::Model("gpt-6".into())));
    assert_eq!(tuning("/effort high", Some("codex")), None);
    let names = offered(&commands(json!([{ "name": "compact" }])), true, Some("codex"));
    let has = |name: &str| names.iter().any(|each| each == name);
    assert!(has("tag") && !has("btw") && !has("fork") && !has("compact"));
    assert!(!has("cost") && ["copy", "export", "diff", "plan", "rename"].iter().all(|name| has(name)));
    assert_eq!(own("/cost", Some("codex")), None);
    assert_eq!(own("/cost", None), taken(OwnName::Cost, ""));
}

/// offers an agent's own commands as soon as "/" is typed, those named like one of Open Space's hidden by it
#[test]
fn an_agents_commands_are_offered_at_once() {
    let base = with_own_commands(&[], true, "⌘K", Some("custom"));
    let agent = commands(json!([{ "name": "review", "description": "Review the changes" }, { "name": "plan", "description": "Plan before working" }]));
    let all = session_commands(&base, &agent);
    let shown: Vec<String> = suggested(&all, "/").into_iter().take(8).collect();
    assert!(shown.iter().any(|name| name == "review"), "not pushed out by Open Space's own");
    assert_eq!(shown.iter().filter(|name| *name == "plan").count(), 1);
    let plan = |commands: &[SlashCommand]| commands.iter().find(|command| command.name == "plan").and_then(|command| command.description.clone());
    assert_eq!(plan(&all), plan(&base), "Open Space's /plan wins");
    assert_eq!(session_commands(&base, &[]), base);
}

/// reads "/btw <question>" and offers /btw among the commands
#[test]
fn a_side_question_is_read_and_offered() {
    assert_eq!(aside_question("/btw  où en es-tu ? "), Some("où en es-tu ?"));
    assert_eq!(aside_question("/btw"), Some(""));
    assert_eq!(aside_question("/btwx"), None);
    assert_eq!(aside_question("dis /btw"), None);
    assert_eq!(suggested(&with_own_commands(&[], true, "⌘K", None), "/bt"), ["btw"]);
    assert_eq!(suggested(&with_own_commands(&commands(json!([{ "name": "btw" }])), true, "⌘K", None), "/btw").len(), 1, "not twice when Claude Code lists it too");
}
