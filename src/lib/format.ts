// Small display helpers.
import { withoutFormats } from '../../shared/plain-formats.ts';
import type { Quota, TimeFormat } from '../../shared/protocol.ts';
import { locale, t } from '../i18n/index.ts';
export { isAbsolutePath as isAbsoluteFolder } from '../../shared/paths.ts';

/** The user's time format (Preferences.timeFormat), set with the language whenever the settings arrive. */
let clockFormat: TimeFormat = 'auto';
export const setClockFormat = (format: TimeFormat) => { clockFormat = format; };

/** the formatter of formatClock, made again only when the language or the time format changes: making one is slow,
 * and a thread shows a time on each of its messages */
let clock: { key: string; format: Intl.DateTimeFormat } | undefined;

/** "14:05" or "2:05 PM": a time of day, as the user wants it written. */
export function formatClock(at: number): string {
  const key = `${locale()}|${clockFormat}`;
  if (clock?.key !== key) {
    clock = { key, format: new Intl.DateTimeFormat(locale(), { hour: '2-digit', minute: '2-digit', ...(clockFormat === 'auto' ? {} : { hour12: clockFormat === '12h' }) }) };
  }
  return clock.format.format(at);
}

/** "12/03 14:05:09": when a line of Settings > Logs came, to the second, as the user writes times. */
export const formatLogTime = (at: number) => new Date(at).toLocaleString(locale(), {
  day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit', ...(clockFormat === 'auto' ? {} : { hour12: clockFormat === '12h' }),
});

export function formatDuration(ms: number): string {
  const { duration } = t.common;
  const seconds = Math.max(0, Math.round(ms / 1000));
  if (seconds < 60) return duration.seconds(seconds);
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return duration.minutes(minutes);
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? duration.hours(hours, String(minutes % 60).padStart(2, '0')) : duration.days(Math.floor(hours / 24));
}

export function formatElapsed(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000)), minutes = Math.floor(seconds / 60);
  if (!minutes) return `${seconds} s`;
  return minutes < 60 ? `${minutes} min ${String(seconds % 60).padStart(2, '0')}` : formatDuration(ms);
}

export const roundedMinutes = (ms: number) => `${Math.max(1, Math.round(ms / 60_000))} min`;

