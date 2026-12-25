import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { awaitModAnswer, connectionOf, heardModAnswer } from './mod-services.ts';

describe('the connection of a mod to its service', () => {
  it('needs only its keys, and nothing connects on a linked phone', () => {
    assert.deepEqual(connectionOf({ connection: 'jira', connected: true, uses: null }, true), { service: 'jira', connected: true, problem: null, through: 'keys' });
    assert.equal(connectionOf({ connection: 'jira', connected: false, uses: null }, true).problem, 'connect');
    assert.equal(connectionOf({ connection: 'sentry', connected: true, uses: 'one' }, true).through, 'account');
    assert.equal(connectionOf({ connection: 'jira', connected: true, uses: null }, false).problem, 'computer');
  });

  it('gives each answer to the call that waits for it, once', () => {
    const heard: unknown[] = [];
    awaitModAnswer('a', (answer) => heard.push(answer));
    const stop = awaitModAnswer('b', () => assert.fail('no longer waited for'));
    stop();
    for (const id of ['b', 'a', 'a']) heardModAnswer(id, { ok: true, value: id });
    assert.deepEqual(heard, [{ ok: true, value: 'a' }]);
  });
});
