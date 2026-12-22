import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ComputerState } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { computerView, hasComputerTab, maySwitch, showsPicture } from './computer.ts';

const session = (more: Partial<SessionInfo> = {}) => ({ id: 's', name: 'Ada', ...more }) as SessionInfo;
const on = (more: Partial<ComputerState> = {}): ComputerState => ({ on: true, phase: 'ready', app: null, card: null, holder: null, hidden: null, missing: [], host: 'Atrium', ...more });

describe('who may have the switch of the Mac’s apps', () => {
  it('a session the user opened', () => assert.equal(maySwitch(session()), true));

  it('not a trigger’s, a pipeline’s, another agent’s, one on another agent, nor in an untrusted folder', () => {
    for (const more of [{ trigger: {} }, { team: {} }, { spawned: true }, { fromRun: true }, { provider: 'codex' }, { untrusted: true }]) {
      assert.equal(maySwitch(session(more as Partial<SessionInfo>)), false, JSON.stringify(more));
    }
  });

  it('shows the tab on a Mac only, an old one included', () => {
    assert.equal(hasComputerTab('yes', session()), true);
    assert.equal(hasComputerTab('oldMac', session()), true);
    assert.equal(hasComputerTab('notMac', session()), false);
    assert.equal(hasComputerTab('yes', session({ untrusted: true })), false);
  });
});

describe('what the Mac apps view shows', () => {
  it('one view for each state', () => {
    assert.equal(computerView('oldMac', on()), 'oldMac');
    assert.equal(computerView('yes', undefined), 'off');
    assert.equal(computerView('yes', on({ on: false, phase: 'off' })), 'off');
    assert.equal(computerView('yes', on({ on: false, phase: 'off', failure: 'it died' })), 'failure');
    assert.equal(computerView('yes', on({ failure: 'it died' })), 'failure');
    assert.equal(computerView('yes', on({ phase: 'missing', missing: ['screen'] })), 'setup');
    assert.equal(computerView('yes', on({ phase: 'installing' })), 'setup');
    assert.equal(computerView('yes', on({ phase: 'paused', hidden: 'password' })), 'paused');
    assert.equal(computerView('yes', on({ phase: 'waiting' })), 'waiting');
    assert.equal(computerView('yes', on({ hidden: 'password' })), 'hidden');
    assert.equal(computerView('yes', on()), 'live');
    assert.equal(computerView('yes', on({ phase: 'acting' })), 'live');
  });

  it('never draws a picture the server withholds', () => {
    assert.equal(showsPicture('live', on()), true);
    assert.equal(showsPicture('paused', on()), true);
    assert.equal(showsPicture('paused', on({ hidden: 'password' })), false);
    for (const view of ['off', 'oldMac', 'setup', 'waiting', 'hidden', 'failure'] as const) assert.equal(showsPicture(view, on()), false, view);
  });
});
