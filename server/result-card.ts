import path from 'node:path';
import type { OfficeEvent, ResultCheck, ResultInfo, ToolOutput } from '../shared/protocol.ts';
import { asArray, asJson, asNumber, asString } from './json.ts';
import { SHOWN_EXTENSIONS, VIDEO_EXTENSIONS } from './attachments.ts';

export const MAX_RESULT_ITEMS = 8;
export const MAX_RESULT_CHECKS = 5;
const MAX_TITLE = 80;
const MAX_LABEL = 60;
const COMMANDS_KEPT = 200;

export interface ResultItem { path: string; label: string }
export interface AskedCheck { command: string; label: string }
export interface ResultRequest { title: string; items: ResultItem[]; checks: AskedCheck[] }
export type ResultRefusal = 'noTitle' | 'noItems' | 'tooMany' | 'notVisual' | 'oneCard' | 'notFound' | 'noProof' | 'sameImage';

const line = (value: unknown, max: number) => asString(value).replace(/\s+/g, ' ').trim().slice(0, max);

const isVisual = (file: string) => {
  const extension = path.extname(file).slice(1).toLowerCase();
  return SHOWN_EXTENSIONS.has(extension) || VIDEO_EXTENSIONS.has(extension) || ['jpeg', 'html', 'htm'].includes(extension);
};

export function readResult(args: Readonly<Record<string, unknown>>): ResultRequest | { error: ResultRefusal } {
  const title = line(args.title, MAX_TITLE);
  if (!title) return { error: 'noTitle' };
  const items = (Array.isArray(args.items) ? args.items : []).map(asJson).map((item) => ({ path: asString(item.path).trim(), label: line(item.label, MAX_LABEL) })).filter((item) => item.path);
  if (items.length > MAX_RESULT_ITEMS) return { error: 'tooMany' };
  if (!items.every((item) => isVisual(item.path))) return { error: 'notVisual' };
  const asked = (Array.isArray(args.checks) ? args.checks : []).map((check) => (typeof check === 'string' ? { command: check, label: '' } : asJson(check)))
    .map((check) => ({ command: essence(asString(check.command)), label: line(check.label, MAX_LABEL) })).filter((check) => check.command);
  const checks = asked.filter((check, index) => asked.findIndex((other) => other.command === check.command) === index).slice(0, MAX_RESULT_CHECKS);
  if (!items.length && !checks.length) return { error: 'noItems' };
  return { title, items, checks };
}

const SEPARATORS = /&&|;|\n|(?<![&>])&(?![&>])/;
const SETUP = /^(?:cd|export|source|nvm use) [^|]*$/;
const LEADING_SETUP = /^(?:\s*(?:cd|export|source|nvm use) [^|;&\n]*(?:&&|;|\n))+/;
const parts = (command: string, separators: RegExp | string) => command.split(separators).map((part) => part.trim()).filter(Boolean);

/** What a command does, the folder and the environment it sets first left out: agents write them or not from one call to the next. */
export function essence(command: string): string {
  const [setup] = LEADING_SETUP.exec(command) ?? [''];
  return parts(command.slice(setup.length), '&&').join(' && ') || command.trim();
}

/** Whether a finished command tells how `check` (an essence) ended: it is the same, or its last part, or a link of a chain of `&&` alone. Never behind a pipe or `||`, which hide its exit code. */
function runs(command: string, check: string): boolean {
  if (essence(command) === check || command.split(SEPARATORS).at(-1)?.trim() === check) return true;
  return !/;|\|\||\n|(?<![&>])&(?![&>])/.test(command) && parts(command, '&&').includes(check);
}

/** Whether `check` is all a command does: only then is its failure the check's own. */
const isAlone = (command: string, check: string) => essence(command) === check || command.split(SEPARATORS).at(-1)?.trim() === check && parts(command, SEPARATORS).every((part) => part === check || SETUP.test(part));

/** What the session's commands gave, read from its events: a result card shows it instead of what the agent says of them. */
export class CommandLog {
  private readonly running = new Map<string, string>();
  private done: { command: string; ok: boolean; edits: number; output?: ToolOutput }[] = [];
  private edits = 0;

  note(ev: OfficeEvent) {
    if (ev.k === 'act' && ev.tool === 'Bash') this.running.set(ev.id, ev.detail.trim());
    else if (ev.k === 'diff') this.edits++;
    else if (ev.k === 'act_done') {
      const command = this.running.get(ev.id);
      if (command === undefined) return;
      this.running.delete(ev.id);
      if (ev.output?.lines.some((text) => /^Command (was manually backgrounded|running in background)/.test(text))) return;
      this.done = [...this.done, { command, ok: ev.ok, edits: this.edits, ...(ev.output ? { output: ev.output } : {}) }].slice(-COMMANDS_KEPT);
    }
  }

  check(command: string): ResultCheck {
    const last = this.done.findLast((each) => runs(each.command, command));
    if (!last) return { command, status: 'unseen' };
    const output = last.output ? { output: last.output } : {};
    if (!last.ok) return { command, status: 'failed', ...output };
    const failedBefore = this.done.some((each) => !each.ok && isAlone(each.command, command));
    return { command, status: last.edits < this.edits ? 'stale' : 'passed', ...output, ...(failedBefore ? { fixed: true as const } : {}) };
  }
}

const ROOM_START = 8;
const ROOM_END = 12;

/** A card as a pipeline's room keeps it: the outputs cut to their start and their end, the whole ones stay in the agent's session. */
export function shortResult(result: ResultInfo): ResultInfo {
  return {
    ...result,
    checks: result.checks.map((check) => {
      if (!check.output || check.output.lines.length <= ROOM_START + ROOM_END) return check;
      const { lines, end, ...output } = check.output;
      return { ...check, output: { ...output, lines: lines.slice(0, ROOM_START), end: (end ?? lines).slice(-ROOM_END) } };
    }),
  };
}

const STATUSES: readonly ResultCheck['status'][] = ['passed', 'failed', 'stale', 'unseen'];
const texts = (value: unknown) => asArray(value).filter((each): each is string => typeof each === 'string');

/** A card read back from a file; null when it is not one. */
export function storedResult(value: unknown): ResultInfo | null {
  const stored = asJson(value);
  const title = asString(stored.title);
  if (!title) return null;
  const checks = asArray(stored.checks).map(asJson).flatMap((check): ResultCheck[] => {
    const status = STATUSES.find((known) => known === check.status);
    if (!status || !asString(check.command)) return [];
    const output = asJson(check.output);
    const tests = asJson(output.tests);
    const lines = texts(output.lines);
    const end = texts(output.end);
    return [{
      command: asString(check.command), status, ...(asString(check.label) ? { label: asString(check.label) } : {}), ...(check.fixed === true ? { fixed: true as const } : {}),
      ...(lines.length ? { output: { lines, total: asNumber(output.total) || lines.length, ...(end.length ? { end } : {}), ...(typeof tests.passed === 'number' ? { tests: { passed: tests.passed, failed: asNumber(tests.failed) } } : {}) } } : {}),
    }];
  });
  return { title, labels: texts(stored.labels), checks };
}
