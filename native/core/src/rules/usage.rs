//! shared/usage.ts: what the sessions cost, priced at public list prices. An estimate of what the same tokens would cost on
//! the API, not a bill.

use std::collections::HashMap;
use std::sync::LazyLock;

use fancy_regex::Regex;
use jiff::Timestamp;
use jiff::civil::Weekday;
use jiff::tz::TimeZone;

use crate::protocol::Tokens;

pub const USAGE_DAYS: u32 = 90;
pub const RECENT_HOURS: usize = 24;
pub const HOUR_MS: f64 = 3_600_000.0;

/// Dollars per million tokens. Cache writes are 1.25 x input for 5 min, 2 x for 1 h.
#[derive(Debug, Clone, Copy)]
struct Price {
    input: f64,
    output: f64,
    cache_read: f64,
    /// DeepSeek charges twice as much at its peak hours
    peak: bool,
}

const fn price(input: f64, output: f64, cache_read: f64) -> Price {
    Price { input, output, cache_read, peak: false }
}

const fn deepseek(input: f64, output: f64, cache_read: f64) -> Price {
    Price { input, output, cache_read, peak: true }
}

/// Anthropic's list prices (claude.com/pricing, as of 2026-10), by model id prefix: the first that matches wins, so longer
/// prefixes come first. Unknown models are left unpriced rather than guessed.
/// Other providers that Claude Code can reach through an Anthropic-compatible endpoint (ANTHROPIC_BASE_URL) follow.
const PRICES: &[(&str, Price)] = &[
    ("claude-fable-5-2", price(8.0, 40.0, 0.2)),
    ("claude-mythos-5-2", price(8.0, 40.0, 0.2)),
    ("claude-fable-5-1", price(10.0, 50.0, 0.25)),
    ("claude-mythos-5-1", price(10.0, 50.0, 0.25)),
    ("claude-fable-5", price(10.0, 50.0, 1.0)),
    ("claude-mythos-5", price(10.0, 50.0, 1.0)),
    ("claude-opus-5-6", price(4.0, 20.0, 0.2)),
    ("claude-opus-5-5", price(4.0, 20.0, 0.2)),
    ("claude-opus-5", price(5.0, 25.0, 0.5)),
    ("claude-opus-4-8", price(5.0, 25.0, 0.5)),
    ("claude-opus-4-7", price(5.0, 25.0, 0.5)),
    ("claude-opus-4-6", price(5.0, 25.0, 0.5)),
    ("claude-opus-4-5", price(5.0, 25.0, 0.5)),
    ("claude-opus-4", price(15.0, 75.0, 1.5)),
    ("claude-sonnet-5-6", price(2.0, 10.0, 0.1)),
    ("claude-sonnet-5-5", price(2.0, 10.0, 0.1)),
    ("claude-sonnet-5", price(2.0, 10.0, 0.2)),
    ("claude-sonnet-4", price(3.0, 15.0, 0.3)),
    ("claude-3-7-sonnet", price(3.0, 15.0, 0.3)),
    ("claude-haiku-5-5", price(0.1, 0.5, 0.01)),
    ("claude-haiku-4-5", price(1.0, 5.0, 0.1)),
    ("claude-3-5-haiku", price(0.8, 4.0, 0.08)),
    // DeepSeek (api-docs.deepseek.com/quick_start/pricing, as of 2026-12): no cache writes, a cache miss is plain input.
    ("deepseek-v4-pro", deepseek(0.66, 1.98, 0.022)),
    ("deepseek-v4-flash", deepseek(0.15, 0.6, 0.003)),
    ("deepseek-flash", deepseek(0.15, 0.6, 0.003)),
    // OpenRouter (openrouter.ai/api/v1/models/mistralai/mistral-5-flash/endpoints, as of 2026-12-22): the price before the
    // 50 % discount of the day, at the dearer of its two routes.
    ("mistral-5-flash", price(0.21, 0.6, 0.025)),
    ("mistral-5-nano", price(0.105, 0.3, 0.0125)),
];

/// The list prices Atrium ships for the models it has none of its own for, by model key: input, output, cache read. Read
/// from the file scripts/update-model-prices.ts writes, so that there is one copy of them.
pub fn model_prices() -> &'static HashMap<String, [f64; 3]> {
    static SHIPPED: LazyLock<HashMap<String, [f64; 3]>> = LazyLock::new(|| read_prices(include_str!("../../../../shared/model-prices-data.ts")));
    &SHIPPED
}

