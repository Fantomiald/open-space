//! The tools of the Tools page: the catalogue of the MCP servers the app signs in to itself, and the rules of who sees
//! and uses which (shared/tools.ts).

use std::collections::BTreeMap;

use ureq::http::Uri;

use super::{js, once};
use crate::protocol::{ConnectedTool, ToolConnection, ToolKind, ToolServer, ToolStatus, ToolsState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCategory {
    Code,
    Project,
    Knowledge,
    Product,
}

pub const TOOL_CATEGORIES: [ToolCategory; 4] = [ToolCategory::Code, ToolCategory::Project, ToolCategory::Knowledge, ToolCategory::Product];

#[derive(Debug, Clone, Copy)]
pub struct Words {
    pub fr: &'static str,
    pub en: &'static str,
}

/// Requests that open the launcher ready to send.
#[derive(Debug, Clone, Copy)]
pub struct Asks {
    pub fr: &'static [&'static str],
    pub en: &'static [&'static str],
}

/// What "@" calls a tool, when it is not its name.
#[derive(Debug, Clone, Copy)]
pub struct Mention {
    pub name: &'static str,
    pub line: Words,
}

#[derive(Debug, Clone, Copy)]
pub struct CatalogTool {
    pub id: &'static str,
    pub name: Words,
    pub mentions: &'static [Mention],
    /// what it holds, in a few words
    pub line: Words,
    /// what an agent does with it
    pub about: Words,
    pub category: ToolCategory,
    /// its MCP server; none for GitHub, reached through `gh`
    pub url: Option<&'static str>,
    /// it only takes the apps it knows: Claude Code signs in to it, for Claude alone
    pub claude_only: bool,
    pub site: &'static str,
    pub asks: Asks,
}

