// A session's prompt cache at a glance in the lists (Preferences.cacheTimer): green while it lasts, amber once gone and
// costly to write again, nothing otherwise.
import { providerCan, type SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatDuration } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { cacheCostText, cacheView } from '../state/cache.ts';
import { useSessions } from '../state/sessions.ts';

export function CacheDot({ session }: { session: SessionInfo }) {
  const on = useSessions((s) => s.preferences.cacheTimer);
  return on && session.cache && providerCan(session.provider, 'cacheTimer') ? <Dot session={session} /> : null;
}

function Dot({ session }: { session: SessionInfo }) {
  const preferences = useSessions((s) => s.preferences);
  const now = useNow(15_000);
  const view = cacheView(session.cache, now, preferences);
  if (!view || (view.phase === 'expired' && !view.costly)) return null;
  const words = t.session.cache;
  const label = view.phase === 'expired' ? words.dotExpired(cacheCostText(view.cold, view.warm, preferences.cacheCostStyle)) : words.dotLive(formatDuration(view.remainingMs));
  return <span className="cp-cache-dot" data-state={view.phase === 'expired' ? 'costly' : 'live'} role="img" aria-label={label} title={label} />;
}
