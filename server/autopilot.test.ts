import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { after, test } from 'node:test';
import type { GitAction, GitOutcome, GitRepo, GitState, PilotOptions } from '../shared/git.ts';
import type { SessionInfo } from '../shared/protocol.ts';
import { Autopilot, type AutopilotDeps } from './autopilot.ts';

const folder = await mkdtemp(path.join(os.tmpdir(), 'atrium-autopilot-'));
const made: Autopilot[] = [];
after(async () => { await Promise.all(made.map((each) => each.saved())); await rm(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 }); });
const S = 'session-1', ROOT = '/work', URL = 'https://github.com/acme/web/pull/7';
const file = (name: string, mine = true) => ({ path: name, status: 'modified' as const, added: 1, removed: 0, patch: '', mine });

let files = 0;
function setUp(given: Partial<GitRepo> = {}) {
  const repo: GitRepo = { root: ROOT, name: 'work', branch: 'main', base: 'main', onBase: true, behind: 0, unpushed: 0, published: false, remote: { host: 'github.com', repo: 'acme/web' }, files: [file('a.ts'), file('b.ts', false)], more: 0, commits: [], ...given };
  const state: GitState = { repos: [repo], outside: [], points: [], reviewing: false };
  const world = { busy: false, spent: 0, refuse: '', push: '', found: 0, auto: false };
  const session = { id: S, name: 'Alex', title: 'Export' } as SessionInfo;
  const done: string[] = [], told: string[] = [], landed: PilotOptions[] = [];
  const act = async (_session: string, action: GitAction): Promise<GitOutcome> => {
    switch (action.kind) {
      case 'suggest': return action.for === 'commit' ? { ok: true, text: 'Export invoices' } : { ok: true, title: 'Export invoices', text: 'Why.' };
      case 'commit':
        if (world.refuse) { done.push('refused'); return { ok: false, why: world.refuse, refused: 'commit' }; }
        done.push(`commit ${action.files.join()}${action.branch ? ` on ${action.branch}` : ''}`);
        Object.assign(repo, { files: repo.files.filter((each) => !action.files.includes(each.path)), commits: [{ sha: 'a', subject: action.message, author: '', at: 0, pushed: true }], ...(action.branch ? { branch: action.branch, onBase: false } : {}) });
        return world.push ? { ok: false, why: world.push, refused: 'push' } : { ok: true };
      case 'review': done.push(`review by ${action.by ?? 'itself'}`); world.busy = true; state.reviewing = true; return { ok: true };
      case 'fixPoints': case 'repair': done.push(action.kind); world.busy = true; return { ok: true };
      case 'open': done.push(`open ${action.title}`); return { ok: true, url: URL };
      default: done.push(action.kind); return { ok: true };
    }
  };
  const deps: AutopilotDeps = {
    file: path.join(folder, `${++files}.json`), state: async () => state, act, session: () => session, busy: () => world.busy, spent: () => world.spent, reviewer: () => 'codex', reviews: () => true,
    pilots: { isAuto: () => world.auto, of: () => ({}), engage: async (_session, _url, options) => { landed.push(options); }, halt: (_session, _url, why) => { done.push(`halt ${why}`); } },
    notify: (_session, text) => { told.push(text); }, stale: () => {}, log: (_message, error) => { if (error) throw error as Error; },
  };
  const autopilot = new Autopilot(deps);
  made.push(autopilot);
  const turn = async (how: 'done' | 'interrupted' = 'done') => { world.busy = false; state.reviewing = false; await autopilot.turnEnded(S, how); };
  const start = async () => { autopilot.fly(S, ROOT, true); await autopilot.drive(S, ROOT); await new Promise((resolve) => setTimeout(resolve, 5)); };
  return { autopilot, deps, repo, state, world, session, done, told, landed, turn, start };
}

test('from files on the base to an open pull request: its branch, its review, the fix, then its pilot', async () => {
  const { autopilot, repo, state, done, landed, turn, start } = setUp();
  await start();
  assert.deepEqual(done, ['commit a.ts on export-invoices', 'review by codex']);
  assert.equal(autopilot.of(S, ROOT)?.step, 'review');
  state.points = [{ id: 'p1', path: 'a.ts', line: 1, text: 'Rounded twice' }];
  await turn();
  assert.equal(done.at(-1), 'fixPoints');
  state.points = [];
  Object.assign(repo, { reviewed: 'fixed', files: [file('a.ts')] });
  await turn();
  assert.deepEqual(done.slice(3), ['commit a.ts', 'open Export invoices']);
  assert.deepEqual([landed.length, landed[0]?.merge, autopilot.of(S, ROOT)], [1, false, undefined]);
});

test('nothing leaves while the session works, nor after a turn the user cut short', async () => {
  const { world, done, turn, start, autopilot } = setUp();
  world.busy = true;
  await start();
  assert.deepEqual(done, []);
  await turn('interrupted');
  await autopilot.poll();
  assert.deepEqual(done, []);
  await turn();
  assert.equal(done[0], 'commit a.ts on export-invoices');
});

test('a commit the repository refuses is repaired three times, then it stops and says so', async () => {
  const { world, done, told, turn, start, autopilot } = setUp({ branch: 'export', onBase: false });
  world.refuse = 'lint: unused variable';
  await start();
  for (let turns = 0; turns < 3; turns++) await turn();
  assert.deepEqual(done, ['refused', 'repair', 'refused', 'repair', 'refused', 'repair', 'refused']);
  assert.equal(autopilot.of(S, ROOT)?.stopped, 'attempts');
  assert.equal(told.length, 1);
});

test('a push refused stops it: another’s commits are never written over', async () => {
  const { world, start, autopilot } = setUp({ branch: 'export', onBase: false });
  world.push = 'someone pushed';
  await start();
  assert.deepEqual([autopilot.of(S, ROOT)?.stopped, autopilot.of(S, ROOT)?.problem], ['failed', 'someone pushed']);
});

test('without the review, it opens the pull request at once; without work, it waits', async () => {
  const quick = setUp({ branch: 'export', onBase: false });
  quick.autopilot.choose(S, ROOT, 'review', false);
  await quick.start();
  assert.deepEqual(quick.done, ['commit a.ts', 'open Export invoices']);
  const idle = setUp({ files: [file('b.ts', false)] });
  await idle.start();
  assert.deepEqual([idle.done, idle.autopilot.of(S, ROOT)?.stopped], [[], undefined]);
});

test('on a pull request its pilot drives, what the session writes next is sent too; never by hand', async () => {
  const { world, session, done, turn } = setUp({ branch: 'export', onBase: false });
  session.pullRequests = [{ forge: 'github', host: 'github.com', repo: 'acme/web', number: 7, url: URL, title: '', state: 'open', head: 'export', checks: 'none', review: 'none', watched: false, checkedAt: 0 }];
  await turn();
  assert.deepEqual(done, []);
  world.auto = true;
  await turn();
  assert.deepEqual(done, ['commit a.ts']);
});

test('it is found again after a restart', async () => {
  const { autopilot, deps, world, start } = setUp();
  world.busy = true;
  await start();
  await autopilot.saved();
  const again = new Autopilot(deps);
  await again.load(new Set([S]));
  assert.equal(again.of(S, ROOT)?.options.review, true);
});