pub const TOOLS: [CatalogTool; 13] = [
    CatalogTool {
        id: "github",
        name: Words { fr: "GitHub", en: "GitHub" },
        mentions: &[],
        line: Words { fr: "PR, issues et checks", en: "PRs, issues and checks" },
        about: Words {
            fr: "Snowkite suit tes pull requests et prévient l’agent quand un check casse ou qu’un avis tombe.",
            en: "Snowkite follows your pull requests and tells the agent when a check fails or a review comes in.",
        },
        category: ToolCategory::Code,
        url: None,
        claude_only: false,
        site: "https://github.com",
        asks: Asks {
            fr: &["Relis les pull requests qui m’attendent", "Répare les checks de ma dernière pull request", "Trie les nouvelles issues"],
            en: &["Review the pull requests waiting for me", "Fix the checks of my last pull request", "Sort the new issues"],
        },
    },
    CatalogTool {
        id: "sentry",
        name: Words { fr: "Sentry", en: "Sentry" },
        mentions: &[],
        line: Words { fr: "Les erreurs de tes apps", en: "Your apps’ errors" },
        about: Words { fr: "Ton agent lit l’erreur, trouve la cause et prépare le correctif.", en: "Your agent reads the error, finds the cause and prepares the fix." },
        category: ToolCategory::Code,
        url: Some("https://mcp.sentry.dev/mcp"),
        claude_only: false,
        site: "https://sentry.io",
        asks: Asks {
            fr: &["Corrige l’erreur Sentry la plus fréquente", "Qu’est-ce qui casse sur Sentry depuis hier ?", "Regroupe les erreurs Sentry qui ont la même cause"],
            en: &["Fix the most frequent Sentry error", "What has been breaking in Sentry since yesterday?", "Group the Sentry errors that share a cause"],
        },
    },
    CatalogTool {
        id: "vercel",
        name: Words { fr: "Vercel", en: "Vercel" },
        mentions: &[],
        line: Words { fr: "Déploiements et logs", en: "Deployments and logs" },
        about: Words { fr: "Ton agent suit tes déploiements et lit les logs quand ça casse.", en: "Your agent follows your deployments and reads the logs when one breaks." },
        category: ToolCategory::Code,
        url: Some("https://mcp.vercel.com"),
        claude_only: false,
        site: "https://vercel.com",
        asks: Asks {
            fr: &["Pourquoi mon dernier déploiement Vercel a échoué ?", "Lis les logs Vercel et dis-moi ce qui cloche"],
            en: &["Why did my last Vercel deployment fail?", "Read the Vercel logs and tell me what is wrong"],
        },
    },
    CatalogTool {
        id: "supabase",
        name: Words { fr: "Supabase", en: "Supabase" },
        mentions: &[],
        line: Words { fr: "Base et migrations", en: "Database and migrations" },
        about: Words { fr: "Ton agent lit le schéma de ta base avant d’écrire une requête.", en: "Your agent reads your database’s schema before writing a query." },
        category: ToolCategory::Code,
        url: Some("https://mcp.supabase.com/mcp"),
        claude_only: false,
        site: "https://supabase.com",
        asks: Asks {
            fr: &["Explique-moi le schéma de ma base Supabase", "Trouve les requêtes lentes de ma base Supabase"],
            en: &["Explain the schema of my Supabase database", "Find the slow queries of my Supabase database"],
        },
    },
    CatalogTool {
        id: "cloudflare",
        name: Words { fr: "Cloudflare", en: "Cloudflare" },
        mentions: &[],
        line: Words { fr: "Workers, DNS et cache", en: "Workers, DNS and cache" },
        about: Words { fr: "Ton agent gère tes Workers, tes domaines et leur cache.", en: "Your agent handles your Workers, your domains and their cache." },
        category: ToolCategory::Code,
        url: Some("https://mcp.cloudflare.com/mcp"),
        claude_only: false,
        site: "https://www.cloudflare.com",
        asks: Asks {
            fr: &["Quel Worker Cloudflare renvoie des erreurs ?", "Vérifie les DNS de mon domaine sur Cloudflare"],
            en: &["Which Cloudflare Worker returns errors?", "Check my domain’s DNS on Cloudflare"],
        },
    },
    CatalogTool {
        id: "gitlab",
        name: Words { fr: "GitLab", en: "GitLab" },
        mentions: &[],
        line: Words { fr: "MR et pipelines", en: "MRs and pipelines" },
        about: Words {
            fr: "Ton agent lit tes merge requests et suit leurs pipelines, sur gitlab.com.",
            en: "Your agent reads your merge requests and follows their pipelines, on gitlab.com.",
        },
        category: ToolCategory::Code,
        url: Some("https://gitlab.com/api/v4/mcp"),
        claude_only: false,
        site: "https://gitlab.com",
        asks: Asks {
            fr: &["Relis les merge requests GitLab qui m’attendent", "Pourquoi mon pipeline GitLab a échoué ?"],
            en: &["Review the GitLab merge requests waiting for me", "Why did my GitLab pipeline fail?"],
        },
    },
    CatalogTool {
        id: "linear",
        name: Words { fr: "Linear", en: "Linear" },
        mentions: &[],
        line: Words { fr: "Tickets et cycles", en: "Issues and cycles" },
        about: Words { fr: "Donne un ticket à ton agent: il le lit, le code, et met Linear à jour.", en: "Give your agent an issue: it reads it, codes it and updates Linear." },
        category: ToolCategory::Project,
        url: Some("https://mcp.linear.app/mcp"),
        claude_only: false,
        site: "https://linear.app",
        asks: Asks {
            fr: &["Prends mon ticket Linear le plus urgent", "Résume le cycle Linear en cours", "Crée un ticket Linear pour ce bug: "],
            en: &["Take my most urgent Linear issue", "Sum up the current Linear cycle", "Create a Linear issue for this bug: "],
        },
    },
    CatalogTool {
        id: "atlassian",
        name: Words { fr: "Jira et Confluence", en: "Jira and Confluence" },
        mentions: &[
            Mention { name: "Jira", line: Words { fr: "Tickets et sprints", en: "Issues and sprints" } },
            Mention { name: "Confluence", line: Words { fr: "Pages", en: "Pages" } },
        ],
        line: Words { fr: "Tickets et pages", en: "Issues and pages" },
        about: Words {
            fr: "Donne un ticket à ton agent: il le lit, le code, et le fait avancer dans le sprint.",
            en: "Give your agent an issue: it reads it, codes it and moves it along the sprint.",
        },
        category: ToolCategory::Project,
        url: Some("https://mcp.atlassian.com/v2/mcp"),
        claude_only: false,
        site: "https://www.atlassian.com",
        asks: Asks {
            fr: &["Prends mon prochain ticket Jira", "Où en est le sprint Jira ?", "Trouve la page Confluence sur "],
            en: &["Take my next Jira issue", "Where does the Jira sprint stand?", "Find the Confluence page about "],
        },
    },
    CatalogTool {
        id: "notion",
        name: Words { fr: "Notion", en: "Notion" },
        mentions: &[],
        line: Words { fr: "Pages et bases", en: "Pages and databases" },
        about: Words { fr: "Tes specs et tes notes deviennent le contexte de tes sessions.", en: "Your specs and notes become the context of your sessions." },
        category: ToolCategory::Knowledge,
        url: Some("https://mcp.notion.com/mcp"),
        claude_only: false,
        site: "https://www.notion.com",
        asks: Asks {
            fr: &["Code la feature décrite dans cette page Notion: ", "Cherche dans Notion ce qu’on a décidé sur "],
            en: &["Code the feature described in this Notion page: ", "Search Notion for what we decided about "],
        },
    },
    CatalogTool {
        id: "figma",
        name: Words { fr: "Figma", en: "Figma" },
        mentions: &[],
        line: Words { fr: "Maquettes et variables", en: "Designs and variables" },
        about: Words { fr: "Ton agent lit la maquette elle-même: tailles, couleurs et textes exacts.", en: "Your agent reads the design itself: exact sizes, colors and texts." },
        category: ToolCategory::Knowledge,
        url: Some("https://mcp.figma.com/mcp"),
        claude_only: true,
        site: "https://www.figma.com",
        asks: Asks { fr: &["Code cet écran Figma: ", "Compare la page à sa maquette Figma: "], en: &["Code this Figma screen: ", "Compare the page with its Figma design: "] },
    },
    CatalogTool {
        id: "airtable",
        name: Words { fr: "Airtable", en: "Airtable" },
        mentions: &[],
        line: Words { fr: "Bases, tables et fiches", en: "Bases, tables and records" },
        about: Words { fr: "Ton agent lit tes bases et y range ce qu’il trouve.", en: "Your agent reads your bases and files what it finds in them." },
        category: ToolCategory::Knowledge,
        url: Some("https://mcp.airtable.com/mcp"),
        claude_only: false,
        site: "https://airtable.com",
        asks: Asks { fr: &["Résume ma base Airtable ", "Ajoute une fiche dans Airtable pour "], en: &["Sum up my Airtable base ", "Add an Airtable record for "] },
    },
    CatalogTool {
        id: "posthog",
        name: Words { fr: "PostHog", en: "PostHog" },
        mentions: &[],
        line: Words { fr: "Usage, tunnels et tests A/B", en: "Usage, funnels and A/B tests" },
        about: Words { fr: "Ton agent vérifie si ce qu’il a codé sert vraiment.", en: "Your agent checks whether what it coded is really used." },
        category: ToolCategory::Product,
        url: Some("https://mcp.posthog.com/mcp"),
        claude_only: false,
        site: "https://posthog.com",
        asks: Asks {
            fr: &["Où est-ce qu’on perd les gens, d’après PostHog ?", "Cette feature est utilisée, d’après PostHog ?"],
            en: &["Where do we lose people, according to PostHog?", "Is this feature used, according to PostHog?"],
        },
    },
    CatalogTool {
        id: "stripe",
        name: Words { fr: "Stripe", en: "Stripe" },
        mentions: &[],
        line: Words { fr: "Paiements et abonnements", en: "Payments and subscriptions" },
        about: Words {
            fr: "Paiements, clients et abonnements, sans quitter ta session. Stripe redemande une connexion tous les 14 jours.",
            en: "Payments, customers and subscriptions, without leaving your session. Stripe asks you to sign in again every 14 days.",
        },
        category: ToolCategory::Product,
        url: Some("https://mcp.stripe.com"),
        claude_only: false,
        site: "https://stripe.com",
        asks: Asks {
            fr: &["Pourquoi ce paiement Stripe a échoué ? ", "Compte mes abonnements Stripe actifs"],
            en: &["Why did this Stripe payment fail? ", "Count my active Stripe subscriptions"],
        },
    },
];

