//! What the accounts are, read from the state for a frame.

use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{Color, El, el};
use snowkite_core::protocol::{AccountColor, AccountInfo, ApiProvider, Preferences, Quota, QuotaWindow, WorkerCli, WorkerSignIn};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::words::t;

use crate::icons::marks::{Badge, agent_badge, agent_logo};
use crate::screens::shared::marks::{is_limited, live_quota};
use crate::theme::Theme;
use crate::{Snowkite, icons};

/// The settings before the server spoke.
static UNHEARD: LazyLock<Preferences> = LazyLock::new(Preferences::default);

pub fn preferences(app: &Snowkite) -> &Preferences {
    app.state.store.preferences().unwrap_or(&UNHEARD)
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

pub fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a AccountInfo> {
    app.state.accounts.accounts().iter().find(|account| account.id == id)
}

pub fn name(account: &AccountInfo) -> &str {
    if account.name.is_empty() { t().common.accounts.main } else { &account.name }
}

/// Its id in a key, and in what the server keeps: the account of this computer has none of its own.
pub fn stored(id: &str) -> &str {
    if id.is_empty() { "main" } else { id }
}

/// Why it cannot answer, in the words of its place in a list; none while it can.
pub fn signed_out(account: &AccountInfo) -> Option<&'static str> {
    let words = &t().common.accounts;
    account.needs_sign_in().then_some(if account.expired { words.expired } else { words.signed_out })
}

/// Signed in as another email than the one it had.
pub fn moved(account: &AccountInfo) -> bool {
    let email = |email: &Option<String>| email.as_deref().filter(|email| !email.is_empty()).map(str::to_lowercase);
    let (now, pinned) = (email(&account.claude.email), email(&account.pinned_email));
    account.claude.logged_in && now.is_some() && pinned.is_some() && now != pinned
}

/// The account new sessions start on, while it is still there; else the main one.
pub fn default_account(app: &Snowkite) -> &str {
    preferences(app).default_account.as_deref().filter(|id| find(app, id).is_some()).unwrap_or_default()
}

pub fn default_first(app: &Snowkite) -> Vec<&AccountInfo> {
    let chosen = default_account(app);
    let mut all: Vec<_> = app.state.accounts.accounts().iter().collect();
    all.sort_by_key(|account| account.id != chosen);
    all
}

/// The agents sessions may use that were found here; none on a device held to its scope.
pub fn agents(app: &Snowkite) -> Vec<WorkerCli> {
    if is_limited(&app.state.store) {
        return vec![];
    }
    let (preferences, status) = (preferences(app), &app.state.store.home(None).worker_status);
    agent_clis(preferences.agents.as_deref().unwrap_or_default()).into_iter().filter(|cli| status.contains_key(cli) && agent_on(cli, preferences)).collect()
}

pub fn is_ready(app: &Snowkite, cli: &str) -> bool {
    app.state.store.home(None).worker_status.get(cli) == Some(&WorkerSignIn::Ready)
}

pub fn percent(utilization: f64) -> f64 {
    js::round(utilization * 100.0).clamp(0.0, 100.0)
}

/// Its five hours, none on a plan without them, and the fullest of the others.
pub fn windows_of(quota: &Quota) -> (Option<QuotaWindow>, Option<QuotaWindow>) {
    let named = quota.windows.iter().find(|window| window.name == "five_hour").cloned();
    let five = named.or_else(|| quota.five_hour.map(|utilization| QuotaWindow { name: "five_hour".into(), utilization, resets_at: quota.resets_at }));
    let others = quota.windows.iter().filter(|window| window.name != "five_hour");
    (five, others.reduce(|most, window| if window.utilization > most.utilization { window } else { most }).cloned())
}

/// In percent; none before Claude Code said anything.
pub fn usage_of(account: &AccountInfo, now: f64) -> Option<(Option<f64>, Option<f64>)> {
    let quota = live_quota(account.quota.as_ref()?, now);
    let longer = windows_of(&quota).1.map(|window| percent(window.utilization));
    (quota.five_hour.is_some() || longer.is_some()).then(|| (quota.five_hour.map(percent), longer))
}

