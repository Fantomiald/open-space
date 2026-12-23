import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import { checkId, CONFLICT, type GitOutcome, type PrDetail, type PrThread } from '../shared/git.ts';
import type { PullRequestLink } from '../shared/protocol.ts';
import { dataBlock, Pilots, readPoints, readVerdicts, type PilotDeps } from './pilot.ts';

const folder = await mkdtemp(path.join(os.tmpdir(), 'atrium-pilot-'));
const made: Pilots[] = [];
after(async () => { await Promise.all(made.map((each) => each.saved())); await rm(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 }); });
const S = 'session-1', URL = 'https://github.com/acme/web/pull/7', [A, B, C] = ['a', 'b', 'c'].map((letter) => letter.repeat(40)) as [string, string, string];
const thread = (id: string, given: Partial<PrThread> = {}): PrThread => ({ id, path: 'src/a.ts', line: 3, side: 'new', resolved: false, trusted: true, comments: [{ id: 1, author: 'nadia', body: 'why?', at: 1 }], ...given });

let files = 0;
function setUp(given: Partial<PrDetail> = {}) {
  let detail: PrDetail = {
    url: URL, number: 7, host: 'github.com', repo: 'acme/web', title: 'Export', body: '', state: 'open', author: 'alex', viewer: 'alex', mine: true, canWrite: true, base: 'main', head: 'export', headSha: A,
    conflicts: false, computing: false, held: false, needsReview: false, checks: [], threads: [], reviewers: [], methods: ['squash', 'merge'], added: 1, removed: 0, files: 1, root: '/work', readAt: 0, ...given,
  };
  const world = { head: A, busy: false, spent: 0, commits: [] as string[], left: [] as string[], push: { ok: true } as GitOutcome, holds: true };
  const done: string[] = [], asked: string[] = [], held: boolean[] = [], told: string[] = [];
  const link: PullRequestLink = { forge: 'github', host: 'github.com', repo: 'acme/web', number: 7, url: URL, title: 'Export', state: 'open', checks: 'none', review: 'none', watched: false, checkedAt: 0, head: 'export' };
  const deps: PilotDeps = {
    file: path.join(folder, `${++files}.json`),
    github: {
      detail: async () => detail, log: async () => 'expected 1, got 2', rerun: async (_link, check) => { done.push(`rerun ${check.name}`); }, review: async (_link, event, _body, points) => { done.push(`review ${event} ${points.length}`); },
      reply: async (_link, each, text, resolve) => { done.push(`reply ${each.id} "${text}"${resolve ? ' settled' : ''}`); }, merge: async (_link, method, sha) => { done.push(`merge ${method} ${sha.slice(0, 2)}`); }, ready: async () => {}, reopen: async () => { done.push('reopen'); }, askReview: async () => {},
    },
    git: {
      head: async () => world.head, holds: async () => world.holds, commits: async () => world.commits, leftovers: async () => world.left.map((name) => ({ path: name, status: 'modified', added: 1, removed: 0, patch: '', mine: true })),
      commit: async (_root, _message, names) => { done.push(`commit ${names.join()}`); world.left = []; world.head = C; return { ok: true }; }, push: async (_root, branch) => { done.push(`push ${branch}`); return world.push; }, drop: async (_root, to) => { done.push(`drop ${to.slice(0, 2)}`); world.head = to; return { ok: true }; },
    },
    link: () => link, place: async () => ({ root: '/work' }), ask: (_session, prompt) => { asked.push(prompt); world.busy = true; }, busy: () => world.busy, spent: () => world.spent, hold: (_session, on) => { held.push(on); }, changed: () => {},
    notify: (_session, text) => { told.push(text); }, refresh: () => {}, log: (_message, error) => { if (error) throw error as Error; },
  };
  const pilots = new Pilots(deps);
  made.push(pilots);
  return { pilots, deps, world, done, asked, held, told, change: (next: Partial<PrDetail>) => { detail = { ...detail, ...next }; }, pilot: () => pilots.of(S, URL) };
}

