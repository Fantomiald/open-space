//! shared/cache.ts: the prompt cache of a session's conversation, as saved, and what the next message costs.
//! Anthropic keeps what a request wrote to the cache for 5 minutes or an hour after the last request that read or wrote it:
//! a message sent later writes the whole conversation again, at the price of a write instead of a read.

use serde_json::Value;

use super::usage::cost_of;
use crate::protocol::{CacheCostStyle, CacheRebuild, CacheRequest, CacheTotals, CacheTtl, CacheTtlChoice, Preferences, SessionCache, Tokens};

/// The requests a session keeps.
pub const CACHE_HISTORY: usize = 10;

/// How long each lifetime keeps the cache, in ms; [`ASSUMED_TTL`]'s for one this version does not know.
pub fn ttl_ms(ttl: &CacheTtl) -> f64 {
    match ttl {
        CacheTtl::FiveMinutes => 5.0 * 60_000.0,
        CacheTtl::OneHour | CacheTtl::Other(_) => 60.0 * 60_000.0,
    }
}

/// The cache preferences of a settings file that has none yet: the timer off.
pub fn cache_preferences() -> Preferences {
    Preferences {
        cache_timer: Some(false),
        cache_ttl: Some(CacheTtlChoice::Auto),
        cache_lead: Some(0),
        cache_cost_limit: Some(0.5),
        cache_cost_style: Some(CacheCostStyle::Usd),
        ..Preferences::default()
    }
}

/// The lifetime taken for a cache that never told its own (an hour: the one Claude Code asks for by default).
pub const ASSUMED_TTL: CacheTtl = CacheTtl::OneHour;

/// When the cache the request left expires: its own lifetime under 'auto' ([`ASSUMED_TTL`] when unknown), else the one
/// chosen.
pub fn expires_at(request: &CacheRequest, choice: &CacheTtlChoice) -> f64 {
    let ttl = match choice {
        CacheTtlChoice::FiveMinutes => CacheTtl::FiveMinutes,
        CacheTtlChoice::OneHour => CacheTtl::OneHour,
        CacheTtlChoice::Auto | CacheTtlChoice::Other(_) => request.ttl.clone().unwrap_or(ASSUMED_TTL),
    };
    request.at + ttl_ms(&ttl)
}

/// What the next request sends before its new message: all the request sent and what its answer wrote.
pub fn context_of(request: &CacheRequest) -> u64 {
    request.read + request.write + request.uncached + request.output
}

/// The share of what was sent that was read from the cache, 0 to 1 (0 when nothing was sent).
pub fn hit_rate(read: u64, write: u64, uncached: u64) -> f64 {
    let sent = read + write + uncached;
    if sent > 0 { read as f64 / sent as f64 } else { 0.0 }
}

fn written(tokens: u64, ttl: &CacheTtl) -> Tokens {
    let mut written = Tokens::default();
    let kind = if *ttl == CacheTtl::OneHour { &mut written.cache_write_1h } else { &mut written.cache_write_5m };
    *kind = tokens;
    written
}

/// What the next message costs before its own words, in dollars at list prices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NextCost {
    pub warm: f64,
    pub cold: f64,
}

/// `warm` while the cache lasts (the conversation read, the last answer written), `cold` once it expired (all of it written
/// again).
pub fn next_cost(request: &CacheRequest, ttl: &CacheTtl) -> NextCost {
    let prefix = context_of(request);
    let warm = Tokens { cache_read: prefix.saturating_sub(request.output), ..written(request.output, ttl) };
    NextCost { warm: cost_of(&request.model, &warm, request.fast, None), cold: cost_of(&request.model, &written(prefix, ttl), request.fast, None) }
}

/// A finite number that is not below zero.
fn amount(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|amount| amount.is_finite() && *amount >= 0.0)
}

fn count(value: Option<&Value>) -> Option<u64> {
    amount(value).map(|count| count as u64)
}

fn saved_totals(raw: &Value) -> Option<CacheTotals> {
    let of = |key| count(raw.get(key));
    Some(CacheTotals {
        requests: of("requests")?,
        read: of("read")?,
        write: of("write")?,
        uncached: of("uncached")?,
        output: of("output")?,
        rebuilds: of("rebuilds")?,
        rebuild_usd: amount(raw.get("rebuildUsd"))?,
    })
}

