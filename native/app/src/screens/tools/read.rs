//! What the page reads from the state for a frame (`useTools`, `useRunners` of `src/command/ToolsTab.tsx`).

use std::sync::LazyLock;

use rune::{El, el};
use snowkite_core::protocol::{AccountColor, AccountInfo, ApiProvider, ConnectionWay, Preferences, ToolKind, ToolsState, WorkerSignIn};
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::rules::tools::{CatalogTool, TOOLS, ToolSummary, agent_runner, connected_summary, summary_of};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::state::tools::{Github, GithubProblem, ShownTool, accounts_with, github_state, is_github, opens_for, shown_tools};
use snowkite_core::words::t;

use crate::icons::marks::agent_logo;
use crate::icons::tools::{Tile, logo_of, tool_logo};
use crate::screens::shared::marks::is_limited;
use crate::theme::Theme;
use crate::{Snowkite, icons};

/// The settings before the server spoke.
static UNHEARD: LazyLock<Preferences> = LazyLock::new(Preferences::default);

pub fn preferences(app: &Snowkite) -> &Preferences {
    app.state.store.preferences().unwrap_or(&UNHEARD)
}

pub fn account_name(account: &AccountInfo) -> &str {
    if account.name.is_empty() { t().common.accounts.main } else { &account.name }
}

/// The mark of a Claude account: a tile `size` points across, round or with this `radius`.
pub fn account_badge(account: &AccountInfo, size: f32, radius: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let inner = (size * 0.31).round() * 2.0;
    let badge = el().size(size, size).center().radius(radius).a11y_hidden();
    let Some(api) = &account.api else {
        let color = match account.color {
            Some(AccountColor::Green) => c.account_green,
            Some(AccountColor::Violet) => c.account_violet,
            Some(AccountColor::Pink) => c.account_pink,
            Some(AccountColor::Teal) => c.account_teal,
            Some(AccountColor::Sand) => c.account_sand,
            _ => c.account_orange,
        };
        return badge.fill(color.alpha(0.14)).border(1.0, color.alpha(0.28)).child(agent_logo("claude", inner).color(color));
    };
    let (ground, ink) = match api.provider {
        ApiProvider::Anthropic => (c.tint_3, c.text_secondary),
        ApiProvider::Deepseek => (c.working.alpha(0.18), c.working),
        ApiProvider::Openrouter => (c.field, c.text),
        ApiProvider::Bedrock => (c.permission.alpha(0.18), c.permission),
        ApiProvider::Ollama | ApiProvider::Lmstudio => (c.tint_2, c.text_secondary),
        _ => (c.field, c.text_muted),
    };
    badge.fill(ground).child(icons::sized(icons::provider_icon(api.provider.as_str()), inner).color(ink))
}

/// The mark of Claude or of another agent, whatever the account.
pub fn runner_badge(provider: &str, size: f32, radius: f32, theme: &Theme) -> El {
    if provider == "claude" { account_badge(&AccountInfo::default(), size, radius, theme) } else { agent_badge(provider, size, radius, theme) }
}

fn agent_badge(cli: &str, size: f32, radius: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let color = match snowkite_core::rules::providers::base_of(cli).as_str() {
        "codex" => c.codex,
        "gemini" => c.gemini,
        "kimi" => c.kimi,
        "opencode" => c.opencode,
        _ => c.custom_agent,
    };
    let mark = agent_logo(cli, (size * 0.31).round() * 2.0).color(color);
    el().size(size, size).center().radius(radius).fill(color.alpha(0.14)).border(1.0, color.alpha(0.24)).child(mark).a11y_hidden()
}

enum Who<'a> {
    Account(&'a AccountInfo),
    Agent(String),
}

/// Who uses the tools: a Claude account, or another agent.
pub struct Runner<'a> {
    pub id: String,
    pub name: String,
    who: Who<'a>,
}

impl Runner<'_> {
    pub fn badge(&self, size: f32, radius: f32, theme: &Theme) -> El {
        match &self.who {
            Who::Account(account) => account_badge(account, size, radius, theme),
            Who::Agent(cli) => agent_badge(cli, size, radius, theme),
        }
    }
}

fn runners(app: &Snowkite) -> Vec<Runner<'_>> {
    let (accounts, preferences) = (app.state.accounts.accounts(), preferences(app));
    let mut all: Vec<Runner> = vec![];
    all.extend(accounts.iter().map(|account| Runner {
        id: account.id.clone(),
        name: if accounts.len() > 1 { account_name(account).to_owned() } else { "Claude".to_owned() },
        who: Who::Account(account),
    }));
    if !is_limited(&app.state.store) {
        let status = &app.state.store.home(None).worker_status;
        let ready = agent_clis(preferences.agents.as_deref().unwrap_or_default());
        let ready = ready.into_iter().filter(|cli| status.get(cli) == Some(&WorkerSignIn::Ready) && agent_on(cli, preferences));
        all.extend(ready.map(|cli| Runner { id: agent_runner(&cli), name: agent_name(&cli, preferences), who: Who::Agent(cli) }));
    }
    all
}

