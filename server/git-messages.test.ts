import assert from 'node:assert/strict';
import path from 'node:path';
import { test } from 'node:test';
import { parseGitAction, parseGitRange, parsePrAction, repoPath } from './git-messages.ts';

const root = path.resolve('/work/web'), sha = 'a'.repeat(40);

test('a path stays in its repository, and out of its .git', () => {
  for (const good of ['src/a.ts', 'é [x].txt', '-odd']) assert.equal(repoPath(good), good);
  for (const bad of ['', '/etc/passwd', '../a', 'a/../b', '.git/x', '.GIT/x', 'a//b', 'a\0b', 3]) assert.equal(repoPath(bad), null);
});

test('git actions: the wrong ones are dropped whole', () => {
  assert.deepEqual(parseGitAction({ kind: 'commit', root, message: 'x', files: ['a'], push: 1 }), { kind: 'commit', root, message: 'x', files: ['a'], push: false });
  for (const bad of [{ kind: 'commit', root, message: ' ', files: ['a'] }, { kind: 'commit', root, message: 'x', files: ['../a'] }, { kind: 'commit', root, message: 'x', files: ['a'], branch: '-f' }, { kind: 'push', root: 'web' }, { kind: 'push', root: '/work/../etc' }, { kind: 'reset', root }, { kind: 'review', by: 'a b' }, null]) assert.equal(parseGitAction(bad), null);
  assert.deepEqual([parseGitRange({ kind: 'since', sha }), parseGitRange({ kind: 'since', sha: 'HEAD' }), parseGitRange({ kind: 'branch', x: 1 })], [{ kind: 'since', sha }, null, { kind: 'branch' }]);
});

test('the autopilot and its options, the words of a merge', () => {
  assert.deepEqual(parseGitAction({ kind: 'fly', root, on: true }), { kind: 'fly', root, on: true });
  assert.deepEqual(parseGitAction({ kind: 'flyOption', root, option: 'review', on: false }), { kind: 'flyOption', root, option: 'review', on: false });
  assert.deepEqual(parsePrAction({ kind: 'merge', method: 'squash', headSha: sha, title: 'Export (#7)', body: '' }), { kind: 'merge', method: 'squash', headSha: sha, title: 'Export (#7)', body: '' });
  for (const bad of [{ kind: 'fly', root }, { kind: 'flyOption', root, option: 'all', on: true }, { kind: 'fixPoints', root: 'web' }]) assert.equal(parseGitAction(bad), null);
  assert.equal(parsePrAction({ kind: 'merge', method: 'squash', headSha: sha, title: ' ' }), null);
});

test('pull request actions: a merge names its commit, a review its event, its lines and its files', () => {
  assert.deepEqual(parsePrAction({ kind: 'merge', method: 'squash', headSha: sha }), { kind: 'merge', method: 'squash', headSha: sha });
  assert.deepEqual(parsePrAction({ kind: 'submitReview', event: 'APPROVE', body: '', points: [], headSha: sha }), { kind: 'submitReview', event: 'APPROVE', body: '', points: [], headSha: sha });
  for (const bad of [{ kind: 'merge', method: 'squash' }, { kind: 'merge', method: 'force', headSha: sha }, { kind: 'fix', items: [] }, { kind: 'askReview', login: '--x' }, { kind: 'option', option: 'all', on: true }, { kind: 'submitReview', event: 'APPROVE', body: '', points: [{ path: '../a', line: 1, text: 'x' }], headSha: sha }, { kind: 'reply', thread: 'T', text: '' }]) assert.equal(parsePrAction(bad), null);
});
