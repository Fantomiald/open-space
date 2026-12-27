//! `src/state/cache.ts`: what is shown of a session's prompt cache: how long it has left, what the next message costs
//! warm or cold, and when to warn the user. The band, the list's dot and the alerts read it.

use std::collections::HashSet;

use crate::help::format::{Locale, dollars};
use crate::protocol::{CacheCostStyle, CacheRebuild, CacheRequest, CacheTtl, CacheTtlChoice, Preferences, Session, SessionCache, SessionState};
use crate::rules::cache::{ASSUMED_TTL, cache_preferences, context_of, expires_at, hit_rate, next_cost, ttl_ms};
use crate::rules::js;
use crate::words;

/// The user's settings about the cache.
#[derive(Debug, Clone, PartialEq)]
pub struct CachePrefs {
    pub ttl: CacheTtlChoice,
    /// minutes of warning before it expires, 0: a share of its lifetime
    pub lead: f64,
    /// dollars from which writing it again is costly
    pub cost_limit: f64,
    pub cost_style: CacheCostStyle,
}

impl CachePrefs {
    /// Those of the settings, a new install's for what they do not say.
    pub fn of(preferences: Option<&Preferences>) -> Self {
        let new = cache_preferences();
        let said = preferences.unwrap_or(&new);
        Self {
            ttl: said.cache_ttl.clone().or(new.cache_ttl.clone()).unwrap_or_default(),
            lead: said.cache_lead.or(new.cache_lead).unwrap_or_default() as f64,
            cost_limit: said.cache_cost_limit.or(new.cache_cost_limit).unwrap_or_default(),
            cost_style: said.cache_cost_style.clone().or(new.cache_cost_style.clone()).unwrap_or_default(),
        }
    }
}

/// Live: plenty left; soon: its last sixth; late: its last thirtieth; expired: the next message writes it all again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachePhase {
    Live,
    Soon,
    Late,
    Expired,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CacheView<'a> {
    pub last: &'a CacheRequest,
    /// the lifetime counted down
    pub ttl: CacheTtl,
    /// no answer said how long its cache lasts: an hour is assumed
    pub assumed: bool,
    pub expires_at: f64,
    pub remaining_ms: f64,
    /// what is left of the lifetime, 1 to 0
    pub left: f64,
    pub phase: CachePhase,
    /// the tokens the next message sends before its own words
    pub context: u64,
    /// the share read from the cache, 0 to 1: by the last request, by all the session's
    pub hit: f64,
    pub total_hit: f64,
    /// what the next message costs in dollars, while the cache lasts and once it expired
    pub warm: f64,
    pub cold: f64,
    /// cold, as how many times warm (0 when warm is free: a model without a price)
    pub times: f64,
    /// writing it again costs at least the limit chosen
    pub costly: bool,
    /// how long before it expires the user is warned
    pub lead_ms: f64,
}

/// How long before the cache expires to warn: the minutes chosen (at most half its lifetime), or a share of it.
pub fn lead_of(minutes: f64, ttl: &CacheTtl) -> f64 {
    if minutes > 0.0 {
        (minutes * 60_000.0).min(ttl_ms(ttl) / 2.0)
    } else if *ttl == CacheTtl::OneHour {
        4.0 * 60_000.0
    } else {
        40_000.0
    }
}

