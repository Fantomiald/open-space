// Claude as the pre-reviewer, with a fake spawn: never a real `claude`.
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import { describe, it } from 'node:test';
import type { spawn } from 'node:child_process';
import { buildClaudeReviewArgs, createClaudeReviewer, readClaudeReview } from './claude-review.ts';
import type { WorkerEvent } from './workers/types.ts';

interface Spawned { file: string; args: string[]; options: { cwd?: string; env?: NodeJS.ProcessEnv }; stdin: string; child: EventEmitter & { stdout: PassThrough; stderr: PassThrough; stdin: PassThrough; pid: number } }

const fakeSpawn = () => {
  const spawned: Spawned[] = [];
  const start = ((file: string, args: string[], options: Spawned['options']) => {
    const child = Object.assign(new EventEmitter(), { stdout: new PassThrough(), stderr: new PassThrough(), stdin: new PassThrough(), pid: 999_999_999 });
    const entry: Spawned = { file, args, options, stdin: '', child };
    child.stdin.on('data', (chunk: Buffer) => { entry.stdin += chunk.toString(); });
    spawned.push(entry);
    return child;
  }) as unknown as typeof spawn;
  return { start, spawned };
};

const finish = (entry: Spawned, output: string) => {
  entry.child.stdout.end(output);
  setImmediate(() => entry.child.emit('close', 0, null));
};

const endOf = async (events: AsyncIterable<WorkerEvent>) => {
  for await (const event of events) if (event.t === 'end') return event;
  assert.fail('no end');
};

const reviewer = (spawned: ReturnType<typeof fakeSpawn>, timeLimitMs?: number) => createClaudeReviewer({
  binary: { path: '/bin/claude', version: '2.1.353' }, env: (account) => ({ PATH: '/bin', ...(account ? { CLAUDE_CONFIG_DIR: `/accounts/${account}` } : {}) }),
  hidden: ['/office/secret', '/office/keys/'], spawn: spawned.start, ...(timeLimitMs ? { timeLimitMs } : {}),
});

describe('the arguments of a Claude pre-review', () => {
  const args = buildClaudeReviewArgs({ capUsd: 0.2, hidden: ['/office/secret', '/office/keys/'] });
  const after = (flag: string) => args[args.indexOf(flag) + 1] ?? '';

  it('Opus, in plan mode, printing one JSON result, never saved, under the cap', () => {
    assert.equal(args[0], '-p');
    assert.equal(after('--model'), 'opus');
    assert.equal(after('--permission-mode'), 'plan');
    assert.equal(after('--output-format'), 'json');
    assert.equal(after('--max-budget-usd'), '0.2');
    assert.ok(args.includes('--no-session-persistence'));
  });

  it('reads only: Read, Grep and Glob, every tool that writes, runs, reaches out or delegates denied, no MCP server, never --tools', () => {
    assert.equal(after('--allowedTools'), 'Read,Grep,Glob');
    const denied = after('--disallowedTools').split(',');
    for (const tool of ['Bash', 'Edit', 'Write', 'NotebookEdit', 'WebFetch', 'WebSearch', 'Task', 'Agent']) assert.ok(denied.includes(tool), tool);
    assert.ok(!denied.some((tool) => ['Read', 'Grep', 'Glob'].includes(tool)));
    assert.ok(args.includes('--strict-mcp-config'));
    assert.ok(!args.includes('--mcp-config'));
    assert.ok(!args.includes('--tools'));
  });

  it('keeps the sessions\' hidden files out of its reach', () => {
    const denied = after('--disallowedTools').split(',');
    assert.ok(denied.includes('Read(//office/secret)'));
    assert.ok(denied.includes('Read(//office/keys/**)'));
  });
});

describe('the result of a Claude pre-review', () => {
  it('its answer and what it cost', () => {
    assert.deepEqual(readClaudeReview(JSON.stringify({ type: 'result', subtype: 'success', is_error: false, result: '{"risk":"low"}', total_cost_usd: 0.07 }), 0.2), {
      t: 'end', ok: true, text: '{"risk":"low"}', files: [], denied: 0, cost: { amount: 0.07, currency: 'USD' },
    });
  });

  it('capped when the CLI stopped at its budget, or when the cost went past the cap', () => {
    assert.equal(readClaudeReview(JSON.stringify({ subtype: 'error_max_budget_usd', is_error: true, total_cost_usd: 0.21 }), 0.2).capped, true);
    assert.equal(readClaudeReview(JSON.stringify({ subtype: 'success', result: '{"risk":"low"}', total_cost_usd: 0.35 }), 0.2).capped, true);
    assert.equal(readClaudeReview(JSON.stringify({ subtype: 'success', result: '{"risk":"low"}', total_cost_usd: 0.15 }), 0.2).capped, undefined);
  });

  it('a failure when the output is no JSON', () => {
    assert.equal(readClaudeReview('Error: not logged in', 0.2).ok, false);
  });
});

describe('a Claude pre-review run', () => {
  it('runs in the session\'s folder on its account, its prompt on stdin, and ends with its answer and cost', async () => {
    const spawned = fakeSpawn();
    const run = reviewer(spawned).run({ cwd: '/work/app', kind: 'review', task: '', scope: { uncommitted: true }, prompt: 'the diff', maxCostUsd: 0.2, account: 'work' });
    const entry = spawned.spawned[0]!;
    assert.equal(entry.file, '/bin/claude');
    assert.equal(entry.options.cwd, '/work/app');
    assert.equal(entry.options.env?.CLAUDE_CONFIG_DIR, '/accounts/work');
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(entry.stdin, 'the diff');
    finish(entry, JSON.stringify({ subtype: 'success', result: '{"risk":"medium","points":[]}', total_cost_usd: 0.09 }));
    const end = await endOf(run.events);
    assert.equal(end.ok, true);
    assert.deepEqual(end.cost, { amount: 0.09, currency: 'USD' });
  });

  it('stops past its time limit', async () => {
    const spawned = fakeSpawn();
    const run = reviewer(spawned, 20).run({ cwd: '/work/app', kind: 'review', task: '', scope: { uncommitted: true }, prompt: 'x', maxCostUsd: 0.2 });
    const end = await endOf(run.events);
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /5 minutes/);
    assert.equal(spawned.spawned[0]?.options.env?.CLAUDE_CONFIG_DIR, undefined, 'the main account');
  });
});