fn saved_request(row: &Value) -> Option<CacheRequest> {
    let of = |key| count(row.get(key));
    let word = |key| row.get(key).and_then(Value::as_str);
    let rebuild = word("rebuild").map(CacheRebuild::from).filter(|cause| !matches!(cause, CacheRebuild::Other(_)));
    Some(CacheRequest {
        at: amount(row.get("at"))?,
        model: word("model")?.to_owned(),
        fast: row.get("fast") == Some(&Value::Bool(true)),
        read: of("read")?,
        write: of("write")?,
        uncached: of("uncached")?,
        output: of("output")?,
        ttl: word("ttl").map(CacheTtl::from).filter(|ttl| !matches!(ttl, CacheTtl::Other(_))),
        rebuild_usd: rebuild.as_ref().map(|_| amount(row.get("rebuildUsd")).unwrap_or(0.0)),
        rebuild,
    })
}

/// A [`SessionCache`] read back from a file: none when it is not one; requests that are not valid are left out.
pub fn parse_cache(raw: &Value) -> Option<SessionCache> {
    let totals = saved_totals(raw.get("totals")?)?;
    let mut requests: Vec<CacheRequest> = raw.get("requests")?.as_array()?.iter().filter_map(saved_request).collect();
    requests.drain(..requests.len().saturating_sub(CACHE_HISTORY));
    Some(SessionCache { requests, totals })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::protocol::{CacheRebuild, CacheRequest, CacheTotals, CacheTtl, SessionCache};

    const MINUTE: f64 = 60_000.0;

    /// A request of Opus 5.5 ($4 per million input, $0.20 read, so $8 a 1 h write and $5 a 5 min write).
    fn request(at: f64, read: u64, write: u64) -> CacheRequest {
        CacheRequest { at, model: "claude-opus-5-5".into(), fast: false, read, write, uncached: 0, output: 0, ttl: Some(CacheTtl::OneHour), rebuild: None, rebuild_usd: None }
    }

    fn answered(read: u64, write: u64, output: u64) -> CacheRequest {
        CacheRequest { output, ..request(0.0, read, write) }
    }

    fn close(actual: Option<f64>, expected: f64) {
        assert!(actual.is_some_and(|actual| (actual - expected).abs() < 1e-9), "{actual:?} ≠ {expected}");
    }

    /// prices the next message warm (the conversation read, the last answer written) and cold (all of it written)
    #[test]
    fn prices_the_next_message() {
        let last = answered(90_000, 10_000, 1000);
        let hour = next_cost(&last, &CacheTtl::OneHour);
        close(Some(hour.warm), 0.028); // 100 000 read at $0.20 + 1 000 written at $8
        close(Some(hour.cold), 0.808); // 101 000 written at $8
        close(Some(next_cost(&last, &CacheTtl::FiveMinutes).cold), 0.505);
        close(Some(next_cost(&CacheRequest { fast: true, ..last }, &CacheTtl::OneHour).cold), 1.616);
    }

    /// gives the share read from the cache, nothing sent being none
    #[test]
    fn gives_the_share_read_from_the_cache() {
        assert_eq!(hit_rate(75, 20, 5), 0.75);
        assert_eq!(hit_rate(0, 0, 0), 0.0);
    }

    /// reads back a saved cache, leaving out what is not one
    #[test]
    fn reads_back_a_saved_cache() {
        let cache = SessionCache {
            requests: vec![
                CacheRequest { fast: true, ..answered(40_000, 10_000, 1000) },
                CacheRequest { fast: true, rebuild: Some(CacheRebuild::Idle), rebuild_usd: Some(0.4), ..request(61.0 * MINUTE, 0, 53_000) },
            ],
            totals: CacheTotals { requests: 2, read: 40_000, write: 63_000, uncached: 0, output: 1000, rebuilds: 1, rebuild_usd: 0.4 },
        };
        let saved: Value = serde_json::to_value(&cache).unwrap();
        assert_eq!(parse_cache(&saved), Some(cache.clone()));
        assert_eq!(parse_cache(&json!({ "requests": [] })), None, "no totals");
        assert_eq!(parse_cache(&json!("nope")), None);
        let mut broken = saved;
        broken["requests"].as_array_mut().unwrap().insert(0, json!({ "at": "soon" }));
        assert_eq!(parse_cache(&broken).map(|read| read.requests), Some(cache.requests), "a broken request left out");
    }

    #[test]
    fn has_the_timer_off_until_the_user_turns_it_on() {
        let preferences = serde_json::to_value(cache_preferences()).unwrap();
        assert_eq!(preferences, json!({ "cacheTimer": false, "cacheTtl": "auto", "cacheLead": 0, "cacheCostLimit": 0.5, "cacheCostStyle": "usd" }));
    }
}
