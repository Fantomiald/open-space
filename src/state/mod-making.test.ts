import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { makingOf, paceOf, usualTime } from './mod-making.ts';

const mod = { draft: true, folder: '/mods/sales', description: '', making: { request: 'my sales', at: 1000, written: false } };
const session = (state: SessionInfo['state'], extra: object = {}) => ({ id: 's1', cwd: '/mods/sales', state, createdAt: 1, permissions: [], ...extra }) as unknown as SessionInfo;
const HOUR = 3_600_000;

describe('a mod being made', () => {
  it('moves from its request to its screen, then to its check', () => {
    assert.equal(makingOf(mod, [session('work')], 2000)?.step, 0);
    assert.equal(makingOf({ ...mod, description: 'Sales by app' }, [session('work')], 2000)?.step, 1);
    assert.equal(makingOf({ ...mod, making: { ...mod.making, written: true } }, [session('work')], 2000)?.step, 2);
    assert.equal(makingOf({ ...mod, draft: false }, [session('work')], 2000), null);
  });

  it('follows the latest session of its folder', () => {
    assert.equal(makingOf(mod, [session('perm')], 2000)?.state, 'asking');
    assert.equal(makingOf(mod, [session('wait')], 2000)?.state, 'stopped');
    assert.equal(makingOf(mod, [session('wait'), session('work', { id: 's2', createdAt: 2 })], 2000)?.state, 'working');
    assert.equal(makingOf(mod, [session('work', { cwd: '/mods/other' })], 2000)?.session, null, 'its session is about to start');
    assert.equal(makingOf(mod, [], HOUR), null, 'nobody works on it');
    assert.equal(makingOf(mod, [session('wait')], 25 * HOUR), null);
  });

  it('tells how long it takes from the mods made before', () => {
    assert.equal(usualTime([{}]), null);
    assert.equal(usualTime([{ madeIn: 900 }, { madeIn: 100 }, {}, { madeIn: 200 }]), 200);
    assert.equal(paceOf(1, 100, null), 'usually');
    assert.equal(paceOf(1, 100, 200), 'usual');
    assert.equal(paceOf(2, 100, 200), 'almost');
    assert.equal(paceOf(2, 400, 200), 'longer');
  });
});
