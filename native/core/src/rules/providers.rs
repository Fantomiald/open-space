//! shared/providers.ts: the agents besides Claude, who takes over at a usage limit, and what each of them can do.
//!
//! Where the TypeScript takes the preferences, these take the fields it read of them.

use std::collections::BTreeMap;

use super::once;
use crate::protocol::{AddedAgent, LimitOrigin, WorkerCli};

/// A [`WorkerCli`] or "claude".
pub type Provider = String;
/// Who may take over at a usage limit: a [`Provider`] or `account:<id>`.
pub type Relay = String;

/// An agent Snowkite ships: its name, shown as is in every language, what the user runs to sign in, and how to install it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProviderInfo {
    pub name: &'static str,
    pub sign_in: &'static str,
    pub install_unix: &'static str,
    pub install_windows: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskMode {
    Manual,
    AcceptEdits,
    Auto,
}

/// What only Claude Code does: the window hides these controls for any other provider and the server refuses them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Effort,
    FastMode,
    Ultracode,
    Account,
    Remote,
    Duplicate,
    Aside,
    Views,
    Suggestions,
    CacheTimer,
    Compact,
    Chrome,
    Testers,
    ResumeList,
    Roles,
    Restrict,
    SlashCommands,
}

pub const BUILT_IN_CLIS: [&str; 4] = ["codex", "gemini", "kimi", "opencode"];

/// `PROVIDERS[cli]`: none for an agent the user added.
pub fn provider_info(cli: &str) -> Option<ProviderInfo> {
    let (name, sign_in, install_unix, install_windows) = match cli {
        "codex" => ("Codex", "codex login", "npm install -g @openai/codex", "npm install -g @openai/codex"),
        "gemini" => ("Gemini", "agy acp --login", "curl -fsSL https://antigravity.google/cli/install.sh | bash", "irm https://antigravity.google/cli/install.ps1 | iex"),
        "kimi" => ("Kimi", "kimi, /login", "curl -fsSL https://code.kimi.com/kimi-code/install.sh | bash", "irm https://code.kimi.com/kimi-code/install.ps1 | iex"),
        "opencode" => ("OpenCode", "opencode auth login", "curl -fsSL https://opencode.ai/install | bash", "npm install -g opencode-ai"),
        _ => return None,
    };
    Some(ProviderInfo { name, sign_in, install_unix, install_windows })
}

pub fn is_built_in(cli: &str) -> bool {
    BUILT_IN_CLIS.contains(&cli)
}

/// "custom", or `acp-` and the id of the catalog or of a command of the user's (`^acp-[a-z0-9][a-z0-9-]{0,59}$`).
pub fn is_added_cli(cli: &str) -> bool {
    cli == "custom"
        || cli
            .strip_prefix("acp-")
            .is_some_and(|id| (1..=60).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'))
}

pub fn is_worker_cli(cli: &str) -> bool {
    is_built_in(cli) || is_added_cli(cli)
}

/// How the accounts of an agent are added: signed in apart, or each with a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    SignIn,
    Key,
}

/// The agent another account of it runs (`acp-<agent>--<account>`); none for an agent that is not such an account.
pub fn account_base(cli: &str) -> Option<String> {
    let (base, name) = cli.strip_prefix("acp-").filter(|_| is_added_cli(cli))?.split_once("--")?;
    let base = if is_built_in(base) { base.to_owned() } else { format!("acp-{base}") };
    (!name.is_empty() && account_kind(&base).is_some()).then_some(base)
}

/// The agent whose program, modes and colours `cli` has: itself, unless it is another account of one.
pub fn base_of(cli: &str) -> String {
    account_base(cli).unwrap_or_else(|| cli.to_owned())
}

/// None for an agent whose accounts cannot be told apart: OpenCode has one active account for the whole computer, and
/// nothing is known of the others.
pub fn account_kind(cli: &str) -> Option<AccountKind> {
    match cli {
        "codex" | "kimi" | "acp-grok-build" => Some(AccountKind::SignIn),
        "gemini" | "acp-github-copilot-cli" => Some(AccountKind::Key),
        _ => None,
    }
}

/// The agents that say what is left of their limits.
pub fn tells_usage(cli: &str) -> bool {
    matches!(base_of(cli).as_str(), "codex" | "gemini" | "acp-grok-build")
}

/// An id for one more account of `base`, free in the list.
pub fn new_account_id(base: &str, agents: &[AddedAgent]) -> String {
    let base = base.strip_prefix("acp-").unwrap_or(base);
    (2..).map(|number| format!("acp-{base}--{number}")).find(|id| added_agent(agents, id).is_none()).unwrap_or_default()
}

