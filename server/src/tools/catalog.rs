//! The part of shared/tools.ts the server reads: the catalogue of official remote MCP servers (the words the page shows
//! beside each stay the page's), which connection each account or agent uses, what a session has and what "@" can name.

use shared::accounts::tools::{NO_CONNECTION, TOOL_LOGOS};
use shared::types::{ConnectedTool, HiddenServers, Record, ToolServer, ToolUses};
use url::Url;

/// Logos another name stands for.
const OTHER_NAMES: [(&str, &str); 34] = [
    ("jira", "atlassian"),
    ("confluence", "atlassian"),
    ("sonar", "sonarqube"),
    ("sonarcloud", "sonarqube"),
    ("postgres", "postgresql"),
    ("mongo", "mongodb"),
    ("gtm", "googletagmanager"),
    ("ga4", "googleanalytics"),
    ("gsc", "googlesearchconsole"),
    ("searchconsole", "googlesearchconsole"),
    ("gcp", "googlecloud"),
    ("gcloud", "googlecloud"),
    ("googlebigquery", "bigquery"),
    ("gdrive", "googledrive"),
    ("gcal", "googlecalendar"),
    ("gsheets", "googlesheets"),
    ("gdocs", "googledocs"),
    ("chrome", "googlechrome"),
    ("chromedevtools", "googlechrome"),
    ("k8s", "kubernetes"),
    ("elastic", "elasticsearch"),
    ("metaads", "meta"),
    ("microsoftazure", "azure"),
    ("githubcopilot", "github"),
    ("hf", "huggingface"),
    ("scrapegraphai", "scrapegraph"),
    ("cockroachlabs", "cockroachdb"),
    ("tailwind", "tailwindcss"),
    ("next", "nextjs"),
    ("apollo", "apollographql"),
    ("onepassword", "1password"),
    ("asc", "appstore"),
    ("appstoreconnect", "appstore"),
    ("twitter", "x"),
];

/// Everyday words too: they name a tool only as a server's whole name, or as its site.
const COMMON_WORDS: [&str; 40] = [
    "android",
    "apple",
    "argo",
    "asc",
    "box",
    "cal",
    "chroma",
    "chrome",
    "claude",
    "coda",
    "convex",
    "elastic",
    "fal",
    "fly",
    "ghost",
    "git",
    "google",
    "loom",
    "make",
    "meta",
    "microsoft",
    "monday",
    "next",
    "npm",
    "outlook",
    "paddle",
    "payload",
    "python",
    "render",
    "segment",
    "sketch",
    "square",
    "swift",
    "teams",
    "threads",
    "unity",
    "vault",
    "wise",
    "x",
    "zoom",
];
const FILLER: [&str; 4] = ["mcp", "server", "official", "remote"];
/// Where anyone puts a server of their own: the address then says nothing of the tool.
const HOSTING: [&str; 11] =
    [".vercel.app", ".netlify.app", ".railway.app", ".github.io", ".gitlab.io", ".fly.dev", ".supabase.co", ".amazonaws.com", ".azurewebsites.net", ".mintlify.app", ".hf.space"];

pub struct CatalogTool {
    pub id: &'static str,
    pub name: &'static str,
    /// what "@" calls it, when it is not its name
    pub mentions: &'static [&'static str],
    /// its MCP server; None for GitHub, reached through `gh`
    pub url: Option<&'static str>,
    /// it only takes the apps it knows: Claude Code signs in to it, for Claude alone
    pub claude_only: bool,
    pub site: &'static str,
}

