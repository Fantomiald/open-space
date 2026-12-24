//! shared/cache.ts: the prompt cache of a session's conversation, worked out from its agent's answers (their usage).
//! Anthropic keeps what a request wrote to the cache for 5 minutes or an hour after the last request that read or wrote it:
//! a message sent later writes the whole conversation again, at the price of a write instead of a read.

use serde_json::Value;

use super::usage::cost_of;
use crate::types::{CacheCostStyle, CacheRebuildCause, CacheRequest, CacheTotals, CacheTtl, CacheTtlChoice, Num, PartialPreferences, SessionCache, Tokens};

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
pub fn cache_preferences() -> PartialPreferences {
    PartialPreferences {
        cache_timer: Some(false),
        cache_ttl: Some(CacheTtlChoice::Auto),
        cache_lead: Some(Num(0.0)),
        cache_cost_limit: Some(Num(0.5)),
        cache_cost_style: Some(CacheCostStyle::Usd),
        ..PartialPreferences::default()
    }
}

/// The lifetime taken for a cache that never told its own (an hour: the one Claude Code asks for by default).
pub const ASSUMED_TTL: CacheTtl = CacheTtl::OneHour;

/// Under this many tokens, a conversation is too short for a drop in what is read to tell its start changed.
const PREFIX_MIN: f64 = 4096.0;

/// The lifetime an answer wrote its cache with: the hour wins when it wrote both; none when it wrote nothing.
pub fn ttl_of(tokens: &Tokens) -> Option<CacheTtl> {
    if tokens.cache_write_1h.0 > 0.0 {
        return Some(CacheTtl::OneHour);
    }
    (tokens.cache_write_5m.0 > 0.0).then_some(CacheTtl::FiveMinutes)
}

/// The request an answer's tokens tell of, sent at `at`.
pub fn cache_request(model: &str, tokens: &Tokens, at: f64, fast: bool) -> CacheRequest {
    CacheRequest {
        at: Num(at),
        model: model.to_owned(),
        fast,
        read: tokens.cache_read,
        write: Num(tokens.cache_write_5m.0 + tokens.cache_write_1h.0),
        uncached: tokens.input,
        output: tokens.output,
        ttl: ttl_of(tokens),
        rebuild: None,
        rebuild_usd: None,
    }
}

/// When the cache the request left expires: its own lifetime under 'auto' ([`ASSUMED_TTL`] when unknown), else the one
/// chosen.
pub fn expires_at(request: &CacheRequest, choice: &CacheTtlChoice) -> f64 {
    let ttl = match choice {
        CacheTtlChoice::FiveMinutes => CacheTtl::FiveMinutes,
        CacheTtlChoice::OneHour => CacheTtl::OneHour,
        CacheTtlChoice::Auto | CacheTtlChoice::Other(_) => request.ttl.clone().unwrap_or(ASSUMED_TTL),
    };
    request.at.0 + ttl_ms(&ttl)
}

/// What the next request sends before its new message: all the request sent and what its answer wrote.
pub fn context_of(request: &CacheRequest) -> f64 {
    request.read.0 + request.write.0 + request.uncached.0 + request.output.0
}

/// The share of what was sent that was read from the cache, 0 to 1 (0 when nothing was sent).
pub fn hit_rate(read: f64, write: f64, uncached: f64) -> f64 {
    let sent = read + write + uncached;
    if sent > 0.0 { read / sent } else { 0.0 }
}

fn written(tokens: f64, ttl: &CacheTtl) -> Tokens {
    let mut written = Tokens::default();
    let kind = if *ttl == CacheTtl::OneHour { &mut written.cache_write_1h } else { &mut written.cache_write_5m };
    *kind = Num(tokens);
    written
}

fn read_back(tokens: f64) -> Tokens {
    Tokens { cache_read: Num(tokens), ..Tokens::default() }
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
    let warm = Tokens { cache_read: Num(prefix - request.output.0), ..written(request.output.0, ttl) };
    NextCost { warm: cost_of(&request.model, &warm, request.fast, None), cold: cost_of(&request.model, &written(prefix, ttl), request.fast, None) }
}

