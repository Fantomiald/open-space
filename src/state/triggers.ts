// The triggers on the page's side (shared/triggers.ts): what the Automates panel shows of them. Pure functions, tested
// without a DOM.
import type { AutomationTemplate } from '../../shared/automation-templates.ts';
import { nextCronRun, parseCron } from '../../shared/cron.ts';
import type { PermissionMode, SessionInfo, WorkerCli } from '../../shared/protocol.ts';
import { DEFAULT_SCRIPT_MINUTES, type TriggerScript } from '../../shared/scripts.ts';
import { changedFields, DEFAULT_TRIGGER, MCP_SERVER_NAME, type RunEnd, type TriggerInput, type TriggerRun, type TriggerRunOutcome } from '../../shared/triggers.ts';
import { isWorking } from './queue.ts';

/** A new automation as the panel proposes it: on the agent the user works with (`agent`), and as its template says when there is one. */
export function newTrigger(usual: { folder: string; agent: WorkerCli | 'claude'; model: string; permissionMode: PermissionMode }, template?: AutomationTemplate): TriggerInput {
  const { folder: cwd, agent, model, permissionMode } = usual;
  const on = agent === 'claude' ? { model } : { provider: agent, remote: false };
  const input = { ...DEFAULT_TRIGGER, cwd, permissionMode, ...on };
  if (!template) return input;
  const start = template.cron ? { kind: 'cron' as const, cron: template.cron } : { kind: 'webhook' as const, cron: '' };
  return { ...input, name: template.name, prompt: template.prompt, ...start, ...(template.place === 'worktree' ? { runIn: 'worktree' as const } : {}) };
}

/** When a cron trigger starts next: a time, null when its schedule never comes, undefined when it is not a valid cron (or a webhook). */
export function nextStart(input: Pick<TriggerInput, 'kind' | 'cron'>, now: number): number | null | undefined {
  if (input.kind !== 'cron') return undefined;
  const cron = parseCron(input.cron);
  return cron ? nextCronRun(cron, now) : undefined;
}

/**
 * What became of a run: one that started a session is at work, waits for a go, or is over (its session closed or done).
 * `nothing`: its script found nothing to do, the only skipped run the server counts (`times`).
 */
export type RunStatus = Exclude<TriggerRunOutcome, 'started'> | 'working' | 'asking' | 'done' | 'nothing' | RunEnd;
export function runStatus(run: TriggerRun, session: SessionInfo | undefined): RunStatus {
  if (run.outcome === 'skipped' && run.times) return 'nothing';
  if (run.outcome !== 'started') return run.outcome;
  if (session?.state === 'perm') return 'asking';
  if (session && isWorking(session)) return 'working';
  return session?.runEnd ?? run.end ?? 'done';
}

/**
 * The button a run's row ends with, if any: it cancels a queued start, stops a running script, opens the session, or shows
 * what a script wrote. `cancels`: whether this device may cancel a run.
 */
export function runAction(run: TriggerRun, session: SessionInfo | undefined, cancels: boolean): 'cancelQueued' | 'stop' | 'open' | 'output' | undefined {
  if (cancels && run.outcome === 'queued') return 'cancelQueued';
  if (cancels && run.outcome === 'script') return 'stop';
  if (session) return 'open';
  return run.script ? 'output' : undefined;
}

/** The last firings of one trigger, newest first. */
export const runsOf = (runs: readonly TriggerRun[], triggerId: string, max = 8) => runs.filter((run) => run.triggerId === triggerId).slice(0, max);

/** The choice of what a trigger starts that stands for a script run alone; the others are '' (a session) and pipeline ids. */
export const SCRIPT_ONLY = ':script';

const newScript = (): TriggerScript => ({ command: '', minutes: DEFAULT_SCRIPT_MINUTES, keys: [], cwd: '' });

/**
 * What changes in a trigger when the user picks what it starts. `folder`: the one to propose where none is set. A script
 * run alone runs in the trigger's folder; picked away from, it stays as the condition of the run, so no command is lost.
 */
export function startsChanged({ cwd, script }: TriggerInput, choice: string, folder: string): Partial<TriggerInput> {
  const next = { ...(script ?? newScript()) };
  if (choice === SCRIPT_ONLY) {
    delete next.give;
    return { team: '', cwd: cwd || next.cwd || folder, script: { ...next, cwd: '', only: true } };
  }
  delete next.only;
  if (!choice) return { team: '', cwd: cwd || folder, script: script && next };
  // a pipeline's trigger has no folder to give its condition
  return { team: choice, script: script && { ...next, cwd: next.cwd || cwd || folder } };
}

/** The script of a trigger whose condition is turned on (a new, empty one) or off. */
export function withCondition({ cwd, team }: TriggerInput, on: boolean, folder: string): TriggerScript | undefined {
  if (!on) return undefined;
  return { ...newScript(), cwd: team ? cwd || folder : '' };
}

/** The folders a trigger is likely to be made for: those of the sessions, then the allowed roots, each once. */
export function folderChoices(sessions: readonly Pick<SessionInfo, 'cwd' | 'worktree' | 'machine'>[], roots: readonly string[]): string[] {
  return [...new Set([...sessions.filter((session) => !session.worktree && !session.machine).map((session) => session.cwd), ...roots])].sort((a, b) => a.localeCompare(b));
}

