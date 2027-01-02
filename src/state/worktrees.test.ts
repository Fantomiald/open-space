import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { BranchRow, BranchStatus, FolderRepo, QueueStage, SessionInfo, SessionState, WorktreeInfo } from '../../shared/protocol.ts';
import { asksBeforeSwitchingOff, branchCard, branchLines, branchPreview, branchSignature, canQueue, checkedByDefault, keyOf, loss, occupants, queueOf, queueStage, shownFolder, startsIsolated } from './worktrees.ts';

const session = (id: string, state: SessionState, extra: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, cwd: '/work/garden', model: '', activeModel: '', permissionMode: 'auto', state, stateSince: 1000, createdAt: 0, turns: 1, permissions: [],
  subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 5, ...extra,
});
const repo: FolderRepo = { root: '/work/garden', sub: '', branch: 'main', branches: ['main'], dirty: 0, merged: 0 };
const status = (extra: Partial<BranchStatus> = {}): BranchStatus => ({ ahead: 0, behind: 0, files: 0, dirty: 0, head: 'abc', ...extra });
const worktree = (extra: Partial<WorktreeInfo> = {}): WorktreeInfo => ({
  branch: 'os/lina-pay', base: 'main', root: '/work/garden/.claude/worktrees/os-lina-pay', mainRoot: '/work/garden', home: '/work/garden', ...extra,
});
const row = (branch: string, extra: Partial<BranchRow> = {}): BranchRow => ({ branch, folder: null, base: 'main', head: 'a'.repeat(40), at: 1, ahead: 0, dirty: 0, merged: true, claude: false, ...extra });

describe('isolating a new session', () => {
  it('counts the sessions of the main checkout, resting ones included, not the isolated ones nor those elsewhere', () => {
    const list = [
      session('Hugo', 'work', { cwd: '/work/garden/mobile', stateSince: 3 }), session('Zoe', 'wait', { resting: true, stateSince: 5 }),
      session('Lina', 'wait', { cwd: worktree().root, worktree: worktree() }), session('Tom', 'work', { cwd: '/work/garden-web' }),
    ];
    assert.deepEqual(occupants(list, repo).map((one) => one.name), ['Zoe', 'Hugo']);
    assert.deepEqual(occupants(list, repo, 'Zoe').map((one) => one.name), ['Hugo']);
  });

  it('starts it apart when the folder is taken, always when asked, and never when told so', () => {
    assert.equal(startsIsolated('busy', repo, 0), false);
    assert.equal(startsIsolated('busy', repo, 1), true);
    assert.equal(startsIsolated('always', repo, 0), true);
    assert.equal(startsIsolated('never', repo, 2), false);
    assert.equal(startsIsolated('busy', null, 2), false);
    assert.equal(startsIsolated('always', { ...repo, branch: '' }, 2), false, 'a detached checkout has no base');
  });

  it('shows the branch the server will name', () => {
    assert.equal(branchPreview('Lina', 'Ajoute Apple Pay au checkout'), 'os/apple-pay-checkout');
    assert.equal(branchPreview('Zoé', ''), 'os/zoe');
  });
});

