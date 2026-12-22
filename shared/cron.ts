// A cron expression of five fields (minute, hour, day of the month, month, day of the week), in local time, as crontab
// reads it: "*", numbers, ranges "1-5", steps "*/15" or "1-30/5", lists "1,15". The day of the week goes from 0 (Sunday)
// to 7 (Sunday again). When both day fields are restricted, a day matching either runs; when either starts with "*"
// ("*/2" too), a day must match both (Vixie cron's rule). Pure functions.

/** The fields of an expression, each as the set of values it allows; `anyDay`/`anyWeekday`: the field started with "*". */
export interface Cron {
  minutes: ReadonlySet<number>;
  hours: ReadonlySet<number>;
  days: ReadonlySet<number>;
  months: ReadonlySet<number>;
  weekdays: ReadonlySet<number>;
  anyDay: boolean;
  anyWeekday: boolean;
}

const BOUNDS: readonly (readonly [number, number])[] = [[0, 59], [0, 23], [1, 31], [1, 12], [0, 7]];
/** The longest jump of the clock taken for a change of time (DST); a longer one is the clock set, or another time zone. */
const MAX_SKIPPED_MINUTES = 180;

function parseField(field: string, [low, high]: readonly [number, number]): Set<number> | null {
  const values = new Set<number>();
  for (const part of field.split(',')) {
    const match = /^(\*|(\d+)(?:-(\d+))?)(?:\/(\d+))?$/.exec(part);
    if (!match) return null;
    const step = match[4] === undefined ? 1 : Number(match[4]);
    const from = match[1] === '*' ? low : Number(match[2]);
    // "5/10" means from 5 to the end, by 10
    const to = match[1] === '*' ? high : match[3] !== undefined ? Number(match[3]) : match[4] !== undefined ? high : from;
    if (step < 1 || from < low || to > high || from > to) return null;
    for (let value = from; value <= to; value += step) values.add(value);
  }
  return values;
}

/** The expression read, or null when it is not five valid fields. */
export function parseCron(expression: string): Cron | null {
  const fields = expression.trim().split(/\s+/);
  if (fields.length !== 5) return null;
  const parsed = fields.map((field, index) => parseField(field, BOUNDS[index]));
  if (parsed.some((set) => set === null)) return null;
  const [minutes, hours, days, months, weekdays] = parsed as Set<number>[];
  if (weekdays.has(7)) weekdays.add(0);
  return { minutes, hours, days, months, weekdays, anyDay: fields[2].startsWith('*'), anyWeekday: fields[4].startsWith('*') };
}

export const isCron = (expression: string) => parseCron(expression) !== null;

function dayMatches(cron: Cron, day: number, weekday: number): boolean {
  const onDay = cron.days.has(day);
  const onWeekday = cron.weekdays.has(weekday);
  return cron.anyDay || cron.anyWeekday ? onDay && onWeekday : onDay || onWeekday;
}

/**
 * The local wall-clock minute of `at`, counted from the epoch as if local time were UTC: the same number comes back in
 * the hour a change of time sets back, and the numbers of the hour it sets forward never come.
 */
export const wallMinuteOf = (at: number) => Math.floor(at / 60_000) - new Date(at).getTimezoneOffset();

function wallMatches(cron: Cron, wall: number): boolean {
  const date = new Date(wall * 60_000);
  return cron.minutes.has(date.getUTCMinutes()) && cron.hours.has(date.getUTCHours()) && cron.months.has(date.getUTCMonth() + 1) && dayMatches(cron, date.getUTCDate(), date.getUTCDay());
}

/** Whether the expression runs in the minute of `at` (local time). */
export const cronMatches = (cron: Cron, at: number): boolean => wallMatches(cron, wallMinuteOf(at));

/**
 * Whether the expression names a local minute the clock skipped between `from` and `to` (the hour a change of time sets
 * forward): crontab runs such a job at once rather than not at all, but one of every hour, which only goes on.
 */
export function skippedRunDue(cron: Cron, from: number, to: number): boolean {
  if (everyHour(cron)) return false;
  const end = wallMinuteOf(to);
  const skipped = end - wallMinuteOf(from) - (minuteOf(to) - minuteOf(from));
  if (skipped <= 0 || skipped > MAX_SKIPPED_MINUTES) return false;
  for (let wall = end - skipped; wall < end; wall++) if (wallMatches(cron, wall)) return true;
  return false;
}

/** Whether every hour of the day is in the expression: such a job runs again in the hour a change of time repeats, and has none to catch up for the one it skips. */
const everyHour = (cron: Cron) => cron.hours.size === 24;

/**
 * Whether the local minute `now` already went by when the expression last ran (`fired`): the clock was set back, by a
 * change of time and no more, and the job is not one of every hour. Both: the minute of the epoch, and on the local clock.
 */
export function repeatedRun(cron: Cron, fired: { minute: number; wall: number }, now: { minute: number; wall: number }): boolean {
  const back = now.minute - fired.minute - (now.wall - fired.wall);
  return now.wall <= fired.wall && back <= MAX_SKIPPED_MINUTES && !everyHour(cron);
}

/** The start of the next minute after `from` when the expression runs, or null when none comes within about 5 years ("0 0 31 2 *"). */
export function nextCronRun(cron: Cron, from: number): number | null {
  const date = new Date(from);
  date.setSeconds(0, 0);
  date.setMinutes(date.getMinutes() + 1);
  const limit = from + 5 * 366 * 24 * 3600 * 1000;
  while (date.getTime() <= limit) {
    if (!cron.months.has(date.getMonth() + 1)) { date.setMonth(date.getMonth() + 1, 1); date.setHours(0, 0); continue; }
    if (!dayMatches(cron, date.getDate(), date.getDay())) { date.setDate(date.getDate() + 1); date.setHours(0, 0); continue; }
    if (!cron.hours.has(date.getHours())) { date.setHours(date.getHours() + 1, 0); continue; }
    if (!cron.minutes.has(date.getMinutes())) { date.setMinutes(date.getMinutes() + 1); continue; }
    return date.getTime();
  }
  return null;
}

/** The minute `at` falls in, as a number that changes once a minute (local time is not needed: minutes are whole everywhere). */
export const minuteOf = (at: number) => Math.floor(at / 60_000);
