import { useEffect } from 'react';
import { t } from '../i18n/index.ts';
import { formatDuration } from '../lib/format.ts';
import { dueCacheAlerts, type CacheAlert } from '../state/cache.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';

/** The alerts already given, kept while the page lives (the App is mounted again when the language changes). */
const fired = new Set<string>();

const textOf = (alert: CacheAlert) => {
  const words = t.session.cache;
  const name = displayName(alert.session);
  if (alert.kind === 'expiring') {
    return alert.remainingMs > 0 ? words.expiring(name, formatDuration(alert.remainingMs), alert.cost) : words.expiredAlert(name, alert.cost);
  }
  return words.rebuilt(name, words.causes[alert.cause], alert.cost);
};

/**
 * While the cache timer is on (Preferences.cacheTimer), a toast when a costly prompt cache is about to expire while
 * its session waits, and when one was just written again; rebuilds from before it was switched on are not told.
 */
export function useCacheAlerts() {
  const on = useSessions((s) => s.preferences.cacheTimer);
  useEffect(() => {
    if (!on) return;
    const since = Date.now();
    const check = () => {
      const store = useSessions.getState();
      for (const alert of dueCacheAlerts(Object.values(store.sessions), Date.now(), store.preferences, fired, since)) {
        fired.add(alert.key);
        store.toast('info', textOf(alert));
      }
    };
    check();
    const timer = setInterval(check, 5_000);
    return () => clearInterval(timer);
  }, [on]);
}