/// Every agent a session may run on besides Claude: the built-in ones, then those the user added.
pub fn agent_clis(agents: &[AddedAgent]) -> Vec<WorkerCli> {
    BUILT_IN_CLIS.iter().map(|&cli| cli.to_owned()).chain(agents.iter().map(|agent| agent.id.clone())).collect()
}

pub fn added_agent<'a>(agents: &'a [AddedAgent], cli: &str) -> Option<&'a AddedAgent> {
    agents.iter().find(|agent| agent.id == cli)
}

/// Everything a session may run on, once, in the order they take over at a usage limit: the saved order first, the others
/// after it.
pub fn provider_order(agents: &[AddedAgent], saved: &[Relay]) -> Vec<Provider> {
    saved_relays(agents, saved).into_iter().filter(|relay| is_provider(relay)).collect()
}

pub fn is_provider(relay: &str) -> bool {
    !relay.starts_with("account:")
}

pub fn account_relay(id: &str) -> Relay {
    if id.is_empty() { "claude".to_owned() } else { format!("account:{id}") }
}

/// The account a relay runs on: "" for the main one, none for an agent.
pub fn relay_account(relay: &str) -> Option<&str> {
    if relay == "claude" { Some("") } else { relay.strip_prefix("account:") }
}

pub fn saved_relays(agents: &[AddedAgent], saved: &[Relay]) -> Vec<Relay> {
    let mut known = vec!["claude".to_owned()];
    known.extend(agent_clis(agents));
    let kept = saved.iter().filter(|each| !is_provider(each) || known.contains(each)).cloned();
    once(kept.chain(known.iter().cloned()))
}

/// A Claude account as who may take over: `paid`, one paid per use.
#[derive(Debug, Clone, Copy)]
pub struct RelayAccount<'a> {
    pub id: &'a str,
    pub paid: bool,
}

/// Everyone who takes over at a usage limit, first one first: the default one, then the saved order. A subscription the
/// order does not name yet comes after the other Claude accounts; an account paid per use is there only once the user put
/// it in.
pub fn relay_list(order: &[Relay], accounts: &[RelayAccount], preferred: &str) -> Vec<Relay> {
    let paid: Vec<Relay> = accounts.iter().filter(|account| account.paid).map(|account| account_relay(account.id)).collect();
    let own: Vec<Relay> = accounts.iter().map(|account| account_relay(account.id)).collect();
    let mut list = once(std::iter::once(preferred.to_owned()).chain(order.iter().cloned()));
    list.retain(|each| is_provider(each) || own.contains(each));
    let missing: Vec<Relay> = own.iter().filter(|each| !paid.contains(each) && !list.contains(each) && *each != "claude").cloned().collect();
    let last = list.iter().rposition(|each| relay_account(each).is_some() && !paid.contains(each));
    let at = last.map_or(list.len(), |last| last + 1);
    list.splice(at..at, missing);
    list
}

/// Where a built-in agent signs in; an added one says it itself.
pub fn sign_in_command(cli: &str) -> String {
    provider_info(cli).map(|info| info.sign_in.to_owned()).unwrap_or_default()
}

/// What a provider is called: an added agent by the name it was given, else `unnamed`, the reader's words for one without a
/// name.
pub fn provider_name(cli: &str, agents: &[AddedAgent], unnamed: &str) -> String {
    if cli == "claude" {
        return "Claude".to_owned();
    }
    if let Some(info) = provider_info(cli) {
        return info.name.to_owned();
    }
    added_agent(agents, cli).map(|agent| agent.name.as_str()).filter(|name| !name.is_empty()).unwrap_or(unnamed).to_owned()
}

/// What a session started without naming an agent runs on: the default agent when it is ready, else the first of the
/// fallback order that is, Claude among them; Claude when there is none.
pub fn new_session_provider(default: Option<&str>, agents: &[AddedAgent], order: &[Relay], ready: &[WorkerCli], claude_found: bool) -> Provider {
    let is_ready = |cli: &str| if cli == "claude" { claude_found } else { ready.iter().any(|each| each == cli) };
    let wanted = default.unwrap_or("claude");
    if is_ready(wanted) {
        return wanted.to_owned();
    }
    provider_order(agents, order).into_iter().find(|cli| is_ready(cli)).unwrap_or_else(|| "claude".to_owned())
}

/// The agents that draw pictures: the generate_image tool hands them its work.
pub const IMAGE_AGENTS: [&str; 3] = ["codex", "gemini", "opencode"];