describe("an isolated session's card", () => {
  it('shows ready when it waits and its branch has news, unless put off for this state of the branch', () => {
    const ready = session('Lina', 'wait', { worktree: worktree({ status: status({ ahead: 2, files: 3 }) }) });
    assert.deepEqual(branchCard(ready, undefined), { kind: 'ready', status: status({ ahead: 2, files: 3 }) });
    assert.equal(branchCard(ready, branchSignature(status({ ahead: 2, files: 3 }))), null);
    assert.ok(branchCard(ready, branchSignature(status({ ahead: 1 }))), 'a change brings it back');
    assert.equal(branchCard({ ...ready, state: 'work' }, undefined), null);
    assert.equal(branchCard(session('Lina', 'wait', { worktree: worktree({ status: status() }) }), undefined), null, 'nothing new');
    assert.equal(branchCard(session('Lina', 'wait'), undefined), null);
  });

  it('shows the failure of a merge, and nothing while it merges', () => {
    assert.deepEqual(branchCard(session('Lina', 'wait', { worktree: worktree({ merge: { step: 'failed', problem: { kind: 'behind' } } }) }), undefined), { kind: 'failed' });
    assert.equal(branchCard(session('Lina', 'wait', { worktree: worktree({ status: status({ ahead: 1 }), merge: { step: 'asked', retried: false } }) }), undefined), null);
  });

  it('stays in the queue at every stage, while it works too, and whatever was put off', () => {
    const queued = (stage: QueueStage, state: SessionState = 'wait') => session('Lina', state, { worktree: worktree({ status: status({ ahead: 1 }), merge: { step: 'queued', stage, at: 1 } }) });
    for (const stage of ['waiting', 'preparing', 'rebasing', 'checking', 'landing', 'fixing'] as const) assert.deepEqual(branchCard(queued(stage), undefined), { kind: 'queued' }, stage);
    for (const state of ['work', 'perm', 'starting', 'error'] as const) assert.deepEqual(branchCard(queued('waiting', state), undefined), { kind: 'queued' }, state);
    assert.deepEqual(branchCard(queued('waiting'), branchSignature(status({ ahead: 1 }))), { kind: 'queued' });
  });

  it('asks before switching off only with work on the branch, and shows the main folder', () => {
    assert.equal(asksBeforeSwitchingOff(session('Lina', 'wait', { worktree: worktree({ status: status({ dirty: 1 }) }) })), true);
    assert.equal(asksBeforeSwitchingOff(session('Lina', 'wait', { worktree: worktree({ status: status() }) })), false);
    assert.equal(asksBeforeSwitchingOff(session('Lina', 'wait', { worktree: worktree() })), true, 'not known yet: asked');
    assert.equal(asksBeforeSwitchingOff(session('Lina', 'wait')), false);
    assert.equal(shownFolder(session('Lina', 'wait', { cwd: worktree().root, worktree: worktree() })), '/work/garden');
  });
});

describe('the queue of a repository', () => {
  const queued = (id: string, at: number, extra: Partial<WorktreeInfo> = {}, more: Partial<SessionInfo> = {}) =>
    session(id, 'wait', { worktree: worktree({ ...extra, merge: { step: 'queued', stage: 'waiting', at } }), ...more });
  const names = (list: readonly SessionInfo[], of: SessionInfo) => queueOf(list, of).map(({ session: { id }, place }) => `${place} ${id}`);

  it('goes by the time each one took its place, whatever the order of the list', () => {
    const zoe = queued('Zoe', 30), hugo = queued('Hugo', 10), lina = queued('Lina', 20);
    assert.deepEqual(names([zoe, hugo, lina], lina), ['1 Hugo', '2 Lina', '3 Zoe']);
    assert.deepEqual(names([queued('b', 5), queued('a', 5)], queued('a', 5)), ['1 a', '2 b'], 'the same moment: one order on every screen');
  });

  it('keeps two bases, two repositories and two computers apart, and leaves out who is not queued', () => {
    const lina = queued('Lina', 20);
    const list = [
      lina, queued('Dev', 1, { base: 'develop' }), queued('Web', 2, { mainRoot: '/work/web' }), queued('Far', 3, {}, { machine: 'studio' }),
      session('Asked', 'wait', { worktree: worktree({ merge: { step: 'asked', retried: false } }) }), session('Plain', 'wait'),
      session('Failed', 'wait', { worktree: worktree({ merge: { step: 'failed', queued: true, problem: { kind: 'noCheck' } } }) }),
    ];
    assert.deepEqual(names(list, lina), ['1 Lina']);
    assert.deepEqual(names(list, list[3]!), ['1 Far']);
    assert.deepEqual(names(list, session('Plain', 'wait')), []);
  });

  it('says a session waits for its turn, or for its own work to end', () => {
    const lina = queued('Lina', 1);
    assert.equal(queueStage(lina), 'waiting');
    for (const busy of [{ state: 'work' }, { state: 'perm' }, { background: { tasks: 1 } }, { queued: [{ id: 'm' }] }] as unknown as Partial<SessionInfo>[]) assert.equal(queueStage({ ...lina, ...busy }), 'working');
    assert.equal(queueStage({ ...lina, state: 'work', worktree: worktree({ merge: { step: 'queued', stage: 'fixing', at: 1 } }) }), 'fixing', 'what it works on is what sent it back');
    assert.equal(queueStage(session('Plain', 'wait')), null);
  });
});

