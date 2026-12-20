import { useEffect, useState } from 'react';

const QUERY = '(prefers-reduced-motion: reduce)';
let query: MediaQueryList | undefined;
function systemReduces() {
  query ??= window.matchMedia(QUERY);
  return query.matches;
}

/** For what CSS cannot reach (the room's canvas, scrolling): the setting (data-motion, see App.tsx) or the system asks for less motion. */
export const reducedMotion = () => document.documentElement.dataset.motion === 'reduced' || systemReduces();

/** The same, as a React value that follows a change of the system's preference. */
export function useReducedMotion(force: boolean) {
  const [system, setSystem] = useState(systemReduces);
  useEffect(() => {
    const media = window.matchMedia(QUERY);
    const update = () => setSystem(media.matches);
    update();
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, []);
  return force || system;
}

export type Stillness = 'awake' | 'idle' | 'away';

const IDLE_MS = 30_000;
const ACTIVITY = ['pointermove', 'pointerdown', 'keydown', 'wheel'] as const;

export function watchStillness(onChange: (stillness: Stillness) => void): () => void {
  let lastActivity = performance.now();
  let current: Stillness | null = null;
  let idleTimer = 0;
  const update = () => {
    const next: Stillness = document.hidden || !document.hasFocus() ? 'away' : performance.now() - lastActivity >= IDLE_MS ? 'idle' : 'awake';
    if (next === current) return;
    current = next;
    onChange(next);
  };
  const wake = () => {
    lastActivity = performance.now();
    clearTimeout(idleTimer);
    idleTimer = window.setTimeout(update, IDLE_MS);
    if (current !== 'awake') update();
  };
  document.addEventListener('visibilitychange', update);
  window.addEventListener('blur', update);
  window.addEventListener('focus', wake);
  for (const type of ACTIVITY) window.addEventListener(type, wake, { passive: true });
  wake();
  update();
  return () => {
    clearTimeout(idleTimer);
    document.removeEventListener('visibilitychange', update);
    window.removeEventListener('blur', update);
    window.removeEventListener('focus', wake);
    for (const type of ACTIVITY) window.removeEventListener(type, wake);
  };
}
