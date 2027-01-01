import type { SessionInfo } from '../../shared/protocol.ts';
import { foldQuery } from '../../shared/search.ts';
import type { Trigger, TriggerRun } from '../../shared/triggers.ts';
import { folderName } from '../lib/format.ts';
import { nextStart, runStatus, type RunStatus } from './triggers.ts';

export const DAY = 86_400_000;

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

export const ORDERS = ['folder', 'next', 'name'] as const;
/** How the list is laid out; few automations have no folders. */
export type BoardOrder = (typeof ORDERS)[number];

export function sortTriggers(triggers: readonly Trigger[], order: BoardOrder, now: number): Trigger[] {
  const byName = (a: Trigger, b: Trigger) => a.name.localeCompare(b.name);
  if (order === 'name') return [...triggers].sort(byName);
  const rank = (trigger: Trigger) => {
    if (!trigger.enabled) return Number.MAX_SAFE_INTEGER;
    return nextStart(trigger, now) ?? Number.MAX_SAFE_INTEGER - 1;
  };
  return [...triggers].sort((a, b) => rank(a) - rank(b) || byName(a, b));
}

const LAST = 7;

/** How its last runs ended, the oldest first, none for those it has not had yet. */
export function lastRuns(runs: readonly TriggerRun[], triggerId: string, sessions: Sessions): (RunStatus | null)[] {
  const own = runs.filter((run) => run.triggerId === triggerId && run.source !== 'test').slice(0, LAST).map((run) => statusOf(run, sessions));
  return [...Array<null>(LAST - own.length).fill(null), ...own.reverse()];
}

/** Up to this many, the automations are a plain list: past it they are in groups that fold. */
export const FEW = 12;

type Pipelines = readonly { id: string; name: string; cwd: string }[];

/** The folder an automation works in: that of its pipeline when it starts one. */
export const folderOf = (trigger: Trigger, teams: Pipelines): string => teams.find((team) => team.id === trigger.team)?.cwd ?? trigger.cwd;

/** The automations of each folder, in the order of the names of the folders. */
export function byFolder(triggers: readonly Trigger[], teams: Pipelines): [folder: string, held: Trigger[]][] {
  const groups = new Map<string, Trigger[]>();
  for (const trigger of triggers) {
    const folder = folderOf(trigger, teams);
    groups.set(folder, [...(groups.get(folder) ?? []), trigger]);
  }
  const name = (folder: string) => foldQuery(folderName(folder));
  return [...groups].sort(([a], [b]) => (name(a) === name(b) ? (a < b ? -1 : 1) : name(a) < name(b) ? -1 : 1));
}

export const START_GROUPS = ['today', 'tomorrow', 'later', 'onCall', 'never', 'paused'] as const;
/** When an automation starts next, as the list groups them. */
export type StartGroup = (typeof START_GROUPS)[number];

/** The automations by when they start next. */
export function byStart(triggers: readonly Trigger[], now: number): [group: StartGroup, held: Trigger[]][] {
  const today = new Date(now).setHours(0, 0, 0, 0);
  const groupOf = (trigger: Trigger): StartGroup => {
    if (!trigger.enabled) return 'paused';
    if (trigger.kind === 'webhook') return 'onCall';
    const next = nextStart(trigger, now);
    if (!next) return 'never';
    const days = Math.round((new Date(next).setHours(0, 0, 0, 0) - today) / DAY);
    return days <= 0 ? 'today' : days === 1 ? 'tomorrow' : 'later';
  };
  return START_GROUPS.flatMap((group) => {
    const held = triggers.filter((trigger) => groupOf(trigger) === group);
    return held.length ? [[group, held]] : [];
  });
}

/** Whether an automation says what is searched: its name, its folder, its pipeline, or what it does. */
export function saysQuery(trigger: Trigger, teams: Pipelines, query: string): boolean {
  const needle = foldQuery(query);
  const team = teams.find((each) => each.id === trigger.team)?.name ?? '';
  return [trigger.name, folderName(folderOf(trigger, teams)), team, trigger.prompt, trigger.script?.command ?? ''].some((each) => foldQuery(each).includes(needle));
}

let asked: string | null = null;

/** The automation the page opens on, chosen from another page; read once. */
export const chooseTrigger = (id: string): void => { asked = id; };
export const takeChosenTrigger = (): string | null => {
  const id = asked;
  asked = null;
  return id;
};
