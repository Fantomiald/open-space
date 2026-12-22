import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { WebSocketServer } from 'ws';
import type { SimulatorState } from '../shared/simulator.ts';
import { copyName, parseDevices, type Ran, type Run, type SimulatorHost, Simulators } from './simulators.ts';

const PRO = '63F13C38-35F0-47CA-8C5B-272A9AEEFB1F', PLUS = 'F9B0A29E-ECE3-43A4-BA4E-E558411CD810', PAD = '4126D234-BB34-4EF3-B87F-828E307D8856', MADE = '11111111-2222-3333-4444-555555555555';
const base = mkdtempSync(path.join(os.tmpdir(), 'simulators-'));
const closing: (() => void)[] = [];
after(() => { for (const close of closing) close(); rmSync(base, { recursive: true, force: true, maxRetries: 10 }); });

const ok = (stdout = ''): Ran => ({ code: 0, stdout: Buffer.from(stdout), stderr: '' });
const type = (name: string) => `com.apple.CoreSimulator.SimDeviceType.${name.replaceAll(' ', '-')}`;

/** A computer with three devices: `simctl` as Open Space calls it, and what it was asked. */
function fakeMac(on: string[] = []) {
  const booted = new Set(on);
  const asked: string[] = [];
  const inputs: string[] = [];
  const extra: { udid: string; name: string }[] = [];
  const answers: Partial<Record<string, Ran>> = {};
  const device = (udid: string, name: string) => ({ udid, name, state: booted.has(udid) ? 'Booted' : 'Shutdown', deviceTypeIdentifier: type(name) });
  const list = () => JSON.stringify({ devices: {
    'com.apple.CoreSimulator.SimRuntime.iOS-26-5': [device(PLUS, 'iPhone 17 Pro')],
    'com.apple.CoreSimulator.SimRuntime.watchOS-12-0': [device('W', 'Apple Watch')],
    'com.apple.CoreSimulator.SimRuntime.iOS-27-3': [device(PAD, 'iPad mini'), device(PRO, 'iPhone 18 Pro'), ...extra.map((each) => device(each.udid, each.name))],
  } });
  const run: Run = async (program, args, options) => {
    const [tool, verb, udid] = args;
    asked.push([path.basename(program), ...args].join(' '));
    if (options?.input) inputs.push(options.input);
    if (verb === 'bootstatus' && args.includes('-b')) booted.add(udid);
    const planned = answers[tool === 'simctl' ? verb : tool] ?? answers[path.basename(program)];
    if (planned) return planned;
    if (tool !== 'simctl') return ok();
    if (verb === 'list') return ok(list());
    if (verb === 'shutdown') booted.delete(udid);
    if (verb === 'create') { extra.push({ udid: MADE, name: udid }); return ok(`${MADE}\n`); }
    return ok();
  };
  return { run, asked, inputs, booted, answers };
}

/** The process that shows the devices: their size, and what is sent to them. */
async function fakeHost() {
  const sent: { tag: number; body: Record<string, unknown> }[] = [];
  let gone = () => {};
  let starts = 0;
  const server = http.createServer((req, res) => {
    if (req.url?.endsWith('/config')) { res.end(JSON.stringify({ width: 1206, height: 2622, orientation: 'portrait' })); return; }
    res.writeHead(200, { 'Content-Type': 'multipart/x-mixed-replace; boundary=frame' }).write('--frame');
  });
  const sockets = new WebSocketServer({ server });
  sockets.on('connection', (socket) => socket.on('message', (data: Buffer) => sent.push({ tag: data[0], body: JSON.parse(data.subarray(1).toString()) as Record<string, unknown> })));
  await new Promise<void>((resolve) => { server.listen(0, '127.0.0.1', resolve); });
  closing.push(() => { for (const socket of sockets.clients) socket.terminate(); server.closeAllConnections(); server.close(); });
  const host: SimulatorHost = {
    start: async (onGone) => { starts++; gone = onGone; return `http://127.0.0.1:${(server.address() as AddressInfo).port}`; },
    stop: () => { starts--; },
  };
  return { host, sent, crash: () => gone(), running: () => starts };
}

async function setup({ on = [] as string[], platform = 'darwin' as NodeJS.Platform, arch = 'arm64', name = '' } = {}) {
  const mac = fakeMac(on), shown = await fakeHost();
  const file = path.join(base, `${name || Math.random()}.json`);
  const states: (SimulatorState | null)[] = [];
  const simulators = new Simulators({ platform, arch, file, host: shown.host, run: mac.run, onState: (_id, state) => states.push(state), onSupport: () => {}, log: () => {}, pause: async () => {} });
  await simulators.init();
  return { simulators, mac, shown, states, file, saved: () => JSON.parse(readFileSync(file, 'utf8')) as { owned: { udid: string }[]; last: string } };
}