pub const TOOLS: [CatalogTool; 13] = [
    CatalogTool { id: "github", name: "GitHub", mentions: &[], url: None, claude_only: false, site: "https://github.com" },
    CatalogTool { id: "sentry", name: "Sentry", mentions: &[], url: Some("https://mcp.sentry.dev/mcp"), claude_only: false, site: "https://sentry.io" },
    CatalogTool { id: "vercel", name: "Vercel", mentions: &[], url: Some("https://mcp.vercel.com"), claude_only: false, site: "https://vercel.com" },
    CatalogTool { id: "supabase", name: "Supabase", mentions: &[], url: Some("https://mcp.supabase.com/mcp"), claude_only: false, site: "https://supabase.com" },
    CatalogTool { id: "cloudflare", name: "Cloudflare", mentions: &[], url: Some("https://mcp.cloudflare.com/mcp"), claude_only: false, site: "https://www.cloudflare.com" },
    CatalogTool { id: "gitlab", name: "GitLab", mentions: &[], url: Some("https://gitlab.com/api/v4/mcp"), claude_only: false, site: "https://gitlab.com" },
    CatalogTool { id: "linear", name: "Linear", mentions: &[], url: Some("https://mcp.linear.app/mcp"), claude_only: false, site: "https://linear.app" },
    CatalogTool {
        id: "atlassian",
        name: "Jira and Confluence",
        mentions: &["Jira", "Confluence"],
        url: Some("https://mcp.atlassian.com/v2/mcp"),
        claude_only: false,
        site: "https://www.atlassian.com",
    },
    CatalogTool { id: "notion", name: "Notion", mentions: &[], url: Some("https://mcp.notion.com/mcp"), claude_only: false, site: "https://www.notion.com" },
    CatalogTool { id: "figma", name: "Figma", mentions: &[], url: Some("https://mcp.figma.com/mcp"), claude_only: true, site: "https://www.figma.com" },
    CatalogTool { id: "airtable", name: "Airtable", mentions: &[], url: Some("https://mcp.airtable.com/mcp"), claude_only: false, site: "https://airtable.com" },
    CatalogTool { id: "posthog", name: "PostHog", mentions: &[], url: Some("https://mcp.posthog.com/mcp"), claude_only: false, site: "https://posthog.com" },
    CatalogTool { id: "stripe", name: "Stripe", mentions: &[], url: Some("https://mcp.stripe.com"), claude_only: false, site: "https://stripe.com" },
];

/// The tool of the catalogue a server's address belongs to: its host is enough (a project in its path, an older version).
pub fn tool_of_url(url: &str) -> Option<&'static str> {
    let host = |address: &str| Url::parse(address).ok().and_then(|url| Some(format!("{}:{}", url.host_str()?.to_lowercase(), url.port().unwrap_or_default())));
    let asked = host(url)?;
    TOOLS.iter().find(|tool| tool.url.and_then(host).as_ref() == Some(&asked)).map(|tool| tool.id)
}

pub fn catalog_tool(id: &str) -> Option<&'static CatalogTool> {
    TOOLS.iter().find(|tool| tool.id == id)
}

/// The shipped logo of a server the user added, by its address's site, else by its name ("revenuecat", "my-growthbook-mcp",
/// "work-google-drive").
pub fn known_logo(name: &str, url: Option<&str>) -> Option<&'static str> {
    let named = |word: &str| {
        let name = OTHER_NAMES.iter().find(|(other, _)| *other == word).map_or(word, |(_, name)| name);
        TOOL_LOGOS.into_iter().find(|logo| *logo == name)
    };
    // the name before the last dot of the host: `revenuecat` of mcp.revenuecat.ai
    let host = url.and_then(|url| Url::parse(url).ok()).and_then(|url| url.host_str().map(str::to_lowercase));
    let host = host.filter(|host| !HOSTING.iter().any(|hosting| host.ends_with(hosting))).unwrap_or_default();
    let site = host.rsplit('.').nth(1).unwrap_or_default();
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).filter(|word| !word.is_empty() && !FILLER.contains(word)).collect();
    let parts = [3, 2, 1].into_iter().flat_map(|size| words.windows(size).map(<[&str]>::concat)).filter(|part| !COMMON_WORDS.contains(&part.as_str()));
    named(site).or_else(|| named(&words.concat())).or_else(|| parts.into_iter().find_map(|part| named(&part)))
}

/// Who uses the tools: a Claude account, by its id, or another agent.
pub fn agent_runner(cli: &str) -> String {
    format!("agent:{cli}")
}

