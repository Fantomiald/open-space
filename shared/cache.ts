// The prompt cache of a session's conversation, worked out from its agent's answers (their usage). Anthropic keeps
// what a request wrote to the cache for 5 minutes or an hour after the last request that read or wrote it: a message
// sent later writes the whole conversation again, at the price of a write instead of a read. Shared because the
// server follows each session's cache (and the transcripts', for the usage view) and the page counts its time down.
import { CACHE_HISTORY, CACHE_REBUILD_CAUSES, type CacheRebuildCause, type CacheRequest, type CacheTtl, type CacheTtlChoice, type Preferences, type SessionCache } from './protocol.ts';
import { NO_TOKENS, costOf, type Tokens } from './usage.ts';

/** How long each lifetime keeps the cache, in ms. */
export const TTL_MS: Readonly<Record<CacheTtl, number>> = { '5m': 5 * 60_000, '1h': 60 * 60_000 };

/** The cache preferences of a settings file that has none yet: the timer off. */
export const CACHE_PREFERENCES = {
  cacheTimer: false, cacheTtl: 'auto', cacheLead: 0, cacheCostLimit: 0.5, cacheCostStyle: 'usd',
} as const satisfies Pick<Preferences, 'cacheTimer' | 'cacheTtl' | 'cacheLead' | 'cacheCostLimit' | 'cacheCostStyle'>;

/** The lifetime taken for a cache that never told its own (an hour: the one Claude Code asks for by default). */
export const ASSUMED_TTL: CacheTtl = '1h';

/** Under this many tokens, a conversation is too short for a drop in what is read to tell its start changed. */
const PREFIX_MIN = 4096;

/** The lifetime an answer wrote its cache with: the hour wins when it wrote both; undefined when it wrote nothing. */
export function ttlOf(tokens: Pick<Tokens, 'cacheWrite5m' | 'cacheWrite1h'>): CacheTtl | undefined {
  return tokens.cacheWrite1h > 0 ? '1h' : tokens.cacheWrite5m > 0 ? '5m' : undefined;
}

/** The request an answer's tokens tell of, sent at `at`. */
export function cacheRequest(model: string, tokens: Tokens, at: number, fast = false): CacheRequest {
  const ttl = ttlOf(tokens);
  return {
    at, model, ...(fast ? { fast: true as const } : {}),
    read: tokens.cacheRead, write: tokens.cacheWrite5m + tokens.cacheWrite1h, uncached: tokens.input, output: tokens.output,
    ...(ttl ? { ttl } : {}),
  };
}

/** When the cache the request left expires: its own lifetime under 'auto' (`ASSUMED_TTL` when unknown), else the one chosen. */
export function expiresAt(request: CacheRequest, choice: CacheTtlChoice): number {
  return request.at + TTL_MS[choice === 'auto' ? request.ttl ?? ASSUMED_TTL : choice];
}

/** What the next request sends before its new message: all the request sent and what its answer wrote. */
export const contextOf = (request: CacheRequest) => request.read + request.write + request.uncached + request.output;

/** The share of what was sent that was read from the cache, 0 to 1 (0 when nothing was sent). */
export function hitRate(tokens: { read: number; write: number; uncached: number }): number {
  const sent = tokens.read + tokens.write + tokens.uncached;
  return sent ? tokens.read / sent : 0;
}

const written = (tokens: number, ttl: CacheTtl): Tokens => ({ ...NO_TOKENS, [ttl === '1h' ? 'cacheWrite1h' : 'cacheWrite5m']: tokens });

/**
 * What the next message costs before its own words, in dollars at list prices: `warm` while the cache lasts (the
 * conversation read, the last answer written), `cold` once it expired (all of it written again).
 */
export function nextCost(request: CacheRequest, ttl: CacheTtl): { warm: number; cold: number } {
  const prefix = contextOf(request);
  const fast = !!request.fast;
  return {
    warm: costOf(request.model, { ...written(request.output, ttl), cacheRead: prefix - request.output }, fast),
    cold: costOf(request.model, written(prefix, ttl), fast),
  };
}

