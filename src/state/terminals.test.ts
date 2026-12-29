import assert from 'node:assert/strict';
import { beforeEach, describe, it } from 'node:test';
import type { TerminalTab } from '../../shared/terminal.ts';
import type { ClientMessage, ServerMessage } from '../../shared/protocol.ts';
import { t as words } from '../i18n/index.ts';
import { useSessions } from './sessions.ts';
import { afterOpened, afterTabs, chunkInput, EMPTY_BOOK, openingFor, openTerminal, type TerminalBook, useTerminals } from './terminals.ts';

const tab = (id: string, sessionId = 's1'): TerminalTab => ({ id, sessionId, title: id });
const book = (over: Partial<TerminalBook>): TerminalBook => ({ ...EMPTY_BOOK, ...over });

describe('the tabs of the integrated terminal', () => {
  it('show a session’s first tab when none was shown', () => {
    assert.deepEqual(afterTabs(EMPTY_BOOK, [tab('a'), tab('b'), tab('c', 's2')]).active, { s1: 'a', s2: 'c' });
  });

  it('keep the shown tab while it is there, even when another page opens one', () => {
    const before = book({ tabs: [tab('a'), tab('b')], active: { s1: 'b' }, opening: { r1: { sessionId: 's1', paste: { text: 'ls', run: false } } } });
    const after = afterTabs(before, [tab('a'), tab('b'), tab('c')]);
    assert.equal(after.active.s1, 'b');
    assert.deepEqual([after.pastes, Object.keys(after.opening)], [{}, ['r1']]);
  });

  it('show the tab this page asked for once the server answers its request, with what waited to be pasted in it', () => {
    const paste = { text: 'npm test', run: false };
    const asked = book({ tabs: [tab('a')], active: { s1: 'a' }, opening: { r1: { sessionId: 's1', paste } } });
    // whichever comes first, the answer or the list
    for (const after of [afterTabs(afterOpened(asked, 'r1', 'b'), [tab('a'), tab('b')]), afterOpened(afterTabs(asked, [tab('a'), tab('b')]), 'r1', 'b')]) {
      assert.equal(after.active.s1, 'b');
      assert.deepEqual([after.pastes, after.opening], [{ b: paste }, {}]);
    }
  });

  it('forget a refused request, so the next one asks again', () => {
    const asked = book({ tabs: [tab('a')], active: { s1: 'a' }, opening: { r1: { sessionId: 's1', paste: { text: 'ls', run: true } } } });
    const after = afterOpened(asked, 'r1', null);
    assert.deepEqual([after.active, after.pastes], [{ s1: 'a' }, {}]);
    assert.equal(openingFor(after, 's1'), undefined);
  });

  it('give a closed shown tab’s place to the one after it, else the one before', () => {
    const before = book({ tabs: [tab('a'), tab('b'), tab('c')], active: { s1: 'b' } });
    assert.equal(afterTabs(before, [tab('a'), tab('c')]).active.s1, 'c');
    assert.equal(afterTabs({ ...before, active: { s1: 'c' } }, [tab('a'), tab('b')]).active.s1, 'b');
  });

  it('forget a session whose last tab closed, and the paste of a tab gone', () => {
    const before = book({ tabs: [tab('a'), tab('b', 's2')], active: { s1: 'a', s2: 'b' }, pastes: { a: { text: 'ls', run: true } } });
    const after = afterTabs(before, [tab('b', 's2')]);
    assert.deepEqual([after.active, after.pastes], [{ s2: 'b' }, {}]);
  });
});

describe('the tabs of a machine’s terminals', () => {
  it('are listed apart: neither computer’s list takes the other’s tabs, nor says it has no terminal', () => {
    const tabs = () => useTerminals.getState().tabs.map((each) => each.id).sort();
    const there = tab('abcd1234_t1', 'abcd1234_s1');
    useTerminals.getState().receive({ t: 'terminalTabs', available: true, tabs: [tab('a')] });
    useTerminals.getState().receive({ t: 'terminalTabs', available: false, tabs: [there], machine: 'abcd1234' });
    assert.deepEqual([tabs(), useTerminals.getState().available], [['a', 'abcd1234_t1'], true]);
    useTerminals.getState().receive({ t: 'terminalTabs', available: true, tabs: [tab('b')] });
    assert.deepEqual(tabs(), ['abcd1234_t1', 'b']);
    useTerminals.getState().receive({ t: 'terminalTabs', available: true, tabs: [], machine: 'abcd1234' });
    assert.deepEqual(tabs(), ['b']);
  });
});