/// The connection `runner` uses of a tool: the one chosen while it exists, else the first; None when it is turned off.
pub fn connection_for<'a>(tool: &'a ConnectedTool, uses: Option<&ToolUses>, runner: &str) -> Option<&'a str> {
    let chosen = uses.and_then(|uses| uses.get(runner)).and_then(|own| own.get(&tool.name));
    if chosen.is_some_and(|chosen| chosen == NO_CONNECTION) {
        return None;
    }
    let kept = tool.connections.iter().find(|each| Some(&each.id) == chosen);
    kept.or_else(|| tool.connections.first()).map(|each| each.id.as_str())
}

pub fn choose_connection(mut uses: ToolUses, runner: &str, name: &str, connection: Option<&str>) -> ToolUses {
    let mut own = uses.remove(runner).unwrap_or_default();
    own.remove(name);
    if let Some(connection) = connection {
        own.insert(name.to_owned(), connection.to_owned());
    }
    if !own.is_empty() {
        uses.insert(runner.to_owned(), own);
    }
    uses
}

/// Those of `runners` that used a connection now gone lose the tool, rather than write to another company's without a word.
pub fn leave_connection(uses: ToolUses, runners: &[String], connection: &str, name: &str, first: bool) -> ToolUses {
    let mut all = runners.to_vec();
    all.extend(uses.iter().map(|(runner, _)| runner.to_owned()).filter(|runner| !runners.contains(runner)));
    all.into_iter().fold(uses, |left, runner| {
        let used = left.get(&runner).and_then(|own| own.get(name));
        match used.map_or(first, |used| used == connection) {
            true => choose_connection(left, &runner, name, Some(NO_CONNECTION)),
            false => left,
        }
    })
}

/// The same without a tool that is gone, or without a runner that is.
pub fn forget_uses(uses: ToolUses, name: Option<&str>, runner: Option<&str>) -> ToolUses {
    let kept = uses.iter().filter(|(own, _)| Some(*own) != runner).filter_map(|(runner, tools)| {
        let tools: Record<String> = tools.iter().filter(|(tool, _)| Some(*tool) != name).map(|(tool, id)| (tool.to_owned(), id.clone())).collect();
        (!tools.is_empty()).then(|| (runner.to_owned(), tools))
    });
    kept.collect()
}

/// The same without a server that is gone, or without an account that is.
pub fn forget_hidden(hidden: HiddenServers, server: Option<&str>, account: Option<&str>) -> HiddenServers {
    let kept = hidden.iter().filter(|(own, _)| Some(*own) != account).filter_map(|(account, names)| {
        let names: Vec<String> = names.iter().filter(|name| Some(name.as_str()) != server).cloned().collect();
        (!names.is_empty()).then(|| (account.to_owned(), names))
    });
    kept.collect()
}

fn hidden_on<'a>(hidden: Option<&'a HiddenServers>, account: &str) -> &'a [String] {
    hidden.and_then(|hidden| hidden.get(account)).map_or(&[], Vec::as_slice)
}

/// Whether Claude Code's own server gives way to a tool Snowkite is signed in to.
fn replaced(server: &ToolServer, connected: &[ConnectedTool]) -> bool {
    connected.iter().any(|each| !each.connections.is_empty() && (each.name == server.name || (each.tool.is_some() && each.tool == server.tool)))
}

/// What a session has of a server, as "@" needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionTool {
    pub name: String,
    pub tool: Option<String>,
    pub logo: Option<String>,
}

/// The servers a session of `runner` has: the tools Snowkite hands it, then Claude Code's own for a Claude account.
pub fn servers_of(servers: &[ToolServer], connected: &[ConnectedTool], runner: &str, claude: bool, uses: Option<&ToolUses>, hidden: Option<&HiddenServers>) -> Vec<SessionTool> {
    let shown = |name: &str, tool: &Option<String>, logo: &Option<String>| SessionTool { name: name.to_owned(), tool: tool.clone(), logo: logo.clone() };
    let handed = connected.iter().filter(|each| connection_for(each, uses, runner).is_some()).map(|each| shown(&each.name, &each.tool, &each.logo));
    let off = hidden_on(hidden, runner);
    let own = servers.iter().filter(|server| claude && !replaced(server, connected) && !off.contains(&server.name)).map(|server| shown(&server.name, &server.tool, &server.logo));
    handed.chain(own).collect()
}

