import assert from 'node:assert/strict';
import { test } from 'node:test';
import { CONFLICT, newPilot, type GitFile, type GitRepo, type GitState, type PrDetail, type PrPilot } from '../../shared/git.ts';
import type { PullRequestLink } from '../../shared/protocol.ts';
import { flowOf, lastActions } from './git-steps.ts';

const file: GitFile = { path: 'a.ts', status: 'modified', added: 1, removed: 0, patch: '', mine: true };
const commit = { sha: 'a', subject: 'Export', author: '', at: 0, pushed: true };
const repo = (given: Partial<GitRepo> = {}): GitRepo => ({ root: '/w', name: 'w', branch: 'export', base: 'main', onBase: false, behind: 0, unpushed: 0, published: true, remote: { host: 'github.com', repo: 'acme/web' }, files: [], more: 0, commits: [commit], ...given });
const state = (given: Partial<GitState> = {}): GitState => ({ repos: [], outside: [], points: [], reviewing: false, ...given });
const link: PullRequestLink = { forge: 'github', host: 'github.com', repo: 'acme/web', number: 7, url: 'u', title: 't', state: 'open', checks: 'none', review: 'none', watched: false, checkedAt: 0, head: 'export' };
const detail = (given: Partial<PrDetail> = {}): PrDetail => ({ url: 'u', number: 7, host: 'github.com', repo: 'acme/web', title: 't', body: '', state: 'open', author: 'alex', viewer: 'alex', mine: true, canWrite: true, base: 'main', head: 'export', headSha: 'a', conflicts: false, computing: false, held: false, needsReview: false, checks: [], threads: [], reviewers: [], methods: ['squash'], added: 1, removed: 0, files: 1, root: '/w', readAt: 0, ...given });
const local = (given: Partial<GitRepo>, around: Partial<GitState> = {}) => { const flow = flowOf(state(around), { key: '/w', name: 'w', repo: repo(given) }, undefined); return [flow.step, flow.status.kind, flow.driving]; };
const online = (given: Partial<PrDetail>, pilot: Partial<PrPilot> = {}, here: Partial<GitRepo> = {}) => { const flow = flowOf(state(), { key: '/w', name: 'w', repo: repo(here), link: { ...link, state: given.state ?? 'open' } }, { detail: detail(given), pilot: { ...newPilot(), ...pilot } }); return [flow.step, flow.status.kind, flow.driving]; };

test('before the pull request: the files, the push, the review, then opening it', () => {
  assert.deepEqual(local({ files: [file] }), ['changes', 'files', false]);
  assert.deepEqual(local({ unpushed: 1 }), ['changes', 'unpushed', false]);
  assert.deepEqual(local({}), ['review', 'review', false]);
  assert.deepEqual(local({}, { points: [{ id: 'p', path: '', line: null, text: 'x' }] }), ['review', 'found', false]);
  assert.deepEqual(local({ reviewed: 'skipped' }), ['pull', 'pull', false]);
  assert.deepEqual(local({ onBase: true, commits: [] }), ['changes', 'nothing', false]);
  const flight = { options: newPilot().options, attempts: 0, costUsd: 0 };
  assert.deepEqual(local({ files: [file], flight }), ['changes', 'files', true]);
  assert.deepEqual(local({ files: [file], flight: { ...flight, stopped: 'attempts' } }), ['changes', 'stopped', false]);
});

test('on the pull request: what waits for the user, whoever drives', () => {
  assert.deepEqual(online({ checks: [{ name: 't', state: 'failure' }] }), ['feedback', 'red', false]);
  assert.deepEqual(online({ checks: [{ name: 't', state: 'failure' }] }, { mode: 'auto' }), ['feedback', 'red', true]);
  assert.deepEqual(online({ conflicts: true }), ['feedback', 'conflict', false]);
  assert.deepEqual(online({ conflicts: true }, { mode: 'auto', verdicts: { [CONFLICT]: { verdict: 'ask', heard: 0 } } }), ['feedback', 'decide', false]);
  assert.deepEqual(online({ moved: true }, { mode: 'auto' }), ['feedback', 'moved', false]);
  assert.deepEqual(online({ needsReview: true, reviewers: [{ login: 'lea', state: 'pending' }] }, { mode: 'auto' }), ['feedback', 'waiting', true]);
  assert.deepEqual(online({}, { mode: 'auto' }), ['merge', 'ready', false]);
  assert.deepEqual(online({ state: 'closed' }), ['feedback', 'closed', false]);
});

test('work done since shows first on a calm pull request, and starts over once it is merged', () => {
  assert.deepEqual(online({}, {}, { files: [file] }), ['changes', 'files', false]);
  assert.deepEqual(online({ conflicts: true }, {}, { files: [file] }), ['feedback', 'conflict', false]);
  assert.deepEqual(online({ state: 'merged' }), ['merge', 'merged', false]);
  assert.deepEqual(online({ state: 'merged' }, {}, { files: [file] }), ['changes', 'files', false]);
});

test('the last actions of the turn under way only', () => {
  const act = (seq: number, id: string, who = 'chef') => ({ seq, at: 0, ev: { k: 'act' as const, who, id, tool: 'Read', detail: id } });
  assert.deepEqual(lastActions([act(1, 'old'), { seq: 2, at: 0, ev: { k: 'end', ok: true, ms: 1 } as never }, act(3, 'a'), act(4, 'helper', 'x'), act(5, 'b')]).map(({ id }) => id), ['a', 'b']);
});
