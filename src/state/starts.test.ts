import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { FolderRepo, StartPoints } from '../../shared/protocol.ts';
import { isolateOf, issueTicket, pullNumber, startGroups, startId } from './starts.ts';

const repo: FolderRepo = { root: '/work/web', sub: '', branch: 'main', branches: ['main', 'next'], dirty: 0, merged: 0 };
const points: StartPoints = {
  worktrees: [{ folder: '/work/trees/pay', branch: 'pay' }], remote: ['release'], repo: 'acme/web',
  pulls: [{ number: 12, title: 'Round the total', url: 'https://github.com/acme/web/pull/12', author: 'lea' }],
  issues: [{ number: 7, title: 'Export is slow', url: 'https://github.com/acme/web/issues/7', author: 'sam' }],
};
const ids = (query: string, from: StartPoints | null = points) => startGroups(repo, from ?? undefined, query).flatMap((group) => group.rows.map((row) => row.id));

describe('what a session can start from', () => {
  it('lists the branches of here then of the remote, the worktrees, the pull requests and the issues', () => {
    assert.deepEqual(ids(''), ['branch-main', 'branch-next', 'branch-release', 'worktree-/work/trees/pay', 'pull-12', 'issue-7']);
    assert.deepEqual(startGroups(repo, points, '').find((group) => group.kind === 'branches')?.rows.map((row) => !!row.remote), [false, false, true]);
    assert.deepEqual(ids('', null), ['branch-main', 'branch-next'], 'before the server answered');
  });

  it('finds by name, title, author or number', () => {
    assert.deepEqual(ids('REL'), ['branch-release']);
    assert.deepEqual(ids('sam'), ['issue-7']);
    assert.deepEqual(ids('#12'), ['pull-12']);
    assert.deepEqual(ids('#7'), ['issue-7']);
    assert.deepEqual(ids('nothing'), []);
  });

  it('offers a pull request that is not listed, by its number or its address in this repository', () => {
    assert.deepEqual(ids('#99'), ['pull-99']);
    assert.deepEqual(ids('https://github.com/Acme/web/pull/99/files'), ['pull-99']);
    assert.deepEqual(ids('https://github.com/other/web/pull/99'), []);
    assert.deepEqual(ids('99', { ...points, repo: undefined }), [], 'a repository on no forge');
    assert.equal(pullNumber('https://gitlab.com/a/b/c/-/merge_requests/4', 'a/b/c'), 4);
    assert.equal(pullNumber('#0', 'a/b'), null);
  });

  it('knows the row of what was chosen, the base when nothing was', () => {
    const rows = startGroups(repo, points, '').flatMap((group) => group.rows);
    assert.deepEqual(rows.map((row) => startId(row.from, 'main')), rows.map((row) => row.id));
    assert.equal(startId(null, 'next'), 'branch-next');
  });

  it('asks the server for one start only', () => {
    assert.deepEqual(isolateOf(null, 'main'), {});
    assert.deepEqual(isolateOf({ kind: 'branch', branch: 'main' }, 'main'), {});
    assert.deepEqual(isolateOf({ kind: 'branch', branch: 'next' }, 'main'), { base: 'next' });
    assert.deepEqual(isolateOf({ kind: 'worktree', folder: '/w', branch: 'pay' }, 'main'), { worktree: '/w' });
    assert.deepEqual(isolateOf({ kind: 'pull', number: 12, title: '' }, 'main'), { pull: 12 });
    assert.deepEqual(issueTicket(points.issues[0]), { key: '#7', title: 'Export is slow', url: 'https://github.com/acme/web/issues/7' });
  });
});
