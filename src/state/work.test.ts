import assert from 'node:assert/strict';
import test from 'node:test';
import type { WorkItem } from '../../shared/work.ts';
import { inList, matchingWork, reposOf } from './work.ts';

const item = (number: number, repo: string, title: string, lists: WorkItem['lists']): WorkItem => ({
  forge: 'github', host: 'github.com', repo, number, kind: lists.includes('issues') ? 'issue' : 'pull', lists, title, url: `https://github.com/${repo}/pull/${number}`, author: 'lea', state: 'open',
  added: 0, removed: 0, files: 0, checks: 'none', review: 'none', conflicts: false, comments: 0, labels: [], body: '', updatedAt: 0,
});
const items = [item(1, 'acme/web', 'Arrondir le total', ['review']), item(2, 'acme/api', 'Export', ['review', 'mine']), item(3, 'acme/api', 'Slow', ['issues'])];

test('an item is in every list it belongs to', () => {
  assert.deepEqual(['review', 'mine', 'issues'].map((list) => inList(items, list as WorkItem['lists'][number]).map((each) => each.number)), [[1, 2], [2], [3]]);
  assert.deepEqual(reposOf(items), ['acme/api', 'acme/web']);
});

test('the list is narrowed by words and by repository', () => {
  assert.deepEqual(matchingWork(items, 'total lea', null).map((each) => each.number), [1]);
  assert.deepEqual(matchingWork(items, '', 'acme/api').map((each) => each.number), [2, 3]);
  assert.deepEqual(matchingWork(items, '#2', 'acme/web'), []);
});