/// The table written in that file: one `"key": [input,output,cacheRead],` a line.
fn read_prices(source: &str) -> HashMap<String, [f64; 3]> {
    let row = |line: &str| {
        let (key, prices) = line.trim().strip_prefix('"')?.split_once("\": ")?;
        let prices = serde_json::from_str(prices.trim_end_matches(',')).ok()?;
        Some((key.to_owned(), prices))
    };
    source.lines().filter_map(row).collect()
}

/// The pattern written in the source: it compiles, or a test of this file says so.
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

/// What `pattern` matches taken out of `text`, the first time only, as `replace` does without `g`.
fn without(pattern: &Regex, text: &str) -> String {
    pattern.replace(text, "").into_owned()
}

/// A model's name without what an endpoint puts around it: a route, a region, a date or a version of Bedrock.
pub fn model_key(model: &str) -> String {
    static AROUND: LazyLock<[Regex; 4]> = LazyLock::new(|| [r"^.*/", r"^(?:[a-z]{2,6}\.)?anthropic\.", r"@.*$", r"-v[0-9]+:[0-9]+$"].map(regex));
    AROUND.iter().fold(model.to_lowercase(), |key, pattern| without(pattern, &key)).replace('.', "-")
}

pub fn is_claude_model(model: &str) -> bool {
    model_key(model).starts_with("claude-")
}

const FREE: Price = price(0.0, 0.0, 0.0);

fn listed_price(key: &str) -> Option<Price> {
    static PATTERNS: LazyLock<[Regex; 3]> = LazyLock::new(|| [r"\[[A-Za-z0-9_]+\]$|:[A-Za-z0-9_-]+$", r"-20[0-9]{6}$", r"-(?:minimal|low|medium|high|xhigh)$"].map(regex));
    let [variant, dated, effort] = &*PATTERNS;
    let plain = without(variant, key);
    let undated = without(dated, &plain);
    let shipped = model_prices();
    let [input, output, cache_read] = *[plain.as_str(), &undated, &without(effort, &undated)].into_iter().find_map(|name| shipped.get(name))?;
    Some(price(input, output, cache_read))
}

fn price_of(model: &str) -> Option<Price> {
    let key = model_key(model);
    if key.ends_with(":free") {
        return Some(FREE);
    }
    PRICES.iter().find(|(prefix, _)| key.starts_with(prefix)).map(|(_, price)| *price).or_else(|| listed_price(&key))
}

pub fn is_priced(model: &str) -> bool {
    price_of(model).is_some()
}

/// The time `at` (epoch ms) is; none past what a date can hold.
fn time_of(at: f64) -> Option<Timestamp> {
    Timestamp::from_millisecond(at as i64).ok()
}

pub fn is_deep_seek_peak(at: f64) -> bool {
    time_of(at).is_some_and(|time| {
        let time = time.to_zoned_datetime(TimeZone::UTC);
        !matches!(time.weekday(), Weekday::Saturday | Weekday::Sunday) && matches!(time.hour(), 1..=3 | 6..=9)
    })
}

/// What each kind of tokens cost, in dollars.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CostParts {
    pub input: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    pub output: f64,
}

/// What each kind of tokens cost in dollars at the model's list price (cache writes of both lengths together), 0 for a
/// model without one. `at`: when they were used, for a price that depends on the hour.
pub fn cost_parts(model: &str, tokens: &Tokens, fast: bool, at: Option<f64>) -> CostParts {
    let Some(price) = price_of(model) else {
        return CostParts::default();
    };
    let peak = price.peak && at.is_some_and(is_deep_seek_peak);
    let times = if fast { 2.0 } else { 1.0 } * if peak { 2.0 } else { 1.0 };
    let dollars = |count: f64, per_million: f64| ((count * per_million) / 1_000_000.0) * times;
    CostParts {
        input: dollars(tokens.input as f64, price.input),
        cache_write: dollars(tokens.cache_write_5m as f64 * 1.25 + tokens.cache_write_1h as f64 * 2.0, price.input),
        cache_read: dollars(tokens.cache_read as f64, price.cache_read),
        output: dollars(tokens.output as f64, price.output),
    }
}

