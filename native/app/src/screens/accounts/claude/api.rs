//! An account paid by a key, or run on this computer (`shared/api-accounts.ts`): what each maker needs, and whether
//! what is typed makes one. The server checks it again.

use atrium_core::protocol::{AccountApi, ApiModels, ApiProvider};
use atrium_core::rules::js;

pub const PROVIDERS: [ApiProvider; 7] =
    [ApiProvider::Anthropic, ApiProvider::Deepseek, ApiProvider::Openrouter, ApiProvider::Bedrock, ApiProvider::Ollama, ApiProvider::Lmstudio, ApiProvider::Custom];

/// The names Claude Code asks a model by.
pub const ALIASES: [&str; 3] = ["opus", "sonnet", "haiku"];

pub const REGION: &str = "us-east-1";
const MAX_BUDGET: f64 = 100_000.0;
const LOCAL_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

/// What is typed for one, as it is typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Typed<'a> {
    pub provider: &'a ApiProvider,
    pub url: &'a str,
    pub region: &'a str,
    /// one for each of [`ALIASES`]
    pub models: [&'a str; 3],
    pub budget: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wrong {
    Provider,
    Url,
    Region,
    Model,
    Budget,
}

fn preset_url(provider: &ApiProvider) -> &'static str {
    match provider {
        ApiProvider::Deepseek => "https://api.deepseek.com/anthropic",
        ApiProvider::Openrouter => "https://openrouter.ai/api",
        ApiProvider::Ollama => "http://localhost:11434",
        ApiProvider::Lmstudio => "http://localhost:1234",
        _ => "",
    }
}

/// The models a maker's account starts with, one for each of [`ALIASES`].
pub fn preset_models(provider: &ApiProvider) -> [&'static str; 3] {
    match provider {
        ApiProvider::Deepseek => ["deepseek-v4-pro", "deepseek-flash", "deepseek-flash"],
        ApiProvider::Openrouter => ["anthropic/claude-opus-5.5", "anthropic/claude-sonnet-5", "anthropic/claude-haiku-5.5"],
        _ => [""; 3],
    }
}

/// A model run on this computer by Ollama or LM Studio: nothing is paid for, so no key, no budget, no cost.
pub fn is_free(provider: &ApiProvider) -> bool {
    matches!(provider, ApiProvider::Ollama | ApiProvider::Lmstudio)
}

/// It answers on this computer: no key is asked. An address of one's own there may still be paid for.
pub fn is_local(provider: &ApiProvider, url: &str) -> bool {
    is_free(provider) || *provider == ApiProvider::Custom && address(url).is_some_and(|(_, host)| LOCAL_HOSTS.contains(&host.as_str()))
}

/// Whether it runs Claude's own models.
pub fn runs_claude(provider: &ApiProvider) -> bool {
    matches!(provider, ApiProvider::Anthropic | ApiProvider::Bedrock)
}

/// Whether an address is safe, and the host it names.
fn address(url: &str) -> Option<(bool, String)> {
    let (scheme, rest) = url.trim().split_once("://")?;
    let safe = match scheme.to_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let place = rest.split(['/', '?', '#']).next()?;
    let place = place.rsplit_once('@').map_or(place, |(_, place)| place);
    let (host, port) = match place.rfind(':').filter(|at| !place[*at..].contains(']')) {
        Some(at) => (&place[..at], &place[at + 1..]),
        None => (place, ""),
    };
    let named = !host.is_empty() && !host.chars().any(|c| js::is_space(c) || "<>^|%\\".contains(c));
    (named && (port.is_empty() || port.parse::<u16>().is_ok())).then(|| (safe, host.to_lowercase()))
}

fn is_model(name: &str) -> bool {
    name.len() <= 120 && name.starts_with(|c: char| c.is_ascii_alphanumeric()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "._:/@~[]-".contains(c))
}