/// Claude Code's servers a Claude account starts without: those turned off for it, and those Snowkite takes the place of.
pub fn denied_servers(servers: &[ToolServer], connected: &[ConnectedTool], account: &str, hidden: Option<&HiddenServers>) -> Vec<String> {
    let mut denied = hidden_on(hidden, account).to_vec();
    for server in servers.iter().filter(|server| replaced(server, connected)) {
        if !denied.contains(&server.name) {
            denied.push(server.name.clone());
        }
    }
    denied
}

/// A tool "@" can name in a message: `tool` in the catalogue, None for the user's own server; `server` None for GitHub.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedTool {
    pub name: String,
    pub tool: Option<String>,
    pub server: Option<String>,
    pub logo: Option<String>,
}

/// The tools "@" can name: GitHub when it is on, then the servers ([`servers_of`]), each by a name of its own.
pub fn named_tools(servers: &[SessionTool], github: bool) -> Vec<NamedTool> {
    let github_word = || NamedTool { name: "GitHub".to_owned(), tool: Some("github".to_owned()), server: None, logo: None };
    let mut named: Vec<NamedTool> = github.then(github_word).into_iter().collect();
    for SessionTool { name: server, tool: id, logo } in servers {
        let tool = id.as_deref().and_then(catalog_tool);
        let mentions = tool.map_or_else(Vec::new, |tool| if tool.mentions.is_empty() { vec![tool.name] } else { tool.mentions.to_vec() });
        let mut free: Vec<String> = mentions.into_iter().filter(|word| !named.iter().any(|each| each.name == *word)).map(str::to_owned).collect();
        if free.is_empty() {
            free.push(server.clone());
        }
        for name in free {
            named.push(NamedTool { name, tool: id.clone(), server: Some(server.clone()), logo: logo.clone() });
        }
    }
    named
}

/// Those a session's name does not hide: "@Linear" is the session called Linear when there is one.
pub fn tools_not_sessions<'a>(tools: Vec<NamedTool>, sessions: impl IntoIterator<Item = &'a str>) -> Vec<NamedTool> {
    let taken: Vec<String> = sessions.into_iter().map(str::to_lowercase).collect();
    tools.into_iter().filter(|tool| !taken.contains(&tool.name.to_lowercase())).collect()
}

#[cfg(test)]
mod tests {
    use shared::accounts::tools::{is_server_name, server_url};
    use shared::automation::triggers::is_own_server;
    use shared::types::{Record, ToolConnection, ToolServerKind, ToolStatus};

    use super::*;

    fn server(name: &str, tool: Option<&str>) -> ToolServer {
        ToolServer { name: name.to_owned(), kind: ToolServerKind::Remote, tool: tool.map(str::to_owned), logo: None, keyed: false, accounts: Record::default() }
    }

    fn connected(name: &str, ids: &[&str]) -> ConnectedTool {
        let connections =
            ids.iter().map(|id| ToolConnection { id: (*id).to_owned(), label: String::new(), status: ToolStatus::Connected, problem: None, place: None, way: None, waiting: None });
        ConnectedTool { name: name.to_owned(), tool: Some(name.to_owned()), logo: None, connections: connections.collect() }
    }

    fn session_tools(servers: &[ToolServer]) -> Vec<SessionTool> {
        servers_of(servers, &[], "", true, None, None)
    }

    fn pairs(uses: &[(&str, &str, &str)]) -> ToolUses {
        let mut all = ToolUses::default();
        for (runner, name, connection) in uses {
            all = choose_connection(all, runner, name, Some(connection));
        }
        all
    }