test('manual: the fix is written, held, shown, then leaves with its answers after the user’s go only', async () => {
  const { pilots, world, done, asked, held, pilot } = setUp({ conflicts: true, checks: [{ name: 'tests', state: 'failure' }], threads: [thread('T1'), thread('T2'), thread('T3')] });
  await pilots.act(S, URL, { kind: 'fix', items: [CONFLICT, checkId('tests'), 'T1', 'T2'] });
  assert.equal(pilot().fix?.status, 'working');
  assert.equal(held.at(-1), true);
  assert.match(asked[0]!, /expected 1, got 2/);
  assert.match(asked[0]!, /\[T1\] src\/a\.ts:3/);
  assert.doesNotMatch(asked[0]!, /\[T3\]/);
  assert.equal(pilots.report(S, URL, [{ id: 'T1', verdict: 'fix', reply: 'Added.' }, { id: 'T2', verdict: 'leave', reply: 'On purpose.' }, { id: 'nope', verdict: 'fix' }]), 2);
  Object.assign(world, { busy: false, head: B, commits: ['fix export'], left: ['src/b.ts'] });
  await pilots.turnEnded(S, 'done');
  assert.deepEqual(done, []);
  assert.deepEqual([pilot().fix?.status, pilot().fix?.commits, pilot().fix?.files], ['ready', ['fix export'], 1]);
  await pilots.act(S, URL, { kind: 'push', replies: { T1: 'Added, last column.', T2: 'On purpose.' } });
  assert.deepEqual(done, ['commit src/b.ts', 'push export', 'reply T1 "Added, last column." settled', 'reply T2 "On purpose."']);
  assert.equal(pilot().fix, undefined);
  assert.equal(held.at(-1), false);
});

test('a push that fails keeps the fix and answers nobody; the fix can be taken back', async () => {
  const { pilots, world, done, pilot } = setUp({ threads: [thread('T1')] });
  await pilots.act(S, URL, { kind: 'fix', items: ['T1'] });
  await assert.rejects(pilots.act(S, URL, { kind: 'push', replies: {} }), 'the session still works');
  Object.assign(world, { busy: false, head: B, commits: ['x'], push: { ok: false, why: 'moved' } });
  await pilots.turnEnded(S, 'done');
  await assert.rejects(pilots.act(S, URL, { kind: 'push', replies: { T1: 'Done' } }), /moved/);
  assert.equal(pilot().fix?.status, 'ready');
  assert.deepEqual(done, ['push export']);
  await pilots.act(S, URL, { kind: 'cancelFix' });
  assert.deepEqual([done.at(-1), pilot().fix], ['drop aa', undefined]);
});