const settle = async (until: () => boolean) => { for (let tries = 0; tries < 200 && !until(); tries++) await new Promise((resolve) => setTimeout(resolve, 5)); };

describe('the devices', () => {
  it('lists the iPhones and iPads, the newest iOS first, iPhones before iPads', async () => {
    const devices = parseDevices((await fakeMac().run('xcrun', ['simctl', 'list'])).stdout.toString());
    assert.deepEqual(devices.map(({ name, version, family }) => [name, version, family]), [['iPhone 18 Pro', 'iOS 27.3', 'iphone'], ['iPad mini', 'iOS 27.3', 'ipad'], ['iPhone 17 Pro', 'iOS 26.5', 'iphone']]);
  });

  it('names a copy after its model, with the next number free', () => {
    assert.equal(copyName('iPhone 17', ['iPhone 17']), 'iPhone 17 (2)');
    assert.equal(copyName('iPhone 17 (2)', ['iPhone 17', 'iPhone 17 (2)']), 'iPhone 17 (3)');
  });
});

describe('whether simulators run here', () => {
  it('says why not, and looks for Xcode without xcrun when there are no developer tools', async () => {
    assert.equal((await setup({ platform: 'win32' })).simulators.support, 'notMac');
    assert.equal((await setup({ arch: 'x64' })).simulators.support, 'intel');
    const { simulators, mac } = await setup();
    assert.equal(simulators.support, 'ready');
    mac.asked.length = 0;
    mac.answers['xcode-select'] = { code: 2, stdout: Buffer.alloc(0), stderr: '' };
    assert.equal(await simulators.check(), 'noXcode');
    assert.deepEqual(mac.asked, ['xcode-select -p'], 'xcrun would open macOS’s install window');
    await assert.rejects(simulators.start('s1', PRO), /noXcode/);
  });
});

describe('a session’s simulator', () => {
  it('boots a device that is off, shows it, and shuts it down with the session', async () => {
    const { simulators, mac, shown, states, saved } = await setup();
    await simulators.start('s1', PRO);
    assert.deepEqual(states.map((state) => state && [state.phase, state.step]), [['starting', 'boot'], ['starting', 'picture'], ['live', 'picture']]);
    assert.deepEqual(states.at(-1)?.size, { width: 1206, height: 2622 });
    assert.equal(states.at(-1)?.owned, true);
    assert.deepEqual(saved().owned.map((each) => each.udid), [PRO]);
    await simulators.stop('s1');
    assert.equal(states.at(-1), null);
    assert.equal(mac.booted.has(PRO), false);
    assert.deepEqual(saved().owned, []);
    assert.equal(shown.running(), 0, 'nothing left to show: its process stops');
  });

  it('never shuts down a device that was already on', async () => {
    const { simulators, mac, saved } = await setup({ on: [PRO] });
    await simulators.start('s1', PRO);
    assert.equal(simulators.states().s1.owned, false);
    await simulators.stop('s1');
    assert.equal(mac.booted.has(PRO), true);
    assert.ok(!mac.asked.some((each) => /simctl (?:bootstatus|shutdown)/.test(each)));
    assert.deepEqual(saved().owned, []);
  });

  it('keeps a device to one session, and makes a copy of its model for another', async () => {
    const { simulators, mac } = await setup();
    await simulators.start('s1', PRO);
    await assert.rejects(simulators.start('s2', PRO), /another session/);
    await simulators.act('s2', { kind: 'copy', udid: PRO });
    assert.equal(simulators.states().s2.udid, MADE);
    assert.ok(mac.asked.includes(`xcrun simctl create iPhone 18 Pro (2) ${type('iPhone 18 Pro')} com.apple.CoreSimulator.SimRuntime.iOS-27-3`));
    const devices = await simulators.devices();
    assert.deepEqual(devices.map(({ udid, sessionId }) => [udid, sessionId]).filter(([, holder]) => holder), [[PRO, 's1'], [MADE, 's2']]);
    simulators.shutdown();
  });

  it('changes device: the one before goes down', async () => {
    const { simulators, mac } = await setup();
    await simulators.start('s1', PRO);
    await simulators.start('s1', PLUS);
    assert.deepEqual([...mac.booted], [PLUS]);
    await simulators.stop('s1');
  });

  it('says a boot that fails, and shuts the device down if it is stopped meanwhile', async () => {
    const { simulators, mac } = await setup();
    mac.answers.bootstatus = { code: 1, stdout: Buffer.alloc(0), stderr: 'timeout' };
    await simulators.start('s1', PRO);
    assert.deepEqual([simulators.states().s1.phase, simulators.states().s1.failure?.reason], ['failed', 'timeout']);
    mac.answers.bootstatus = undefined;
    await simulators.start('s1', PRO);
    assert.deepEqual([simulators.states().s1.phase, simulators.states().s1.owned], ['live', true], 'started again, it is still ours');
    const starting = simulators.start('s2', PLUS);
    await settle(() => !!simulators.states().s2);
    await simulators.stop('s2');
    await starting;
    assert.equal(simulators.states().s2, undefined);
    assert.equal(mac.booted.has(PLUS), false);
    await simulators.stop('s1');
  });

  it('notices a device turned off elsewhere, and a picture that stops', async () => {
    const { simulators, mac, shown } = await setup();
    await simulators.start('s1', PRO);
    mac.booted.delete(PRO);
    await simulators.lookForOff();
    assert.equal(simulators.states().s1.failure?.reason, 'off');
    await simulators.start('s1', PRO);
    shown.crash();
    assert.equal(simulators.states().s1.failure?.reason, 'picture');
    await simulators.stop('s1');
  });

  it('shuts down at start what a crash left on, not what an earlier start of the computer did', async () => {
    const file = path.join(base, 'left.json');
    writeFileSync(file, JSON.stringify({ owned: [{ udid: PRO, at: Date.now() }, { udid: PLUS, at: 1 }], last: PRO }));
    const { mac, simulators } = await setup({ on: [PRO, PLUS], name: 'left' });
    assert.deepEqual([...mac.booted], [PLUS]);
    assert.equal((await simulators.devices()).find((each) => each.last)?.udid, PRO);
  });
});

