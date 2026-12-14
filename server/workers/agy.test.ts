import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { AGY_DIFF_MAX, agyArgs, agyReviewPrompt, createAgyParser } from './agy.ts';
import type { WorkerEvent } from './types.ts';

const readFixture = (name: string) => readFileSync(new URL(`../fixtures/${name}`, import.meta.url), 'utf8').split('\n').filter(Boolean);
const replay = (name: string) => readFixture(name).flatMap(createAgyParser('/work/project'));
const endOf = (events: WorkerEvent[]) => {
  const end = events.at(-1);
  assert.equal(end?.t, 'end');
  return end as Extract<WorkerEvent, { t: 'end' }>;
};

describe('agyArgs', () => {
  it('uses accept-edits for a task, plan for a review, and never skips permissions', () => {
    assert.deepEqual(agyArgs({ cwd: '/w', kind: 'task', task: 'do it', scope: { uncommitted: true } }), ['-p', 'do it', '--output-format', 'stream-json', '--mode', 'accept-edits']);
    const review = agyArgs({ cwd: '/w', kind: 'review', task: 'look', model: 'gemini-4-neon-high', scope: { uncommitted: true }, diff: 'DIFF-BODY' });
    assert.deepEqual(review.slice(2), ['--output-format', 'stream-json', '--mode', 'plan', '--model', 'gemini-4-neon-high']);
    assert.match(review[1], /DIFF-BODY/);
    assert.ok(!review.some((arg) => arg.includes('dangerously')));
  });
  it('does not let a task starting with a dash pass for an option', () => {
    assert.equal(agyArgs({ cwd: '/w', kind: 'task', task: '--help me', scope: { uncommitted: true } })[1], ' --help me');
  });
});

describe('agyReviewPrompt', () => {
  it('puts the diff in and says what the review covers', () => {
    const prompt = agyReviewPrompt('check it', { base: 'main' }, 'diff --git a b');
    assert.match(prompt, /```diff\ndiff --git a b\n```/);
    assert.match(prompt, /main/);
    assert.match(prompt, /check it/);
  });
  it('cuts a huge diff and says so', () => {
    const cut = agyReviewPrompt('t', { uncommitted: true }, 'x'.repeat(AGY_DIFF_MAX + 10));
    assert.ok(cut.length < AGY_DIFF_MAX + 2_000);
    assert.match(cut, /cut|coupé/i);
    assert.match(cut, new RegExp(String(AGY_DIFF_MAX + 10)));
  });
});

describe('createAgyParser', () => {
  it('turns tool steps into acts, edits into files, and counts denied commands', () => {
    const events = replay('agy-print.jsonl');
    assert.deepEqual(events[0], { t: 'act', id: '2', tool: 'Read', detail: 'calc.py' });
    assert.ok(events.some((event) => event.t === 'act' && event.tool === 'Edit' && event.detail === 'calc.py'));
    const command = events.find((event) => event.t === 'act' && event.tool === 'Bash');
    assert.deepEqual(command, { t: 'act', id: '6', tool: 'Bash', detail: "python3 -c 'import calc; print(calc.subtract(5,2))'" });
    const refused = events.find((event) => event.t === 'act_done' && event.id === '6');
    assert.ok(refused?.t === 'act_done' && refused.ok === false && /denied/.test(refused.output?.lines.join('\n') ?? ''));
    assert.deepEqual(events.find((event) => event.t === 'files'), { t: 'files', paths: ['calc.py'] });
    assert.deepEqual(events.find((event) => event.t === 'denied'), { t: 'denied', count: 1 });
    const end = endOf(events);
    assert.equal(end.ok, true);
    assert.equal(end.tokens, 14587 + 344 + 103);
  });
  it('gathers streamed text into one message, takes the response as the report, and ignores edits outside the folder', () => {
    const events = replay('agy-plan.jsonl');
    const says = events.filter((event) => event.t === 'say');
    assert.equal(says.length, 1);
    assert.ok(says[0].t === 'say' && says[0].text.startsWith('[calc.py](file:///work/project/calc.py) defines two'));
    const end = endOf(events);
    assert.ok(end.ok && /add/.test(end.text));
    assert.equal(events.find((event) => event.t === 'files'), undefined);
    assert.equal(events.find((event) => event.t === 'denied'), undefined);
  });
  it('ends a failed run with its error', () => {
    const end = endOf(replay('agy-failed.jsonl'));
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /model/);
  });
  it('ignores lines that are not JSON', () => {
    assert.deepEqual(createAgyParser('/w')('jetski: no output produced'), []);
  });
});
