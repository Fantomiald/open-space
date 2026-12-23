import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ComputerState } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { barSession, computerView, hasComputerTab, maySwitch, phaseWord, goToComputer, setupSteps, showsPicture, waitsForPermission } from './computer.ts';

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
    assert.equal(hasComputerTab('yes', session({ machine: 'abcdefgh' })), false, 'the apps are those of this Mac, not of a session’s machine');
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

const card = { id: 'c', app: { bundleId: 'com.apple.TextEdit', name: 'TextEdit' }, once: false, reason: 'new' as const };

describe('the guide to what is missing', () => {
  it('is shown while something is missing, a failure included', () => {
    assert.equal(computerView('yes', on({ phase: 'missing', missing: ['install'], failure: 'no network' })), 'setup');
    assert.equal(computerView('yes', on({ phase: 'installing', failure: 'no network' })), 'setup');
  });

  const statuses = (state: ComputerState) => setupSteps(state).map((step) => `${step.id} ${step.status}${step.open ? ' open' : ''}`);

  it('knows nothing of the permissions before the driver is there', () => {
    assert.deepEqual(statuses(on({ phase: 'missing', missing: ['install'] })), ['install todo open', 'screen todo', 'accessibility todo']);
    assert.deepEqual(statuses(on({ phase: 'missing', missing: ['npm', 'install'] })), ['install todo open', 'screen todo', 'accessibility todo']);
    assert.deepEqual(statuses(on({ phase: 'installing', missing: ['install'] })), ['install doing open', 'screen todo', 'accessibility todo']);
  });

  it('then has one permission under way, both at hand', () => {
    assert.deepEqual(statuses(on({ phase: 'missing', missing: ['screen', 'accessibility'] })), ['install done', 'screen doing open', 'accessibility todo open']);
    assert.deepEqual(statuses(on({ phase: 'missing', missing: ['accessibility'] })), ['install done', 'screen done', 'accessibility doing open']);
  });

  it('asks again while a permission is under way, not during the install nor over a failure', () => {
    assert.equal(waitsForPermission(on({ phase: 'missing', missing: ['screen'] })), true);
    assert.equal(waitsForPermission(on({ phase: 'missing', missing: ['accessibility'] })), true);
    assert.equal(waitsForPermission(on({ phase: 'missing', missing: ['install'] })), false);
    assert.equal(waitsForPermission(on({ phase: 'installing', missing: ['install'] })), false);
    assert.equal(waitsForPermission(on({ phase: 'missing', missing: ['screen'], failure: 'it died' })), false);
  });
});

describe('while a card waits for the user', () => {
  it('the session is not shown waiting for the mouse it holds', () => {
    assert.equal(computerView('yes', on({ phase: 'waiting', holder: 's', card })), 'live');
    assert.equal(phaseWord(on({ phase: 'waiting', holder: 's', card })), 'asking');
    assert.equal(phaseWord(on({ phase: 'waiting', holder: 'other' })), 'waiting');
    assert.equal(phaseWord(on({ phase: 'paused', holder: 's', card })), 'paused');
    assert.equal(phaseWord(on({ phase: 'acting' })), 'acting');
  });
});

describe('the session of the bar at the top', () => {
  it('none while nobody has the mouse, is paused or asks', () => {
    assert.equal(barSession({}), null);
    assert.equal(barSession({ a: on(), b: on({ on: false, phase: 'off', holder: null }) }), null);
  });

  it('the one with the mouse, not the one waiting for it', () => {
    assert.equal(barSession({ a: on({ phase: 'waiting', holder: 'b' }), b: on({ phase: 'acting', holder: 'b' }) }), 'b');
  });

  it('the paused one, even without the mouse, and the one that asks before it', () => {
    assert.equal(barSession({ a: on({ phase: 'paused' }) }), 'a');
    assert.equal(barSession({ a: on({ phase: 'paused' }), b: on({ phase: 'waiting', holder: 'b', card }) }), 'b');
  });
});

describe('a click on the bar', () => {
  it('shows the session’s Mac apps, whatever lies over the sessions', async () => {
    const stored = new Map<string, string>();
    Object.defineProperty(globalThis, 'localStorage', {
      configurable: true,
      value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
    });
    const { useSessions } = await import('./sessions.ts');
    useSessions.setState({ send: () => true, sessions: { s: session() }, openIds: ['s'], columns: [['s']], selectedId: 's', panelView: 'thread', settingsOpen: true, launcherOpen: true, view: 'dashboards' });

    goToComputer('s', useSessions.getState);

    const { settingsOpen, launcherOpen, view, selectedId, panelView } = useSessions.getState();
    assert.deepEqual({ settingsOpen, launcherOpen, view, selectedId, panelView }, { settingsOpen: false, launcherOpen: false, view: 'focus', selectedId: 's', panelView: 'computer' });
  });
});