/// Why `request` wrote again what `previous` left in the cache, if it did.
fn rebuild_cause(previous: &CacheRequest, request: &CacheRequest, compacted: bool) -> Option<CacheRebuildCause> {
    if request.write.0 <= 0.0 {
        return None;
    }
    let before = context_of(previous);
    if compacted {
        Some(CacheRebuildCause::Compact)
    } else if request.model != previous.model {
        Some(CacheRebuildCause::Model)
    } else if request.at.0 > expires_at(previous, &CacheTtlChoice::Auto) {
        Some(CacheRebuildCause::Idle)
    } else {
        (before >= PREFIX_MIN && request.read.0 < before / 2.0).then_some(CacheRebuildCause::Prefix)
    }
}

/// The cache once `request` was answered: it takes the lifetime of the last write seen when it wrote nothing, and is marked
/// as a rebuild when it wrote again what the previous request left (`compacted`: a compaction came between them). The first
/// request of a session is never a rebuild.
pub fn add_request(cache: Option<&SessionCache>, mut request: CacheRequest, compacted: bool) -> SessionCache {
    let previous = cache.and_then(|cache| cache.requests.last());
    request.ttl = request.ttl.or_else(|| previous.and_then(|previous| previous.ttl.clone()));
    if let Some(previous) = previous {
        // what had been cached (not what the previous request only sent or answered) and had to be written again, at most
        // what was written
        let lost = request.write.0.min(previous.read.0 + previous.write.0 - request.read.0).max(0.0);
        if let Some(cause) = rebuild_cause(previous, &request, compacted).filter(|_| lost > 0.0) {
            let ttl = request.ttl.clone().unwrap_or(ASSUMED_TTL);
            let cost = |tokens: &Tokens| cost_of(&request.model, tokens, request.fast, None);
            request.rebuild_usd = Some(Num(cost(&written(lost, &ttl)) - cost(&read_back(lost))));
            request.rebuild = Some(cause);
        }
    }
    let none = Num(0.0);
    let totals =
        cache.map(|cache| cache.totals.clone()).unwrap_or(CacheTotals { requests: none, read: none, write: none, uncached: none, output: none, rebuilds: none, rebuild_usd: none });
    let add = |total: Num, more: f64| Num(total.0 + more);
    let totals = CacheTotals {
        requests: add(totals.requests, 1.0),
        read: add(totals.read, request.read.0),
        write: add(totals.write, request.write.0),
        uncached: add(totals.uncached, request.uncached.0),
        output: add(totals.output, request.output.0),
        rebuilds: add(totals.rebuilds, if request.rebuild.is_some() { 1.0 } else { 0.0 }),
        rebuild_usd: add(totals.rebuild_usd, request.rebuild_usd.map_or(0.0, |usd| usd.0)),
    };
    let mut requests = cache.map(|cache| cache.requests.clone()).unwrap_or_default();
    requests.push(request);
    requests.drain(..requests.len().saturating_sub(CACHE_HISTORY));
    SessionCache { requests, totals }
}

fn count(value: Option<&Value>) -> Option<Num> {
    value.and_then(Value::as_f64).filter(|count| count.is_finite() && *count >= 0.0).map(Num)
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
        rebuild_usd: of("rebuildUsd")?,
    })
}

