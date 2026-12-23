import { useEffect } from 'react';
import { onTouch, touch } from '../lib/touch.ts';
import { useSessions } from '../state/sessions.ts';

const TOUCH_REPORT_MS = 30_000;

/**
 * Tells the server whether this page is in front: Atrium's main one and each window taken out of it alike. No macOS
 * notification goes while one is, and an agent acting on the Mac is asked about Atrium (server/computer-gate.ts).
 */
export function usePresence(): void {
  const live = useSessions((s) => s.connection === 'live');
  const onDevice = useSessions((s) => s.device !== null);

  // whether this tab is in front: the server sends no macOS notification while one is (the page rings instead). On this
  // computer, also when its user touches it (on coming back, then every 30 s at most): no notification goes to the
  // phones while they are at it (server/push.ts). A phone's page counts by being in front alone.
  useEffect(() => {
    if (!live) return;
    const inFront = () => document.visibilityState === 'visible' && document.hasFocus();
    const shown = () => !window.openSpaceDesktop && document.visibilityState === 'visible';
    let touchedAt = 0;
    const report = (input: boolean) => {
      if (input) touchedAt = Date.now();
      useSessions.getState().send({ t: 'presence', active: inFront(), ...(input ? { input: true as const } : {}), ...(shown() ? { shown: true as const } : {}) });
    };
    const changed = () => {
      if (inFront()) touch();
      report(!onDevice && inFront());
    };
    const touched = () => { if (!onDevice && inFront() && Date.now() - touchedAt >= TOUCH_REPORT_MS) report(true); };
    changed();
    document.addEventListener('visibilitychange', changed);
    window.addEventListener('focus', changed);
    window.addEventListener('blur', changed);
    const stop = onTouch(touched);
    return () => {
      document.removeEventListener('visibilitychange', changed);
      window.removeEventListener('focus', changed);
      window.removeEventListener('blur', changed);
      stop();
    };
  }, [live, onDevice]);
}