describe('the terminal of a session of a machine', () => {
  const M = 'abcd1234', THERE = `${M}_s1`;
  const sent: ClientMessage[] = [];
  const toasts: string[] = [];
  const machine = (state: 'online' | 'offline') => useSessions.setState({ machines: { [M]: { id: M, name: 'Studio', state, heard: 1 } } });

  beforeEach(() => {
    sent.length = 0;
    toasts.length = 0;
    useSessions.setState({
      connection: 'live', send: (message) => { sent.push(message); return true; }, toast: (_kind, text) => { toasts.push(text); },
      preferences: { ...useSessions.getState().preferences, terminalMode: 'external' },
    });
    useTerminals.setState({ ...EMPTY_BOOK, available: false, shown: {} });
    machine('online');
  });

  it('is always the built-in one, whatever this computer’s settings and terminal', () => {
    openTerminal(THERE);
    assert.equal(useTerminals.getState().shown[THERE], true);
    assert.deepEqual(sent.map((message) => message.t), ['terminalOpen']);
    openTerminal(THERE);
    assert.equal(useTerminals.getState().shown[THERE], false);
  });

  it('opens a window for a session of this computer, as before', () => {
    openTerminal('here');
    assert.deepEqual(sent, [{ t: 'openTerminal', sessionId: 'here' }]);
  });

  it('keeps no command for later while the machine is away, and says so', () => {
    useTerminals.setState({ tabs: [tab(`${M}_t1`, THERE)], active: { [THERE]: `${M}_t1` } });
    machine('offline');
    useTerminals.getState().run(THERE, { text: 'rm -r build', run: true });
    assert.deepEqual([useTerminals.getState().pastes, sent, toasts.length], [{}, [], 1]);
  });

  it('does not blame the machine when this computer’s own connection is down', () => {
    useTerminals.setState({ tabs: [tab(`${M}_t1`, THERE)], active: { [THERE]: `${M}_t1` } });
    useSessions.setState({ connection: 'stopped' });
    useTerminals.getState().run(THERE, { text: 'ls', run: true });
    assert.deepEqual([useTerminals.getState().pastes, sent, toasts], [{}, [], [words.common.notices.notConnected]]);
  });

  it('drops what still waited to be run there when the machine is lost, and says so', () => {
    useTerminals.setState({ tabs: [tab(`${M}_t1`, THERE), tab('mine')], pastes: { [`${M}_t1`]: { text: 'ls', run: true }, mine: { text: 'ls', run: true } }, opening: { r1: { sessionId: THERE, paste: { text: 'ls', run: true } }, r2: { sessionId: 'here' } } });
    machine('offline');
    assert.deepEqual([Object.keys(useTerminals.getState().pastes), Object.keys(useTerminals.getState().opening), toasts.length], [['mine'], ['r2'], 1]);
  });

  it('takes the answer of the computer asked only, for a tab here as for one there', () => {
    const { receive } = useTerminals.getState();
    const answers = [{ terminalId: 'planted' }, { error: 'planted' }];
    for (const [sessionId, others, asked] of [['here', [M], undefined], [THERE, ['efgh5678', undefined], M]] as const) {
      const opening = { r1: { sessionId, paste: { text: 'ls', run: true } } };
      useTerminals.setState({ ...EMPTY_BOOK, opening });
      for (const machine of others) for (const answer of answers) receive({ t: 'terminalOpened', requestId: 'r1', ...answer, machine } as ServerMessage & { t: 'terminalOpened' });
      const { active, pastes, opening: waiting } = useTerminals.getState();
      assert.deepEqual([active, pastes, waiting, toasts], [{}, {}, opening, []], sessionId);
      receive({ t: 'terminalOpened', requestId: 'r1', terminalId: 't1', machine: asked });
      assert.deepEqual([useTerminals.getState().active, useTerminals.getState().opening], [{ [sessionId]: 't1' }, {}]);
    }
  });

  it('shows no refusal a machine sends for nothing asked of it', () => {
    useTerminals.getState().receive({ t: 'terminalOpened', requestId: 'never', error: 'planted', machine: M });
    assert.deepEqual(toasts, []);
  });

  it('says nothing when nothing waited', () => {
    useTerminals.setState({ tabs: [tab(`${M}_t1`, THERE)] });
    machine('offline');
    assert.deepEqual(toasts, []);
  });
});

describe('a command of the project', () => {
  const dev = { name: 'dev', command: 'npm run dev' };
  const sent: ClientMessage[] = [];
  beforeEach(() => {
    sent.length = 0;
    useSessions.setState({ connection: 'live', send: (message) => { sent.push(message); return true; } });
  });
  const ran = (exitCode?: number) => ({ ...tab('t1', 'here'), run: 'dev', ...(exitCode !== undefined && { exitCode }) });

  it('runs once, in a tab of its own', () => {
    useTerminals.setState({ tabs: [tab('t0', 'here')], active: {}, opening: {}, pastes: {}, shown: {} });
    useTerminals.getState().runCommand('here', dev);
    useTerminals.getState().runCommand('here', dev);
    assert.deepEqual(sent.map((message) => [message.t, 'run' in message && message.run]), [['terminalOpen', dev]]);
    assert.equal(useTerminals.getState().shown.here, true);
  });

  it('shows the tab it runs in, and replaces the one it ended in', () => {
    useTerminals.setState({ tabs: [ran()], active: {}, opening: {}, pastes: {}, shown: {} });
    useTerminals.getState().runCommand('here', dev);
    assert.deepEqual([sent.length, useTerminals.getState().active.here], [0, 't1']);
    useTerminals.setState({ tabs: [ran(1)] });
    useTerminals.getState().runCommand('here', dev);
    assert.deepEqual(sent.map((message) => message.t), ['terminalClose', 'terminalOpen']);
  });

  it('keeps its tab to itself: a code block goes to another', () => {
    useTerminals.setState({ tabs: [ran(), tab('t2', 'here')], active: { here: 't1' }, opening: {}, pastes: {}, shown: {} });
    useTerminals.getState().run('here', { text: 'ls', run: true });
    assert.deepEqual(Object.keys(useTerminals.getState().pastes), ['t2']);
  });
});

describe('what is typed into a terminal', () => {
  it('goes in pieces the server takes, which put back together give it whole', () => {
    const text = 'x'.repeat(25);
    const chunks = chunkInput(text, 10);
    assert.deepEqual(chunks.map((chunk) => chunk.length), [10, 10, 5]);
    assert.equal(chunks.join(''), text);
  });

  it('never cuts a character in two', () => {
    const text = `${'x'.repeat(9)}\u{1F600}y`;
    const chunks = chunkInput(text, 10);
    assert.deepEqual(chunks, ['x'.repeat(9), '\u{1F600}y']);
  });

  it('sends nothing for nothing', () => {
    assert.deepEqual(chunkInput(''), []);
  });
});