/// As "eu-west-3".
fn is_region(name: &str) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    let [first, middle @ .., last] = parts.as_slice() else { return false };
    let letters = |part: &&str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase());
    first.len() == 2 && letters(first) && !middle.is_empty() && middle.iter().all(letters) && last.len() == 1 && last.bytes().all(|b| b.is_ascii_digit())
}

/// The amount typed, with a point or a comma; 0 for none.
fn budget_of(typed: &str) -> Option<f64> {
    let typed = typed.trim().replace(',', ".");
    if typed.is_empty() {
        return Some(0.0);
    }
    let amount: f64 = typed.parse().ok()?;
    (0.0..=MAX_BUDGET).contains(&amount).then(|| js::round(amount * 100.0) / 100.0)
}

/// The account what is typed makes, or the first thing wrong with it.
pub fn parse(typed: &Typed) -> Result<AccountApi, Wrong> {
    let provider = typed.provider;
    if matches!(provider, ApiProvider::Other(_)) {
        return Err(Wrong::Provider);
    }
    let own = *provider == ApiProvider::Custom;
    let url = if own { js::trim(typed.url).trim_end_matches('/') } else { preset_url(provider) };
    if own && !address(url).is_some_and(|(safe, host)| safe || LOCAL_HOSTS.contains(&host.as_str())) {
        return Err(Wrong::Url);
    }
    let region = match (provider, js::trim(typed.region)) {
        (ApiProvider::Bedrock, "") => REGION,
        (ApiProvider::Bedrock, region) => region,
        _ => "",
    };
    if !region.is_empty() && !is_region(region) {
        return Err(Wrong::Region);
    }
    let mut models = typed.models.map(js::trim);
    if models.iter().any(|model| !model.is_empty() && !is_model(model)) {
        return Err(Wrong::Model);
    }
    if is_free(provider) {
        // named once, it serves the other names too, as Claude Code asks for all three
        let first = models.into_iter().find(|model| !model.is_empty()).ok_or(Wrong::Model)?;
        models = models.map(|model| if model.is_empty() { first } else { model });
    }
    let budget = if is_free(provider) { 0.0 } else { budget_of(typed.budget).ok_or(Wrong::Budget)? };
    let [opus, sonnet, haiku] = models.map(str::to_owned);
    Ok(AccountApi { provider: provider.clone(), url: url.to_owned(), region: region.to_owned(), models: ApiModels { opus, sonnet, haiku }, budget })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(provider: &ApiProvider) -> Typed<'_> {
        Typed { provider, url: "", region: "", models: preset_models(provider), budget: "" }
    }

    fn models(api: &AccountApi) -> [&str; 3] {
        [&api.models.opus, &api.models.sonnet, &api.models.haiku]
    }

    /// fills a provider's endpoint and models, and keeps the ones given
    #[test]
    fn a_makers_address_and_models_are_filled_in() {
        let api = parse(&typed(&ApiProvider::Deepseek)).expect("an account");
        assert_eq!((api.url.as_str(), models(&api), api.budget), ("https://api.deepseek.com/anthropic", ["deepseek-v4-pro", "deepseek-flash", "deepseek-flash"], 0.0));
        let own = Typed { url: "https://evil.example", models: ["moonshotai/kimi-k3", "", "qwen/qwen3[1m]"], budget: "25.505", ..typed(&ApiProvider::Openrouter) };
        let own = parse(&own).expect("an account");
        assert_eq!(own.url, "https://openrouter.ai/api", "only a custom endpoint takes its address");
        assert_eq!((models(&own), own.budget), (["moonshotai/kimi-k3", "", "qwen/qwen3[1m]"], 25.51));
        assert_eq!(parse(&typed(&ApiProvider::Bedrock)).expect("an account").region, "us-east-1");
    }

    /// refuses what it cannot run
    #[test]
    fn what_cannot_run_is_refused() {
        let custom = |url| parse(&Typed { url, ..typed(&ApiProvider::Custom) });
        assert_eq!(parse(&typed(&ApiProvider::from("gemini"))), Err(Wrong::Provider));
        for url in [
            "",
            "http://example.com",
            "example.com",
            "ftp://example.com",
            "https://",
            "https://a b",
            "https://example.com:port",
            "http://localhost.example.com",
            "http://localhost@example.com",
        ] {
            assert_eq!(custom(url), Err(Wrong::Url), "{url}");
        }
        for url in ["http://localhost:4000/", "http://[::1]:4000", "HTTPS://example.com/v1?a=b"] {
            assert!(custom(url).is_ok(), "{url}");
        }
        for region in ["mars", "eu-west", "eu-3", "eu-west-33", "EU-west-3"] {
            assert_eq!(parse(&Typed { region, ..typed(&ApiProvider::Bedrock) }), Err(Wrong::Region), "{region}");
        }
        assert!(parse(&Typed { region: "us-gov-west-1", ..typed(&ApiProvider::Bedrock) }).is_ok());
        assert_eq!(parse(&Typed { models: ["a b", "", ""], ..typed(&ApiProvider::Deepseek) }), Err(Wrong::Model));
        for budget in ["-1", "a lot", "inf", "NaN", "100001"] {
            assert_eq!(parse(&Typed { budget, ..typed(&ApiProvider::Deepseek) }), Err(Wrong::Budget), "{budget}");
        }
        assert_eq!(parse(&Typed { budget: "12,5", ..typed(&ApiProvider::Deepseek) }).expect("an account").budget, 12.5);
    }

    /// tells which accounts run Claude's models
    #[test]
    fn claude_runs_on_its_makers_accounts() {
        assert!(runs_claude(&ApiProvider::Bedrock) && !runs_claude(&ApiProvider::Deepseek));
    }

    /// points Claude Code at the local server with its placeholder token, one model name serving the three aliases
    #[test]
    fn one_model_of_this_computer_serves_the_three_names() {
        let ollama = Typed { url: "https://evil.example", models: ["qwen3-coder", "", "qwen3:4b"], budget: "50", ..typed(&ApiProvider::Ollama) };
        let ollama = parse(&ollama).expect("an account");
        assert_eq!((ollama.url.as_str(), models(&ollama), ollama.budget), ("http://localhost:11434", ["qwen3-coder", "qwen3-coder", "qwen3:4b"], 0.0));
        let studio = parse(&Typed { models: ["", "qwen/qwen3-coder-30b", ""], ..typed(&ApiProvider::Lmstudio) }).expect("an account");
        assert_eq!(studio.url, "http://localhost:1234");
    }

    /// needs a model name, since there is no default to fall back on
    #[test]
    fn a_model_of_this_computer_is_named() {
        assert_eq!(parse(&typed(&ApiProvider::Ollama)), Err(Wrong::Model));
        assert_eq!(parse(&Typed { models: [" ", "", ""], ..typed(&ApiProvider::Lmstudio) }), Err(Wrong::Model));
    }

    /// asks no key for a local endpoint, a typed one still wins, and a remote one still needs its own
    #[test]
    fn no_key_is_asked_on_this_computer() {
        assert!(is_local(&ApiProvider::Custom, "http://localhost:4000/") && is_local(&ApiProvider::Ollama, ""));
        assert!(!is_local(&ApiProvider::Custom, "https://llm.example.org") && !is_local(&ApiProvider::Deepseek, ""));
    }

    /// has no budget on a local model preset, which never runs out; a custom endpoint on this computer keeps its own
    #[test]
    fn a_proxy_on_this_computer_keeps_its_budget() {
        let proxy = Typed { url: "http://127.0.0.1:8080", budget: "30", ..typed(&ApiProvider::Custom) };
        assert_eq!(parse(&proxy).expect("an account").budget, 30.0);
        assert!(is_local(&ApiProvider::Custom, proxy.url) && !is_free(&ApiProvider::Custom));
    }
    // not carried: gives Claude Code the endpoint, the key and the model behind each alias
    // because: only the server starts Claude Code
}
