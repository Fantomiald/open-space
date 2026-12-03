import { useId, useState } from 'react';
import { hitRate } from '../../shared/cache.ts';
import type { SessionCache, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatClock, formatCountdown, formatTokens } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { cacheCostText, cacheView, type CacheView } from '../state/cache.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, CacheIcon, ChevronDownIcon } from './Icons.tsx';

const percent = (share: number) => t.common.percent(Math.round(share * 100));

/**
 * Above the message field (Preferences.cacheTimer): what is left of the conversation's prompt cache, and what the next
 * message costs while it lasts and once it expired; a click shows its last requests. Nothing before the first answer.
 */
export function CacheBand({ session }: { session: SessionInfo }) {
  const on = useSessions((s) => s.preferences.cacheTimer);
  if (!on || !session.cache?.requests.length) return null;
  return <CacheCountdown cache={session.cache} />;
}

/** Ticks every second, only while it is shown. */
function CacheCountdown({ cache }: { cache: SessionCache }) {
  const preferences = useSessions((s) => s.preferences);
  const now = useNow(1000);
  const [open, setOpen] = useState(false);
  const panel = useId();
  const view = cacheView(cache, now, preferences);
  if (!view) return null;
  const words = t.session.cache;
  const style = preferences.cacheCostStyle;
  const cost = (usd: number) => cacheCostText(usd, view.warm, style);
  const expired = view.phase === 'expired';
  const warn = expired && view.costly;
  const next = style === 'times' ? words.coldTimes(cost(view.cold)) : expired ? words.next(cost(view.cold)) : `${words.next(cost(view.warm))} ${words.cold(cost(view.cold))}`;
  const line = warn ? words.rewrite(formatTokens(view.context), cost(view.cold))
    : [expired ? words.expired : words.left(formatCountdown(view.remainingMs)), ...(expired ? [] : [words.read(percent(view.hit))]), words.context(formatTokens(view.context)), next].join(' · ');
  return (
    <div className="cp-cache" data-warn={warn}>
      <button type="button" className="cp-cache__line" aria-expanded={open} aria-controls={panel} title={words.details} onClick={() => setOpen(!open)}>
        {warn ? <AlertIcon /> : <CacheIcon />}
        <progress className="cp-meter cp-cache__meter" data-phase={view.phase} value={view.left} max={1} aria-hidden="true" />
        <span className="cp-cache__text">{line}</span>
        {view.assumed && <span className="cp-cache__assumed" title={words.assumedTitle}>{words.assumed}</span>}
        <ChevronDownIcon />
      </button>
      {open && <CacheDetails id={panel} cache={cache} view={view} cost={cost} />}
    </div>
  );
}

/** The last requests, each with what it read and wrote, and the session's totals. */
function CacheDetails({ id, cache, view, cost }: { id: string; cache: SessionCache; view: CacheView; cost: (usd: number) => string }) {
  const words = t.session.cache;
  const { columns } = words;
  const { totals } = cache;
  return (
    <div className="cp-cache__panel" id={id}>
      <h4>{words.recent}</h4>
      <div className="cp-cache__scroll">
        <table className="cp-cache__table">
          <thead>
            <tr><th scope="col">{columns.at}</th><th scope="col">{columns.read}</th><th scope="col">{columns.write}</th><th scope="col">{columns.uncached}</th><th scope="col">{columns.hit}</th><th scope="col">{columns.rebuild}</th></tr>
          </thead>
          <tbody>
            {[...cache.requests].reverse().map((request) => (
              // two requests of one turn can share their time, not what they read and wrote
              <tr key={`${request.at}:${request.read}:${request.write}:${request.output}`}>
                <td>{formatClock(request.at)}</td>
                <td>{formatTokens(request.read)}</td>
                <td>{formatTokens(request.write)}</td>
                <td>{formatTokens(request.uncached)}</td>
                <td>{percent(hitRate(request))}</td>
                <td data-rebuild={request.rebuild ? true : undefined}>{request.rebuild ? `${words.causes[request.rebuild]} +${cost(request.rebuildUsd ?? 0)}` : ''}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="cp-cache__totals">
        {words.session([words.requests(totals.requests), words.read(percent(view.totalHit)), words.rebuilds(totals.rebuilds, cost(totals.rebuildUsd))].join(' · '))}
      </p>
    </div>
  );
}