shape!(
    /// What names an MCP server, as Claude Code takes it.
    pub fn is_server_name = r"^[A-Za-z0-9_-]{1,64}$"
);
pub const MAX_SERVER_URL: usize = 500;

/// Its scheme, its host with the port when not the scheme's own, its path and query; none when not http(s) with a host.
fn parts_of(url: &str) -> Option<(&str, String, String)> {
    let parsed: Uri = url.parse().ok()?;
    let scheme = match parsed.scheme_str()?.to_ascii_lowercase().as_str() {
        "http" => "http",
        "https" => "https",
        _ => return None,
    };
    let authority = parsed.authority()?;
    if authority.as_str().contains('@') || authority.host().is_empty() {
        return None;
    }
    let mut host = authority.host().to_ascii_lowercase();
    if let Some(port) = authority.port_u16().filter(|&port| port != if scheme == "http" { 80 } else { 443 }) {
        host = format!("{host}:{port}");
    }
    Some((scheme, host, parsed.path_and_query().map_or_else(|| "/".to_owned(), ToString::to_string)))
}

/// The address of a server the user adds: http(s), without a user name, a password nor a fragment.
// ponytail: a host outside ASCII is refused where the page would write it in punycode; the `url` crate if one is met
pub fn server_url(raw: &str) -> Option<String> {
    let url = js::trim(raw);
    if js::len(raw) > MAX_SERVER_URL || url.contains(js::is_space) || url.split_once('#').is_some_and(|(_, fragment)| !fragment.is_empty()) {
        return None;
    }
    let (scheme, host, path) = parts_of(url.trim_end_matches('#'))?;
    Some(format!("{scheme}://{host}{path}"))
}

/// The tool of the catalogue a server's address belongs to: its host is enough.
pub fn tool_of_url(url: &str) -> Option<&'static str> {
    let host = parts_of(url)?.1;
    TOOLS.iter().find(|tool| tool.url.and_then(parts_of).is_some_and(|own| own.1 == host)).map(|tool| tool.id)
}

pub const MAX_LABEL: usize = 40;