/// The cache of a session as of `now`; none before its first answer.
pub fn cache_view<'a>(cache: Option<&'a SessionCache>, now: f64, prefs: &CachePrefs) -> Option<CacheView<'a>> {
    let cache = cache?;
    let last = cache.requests.last()?;
    let ttl = match prefs.ttl {
        CacheTtlChoice::FiveMinutes => CacheTtl::FiveMinutes,
        CacheTtlChoice::OneHour => CacheTtl::OneHour,
        CacheTtlChoice::Auto | CacheTtlChoice::Other(_) => last.ttl.clone().unwrap_or(ASSUMED_TTL),
    };
    let ends = expires_at(last, &prefs.ttl);
    let remaining_ms = (ends - now).max(0.0);
    let left = remaining_ms / ttl_ms(&ttl);
    let phase = if remaining_ms <= 0.0 {
        CachePhase::Expired
    } else if left <= 1.0 / 30.0 {
        CachePhase::Late
    } else if left <= 1.0 / 6.0 {
        CachePhase::Soon
    } else {
        CachePhase::Live
    };
    let next = next_cost(last, &ttl);
    let totals = &cache.totals;
    Some(CacheView {
        last,
        assumed: prefs.ttl == CacheTtlChoice::Auto && last.ttl.is_none(),
        expires_at: ends,
        remaining_ms,
        left,
        phase,
        context: context_of(last),
        hit: hit_rate(last.read, last.write, last.uncached),
        total_hit: hit_rate(totals.read, totals.write, totals.uncached),
        warm: next.warm,
        cold: next.cold,
        times: if next.warm > 0.0 { js::round(next.cold / next.warm) } else { 0.0 },
        costly: next.cold > 0.0 && next.cold >= prefs.cost_limit,
        lead_ms: lead_of(prefs.lead, &ttl),
        ttl,
    })
}

/// A cost as the user wants it written: "$0.71", or "×18" (how many times what a warm message costs).
pub fn cache_cost_text(usd: f64, warm: f64, style: &CacheCostStyle) -> String {
    if *style == CacheCostStyle::Times && warm > 0.0 {
        return format!("×{}", js::round(usd / warm));
    }
    let locale = if words::language() == "fr" { Locale::Fr } else { Locale::En };
    dollars(locale, usd, false)
}

#[derive(Debug, Clone, PartialEq)]
pub enum CacheAlertKind {
    Expiring { remaining_ms: f64 },
    Rebuilt { cause: CacheRebuild },
}

#[derive(Debug, PartialEq)]
pub struct CacheAlert<'a> {
    pub kind: CacheAlertKind,
    /// given back in `fired` so that it is given once
    pub key: String,
    pub session: &'a Session,
    pub cost: String,
}

/// An expiry alert still given this long after the cache ran out: a timer can be late.
const MISSED_MS: f64 = 90_000.0;

/// Between turns: a request the agent sends later reads the cache, or writes it again if it expired meanwhile.
fn paused_on(session: &Session) -> bool {
    let working = !session.subagents.is_empty() || session.background.is_some() || session.paused_until.is_some();
    session.state == SessionState::Perm || (session.state == SessionState::Wait && !working)
}

