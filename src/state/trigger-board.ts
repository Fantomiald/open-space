import type { SessionInfo } from '../../shared/protocol.ts';
import type { Trigger, TriggerRun } from '../../shared/triggers.ts';
import { nextStart, runStatus, type RunStatus } from './triggers.ts';

export const DAY = 86_400_000;
const WEEK = 7 * DAY;

export type RunTone = 'ok' | 'capped' | 'bad' | 'ask' | 'live' | 'idle';

const TONES: Record<RunStatus, RunTone> = {
  succeeded: 'ok', done: 'ok',
  capped: 'capped', limited: 'capped',
  errored: 'bad', failed: 'bad', missed: 'bad', unfinished: 'bad',
  working: 'live', script: 'live', asking: 'ask',
  queued: 'idle', seat: 'idle', cancelled: 'idle', skipped: 'idle', nothing: 'idle',
};

export const toneOf = (status: RunStatus): RunTone => TONES[status];

type Sessions = Readonly<Record<string, SessionInfo | undefined>>;

const statusOf = (run: TriggerRun, sessions: Sessions) => runStatus(run, sessions[run.sessionId ?? '']);

export function lastTones(runs: readonly TriggerRun[], sessions: Sessions): Map<string, RunTone> {
  const tones = new Map<string, RunTone>();
  for (const run of runs) if (!tones.has(run.triggerId) && run.source !== 'test') tones.set(run.triggerId, toneOf(statusOf(run, sessions)));
  return tones;
}

/** The run whose script is at work: it has no session to say so. */
export const scriptRunOf = (runs: readonly TriggerRun[], triggerId: string) => runs.find((run) => run.triggerId === triggerId && run.outcome === 'script');

export const needsCheck = (tone: RunTone | undefined) => tone === 'capped' || tone === 'bad';

function successOf(runs: readonly TriggerRun[], sessions: Sessions): number | null {
  const tones = runs.map((run) => toneOf(statusOf(run, sessions))).filter((tone) => tone === 'ok' || tone === 'capped' || tone === 'bad');
  return tones.length ? Math.round((tones.filter((tone) => tone === 'ok').length / tones.length) * 100) : null;
}

export interface BoardStats {
  runs: number;
  capped: number;
  success: number | null;
  trend: number | null;
  check: number;
  next: { at: number; count: number } | null;
}

export function boardStats(triggers: readonly Trigger[], runs: readonly TriggerRun[], sessions: Sessions, now: number): BoardStats {
  const counted = runs.filter((run) => run.source !== 'test');
  const week = counted.filter((run) => run.at > now - WEEK && run.at <= now);
  const before = counted.filter((run) => run.at > now - 2 * WEEK && run.at <= now - WEEK);
  const success = successOf(week, sessions);
  const previous = successOf(before, sessions);
  const tones = lastTones(runs, sessions);
  const starts = triggers.flatMap((trigger) => {
    const at = trigger.enabled ? nextStart(trigger, now) : null;
    return at ? [at] : [];
  });
  const first = starts.length ? Math.min(...starts) : null;
  return {
    runs: week.length,
    capped: week.filter((run) => toneOf(statusOf(run, sessions)) === 'capped').length,
    success,
    trend: success !== null && previous !== null ? success - previous : null,
    check: triggers.filter((trigger) => needsCheck(tones.get(trigger.id))).length,
    next: first === null ? null : { at: first, count: starts.filter((at) => at === first).length },
  };
}

export function weekBars(runs: readonly TriggerRun[], now: number): number[] {
  const today = new Date(now).setHours(0, 0, 0, 0);
  const counts = Array<number>(7).fill(0);
  for (const run of runs) {
    if (run.source === 'test' || run.at > now) continue;
    const back = Math.round((today - new Date(run.at).setHours(0, 0, 0, 0)) / DAY);
    if (back >= 0 && back < 7) counts[6 - back] += 1;
  }
  return counts;
}

export const FILTERS = ['all', 'cron', 'webhook', 'paused', 'check'] as const;
export type BoardFilter = (typeof FILTERS)[number];

export function matchesFilter(filter: BoardFilter, trigger: Trigger, tone: RunTone | undefined): boolean {
  if (filter === 'cron' || filter === 'webhook') return trigger.kind === filter;
  if (filter === 'paused') return !trigger.enabled;
  if (filter === 'check') return needsCheck(tone);
  return true;
}

const WORST: RunTone[] = ['bad', 'capped', 'ask', 'live', 'ok'];