shape!(pub fn is_connection_id = r"^[a-f0-9]{16}$");

pub fn clean_label(value: &str) -> String {
    js::head(&js::squeeze(value), MAX_LABEL)
}

/// Who uses the tools: a Claude account, by its id, or another agent ([`agent_runner`]).
pub fn agent_runner(cli: &str) -> String {
    format!("agent:{cli}")
}

pub const NO_CONNECTION: &str = "off";
/// The connection each runner uses of each tool, by runner then tool name, or [`NO_CONNECTION`]; left out: the first one.
pub type ToolUses = BTreeMap<String, BTreeMap<String, String>>;

fn picked<'a>(uses: Option<&'a ToolUses>, runner: &str, name: &str) -> Option<&'a str> {
    uses?.get(runner)?.get(name).map(String::as_str)
}

/// The connection `runner` uses of a tool: the one chosen while it exists, else the first; none when it is turned off.
pub fn connection_for<'a>(tool: &'a ConnectedTool, uses: Option<&ToolUses>, runner: &str) -> Option<&'a ToolConnection> {
    let chosen = picked(uses, runner, &tool.name);
    if chosen == Some(NO_CONNECTION) {
        return None;
    }
    tool.connections.iter().find(|one| Some(one.id.as_str()) == chosen).or_else(|| tool.connections.first())
}

pub fn choose_connection(uses: Option<&ToolUses>, runner: &str, name: &str, chosen: Option<&str>) -> ToolUses {
    let mut next = uses.cloned().unwrap_or_default();
    let mut own = next.remove(runner).unwrap_or_default();
    match chosen {
        Some(chosen) => own.insert(name.to_owned(), chosen.to_owned()),
        None => own.remove(name),
    };
    if !own.is_empty() {
        next.insert(runner.to_owned(), own);
    }
    next
}

/// Those of `runners` that used a connection now gone lose the tool, rather than write to another company's without a word.
pub fn leave_connection(uses: Option<&ToolUses>, runners: &[&str], connection: &str, name: &str, first: bool) -> ToolUses {
    let all = once(runners.iter().map(|&runner| runner.to_owned()).chain(uses.into_iter().flat_map(|uses| uses.keys().cloned())));
    all.into_iter().fold(uses.cloned().unwrap_or_default(), |left, runner| {
        let used = picked(Some(&left), &runner, name);
        if used == Some(connection) || (used.is_none() && first) { choose_connection(Some(&left), &runner, name, Some(NO_CONNECTION)) } else { left }
    })
}

/// The same without a tool that is gone, or without a runner that is.
pub fn forget_uses(uses: Option<&ToolUses>, name: Option<&str>, runner: Option<&str>) -> ToolUses {
    let mut left = uses.cloned().unwrap_or_default();
    left.retain(|who, own| {
        own.retain(|tool, _| Some(tool.as_str()) != name);
        Some(who.as_str()) != runner && !own.is_empty()
    });
    left
}

/// The servers each account does not see, by account id; an account left out sees them all.
pub type HiddenServers = BTreeMap<String, Vec<String>>;

pub fn hidden_on<'a>(hidden: Option<&'a HiddenServers>, account: &str) -> &'a [String] {
    hidden.and_then(|hidden| hidden.get(account)).map_or(&[], Vec::as_slice)
}

pub fn hide_server(hidden: Option<&HiddenServers>, account: &str, server: &str, hide: bool) -> HiddenServers {
    let mut names: Vec<String> = hidden_on(hidden, account).iter().filter(|name| *name != server).cloned().collect();
    if hide {
        names.push(server.to_owned());
    }
    let mut next = hidden.cloned().unwrap_or_default();
    if names.is_empty() {
        next.remove(account);
    } else {
        next.insert(account.to_owned(), names);
    }
    next
}

/// The same without a server that is gone, or without an account that is.
pub fn forget_hidden(hidden: Option<&HiddenServers>, server: Option<&str>, account: Option<&str>) -> HiddenServers {
    let mut left = hidden.cloned().unwrap_or_default();
    left.retain(|who, names| {
        names.retain(|name| Some(name.as_str()) != server);
        Some(who.as_str()) != account && !names.is_empty()
    });
    left
}

/// Whether Claude Code's own server gives way to a tool the app is signed in to.
fn replaced(server: &ToolServer, connected: &[ConnectedTool]) -> bool {
    connected.iter().any(|one| !one.connections.is_empty() && (one.name == server.name || (one.tool.is_some() && one.tool == server.tool)))
}

/// A server a session has.
#[derive(Debug, Clone, PartialEq)]
pub struct Served {
    pub name: String,
    pub tool: Option<String>,
    pub logo: Option<String>,
}

