// Gemini as a worker, through the Antigravity CLI: the arguments of `agy -p … --output-format stream-json` and a parser
// for its lines (checked with agy 1.5.30, fixtures/agy-print.jsonl, agy-plan.jsonl and agy-failed.jsonl).
import path from 'node:path';
import { toolOutput } from '../actions.ts';
import { st } from '../i18n/index.ts';
import { asArray, asJson, asNumber, asString, type Json } from '../json.ts';
import type { WorkerEvent, WorkerRunOptions, WorkerScope } from './types.ts';

/** The most diff characters a review prompt carries: agy's plan mode cannot run git, so the diff goes in the prompt. */
export const AGY_DIFF_MAX = 200_000;

const READ_TOOLS = new Set(['read_file', 'view_file']);
const EDIT_TOOLS = new Set(['edit_file', 'write_file', 'write_to_file', 'replace_file_content', 'multi_replace_file_content']);

const scopeLabel = (scope: WorkerScope) => {
  if ('base' in scope) return st.workers.scope.base(scope.base);
  if ('commit' in scope) return st.workers.scope.commit(scope.commit);
  return st.workers.scope.uncommitted;
};

/** The instruction of a review: the chef's request, what it covers, then the diff itself, cut past AGY_DIFF_MAX. */
export function agyReviewPrompt(task: string, scope: WorkerScope, diff: string): string {
  const shown = diff.length > AGY_DIFF_MAX ? `${diff.slice(0, AGY_DIFF_MAX)}\n${st.workers.diffCut(AGY_DIFF_MAX, diff.length)}` : diff;
  return st.workers.reviewDiffPrompt(task, scopeLabel(scope), shown);
}

/** `agy` in print mode: plan mode (no edit, no command) for a review, accept-edits for a task. */
export function agyArgs(options: WorkerRunOptions): string[] {
  const prompt = options.kind === 'review' ? agyReviewPrompt(options.task, options.scope, options.diff ?? '') : options.task;
  const mode = options.kind === 'review' ? 'plan' : 'accept-edits';
  return ['-p', prompt.startsWith('-') ? ` ${prompt}` : prompt, '--output-format', 'stream-json', '--mode', mode, ...(options.model ? ['--model', options.model] : [])];
}

const parseLine = (line: string): Json | null => {
  try {
    return asJson(JSON.parse(line));
  } catch {
    return null;
  }
};

const toolOf = (name: string) => {
  if (name === 'run_command') return 'Bash';
  if (READ_TOOLS.has(name)) return 'Read';
  if (EDIT_TOOLS.has(name)) return 'Edit';
  return name;
};

/** A parser for one run's lines: it gathers streamed text per step, the files changed inside `cwd`, and the report. */
export function createAgyParser(cwd: string): (line: string) => WorkerEvent[] {
  let said = '';
  const files: string[] = [];
  const started = new Set<string>();
  const streamed = new Map<string, string>();
  const relative = (file: string) => (path.isAbsolute(file) ? path.relative(cwd, file) : file);
  const inside = (file: string) => file !== '' && !file.startsWith('..') && !path.isAbsolute(file);

  const toolEvents = (step: Json, id: string): WorkerEvent[] => {
    const info = asJson(step.tool_info);
    const parameters = asJson(info.parameters);
    const tool = toolOf(asString(step.tool_name) || asString(info.name));
    const file = relative(asString(parameters.Path) || asString(parameters.TargetFile));
    const shown = inside(file) ? file : asString(parameters.Path) || asString(parameters.TargetFile);
    const detail = tool === 'Bash' ? asString(parameters.CommandLine) : shown;
    const opened: WorkerEvent[] = started.has(id) ? [] : [{ t: 'act', id, tool, detail }];
    started.add(id);
    if (step.state === 'ACTIVE') return opened;
    const failed = step.state === 'ERROR';
    const output = toolOutput('Bash', failed ? asString(asJson(info.error).message) : asString(info.output), {});
    if (!failed && tool === 'Edit' && inside(file) && !files.includes(file)) files.push(file);
    return [...opened, { t: 'act_done', id, ok: !failed, ...(output ? { output } : {}) }];
  };

  const responseEvents = (step: Json, id: string): WorkerEvent[] => {
    const text = (streamed.get(id) ?? '') + asString(step.text_delta);
    if (step.state === 'ACTIVE') {
      streamed.set(id, text);
      return [];
    }
    streamed.delete(id);
    const trimmed = text.trim();
    if (!trimmed) return [];
    said = trimmed;
    return [{ t: 'say', text: trimmed }];
  };

  const finish = (result: Json): WorkerEvent[] => {
    const ok = result.status === 'SUCCESS';
    const usage = asJson(result.usage);
    const tokens = asNumber(usage.input_tokens) + asNumber(usage.output_tokens) + asNumber(usage.thinking_tokens);
    const error = ok ? '' : asString(result.error) || st.workers.failed;
    const denied = asArray(result.denied_actions).length;
    const end: WorkerEvent = { t: 'end', ok, text: asString(result.response).trim() || said, tokens, ...(error ? { error } : {}) };
    return [...(files.length ? [{ t: 'files' as const, paths: [...files] }] : []), ...(denied ? [{ t: 'denied' as const, count: denied }] : []), end];
  };

  return (line) => {
    const event = parseLine(line);
    if (!event) return [];
    if (event.event === 'result') return finish(asJson(event.result));
    if (event.event !== 'step_update') return [];
    const step = asJson(event.step_update);
    const id = String(asNumber(step.step_index));
    if (step.step_type === 'tool') return toolEvents(step, id);
    if (step.step_type === 'agent_response') return responseEvents(step, id);
    return [];
  };
}