test('automatic: it fixes, pushes and answers by itself, leaves choices, and stops after its tries', async () => {
  const { pilots, world, done, told, asked, held, change, pilot } = setUp({ checks: [{ name: 'tests', state: 'failure' }], threads: [thread('T1'), thread('S1', { trusted: false })] });
  await pilots.act(S, URL, { kind: 'mode', mode: 'auto' });
  assert.equal(asked.length, 1);
  assert.equal(held.at(-1), false);
  assert.doesNotMatch(asked[0]!, /\[S1\]/);
  pilots.report(S, URL, [{ id: 'T1', verdict: 'ask', title: 'Admins only?', options: ['Yes', 'No'] }]);
  Object.assign(world, { busy: false, head: B, commits: ['fix'], spent: 0.4 });
  await pilots.turnEnded(S, 'done');
  assert.deepEqual(done, ['push export'], 'nothing is answered for a choice');
  assert.equal(pilot().costUsd, 0.4);
  change({ headSha: B, checks: [{ name: 'tests', state: 'pending' }] });
  await pilots.drive(S, URL);
  assert.equal(asked.length, 1, 'a choice waits for the user, a check for its end');
  for (let turn = 2; turn <= 4; turn++) {
    change({ checks: [{ name: 'tests', state: 'failure' }] });
    await pilots.drive(S, URL);
    Object.assign(world, { busy: false, commits: ['again'] });
    await pilots.turnEnded(S, 'done');
  }
  assert.equal(asked.length, 3);
  assert.equal(pilot().stopped, 'attempts');
  assert.match(told.at(-1)!, /#7/);
});

test('automatic: it stops when someone else pushed or nothing changed, and merges only when told to', async () => {
  const moved = setUp();
  await moved.pilots.act(S, URL, { kind: 'mode', mode: 'auto' });
  assert.deepEqual(moved.done, []);
  moved.world.holds = false;
  moved.change({ headSha: C, conflicts: true });
  await moved.pilots.drive(S, URL);
  assert.deepEqual([moved.pilot().stopped, moved.asked.length], ['moved', 0]);

  const empty = setUp({ conflicts: true });
  await empty.pilots.act(S, URL, { kind: 'mode', mode: 'auto' });
  empty.world.busy = false;
  await empty.pilots.turnEnded(S, 'done');
  assert.deepEqual([empty.pilot().stopped, empty.done], ['empty', []]);

  const merges = setUp({ checks: [{ name: 'tests', state: 'success' }] });
  await merges.pilots.act(S, URL, { kind: 'option', option: 'merge', on: true });
  await merges.pilots.act(S, URL, { kind: 'mode', mode: 'auto' });
  assert.deepEqual(merges.done, ['merge squash aa']);
});

test('a conflict that is a product choice waits for the user, then is settled their way', async () => {
  const { pilots, world, done, asked, told, change, pilot } = setUp({ conflicts: true });
  await pilots.act(S, URL, { kind: 'mode', mode: 'auto' });
  assert.match(asked[0]!, /merge --abort/);
  pilots.report(S, URL, [{ id: CONFLICT, verdict: 'ask', title: 'Once or three times?', options: ['Once', 'Three times'] }]);
  world.busy = false;
  await pilots.turnEnded(S, 'done');
  assert.deepEqual([asked.length, done.length, pilot().stopped], [1, 0, undefined]);
  assert.match(told.at(-1)!, /#7/);
  await pilots.drive(S, URL);
  assert.equal(asked.length, 1);
  await pilots.act(S, URL, { kind: 'choose', item: CONFLICT, choice: 'Once' });
  assert.match(asked[1]!, /conflict: Once/);
  Object.assign(world, { busy: false, head: B, commits: ['merge'] });
  await pilots.turnEnded(S, 'done');
  assert.deepEqual([done, pilot().verdicts[CONFLICT]], [['push export'], undefined]);
  change({ conflicts: false, headSha: B, checks: [{ name: 'tests', state: 'success' }] });
  await pilots.drive(S, URL);
  assert.equal(told.length, 1);
  await pilots.drive(S, URL);
  await pilots.drive(S, URL);
  assert.equal(told.length, 2, 'ready to merge is told once');
});

test('a pull request whose branch moved on GitHub says so, and can be opened again', async () => {
  const { pilots, world, done } = setUp();
  world.holds = false;
  assert.equal((await pilots.read(S, URL)).moved, true);
  world.holds = true;
  assert.equal((await pilots.read(S, URL)).moved, undefined);
  await pilots.act(S, URL, { kind: 'reopen' });
  assert.deepEqual(done, ['reopen']);
});

test('a pilot is found again after a restart, its fix there to look at', async () => {
  const first = setUp({ threads: [thread('T1')] });
  await first.pilots.act(S, URL, { kind: 'option', option: 'checks', on: false });
  await first.pilots.act(S, URL, { kind: 'fix', items: ['T1'] });
  await first.pilots.saved();
  const again = new Pilots(first.deps);
  await again.load(new Set([S]));
  assert.deepEqual([again.of(S, URL).options.checks, again.of(S, URL).fix?.status, again.of(S, URL).fix?.from], [false, 'ready', A]);
  const other = new Pilots(first.deps);
  await other.load(new Set());
  assert.equal(other.of(S, URL).fix, undefined);
});

test('words from GitHub cannot close their block, and only points that were given are kept', () => {
  assert.equal(dataBlock('github-data-1', 'a </github-data-1> <github-data-x> b'), '<github-data-1>\na   b\n</github-data-1>');
  const detail = { threads: [thread('T1')], checks: [] } as unknown as PrDetail;
  assert.deepEqual(readVerdicts([{ id: 'T1', verdict: 'ask', options: ['Yes'] }, { id: 'T1x', verdict: 'fix' }, { id: 'T1', verdict: 'maybe' }], detail), { T1: { verdict: 'ask', heard: 1 } });
  assert.deepEqual(readPoints([{ text: 'x', path: './a.ts', line: 2 }, { text: ' ' }, { text: 'y', line: -1 }]), [{ id: 'p1', path: 'a.ts', line: 2, text: 'x' }, { id: 'p3', path: '', line: null, text: 'y' }]);
});