const NAMED_FIELDS = ['name', 'cwd', 'prompt', 'kind', 'cron', 'permissionMode', 'team', 'model', 'effort', 'role', 'once', 'script'] as const;
/** A field of a trigger as the history names it; the others together as `other`. */
export type NamedField = (typeof NAMED_FIELDS)[number] | 'other';

/** What a version of a trigger's history differs in from the trigger as it is now, the fields the page names first. */
export function versionChanges(version: TriggerInput, current: TriggerInput): NamedField[] {
  const changed = changedFields(version, current);
  const named: NamedField[] = NAMED_FIELDS.filter((key) => changed.includes(key));
  return changed.length > named.length ? [...named, 'other'] : named;
}

/** What another program puts in its MCP configuration to reach Snowkite. */
export const externalMcpConfig = (url: string) => JSON.stringify({ mcpServers: { [MCP_SERVER_NAME]: { type: 'http', url } } }, null, 2);

/** The same with Claude Code's own command. */
export const claudeMcpCommand = (url: string) => `claude mcp add --transport http ${MCP_SERVER_NAME} ${url}`;

/**
 * A schedule as the page offers it, for those who do not write cron: every 1, 3 or 6 hours, or at a time on some days
 * of the week (0 Sunday to 6 Saturday, all seven for every day); anything else stays a cron of its own.
 */
export type Schedule =
  | { kind: 'hours'; every: 1 | 3 | 6; minute: number }
  | { kind: 'days'; days: number[]; hour: number; minute: number }
  | { kind: 'custom' };

const EVERY_DAY = [0, 1, 2, 3, 4, 5, 6];

/** The days of a cron's day-of-week field ("*", "1-5", "1,3,5", 7 for Sunday too), or null when it is something else. */
function daysOf(field: string): number[] | null {
  if (field === '*') return EVERY_DAY;
  const days = new Set<number>();
  for (const part of field.split(',')) {
    const range = /^([0-7])(?:-([0-7]))?$/.exec(part);
    if (!range) return null;
    const from = Number(range[1]), to = Number(range[2] ?? range[1]);
    if (to < from) return null;
    for (let day = from; day <= to; day++) days.add(day % 7);
  }
  return [...days].sort((a, b) => a - b);
}

/** The schedule a cron expression is, in the page's terms. */
export function scheduleOf(cron: string): Schedule {
  const [minute, hour, day, month, week, ...rest] = cron.trim().split(/\s+/);
  if (rest.length || day !== '*' || month !== '*' || !/^\d{1,2}$/.test(minute ?? '') || Number(minute) > 59) return { kind: 'custom' };
  if (week === '*' && hour === '*') return { kind: 'hours', every: 1, minute: Number(minute) };
  const every = /^\*\/(3|6)$/.exec(hour ?? '');
  if (week === '*' && every) return { kind: 'hours', every: Number(every[1]) as 3 | 6, minute: Number(minute) };
  const days = daysOf(week ?? '');
  if (!days || !/^\d{1,2}$/.test(hour ?? '') || Number(hour) > 23) return { kind: 'custom' };
  return { kind: 'days', days, hour: Number(hour), minute: Number(minute) };
}

export function dayGroups(days: readonly number[]): number[][] {
  const set = new Set(days.map((day) => day % 7));
  if (set.size === 7) return [[...EVERY_DAY]];
  const groups: number[][] = [];
  for (const start of [1, 2, 3, 4, 5, 6, 0]) {
    if (!set.has(start) || set.has((start + 6) % 7)) continue;
    const group = [start];
    while (group.length < 7 && set.has((group[group.length - 1] + 1) % 7)) group.push((group[group.length - 1] + 1) % 7);
    groups.push(group);
  }
  return groups;
}

export function monthlyOf(cron: string): { day: number; hour: number; minute: number } | null {
  const match = /^(\d{1,2}) (\d{1,2}) (\d{1,2}) \* \*$/.exec(cron.trim().replace(/\s+/g, ' '));
  if (!match) return null;
  const [minute, hour, day] = match.slice(1).map(Number);
  return minute < 60 && hour < 24 && day >= 1 && day <= 31 ? { day, hour, minute } : null;
}

/** The cron expression of a schedule ('custom' has none of its own). The days are written as ranges where they follow. */
export function cronOf(schedule: Exclude<Schedule, { kind: 'custom' }>): string {
  if (schedule.kind === 'hours') return `${schedule.minute} ${schedule.every === 1 ? '*' : `*/${schedule.every}`} * * *`;
  const days = [...new Set(schedule.days)].sort((a, b) => a - b);
  const ranges: string[] = [];
  for (let index = 0; index < days.length;) {
    let end = index;
    while (days[end + 1] === days[end] + 1) end++;
    ranges.push(end - index >= 2 ? `${days[index]}-${days[end]}` : days.slice(index, end + 1).join(','));
    index = end + 1;
  }
  const week = days.length === 7 || !days.length ? '*' : ranges.join(',');
  return `${schedule.minute} ${schedule.hour} * * ${week}`;
}
