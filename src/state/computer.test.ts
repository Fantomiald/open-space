import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { ComputerState } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { barSession, computerView, hasComputerTab, maySwitch, phaseWord, goToComputer, keysOf, linesOf, seesComputer, setupSteps, showsPicture, tabSignal, waitsForPermission } from './computer.ts';

const session = (more: Partial<SessionInfo> = {}) => ({ id: 's', name: 'Ada', ...more }) as SessionInfo;
const on = (more: Partial<ComputerState> = {}): ComputerState => ({ on: true, phase: 'ready', app: null, card: null, holder: null, hidden: null, missing: [], host: 'Snowkite', ...more });

describe('who may have the switch of the Mac’s apps', () => {
  it('a session the user opened', () => assert.equal(maySwitch(session()), true));

  it('not a trigger’s, a pipeline’s, another agent’s, one on another agent, one of another computer, nor in an untrusted folder', () => {
    for (const more of [{ trigger: {} }, { team: {} }, { spawned: true }, { fromRun: true }, { provider: 'codex' }, { machine: 'abcdefgh' }, { untrusted: true }]) {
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

const card = { id: 'c', app: { bundleId: 'com.apple.TextEdit', name: 'TextEdit' }, once: false, reason: 'new' as const, always: true, asked: { kind: 'look' as const } };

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

  it('then has one permission under way, the only one at hand', () => {
    assert.deepEqual(statuses(on({ phase: 'missing', missing: ['screen', 'accessibility'] })), ['install done', 'screen doing open', 'accessibility todo']);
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

describe('what a card says the agent would send', () => {
  it('gives each line, and whether Return follows it', () => {
    assert.deepEqual(linesOf('ls'), [{ text: 'ls', entered: false }]);
    assert.deepEqual(linesOf('ls\n'), [{ text: 'ls', entered: true }]);
    assert.deepEqual(linesOf('a\n\nb'), [{ text: 'a', entered: true }, { text: '', entered: true }, { text: 'b', entered: false }]);
    assert.deepEqual(linesOf('\n'), [{ text: '', entered: true }]);
    assert.equal(linesOf('').length, 1);
  });

  it('draws a chord as the keys of the Mac', () => {
    assert.deepEqual(keysOf('cmd+shift+s'), ['⌘', '⇧', 'S']);
    assert.deepEqual(keysOf('Return'), ['↵']);
  });
});

describe('the tab, seen from another one', () => {
  it('says when the agent acts, and when it waits for the user', () => {
    assert.equal(tabSignal(undefined), 'quiet');
    assert.equal(tabSignal(on()), 'quiet');
    assert.equal(tabSignal(on({ on: false, phase: 'paused' })), 'quiet');
    assert.equal(tabSignal(on({ phase: 'waiting' })), 'quiet');
    assert.equal(tabSignal(on({ phase: 'acting' })), 'acting');
    assert.equal(tabSignal(on({ phase: 'paused' })), 'quiet');
    assert.equal(tabSignal(on({ card })), 'asks');
  });
});

describe('the bar at the top', () => {
  it('is not over the Mac apps it would lead to', () => {
    const page = { view: 'focus' as const, settingsOpen: false, automataOpen: false, teamsOpen: false, recapOpen: false, addons: null, selectedId: 's', panelView: 'computer' as const };
    assert.equal(seesComputer(page, 's'), true);
    assert.equal(seesComputer(page, 'other'), false);
    assert.equal(seesComputer({ ...page, settingsOpen: true }, 's'), false);
    assert.equal(seesComputer({ ...page, panelView: 'thread' }, 's'), false);
  });
});