describe('what is done in it', () => {
  it('sends touches on the upright screen, turned or not, and the home swipe with its edge', async () => {
    const { simulators, shown } = await setup();
    await simulators.start('s1', PRO);
    await simulators.input('s1', { kind: 'touch', type: 'begin', x: 0.25, y: 0.95 });
    await simulators.act('s1', { kind: 'rotate' });
    await simulators.input('s1', { kind: 'touch', type: 'begin', x: 0.25, y: 0.5 });
    await settle(() => shown.sent.length === 3);
    assert.deepEqual(shown.sent, [
      { tag: 3, body: { type: 'begin', x: 0.25, y: 0.95, edge: 3 } },
      { tag: 7, body: { orientation: 'landscape_left' } },
      { tag: 3, body: { type: 'begin', x: 0.5, y: 0.75 } },
    ]);
    assert.deepEqual(simulators.agentSize('s1'), { width: 1000, height: 460 });
    await simulators.stop('s1');
  });

  it('types a US keyboard’s text as keys, and pastes the rest', async () => {
    const { simulators, shown, mac } = await setup();
    await simulators.start('s1', PRO);
    await simulators.input('s1', { kind: 'text', text: 'a' });
    await settle(() => shown.sent.length === 2);
    assert.deepEqual(shown.sent.splice(0).map(({ body }) => [body.type, body.usage]), [['down', 4], ['up', 4]]);
    await simulators.input('s1', { kind: 'text', text: 'été' });
    await settle(() => shown.sent.length === 4);
    assert.deepEqual(mac.inputs, ['été']);
    assert.ok(mac.asked.some((each) => each.startsWith(`xcrun devicectl device pasteboard copy --device ${PRO}`)));
    assert.deepEqual(shown.sent.map(({ body }) => [body.type, body.usage]), [['down', 0xe3], ['down', 0x19], ['up', 0x19], ['up', 0xe3]]);
    await simulators.stop('s1');
  });

  it('shows the user where the agent touches, never where they do', async () => {
    const { simulators, shown } = await setup();
    await simulators.start('s1', PRO);
    await simulators.input('s1', { kind: 'touch', type: 'begin', x: 0.1, y: 0.1 });
    assert.equal(simulators.states().s1.pointer, null);
    await simulators.touch('s1', 0.4, 0.6);
    assert.deepEqual([simulators.states().s1.act, simulators.states().s1.pointer], ['touch', { x: 0.4, y: 0.6, touches: 1 }]);
    await settle(() => shown.sent.length === 3);
    assert.deepEqual(shown.sent.slice(1).map(({ body }) => body.type), ['begin', 'end']);
    await simulators.stop('s1');
    await assert.rejects(simulators.touch('s1', 0.4, 0.6), /no simulator/);
  });
});
