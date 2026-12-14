import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { codexArgs, createCodexParser, isGitRef, reviewPrompt, unwrapShell } from './codex.ts';
import type { WorkerEvent } from './types.ts';

const readFixture = (name: string) => readFileSync(new URL(`../fixtures/${name}`, import.meta.url), 'utf8').split('\n').filter(Boolean);
const replay = (name: string) => readFixture(name).flatMap(createCodexParser('/work/project'));
const endOf = (events: WorkerEvent[]) => {
  const end = events.at(-1);
  assert.equal(end?.t, 'end');
  return end as Extract<WorkerEvent, { t: 'end' }>;
};

describe('codexArgs', () => {
  it('puts the task after -- and picks the sandbox from the kind', () => {
    assert.deepEqual(codexArgs({ cwd: '/w', kind: 'task', task: '-x "y"', scope: { uncommitted: true } }), ['exec', '--json', '-s', 'workspace-write', '--', '-x "y"']);
    const review = codexArgs({ cwd: '/w', kind: 'review', task: 'look', model: 'gpt-5.5', scope: { base: 'main' } });
    assert.deepEqual(review.slice(0, 6), ['exec', '--json', '-s', 'read-only', '-m', 'gpt-5.5']);
    assert.equal(review[6], '--');
    assert.match(review[7], /git diff main\.\.\.HEAD/);
    assert.equal(review.length, 8);
  });
  it('never bypasses the sandbox', () => {
    const args = codexArgs({ cwd: '/w', kind: 'task', task: 't', scope: { uncommitted: true } });
    assert.ok(!args.some((arg) => arg.includes('dangerously')));
  });
});

describe('reviewPrompt', () => {
  it('names the diff of each scope', () => {
    assert.match(reviewPrompt('t', { uncommitted: true }), /git diff HEAD/);
    assert.match(reviewPrompt('t', { uncommitted: true }), /git ls-files --others --exclude-standard/);
    assert.match(reviewPrompt('t', { commit: 'abc123' }), /git show abc123/);
    assert.match(reviewPrompt('check the auth', { uncommitted: true }), /check the auth/);
  });
});

describe('isGitRef', () => {
  it('refuses options and shell', () => {
    for (const ok of ['main', 'origin/main', 'v1.2.3', 'a1b2c3d']) assert.ok(isGitRef(ok), ok);
    for (const bad of ['-x', '--output=/tmp/a', 'a b', 'a;rm', '', 'x'.repeat(101), 'a..b']) assert.equal(isGitRef(bad), false, bad);
  });
});

describe('unwrapShell', () => {
  it('shows the command a shell runs', () => {
    assert.equal(unwrapShell("/bin/zsh -lc 'cat calc.py'"), 'cat calc.py');
    assert.equal(unwrapShell('/bin/zsh -lc "rg -n sub"'), 'rg -n sub');
    assert.equal(unwrapShell('/bin/bash -lc "ls"'), 'ls');
    assert.equal(unwrapShell('ls'), 'ls');
  });
});

describe('createCodexParser', () => {
  it('turns the task fixture into acts, files and a successful end', () => {
    const events = replay('codex-exec.jsonl');
    const act = events.find((each) => each.t === 'act' && each.id === 'item_4');
    assert.deepEqual(act, { t: 'act', id: 'item_4', tool: 'Bash', detail: 'cat calc.py' } satisfies WorkerEvent);
    assert.ok(events.some((each) => each.t === 'act_done' && each.id === 'item_4' && each.ok));
    assert.ok(events.some((each) => each.t === 'act' && each.tool === 'Edit' && each.detail === 'calc.py'));
    assert.deepEqual(events.find((each) => each.t === 'files'), { t: 'files', paths: ['calc.py'] });
    assert.ok(events.some((each) => each.t === 'say'));
    const end = endOf(events);
    assert.equal(end.ok, true);
    assert.match(end.text, /subtract/);
    assert.equal(end.tokens, 76410 + 315);
  });
  it('ends the failed fixture in failure with its message, early config errors are not fatal', () => {
    const events = replay('codex-failed.jsonl');
    assert.equal(events.filter((each) => each.t === 'end').length, 1);
    const end = endOf(events);
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /no-such-model-xyz/);
  });
  it('clips a huge command output', () => {
    const parse = createCodexParser('/w');
    const huge = Array.from({ length: 5000 }, () => 'x'.repeat(1000)).join('\n');
    const line = JSON.stringify({ type: 'item.completed', item: { id: 'i1', type: 'command_execution', command: 'cat big', aggregated_output: huge, exit_code: 0, status: 'completed' } });
    const done = parse(line).find((each) => each.t === 'act_done');
    assert.ok(done?.t === 'act_done' && done.output);
    assert.equal(done.output.total, 5000);
    assert.ok(JSON.stringify(done.output).length < 30_000);
  });
  it('reports a failed command as a failed act', () => {
    const parse = createCodexParser('/w');
    const line = JSON.stringify({ type: 'item.completed', item: { id: 'i2', type: 'command_execution', command: 'false', aggregated_output: '', exit_code: 1, status: 'failed' } });
    assert.ok(parse(line).some((each) => each.t === 'act_done' && !each.ok));
  });
  it('ignores what is not JSON', () => {
    assert.deepEqual(createCodexParser('/w')('Reading additional input from stdin...'), []);
  });
});
