import type { LoggedEvent } from './protocol.ts';

export type CutReason = 'rewind' | 'retry' | 'version';

interface Cut { seq: number; from: number; to: number }

export function activeCuts(events: readonly LoggedEvent[]): Cut[] {
  const cuts = new Map<number, Cut>();
  for (const { seq, ev } of events) {
    if (ev.k === 'cut') cuts.set(seq, { seq, from: ev.from, to: ev.to });
    else if (ev.k === 'uncut') cuts.delete(ev.of);
  }
  return [...cuts.values()];
}

export function visibleEvents(events: readonly LoggedEvent[]): readonly LoggedEvent[] {
  if (!events.some(({ ev }) => ev.k === 'cut')) return events;
  const cuts = activeCuts(events);
  const active = new Set(cuts.map((cut) => cut.seq));
  return events.filter(({ seq, ev }) => ev.k !== 'uncut' && (ev.k !== 'cut' || active.has(seq)) && !cuts.some((cut) => seq >= cut.from && seq <= cut.to));
}

export const isAsk = ({ ev }: LoggedEvent) => ev.k === 'start' && !ev.handoff && !ev.quiet && !ev.steered;
