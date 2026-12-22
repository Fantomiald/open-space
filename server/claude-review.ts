// Claude as the pre-reviewer (server/pre-review.ts): a `claude -p` of its own on Opus, a fresh conversation that is never
// saved, separate from the session's process even when the session runs on Claude. It only reads: plan mode, Read, Grep
// and Glob allowed, every tool that writes, runs a command, reaches the web or starts another agent denied, no MCP
// server, and the same hidden files as the sessions (claude-process.ts hiddenRules). Its prompt (the diff and what to
// answer) goes on stdin; its single JSON result gives the answer and what it cost. Never run in an untrusted folder:
// the pre-review refuses before it gets here.
import { spawn as spawnChild } from 'node:child_process';
import { claudeCommand, hiddenRules, type ClaudeBinary } from './claude-process.ts';
import { st } from './i18n/index.ts';
import { asNumber, asString, isJson } from './json.ts';
import type { ReviewDriver } from './pre-review.ts';
import { signalTree } from './process-tree.ts';
import { createEventQueue } from './workers/run.ts';
import type { WorkerEvent } from './workers/types.ts';

/** A review that has not answered by then is stopped. */
export const CLAUDE_REVIEW_TIME_LIMIT_MS = 5 * 60_000;
export const CLAUDE_REVIEW_MODEL = 'opus';
/** The only tools it may use. */
export const CLAUDE_REVIEW_TOOLS = ['Read', 'Grep', 'Glob'] as const;
/** Every tool that writes, runs something, reaches the network, asks the user or hands work to another agent. */
export const CLAUDE_REVIEW_DENIED = [
  'Bash', 'BashOutput', 'KillShell', 'PowerShell', 'Edit', 'MultiEdit', 'Write', 'NotebookEdit', 'WebFetch', 'WebSearch', 'Task', 'Agent', 'Skill', 'SlashCommand',
  'Workflow', 'AskUserQuestion', 'ExitPlanMode', 'EnterWorktree', 'ExitWorktree', 'SendMessage', 'CronCreate', 'RemoteTrigger', 'Monitor',
] as const;

/**
 * The arguments of a Claude pre-review (each flag checked in `claude --help` of 2.1.353). `--tools` is never passed:
 * the allowed and denied lists do the restricting, as for the sessions.
 */
export function buildClaudeReviewArgs(options: { capUsd?: number; hidden: readonly string[] }): string[] {
  return [
    '-p', '--output-format', 'json', '--model', CLAUDE_REVIEW_MODEL, '--permission-mode', 'plan', '--no-session-persistence',
    '--strict-mcp-config', '--setting-sources', 'user', '--disable-slash-commands',
    '--allowedTools', CLAUDE_REVIEW_TOOLS.join(','),
    '--disallowedTools', [...CLAUDE_REVIEW_DENIED, ...hiddenRules(options.hidden)].join(','),
    ...(options.capUsd !== undefined && options.capUsd > 0 ? ['--max-budget-usd', String(options.capUsd)] : []),
  ];
}

/**
 * The end of a review from the output of `claude -p --output-format json`: its answer and cost (total_cost_usd), capped
 * when the CLI stopped at its budget or the cost went past `capUsd`.
 */
export function readClaudeReview(output: string, capUsd?: number): Extract<WorkerEvent, { t: 'end' }> {
  let result: unknown;
  try { result = JSON.parse(output); } catch { result = undefined; }
  if (!isJson(result)) return { t: 'end', ok: false, text: '', error: st.preReview.noAnswer, files: [], denied: 0 };
  const cost = asNumber(result.total_cost_usd, -1);
  const spent = cost >= 0 ? { cost: { amount: cost, currency: 'USD' } } : {};
  const subtype = asString(result.subtype);
  const text = asString(result.result);
  const capped = /budget/i.test(subtype) || (capUsd !== undefined && spent.cost !== undefined && spent.cost.amount > capUsd);
  if (capped) return { t: 'end', ok: false, text, error: subtype || 'capped', files: [], denied: 0, capped: true, ...spent };
  const ok = subtype === 'success' && result.is_error !== true;
  return { t: 'end', ok, text, ...(ok ? {} : { error: text || subtype || st.preReview.noAnswer }), files: [], denied: 0, ...spent };
}

export interface ClaudeReviewOptions {
  binary: ClaudeBinary;
  /** the environment of `claude` for an account (server/environment.ts and the account's config folder) */
  env: (account: string | undefined) => NodeJS.ProcessEnv;
  hidden: readonly string[];
  spawn?: typeof spawnChild;
  timeLimitMs?: number;
}

export function createClaudeReviewer(options: ClaudeReviewOptions): ReviewDriver {
  const start = options.spawn ?? spawnChild;
  return {
    run(run) {
      const queue = createEventQueue();
      let ended = false;
      let output = '';
      let stderr = '';
      const child = start(...claudeCommand(options.binary.path, buildClaudeReviewArgs({ capUsd: run.maxCostUsd, hidden: options.hidden })), {
        cwd: run.cwd, env: options.env(run.account), stdio: ['pipe', 'pipe', 'pipe'], detached: process.platform !== 'win32', windowsHide: true,
      });
      const end = (event: Extract<WorkerEvent, { t: 'end' }>) => {
        if (ended) return;
        ended = true;
        clearTimeout(limit);
        queue.push(event);
      };
      const kill = () => signalTree(child.pid, 'SIGTERM');
      const limit = setTimeout(() => { kill(); end({ t: 'end', ok: false, text: '', error: st.preReview.tooLong, files: [], denied: 0 }); }, options.timeLimitMs ?? CLAUDE_REVIEW_TIME_LIMIT_MS);
      child.stdout?.on('data', (chunk: Buffer) => { output += chunk.toString(); });
      child.stderr?.on('data', (chunk: Buffer) => { stderr = (stderr + chunk.toString()).slice(-2000); });
      child.on('close', () => {
        const read = readClaudeReview(output, run.maxCostUsd);
        end(read.ok || read.capped || read.text ? read : { ...read, error: stderr.trim().split('\n').slice(-2).join(' ') || read.error });
      });
      child.on('error', (error) => end({ t: 'end', ok: false, text: '', error: String(error), files: [], denied: 0 }));
      child.stdin?.on('error', () => {});
      child.stdin?.end(run.prompt ?? '');
      return { events: queue, stop: () => { kill(); end({ t: 'end', ok: false, text: '', error: st.workers.failed, files: [], denied: 0 }); } };
    },
  };
}
