import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { restingSessions } from './status.ts';

const session = (id: string, state: SessionInfo['state'], extra: Partial<SessionInfo> = {}) =>
  ({ id, name: id, cwd: '/w', state, turns: 1, permissions: [], subagents: [], createdAt: 0, stateSince: 0, lastSeq: 1, ...extra }) as unknown as SessionInfo;

describe('the resting section of the list', () => {
  it('leaves out the sessions of a closed pipeline run and the hidden ones, as the list itself', () => {
    const team = (runId: string, member: string) => ({ team: { runId, teamId: 't', name: 'Team', member } });
    const sessions = [
      session('mine', 'closed', { resting: true }),
      session('old-lead', 'closed', { resting: true, ...team('old', 'lead') }),
      session('old-agent', 'wait', { resting: true, ...team('old', 'm1') }),
      session('live-agent', 'closed', { resting: true, ...team('live', 'm2') }),
      session('hidden', 'closed', { resting: true, hidden: true }),
      session('automaton', 'closed', { resting: true, trigger: { id: 'x', name: 'x' } } as never),
    ];
    const runs = [{ id: 'old', ended: true }, { id: 'live' }];
    assert.deepEqual(restingSessions(sessions, runs, {}).map(({ id }) => id), ['mine', 'live-agent']);
    assert.deepEqual(restingSessions(sessions, runs, {}, new Set(['old'])).map(({ id }) => id), ['mine', 'old-lead', 'old-agent', 'live-agent'], 'a run filed in a section stays');
  });
});
