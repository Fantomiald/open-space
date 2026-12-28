import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ClientMessage, ServerMessage, SessionInfo } from '../../shared/protocol.ts';
import { DEFAULT_TEAM, inputOfTeam, type Team } from '../../shared/teams.ts';
import { useSessions } from './sessions.ts';
import { changedElsewhere, teamKey, writerEnd } from './team-writer.ts';

const team = (id: string, name = id): Team => ({ ...DEFAULT_TEAM, id, createdAt: 1, name, cwd: '/w', lead: { name: 'Lead', prompt: '', model: '', effort: '' }, members: [] });
const session = (id: string, state: SessionInfo['state'], more: Partial<SessionInfo> = {}) => ({ id, name: id, cwd: '/w', state, stateSince: 0, createdAt: 0, turns: 0, lastSeq: 0, permissions: [], subagents: [], hidden: true, ...more }) as unknown as SessionInfo;
const teams = (...list: Team[]) => ({ t: 'teams', state: { teams: list, runs: [] } }) as unknown as ServerMessage;
const receive = (message: ServerMessage) => useSessions.getState().receive(message);
const says = (info: SessionInfo) => receive({ t: 'session', session: info });
const toasts = () => useSessions.getState().toasts.map((toast) => [toast.kind, toast.text]);

function ask(teamId: string) {
  const sent: ClientMessage[] = [];
  useSessions.setState({ send: (message) => { sent.push(message); return true; }, sessions: {}, toasts: [], teamWriters: {}, teamRevisions: {}, openIds: [], selectedId: null, awaitingNew: false });
  receive(teams(team('p1', 'Release')));
  assert.equal(useSessions.getState().describeTeam(teamId, 'remove the go', { cwd: '/w', text: 'x' }), true);
  return sent;
}

describe('a pipeline changed by Claude in the background', () => {
  it('opens no session, shows the change, then says it once the turn ends', () => {
    const sent = ask('p1');
    assert.deepEqual(sent.at(-1), { t: 'create', options: { cwd: '/w', text: 'x', background: 'pipeline' } });
    assert.equal(useSessions.getState().describeTeam('p1', 'again', { cwd: '/w', text: 'y' }), false);
    says(session('w1', 'starting'));
    says(session('w1', 'work'));
    receive(teams({ ...team('p1', 'Release'), note: 'changed' }));
    assert.equal(useSessions.getState().teamRevisions.p1, 1);
    assert.deepEqual(toasts(), []);
    says(session('w1', 'wait', { turns: 1 }));
    assert.equal(useSessions.getState().teamWriters.p1.step, 'done');
    assert.equal(toasts().length, 1);
    assert.equal(toasts()[0][0], 'success');
    assert.match(toasts()[0][1], /Release/);
    assert.deepEqual(useSessions.getState().openIds, []);
  });

  it('names the pipeline it created', () => {
    ask('');
    says(session('w1', 'work'));
    receive(teams(team('p1', 'Release'), team('p2', 'Night')));
    says(session('w1', 'wait', { turns: 1 }));
    assert.match(toasts()[0][1], /Night/);
  });

  it('does not claim a change when Claude only answered, nor when its turn failed', () => {
    ask('p1');
    says(session('w1', 'work'));
    says(session('w1', 'wait', { turns: 1 }));
    assert.equal(useSessions.getState().teamWriters.p1.step, 'unchanged');
    ask('p1');
    says(session('w2', 'work'));
    says(session('w2', 'wait', { turns: 1, turnFailed: true }));
    assert.equal(useSessions.getState().teamWriters.p1.step, 'failed');
  });

  it('keeps writing while it asks something, and another new session is not taken for it', () => {
    ask('p1');
    says(session('other', 'work', { hidden: undefined }));
    assert.equal(useSessions.getState().teamWriters.p1.sessionId, null);
    says(session('w1', 'work'));
    says(session('w1', 'perm'));
    assert.equal(useSessions.getState().teamWriters.p1.step, 'writing');
  });

  it('gives up when the session could not start', () => {
    ask('p1');
    receive({ t: 'toast', kind: 'error', text: 'no' });
    assert.equal(useSessions.getState().teamWriters.p1, undefined);
  });
});

describe('a pipeline changed elsewhere', () => {
  it('tells the page’s own saves, late ones included, from the changes of others', () => {
    const [a, b, c, other] = ['a', 'b', 'c', 'other'].map((note) => ({ ...team('p1'), note }));
    const sent = new Map([['p1', [b, c].map((each) => teamKey(inputOfTeam(each)))]]);
    assert.deepEqual(changedElsewhere([a], [b], sent), []);
    assert.deepEqual(changedElsewhere([b], [c], sent), []);
    assert.deepEqual(changedElsewhere([c], [other], sent), ['p1']);
    assert.deepEqual(changedElsewhere([other], [other], sent), []);
  });

  it('does not end a writer before its first turn', () => {
    assert.equal(writerEnd(session('w', 'starting'), session('w', 'wait')), null);
  });
});

describe('a pipeline saved on the default account', () => {
  it('says so, and takes what the server answers for its own save', () => {
    const sent: ClientMessage[] = [];
    useSessions.setState({ send: (message) => { sent.push(message); return true; }, teamRevisions: {} });
    receive(teams({ ...team('d1'), account: 'work' }));
    const draft = inputOfTeam(team('d1'));
    assert.equal(useSessions.getState().saveTeam('d1', draft), true);
    assert.deepEqual(sent.at(-1), { t: 'saveTeam', id: 'd1', team: { ...draft, account: '' } });
    // the server holds no account for the default one
    receive(teams(team('d1')));
    assert.equal(useSessions.getState().teamRevisions.d1, undefined);
  });
});