/// The servers a session of `runner` has: the tools the app hands it, then Claude Code's own for a Claude account.
pub fn servers_of(state: &ToolsState, runner: &str, claude: bool, uses: Option<&ToolUses>, hidden: Option<&HiddenServers>) -> Vec<Served> {
    let handed = state.connected.iter().filter(|one| connection_for(one, uses, runner).is_some()).map(|one| Served {
        name: one.name.clone(),
        tool: one.tool.clone(),
        logo: one.logo.clone(),
    });
    let own = state.servers.iter().filter(|server| claude && !replaced(server, &state.connected) && !hidden_on(hidden, runner).contains(&server.name)).map(|server| Served {
        name: server.name.clone(),
        tool: server.tool.clone(),
        logo: server.logo.clone(),
    });
    handed.chain(own).collect()
}

/// Claude Code's servers a Claude account starts without: those turned off for it, and those the app takes the place of.
pub fn denied_servers(state: &ToolsState, account: &str, hidden: Option<&HiddenServers>) -> Vec<String> {
    let taken = state.servers.iter().filter(|server| replaced(server, &state.connected)).map(|server| server.name.clone());
    once(hidden_on(hidden, account).iter().cloned().chain(taken))
}

/// A tool "@" can name in a message: `server` none for GitHub.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedTool {
    pub name: String,
    pub tool: Option<String>,
    pub server: Option<String>,
    pub logo: Option<String>,
}

/// The tools "@" can name: GitHub when it is on, then the servers ([`servers_of`]), each by a name of its own.
pub fn named_tools(servers: &[Served], github: bool) -> Vec<NamedTool> {
    let mut named: Vec<NamedTool> = Vec::new();
    if github {
        named.push(NamedTool { name: "GitHub".into(), tool: Some("github".into()), server: None, logo: None });
    }
    for server in servers {
        let tool = TOOLS.iter().find(|tool| Some(tool.id) == server.tool.as_deref());
        let own: Vec<&str> = match tool {
            Some(tool) if tool.mentions.is_empty() => vec![tool.name.en],
            Some(tool) => tool.mentions.iter().map(|mention| mention.name).collect(),
            None => Vec::new(),
        };
        let mut free: Vec<String> = own.into_iter().filter(|name| !named.iter().any(|one| one.name == *name)).map(str::to_owned).collect();
        if free.is_empty() {
            free.push(server.name.clone());
        }
        named.extend(free.into_iter().map(|name| NamedTool { name, tool: server.tool.clone(), server: Some(server.name.clone()), logo: server.logo.clone() }));
    }
    named
}

/// Those a session's name does not hide: "@Linear" is the session called Linear when there is one, but not one only
/// tagged so. `sessions`: each one's name and title.
pub fn tools_not_sessions<'a>(tools: &[NamedTool], sessions: impl IntoIterator<Item = (&'a str, Option<&'a str>)>) -> Vec<NamedTool> {
    let taken: std::collections::HashSet<String> = sessions.into_iter().flat_map(|(name, title)| [Some(name), title]).flatten().map(str::to_lowercase).collect();
    tools.iter().filter(|tool| !taken.contains(&tool.name.to_lowercase())).cloned().collect()
}

/// A tool at a glance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSummary {
    Local,
    Off,
    Busy,
    Checking,
    SignedOut,
    Failed,
    On,
    /// some accounts have it: `waiting` when another one could still sign in
    Some {
        on: usize,
        of: usize,
        waiting: bool,
    },
    /// several connections, all signed in
    Connections {
        count: usize,
    },
}

/// Over the accounts the user has.
pub fn summary_of(server: &ToolServer, accounts: &[&str], hidden: Option<&HiddenServers>) -> ToolSummary {
    let seen: Vec<&str> = accounts.iter().copied().filter(|id| !hidden_on(hidden, id).contains(&server.name)).collect();
    if seen.is_empty() {
        return ToolSummary::Off;
    }
    if server.kind == ToolKind::Local {
        return ToolSummary::Local;
    }
    // an account not read yet is being checked
    let states: Vec<Option<&ToolStatus>> = seen.iter().map(|id| server.accounts.get(*id).map_or(Some(&ToolStatus::Checking), |one| one.status.as_ref())).collect();
    if seen.iter().any(|id| server.accounts.get(*id).is_some_and(|one| one.busy.is_some())) {
        return ToolSummary::Busy;
    }
    if states.contains(&Some(&ToolStatus::Checking)) {
        return ToolSummary::Checking;
    }
    let on = states.iter().filter(|state| **state == Some(&ToolStatus::Connected)).count();
    if on == accounts.len() {
        ToolSummary::On
    } else if on > 0 {
        ToolSummary::Some { on, of: accounts.len(), waiting: on < seen.len() }
    } else if states.contains(&Some(&ToolStatus::SignedOut)) {
        ToolSummary::SignedOut
    } else {
        ToolSummary::Failed
    }
}

