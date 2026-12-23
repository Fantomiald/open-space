import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, it } from 'node:test';
import type { AttentionKind, PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import { session, standInMachine, until, type StandIn } from './fixtures/stand-in-machine.ts';
import { MachineRelays } from './machine-relays.ts';
import { Machines } from './machines.ts';
import { notificationText } from './notifier.ts';
import { pushPayload } from './push.ts';

const TIMING = { pingMs: 30, deadMs: 120, minRetryMs: 5, maxRetryMs: 40 };

let folder: string, id: string;
let machine: StandIn;
let machines: Machines;
let relays: MachineRelays;
let told: { kind: AttentionKind; session: SessionInfo }[];

const prompt = (requestId: string, more: Partial<PermissionPrompt> = {}): PermissionPrompt => ({ requestId, who: 'chef', tool: 'Bash', detail: 'make deploy', canAlways: false, ...more });
const questions = [{ question: 'Which one?', header: 'Pick', multiSelect: false, options: [] }];
const kinds = () => told.map((each) => each.kind);
const pause = () => new Promise((resolve) => setTimeout(resolve, 40));
const online = () => until(() => relays.list()[0]?.state === 'online', 'online');

/** what the machine now says of a session, kept for the next snapshot and told to who is connected */
function change(sessionId: string, more: Partial<SessionInfo>) {
  const info = { ...machine.sessions.get(sessionId)!.info, ...more };
  machine.sessions.get(sessionId)!.info = info;
  machine.raw(JSON.stringify({ t: 'session', session: info }));
}
/** the same while the link is down: only the next snapshot says it */
async function whileCut(run: () => void) {
  machine.cut();
  await until(() => relays.list()[0]?.state !== 'online', 'offline');
  run();
  await online();
  await pause();
}
const open = () => new MachineRelays({ machines, version: '2.6.2', as: 'laptop', dial: machine.dial, timing: TIMING, pollMs: 5, onChange: () => {}, onAttention: (kind, info) => told.push({ kind, session: info }) });

beforeEach(async () => {
  folder = mkdtempSync(path.join(os.tmpdir(), 'machine-notices-'));
  machine = await standInMachine();
  machine.add(session('s1', { title: 'Fix the login', state: 'work' }));
  machines = new Machines(path.join(folder, 'machines.json'));
  ({ id } = await machines.pair({ link: machine.offer(), as: 'laptop', dial: machine.dial, pollMs: 5, onCode: () => { machine.approve(); } }));
  machines.rename(id, 'box');
  told = [];
  relays = open();
  await online();
});
afterEach(() => {
  relays.close();
  machine.close();
  rmSync(folder, { recursive: true, force: true });
});

describe('a session of a machine that starts to wait', () => {
  it('tells a permission once, with no page open here, the machine named in the title', async () => {
    change('s1', { state: 'perm', permissions: [prompt('r1')] });
    await until(() => told.length);
    change('s1', { state: 'perm', permissions: [prompt('r1')] });
    await pause();
    assert.deepEqual(kinds(), ['permission']);
    assert.equal(told[0]!.session.id, `${id}_s1`);
    assert.equal(notificationText(told[0]!.session, 'permission').title.startsWith('box · Fix the login '), true);
    assert.equal(relays.session(`${id}_s1`)?.title, 'box · Fix the login');
  });

  it('tells nothing again once the link is back, but what was asked meanwhile', async () => {
    change('s1', { state: 'perm', permissions: [prompt('r1')] });
    await until(() => told.length);
    await whileCut(() => {});
    assert.deepEqual(kinds(), ['permission']);
    await whileCut(() => change('s1', { permissions: [prompt('r1'), prompt('r2', { questions })] }));
    assert.deepEqual(kinds(), ['permission', 'question']);
  });

  it('tells a question for keys, an error and the end of a turn', async () => {
    change('s1', { state: 'perm', permissions: [prompt('r1', { tool: 'os-secret', secrets: ['TOKEN'] })] });
    await until(() => told.length === 1);
    change('s1', { state: 'work', permissions: [] });
    change('s1', { state: 'wait', turns: 1, lastMessage: 'Done.' });
    await until(() => told.length === 2);
    change('s1', { state: 'error', error: 'it broke' });
    await until(() => told.length === 3);
    change('s1', { state: 'error', error: 'it broke' });
    await pause();
    assert.deepEqual(kinds(), ['question', 'finished', 'error']);
  });

  it('says nothing of a turn the user stopped, nor of one that goes on with a queued message or a usage limit', async () => {
    machine.raw(JSON.stringify({ t: 'ev', sessionId: 's1', seq: 1, at: 1, ev: { k: 'end', ok: false, text: '', ms: 1, stopped: true } }));
    change('s1', { state: 'wait', turns: 1 });
    change('s1', { state: 'work' });
    change('s1', { state: 'wait', turns: 2, queued: [{ id: 'q1', text: 'and then' }] });
    change('s1', { state: 'work', queued: [] });
    change('s1', { state: 'wait', turns: 3, pausedUntil: 99 });
    await pause();
    assert.deepEqual(kinds(), []);
  });

  it('tells the end of a turn even when its count was published while it still worked', async () => {
    change('s1', { state: 'work', turns: 1 });
    change('s1', { state: 'wait', turns: 1 });
    await until(() => told.length);
    assert.deepEqual(kinds(), ['finished']);
  });

  it('tells a turn that ended while the link was down, also of a session it had not seen', async () => {
    await whileCut(() => {
      change('s1', { state: 'wait', turns: 1 });
      machine.add(session('s2', { state: 'wait', turns: 1 }));
    });
    assert.deepEqual(kinds(), ['finished', 'finished']);
  });

  it('at its own start tells what still asks, not what ended before', async () => {
    relays.close();
    machine.add(session('old', { state: 'wait', turns: 4 }));
    machine.add(session('broken', { state: 'error', error: 'long ago' }));
    change('s1', { state: 'perm', permissions: [prompt('r1')] });
    told = [];
    relays = open();
    await online();
    await until(() => told.length);
    await pause();
    assert.deepEqual(kinds(), ['permission']);
  });

  it('cannot be crashed or flooded by the words of a machine', async () => {
    change('s1', { title: `a\0b\nc${'x'.repeat(5000)}`, state: 'perm', permissions: [prompt('r1', { detail: `\0${'y'.repeat(50_000)}` })] });
    await until(() => told.length);
    const { title, permissions } = told[0]!.session;
    assert.equal(title!.length <= 100, true);
    assert.equal(/\p{Cc}/u.test(title!), false);
    assert.equal(permissions[0]!.detail.includes('\0'), false);
    assert.equal(permissions[0]!.detail.length <= 2000, true);
  });

  it('gives the phones a notice with no answer button', async () => {
    change('s1', { state: 'perm', permissions: [prompt('r1')] });
    await until(() => told.length);
    for (const detail of ['name', 'full'] as const) {
      const payload = pushPayload(relays.session(`${id}_s1`)!, 'permission', detail);
      assert.equal(payload.requestId, undefined);
      assert.match(JSON.stringify(payload), /box · Fix the login/);
    }
  });

  it('raises a bounded number at once, however many sessions a machine makes up', async () => {
    for (let index = 0; index < 60; index++) {
      machine.raw(JSON.stringify({ t: 'session', session: session(`n${index}`, { state: 'perm', permissions: [prompt(`r${index}`)] }) }));
    }
    await until(() => relays.session(`${id}_n59`));
    assert.equal(told.length, 20);
  });

  it('forgets a machine that is removed', async () => {
    relays.remove(id);
    assert.equal(relays.session(`${id}_s1`), undefined);
  });
});
