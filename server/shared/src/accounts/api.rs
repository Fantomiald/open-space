//! shared/api-accounts.ts, account-colors.ts and protocol.ts `accountMoved`: the accounts the sessions run on.

use serde_json::Value;
use url::Url;

use super::js;
use crate::types::{AccountApi, AccountColor, ApiError, ApiModels, ApiProvider, ModelAlias, Num, Record, Secret};

pub const API_PROVIDERS: [&str; 7] = ["anthropic", "deepseek", "openrouter", "bedrock", "ollama", "lmstudio", "custom"];
pub const MODEL_ALIASES: [ModelAlias; 3] = [ModelAlias::Opus, ModelAlias::Sonnet, ModelAlias::Haiku];

/// How a provider takes its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    ApiKey,
    Token,
    Bedrock,
}

/// What a provider starts with. `token`: what a local server wants as a key without checking it, so none is asked (see
/// [`api_key_for`]).
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub url: &'static str,
    /// opus, sonnet, haiku
    pub models: [&'static str; 3],
    pub key: KeyKind,
    pub token: Option<&'static str>,
}

/// `PRESETS[provider]`: none for a provider this version does not know.
pub fn preset(provider: &ApiProvider) -> Option<Preset> {
    let preset = |url, models, key, token| Some(Preset { url, models, key, token });
    let claude = [""; 3];
    match provider {
        ApiProvider::Anthropic => preset("", claude, KeyKind::ApiKey, None),
        ApiProvider::Deepseek => preset("https://api.deepseek.com/anthropic", ["deepseek-v4-pro", "deepseek-flash", "deepseek-flash"], KeyKind::Token, None),
        ApiProvider::Openrouter => {
            preset("https://openrouter.ai/api", ["anthropic/claude-opus-5.5", "anthropic/claude-sonnet-5", "anthropic/claude-haiku-5.5"], KeyKind::Token, None)
        }
        ApiProvider::Bedrock => preset("", claude, KeyKind::Bedrock, None),
        // models run on this computer: the names to fill are the ones the server lists (ollama list, LM Studio's model tab)
        ApiProvider::Ollama => preset("http://localhost:11434", claude, KeyKind::Token, Some("ollama")),
        ApiProvider::Lmstudio => preset("http://localhost:1234", claude, KeyKind::Token, Some("lmstudio")),
        ApiProvider::Custom => preset("", claude, KeyKind::Token, None),
        ApiProvider::Other(_) => None,
    }
}

/// The variable a program reads its key from, by provider: an agent asking for it (`os-secret ask DEEPSEEK_API_KEY`) is
/// offered the key of an account of that provider. None for Bedrock (a bearer token) nor a custom endpoint.
pub fn key_name(provider: &ApiProvider) -> Option<&'static str> {
    match provider {
        ApiProvider::Anthropic => Some("ANTHROPIC_API_KEY"),
        ApiProvider::Deepseek => Some("DEEPSEEK_API_KEY"),
        ApiProvider::Openrouter => Some("OPENROUTER_API_KEY"),
        _ => None,
    }
}

/// The token sent to a custom endpoint on this computer when no key was typed.
pub const LOCAL_TOKEN: &str = "local";

pub fn runs_claude(api: Option<&AccountApi>) -> bool {
    api.is_none_or(|api| matches!(api.provider, ApiProvider::Anthropic | ApiProvider::Bedrock))
}

/// Its answers say what they used only once finished: they are counted then.
pub fn counts_at_end(provider: Option<&ApiProvider>) -> bool {
    matches!(provider, Some(ApiProvider::Openrouter | ApiProvider::Deepseek | ApiProvider::Custom))
}

const LOCAL_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

fn on_this_computer(url: &Url) -> bool {
    url.host_str().is_some_and(|host| LOCAL_HOSTS.contains(&host))
}

/// An endpoint on this computer: the two local presets, or a custom address on localhost. No key is asked.
pub fn is_local_api(provider: &ApiProvider, url: &str) -> bool {
    is_free_api(Some(provider)) || (*provider == ApiProvider::Custom && Url::parse(url).is_ok_and(|url| on_this_computer(&url)))
}

