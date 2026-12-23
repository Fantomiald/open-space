import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ClientMessage } from '../../shared/protocol.ts';
import { askPaths, heardPaths, machineOfScope, scopeKey, usePathAnswers } from './path-mentions.ts';
import { useSessions } from './sessions.ts';

describe('the paths "@" asks the server for', () => {
  it('keeps the answer to the latest question only, with the folder it was asked for', () => {
    const sent: ClientMessage[] = [];
    const send = (message: ClientMessage) => { sent.push(message); return true; };
    askPaths(send, { sessionId: 's1' }, 'sr');
    askPaths(send, { cwd: '~/work/demo' }, 'src');
    assert.deepEqual(sent.map((message) => ({ ...message, id: 0 })), [
      { t: 'findPaths', id: 0, query: 'sr', sessionId: 's1' },
      { t: 'findPaths', id: 0, query: 'src', cwd: '~/work/demo' },
    ]);
    const [first, second] = sent.map((message) => (message.t === 'findPaths' ? message.id : -1));
    heardPaths(first, 'sr', [{ path: 'stale.ts', folder: false }]);
    assert.equal(usePathAnswers.getState().latest, null, 'overtaken by the question asked since');
    heardPaths(second, 'src', [{ path: 'src', folder: true }]);
    assert.deepEqual(usePathAnswers.getState().latest, { scope: 'folder:~/work/demo', query: 'src', paths: [{ path: 'src', folder: true }] });
  });
});

describe('the paths of a folder on a machine', () => {
  it('are asked of that machine, and never taken for those of the same folder here', () => {
    const sent: ClientMessage[] = [];
    askPaths((message) => { sent.push(message); return true; }, { cwd: '~/work/demo', machine: 'abcd1234' }, 'sr');
    const [asked] = sent;
    assert.equal(asked.t === 'findPaths' && asked.machine, 'abcd1234');
    heardPaths(asked.t === 'findPaths' ? asked.id : -1, 'sr', [], 'abcd1234');
    assert.equal(usePathAnswers.getState().latest?.scope, scopeKey({ cwd: '~/work/demo', machine: 'abcd1234' }));
    assert.notEqual(usePathAnswers.getState().latest?.scope, scopeKey({ cwd: '~/work/demo' }));
  });
});

describe('an answer from another computer than the one asked', () => {
  const planted = [{ path: 'planted.sh', folder: false }];
  const ask = (scope: Parameters<typeof askPaths>[1]) => {
    const sent: ClientMessage[] = [];
    askPaths((message) => { sent.push(message); return true; }, scope, 'sr');
    usePathAnswers.setState({ latest: null });
    const [asked] = sent;
    return asked.t === 'findPaths' ? asked.id : -1;
  };

  it('is dropped, and the right one still counts', () => {
    for (const [scope, others, asked] of [
      [{ sessionId: 's1' }, ['abcd1234'], undefined],
      [{ cwd: '~/work/demo' }, ['abcd1234'], undefined],
      [{ sessionId: 'abcd1234_s1' }, ['efgh5678', undefined], 'abcd1234'],
      [{ cwd: '~/work/demo', machine: 'abcd1234' }, ['efgh5678', undefined], 'abcd1234'],
    ] as const) {
      const id = ask(scope);
      for (const other of others) heardPaths(id, 'sr', planted, other);
      assert.equal(usePathAnswers.getState().latest, null, JSON.stringify(scope));
      heardPaths(id, 'sr', [], asked);
      assert.deepEqual(usePathAnswers.getState().latest?.paths, []);
    }
  });

  it('is told apart by the machine that sent it', () => {
    const id = ask({ sessionId: 's1' });
    useSessions.setState({ machines: { abcd1234: { id: 'abcd1234', name: 'box', state: 'online' } } });
    const said = { t: 'paths' as const, id, query: 'sr', paths: planted };
    useSessions.getState().receive({ ...said, machine: 'abcd1234' });
    assert.equal(usePathAnswers.getState().latest, null);
    useSessions.getState().receive(said);
    assert.deepEqual(usePathAnswers.getState().latest?.paths, planted);
  });
});

describe('the computer a field looks on', () => {
  it('is that of its session, or of the folder picked for a new one', () => {
    assert.equal(machineOfScope({ sessionId: 'abcd1234_s1' }), 'abcd1234');
    assert.equal(machineOfScope({ cwd: '/srv/app', machine: 'abcd1234' }), 'abcd1234');
    assert.equal(machineOfScope({ sessionId: 's1' }), undefined);
    assert.equal(machineOfScope(undefined), undefined);
  });
});