    fn listed(uses: &ToolUses) -> Vec<(String, String, String)> {
        let mut all: Vec<_> = uses.iter().flat_map(|(runner, own)| own.iter().map(move |(name, id)| (runner.to_owned(), name.to_owned(), id.clone()))).collect();
        all.sort();
        all
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn names_each_once_under_a_name_claude_code_takes_at_an_https_address_without_a_key() {
        let ids: std::collections::HashSet<_> = TOOLS.iter().map(|tool| tool.id).collect();
        assert_eq!(ids.len(), TOOLS.len());
        for tool in &TOOLS {
            assert!(is_server_name(tool.id) && !is_own_server(tool.id), "{}", tool.id);
            if let Some(url) = tool.url {
                assert!(server_url(&url.into()).is_some() && url.starts_with("https://") && !url.contains('?'), "{url}");
                assert_eq!(tool_of_url(url), Some(tool.id));
            }
        }
        assert_eq!(TOOLS.iter().filter(|tool| tool.url.is_none()).map(|tool| tool.id).collect::<Vec<_>>(), ["github"]);
        // the addable ones the messages are checked against
        let addable: Vec<_> = TOOLS.iter().filter(|tool| tool.url.is_some()).map(|tool| tool.id).collect();
        assert_eq!(addable, shared::accounts::tools::ADDABLE_TOOLS);
    }

    #[test]
    fn knows_a_tool_by_its_host_a_project_or_an_older_version_in_the_path() {
        assert_eq!(tool_of_url("https://mcp.sentry.dev/mcp/acme/web"), Some("sentry"));
        assert_eq!(tool_of_url("https://mcp.atlassian.com/v1/mcp"), Some("atlassian"));
        assert_eq!(tool_of_url("https://evil.example/mcp.sentry.dev"), None);
        assert_eq!(tool_of_url("not an address"), None);
    }

    #[test]
    fn recognises_a_server_by_its_address_or_its_name() {
        assert_eq!(known_logo("rc", Some("https://mcp.revenuecat.ai/mcp")), Some("revenuecat"));
        assert_eq!(known_logo("growthbook", None), Some("growthbook"));
        assert_eq!(known_logo("appium-mcp", None), Some("appium"));
        assert_eq!(known_logo("google-analytics", None), Some("googleanalytics"));
        assert_eq!(known_logo("Jira", None), Some("atlassian"));
        // whole words and runs of them, an everyday one only when nothing else names the server
        assert_eq!(known_logo("context7", None), Some("context7"));
        assert_eq!(known_logo("meta-ads", None), Some("meta"));
        assert_eq!(known_logo("work-google-drive", None), Some("googledrive"));
        assert_eq!(known_logo("ads", Some("https://mcp.facebook.com/ads")), Some("facebook"));
        assert_eq!(known_logo("mcp-server-git", None), Some("git"));
        assert_eq!(known_logo("make", None), Some("make"));
        assert_eq!(known_logo("video-render", None), None);
        assert_eq!(known_logo("team", Some("https://mcp.monday.com/mcp")), Some("monday"));
        // where anyone puts a server says nothing of the tool
        assert_eq!(known_logo("invoices", Some("https://invoices.vercel.app/mcp")), None);
        assert_eq!(known_logo("my-stripe", Some("https://abc.supabase.co/functions/v1/mcp")), Some("stripe"));
        assert_eq!(known_logo("constructor", Some("not an address")), None);
        assert_eq!(known_logo("my-db", Some("http://127.0.0.1:3000/mcp")), None);
    }

    #[test]
    fn gives_each_a_name_of_its_own_a_copy_or_the_users_under_its_server_name() {
        let servers = [server("linear", Some("linear")), server("linear-2", Some("linear")), server("jira", Some("atlassian")), server("mine", None)];
        let named = named_tools(&session_tools(&servers), true);
        let rows: Vec<_> = named.iter().map(|each| (each.name.as_str(), each.tool.as_deref(), each.server.as_deref())).collect();
        assert_eq!(
            rows,
            [
                ("GitHub", Some("github"), None),
                ("Linear", Some("linear"), Some("linear")),
                ("linear-2", Some("linear"), Some("linear-2")),
                ("Jira", Some("atlassian"), Some("jira")),
                ("Confluence", Some("atlassian"), Some("jira")),
                ("mine", None, Some("mine")),
            ]
        );
    }

    #[test]
    fn leaves_its_name_to_a_session_called_that_way() {
        let named = named_tools(&session_tools(&[server("linear", Some("linear")), server("sentry", Some("sentry"))]), false);
        let kept: Vec<_> = tools_not_sessions(named, ["Iris", "LINEAR"]).into_iter().map(|tool| tool.name).collect();
        assert_eq!(kept, ["Sentry"]);
    }

    #[test]
    fn forgets_a_server_that_is_gone_or_an_account() {
        let hidden: HiddenServers = [("work".to_owned(), strings(&["linear", "notion"])), ("home".to_owned(), strings(&["linear"]))].into_iter().collect();
        let without = forget_hidden(hidden.clone(), Some("linear"), None);
        assert_eq!(without.iter().collect::<Vec<_>>(), [("work", &strings(&["notion"]))]);
        let without = forget_hidden(hidden, None, Some("work"));
        assert_eq!(without.iter().collect::<Vec<_>>(), [("home", &strings(&["linear"]))]);
    }

    #[test]
    fn gives_each_account_or_agent_the_one_chosen_else_the_first_else_none() {
        let jira = connected("atlassian", &["acme", "nova"]);
        let codex = agent_runner("codex");
        assert_eq!(codex, "agent:codex");
        let uses = pairs(&[("work", "atlassian", "nova"), (&codex, "atlassian", NO_CONNECTION)]);
        let used = |runner: &str| connection_for(&jira, Some(&uses), runner);
        assert_eq!([used(""), used("work"), used(&codex)], [Some("acme"), Some("nova"), None]);
        assert_eq!(connection_for(&connected("atlassian", &["acme"]), Some(&uses), "work"), Some("acme"), "the one chosen is gone");
        let back = choose_connection(uses.clone(), &codex, "atlassian", None);
        assert_eq!(listed(&back), [("work".to_owned(), "atlassian".to_owned(), "nova".to_owned())]);
        assert!(listed(&forget_uses(uses.clone(), Some("atlassian"), None)).is_empty());
        assert_eq!(listed(&forget_uses(uses, None, Some(&codex))), [("work".to_owned(), "atlassian".to_owned(), "nova".to_owned())]);
    }

    #[test]
    fn leaves_without_the_tool_those_whose_connection_is_gone_never_on_another_companys() {
        let uses = pairs(&[("work", "atlassian", "nova"), ("agent:codex", "atlassian", "acme")]);
        let runners = strings(&["", "work", "agent:codex"]);
        let row = |runner: &str, id: &str| (runner.to_owned(), "atlassian".to_owned(), id.to_owned());
        let gone = leave_connection(uses.clone(), &runners, "nova", "atlassian", false);
        assert_eq!(listed(&gone), [row("agent:codex", "acme"), row("work", "off")]);
        let gone = leave_connection(uses, &runners, "acme", "atlassian", true);
        assert_eq!(listed(&gone), [row("", "off"), row("agent:codex", "off"), row("work", "nova")]);
    }

    #[test]
    fn takes_the_place_of_claude_codes_own_server_turned_off_or_not() {
        let servers = [server("my-jira", Some("atlassian")), server("figma", Some("figma"))];
        let jira = [connected("atlassian", &["acme"])];
        let names =
            |runner: &str, claude: bool, uses: &ToolUses| servers_of(&servers, &jira, runner, claude, Some(uses), None).into_iter().map(|each| each.name).collect::<Vec<_>>();
        assert_eq!(names("", true, &ToolUses::default()), ["atlassian", "figma"]);
        assert_eq!(names("agent:codex", false, &ToolUses::default()), ["atlassian"], "Claude Code's own stay Claude's");
        assert_eq!(names("", true, &pairs(&[("", "atlassian", NO_CONNECTION)])), ["figma"]);
        let hidden: HiddenServers = [(String::new(), strings(&["figma"]))].into_iter().collect();
        assert_eq!(denied_servers(&servers, &jira, "", Some(&hidden)), ["figma", "my-jira"]);
    }
}