export function dayTones(runs: readonly TriggerRun[], triggerId: string, sessions: Sessions, now: number, days = 14): (RunTone | null)[] {
  const today = new Date(now).setHours(0, 0, 0, 0);
  const found: RunTone[][] = Array.from({ length: days }, () => []);
  for (const run of runs) {
    if (run.triggerId !== triggerId || run.source === 'test') continue;
    const index = days - 1 - Math.round((today - new Date(run.at).setHours(0, 0, 0, 0)) / DAY);
    if (index >= 0 && index < days) found[index].push(toneOf(statusOf(run, sessions)));
  }
  return found.map((tones) => WORST.find((tone) => tones.includes(tone)) ?? null);
}

export type WatchKind = 'ask' | 'check' | 'work';

export function watchOf(busy: 'perm' | 'work' | null, tone: RunTone | undefined): WatchKind | null {
  if (busy === 'perm') return 'ask';
  if (needsCheck(tone)) return 'check';
  return busy === 'work' ? 'work' : null;
}

export const WATCH_ORDER: readonly WatchKind[] = ['ask', 'check', 'work'];

export type BoardSort = 'next' | 'name';

export function sortTriggers(triggers: readonly Trigger[], sort: BoardSort, now: number): Trigger[] {
  const byName = (a: Trigger, b: Trigger) => a.name.localeCompare(b.name);
  if (sort === 'name') return [...triggers].sort(byName);
  const rank = (trigger: Trigger) => {
    if (!trigger.enabled) return Number.MAX_SAFE_INTEGER;
    return nextStart(trigger, now) ?? Number.MAX_SAFE_INTEGER - 1;
  };
  return [...triggers].sort((a, b) => rank(a) - rank(b) || byName(a, b));
}

export function lastFive(runs: readonly TriggerRun[], triggerId: string, sessions: Sessions): (RunStatus | null)[] {
  const own = runs.filter((run) => run.triggerId === triggerId && run.source !== 'test').slice(0, 5).map((run) => statusOf(run, sessions));
  return [...Array<null>(5 - own.length).fill(null), ...own.reverse()];
}

export interface DayMark {
  at: number;
  tone: RunTone | 'planned';
  triggerId: string;
  status?: RunStatus;
  left: number;
  index: number;
}

const MAX_PLANNED = 48;

export function dayMarks(triggers: readonly Trigger[], runs: readonly TriggerRun[], sessions: Sessions, now: number, span = DAY): DayMark[] {
  const start = now - span, end = now + span;
  const past = runs.filter((run) => run.at >= start && run.at <= now && run.source !== 'test').map((run) => {
    const status = statusOf(run, sessions);
    return { at: run.at, tone: toneOf(status) as DayMark['tone'], triggerId: run.triggerId, status };
  });
  const planned = triggers.flatMap((trigger) => {
    if (!trigger.enabled) return [];
    const times: number[] = [];
    let at = nextStart(trigger, now);
    while (at && at <= end && times.length < MAX_PLANNED) {
      times.push(at);
      at = nextStart(trigger, at);
    }
    return times.map((time) => ({ at: time, tone: 'planned' as const, triggerId: trigger.id }));
  });
  const gap = span / 72;
  let clusterStart = -Infinity, index = 0;
  return [...past, ...planned].sort((a, b) => a.at - b.at).map((mark) => {
    if (mark.at - clusterStart > gap * (index + 1)) { clusterStart = mark.at; index = 0; } else index += 1;
    return { ...mark, left: (clusterStart - start) / (end - start), index };
  });
}

export function dayTicks(now: number, span = DAY, every = 6): { at: number; hour: number; left: number }[] {
  const start = now - span, end = now + span;
  const first = new Date(start);
  first.setMinutes(0, 0, 0);
  first.setHours(first.getHours() + 1);
  const ticks: { at: number; hour: number; left: number }[] = [];
  for (const date = first; date.getTime() < end; date.setHours(date.getHours() + 1)) {
    if (date.getHours() % every === 0) ticks.push({ at: date.getTime(), hour: date.getHours(), left: (date.getTime() - start) / (end - start) });
  }
  return ticks;
}

let asked: string | null = null;

/** The automaton the page opens on, chosen from another page; read once. */
export const chooseTrigger = (id: string): void => { asked = id; };
export const takeChosenTrigger = (): string | null => {
  const id = asked;
  asked = null;
  return id;
};
