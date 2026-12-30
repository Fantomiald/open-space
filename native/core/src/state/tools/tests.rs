//! The cases of `src/state/tools.test.ts`, then what the piece keeps.

use serde_json::json;

use super::*;
use crate::protocol::{AccountInfo, ConnectedTool, Forge, ForgeAccount, Preferences, ToolConnection, ToolOnAccount, ToolServer, ToolStatus};
use crate::rules::tools::{HiddenServers, TOOLS, agent_runner};

fn server(name: &str, tool: Option<&str>) -> ToolServer {
    let on = |status| ToolOnAccount { status: Some(status), ..Default::default() };
    ToolServer {
        name: name.into(),
        tool: tool.map(str::to_owned),
        accounts: [(String::new(), on(ToolStatus::Connected)), ("work".into(), on(ToolStatus::SignedOut))].into(),
        ..Default::default()
    }
}

fn connected(name: &str, tool: Option<&str>) -> ConnectedTool {
    let acme = ToolConnection { id: "a".repeat(16), label: "Acme".into(), status: ToolStatus::Connected, ..Default::default() };
    ConnectedTool { name: name.into(), tool: tool.map(str::to_owned), connections: vec![acme], ..Default::default() }
}

fn gh(version: Option<&str>, accounts: &[(&str, &str)]) -> Vec<ForgeStatus> {
    let accounts = accounts.iter().map(|&(host, user)| ForgeAccount { host: host.into(), user: user.into() }).collect();
    vec![ForgeStatus { forge: Forge::Github, cli: "gh".into(), version: version.map(str::to_owned), accounts, ..Default::default() }]
}

fn github(on: bool) -> Preferences {
    Preferences { forges: Some([("github".to_owned(), on)].into()), ..Default::default() }
}

const OFF: Github = Github { problem: Some(GithubProblem::Off), account: None };

fn keys(shown: &[ShownTool]) -> Vec<String> {
    shown.iter().map(|one| one.key.clone()).collect()
}

/// says what is left to do, one step after the other
#[test]
fn github_says_what_is_left_to_do() {
    let problem = |forges: Option<Vec<ForgeStatus>>| github_state(forges.as_deref(), &github(true)).problem;
    assert_eq!(github_state(Some(&gh(Some("2"), &[])), &Preferences::default()).problem, Some(GithubProblem::Off));
    assert_eq!(github_state(Some(&gh(Some("2"), &[])), &github(false)).problem, Some(GithubProblem::Off));
    assert_eq!(problem(None), Some(GithubProblem::Checking));
    assert_eq!(problem(Some(gh(None, &[]))), Some(GithubProblem::Missing));
    assert_eq!(problem(Some(gh(Some("2"), &[]))), Some(GithubProblem::SignedOut));
    assert_eq!(problem(Some(gh(Some("2"), &[("git.example.com", "lea")]))), Some(GithubProblem::SignedOut));
    let signed = gh(Some("2"), &[("github.com", "lea")]);
    assert_eq!(github_state(Some(&signed), &github(true)), Github { problem: None, account: Some("lea".into()) });
}

/// puts each tool once, installed or offered, then the servers of the user’s own
#[test]
fn each_tool_is_there_once() {
    let state = ToolsState { servers: vec![server("mine", None), server("my-linear", Some("linear")), server("linear-2", Some("linear"))], ..Default::default() };
    let (installed, offered) = shown_tools(Some(&state), &OFF);
    assert_eq!(keys(&installed), ["linear", "server:mine", "server:linear-2"]);
    assert_eq!(installed[0].server.map(|server| server.name.as_str()), Some("my-linear"), "under the name the user gave it");
    assert_eq!(offered.len(), TOOLS.len() - 1);
}

/// shows a tool Snowkite is signed in to instead of Claude Code’s own, and every connection of the user’s
#[test]
fn a_tool_signed_in_to_takes_the_place_of_claude_codes_own() {
    let state = ToolsState {
        servers: vec![server("my-linear", Some("linear")), server("mine", None)],
        connected: vec![connected("linear", Some("linear")), connected("mine", None)],
        working: vec![],
        found: vec![],
    };
    let (installed, _) = shown_tools(Some(&state), &OFF);
    let told: Vec<_> = installed.iter().map(|one| (one.key.as_str(), one.server.is_some(), one.connected.map(|tool| tool.name.as_str()))).collect();
    assert_eq!(told, [("linear", false, Some("linear")), ("server:mine", false, Some("mine"))]);
    let codex = agent_runner("codex");
    assert!(opens_for(&state.connected[0], None, &codex));
    let off = [(codex.clone(), [("linear".to_owned(), "off".to_owned())].into())].into();
    assert!(!opens_for(&state.connected[0], Some(&off), &codex));
}

/// shows GitHub installed as soon as it is turned on, whatever is left to do
#[test]
fn github_is_installed_once_turned_on() {
    assert!(shown_tools(None, &OFF).1.iter().any(|tool| tool.id == "github"));
    let missing = Github { problem: Some(GithubProblem::Missing), account: None };
    assert_eq!(keys(&shown_tools(None, &missing).0), ["github"]);
}

/// finds a tool without its accents nor its capitals
#[test]
fn a_tool_is_found_as_people_type() {
    assert!(matches_tool("DEPLOI", &["Vercel", "Déploiements et logs"]));
    assert!(matches_tool("", &["anything"]));
    assert!(matches_tool("  ", &["anything"]));
    assert!(!matches_tool("trello", &["Linear"]));
}

/// knows which accounts a session with it can start on
#[test]
fn the_accounts_a_server_opens_for() {
    let accounts = ["", "work"].map(|id| AccountInfo { id: id.into(), ..Default::default() });
    let ids = |hidden: Option<&HiddenServers>| accounts_with(&server("linear", Some("linear")), &accounts, hidden).iter().map(|one| one.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(None), [""]);
    assert!(ids(Some(&[(String::new(), vec!["linear".to_owned()])].into())).is_empty());
}

/// is GitHub alone, never a tool not installed yet
#[test]
fn github_alone_goes_through_gh() {
    assert_eq!(TOOLS.iter().filter(|tool| is_github(Some(tool))).map(|tool| tool.id).collect::<Vec<_>>(), ["github"]);
    assert!(!is_github(None), "a server of the user’s own");
}

#[test]
fn the_piece_keeps_the_tools_and_the_forges() {
    let mut tools = Tools::default();
    let mut effects = Effects::default();
    let hears = |value: serde_json::Value| crate::protocol::parse(&value.to_string()).expect("a message");
    assert!(tools.forges().is_none(), "not asked for yet");
    tools.hear(&hears(json!({ "t": "forges", "forges": [{ "forge": "github", "cli": "gh", "version": "2", "accounts": [] }] })), &mut effects);
    assert_eq!(tools.forges().map(<[_]>::len), Some(1));
    assert_eq!(effects.changes, [Change::Told.into()]);
}