/// The page, for a frame.
pub struct Page<'a> {
    pub app: &'a Snowkite,
    pub theme: &'a Theme,
    pub state: Option<&'a ToolsState>,
    pub preferences: &'a Preferences,
    pub accounts: &'a [AccountInfo],
    pub runners: Vec<Runner<'a>>,
    pub github: Github,
    pub installed: Vec<ShownTool<'a>>,
    pub offered: Vec<&'static CatalogTool>,
    /// Claude Code is on this computer, or nobody knows yet
    pub claude: bool,
}

/// Whether a server runs on this computer, by a command.
pub fn is_local(one: &ShownTool) -> bool {
    let by_command = one.connected.is_some_and(|tool| tool.connections.iter().any(|each| each.way == Some(ConnectionWay::Command)));
    by_command || one.server.is_some_and(|server| server.kind == ToolKind::Local)
}

impl<'a> Page<'a> {
    pub fn new(app: &'a Snowkite) -> Self {
        let (state, preferences) = (app.state.tools.state(), preferences(app));
        let github = github_state(app.state.tools.forges(), preferences);
        let (installed, offered) = shown_tools(state, &github);
        Self {
            app,
            theme: &app.look.theme,
            state,
            preferences,
            accounts: app.state.accounts.accounts(),
            runners: runners(app),
            github,
            installed,
            offered,
            claude: app.state.store.home(None).claude.as_ref().is_none_or(|claude| claude.found),
        }
    }

    /// The tool of this key, installed or of the catalogue.
    pub fn shown(&self, key: &str) -> Option<ShownTool<'a>> {
        let offered = || TOOLS.iter().find(|tool| tool.id == key).map(|tool| ShownTool { key: key.to_owned(), tool: Some(tool), server: None, connected: None });
        self.installed.iter().find(|one| one.key == key).cloned().or_else(offered)
    }

    /// Whether the server of this name is being added or removed.
    pub fn working(&self, name: &str) -> bool {
        !name.is_empty() && self.state.is_some_and(|state| state.working.iter().any(|one| one == name))
    }

    /// Whether a server of the user's own, of this key, is on its way.
    pub fn waits_for(&self, key: &str) -> bool {
        self.working(key.strip_prefix("server:").unwrap_or(key))
    }

    pub fn summary(&self, one: &ShownTool) -> ToolSummary {
        if let Some(connected) = one.connected {
            return connected_summary(connected);
        }
        if let Some(server) = one.server {
            let ids: Vec<&str> = self.accounts.iter().map(|account| account.id.as_str()).collect();
            return if self.working(&server.name) { ToolSummary::Checking } else { summary_of(server, &ids, self.preferences.hidden_servers.as_ref()) };
        }
        match self.github.problem {
            None => ToolSummary::On,
            Some(GithubProblem::Checking) => ToolSummary::Checking,
            Some(_) => ToolSummary::SignedOut,
        }
    }

    pub fn serves(&self, one: &ShownTool, runner: &str) -> bool {
        if let Some(connected) = one.connected {
            return opens_for(connected, self.preferences.tool_uses.as_ref(), runner);
        }
        if let Some(server) = one.server {
            return accounts_with(server, self.accounts, self.preferences.hidden_servers.as_ref()).iter().any(|account| account.id == runner);
        }
        is_github(one.tool) && self.github.problem.is_none()
    }

    /// Whether anyone can use it now.
    pub fn live(&self, one: &ShownTool) -> bool {
        self.runners.iter().any(|runner| self.serves(one, &runner.id))
    }

    /// The logo of a tool Snowkite knows, which no picture takes the place of.
    pub fn known<'b>(&self, one: &'b ShownTool) -> Option<&'b str> {
        let recognised = || one.connected.map_or_else(|| one.server.and_then(|server| server.logo.as_deref()), |tool| tool.logo.as_deref());
        one.tool.map(|tool| tool.id).or_else(recognised)
    }

    /// Its logo, by name or as the picture chosen for it.
    pub fn mark<'b>(&'b self, one: &'b ShownTool) -> Option<&'b str> {
        let known = self.known(one);
        match &self.preferences.tool_logos {
            Some(chosen) => logo_of(one.server_name(), None, known, chosen),
            None => known,
        }
    }

    pub fn logo(&self, one: &ShownTool, size: Tile) -> El {
        tool_logo(self.mark(one), is_local(one), size, self.theme)
    }
}
