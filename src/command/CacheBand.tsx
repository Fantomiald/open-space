import { useId, useState } from 'react';
import type { SessionCache, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatDuration, formatTokens } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { cacheCostText, cacheView } from '../state/cache.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronDownIcon } from './Icons.tsx';

/**
 * Above the message field (Preferences.cacheTimer): how long the conversation's prompt cache lasts, and what the next
 * message costs; a click says why. Nothing before the first answer.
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
  const [warm, cold] = [view.warm, view.cold].map((usd) => cacheCostText(usd, view.warm, preferences.cacheCostStyle));
  const expired = view.phase === 'expired';
  const tone = view.phase === 'live' ? 'live' : expired && !view.costly ? 'quiet' : 'warn';
  const facts = [
    [words.facts.hit, t.common.percent(Math.round(view.hit * 100))],
    [words.facts.size, words.tokens(formatTokens(view.context))],
    [words.facts.before, warm],
    [words.facts.after, cold],
  ];
  return (
    <div className="cp-cache" data-tone={tone}>
      <button type="button" className="cp-cache__line" aria-expanded={open} aria-controls={panel} title={words.details} onClick={() => setOpen(!open)}>
        <svg className="cp-cache__ring" viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="8" cy="8" r="6" pathLength={100} />
          {!expired && <circle cx="8" cy="8" r="6" pathLength={100} strokeDasharray={`${view.left * 100} 100`} transform="rotate(-90 8 8)" />}
        </svg>
        <span className="cp-cache__left">{expired ? words.expired : words.left(formatDuration(view.remainingMs))}</span>
        {view.assumed && <span className="cp-cache__assumed" title={words.assumedTitle}>{words.assumed}</span>}
        <span className="cp-cache__cost">
          {tone === 'warn' && !expired
            ? <><b>{warm}</b>, {words.later} <b>{cold}</b></>
            : <>{words.next} <b>{expired ? cold : warm}</b></>}
        </span>
        <ChevronDownIcon />
      </button>
      {open && (
        <dl className="cp-cache__facts" id={panel}>
          {facts.map(([name, value]) => <div key={name}><dt>{name}</dt><dd>{value}</dd></div>)}
        </dl>
      )}
    </div>
  );
}