/// The agents an image run tries, first one first, of those `available`: the chosen one, then, when it may hand over
/// (`relay`, always so in automatic), the others that draw in the order of who takes over, then the rest. A chosen agent
/// that is not available counts as automatic.
pub fn image_order(choice: Option<&str>, relay: Option<bool>, saved: &[Relay], available: &[WorkerCli]) -> Vec<WorkerCli> {
    if choice == Some("off") {
        return Vec::new();
    }
    let mut order = once(saved.iter().filter(|cli| is_built_in(cli)).cloned().chain(IMAGE_AGENTS.iter().map(|&cli| cli.to_owned())));
    order.retain(|cli| IMAGE_AGENTS.contains(&cli.as_str()) && available.contains(cli));
    let Some(chosen) = choice.filter(|choice| *choice != "auto") else {
        return order;
    };
    let Some(at) = order.iter().position(|cli| cli == chosen) else {
        return order;
    };
    let first = order.remove(at);
    if relay == Some(false) {
        return vec![first];
    }
    order.insert(0, first);
    order
}

/// Who takes over at a usage limit, first one first: the default agent, then the settings' order.
pub fn relay_order(order: &[Provider], preferred: &str) -> Vec<Provider> {
    std::iter::once(preferred.to_owned()).chain(order.iter().filter(|each| *each != preferred).cloned()).collect()
}

/// What of a session tells which agents a usage limit holds.
#[derive(Debug, Clone, Copy, Default)]
pub struct LimitedSession<'a> {
    pub provider: Option<&'a str>,
    pub paused_until: Option<f64>,
    pub limit_origin: Option<&'a LimitOrigin>,
    pub agent_limits: Option<&'a BTreeMap<String, f64>>,
}

/// The agents a usage limit holds now, as the sessions it stopped or drove away tell it. Claude is not one: its accounts
/// have their own usage.
pub fn agents_at_limit(sessions: &[LimitedSession], now: f64) -> Vec<WorkerCli> {
    let mut held: Vec<WorkerCli> = Vec::new();
    for session in sessions {
        if let Some(cli) = session.provider.filter(|cli| !cli.is_empty() && session.paused_until.is_some_and(|until| until > now)) {
            held.push(cli.to_owned());
        }
        if let Some(origin) = session.limit_origin.filter(|origin| origin.agent != "claude" && origin.back_at.is_some_and(|at| at > now)) {
            held.push(origin.agent.clone());
        }
        let limits = session.agent_limits.into_iter().flatten();
        held.extend(limits.filter(|(cli, until)| is_worker_cli(cli) && **until > now).map(|(cli, _)| cli.to_owned()));
    }
    once(held)
}

pub const CLAUDE_INSTALL: &str = "npm install -g @anthropic-ai/claude-code";

const ALL_MODES: &[AskMode] = &[AskMode::Manual, AskMode::AcceptEdits, AskMode::Auto];

/// The permission modes an agent can ask in; every one for Claude and for an added agent.
pub fn ask_modes(cli: &str) -> &'static [AskMode] {
    match base_of(cli).as_str() {
        "codex" => &[AskMode::Manual, AskMode::Auto],
        "kimi" => &[AskMode::Manual],
        "opencode" => &[AskMode::Manual, AskMode::AcceptEdits],
        _ => ALL_MODES,
    }
}

