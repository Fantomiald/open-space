import type { Preferences, SessionInfo, WorkerCli, WorkerDetails, WorkerLimit } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { quotaWindowName } from '../lib/format.ts';
import { agentName } from './agent-name.ts';

const FIVE_HOURS = 300;
const WEEK = 10_080;
const DAY = 1440;

/** A window named from its length: the words Claude's windows use when it matches (5 hours, 7 days), else its hours or days. */
export function limitWindowName(minutes: number): string {
  if (minutes === FIVE_HOURS) return quotaWindowName('five_hour');
  if (minutes === WEEK) return quotaWindowName('seven_day');
  const words = t.common.quota;
  if (minutes % DAY === 0) return words.days(minutes / DAY);
  if (minutes >= 60) return words.hours(Math.round(minutes / 60));
  return words.minutes(minutes);
}

/** The same, short, for a ring's label: "5 h", "7 d". */
export function limitWindowShort(minutes: number): string {
  if (minutes === FIVE_HOURS) return t.focus.quotaShort.five_hour!;
  if (minutes === WEEK) return t.focus.quotaShort.seven_day!;
  if (minutes % DAY === 0) return t.focus.quotaShortDays(minutes / DAY);
  if (minutes >= 60) return t.focus.quotaShortHours(Math.round(minutes / 60));
  return t.focus.quotaShortMinutes(minutes);
}

/** The windows as the page shows them now: one whose reset has passed is empty until fresh numbers come (as liveQuota does for Claude). */
export const liveLimits = (limits: readonly WorkerLimit[], now: number): WorkerLimit[] => limits.map((limit) => (limit.resetsAt <= now ? { ...limit, percent: 0 } : limit));

/** The agents that have usage windows to show, in the registry's order of `details`. */
export const agentsWithLimits = (details: Partial<Record<WorkerCli, WorkerDetails>>): WorkerCli[] => (Object.keys(details) as WorkerCli[]).filter((cli) => (details[cli]?.limits.length ?? 0) > 0);

/** The agents that get a ring in the header: with windows, and either a session runs on them or they are the default agent. */
export function agentsInUse(details: Partial<Record<WorkerCli, WorkerDetails>>, sessions: readonly Pick<SessionInfo, 'provider'>[], preferences: Pick<Preferences, 'defaultProvider'>): WorkerCli[] {
  const used = new Set<string | undefined>([preferences.defaultProvider, ...sessions.map((session) => session.provider)]);
  return agentsWithLimits(details).filter((cli) => used.has(cli));
}

/** The window a ring shows for an agent: the shortest, the one that runs out first. */
export const shortestLimit = (limits: readonly WorkerLimit[]): WorkerLimit | null => limits.reduce<WorkerLimit | null>((least, limit) => (!least || limit.windowMinutes < least.windowMinutes ? limit : least), null);

export const agentTitle = (cli: WorkerCli, details: Pick<WorkerDetails, 'plan'> | undefined, preferences: Pick<Preferences, 'customName'>): string => t.common.quota.agent(agentName(cli, preferences), details?.plan ?? '');
