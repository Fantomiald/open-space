import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DEFAULT_PILOT_PREFERENCES } from '../../shared/pilot.ts';
import type { PullRequestLink } from '../../shared/protocol.ts';
import { buildFeed } from './feed.ts';
import { pilotRepos, pilotView, pullRequestStatus } from './pilot.ts';

const link = (fields: Partial<PullRequestLink> = {}): PullRequestLink => ({
  forge: 'github', host: 'github.com', repo: 'acme/app', number: 12, url: 'https://github.com/acme/app/pull/12', title: 'Webhook',
  state: 'open', checks: 'pending', review: 'none', watched: true, checkedAt: 0, ...fields,
});

describe('the Pull request panel', () => {
  it('says where a pull request stands, what blocks it first', () => {
    assert.equal(pullRequestStatus(link({ state: 'merged', checks: 'failure' })), 'merged');
    assert.equal(pullRequestStatus(link({ conflicts: true, checks: 'failure' })), 'conflicts');
    assert.equal(pullRequestStatus(link({ checks: 'failure', review: 'changes_requested' })), 'failing');
    assert.equal(pullRequestStatus(link({ checks: 'success', review: 'changes_requested' })), 'changes');
    assert.equal(pullRequestStatus(link({ checks: 'pending', review: 'approved' })), 'running');
    assert.equal(pullRequestStatus(link({ checks: 'success', review: 'approved' })), 'ready');
    assert.equal(pullRequestStatus(link({ checks: 'success' })), 'review');
  });

  it('shows the pilot with its guards, off and locked on a repository set to never', () => {
    const pilot = { on: true, actions: DEFAULT_PILOT_PREFERENCES.actions, attempts: 2, costUsd: 0.41 };
    const shown = pilotView(link({ pilot }), DEFAULT_PILOT_PREFERENCES);
    assert.deepEqual([shown.block, shown.state.on, shown.attempts, shown.spend], [null, true, { used: 2, max: 3 }, { used: 0.41, max: 2 }]);
    const guarded = pilotView(link({ repo: 'clientco/billing', pilot }), { ...DEFAULT_PILOT_PREFERENCES, repos: { 'clientco/*': 'never' } });
    assert.deepEqual([guarded.block, guarded.state.on], ['never', false]);
    assert.deepEqual([shown.publish, guarded.publish], ['ask', 'ask']);
    assert.equal(pilotView(link({ pilot }), { ...DEFAULT_PILOT_PREFERENCES, repos: { 'acme/app': 'always' } }).publish, 'auto');
    assert.equal(pilotView(link({ forge: 'gitea' }), undefined).block, 'forge');
    assert.equal(pilotView(link(), undefined).state.on, false, 'a pull request linked before the pilot: off');
  });

  it('lists the repositories with a rule: those set, those linked', () => {
    assert.deepEqual(pilotRepos({ ...DEFAULT_PILOT_PREFERENCES, repos: { 'clientco/*': 'never' } }, [link(), link({ forge: 'gitea', repo: 'team/x' })]), ['clientco/*', 'acme/app']);
  });

  it('turns the pilot’s events into rows of the thread', () => {
    const { items } = buildFeed([{ seq: 1, at: 5, ev: { k: 'pilot', what: 'checks', number: 12, detail: 'tests en échec', attempt: 1, of: 3 } }]);
    assert.deepEqual(items, [{ id: 1, kind: 'pilot', at: 5, what: 'checks', number: 12, detail: 'tests en échec', attempt: 1, of: 3 }]);
  });
});
