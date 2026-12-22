import { ABSENCE_MS, AWAY_MS } from '../../shared/absence.ts';

const TOUCHES = ['pointerdown', 'pointermove', 'keydown', 'wheel'] as const;
const EVERY_MS = 1000;
const JUST_NOW_MS = 10_000;
const listeners = new Set<(gap: number) => void>();
let touchedAt = Date.now();
let returning = false;

export function touch() {
  const now = Date.now();
  const gap = now - touchedAt;
  if (gap < EVERY_MS) return;
  touchedAt = now;
  returning = false;
  for (const listener of listeners) listener(gap);
}

export function resumeFrom(activeAt: number) {
  returning = Date.now() - activeAt >= ABSENCE_MS;
}

export function justReturned(): boolean {
  if (Date.now() - touchedAt > JUST_NOW_MS) return false;
  returning = false;
  return true;
}

export const userHere = () => !returning && Date.now() - touchedAt < AWAY_MS;

export function onTouch(listener: (gap: number) => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

if (typeof window !== 'undefined') for (const type of TOUCHES) window.addEventListener(type, touch, { passive: true, capture: true });
