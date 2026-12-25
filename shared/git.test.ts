import assert from 'node:assert/strict';
import { test } from 'node:test';
import { autoItems, boardOf, branchFrom, checkId, checksState, CONFLICT, DEFAULT_PILOT_OPTIONS, fixable, newPilot, stageOf, tickedFirst, type PrDetail, type PrThread } from './git.ts';

const thread = (id: string, given: Partial<PrThread> = {}): PrThread => ({ id, path: 'src/a.ts', line: 3, side: 'new', resolved: false, trusted: true, comments: [{ id: 1, author: 'nadia', body: 'why?', at: 1 }], ...given });
const detail = (given: Partial<PrDetail> = {}): PrDetail => ({
  url: 'https://github.com/acme/web/pull/7', number: 7, host: 'github.com', repo: 'acme/web', title: 'Export', body: '', state: 'open', author: 'alex', viewer: 'alex', mine: true, canWrite: true,
  base: 'main', head: 'export', headSha: 'a'.repeat(40), conflicts: false, computing: false, held: false, needsReview: false, checks: [], threads: [], reviewers: [], methods: ['squash'], added: 1, removed: 0, files: 1, root: '/w', readAt: 0, ...given,
});

test('every point goes to one group: decide, blocking, elsewhere, fix, leave, settled, or not sorted yet', () => {
  const pilot = { ...newPilot(), verdicts: { ask: { verdict: 'ask' as const, heard: 1 }, chosen: { verdict: 'ask' as const, heard: 1 }, fix: { verdict: 'fix' as const, heard: 1 }, leave: { verdict: 'leave' as const, heard: 1 }, old: { verdict: 'leave' as const, heard: 1 } }, choices: { chosen: 'Yes' } };
  const more = [{ id: 1, author: 'nadia', body: 'a', at: 1 }, { id: 2, author: 'nadia', body: 'b', at: 2 }];
  const board = boardOf(detail({
    conflicts: true, checks: [{ name: 'tests', state: 'failure' }, { name: 'e2e', state: 'failure', redOnBase: true }, { name: 'lint', state: 'success' }],
    threads: [thread('ask'), thread('chosen'), thread('fix'), thread('leave'), thread('old', { comments: more }), thread('new'), thread('done', { resolved: true }), thread('told', { comments: [more[0]!, { id: 3, author: 'alex', body: 'ok', at: 3 }] })],
  }), pilot);
  const ids = Object.fromEntries(Object.entries(board).map(([group, points]) => [group, (points as { id: string }[]).map((point) => point.id)]));
  assert.deepEqual(ids, { ask: ['ask'], blocks: [CONFLICT, checkId('tests')], elsewhere: [checkId('e2e')], fix: ['chosen', 'fix'], unsorted: ['old', 'new'], leave: ['leave'], done: ['done', 'told'] });
  assert.equal(fixable(board).length, 6);
});

test('the stage says the most pressing thing', () => {
  const at = (given: Partial<PrDetail>, pilot = newPilot()) => stageOf(detail(given), pilot);
  assert.equal(at({}), 'mergeable');
  assert.equal(at({ state: 'merged', conflicts: true }), 'merged');
  assert.equal(at({ conflicts: true }), 'broken');
  assert.equal(at({ checks: [{ name: 'e2e', state: 'failure', redOnBase: true }] }), 'mergeable');
  assert.equal(at({ checks: [{ name: 'tests', state: 'pending' }] }), 'checking');
  assert.equal(at({ needsReview: true }), 'waiting');
  assert.equal(at({ reviewers: [{ login: 'nadia', state: 'changes_requested' }] }), 'waiting');
  assert.equal(at({ threads: [thread('x')] }), 'comments');
  assert.equal(at({ conflicts: true }, { ...newPilot(), fix: { status: 'ready', items: [CONFLICT], from: 'b'.repeat(40), at: 0, replies: {} } }), 'ready');
});

test('the automatic mode leaves out strangers, what its options turn off, and checks while some still run', () => {
  const given = detail({ conflicts: true, checks: [{ name: 'tests', state: 'failure' }], threads: [thread('team'), thread('stranger', { trusted: false })] });
  const board = boardOf(given, newPilot());
  assert.deepEqual(autoItems(board, DEFAULT_PILOT_OPTIONS, given.checks), [CONFLICT, checkId('tests'), 'team']);
  assert.deepEqual(autoItems(board, { ...DEFAULT_PILOT_OPTIONS, comments: false, conflicts: false }, given.checks), [checkId('tests')]);
  assert.deepEqual(autoItems(board, DEFAULT_PILOT_OPTIONS, [...given.checks, { name: 'build', state: 'pending' }]), [CONFLICT, 'team']);
  assert.deepEqual(tickedFirst(fixable(board)), [CONFLICT, checkId('tests'), 'team']);
});

test('checks together, and a branch named after a message', () => {
  assert.equal(checksState([]), 'none');
  assert.equal(checksState([{ name: 'a', state: 'skipped' }]), 'success');
  assert.equal(checksState([{ name: 'a', state: 'success' }, { name: 'b', state: 'pending' }]), 'pending');
  assert.equal(branchFrom('APP-85 exporter les factures en CSV, à la fin\n\nbody'), 'APP-85-exporter-les-factures-en-csv-a');
  assert.equal(branchFrom('✨'), 'work');
});
