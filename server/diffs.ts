// The diffs of the files a session changes, from what Claude Code says of its own Edit, MultiEdit and Write calls.
import { readFileSync, statSync } from 'node:fs';
import path from 'node:path';
import type { DiffHunk, FileDiff } from '../shared/protocol.ts';
import { asArray, asJson, asNumber, asString, type Json } from './json.ts';

/** The tools whose result carries a diff of their file. */
export const DIFF_TOOLS: ReadonlySet<string> = new Set(['Edit', 'MultiEdit', 'Write']);
/** The lines a diff keeps (the rest is counted, not kept: the thread shows a change, the session's log stays small). */
export const MAX_DIFF_LINES = 400;
const MAX_LINE = 400;

/** The file's path from the session's folder when it is inside it, else whole. */
function shownPath(file: string, cwd: string | undefined): string {
  if (!cwd) return file;
  const relative = path.relative(cwd, file);
  return relative && !relative.startsWith('..') && !path.isAbsolute(relative) ? relative : file;
}

/**
 * The diff of an Edit, MultiEdit or Write call from its result (checked with 2.1.318, fixtures/edit-turn.jsonl):
 * `structuredPatch` holds Claude Code's hunks; a Write that creates a file has an empty one, `type: "create"` and the
 * file's `content`. Null for another tool, or a result without a change.
 */
export function fileDiff(tool: string, result: Json, cwd?: string): FileDiff | null {
  const file = asString(result.filePath);
  if (!DIFF_TOOLS.has(tool) || !file) return null;
  const created = result.type === 'create';
  const content = asString(result.content).replace(/\n$/, '');
  const hunks: DiffHunk[] = created
    ? [{ oldStart: 0, newStart: 1, lines: content ? content.split('\n').map((line) => `+${line}`) : [] }]
    : asArray(result.structuredPatch).map(asJson).map((hunk) => ({ oldStart: asNumber(hunk.oldStart), newStart: asNumber(hunk.newStart), lines: asArray(hunk.lines).map((line) => asString(line)) }));
  return toFileDiff(file, created, hunks, cwd);
}

function toFileDiff(file: string, created: boolean, hunks: DiffHunk[], cwd: string | undefined): FileDiff | null {
  const lines = hunks.flatMap((hunk) => hunk.lines);
  if (!lines.some((line) => line.startsWith('+') || line.startsWith('-'))) return null;
  const added = lines.filter((line) => line.startsWith('+')).length;
  const removed = lines.filter((line) => line.startsWith('-')).length;
  let room = MAX_DIFF_LINES;
  const kept = hunks.flatMap((hunk) => {
    if (room <= 0) return [];
    const taken = hunk.lines.slice(0, room).map((line) => line.slice(0, MAX_LINE));
    room -= taken.length;
    return [{ ...hunk, lines: taken }];
  });
  return { path: shownPath(file, cwd), created, added, removed, hunks: kept, ...(lines.length > MAX_DIFF_LINES ? { truncated: true as const } : {}) };
}

const CONTEXT = 3;
const MAX_READ = 2_000_000;

/** The file as it is now, or '' when it does not exist; null when it cannot be read or is too big to compare. */
function currentText(file: string): string | null {
  try {
    if (statSync(file).size > MAX_READ) return null;
    return readFileSync(file, 'utf8');
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === 'ENOENT' ? '' : null;
  }
}

const textLines = (text: string) => text.replace(/\n$/, '').split('\n');

/** The line where `part` starts in `text`, from 1; 1 when it is not found. */
const lineOf = (text: string, part: string) => {
  const at = part ? text.indexOf(part) : -1;
  return at < 0 ? 1 : text.slice(0, at).split('\n').length;
};

/** `before` replaced by `after` from line `at`, their common first and last lines kept as a few lines of context. */
export function changeHunk(before: string[], after: string[], at: number): DiffHunk {
  let start = 0;
  while (start < before.length && start < after.length && before[start] === after[start]) start++;
  let end = 0;
  while (end < before.length - start && end < after.length - start && before[before.length - 1 - end] === after[after.length - 1 - end]) end++;
  const lead = Math.max(0, start - CONTEXT);
  const lines = [
    ...before.slice(lead, start).map((line) => ` ${line}`),
    ...before.slice(start, before.length - end).map((line) => `-${line}`),
    ...after.slice(start, after.length - end).map((line) => `+${line}`),
    ...before.slice(before.length - end, before.length - end + CONTEXT).map((line) => ` ${line}`),
  ];
  return { oldStart: at + lead, newStart: at + lead, lines };
}

/**
 * What an Edit, MultiEdit or Write call asking for permission would change, from its input and the file as it is: shown
 * in the permission prompt, before the call runs. Null for another tool, a change that changes nothing, or a file too big to read.
 */
export function requestDiff(tool: string, input: Json, cwd?: string): FileDiff | null {
  const file = asString(input.file_path);
  if (!DIFF_TOOLS.has(tool) || !file) return null;
  const current = currentText(file);
  if (current === null) return null;
  if (tool === 'Write') {
    const content = asString(input.content);
    if (!current) return toFileDiff(file, true, [{ oldStart: 0, newStart: 1, lines: textLines(content).map((line) => `+${line}`) }], cwd);
    return toFileDiff(file, false, [changeHunk(textLines(current), textLines(content), 1)], cwd);
  }
  const edits = tool === 'MultiEdit' ? asArray(input.edits).map(asJson) : [input];
  const hunks = edits.map((edit) => {
    const before = asString(edit.old_string);
    return changeHunk(before.split('\n'), asString(edit.new_string).split('\n'), lineOf(current, before));
  });
  return toFileDiff(file, false, hunks, cwd);
}
