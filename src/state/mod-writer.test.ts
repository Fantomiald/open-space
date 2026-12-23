import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { newModWriter, withMods, withSession, type ModWriter } from './mod-writer.ts';

const session = (state: SessionInfo['state'], extra: object = {}) => ({ id: 's1', state, subagents: [], ...extra }) as unknown as SessionInfo;
const writing: ModWriter = { ...newModWriter('my sales'), modId: 'sales', sessionId: 's1' };

describe('a mod described on the Mods page', () => {
  it('is being written until its page is no longer a draft', () => {
    assert.equal(newModWriter('my sales').step, 'writing');
    assert.equal(withMods(writing, [{ id: 'sales', draft: true }]), writing);
    assert.equal(withMods(writing, [{ id: 'sales', draft: false }])?.step, 'done');
    assert.equal(withMods({ ...writing, step: 'unchanged' }, [{ id: 'sales', draft: false }])?.step, 'done', 'its files are told a moment after its session ends');
  });

  it('is forgotten with its mod, never before the server named it', () => {
    assert.equal(withMods(writing, []), null);
    const asked = newModWriter('my sales');
    assert.equal(withMods(asked, []), asked);
  });

  it('follows its own session to its end', () => {
    assert.equal(withSession(writing, session('work'), session('work')), writing);
    assert.equal(withSession(writing, session('work'), session('wait'))?.step, 'unchanged', 'it answered without finishing the mod');
    assert.equal(withSession(writing, session('work'), session('error'))?.step, 'failed');
    assert.equal(withSession(writing, session('work'), { ...session('error'), id: 's2' }), writing, 'another session');
    assert.equal(withSession(null, undefined, session('work')), null);
  });
});