/// What the tokens cost in dollars at the model's list price, 0 for a model without one.
pub fn cost_of(model: &str, tokens: &Tokens, fast: bool, at: Option<f64>) -> f64 {
    let parts = cost_parts(model, tokens, fast, at);
    parts.input + parts.cache_write + parts.cache_read + parts.output
}

/// What the cache saved, in dollars, against paying every cached token as plain input, its writes' extra cost taken off; 0
/// for a model without a price.
pub fn cache_savings_of(model: &str, tokens: &Tokens, fast: bool) -> f64 {
    let Some(price) = price_of(model) else {
        return 0.0;
    };
    let saved = tokens.cache_read as f64 * (price.input - price.cache_read) - (tokens.cache_write_5m as f64 * 0.25 + tokens.cache_write_1h as f64) * price.input;
    (saved.max(0.0) / 1_000_000.0) * if fast { 2.0 } else { 1.0 }
}

pub fn total_tokens(tokens: &Tokens) -> u64 {
    tokens.input + tokens.output + tokens.cache_write_5m + tokens.cache_write_1h + tokens.cache_read
}

pub fn add_tokens(sum: &Tokens, more: &Tokens) -> Tokens {
    Tokens {
        input: sum.input + more.input,
        output: sum.output + more.output,
        cache_write_5m: sum.cache_write_5m + more.cache_write_5m,
        cache_write_1h: sum.cache_write_1h + more.cache_write_1h,
        cache_read: sum.cache_read + more.cache_read,
    }
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// "claude-opus-5-5" as people say it: "Opus 5.5" (an unknown id is shown as it is, without "claude-").
pub fn model_name(model: &str) -> String {
    static KNOWN: LazyLock<Regex> = LazyLock::new(|| regex(r"^claude-(fable|mythos|opus|sonnet|haiku)-([0-9]+)(?:-([0-9]))?(?:-[0-9]{8})?$"));
    static LEGACY: LazyLock<Regex> = LazyLock::new(|| regex(r"^claude-([0-9])-([0-9])-(sonnet|haiku|opus)"));
    if let Ok(Some(known)) = KNOWN.captures(model) {
        let minor = known.get(3).map(|minor| format!(".{}", minor.as_str())).unwrap_or_default();
        return format!("{} {}{minor}", capitalised(&known[1]), &known[2]);
    }
    if let Ok(Some(legacy)) = LEGACY.captures(model) {
        return format!("{} {}.{}", capitalised(&legacy[3]), &legacy[1], &legacy[2]);
    }
    model.strip_prefix("claude-").unwrap_or(model).to_owned()
}

/// The model's family, for its colour in the charts.
pub fn model_family(model: &str) -> &'static str {
    let families = ["fable", "mythos", "opus", "sonnet", "haiku"];
    let first = families.into_iter().filter_map(|family| model.find(family).map(|at| (at, family))).min();
    match first {
        Some((_, "mythos")) => "fable",
        Some((_, family)) => family,
        None => "other",
    }
}

