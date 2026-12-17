import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../shared/protocol.ts';
import { DEFAULT_TRIGGER, parseTriggerInput } from '../shared/triggers.ts';
import { parseTeamInput, DEFAULT_TEAM } from '../shared/teams.ts';
import { mayRestWhenDone, restRefusal, spawnedPolicy } from './spawned.ts';

const done = (fields: Partial<SessionInfo> = {}) => ({ restWhenDone: true as const, state: 'wait' as const, permissions: [], subagents: [], ...fields });

describe('the sessions an automaton or a pipeline starts', () => {
  it('follow their trigger\'s or pipeline\'s choice, a pipeline launched before it kept, and any other caller\'s are kept', () => {
    const choices = { trigger: (id: string) => (id === 'hidden1234' ? 'hide' as const : undefined), run: (id: string) => (id === 'run-keep' ? 'keep' as const : undefined) };
    assert.equal(spawnedPolicy({ trigger: { id: 'hidden1234', name: 'Night' } }, choices), 'hide');
    assert.equal(spawnedPolicy({ trigger: { id: 'other12345', name: 'Gone' } }, choices), 'close');
    assert.equal(spawnedPolicy({ team: { runId: 'run-keep', teamId: 't', name: 'P', member: 'm1' } }, choices), 'keep');
    assert.equal(spawnedPolicy({ team: { runId: 'run-x', teamId: 't', name: 'P', member: 'lead' } }, choices), 'keep');
    assert.equal(spawnedPolicy({}, choices), 'keep', 'a session of the user');
    assert.equal(spawnedPolicy(undefined, choices), 'keep', 'a bot or the external program');
  });

  it('rest only once nothing is left for the user nor held by their process', () => {
    assert.equal(mayRestWhenDone(done()), true);
    assert.equal(mayRestWhenDone(done({ restWhenDone: undefined })), false);
    assert.equal(mayRestWhenDone(done({ state: 'work' })), false);
    assert.equal(mayRestWhenDone(done({ resting: true })), false);
    assert.equal(mayRestWhenDone(done({ permissions: [{ requestId: 'r', tool: 'Bash', detail: '' } as SessionInfo['permissions'][number]] })), false);
    assert.equal(mayRestWhenDone(done({ queued: [{ id: 'q', text: 'more' }] as unknown as SessionInfo['queued'] })), false);
    assert.equal(mayRestWhenDone(done({ subagents: [{ id: 'a', name: 'x', type: 'y' }] as SessionInfo['subagents'] })), false);
    assert.equal(mayRestWhenDone(done({ background: [{ id: 'b' }] as SessionInfo['background'] })), false);
    assert.equal(mayRestWhenDone(done({ pending: [{ id: 'p', text: 'a key to give' }] as unknown as SessionInfo['pending'] })), false);
    assert.equal(mayRestWhenDone(done({ remoteSession: 'cse_1' })), false);
    assert.equal(mayRestWhenDone(done({ scheduled: 1 })), false);
    assert.equal(mayRestWhenDone(done({ pausedUntil: 5 })), false);
  });

  it('are put to rest by the session that started them, and by no other', () => {
    assert.equal(restRefusal('parent', { id: 'child', spawnedBy: 'parent' }), null);
    assert.equal(restRefusal('other', { id: 'child', spawnedBy: 'parent' }), 'notYours');
    assert.equal(restRefusal('parent', { id: 'started-by-user' }), 'notYours');
    assert.equal(restRefusal('self', { id: 'self', spawnedBy: 'self' }), 'notYours');
    assert.equal(restRefusal('parent', undefined), 'unknown');
  });

  it('keep the choice in the triggers and pipelines, absent from a file of before', () => {
    const before = parseTriggerInput({ ...DEFAULT_TRIGGER, name: 'Old', cwd: '/w', prompt: 'go', spawned: undefined });
    assert.ok('input' in before);
    assert.equal(before.input.spawned, 'close');
    const hidden = parseTriggerInput({ ...DEFAULT_TRIGGER, name: 'H', cwd: '/w', prompt: 'go', spawned: 'hide' });
    assert.ok('input' in hidden);
    assert.equal(hidden.input.spawned, 'hide');
    const odd = parseTriggerInput({ spawned: 'explode' }, hidden.input);
    assert.ok('input' in odd);
    assert.equal(odd.input.spawned, 'hide', 'a value that does not fit leaves it as it was');
    const team = parseTeamInput({ ...DEFAULT_TEAM, name: 'P', cwd: '/w', lead: { name: 'Nora' }, spawned: 'keep' });
    assert.ok('input' in team);
    assert.equal(team.input.spawned, 'keep');
    const oldTeam = parseTeamInput({ ...DEFAULT_TEAM, spawned: undefined, name: 'P', cwd: '/w', lead: { name: 'Nora' } });
    assert.ok('input' in oldTeam);
    assert.equal(oldTeam.input.spawned, undefined);
  });
});