/// Whether the session's provider (none: Claude) offers `capability`. Every provider can be gone back in and copied, as
/// Snowkite keeps the thread; the rest is Claude Code's, whose own protocol the bridge does not speak. `roles` is the role file applied natively (tools, model, skills); an agent
/// still gets the role's text, so the role field is shown for every agent.
pub fn provider_can(provider: Option<&str>, capability: Capability) -> bool {
    match provider.unwrap_or("claude") {
        "claude" => true,
        "codex" => matches!(capability, Capability::Duplicate | Capability::ResumeList),
        _ => capability == Capability::Duplicate,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AddedAgent, Secret};

    fn goose() -> Vec<AddedAgent> {
        vec![AddedAgent { id: "acp-goose".into(), name: "Goose".into(), command: Some(Secret::from("goose acp".to_owned())), on: true, model: String::new() }]
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|&each| each.to_owned()).collect()
    }

    /// names an added agent as it was given, the others by their maker
    #[test]
    fn names_an_added_agent() {
        assert_eq!(provider_name("acp-goose", &goose(), "Agent"), "Goose");
        assert_eq!(provider_name("acp-goose", &[], "Agent"), "Agent", "removed since");
        assert_eq!(provider_name("claude", &[], "Agent"), "Claude");
        assert_eq!(provider_name("codex", &goose(), "Agent"), "Codex");
    }

    const ACCOUNTS: [RelayAccount; 2] = [RelayAccount { id: "second", paid: false }, RelayAccount { id: "metered", paid: true }];

    /// puts a new subscription after the other Claude accounts, and leaves out an account paid per use
    #[test]
    fn puts_a_new_subscription_after_the_claude_accounts() {
        assert_eq!(relay_list(&words(&["claude", "codex"]), &ACCOUNTS, "claude"), words(&["claude", "account:second", "codex"]));
        assert_eq!(relay_list(&words(&["codex", "claude", "gemini"]), &ACCOUNTS, "codex"), words(&["codex", "claude", "account:second", "gemini"]));
    }

    /// keeps the order the user set, the default one first, without the accounts that are gone
    #[test]
    fn keeps_the_order_the_user_set() {
        let order = words(&["claude", "codex", "account:metered", "account:gone", "account:second"]);
        assert_eq!(relay_list(&order, &ACCOUNTS, "claude"), words(&["claude", "codex", "account:metered", "account:second"]));
        assert_eq!(relay_list(&words(&["claude", "codex", "account:second"]), &ACCOUNTS, "account:second"), words(&["account:second", "claude", "codex"]));
    }

    /// puts the saved order first, then every other agent, the removed ones left out
    #[test]
    fn puts_the_saved_order_first() {
        assert_eq!(provider_order(&goose(), &words(&["gemini", "acp-gone", "claude"])), words(&["gemini", "claude", "codex", "kimi", "opencode", "acp-goose"]));
    }

    /// starts on the default agent when it is ready, else on Claude
    #[test]
    fn starts_on_the_default_agent() {
        let start = |default: Option<&str>, ready: &[&str]| new_session_provider(default, &[], &[], &words(ready), true);
        assert_eq!(start(Some("opencode"), &["opencode", "codex"]), "opencode");
        assert_eq!(start(Some("opencode"), &["codex"]), "claude");
        assert_eq!(start(None, &["codex"]), "claude");
        assert_eq!(start(Some("claude"), &["codex"]), "claude");
        let order = words(&["gemini", "claude", "codex"]);
        assert_eq!(new_session_provider(Some("opencode"), &[], &order, &words(&["codex", "gemini"]), true), "gemini", "the user's own order, Claude second");
    }

    /// without Claude Code, takes the first ready agent of the fallback order, the unlisted ones last
    #[test]
    fn takes_the_first_ready_agent_without_claude() {
        let start = |default: Option<&str>, order: &[&str], ready: &[&str]| new_session_provider(default, &[], &words(order), &words(ready), false);
        assert_eq!(start(None, &["gemini", "codex"], &["codex", "gemini"]), "gemini");
        assert_eq!(start(None, &["gemini"], &["kimi"]), "kimi");
        assert_eq!(start(Some("codex"), &["gemini"], &["codex", "gemini"]), "codex");
        assert_eq!(start(None, &[], &[]), "claude", "no agent at all: today’s message");
    }

    const ALL: [Capability; 17] = {
        use Capability::*;
        [Effort, FastMode, Ultracode, Account, Remote, Duplicate, Aside, Views, Suggestions, CacheTimer, Compact, Chrome, Testers, ResumeList, Roles, Restrict, SlashCommands]
    };

    /// gives Claude Code every capability, with or without a provider named
    #[test]
    fn gives_claude_every_capability() {
        for capability in ALL {
            assert!(provider_can(None, capability), "{capability:?}");
            assert!(provider_can(Some("claude"), capability), "{capability:?}");
        }
    }

    /// keeps roles for the native role file only: an agent gets the role as text, the editors show the field anyway
    #[test]
    fn keeps_roles_for_claude() {
        assert!(!provider_can(Some("codex"), Capability::Roles));
    }

    /// gives the agents of the registry going back and copies, Codex its past conversations too, and nothing else
    #[test]
    fn gives_an_agent_going_back_and_codex_its_past_conversations() {
        for cli in BUILT_IN_CLIS {
            for capability in ALL {
                let expected = capability == Capability::Duplicate || (cli == "codex" && capability == Capability::ResumeList);
                assert_eq!(provider_can(Some(cli), capability), expected, "{cli} {capability:?}");
            }
        }
    }

    const EVERY_CLI: [&str; 5] = ["codex", "gemini", "kimi", "opencode", "custom"];

    fn images(choice: Option<&str>, relay: Option<bool>, order: &[&str], available: &[&str]) -> Vec<String> {
        image_order(choice, relay, &words(order), &words(available))
    }

    /// has nobody draw when the setting is off, whoever is there
    #[test]
    fn has_nobody_draw_when_off() {
        assert!(images(Some("off"), Some(true), &["gemini"], &EVERY_CLI).is_empty());
    }

    /// in automatic, the agents that draw in the order of who takes over, then the others that draw
    #[test]
    fn follows_the_takeover_order_in_automatic() {
        assert_eq!(images(Some("auto"), None, &["kimi", "gemini"], &EVERY_CLI), words(&["gemini", "codex", "opencode"]));
        assert_eq!(images(Some("auto"), None, &["claude", "opencode", "codex"], &EVERY_CLI), words(&["opencode", "codex", "gemini"]));
        assert_eq!(images(None, None, &[], &EVERY_CLI), words(&IMAGE_AGENTS));
        assert!(images(Some("auto"), None, &[], &["kimi", "custom"]).is_empty(), "Kimi and the custom agent never draw");
    }

    /// a chosen agent first, then the others when it may hand over, alone when it may not
    #[test]
    fn puts_a_chosen_agent_first() {
        let order = ["codex", "gemini", "opencode"];
        assert_eq!(images(Some("gemini"), Some(true), &order, &EVERY_CLI), words(&["gemini", "codex", "opencode"]));
        assert_eq!(images(Some("gemini"), Some(false), &order, &EVERY_CLI), words(&["gemini"]));
    }

    /// a chosen agent that is not available counts as automatic, relay or not
    #[test]
    fn treats_an_unavailable_choice_as_automatic() {
        assert_eq!(images(Some("opencode"), Some(false), &["gemini"], &["codex", "gemini"]), words(&["gemini", "codex"]));
    }

    #[test]
    fn tells_an_added_agent_by_its_id() {
        for good in ["custom", "acp-goose", "acp-own-1"] {
            assert!(is_added_cli(good), "{good}");
        }
        for bad in ["acp-", "acp--x", "acp-A", "codex", "claude", ""] {
            assert!(!is_added_cli(bad), "{bad}");
        }
        assert!(!is_added_cli(&format!("acp-{}", "a".repeat(61))));
    }

    /// tells another account of an agent by its id, and nothing else
    #[test]
    fn tells_another_account_of_an_agent() {
        assert_eq!(account_base("acp-codex--2").as_deref(), Some("codex"));
        assert_eq!(account_base("acp-grok-build--work").as_deref(), Some("acp-grok-build"));
        for other in ["codex", "acp-goose", "acp-own-1", "acp-codex--", "acp-opencode--2", "acp-goose--2", "claude", "custom", "acp-codex--../x"] {
            assert_eq!(account_base(other), None, "{other}");
            assert_eq!(base_of(other), other);
        }
        assert_eq!(ask_modes("acp-codex--2"), ask_modes("codex"));
    }

    #[test]
    fn gives_a_new_account_a_free_id() {
        let taken = AddedAgent { id: "acp-codex--2".into(), ..AddedAgent::default() };
        assert_eq!(new_account_id("codex", &[taken]), "acp-codex--3");
        assert_eq!(new_account_id("acp-grok-build", &[]), "acp-grok-build--2");
    }

    #[test]
    fn holds_an_agent_at_its_limit_until_it_is_back() {
        let limits: BTreeMap<String, f64> = [("opencode".to_owned(), 20.0), ("kimi".to_owned(), 5.0)].into_iter().collect();
        let origin = LimitOrigin { agent: "gemini".into(), back_at: Some(20.0) };
        let claude = LimitOrigin { agent: "claude".into(), back_at: Some(20.0) };
        let sessions = [
            LimitedSession { provider: Some("codex"), paused_until: Some(20.0), limit_origin: Some(&origin), agent_limits: Some(&limits) },
            LimitedSession { provider: Some("codex"), paused_until: Some(20.0), limit_origin: Some(&claude), agent_limits: None },
        ];
        assert_eq!(agents_at_limit(&sessions, 10.0), words(&["codex", "gemini", "opencode"]));
    }

    #[test]
    fn offers_every_ask_mode_to_an_added_agent() {
        assert_eq!(ask_modes("kimi"), [AskMode::Manual]);
        assert_eq!(ask_modes("acp-goose").len(), 3);
        assert_eq!(relay_order(&words(&["codex", "claude"]), "claude"), words(&["claude", "codex"]));
        assert_eq!((relay_account("claude"), relay_account("codex"), relay_account("account:a")), (Some(""), None, Some("a")));
        assert_eq!(sign_in_command("codex"), "codex login");
    }
}
