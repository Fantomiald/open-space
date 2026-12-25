//! What the page of the tools shows (`src/state/tools.ts`): which are installed and which are offered, where GitHub
//! stands, who has each.

use crate::protocol::{AccountInfo, ConnectedTool, Forge, ForgeStatus, Preferences, ToolServer, ToolStatus, ToolsState};
use crate::rules::search::{fold, fold_query};
use crate::rules::tools::{CatalogTool, HiddenServers, TOOLS, ToolUses, Words, connection_for, hidden_on};
use crate::words::language;

/// What is left to do before GitHub answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GithubProblem {
    Off,
    Checking,
    /// `gh` is not installed
    Missing,
    SignedOut,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Github {
    pub problem: Option<GithubProblem>,
    pub account: Option<String>,
}

const GITHUB_HOST: &str = "github.com";

pub fn github_state(forges: Option<&[ForgeStatus]>, preferences: &Preferences) -> Github {
    let stopped = |problem| Github { problem: Some(problem), account: None };
    if !preferences.forges.as_ref().and_then(|forges| forges.get("github")).copied().unwrap_or(false) {
        return stopped(GithubProblem::Off);
    }
    let Some(status) = forges.and_then(|forges| forges.iter().find(|one| one.forge == Forge::Github)) else {
        return stopped(GithubProblem::Checking);
    };
    if status.version.as_deref().is_none_or(str::is_empty) {
        return stopped(GithubProblem::Missing);
    }
    match status.accounts.iter().find(|one| one.host == GITHUB_HOST).filter(|one| !one.user.is_empty()) {
        Some(account) => Github { problem: None, account: Some(account.user.clone()) },
        None => stopped(GithubProblem::SignedOut),
    }
}

/// Whether it is reached through `gh`, not by an address.
pub fn is_github(tool: Option<&CatalogTool>) -> bool {
    tool.is_some_and(|tool| tool.url.is_none())
}

/// A tool of the page: one of the catalogue, or a server of the user's own.
#[derive(Debug, Clone)]
pub struct ShownTool<'a> {
    /// its id in the catalogue, else `server:<name>`
    pub key: String,
    pub tool: Option<&'static CatalogTool>,
    /// Claude Code's own
    pub server: Option<&'a ToolServer>,
    /// the one the app is signed in to
    pub connected: Option<&'a ConnectedTool>,
}

impl ShownTool<'_> {
    pub fn name(&self) -> &str {
        match self.tool {
            Some(tool) => in_language(&tool.name),
            None => self.server_name(),
        }
    }

    /// The name of its server, empty for GitHub and for a tool not installed.
    pub fn server_name(&self) -> &str {
        self.connected.map(|tool| tool.name.as_str()).or(self.server.map(|server| server.name.as_str())).unwrap_or_default()
    }
}

/// The words of the catalogue in the language of the window.
pub fn in_language(words: &Words) -> &'static str {
    if language() == "fr" { words.fr } else { words.en }
}

/// The tools installed, those of the user's own last, then those of the catalogue that can be.
pub fn shown_tools<'a>(state: Option<&'a ToolsState>, github: &Github) -> (Vec<ShownTool<'a>>, Vec<&'static CatalogTool>) {
    let (servers, connected) = state.map_or((&[][..], &[][..]), |state| (&state.servers[..], &state.connected[..]));
    let (mut installed, mut offered, mut placed) = (vec![], vec![], vec![]);
    for tool in &TOOLS {
        let server = servers.iter().find(|one| one.tool.as_deref() == Some(tool.id));
        let signed = connected.iter().find(|one| one.tool.as_deref() == Some(tool.id));
        placed.extend(server.map(|server| server.name.as_str()));
        if server.is_some() || signed.is_some() || (is_github(Some(tool)) && github.problem != Some(GithubProblem::Off)) {
            installed.push(ShownTool { key: tool.id.to_owned(), tool: Some(tool), server: server.filter(|_| signed.is_none()), connected: signed });
        } else {
            offered.push(tool);
        }
    }
    let own = |name: &str| format!("server:{name}");
    let signed = connected.iter().filter(|one| one.tool.is_none()).map(|one| ShownTool { key: own(&one.name), tool: None, server: None, connected: Some(one) });
    installed.extend(signed);
    let left = servers.iter().filter(|server| !placed.contains(&server.name.as_str()) && !connected.iter().any(|one| one.name == server.name));
    installed.extend(left.map(|server| ShownTool { key: own(&server.name), tool: None, server: Some(server), connected: None }));
    (installed, offered)
}

pub fn matches_tool(query: &str, words: &[&str]) -> bool {
    let wanted = fold_query(query);
    wanted.is_empty() || fold(&words.join(" ")).folded.contains(&wanted)
}

/// Whether the connection `runner` uses of a tool is signed in.
pub fn opens_for(tool: &ConnectedTool, uses: Option<&ToolUses>, runner: &str) -> bool {
    connection_for(tool, uses, runner).is_some_and(|one| one.status == ToolStatus::Connected)
}

/// The accounts a server of Claude Code answers on, those it is hidden from left out.
pub fn accounts_with<'a>(server: &ToolServer, accounts: &'a [AccountInfo], hidden: Option<&HiddenServers>) -> Vec<&'a AccountInfo> {
    let on = |id: &str| server.accounts.get(id).is_some_and(|one| one.status == Some(ToolStatus::Connected));
    accounts.iter().filter(|account| on(&account.id) && !hidden_on(hidden, &account.id).contains(&server.name)).collect()
}