describe('taking a place in the queue', () => {
  it('is offered while the session works, and at rest only with something to merge', () => {
    const at = (state: SessionState, extra: Partial<WorktreeInfo>) => canQueue(session('Lina', state, { worktree: worktree(extra) }));
    assert.equal(at('work', { status: status() }), true);
    assert.equal(at('wait', { status: status() }), false);
    assert.equal(at('wait', { status: status({ dirty: 1 }) }), true);
    assert.equal(at('wait', { status: status({ ahead: 1 }), merge: { step: 'failed', problem: { kind: 'behind' } } }), true);
    assert.equal(at('work', { merge: { step: 'asked', retried: false } }), false);
    assert.equal(at('work', { merge: { step: 'queued', stage: 'waiting', at: 1 } }), false);
    assert.equal(canQueue(session('Lina', 'work')), false, 'no branch of its own');
  });
});

describe('the cleaning panel', () => {
  const lina = session('Lina', 'work', { worktree: worktree({ root: '/w/os-lina', branch: 'os/lina-pay' }) });
  const zoe = session('Zoe', 'wait', { resting: true, worktree: worktree({ root: '/w/os-zoe', branch: 'os/zoe-hero' }) });
  const rows = [
    row('os/lina-pay', { folder: '/w/os-lina', merged: false, ahead: 3, at: 50 }), row('os/zoe-hero', { folder: '/w/os-zoe', at: 40 }),
    row('os/hugo-migration', { name: 'Hugo', at: 30 }), row('os/tom-dark', { merged: false, ahead: 2, name: 'Tom', at: 20 }), row('os/nora-links', { folder: '/w/os-nora', merged: false, dirty: 4, at: 10 }),
  ];
  const lines = branchLines(rows, [lina, zoe]);

  it('finds the session on each branch and how it is doing', () => {
    assert.deepEqual(lines.map((line) => [line.row.branch, line.name, line.state, line.locked]), [
      ['os/lina-pay', 'Lina', 'working', true], ['os/zoe-hero', 'Zoe', 'resting', false], ['os/hugo-migration', 'Hugo', 'off', false],
      ['os/tom-dark', 'Tom', 'off', false], ['os/nora-links', null, 'off', false],
    ]);
  });

  it('checks the merged branches nobody works on, and says what the others would lose', () => {
    const checked = checkedByDefault(lines);
    assert.deepEqual([...checked].map((key) => key.split('\u0000')[0]), ['os/zoe-hero', 'os/hugo-migration']);
    assert.deepEqual(loss(lines, checked), { commits: 0, files: 0, unknown: false });
    assert.deepEqual(loss(lines, new Set([...checked, keyOf(lines[3]), keyOf(lines[4])])), { commits: 2, files: 4, unknown: false });
  });

  it('a worktree still in use (Claude Code in a terminal) is locked, and never checked', () => {
    const [line] = branchLines([row('worktree-spike', { folder: '/w/spike', claude: true, inUse: true })], []);
    assert.equal(line.locked, true);
    assert.equal(checkedByDefault([line]).size, 0);
  });
});

describe('the branches of one computer', () => {
  const rows = [row('os/lina-pay', { folder: worktree().root })];
  const here = session('here', 'work', { name: 'Here', worktree: worktree() });
  const there = session('abcd1234_s1', 'work', { name: 'There', machine: 'abcd1234', worktree: worktree() });

  it('are never matched with a session of the other, whose paths can be the same', () => {
    assert.equal(branchLines(rows, [there, here])[0].name, 'Here');
    assert.equal(branchLines(rows, [here, there], 'abcd1234')[0].name, 'There');
    assert.equal(branchLines(rows, [there])[0].session, null);
  });
});