/// A model run on this computer by one of the local presets (Ollama, LM Studio): nothing is paid for, so no budget and no
/// cost counted. A custom endpoint on localhost may be a proxy to a paid API: it keeps its budget and its spend.
pub fn is_free_api(provider: Option<&ApiProvider>) -> bool {
    provider.and_then(preset).is_some_and(|preset| preset.token.is_some())
}

/// The key stored for an account: the one typed, else the token a local endpoint wants, else none (the account is then
/// unusable).
pub fn api_key_for(provider: &ApiProvider, url: &str, typed: &str) -> Secret {
    let typed = js::trim(typed);
    let key = match typed {
        "" if is_local_api(provider, url) => preset(provider).and_then(|preset| preset.token).unwrap_or(LOCAL_TOKEN),
        typed => typed,
    };
    Secret::from(key.to_owned())
}

/// `^[A-Za-z0-9][A-Za-z0-9._:/@~[\]-]{0,119}$`
fn is_model(model: &str) -> bool {
    model.len() <= 120 && model.starts_with(|first: char| first.is_ascii_alphanumeric()) && model.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._:/@~[]-".contains(&byte))
}

/// `^[a-z]{2}(?:-[a-z]+)+-\d$`
fn is_region(region: &str) -> bool {
    let parts: Vec<&str> = region.split('-').collect();
    let word = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase());
    match parts.as_slice() {
        [first, middle @ .., last] => {
            first.len() == 2 && word(first) && !middle.is_empty() && middle.iter().all(|part| word(part)) && last.len() == 1 && last.bytes().all(|byte| byte.is_ascii_digit())
        }
        _ => false,
    }
}

pub const MAX_BUDGET: f64 = 100_000.0;
pub const MAX_KEY: usize = 400;

pub fn is_api_provider(value: &str) -> bool {
    API_PROVIDERS.contains(&value)
}

fn is_endpoint(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| url.scheme() == "https" || (url.scheme() == "http" && on_this_computer(&url)))
}

/// `Number(value)` of what a budget may be; anything else gives NaN, which is refused.
// ponytail: decimal numbers only, no 0x10: the form sends a number or what was typed in a number field
fn number_of(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(on) => f64::from(u8::from(*on)),
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => match js::trim(text) {
            "" => 0.0,
            text => text.parse().unwrap_or(f64::NAN),
        },
        // a list is read as its text: Number([]) is 0, a list of one is what it holds
        Value::Array(list) => match list.as_slice() {
            [] => 0.0,
            [one] if !one.is_boolean() => number_of(one),
            _ => f64::NAN,
        },
        _ => f64::NAN,
    }
}

fn text_of(value: Option<&Value>) -> &str {
    value.and_then(Value::as_str).map(js::trim).unwrap_or_default()
}