pub fn account_color(color: Option<&AccountColor>, theme: &Theme) -> Color {
    let c = &theme.colors;
    match color {
        Some(AccountColor::Green) => c.account_green,
        Some(AccountColor::Violet) => c.account_violet,
        Some(AccountColor::Pink) => c.account_pink,
        Some(AccountColor::Teal) => c.account_teal,
        Some(AccountColor::Sand) => c.account_sand,
        _ => c.account_orange,
    }
}

/// The ground and the ink of the mark of who serves an account's models.
pub fn provider_ink(provider: &ApiProvider, theme: &Theme) -> (Color, Color) {
    let c = &theme.colors;
    match provider {
        ApiProvider::Anthropic => (c.tint_3, c.text_secondary),
        ApiProvider::Deepseek => (c.working.alpha(0.18), c.working),
        ApiProvider::Openrouter => (c.field, c.text),
        ApiProvider::Bedrock => (c.permission.alpha(0.18), c.permission),
        ApiProvider::Ollama | ApiProvider::Lmstudio => (c.tint_2, c.text_secondary),
        _ => (c.field, c.text_muted),
    }
}

/// The mark of an account, `size` points across: Claude's in its colour, or that of who serves its models.
pub fn account_badge(account: &AccountInfo, size: f32, theme: &Theme) -> El {
    // on whole pairs of points, as the page has it
    let inner = (size * 0.31).round() * 2.0;
    let badge = el().size(size, size).center().radius(size / 2.0).a11y_hidden();
    match &account.api {
        None => {
            let color = account_color(account.color.as_ref(), theme);
            badge.fill(color.alpha(0.14)).border(1.0, color.alpha(0.28)).child(agent_logo("claude", inner).color(color))
        }
        Some(api) => {
            let (ground, ink) = provider_ink(&api.provider, theme);
            badge.fill(ground).child(icons::sized(icons::provider_icon(api.provider.as_str()), inner).color(ink))
        }
    }
}

pub fn cli_badge(cli: &str, missing: bool, size: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let look = match cli {
        _ if missing => Badge::Missing { edge: c.line, text: c.text_muted },
        "codex" => Badge::Here(c.codex),
        "gemini" => Badge::Here(c.gemini),
        "kimi" => Badge::Here(c.kimi),
        "opencode" => Badge::Here(c.opencode),
        _ => Badge::Here(c.custom_agent),
    };
    agent_badge(cli, size, look)
}

#[cfg(test)]
mod tests {
    use snowkite_core::protocol::ClaudeAccount;

    use super::*;

    /// is true only when signed in as another email than the pinned one
    #[test]
    fn an_account_moved_only_when_signed_in_as_another() {
        let account = |logged_in, email: Option<&str>, pinned: Option<&str>| AccountInfo {
            claude: ClaudeAccount { logged_in, email: email.map(str::to_owned), ..ClaudeAccount::default() },
            pinned_email: pinned.map(str::to_owned),
            ..AccountInfo::default()
        };
        let me = Some("me@example.com");
        assert!(moved(&account(true, Some("work@example.com"), me)));
        assert!(!moved(&account(true, Some("Me@Example.com"), me)));
        assert!(!moved(&account(true, me, None)));
        assert!(!moved(&account(false, None, me)));
        assert!(!moved(&account(true, Some(""), me)));
    }

    #[test]
    fn a_window_past_its_reset_is_empty_and_a_plan_may_have_no_five_hours() {
        let window = |name: &str, utilization, resets_at| QuotaWindow { name: name.into(), utilization, resets_at };
        let of = |quota| usage_of(&AccountInfo { quota: Some(quota), ..AccountInfo::default() }, 10_000.0 * 1000.0);
        let quota = Quota { five_hour: Some(0.5), resets_at: Some(9_000.0), windows: vec![window("seven_day", 0.2, None), window("opus", 0.804, Some(20_000.0))], seen_at: None };
        assert_eq!(of(quota), Some((Some(0.0), Some(80.0))));
        assert_eq!(of(Quota { windows: vec![window("seven_day", 1.2, None)], ..Quota::default() }), Some((None, Some(100.0))));
        assert_eq!(of(Quota::default()), None);
    }
}