/// The alerts due at `now`, each once (`fired` holds the keys already given): a costly cache about to expire (or expired
/// a moment ago) while its session waits for the user, once per request; a costly cache just written again, for requests
/// sent from `since` on (the app's start: history is not announced).
pub fn due_cache_alerts<'a>(sessions: &'a [Session], now: f64, prefs: &CachePrefs, fired: &HashSet<String>, since: f64) -> Vec<CacheAlert<'a>> {
    let mut due = Vec::new();
    for session in sessions {
        let Some(view) = cache_view(session.cache.as_ref(), now, prefs).filter(|view| view.costly) else { continue };
        let last = view.last;
        let rebuilt = format!("rebuilt:{}:{}", session.id, last.at);
        if let Some(cause) = &last.rebuild
            && last.at >= since
            && !fired.contains(&rebuilt)
        {
            let cost = cache_cost_text(last.rebuild_usd.unwrap_or(0.0), view.warm, &prefs.cost_style);
            due.push(CacheAlert { kind: CacheAlertKind::Rebuilt { cause: cause.clone() }, key: rebuilt, session, cost });
        }
        let expiring = format!("expiring:{}:{}", session.id, last.at);
        let remaining = view.expires_at - now;
        if paused_on(session) && remaining >= -MISSED_MS && remaining <= view.lead_ms && !fired.contains(&expiring) {
            let cost = cache_cost_text(view.cold, view.warm, &prefs.cost_style);
            due.push(CacheAlert { kind: CacheAlertKind::Expiring { remaining_ms: view.remaining_ms }, key: expiring, session, cost });
        }
    }
    due
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use serde_json::{Value, json};

    use super::{CacheAlertKind, CachePhase, CachePrefs, cache_cost_text, cache_view, due_cache_alerts};
    use crate::protocol::{CacheCostStyle, CacheTtlChoice, Session, SessionCache};
    use crate::words;

    const MIN: f64 = 60_000.0;
    // 100k tokens of Opus 5.5 written again for an hour cost $0.80: costly from $0.50
    const PREFS: CachePrefs = CachePrefs { ttl: CacheTtlChoice::Auto, lead: 0.0, cost_limit: 0.5, cost_style: CacheCostStyle::Usd };

    fn request(extra: Value) -> Value {
        let mut request = json!({ "at": 0, "model": "claude-opus-5-5", "read": 90000, "write": 5000, "uncached": 1000, "output": 4000, "ttl": "1h" });
        for (key, value) in extra.as_object().expect("an object") {
            request[key] = value.clone();
        }
        request
    }

    fn raw_cache(request: Value) -> Value {
        json!({ "requests": [request], "totals": { "requests": 1, "read": 0, "write": 0, "uncached": 0, "output": 0, "rebuilds": 0, "rebuildUsd": 0 } })
    }

    fn cache(extra: Value) -> SessionCache {
        serde_json::from_value(raw_cache(request(extra))).expect("a cache")
    }

    fn session(id: &str, state: &str, extra: Value) -> Session {
        serde_json::from_value(json!({ "id": id, "name": id, "state": state, "cache": raw_cache(request(extra)) })).expect("a session")
    }

    fn lead(extra: Value, minutes: f64) -> f64 {
        cache_view(Some(&cache(extra)), 0.0, &CachePrefs { lead: minutes, ..PREFS }).expect("a view").lead_ms
    }

    /// counts down the lifetime the last answer wrote, an hour when none said, the one chosen over both
    #[test]
    fn the_lifetime_counted_down_is_the_last_answers_or_the_one_chosen() {
        let view = |extra, now, prefs: &CachePrefs| {
            let cache = cache(extra);
            let view = cache_view(Some(&cache), now, prefs).expect("a view");
            (view.remaining_ms, view.assumed)
        };
        assert_eq!(view(json!({ "ttl": "5m" }), 2.0 * MIN, &PREFS).0, 3.0 * MIN);
        assert_eq!(view(json!({ "ttl": null }), 0.0, &PREFS), (60.0 * MIN, true));
        assert_eq!(view(json!({ "ttl": "1h" }), 0.0, &CachePrefs { ttl: CacheTtlChoice::FiveMinutes, ..PREFS }), (5.0 * MIN, false));
        assert!(cache_view(None, 0.0, &PREFS).is_none());
    }

    /// turns soon in the last sixth of its lifetime, late in the last thirtieth, expired once it ran out
    #[test]
    fn the_phases_of_a_cache() {
        let phase = |at| cache_view(Some(&cache(json!({}))), at, &PREFS).expect("a view").phase;
        assert_eq!([49.0, 50.0, 58.0, 60.0].map(|at| phase(at * MIN)), [CachePhase::Live, CachePhase::Soon, CachePhase::Late, CachePhase::Expired]);
    }

    /// is costly when writing the conversation again reaches the limit chosen
    #[test]
    fn a_cache_is_costly_from_the_limit_chosen() {
        let costly = |limit| cache_view(Some(&cache(json!({}))), 0.0, &CachePrefs { cost_limit: limit, ..PREFS }).expect("a view").costly;
        assert!(costly(0.5));
        assert!(!costly(1.0));
    }

    /// warns 4 minutes before an hour cache expires, 40 seconds before a 5 minute one, else the minutes chosen
    #[test]
    fn the_warning_comes_in_time_for_each_lifetime() {
        assert_eq!(lead(json!({ "ttl": "1h" }), 0.0), 4.0 * MIN);
        assert_eq!(lead(json!({ "ttl": "5m" }), 0.0), 40_000.0);
        assert_eq!(lead(json!({}), 10.0), 10.0 * MIN);
    }

    /// never warns earlier than half the lifetime, whatever minutes were chosen
    #[test]
    fn the_warning_never_comes_before_half_the_lifetime() {
        assert_eq!(lead(json!({ "ttl": "5m" }), 10.0), 2.5 * MIN);
    }

    fn due(sessions: &[Session], now: f64, fired: &HashSet<String>, since: f64) -> Vec<(CacheAlertKind, String, String)> {
        due_cache_alerts(sessions, now, &PREFS, fired, since).into_iter().map(|alert| (alert.kind, alert.session.id.clone(), alert.key)).collect()
    }

    /// warns once of a costly cache about to expire while its session waits for the user
    #[test]
    fn a_costly_cache_about_to_expire_is_warned_of_once() {
        let at = 57.0 * MIN;
        let sessions = [
            session("waiting", "wait", json!({})),
            session("working", "work", json!({})),
            session("cheap", "wait", json!({ "read": 1000 })),
            session("later", "wait", json!({ "at": 10.0 * MIN })),
        ];
        let first = due(&sessions, at, &HashSet::new(), 0.0);
        assert_eq!(first.iter().map(|(kind, id, _)| (kind.clone(), id.as_str())).collect::<Vec<_>>(), [(CacheAlertKind::Expiring { remaining_ms: 3.0 * MIN }, "waiting")]);
        let fired = first.into_iter().map(|(.., key)| key).collect();
        assert_eq!(due(&sessions, at + MIN, &fired, 0.0), []);
    }

    /// still warns of an expiry a late timer missed, up to 90 seconds after, never of an older one
    #[test]
    fn an_expiry_missed_by_a_late_timer_is_still_warned_of() {
        let alerts = |now| due(&[session("s", "wait", json!({}))], now, &HashSet::new(), 0.0).into_iter().map(|(kind, ..)| kind).collect::<Vec<_>>();
        assert_eq!(alerts(60.0 * MIN + 89_000.0), [CacheAlertKind::Expiring { remaining_ms: 0.0 }]);
        assert_eq!(alerts(60.0 * MIN + 91_000.0), []);
    }

    /// announces a costly rebuild only for a request sent since the page loaded
    #[test]
    fn a_costly_rebuild_is_announced_only_when_sent_since_the_start() {
        let rebuilt = |at: f64| session("s", "work", json!({ "at": at, "rebuild": "idle", "rebuildUsd": 0.4 }));
        let since = due_cache_alerts(&[rebuilt(5000.0)], 5000.0, &PREFS, &HashSet::new(), 1000.0).into_iter().map(|alert| (alert.key, alert.cost)).collect::<Vec<_>>();
        assert_eq!(since, [("rebuilt:s:5000".to_owned(), "0,40\u{a0}$".to_owned())]);
        assert_eq!(due(&[rebuilt(500.0)], 5000.0, &HashSet::new(), 1000.0), []);
    }

    #[test]
    fn a_cost_is_written_as_the_user_wants_it() {
        assert_eq!(cache_cost_text(0.71, 0.04, &CacheCostStyle::Times), "×18");
        assert_eq!(cache_cost_text(0.71, 0.0, &CacheCostStyle::Times), "0,71\u{a0}$");
        words::follow(Some("en"));
        assert_eq!(cache_cost_text(0.71, 0.04, &CacheCostStyle::Usd), "$0.71");
        words::follow(Some("fr"));
    }

    #[test]
    fn without_settings_the_preferences_are_those_of_a_new_install() {
        assert_eq!(CachePrefs::of(None), PREFS);
    }
}