/// A tool the app is signed in to, over its connections.
pub fn connected_summary(tool: &ConnectedTool) -> ToolSummary {
    let connections = &tool.connections;
    let all = |status: ToolStatus| connections.iter().all(|one| one.status == status);
    let some = |status: ToolStatus| connections.iter().any(|one| one.status == status);
    if connections.iter().any(|one| one.waiting.is_some()) {
        ToolSummary::Busy
    } else if some(ToolStatus::Checking) {
        ToolSummary::Checking
    } else if all(ToolStatus::Connected) {
        if connections.len() > 1 { ToolSummary::Connections { count: connections.len() } } else { ToolSummary::On }
    } else if some(ToolStatus::SignedOut) {
        ToolSummary::SignedOut
    } else {
        ToolSummary::Failed
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::protocol::{ConnectedTool, LoginStep, ToolConnection, ToolKind, ToolOnAccount, ToolServer, ToolStatus, ToolWaiting};
    use crate::rules::triggers::is_own_server;

    fn server(name: &str, tool: Option<&str>) -> ToolServer {
        ToolServer { name: name.into(), kind: ToolKind::Remote, tool: tool.map(str::to_owned), ..Default::default() }
    }

    fn server_ref(server: &ToolServer) -> Served {
        Served { name: server.name.clone(), tool: server.tool.clone(), logo: server.logo.clone() }
    }

    fn map<const N: usize>(entries: [(&str, &str); N]) -> BTreeMap<String, String> {
        entries.map(|(key, value)| (key.to_owned(), value.to_owned())).into()
    }

    fn hidden<const N: usize>(entries: [(&str, &[&str]); N]) -> HiddenServers {
        entries.map(|(account, names)| (account.to_owned(), names.iter().map(|&name| name.to_owned()).collect())).into()
    }

    /// gives each a name of its own, a server that is a copy or the user’s under its server name
    #[test]
    fn gives_each_a_name_of_its_own() {
        let servers: Vec<Served> =
            [server("linear", Some("linear")), server("linear-2", Some("linear")), server("jira", Some("atlassian")), server("mine", None)].iter().map(server_ref).collect();
        let named = named_tools(&servers, true);
        let rows: Vec<(&str, Option<&str>, Option<&str>)> = named.iter().map(|tool| (tool.name.as_str(), tool.tool.as_deref(), tool.server.as_deref())).collect();
        assert_eq!(
            rows,
            [
                ("GitHub", Some("github"), None),
                ("Linear", Some("linear"), Some("linear")),
                ("linear-2", Some("linear"), Some("linear-2")),
                ("Jira", Some("atlassian"), Some("jira")),
                ("Confluence", Some("atlassian"), Some("jira")),
                ("mine", None, Some("mine"))
            ]
        );
    }

    /// leaves its name to a session called that way
    #[test]
    fn leaves_its_name_to_a_session() {
        let tools = named_tools(&[server_ref(&server("linear", Some("linear"))), server_ref(&server("sentry", Some("sentry")))], false);
        let kept: Vec<String> = tools_not_sessions(&tools, [("Iris", Some("LINEAR"))]).into_iter().map(|tool| tool.name).collect();
        assert_eq!(kept, ["Sentry"]);
    }

    /// names each once, under a name Claude Code takes, at an https address without a key
    #[test]
    fn names_each_tool_once() {
        let ids: std::collections::BTreeSet<&str> = TOOLS.iter().map(|tool| tool.id).collect();
        assert_eq!(ids.len(), TOOLS.len());
        for tool in TOOLS {
            assert!(is_server_name(tool.id) && !is_own_server(tool.id), "{}", tool.id);
            assert!(TOOL_CATEGORIES.contains(&tool.category), "{}", tool.id);
            if let Some(url) = tool.url {
                assert!(server_url(url).is_some() && url.starts_with("https://") && !url.contains('?'), "{}", tool.id);
                assert_eq!(tool_of_url(url), Some(tool.id));
            }
        }
        assert_eq!(TOOLS.iter().filter(|tool| tool.url.is_none()).map(|tool| tool.id).collect::<Vec<_>>(), ["github"]);
    }

    /// says everything in both languages, with something to ask
    #[test]
    fn says_everything_in_both_languages() {
        let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/tools.ts"));
        for tool in TOOLS {
            for words in [tool.name, tool.line, tool.about] {
                assert!(!words.fr.trim().is_empty() && !words.en.trim().is_empty(), "{}", tool.id);
            }
            assert!(tool.asks.fr.len() >= 2 && tool.asks.en.len() == tool.asks.fr.len(), "{}", tool.id);
            // and the words are main's
            for said in [tool.line.fr, tool.line.en, tool.about.fr, tool.about.en].into_iter().chain(tool.asks.fr.iter().chain(tool.asks.en).copied()) {
                assert!(source.contains(&format!("'{said}'")), "{said}");
            }
        }
        assert_eq!(TOOLS.len(), source.matches("    id: '").count());
    }

    /// knows a tool by its host, a project or an older version in the path
    #[test]
    fn knows_a_tool_by_its_host() {
        assert_eq!(tool_of_url("https://mcp.sentry.dev/mcp/acme/web"), Some("sentry"));
        assert_eq!(tool_of_url("https://mcp.atlassian.com/v1/mcp"), Some("atlassian"));
        assert_eq!(tool_of_url("https://evil.example/mcp.sentry.dev"), None);
        assert_eq!(tool_of_url("not an address"), None);
    }

    /// has a plain name
    #[test]
    fn has_a_plain_name() {
        for name in ["linear", "My_server-2", &"a".repeat(64)] {
            assert!(is_server_name(name), "{name}");
        }
        for name in ["", "a b", "a.b", "../x", &"a".repeat(65), "é"] {
            assert!(!is_server_name(name), "{name}");
        }
    }

    /// has an http(s) address, without a user, a password nor a fragment
    #[test]
    fn has_an_http_address() {
        assert_eq!(server_url(" https://mcp.example.com/mcp ").as_deref(), Some("https://mcp.example.com/mcp"));
        assert_eq!(server_url("http://127.0.0.1:3000/mcp").as_deref(), Some("http://127.0.0.1:3000/mcp"));
        let long = format!("https://x.com/{}", "a".repeat(500));
        for url in [
            "",
            "--scope",
            "ftp://x.com",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "https://me:key@x.com/mcp",
            "https://me@x.com",
            "https://x.com/#a",
            "https://x.com/a b",
            &long,
        ] {
            assert_eq!(server_url(url), None, "{url}");
        }
    }

    /// hides and shows one server for one account
    #[test]
    fn hides_and_shows_one_server() {
        let one = hide_server(None, "work", "linear", true);
        assert_eq!(one, hidden([("work", &["linear"])]));
        let two = hide_server(Some(&hide_server(Some(&one), "", "linear", true)), "work", "linear", true);
        assert_eq!(two, hidden([("", &["linear"]), ("work", &["linear"])]), "the main account has an empty id; never twice");
        assert_eq!(hide_server(Some(&two), "work", "linear", false), hidden([("", &["linear"])]));
        assert!(hidden_on(Some(&two), "constructor").is_empty());
    }

    /// forgets a server that is gone, or an account
    #[test]
    fn forgets_a_server_or_an_account() {
        let given = hidden([("work", &["linear", "notion"]), ("home", &["linear"])]);
        assert_eq!(forget_hidden(Some(&given), Some("linear"), None), hidden([("work", &["notion"])]));
        assert_eq!(forget_hidden(Some(&given), None, Some("work")), hidden([("home", &["linear"])]));
    }

    fn accounts<const N: usize>(tool: Option<&str>, entries: [(&str, ToolOnAccount); N]) -> ToolServer {
        ToolServer { accounts: entries.map(|(id, on)| (id.to_owned(), on)).into(), ..server("linear", tool) }
    }

    fn on(status: ToolStatus) -> ToolOnAccount {
        ToolOnAccount { status: Some(status), ..Default::default() }
    }

    /// is on when every account has it, else says how many
    #[test]
    fn is_on_when_every_account_has_it() {
        let both = ["", "work"];
        assert_eq!(summary_of(&accounts(Some("linear"), [("", on(ToolStatus::Connected))]), &[""], None), ToolSummary::On);
        let part = accounts(Some("linear"), [("", on(ToolStatus::Connected)), ("work", on(ToolStatus::SignedOut))]);
        assert_eq!(summary_of(&part, &both, None), ToolSummary::Some { on: 1, of: 2, waiting: true });
        assert_eq!(summary_of(&part, &both, Some(&hidden([("work", &["linear"])]))), ToolSummary::Some { on: 1, of: 2, waiting: false }, "the other is off on purpose");
    }

    /// asks to sign in, or says it does not answer
    #[test]
    fn asks_to_sign_in_or_says_it_does_not_answer() {
        let of = |server: ToolServer, ids: &[&str], hide: Option<HiddenServers>| summary_of(&server, ids, hide.as_ref());
        assert_eq!(of(accounts(Some("linear"), [("", on(ToolStatus::SignedOut))]), &[""], None), ToolSummary::SignedOut);
        assert_eq!(of(accounts(Some("linear"), [("", on(ToolStatus::Failed))]), &[""], None), ToolSummary::Failed);
        assert_eq!(of(accounts(Some("linear"), [("", on(ToolStatus::Failed)), ("work", on(ToolStatus::SignedOut))]), &["", "work"], None), ToolSummary::SignedOut);
        assert_eq!(of(accounts(Some("linear"), [("", on(ToolStatus::SignedOut))]), &[""], Some(hidden([("", &["linear"])]))), ToolSummary::Off);
    }

    /// waits for what is read, and never judges a command of this computer
    #[test]
    fn waits_for_what_is_read() {
        assert_eq!(summary_of(&accounts(Some("linear"), []), &[""], None), ToolSummary::Checking, "an account just added");
        let login = ToolOnAccount { status: Some(ToolStatus::SignedOut), busy: Some(LoginStep::Login), problem: None };
        assert_eq!(summary_of(&accounts(Some("linear"), [("", login)]), &[""], None), ToolSummary::Busy);
        let local = ToolServer { kind: ToolKind::Local, ..accounts(None, [("", ToolOnAccount::default())]) };
        assert_eq!(summary_of(&local, &[""], None), ToolSummary::Local);
    }

    fn connection(id: &str) -> ToolConnection {
        ToolConnection { id: id.into(), status: ToolStatus::Connected, ..Default::default() }
    }

    fn jira(connections: Vec<ToolConnection>) -> ConnectedTool {
        ConnectedTool { name: "atlassian".into(), tool: Some("atlassian".into()), logo: None, connections }
    }

    fn uses<const N: usize>(entries: [(&str, &str); N]) -> ToolUses {
        entries.map(|(runner, use_)| (runner.to_owned(), map([("atlassian", use_)]))).into()
    }

    /// gives each account or agent the one chosen, else the first, else none
    #[test]
    fn gives_each_the_one_chosen() {
        let codex = agent_runner("codex");
        let tool = jira(vec![connection("acme"), connection("nova")]);
        let chosen = choose_connection(Some(&choose_connection(None, "work", "atlassian", Some("nova"))), &codex, "atlassian", Some(NO_CONNECTION));
        let used = |tool: &ConnectedTool, runner: &str| connection_for(tool, Some(&chosen), runner).map(|one| one.id.clone());
        assert_eq!(["", "work", &codex].map(|runner| used(&tool, runner)), [Some("acme".into()), Some("nova".into()), None]);
        assert_eq!(used(&jira(vec![connection("acme")]), "work"), Some("acme".into()), "the one chosen is gone");
        assert_eq!(used(&tool, "constructor"), Some("acme".into()));
        assert_eq!(choose_connection(Some(&chosen), &codex, "atlassian", None), uses([("work", "nova")]));
        assert_eq!(forget_uses(Some(&chosen), Some("atlassian"), None), ToolUses::new());
        assert_eq!(forget_uses(Some(&chosen), None, Some(&codex)), uses([("work", "nova")]));
    }

    /// leaves without the tool those whose connection is gone, never on another company’s
    #[test]
    fn leaves_without_the_tool() {
        let codex = agent_runner("codex");
        let given = uses([("work", "nova"), (&codex, "acme")]);
        let runners = ["", "work", &codex];
        assert_eq!(leave_connection(Some(&given), &runners, "nova", "atlassian", false), uses([("work", "off"), (&codex, "acme")]));
        assert_eq!(leave_connection(Some(&given), &runners, "acme", "atlassian", true), uses([("", "off"), ("work", "nova"), (&codex, "off")]));
    }

    /// takes the place of Claude Code’s own server, turned off or not
    #[test]
    fn takes_the_place_of_the_own_server() {
        let state = ToolsState {
            servers: vec![server("my-jira", Some("atlassian")), server("figma", Some("figma"))],
            connected: vec![jira(vec![connection("acme"), connection("nova")])],
            working: vec![],
        };
        let names = |runner: &str, claude: bool, given: ToolUses| servers_of(&state, runner, claude, Some(&given), None).into_iter().map(|one| one.name).collect::<Vec<_>>();
        assert_eq!(names("", true, ToolUses::new()), ["atlassian", "figma"]);
        assert_eq!(names(&agent_runner("codex"), false, ToolUses::new()), ["atlassian"], "Claude Code’s own stay Claude’s");
        assert_eq!(names("", true, uses([("", NO_CONNECTION)])), ["figma"]);
        assert_eq!(denied_servers(&state, "", Some(&hidden([("", &["figma"])]))), ["figma", "my-jira"]);
    }

    /// sums them up
    #[test]
    fn sums_them_up() {
        assert_eq!(connected_summary(&jira(vec![connection("acme"), connection("nova")])), ToolSummary::Connections { count: 2 });
        assert_eq!(connected_summary(&jira(vec![connection("acme")])), ToolSummary::On);
        let out = ToolConnection { status: ToolStatus::SignedOut, ..connection("nova") };
        assert_eq!(connected_summary(&jira(vec![connection("acme"), out])), ToolSummary::SignedOut);
        let waiting = ToolConnection { waiting: Some(ToolWaiting { link: None }), ..connection("acme") };
        assert_eq!(connected_summary(&jira(vec![waiting])), ToolSummary::Busy);
    }

    #[test]
    fn a_label_is_one_line_cut_short() {
        assert_eq!(clean_label("  Acme \n  Inc  "), "Acme Inc");
        assert_eq!(clean_label(&"a".repeat(50)).len(), MAX_LABEL);
        assert!(is_connection_id("0123456789abcdef") && !is_connection_id("0123456789ABCDEF") && !is_connection_id("x"));
    }
}