/** Why `request` wrote again what `previous` left in the cache, if it did. */
function rebuildCause(previous: CacheRequest, request: CacheRequest, reset: 'compact' | undefined): CacheRebuildCause | undefined {
  if (request.write <= 0) return undefined;
  if (reset === 'compact') return 'compact';
  if (request.model !== previous.model) return 'model';
  if (request.at > expiresAt(previous, 'auto')) return 'idle';
  const before = contextOf(previous);
  if (before >= PREFIX_MIN && request.read < before / 2) return 'prefix';
  return undefined;
}

const NO_TOTALS: SessionCache['totals'] = { requests: 0, read: 0, write: 0, uncached: 0, output: 0, rebuilds: 0, rebuildUsd: 0 };

/**
 * The cache once `request` was answered: it takes the lifetime of the last write seen when it wrote nothing, and is
 * marked as a rebuild when it wrote again what the previous request left (`reset`: a compaction came between them).
 * The first request of a session is never a rebuild.
 */
export function addRequest(cache: SessionCache | undefined, request: CacheRequest, reset?: 'compact'): SessionCache {
  const previous = cache?.requests.at(-1);
  const ttl = request.ttl ?? previous?.ttl;
  let added: CacheRequest = { ...request, ...(ttl ? { ttl } : {}) };
  const cause = previous && rebuildCause(previous, added, reset);
  // what had been cached (not what the previous request only sent or answered) and had to be written again, at most what was written
  const lost = previous ? Math.max(0, Math.min(added.write, previous.read + previous.write - added.read)) : 0;
  if (cause && lost > 0) {
    const fast = !!added.fast;
    const usd = costOf(added.model, written(lost, ttl ?? ASSUMED_TTL), fast) - costOf(added.model, { ...NO_TOKENS, cacheRead: lost }, fast);
    added = { ...added, rebuild: cause, rebuildUsd: usd };
  }
  const totals = cache?.totals ?? NO_TOTALS;
  return {
    requests: [...(cache?.requests ?? []), added].slice(-CACHE_HISTORY),
    totals: {
      requests: totals.requests + 1, read: totals.read + added.read, write: totals.write + added.write,
      uncached: totals.uncached + added.uncached, output: totals.output + added.output,
      rebuilds: totals.rebuilds + (added.rebuild ? 1 : 0), rebuildUsd: totals.rebuildUsd + (added.rebuildUsd ?? 0),
    },
  };
}

const count = (value: unknown) => (typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : null);

/** A SessionCache read back from a file: undefined when it is not one; requests that are not valid are left out. */
export function parseCache(raw: unknown): SessionCache | undefined {
  if (typeof raw !== 'object' || raw === null) return undefined;
  const { requests, totals } = raw as { requests?: unknown; totals?: unknown };
  if (!Array.isArray(requests) || typeof totals !== 'object' || totals === null) return undefined;
  const sums = Object.fromEntries(Object.keys(NO_TOTALS).map((key) => [key, count((totals as Record<string, unknown>)[key])]));
  if (Object.values(sums).some((value) => value === null)) return undefined;
  const kept = requests.flatMap((item): CacheRequest[] => {
    if (typeof item !== 'object' || item === null) return [];
    const row = item as Record<string, unknown>;
    const [at, read, write, uncached, output] = [row.at, row.read, row.write, row.uncached, row.output].map(count);
    if (at === null || read === null || write === null || uncached === null || output === null || typeof row.model !== 'string') return [];
    const rebuildUsd = count(row.rebuildUsd);
    const rebuild = CACHE_REBUILD_CAUSES.find((cause) => cause === row.rebuild);
    return [{
      at, model: row.model, ...(row.fast === true ? { fast: true as const } : {}), read, write, uncached, output,
      ...(row.ttl === '5m' || row.ttl === '1h' ? { ttl: row.ttl } : {}),
      ...(rebuild ? { rebuild, rebuildUsd: rebuildUsd ?? 0 } : {}),
    }];
  });
  return { requests: kept.slice(-CACHE_HISTORY), totals: sums as SessionCache['totals'] };
}
