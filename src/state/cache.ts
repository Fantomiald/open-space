// What the page shows of a session's prompt cache (Preferences.cacheTimer): how long it has left, what the next
// message costs warm or cold, and when to warn the user. Pure: the band, the list's dot and the alerts read it.
import { contextOf, expiresAt, hitRate, nextCost, TTL_MS } from '../../shared/cache.ts';
import type { CacheCostStyle, CacheRebuildCause, CacheRequest, CacheTtl, Preferences, SessionCache, SessionInfo } from '../../shared/protocol.ts';
import { formatDollars } from '../lib/format.ts';
import { isWorking } from './queue.ts';

export type CachePrefs = Pick<Preferences, 'cacheTtl' | 'cacheLead' | 'cacheCostLimit' | 'cacheCostStyle'>;

/** live: plenty left; soon: its last sixth; late: its last thirtieth; expired: the next message writes it all again. */
export type CachePhase = 'live' | 'soon' | 'late' | 'expired';

export interface CacheView {
  last: CacheRequest;
  /** the lifetime counted down */
  ttl: CacheTtl;
  /** no answer said how long its cache lasts: an hour is assumed */
  assumed: boolean;
  expiresAt: number;
  remainingMs: number;
  /** what is left of the lifetime, 1 to 0 */
  left: number;
  phase: CachePhase;
  /** the tokens the next message sends before its own words */
  context: number;
  /** the share read from the cache, 0 to 1: by the last request, by all the session's */
  hit: number;
  totalHit: number;
  /** what the next message costs in dollars, while the cache lasts and once it expired */
  warm: number;
  cold: number;
  /** cold, as how many times warm (0 when warm is free: a model without a price) */
  times: number;
  /** writing it again costs at least Preferences.cacheCostLimit */
  costly: boolean;
  /** how long before it expires the user is warned */
  leadMs: number;
}

/** How long before the cache expires to warn: the minutes chosen (at most half its lifetime), or a share of it. */
export const leadOf = (minutes: number, ttl: CacheTtl) => (minutes > 0 ? Math.min(minutes * 60_000, TTL_MS[ttl] / 2) : ttl === '1h' ? 4 * 60_000 : 40_000);

/** An expiry alert still given this long after the cache ran out: a background tab's timers can be late. */
const MISSED_MS = 90_000;

/** The cache of a session as of `now`; undefined before its first answer. */
export function cacheView(cache: SessionCache | undefined, now: number, prefs: CachePrefs): CacheView | undefined {
  const last = cache?.requests.at(-1);
  if (!cache || !last) return undefined;
  const ttl = prefs.cacheTtl === 'auto' ? last.ttl ?? '1h' : prefs.cacheTtl;
  const ends = expiresAt(last, prefs.cacheTtl);
  const remainingMs = Math.max(0, ends - now);
  const left = remainingMs / TTL_MS[ttl];
  const phase: CachePhase = remainingMs <= 0 ? 'expired' : left <= 1 / 30 ? 'late' : left <= 1 / 6 ? 'soon' : 'live';
  const { warm, cold } = nextCost(last, ttl);
  return {
    last, ttl, assumed: prefs.cacheTtl === 'auto' && !last.ttl, expiresAt: ends, remainingMs, left, phase,
    context: contextOf(last), hit: hitRate(last), totalHit: hitRate(cache.totals),
    warm, cold, times: warm > 0 ? Math.round(cold / warm) : 0, costly: cold > 0 && cold >= prefs.cacheCostLimit,
    leadMs: leadOf(prefs.cacheLead, ttl),
  };
}

/** A cost as the user wants it written: "$0.71", or "×18" (how many times what a warm message costs). */
export const cacheCostText = (usd: number, warm: number, style: CacheCostStyle) => (style === 'times' && warm > 0 ? `×${Math.round(usd / warm)}` : formatDollars(usd));

export type CacheAlert =
  | { kind: 'expiring'; key: string; session: SessionInfo; remainingMs: number; cost: string }
  | { kind: 'rebuilt'; key: string; session: SessionInfo; cause: CacheRebuildCause; cost: string };

/** Between turns: a request the agent sends later reads the cache, or writes it again if it expired meanwhile. */
const pausedOn = (session: SessionInfo) => session.state === 'perm' || (session.state === 'wait' && !isWorking(session));

/**
 * The alerts due at `now`, each once (`fired` holds the keys already given): a costly cache about to expire (or expired
 * a moment ago) while its session waits for the user, once per request; a costly cache just written again, for requests sent from `since` on
 * (the page's load: history is not announced).
 */
export function dueCacheAlerts(sessions: readonly SessionInfo[], now: number, prefs: CachePrefs, fired: ReadonlySet<string>, since: number): CacheAlert[] {
  const due: CacheAlert[] = [];
  for (const session of sessions) {
    const view = cacheView(session.cache, now, prefs);
    if (!view?.costly) continue;
    const { last } = view;
    const rebuilt = `rebuilt:${session.id}:${last.at}`;
    if (last.rebuild && last.at >= since && !fired.has(rebuilt)) {
      due.push({ kind: 'rebuilt', key: rebuilt, session, cause: last.rebuild, cost: cacheCostText(last.rebuildUsd ?? 0, view.warm, prefs.cacheCostStyle) });
    }
    const expiring = `expiring:${session.id}:${last.at}`;
    const remaining = view.expiresAt - now;
    if (pausedOn(session) && remaining >= -MISSED_MS && remaining <= view.leadMs && !fired.has(expiring)) {
      due.push({ kind: 'expiring', key: expiring, session, remainingMs: view.remainingMs, cost: cacheCostText(view.cold, view.warm, prefs.cacheCostStyle) });
    }
  }
  return due;
}
