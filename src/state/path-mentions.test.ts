import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ClientMessage } from '../../shared/protocol.ts';
import { askPaths, heardPaths, machineOfScope, scopeKey, usePathAnswers } from './path-mentions.ts';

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
    heardPaths(asked.t === 'findPaths' ? asked.id : -1, 'sr', []);
    assert.equal(usePathAnswers.getState().latest?.scope, scopeKey({ cwd: '~/work/demo', machine: 'abcd1234' }));
    assert.notEqual(usePathAnswers.getState().latest?.scope, scopeKey({ cwd: '~/work/demo' }));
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