/// An account's endpoint as the page sends it or as it was saved, checked.
pub fn parse_account_api(raw: &Value) -> Result<AccountApi, ApiError> {
    let provider = raw.get("provider").and_then(Value::as_str).filter(|name| is_api_provider(name)).map(ApiProvider::from);
    let Some((provider, preset)) = provider.and_then(|provider| preset(&provider).map(|preset| (provider, preset))) else {
        return Err(ApiError::Provider);
    };
    let custom = provider == ApiProvider::Custom;
    let url = if custom { text_of(raw.get("url")).trim_end_matches('/') } else { preset.url }.to_owned();
    if custom && !is_endpoint(&url) {
        return Err(ApiError::Url);
    }
    let region = match (&provider, text_of(raw.get("region"))) {
        (ApiProvider::Bedrock, "") => "us-east-1",
        (ApiProvider::Bedrock, region) => region,
        _ => "",
    };
    if !region.is_empty() && !is_region(region) {
        return Err(ApiError::Region);
    }
    let given = raw.get("models").and_then(Value::as_object);
    let mut models = preset.models.map(str::to_owned);
    for (alias, model) in MODEL_ALIASES.iter().zip(&mut models) {
        if let Some(value) = given.and_then(|given| given.get(alias.as_str())) {
            *model = text_of(Some(value)).to_owned();
        }
        if !model.is_empty() && !is_model(model) {
            return Err(ApiError::Model);
        }
    }
    // a local model is named once and serves the other aliases too, as Claude Code asks for all three
    if preset.token.is_some() {
        let first = models.iter().find(|model| !model.is_empty()).cloned().ok_or(ApiError::Model)?;
        for model in models.iter_mut().filter(|model| model.is_empty()) {
            model.clone_from(&first);
        }
    }
    let budget = match raw.get("budget") {
        Some(value) if value != "" && preset.token.is_none() => number_of(value),
        _ => 0.0,
    };
    if !budget.is_finite() || !(0.0..=MAX_BUDGET).contains(&budget) {
        return Err(ApiError::Budget);
    }
    let [opus, sonnet, haiku] = models;
    Ok(AccountApi { provider, url, region: region.to_owned(), models: ApiModels { opus, sonnet, haiku }, budget: Num((budget * 100.0).round() / 100.0) })
}

/// What Claude Code is given to run on this account: the endpoint, the key and the model behind each alias.
pub fn api_env(api: &AccountApi, key: &Secret) -> Record<Secret> {
    let mut env: Vec<(&str, Secret)> = Vec::new();
    let plain = |value: &str| Secret::from(value.to_owned());
    match preset(&api.provider).map(|preset| preset.key) {
        Some(KeyKind::ApiKey) => env.push(("ANTHROPIC_API_KEY", key.clone())),
        Some(KeyKind::Bedrock) => env.extend([("CLAUDE_CODE_USE_BEDROCK", plain("1")), ("AWS_BEARER_TOKEN_BEDROCK", key.clone()), ("AWS_REGION", plain(&api.region))]),
        Some(KeyKind::Token) => env.extend([("ANTHROPIC_BASE_URL", plain(&api.url)), ("ANTHROPIC_AUTH_TOKEN", key.clone()), ("ANTHROPIC_API_KEY", plain(""))]),
        // a saved account of a provider this version does not know was refused when it was read
        None => {}
    }
    let ApiModels { opus, sonnet, haiku } = &api.models;
    let models =
        [("ANTHROPIC_DEFAULT_OPUS_MODEL", opus), ("ANTHROPIC_DEFAULT_FABLE_MODEL", opus), ("ANTHROPIC_DEFAULT_SONNET_MODEL", sonnet), ("ANTHROPIC_DEFAULT_HAIKU_MODEL", haiku)];
    env.extend(models.iter().filter(|(_, model)| !model.is_empty()).map(|(name, model)| (*name, plain(model))));
    env.into_iter().map(|(name, value)| (name.to_owned(), value)).collect()
}

/// The month of a time, "YYYY-MM", in UTC.
pub fn month_of(at: f64) -> String {
    jiff::Timestamp::from_millisecond(at as i64).map(|time| time.strftime("%Y-%m").to_string()).unwrap_or_default()
}

pub const ACCOUNT_COLORS: [AccountColor; 6] = [AccountColor::Orange, AccountColor::Green, AccountColor::Violet, AccountColor::Pink, AccountColor::Teal, AccountColor::Sand];

pub fn is_account_color(value: &str) -> bool {
    !matches!(AccountColor::from(value), AccountColor::Other(_))
}

/// Each account's colour: the one it has, else the first no other wears, starting over once all are taken.
pub fn color_accounts(ids: &[String], known: &Record<AccountColor>) -> Record<AccountColor> {
    let mut colors: Record<AccountColor> = ids.iter().filter_map(|id| known.get(id).map(|color| (id.clone(), color.clone()))).collect();
    for (index, id) in ids.iter().enumerate() {
        if colors.get(id).is_some() {
            continue;
        }
        let free = ACCOUNT_COLORS.iter().find(|color| !colors.iter().any(|(_, worn)| worn == *color));
        let color = free.unwrap_or(&ACCOUNT_COLORS[index % ACCOUNT_COLORS.len()]).clone();
        colors.insert(id.clone(), color);
    }
    colors
}

