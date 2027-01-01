// A script: a command Snowkite runs itself, without the model, for a step of a pipeline or for a trigger. What is saved, what
// a run of it gives back, and what its exit code means. server/common/src/scripts/ runs it.
import { isSecretName } from './secrets.ts';

/** `minutes`: the time it is given; `keys`: the names of the saved keys it gets as environment variables. */
export interface Script { command: string; minutes: number; keys: string[] }

/**
 * A trigger's script runs in a folder of its own (`cwd`, empty: the trigger's). `only`: the trigger runs it and starts no
 * agent; `give`: what it writes is handed to the run as data.
 */
export type TriggerScript = Script & { cwd: string; only?: true; give?: true };

/** How a run of a script ended. `code` is null when it did not exit by itself: out of time, stopped, or it could not start. */
export interface ScriptOutcome { code: number | null; ms: number; output: string; timedOut?: true; stopped?: true }

export const MAX_SCRIPT_COMMAND = 8000;
export const DEFAULT_SCRIPT_MINUTES = 10;
export const MAX_SCRIPT_MINUTES = 1440;
export const MAX_SCRIPT_KEYS = 20;
/** Characters kept of what a script wrote: the end. */
export const MAX_SCRIPT_OUTPUT = 4000;
/**
 * The exit code of a trigger's condition that found nothing to do. Not 1, which is what a broken script returns, nor 77
 * (a skipped test for some build tools), which curl returns on a certificate it cannot read.
 */
export const NOTHING_TO_DO = 118;

const record = (raw: unknown) => (typeof raw === 'object' && raw !== null && !Array.isArray(raw) ? raw as Record<string, unknown> : null);
const isText = (value: unknown): value is string => typeof value === 'string' && !value.includes('\0');
const isSwitch = (value: unknown) => value === undefined || typeof value === 'boolean';
export const isMinutes = (value: unknown): value is number => Number.isInteger(value) && (value as number) >= 1 && (value as number) <= MAX_SCRIPT_MINUTES;

function parseKeys(raw: unknown): string[] | null {
  if (!Array.isArray(raw) || !raw.every((name) => typeof name === 'string' && isSecretName(name))) return null;
  const names = [...new Set<string>(raw)];
  return names.length <= MAX_SCRIPT_KEYS ? names : null;
}

/** A script from a file, the page or a tool, with the defaults for what is left out; null when it does not fit. */
export function parseScript(raw: unknown): Script | null {
  const given = record(raw);
  if (!given) return null;
  const { command, minutes = DEFAULT_SCRIPT_MINUTES, keys = [] } = given;
  const names = parseKeys(keys);
  if (!isText(command) || !command.trim() || command.length > MAX_SCRIPT_COMMAND || !isMinutes(minutes) || !names) return null;
  return { command, minutes, keys: names };
}

/** parseScript for a trigger's script; the folder is checked against the allowed roots by the server. */
export function parseTriggerScript(raw: unknown): TriggerScript | null {
  const script = parseScript(raw);
  if (!script) return null;
  const { cwd = '', only, give } = raw as Record<string, unknown>;
  if (!isText(cwd) || !isSwitch(only) || !isSwitch(give)) return null;
  return { ...script, cwd, ...(only ? { only: true as const } : {}), ...(give ? { give: true as const } : {}) };
}

const contentOf = (script: Script & Partial<TriggerScript>) => JSON.stringify([script.command, script.minutes, script.keys, script.cwd ?? null, !!script.only, !!script.give]);

/** True when both are absent or both hold the same: what tells whether a save changes a command. */
export function sameScript(a: Script | TriggerScript | undefined, b: Script | TriggerScript | undefined): boolean {
  if (!a || !b) return a === b;
  return contentOf(a) === contentOf(b);
}

export type ScriptCondition = 'go' | 'nothing' | 'error';

/** What a condition's run says: go on 0, nothing to do on NOTHING_TO_DO, an error for everything else. */
export function conditionOf(outcome: ScriptOutcome): ScriptCondition {
  if (outcome.timedOut || outcome.stopped) return 'error';
  if (outcome.code === 0) return 'go';
  return outcome.code === NOTHING_TO_DO ? 'nothing' : 'error';
}