/// The day of a time where `zone` is, "YYYY-MM-DD".
pub fn day_of(time: f64, zone: &TimeZone) -> String {
    time_of(time).map(|time| time.to_zoned_datetime(zone.clone()).strftime("%Y-%m-%d").to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Tokens;
    use jiff::tz::TimeZone;

    fn tokens(input: u64, output: u64, cache_write_5m: u64, cache_write_1h: u64, cache_read: u64) -> Tokens {
        Tokens { input, output, cache_write_5m, cache_write_1h, cache_read }
    }

    const M: u64 = 1_000_000;

    fn input() -> Tokens {
        tokens(M, 0, 0, 0, 0)
    }
    fn output() -> Tokens {
        tokens(0, M, 0, 0, 0)
    }
    fn read() -> Tokens {
        tokens(0, 0, 0, 0, M)
    }

    fn cost(model: &str, tokens: Tokens) -> f64 {
        cost_of(model, &tokens, false, None)
    }

    /// `Date.UTC(2026, 11, day, hour)`
    fn december(day: u32, hour: u32) -> f64 {
        // 2026-12-01T00:00Z
        1_796_083_200_000.0 + f64::from((day - 1) * 24 + hour) * 3_600_000.0
    }

    /// prices each kind of token at the model's list price
    #[test]
    fn prices_each_kind_of_token() {
        assert_eq!(cost("claude-opus-5-5", input()), 4.0);
        assert_eq!(cost("claude-opus-5-5", tokens(0, 0, 0, M, 0)), 8.0);
        assert_eq!(cost("claude-opus-5-5", tokens(0, 0, M, 0, 0)), 5.0);
        assert_eq!(cost_of("claude-opus-5-5", &input(), true, None), 8.0, "fast mode doubles");
        assert_eq!(cost("claude-opus-5", input()), 5.0, "longer prefixes win");
        assert_eq!(cost("claude-opus-5-6", input()), 4.0, "Opus 5.6 kept the price of 5.5");
        assert_eq!(cost("claude-opus-5-6", read()), 0.2);
        assert_eq!(cost("claude-sonnet-5-6", output()), 10.0, "Sonnet 5.6 as Sonnet 5");
        assert_eq!(cost("claude-unknown-9", input()), 0.0);
        assert_eq!(cost("deepseek-flash", tokens(M, M, 0, 0, M)), 0.15 + 0.003 + 0.6, "another provider at its own list price");
    }

    fn claude_whatever_names_it() {
        for model in ["us.anthropic.claude-opus-5-5", "global.anthropic.claude-opus-5-5-v1:0", "claude-opus-5-5@20261001", "anthropic/claude-opus-5.5"] {
            assert_eq!(cost(model, input()), 4.0, "{model}");
            assert!(is_claude_model(model), "{model}");
        }
        assert!(!is_claude_model("deepseek-v4-pro"));
    }

    /// prices a Claude model whatever the endpoint names it, and DeepSeek at its peak hours
    #[test]
    fn prices_claude_whatever_names_it() {
        claude_whatever_names_it();
        assert_eq!(cost_of("deepseek-v4-pro", &output(), false, Some(december(16, 7))), 3.96);
        assert_eq!(cost_of("deepseek-v4-pro", &output(), false, Some(december(19, 7))), 1.98, "a Saturday");
        assert!(!is_deep_seek_peak(december(16, 4)));
    }

    /// prices a Claude model whatever the endpoint names it, and DeepSeek at its peak hours
    #[test]
    fn knows_the_peak_hours_of_deep_seek() {
        let peak: Vec<u32> = (0..24).filter(|&hour| is_deep_seek_peak(december(16, hour))).collect();
        assert_eq!(peak, [1, 2, 3, 6, 7, 8, 9]);
        assert!((0..24).all(|hour| !is_deep_seek_peak(december(20, hour))), "a Sunday");
    }

    /// adds up a day of deepseek-flash, peak and off-peak hours, to what DeepSeek bills
    #[test]
    fn adds_up_a_day_of_deepseek() {
        let peak = tokens(137_562, 6104, 0, 0, 1_340_928);
        let off = tokens(225_700, 276, 0, 0, 151_040);
        let dollars = cost_of("deepseek-flash", &peak, false, Some(december(16, 7))) + cost_of("deepseek-flash", &off, false, Some(december(16, 12)));
        assert!((dollars - 0.091_112_688).abs() < 1e-9, "{dollars}");
    }

    /// prices the Mistral models of OpenRouter, a dated name alike
    #[test]
    fn prices_the_mistral_models() {
        let flash = tokens(81_262, 3202, 0, 0, 630_784);
        let nano = tokens(85_493, 7413, 0, 0, 912_384);
        for (model, used, dollars) in [("mistralai/mistral-5-flash", flash, 0.034_756), ("mistralai/mistral-5-nano", nano, 0.022_605)] {
            assert!((cost(model, used.clone()) - dollars).abs() < 1e-6, "{model}");
            assert_eq!(cost(&format!("{model}-20261217"), used.clone()), cost(model, used), "{model}");
        }
    }

    /// prices any model of the shipped list, whatever names it: an effort, a date, a route
    #[test]
    fn prices_any_model_of_the_shipped_list() {
        let astra = model_prices()["gpt-6-astra"][0];
        for model in ["gpt-6-astra", "gpt-6-astra[high]", "openai/gpt-6-astra", "openai/gpt-6-astra-20260901", "openai/gpt-6-astra:nitro"] {
            assert_eq!(cost(model, input()), astra, "{model}");
        }
        assert_eq!(cost("gemini-4-neon-high", input()), model_prices()["gemini-4-neon"][0]);
        assert_eq!(cost("z-ai/glm-5.3:free", input()), 0.0);
        assert!(is_priced("z-ai/glm-5.3:free"), "free, not unknown");
        assert!(!is_priced("gpt-6-astra-unheard"), "a longer name is another model");
        assert!(!is_priced("constructor"));
    }

    fn parts(input: f64, cache_write: f64, cache_read: f64, output: f64) -> CostParts {
        CostParts { input, cache_write, cache_read, output }
    }

    /// prices the latest Claude models at Anthropic's list
    #[test]
    fn prices_the_latest_claude_models() {
        assert_eq!(cost_parts("claude-fable-5-2", &tokens(M, M, 0, 0, M), false, None), parts(8.0, 0.0, 0.2, 40.0));
        assert_eq!(cost("claude-sonnet-5-6", read()), 0.1);
        assert_eq!(cost("claude-sonnet-5", read()), 0.2);
    }

    /// splits the cost by kind of tokens, cache writes of both lengths together
    #[test]
    fn splits_the_cost_by_kind() {
        let each = tokens(M, M, M, M, M);
        assert_eq!(cost_parts("claude-opus-5-5", &each, false, None), parts(4.0, 4.0 * 1.25 + 4.0 * 2.0, 0.2, 20.0));
        assert_eq!(cost_parts("claude-opus-5-5", &output(), true, None), parts(0.0, 0.0, 0.0, 40.0), "fast mode doubles");
        assert_eq!(cost_parts("claude-unknown-9", &each, false, None), parts(0.0, 0.0, 0.0, 0.0));
    }

    /// counts what the cache saved: cache reads that would have been paid as plain input
    #[test]
    fn counts_what_the_cache_saved() {
        let used = tokens(M, 0, 0, 0, M);
        assert!((cache_savings_of("claude-opus-5-5", &used, false) - (4.0 - 0.2)).abs() < 1e-9);
        assert!((cache_savings_of("claude-opus-5-5", &used, true) - 2.0 * (4.0 - 0.2)).abs() < 1e-9, "fast mode doubles");
        assert_eq!(cache_savings_of("claude-unknown-9", &used, false), 0.0);
        let written = tokens(M, 0, M, 0, M);
        assert!((cache_savings_of("claude-opus-5-5", &written, false) - (4.0 - 0.2 - 4.0 * 0.25)).abs() < 1e-9, "writes cost more than plain input");
        assert_eq!(cache_savings_of("claude-opus-5-5", &tokens(0, 0, 0, M, 0), false), 0.0, "never below zero");
    }

    /// names models the way people say them
    #[test]
    fn names_models_as_people_do() {
        assert_eq!(model_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_name("claude-haiku-4-5-20251001"), "Haiku 4.5");
        assert_eq!(model_name("claude-3-5-sonnet-20241022"), "Sonnet 3.5");
        assert_eq!(model_name("gpt-x"), "gpt-x");
    }

    #[test]
    fn gives_a_model_its_family_and_adds_tokens() {
        assert_eq!(["claude-mythos-5", "claude-opus-5", "gpt-6"].map(model_family), ["fable", "opus", "other"]);
        let sum = add_tokens(&tokens(1, 2, 3, 4, 5), &tokens(10, 20, 30, 40, 50));
        assert_eq!(sum, tokens(11, 22, 33, 44, 55));
        assert_eq!(total_tokens(&sum), 165);
    }

    #[test]
    fn gives_the_day_where_the_computer_is() {
        let paris = TimeZone::get("Europe/Paris").expect("a time zone");
        assert_eq!(day_of(december(31, 23), &paris), "2027-01-01");
        assert_eq!(day_of(december(31, 23), &TimeZone::UTC), "2026-12-31");
    }

    #[test]
    fn reads_every_price_of_the_shipped_file() {
        let source = include_str!("../../../../shared/model-prices-data.ts");
        let written = source.lines().filter(|line| line.starts_with("  \"")).count();
        assert!(written > 300);
        assert_eq!(model_prices().len(), written);
    }
}