/// Signed in as another email than the one the account was pinned to.
pub fn account_moved(logged_in: bool, email: Option<&str>, pinned: Option<&str>) -> bool {
    let (email, pinned) = (email.unwrap_or_default(), pinned.unwrap_or_default());
    logged_in && !email.is_empty() && !pinned.is_empty() && email.to_lowercase() != pinned.to_lowercase()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::types::{AccountColor, ApiError, ApiProvider, Secret};

    fn parse(raw: Value) -> AccountApi {
        parse_account_api(&raw).expect("an account that runs")
    }

    fn json_of(value: impl serde::Serialize) -> Value {
        serde_json::to_value(value).expect("JSON")
    }

    fn env(api: &AccountApi, key: &str) -> Value {
        Value::Object(api_env(api, &Secret::from(key.to_owned())).iter().map(|(name, value)| (name.to_owned(), value.expose().into())).collect())
    }

    fn key(api: &AccountApi, typed: &str) -> String {
        api_key_for(&api.provider, &api.url, typed).expose().to_owned()
    }

    fn local(api: &AccountApi) -> bool {
        is_local_api(&api.provider, &api.url)
    }

    /// fills a provider's endpoint and models, and keeps the ones given
    #[test]
    fn fills_the_endpoint_and_models() {
        assert_eq!(
            json_of(parse(json!({ "provider": "deepseek" }))),
            json!({ "provider": "deepseek", "url": "https://api.deepseek.com/anthropic", "region": "",
                "models": { "opus": "deepseek-v4-pro", "sonnet": "deepseek-flash", "haiku": "deepseek-flash" }, "budget": 0 })
        );
        let models = json!({ "opus": "moonshotai/kimi-k3", "sonnet": "", "haiku": "qwen/qwen3[1m]" });
        let own = parse(json!({ "provider": "openrouter", "url": "https://evil.example", "models": models, "budget": "25.505" }));
        assert_eq!(own.url, "https://openrouter.ai/api", "only a custom endpoint takes its address");
        assert_eq!(json_of(&own.models), models);
        assert_eq!(own.budget.0, 25.51);
        assert_eq!(parse(json!({ "provider": "bedrock" })).region, "us-east-1");
    }

    /// refuses what it cannot run
    #[test]
    fn refuses_what_it_cannot_run() {
        let error = |raw: Value| parse_account_api(&raw).err();
        assert_eq!(error(json!({ "provider": "gemini" })), Some(ApiError::Provider));
        assert_eq!(error(json!({ "provider": "custom", "url": "http://example.com" })), Some(ApiError::Url));
        assert_eq!(error(json!({ "provider": "custom", "url": "http://localhost:4000/" })), None);
        assert_eq!(error(json!({ "provider": "bedrock", "region": "mars" })), Some(ApiError::Region));
        assert_eq!(error(json!({ "provider": "deepseek", "models": { "opus": "a b" } })), Some(ApiError::Model));
        assert_eq!(error(json!({ "provider": "deepseek", "budget": -1 })), Some(ApiError::Budget));
    }

    #[test]
    fn reads_a_budget_as_javascript_reads_a_number() {
        let budget = |value: Value| parse_account_api(&json!({ "provider": "deepseek", "budget": value })).map(|api| api.budget.0);
        assert_eq!(budget(json!(null)), Ok(0.0));
        assert_eq!(budget(json!(" 12 ")), Ok(12.0));
        assert_eq!(budget(json!("  ")), Ok(0.0));
        assert_eq!(budget(json!(100_000)), Ok(100_000.0));
        assert_eq!(budget(json!([])), Ok(0.0));
        // a list is read as its text: Number([5]) is 5
        assert_eq!(budget(json!([5])), Ok(5.0));
        for bad in [json!("12px"), json!("Infinity"), json!("nan"), json!(100_001), json!({}), json!([1, 2]), json!([true])] {
            assert_eq!(budget(bad.clone()), Err(ApiError::Budget), "{bad}");
        }
    }

    /// gives Claude Code the endpoint, the key and the model behind each alias
    #[test]
    fn gives_claude_the_endpoint_key_and_models() {
        assert_eq!(
            env(&parse(json!({ "provider": "deepseek" })), "sk-1"),
            json!({ "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic", "ANTHROPIC_AUTH_TOKEN": "sk-1", "ANTHROPIC_API_KEY": "",
                "ANTHROPIC_DEFAULT_OPUS_MODEL": "deepseek-v4-pro", "ANTHROPIC_DEFAULT_FABLE_MODEL": "deepseek-v4-pro",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "deepseek-flash", "ANTHROPIC_DEFAULT_HAIKU_MODEL": "deepseek-flash" })
        );
        assert_eq!(env(&parse(json!({ "provider": "anthropic" })), "sk-ant"), json!({ "ANTHROPIC_API_KEY": "sk-ant" }));
        assert_eq!(
            env(&parse(json!({ "provider": "bedrock", "region": "eu-west-3" })), "bk"),
            json!({ "CLAUDE_CODE_USE_BEDROCK": "1", "AWS_BEARER_TOKEN_BEDROCK": "bk", "AWS_REGION": "eu-west-3" })
        );
    }

    /// tells which accounts run Claude's models
    #[test]
    fn tells_which_accounts_run_claude() {
        assert!(runs_claude(None));
        assert!(runs_claude(Some(&parse(json!({ "provider": "bedrock" })))));
        assert!(!runs_claude(Some(&parse(json!({ "provider": "deepseek" })))));
        // Date.UTC(2026, 11, 31, 23)
        assert_eq!(month_of(1_798_758_000_000.0), "2026-12");
    }

    /// points Claude Code at the local server with its placeholder token, one model name serving the three aliases
    #[test]
    fn points_claude_at_a_local_server() {
        let ollama = parse(json!({ "provider": "ollama", "url": "https://evil.example", "models": { "opus": "qwen3-coder", "sonnet": "", "haiku": "qwen3:4b" }, "budget": 50 }));
        assert_eq!(
            json_of(&ollama),
            json!({ "provider": "ollama", "url": "http://localhost:11434", "region": "", "models": { "opus": "qwen3-coder", "sonnet": "qwen3-coder", "haiku": "qwen3:4b" }, "budget": 0 })
        );
        assert_eq!(
            env(&ollama, &key(&ollama, "")),
            json!({ "ANTHROPIC_BASE_URL": "http://localhost:11434", "ANTHROPIC_AUTH_TOKEN": "ollama", "ANTHROPIC_API_KEY": "",
                "ANTHROPIC_DEFAULT_OPUS_MODEL": "qwen3-coder", "ANTHROPIC_DEFAULT_FABLE_MODEL": "qwen3-coder",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "qwen3-coder", "ANTHROPIC_DEFAULT_HAIKU_MODEL": "qwen3:4b" })
        );
        let lmstudio = parse(json!({ "provider": "lmstudio", "models": { "sonnet": "qwen/qwen3-coder-30b" } }));
        assert_eq!(lmstudio.url, "http://localhost:1234");
        assert_eq!(key(&lmstudio, ""), "lmstudio");
        assert!(!runs_claude(Some(&lmstudio)));
    }

    /// needs a model name, since there is no default to fall back on
    #[test]
    fn needs_a_local_model_name() {
        assert_eq!(parse_account_api(&json!({ "provider": "ollama" })), Err(ApiError::Model));
        assert_eq!(parse_account_api(&json!({ "provider": "lmstudio", "models": { "opus": " " } })), Err(ApiError::Model));
    }

    /// asks no key for a local endpoint, a typed one still wins, and a remote one still needs its own
    #[test]
    fn asks_no_key_for_a_local_endpoint() {
        let proxy = parse(json!({ "provider": "custom", "url": "http://localhost:4000/" }));
        assert_eq!((local(&proxy), key(&proxy, "").as_str(), key(&proxy, " sk-1 ").as_str()), (true, "local", "sk-1"));
        let remote = parse(json!({ "provider": "custom", "url": "https://llm.example.org" }));
        assert_eq!((local(&remote), key(&remote, "").as_str()), (false, ""));
        assert_eq!(key(&parse(json!({ "provider": "deepseek" })), ""), "");
    }

    /// has no budget on a local model preset, which never runs out; a custom endpoint on this computer keeps its own
    #[test]
    fn has_no_budget_on_a_local_preset() {
        assert_eq!(parse(json!({ "provider": "ollama", "models": { "opus": "qwen3-coder" }, "budget": 30 })).budget.0, 0.0);
        assert_eq!(parse(json!({ "provider": "lmstudio", "models": { "opus": "qwen3-coder" }, "budget": 30 })).budget.0, 0.0);
        // a proxy on localhost may stand in for a paid API: it needs no key, but it is paid for
        let proxy = parse(json!({ "provider": "custom", "url": "http://127.0.0.1:8080", "budget": 30 }));
        assert_eq!(proxy.budget.0, 30.0);
        assert_eq!((local(&proxy), is_free_api(Some(&proxy.provider))), (true, false));
        assert_eq!((is_free_api(Some(&ApiProvider::Ollama)), is_free_api(Some(&ApiProvider::Lmstudio)), is_free_api(None)), (true, true, false));
    }

    #[test]
    fn counts_at_the_end_where_answers_only_then_say_what_they_used() {
        assert!(counts_at_end(Some(&ApiProvider::Openrouter)) && counts_at_end(Some(&ApiProvider::Custom)));
        assert!(!counts_at_end(Some(&ApiProvider::Anthropic)) && !counts_at_end(None));
        assert_eq!((key_name(&ApiProvider::Deepseek), key_name(&ApiProvider::Bedrock)), (Some("DEEPSEEK_API_KEY"), None));
    }

    fn colors(ids: &[&str], known: &[(&str, AccountColor)]) -> Value {
        let ids: Vec<String> = ids.iter().map(|&id| id.to_owned()).collect();
        json_of(color_accounts(&ids, &known.iter().map(|(id, color)| ((*id).to_owned(), color.clone())).collect()))
    }

    /// gives each account the first colour no other wears, and keeps the ones chosen
    #[test]
    fn gives_each_account_a_free_colour() {
        assert_eq!(colors(&["", "work", "client"], &[]), json!({ "": "orange", "work": "green", "client": "violet" }));
        assert_eq!(colors(&["", "work", "client"], &[("client", AccountColor::Orange)]), json!({ "client": "orange", "": "green", "work": "violet" }));
    }

    /// forgets an account gone, and starts over once every colour is worn
    #[test]
    fn starts_over_once_every_colour_is_worn() {
        assert_eq!(colors(&[""], &[("gone", AccountColor::Pink), ("", AccountColor::Teal)]), json!({ "": "teal" }));
        let ids: Vec<String> = (0..=ACCOUNT_COLORS.len()).map(|index| format!("a{index}")).collect();
        let worn = color_accounts(&ids, &Default::default());
        assert_eq!(worn.get(&format!("a{}", ACCOUNT_COLORS.len())), Some(&ACCOUNT_COLORS[0]));
    }

    /// is true only when signed in as another email than the pinned one
    #[test]
    fn tells_an_account_that_moved() {
        assert!(account_moved(true, Some("work@example.com"), Some("me@example.com")));
        assert!(!account_moved(true, Some("Me@Example.com"), Some("me@example.com")));
        assert!(!account_moved(true, Some("me@example.com"), None));
        assert!(!account_moved(false, None, Some("me@example.com")));
        assert!(!account_moved(true, Some(""), Some("me@example.com")));
    }
}
