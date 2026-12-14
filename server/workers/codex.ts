// Codex as a worker: the arguments of `codex exec --json` and a parser for its JSON lines (checked with codex-cli
// 0.167, fixtures/codex-exec.jsonl and codex-failed.jsonl).
import path from 'node:path';
import { toolOutput } from '../actions.ts';
import { st } from '../i18n/index.ts';
import { asArray, asJson, asNumber, asString, type Json } from '../json.ts';
import type { WorkerEvent, WorkerRunOptions, WorkerScope } from './types.ts';

const GIT_REF = /^[A-Za-z0-9][\w./-]{0,99}$/;

/** A branch, tag or commit name safe to put in a git command line: never an option, never two dots. */
export const isGitRef = (value: string) => GIT_REF.test(value) && !value.includes('..');

/** The git commands that show what a review covers. */
export function scopeCommands(scope: WorkerScope): string[] {
  if ('base' in scope) return [`git diff ${scope.base}...HEAD`];
  if ('commit' in scope) return [`git show ${scope.commit}`];
  return ['git diff HEAD', 'git ls-files --others --exclude-standard'];
}

/** The instruction of a review: the chef's request, then which changes to read. */
export function reviewPrompt(task: string, scope: WorkerScope): string {
  return st.workers.reviewPrompt(task, scopeCommands(scope));
}

/** `codex exec` in its sandbox: read-only for a review, workspace-write for a task; the instruction after `--`. */
export function codexArgs(options: WorkerRunOptions): string[] {
  const sandbox = options.kind === 'review' ? 'read-only' : 'workspace-write';
  const prompt = options.kind === 'review' ? reviewPrompt(options.task, options.scope) : options.task;
  return ['exec', '--json', '-s', sandbox, ...(options.model ? ['-m', options.model] : []), '--', prompt];
}

const SHELL = /^\/bin\/(?:zsh|bash|sh) -lc (['"])([\s\S]*)\1$/;

/** The command a `/bin/zsh -lc '…'` wrapper runs, as the user would have typed it. */
export function unwrapShell(command: string): string {
  const match = SHELL.exec(command);
  if (!match) return command;
  return match[1] === '"' ? match[2].replace(/\\(["\\$`])/g, '$1') : match[2];
}

const parseLine = (line: string): Json | null => {
  try {
    return asJson(JSON.parse(line));
  } catch {
    return null;
  }
};

/** A parser for one run's lines: it keeps the last message (the report) and the files changed. */
export function createCodexParser(cwd: string): (line: string) => WorkerEvent[] {
  let report = '';
  const files: string[] = [];
  const started = new Set<string>();
  const relative = (file: string) => (path.isAbsolute(file) ? path.relative(cwd, file) : file);

  const commandEvents = (item: Json, done: boolean): WorkerEvent[] => {
    const id = asString(item.id);
    const opened: WorkerEvent[] = started.has(id) ? [] : [{ t: 'act', id, tool: 'Bash', detail: unwrapShell(asString(item.command)) }];
    started.add(id);
    if (!done) return opened;
    const output = toolOutput('Bash', asString(item.aggregated_output), {});
    return [...opened, { t: 'act_done', id, ok: item.exit_code === 0, ...(output ? { output } : {}) }];
  };

  const fileEvents = (item: Json): WorkerEvent[] => {
    const id = asString(item.id);
    const paths = asArray(item.changes).map((change) => relative(asString(asJson(change).path))).filter(Boolean);
    for (const each of paths) if (!files.includes(each)) files.push(each);
    return [{ t: 'act', id, tool: 'Edit', detail: paths.join(', ') }, { t: 'act_done', id, ok: item.status !== 'failed' }];
  };

  const itemEvents = (item: Json, done: boolean): WorkerEvent[] => {
    if (item.type === 'command_execution') return commandEvents(item, done);
    if (item.type === 'file_change' && done) return fileEvents(item);
    if (item.type === 'agent_message' && done) {
      report = asString(item.text).trim();
      return report ? [{ t: 'say', text: report }] : [];
    }
    return [];
  };

  const finish = (ok: boolean, tokens: number, error?: string): WorkerEvent[] => {
    const end: WorkerEvent = { t: 'end', ok, text: report, tokens, ...(error ? { error } : {}) };
    return files.length ? [{ t: 'files', paths: [...files] }, end] : [end];
  };

  return (line) => {
    const event = parseLine(line);
    if (!event) return [];
    if (event.type === 'item.started' || event.type === 'item.completed') return itemEvents(asJson(event.item), event.type === 'item.completed');
    if (event.type === 'turn.completed') {
      const usage = asJson(event.usage);
      return finish(true, asNumber(usage.input_tokens) + asNumber(usage.output_tokens) + asNumber(usage.reasoning_output_tokens));
    }
    if (event.type === 'turn.failed') return finish(false, 0, asString(asJson(event.error).message) || st.workers.failed);
    return [];
  };
}
