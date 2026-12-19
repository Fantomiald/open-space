import { useEffect, useRef } from 'react';
import { useSessions } from '../state/sessions.ts';

const MARK = 'openSpaceSession';
/** This load of the page: the steps a load before it pushed (kept by the browser over a reload) are not its own. */
const LOAD = Math.random().toString(36).slice(2);

/** The session the current step of the history stands for, if this load of the page pushed it. */
const markOf = () => {
  const mark = (window.history.state as Record<string, unknown> | null)?.[MARK];
  return typeof mark === 'string' && mark.startsWith(`${LOAD}:`) ? mark.slice(LOAD.length + 1) : undefined;
};

/**
 * On a phone, an open session is a step of the browser's history: the system's back gesture closes it and goes back
 * to the list, instead of leaving Open Space. Only the step pushed by this page is ever stepped back from.
 */
export function usePhoneBack(phone: boolean) {
  const selectedId = useSessions((s) => s.selectedId);
  const pushed = useRef(false);
  useEffect(() => {
    if (!phone) return;
    if (selectedId) {
      if (markOf() === selectedId) return;
      const state = { ...(window.history.state ?? {}), [MARK]: `${LOAD}:${selectedId}` };
      if (pushed.current) window.history.replaceState(state, '');
      else window.history.pushState(state, '');
      pushed.current = true;
    } else if (pushed.current) {
      pushed.current = false;
      if (markOf() !== undefined) window.history.back();
    }
  }, [phone, selectedId]);
  useEffect(() => {
    if (!phone) return;
    const back = () => {
      const { selectedId: open, closeOpen } = useSessions.getState();
      if (!open || markOf() === open) return;
      pushed.current = false;
      closeOpen(open);
    };
    window.addEventListener('popstate', back);
    return () => window.removeEventListener('popstate', back);
  }, [phone]);
}