fn saved_request(row: &Value) -> Option<CacheRequest> {
    let of = |key| count(row.get(key));
    let word = |key| row.get(key).and_then(Value::as_str);
    let rebuild = word("rebuild").map(CacheRebuildCause::from).filter(|cause| !matches!(cause, CacheRebuildCause::Other(_)));
    Some(CacheRequest {
        at: of("at")?,
        model: word("model")?.to_owned(),
        fast: row.get("fast") == Some(&Value::Bool(true)),
        read: of("read")?,
        write: of("write")?,
        uncached: of("uncached")?,
        output: of("output")?,
        ttl: word("ttl").map(CacheTtl::from).filter(|ttl| !matches!(ttl, CacheTtl::Other(_))),
        rebuild_usd: rebuild.as_ref().map(|_| of("rebuildUsd").unwrap_or(Num(0.0))),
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
    use crate::types::{CacheRebuildCause, CacheRequest, CacheTtl, CacheTtlChoice, Num, SessionCache, Tokens};

    const MINUTE: f64 = 60_000.0;

    /// A request of Opus 5.5 ($4 per million input, $0.20 read, so $8 a 1 h write and $5 a 5 min write).
    fn request(at: f64, read: f64, write: f64) -> CacheRequest {
        CacheRequest {
            at: Num(at),
            model: "claude-opus-5-5".into(),
            fast: false,
            read: Num(read),
            write: Num(write),
            uncached: Num(0.0),
            output: Num(0.0),
            ttl: Some(CacheTtl::OneHour),
            rebuild: None,
            rebuild_usd: None,
        }
    }

    fn answered(read: f64, write: f64, output: f64) -> CacheRequest {
        CacheRequest { output: Num(output), ..request(0.0, read, write) }
    }

    fn unknown_ttl(request: CacheRequest) -> CacheRequest {
        CacheRequest { ttl: None, ..request }
    }

    fn close(actual: Option<f64>, expected: f64) {
        assert!(actual.is_some_and(|actual| (actual - expected).abs() < 1e-9), "{actual:?} ≠ {expected}");
    }

    fn usd(cache: &SessionCache, at: usize) -> Option<f64> {
        cache.requests[at].rebuild_usd.map(|usd| usd.0)
    }

    /// never takes the first request for a rebuild, whatever it writes
    #[test]
    fn never_takes_the_first_request_for_a_rebuild() {
        let cache = add_request(None, request(0.0, 0.0, 50_000.0), false);
        assert_eq!(cache.requests[0].rebuild, None);
        assert_eq!(cache.totals.rebuilds.0, 0.0);
    }

    /// tells why a request wrote again what the previous one left
    #[test]
    fn tells_why_a_request_wrote_again() {
        // the previous request leaves 51 000 tokens for the next one to read
        let previous = add_request(None, answered(40_000.0, 10_000.0, 1000.0), false);
        let sonnet = CacheRequest { model: "claude-sonnet-5".into(), ..request(MINUTE, 0.0, 51_000.0) };
        let uncached = CacheRequest { uncached: Num(51_000.0), ..request(61.0 * MINUTE, 0.0, 0.0) };
        let cases = [
            ("the conversation grows while the cache lasts", request(10.0 * MINUTE, 51_000.0, 2000.0), false, None),
            ("sent after the hour the cache lasts", request(61.0 * MINUTE, 0.0, 53_000.0), false, Some(CacheRebuildCause::Idle)),
            ("another model", sonnet, false, Some(CacheRebuildCause::Model)),
            ("after a compaction", request(MINUTE, 3000.0, 5000.0), true, Some(CacheRebuildCause::Compact)),
            ("less than half read: the start of the prompt changed", request(MINUTE, 20_000.0, 31_000.0), false, Some(CacheRebuildCause::Prefix)),
            ("nothing written", uncached, false, None),
        ];
        for (what, next, compacted, cause) in cases {
            assert_eq!(add_request(Some(&previous), next, compacted).requests[1].rebuild, cause, "{what}");
        }
    }

    /// does not take a short conversation that reads little for a changed start
    #[test]
    fn does_not_take_a_short_conversation_for_a_changed_start() {
        let previous = add_request(None, request(0.0, 0.0, 3000.0), false);
        assert_eq!(add_request(Some(&previous), request(MINUTE, 0.0, 3000.0), false).requests[1].rebuild, None);
    }

    /// prices a rebuild as the cached tokens written again instead of read
    #[test]
    fn prices_a_rebuild() {
        let previous = add_request(None, answered(40_000.0, 10_000.0, 1000.0), false);
        let cache = add_request(Some(&previous), request(61.0 * MINUTE, 0.0, 53_000.0), false);
        // 50 000 tokens were cached (the 1 000 it answered were not), the 3 000 more are new: 50 000 × ($8 − $0.20) per million
        close(usd(&cache, 1), 0.39);
        assert_eq!(cache.totals.rebuilds.0, 1.0);
        close(Some(cache.totals.rebuild_usd.0), 0.39);
    }

    /// prices a rebuild of an unknown lifetime as the one its expiry assumes
    #[test]
    fn prices_a_rebuild_of_an_unknown_lifetime() {
        let previous = add_request(None, unknown_ttl(request(0.0, 0.0, 10_000.0)), false);
        let cache = add_request(Some(&previous), unknown_ttl(request(61.0 * MINUTE, 0.0, 10_000.0)), false);
        assert_eq!(cache.requests[1].rebuild, Some(CacheRebuildCause::Idle), "expired after the assumed hour, not before");
        close(usd(&cache, 1), 10_000.0 * 7.8 / 1_000_000.0);
    }

    /// keeps the lifetime of the last write for a request that writes nothing, and its expiry follows it
    #[test]
    fn keeps_the_lifetime_of_the_last_write() {
        let first = add_request(None, CacheRequest { ttl: Some(CacheTtl::FiveMinutes), ..request(0.0, 0.0, 9000.0) }, false);
        let cache = add_request(Some(&first), unknown_ttl(request(2.0 * MINUTE, 9000.0, 0.0)), false);
        assert_eq!(cache.requests[1].ttl, Some(CacheTtl::FiveMinutes));
        assert_eq!(expires_at(&cache.requests[1], &CacheTtlChoice::Auto), 7.0 * MINUTE);
        assert_eq!(expires_at(&cache.requests[1], &CacheTtlChoice::OneHour), 62.0 * MINUTE, "the lifetime chosen in the settings wins");
        assert_eq!(expires_at(&unknown_ttl(request(0.0, 0.0, 0.0)), &CacheTtlChoice::Auto), 60.0 * MINUTE, "unknown: an hour");
        let later = add_request(Some(&cache), unknown_ttl(request(8.0 * MINUTE, 0.0, 9000.0)), false);
        assert_eq!(later.requests[2].rebuild, Some(CacheRebuildCause::Idle), "past its 5 minutes");
    }

    fn written_for(cache_write_5m: f64, cache_write_1h: f64) -> Tokens {
        Tokens { cache_write_5m: Num(cache_write_5m), cache_write_1h: Num(cache_write_1h), ..Tokens::default() }
    }

    /// reads the lifetime from what an answer wrote, the hour winning
    #[test]
    fn reads_the_lifetime_from_what_was_written() {
        assert_eq!(ttl_of(&written_for(5.0, 1.0)), Some(CacheTtl::OneHour));
        assert_eq!(ttl_of(&written_for(5.0, 0.0)), Some(CacheTtl::FiveMinutes));
        assert_eq!(ttl_of(&written_for(0.0, 0.0)), None);
    }

    #[test]
    fn makes_a_request_of_an_answers_tokens() {
        let used = Tokens { input: Num(1.0), output: Num(2.0), cache_write_5m: Num(3.0), cache_write_1h: Num(4.0), cache_read: Num(5.0) };
        let made = cache_request("claude-opus-5-5", &used, 9.0, true);
        assert_eq!(
            serde_json::to_value(&made).unwrap(),
            json!({ "at": 9, "model": "claude-opus-5-5", "fast": true, "read": 5, "write": 7, "uncached": 1, "output": 2, "ttl": "1h" })
        );
        assert_eq!(context_of(&made), 15.0);
    }

    /// keeps the last ten requests and counts every one in the totals
    #[test]
    fn keeps_the_last_ten_requests() {
        let mut cache = add_request(None, request(0.0, 0.0, 1000.0), false);
        for index in 1..12 {
            cache = add_request(Some(&cache), request(f64::from(index) * MINUTE, 1000.0, 10.0), false);
        }
        let kept: Vec<f64> = cache.requests.iter().map(|each| each.at.0 / MINUTE).collect();
        assert_eq!(kept, [2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0]);
        assert_eq!((cache.totals.requests.0, cache.totals.read.0, cache.totals.write.0), (12.0, 11_000.0, 1110.0));
    }

    /// prices the next message warm (the conversation read, the last answer written) and cold (all of it written)
    #[test]
    fn prices_the_next_message() {
        let last = answered(90_000.0, 10_000.0, 1000.0);
        let hour = next_cost(&last, &CacheTtl::OneHour);
        close(Some(hour.warm), 0.028); // 100 000 read at $0.20 + 1 000 written at $8
        close(Some(hour.cold), 0.808); // 101 000 written at $8
        close(Some(next_cost(&last, &CacheTtl::FiveMinutes).cold), 0.505);
        close(Some(next_cost(&CacheRequest { fast: true, ..last }, &CacheTtl::OneHour).cold), 1.616);
    }

    /// gives the share read from the cache, nothing sent being none
    #[test]
    fn gives_the_share_read_from_the_cache() {
        assert_eq!(hit_rate(75.0, 20.0, 5.0), 0.75);
        assert_eq!(hit_rate(0.0, 0.0, 0.0), 0.0);
    }

    /// reads back a saved cache, leaving out what is not one
    #[test]
    fn reads_back_a_saved_cache() {
        let previous = add_request(None, CacheRequest { fast: true, ..answered(40_000.0, 10_000.0, 1000.0) }, false);
        let cache = add_request(Some(&previous), CacheRequest { fast: true, ..request(61.0 * MINUTE, 0.0, 53_000.0) }, false);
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