/** A countdown, minutes and seconds: "4:32", "59:07". */
export function formatCountdown(ms: number): string {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

/** How long a session has been in its state: "now" under a minute, so the lists don't tick every second. */
export const formatAge = (ms: number) => (ms < 60_000 ? t.common.justNow : formatDuration(ms));
/** "3 min ago", or "now" under a minute. */
export const formatAgo = (ms: number) => (ms < 60_000 ? t.common.justNow : t.common.ago(formatDuration(ms)));

/** "for 3 min" style label. */
export const since = (from: number, now: number) => t.common.since(formatDuration(now - from));

/** A count short enough for a chip: "842", "1.4k", "11k"; the thousands are cut, not rounded, so 1,999 is never "2k". */
export function formatShortCount(count: number): string {
  if (count < 1000) return String(count);
  const digits = count < 10_000 ? 10 : 1;
  const [size, unit] = count < 1_000_000 ? [Math.floor((count / 1000) * digits) / digits, 'k'] : [Math.floor(count / 100_000) / 10, 'M'];
  return `${new Intl.NumberFormat(locale(), { maximumFractionDigits: 1, useGrouping: false }).format(size)}${unit}`;
}

/** The last folder of a path: the project name. */
/** A file's size, in kilobytes or megabytes. */
export const formatSize = (size: number) => new Intl.NumberFormat(locale(), { style: 'unit', unit: size >= 1_000_000 ? 'megabyte' : 'kilobyte', maximumFractionDigits: 1 }).format(size >= 1_000_000 ? size / 1_000_000 : Math.max(0.1, size / 1000));

export const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** "~/code/" and "app.ts": a path cut after its last / or \\. */
export function splitPath(path: string) {
  const cut = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1;
  return { folder: path.slice(0, cut), name: path.slice(cut) };
}

/** A folder path without its trailing separator ("D:\Projets\\" -> "D:\Projets", "~/" -> "~"), except for a drive or filesystem root. */
export const withoutTrailingSeparator = (folder: string) => (/^[a-z]:[\\/]?$|^[\\/]+$/i.test(folder) ? folder : folder.replace(/[\\/]+$/, ''));

/** Native full paths on Windows; familiar home-relative paths on Unix. */
export const homeRelative = (path: string) => /^[a-z]:[\\/]|^(?:\\\\|\/\/)/i.test(path)
  ? path.replace(/\//g, '\\') : path.replace(/^\/(?:Users|home)\/[^/]+/, '~');

/** The end of a path, enough to tell two folders of one name apart: "…/shop/api". */
export function shortPath(path: string) {
  const whole = homeRelative(path), separator = whole.includes('\\') ? '\\' : '/';
  const parts = whole.split(separator).filter(Boolean);
  return parts.length <= 3 ? whole : ['…', ...parts.slice(-2)].join(separator);
}

export { plural } from '../i18n/index.ts';

/** "7 days" for Claude Code's "seven_day" usage window; an unknown window keeps its own name, made readable. */
export const quotaWindowName = (name: string) => t.common.quota.windows[name] ?? name.replace(/_/g, ' ');

export const plainText = (text = '') => withoutFormats(text)
  .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
  .replace(/^\s{0,3}(?:#{1,6}\s+|>\s?|[-*+]\s+|\d+[.)]\s+)/gm, '')
  .replace(/`+|\*\*|__|~~/g, '')
  .replace(/\s+/g, ' ')
  .trim();

/** A local time of day, as "19:05". */
export const clockTime = (date: Date) => `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`;

/** When a usage window frees up ("today at 19:40", "tomorrow at 08:00", "Monday at 14:00"), from Unix seconds or ms. */
export function resetLabel(resetsAt: number, now: Date): string {
  const { reset } = t.common;
  const date = new Date(resetsAt < 1e12 ? resetsAt * 1000 : resetsAt);
  const time = clockTime(date);
  const days = Math.round((new Date(date).setHours(0, 0, 0, 0) - new Date(now).setHours(0, 0, 0, 0)) / 86_400_000);
  const day = days <= 0 ? reset.today
    : days === 1 ? reset.tomorrow
    : days < 7 ? date.toLocaleDateString(locale(), { weekday: 'long' })
    : reset.onDate(date.getDate(), String(date.getMonth() + 1).padStart(2, '0'));
  return reset.at(day, time);
}

/** How worrying a usage is: calm, getting high, nearly out. */
export const usageLevel = (utilization: number) => (utilization >= 0.9 ? 'high' : utilization >= 0.7 ? 'rising' : 'calm');

export { defaultFolder } from '../../shared/folders.ts';

/**
 * Dollars as the usage view shows them: "$9.70", "$1,736" from a thousand on (cents left out), "$0.004" for a fraction
 * of a cent; `round` leaves the cents out from ten dollars on (an axis' ticks).
 */
export function formatDollars(amount: number, round = false): string {
  const digits = amount >= 1000 || (round && (amount >= 10 || amount === 0)) ? 0 : amount > 0 && amount < 0.01 ? 3 : 2;
  return new Intl.NumberFormat(locale(), { style: 'currency', currency: 'USD', currencyDisplay: 'narrowSymbol', minimumFractionDigits: digits, maximumFractionDigits: digits }).format(amount);
}

/** A count of tokens in short: "12.4M", "279.5k", "840". */
export const formatTokens = (count: number) => new Intl.NumberFormat(locale(), { notation: 'compact', maximumFractionDigits: count >= 1000 ? 1 : 0 }).format(count);

/** Minutes of agent time: "41 min", "3 h 05", "52 h 10" (hours are not turned into days: it is time spent, not elapsed). */
export function formatMinutes(minutes: number): string {
  const rounded = Math.round(minutes);
  return rounded < 60 ? t.common.duration.minutes(rounded) : t.common.duration.hours(Math.floor(rounded / 60), String(rounded % 60).padStart(2, '0'));
}

/** A share as a percentage: "88.7%" ("88,7 %" in French), "<0.1%" for a sliver that is not nothing. */
export function formatPercent(share: number): string {
  const format = (value: number) => new Intl.NumberFormat(locale(), { style: 'percent', minimumFractionDigits: 0, maximumFractionDigits: 1 }).format(value);
  return share > 0 && share < 0.001 ? `<${format(0.001)}` : format(share);
}

/** The hour of a time, as the user writes times: "14 h" or "2 PM". */
export const formatHour = (at: number) => new Date(at).toLocaleTimeString(locale(), {
  hour: 'numeric', ...(clockFormat === 'auto' ? {} : { hour12: clockFormat === '12h' }),
});

const hasReset = (resetsAt: number | null, now: number) => resetsAt !== null && (resetsAt < 1e12 ? resetsAt * 1000 : resetsAt) <= now;

export function liveQuota(quota: Quota, now: number): Quota {
  return {
    fiveHour: quota.fiveHour !== null && hasReset(quota.resetsAt, now) ? 0 : quota.fiveHour,
    resetsAt: quota.resetsAt,
    windows: quota.windows.map((window) => (hasReset(window.resetsAt, now) ? { ...window, utilization: 0 } : window)),
  };
}

/** "medium" -> "Medium", in the page's language */
export const capitalized = (text: string) => text.charAt(0).toLocaleUpperCase() + text.slice(1);

export const formatDay = (at: number) => new Date(at).toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' });
