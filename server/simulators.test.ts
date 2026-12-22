import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { WebSocket, WebSocketServer } from 'ws';
import type { SimulatorState } from '../shared/simulator.ts';
import { hostEnvironment } from './app-port.ts';
import { copyName, parseDevices, type Ran, type Run, type SimulatorHost, simulatorHost, Simulators } from './simulators.ts';

const PRO = 'AAAAAAAA-0000-0000-0000-000000000001', PLUS = 'AAAAAAAA-0000-0000-0000-000000000002', PAD = 'AAAAAAAA-0000-0000-0000-000000000003', MADE = '11111111-2222-3333-4444-555555555555';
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
  /** the verbs of simctl that take a while, in milliseconds */
  const slow: Record<string, number> = {};
  const run: Run = async (program, args, options) => {
    const [tool, verb, udid] = args;
    if (slow[verb]) await new Promise((resolve) => setTimeout(resolve, slow[verb]));
    asked.push([path.basename(program), ...args].join(' '));
    if (options?.input) inputs.push(options.input);
    if (verb === 'bootstatus' && args.includes('-b')) booted.add(udid);
    const planned = answers[tool === 'simctl' ? verb : tool] ?? answers[path.basename(program)];
    if (planned) return planned;
    if (tool !== 'simctl') return ok();
    if (verb === 'list') return ok(list());
    if (verb === 'shutdown') booted.delete(udid);
    if (verb === 'delete') { extra.splice(extra.findIndex((each) => each.udid === udid), 1); return ok(); }
    if (verb === 'create') { extra.push({ udid: MADE, name: udid }); return ok(`${MADE}\n`); }
    return ok();
  };
  return { run, asked, inputs, booted, answers, slow, made: extra };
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
  const simulators = new Simulators({ platform, arch, file, host: shown.host, run: mac.run, runDetached: (program, args) => { void mac.run(program, args); }, onState: (_id, state) => states.push(state), onSupport: () => {}, log: () => {}, pause: async () => {} });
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

  it('shuts down what it booted when Open Space stops, and nothing else', async () => {
    const { simulators, mac } = await setup({ on: [PLUS] });
    await simulators.start('s1', PRO);
    await simulators.start('s2', PLUS);
    simulators.shutdown();
    assert.deepEqual([...mac.booted], [PLUS]);
    assert.deepEqual(simulators.states(), {});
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
    writeFileSync(file, JSON.stringify({ owned: [{ udid: PRO, at: Date.now() }, { udid: PLUS, at: 1 }, { udid: 'all', at: Date.now() }], last: PRO }));
    const { mac, simulators } = await setup({ on: [PRO, PLUS], name: 'left' });
    assert.ok(!mac.asked.includes('xcrun simctl shutdown all'), 'only a device’s identifier is ever shut down');
    assert.deepEqual([...mac.booted], [PLUS]);
    assert.equal((await simulators.devices()).find((each) => each.last)?.udid, PRO);
  });
});

describe('starts and stops that cross each other', () => {
  it('never gives one device to two sessions', async () => {
    const { simulators, mac } = await setup();
    mac.slow.shutdown = 20;
    await simulators.start('s1', PRO);
    const done = await Promise.allSettled([simulators.start('s1', PLUS), simulators.start('s2', PLUS)]);
    assert.deepEqual(done.map((each) => each.status).sort(), ['fulfilled', 'rejected']);
    assert.equal(Object.values(simulators.states()).filter((state) => state.udid === PLUS).length, 1);
    await Promise.all([simulators.stop('s1'), simulators.stop('s2')]);
    assert.deepEqual([...mac.booted], []);
  });

  it('keeps the last device picked, and leaves none on behind it', async () => {
    const { simulators, mac } = await setup();
    mac.slow.shutdown = 20;
    await simulators.start('s1', PRO);
    await Promise.all([simulators.start('s1', PLUS), simulators.start('s1', PAD)]);
    assert.equal(simulators.states().s1.udid, PAD);
    await simulators.stop('s1');
    assert.deepEqual([...mac.booted], []);
  });

  it('boots again a device that was going down, still ours, and lists it as off meanwhile', async () => {
    const { simulators, mac } = await setup();
    mac.slow.shutdown = 20;
    await simulators.start('s1', PRO);
    const stopping = simulators.stop('s1');
    assert.deepEqual((await simulators.devices()).filter((each) => each.last).map(({ booted, sessionId }) => [booted, sessionId]), [[false, null]]);
    await simulators.start('s1', PRO);
    await stopping;
    assert.deepEqual([simulators.states().s1.phase, simulators.states().s1.owned, mac.booted.has(PRO)], ['live', true, true]);
    await simulators.stop('s1');
    assert.equal(mac.booted.has(PRO), false);
  });

  it('shuts down a device stopped before its boot had begun', async () => {
    const { simulators, mac, saved } = await setup();
    mac.slow.bootstatus = 20;
    const starting = simulators.start('s1', PRO);
    await settle(() => !!simulators.states().s1);
    await simulators.stop('s1');
    await starting;
    assert.deepEqual([...mac.booted], []);
    assert.deepEqual(saved().owned, []);
  });

  it('gives up a start or a copy asked before the session stopped', async () => {
    const { simulators, mac } = await setup();
    mac.slow.list = 20;
    const starting = simulators.start('s1', PRO);
    await simulators.stop('s1');
    await starting;
    mac.slow.list = 0;
    mac.slow.create = 20;
    const copying = simulators.act('s1', { kind: 'copy', udid: PRO });
    await simulators.stop('s1');
    await copying;
    assert.deepEqual(simulators.states(), {});
    assert.deepEqual([...mac.booted], []);
    assert.deepEqual(mac.made, [], 'the device made for nobody goes');
  });

  it('leaves alone, at the next launch, a device the user turned on after Open Space stopped', async () => {
    const { simulators, mac, saved } = await setup({ name: 'quit' });
    await simulators.start('s1', PRO);
    simulators.shutdown();
    assert.deepEqual(saved().owned, []);
    const again = await setup({ on: [PRO], name: 'quit' });
    assert.equal(again.mac.booted.has(PRO), true);
    assert.equal(mac.booted.has(PRO), false);
  });

  it('does not call off a device started after the list it reads', async () => {
    const { simulators, mac } = await setup();
    await simulators.start('s1', PRO);
    const stale = await mac.run('xcrun', ['simctl', 'list']);
    mac.slow.list = 0;
    mac.answers.list = stale;
    const looking = simulators.lookForOff();
    mac.answers.list = undefined;
    await simulators.start('s2', PLUS);
    await looking;
    assert.equal(simulators.states().s2.phase, 'live');
    await Promise.all([simulators.stop('s1'), simulators.stop('s2')]);
  });
});

describe('the process that shows the devices', () => {
  it('stopped before it listens, tells who waits, and never stands for the next one', async () => {
    const script = path.join(base, 'host.mjs');
    writeFileSync(script, "setTimeout(() => process.send({ address: 'http://127.0.0.1/' + process.pid }), 30); setInterval(() => {}, 1000); process.on('disconnect', () => process.exit(0));");
    const host = simulatorHost(script);
    let gone = 0;
    const first = host.start(() => { gone++; });
    host.stop();
    await assert.rejects(first, /stopped/);
    const address = await host.start(() => { gone++; });
    const pid = Number(address.split('/').at(-1));
    assert.doesNotThrow(() => process.kill(pid, 0));
    host.stop();
    await settle(() => { try { process.kill(pid, 0); return false; } catch { return true; } });
    assert.throws(() => process.kill(pid, 0), 'no process is left behind');
    assert.equal(gone, 0, 'a stop asked for is no crash');
  });
});

describe('what the process of serve-sim serves', { skip: process.platform !== 'darwin' }, () => {
  it('only the picture, the size and the input of a device, behind its secret address, with none of the user’s keys', async () => {
    const host = simulatorHost(path.join(import.meta.dirname, 'simulator-host.ts'));
    const address = await host.start(() => {});
    try {
      const { origin } = new URL(address);
      const paths = ['', '/api', '/exec', '/ax', '/grid/api', `/helper/${PRO}/ax`, `/helper/${PRO}/screenshot`, `/helper/${PRO}/recording/start`, `/helper/${PRO}/../../exec`, '/helper/booted/config'];
      for (const each of paths) assert.equal((await fetch(address + each)).status, 404, each);
      assert.equal((await fetch(`${address}/exec`, { method: 'POST', body: '{"command":"id"}' })).status, 404);
      assert.equal((await fetch(`${origin}/helper/${PRO}/config`)).status, 404, 'without the secret address');
      const socket = new WebSocket(`${address.replace('http', 'ws')}/exec-ws`);
      assert.equal(await new Promise((resolve) => { socket.once('open', () => resolve('open')); socket.once('error', () => resolve('refused')); }), 'refused');
    } finally {
      host.stop();
    }
    assert.deepEqual(hostEnvironment({ PATH: '/bin', HOME: '/h', GH_TOKEN: 'x', ANTHROPIC_API_KEY: 'x', NODE_OPTIONS: '--import x' }), { PATH: '/bin', HOME: '/h' });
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

  it('pinches with a second finger that mirrors the first, turned or not, and presses the other buttons', async () => {
    const { simulators, shown } = await setup();
    await simulators.start('s1', PRO);
    await simulators.input('s1', { kind: 'pinch', type: 'begin', x: 0.25, y: 0.5 });
    await simulators.act('s1', { kind: 'lock' });
    await simulators.act('s1', { kind: 'volumeUp' });
    await simulators.act('s1', { kind: 'rotate' });
    await simulators.input('s1', { kind: 'pinch', type: 'move', x: 0.25, y: 0.5 });
    await settle(() => shown.sent.length === 5);
    assert.deepEqual(shown.sent.filter((each) => each.tag !== 7), [
      { tag: 5, body: { type: 'begin', x1: 0.25, y1: 0.5, x2: 0.75, y2: 0.5 } },
      { tag: 4, body: { button: 'lock' } },
      { tag: 4, body: { page: 12, usage: 233 } },
      { tag: 5, body: { type: 'move', x1: 0.5, y1: 0.75, x2: 0.5, y2: 0.25 } },
    ]);
    await simulators.stop('s1');
  });

  it('erases its own device once off, then starts it again, and never one turned on elsewhere', async () => {
    const { simulators, mac } = await setup();
    await simulators.start('s1', PRO);
    await simulators.erase('s1');
    assert.deepEqual([simulators.states().s1.phase, simulators.states().s1.owned], ['live', true]);
    const at = (verb: string) => mac.asked.findLastIndex((each) => each.includes(`${verb} ${PRO}`));
    assert.ok(at('shutdown') >= 0 && at('shutdown') < at('erase'), 'a device that is on cannot be erased');
    await simulators.stop('s1');
    mac.booted.add(PLUS);
    await simulators.start('s2', PLUS);
    await assert.rejects(simulators.erase('s2'), /elsewhere/);
    assert.ok(!mac.asked.some((each) => each.includes(`erase ${PLUS}`)));
    await simulators.stop('s2');
  });

  it('keeps a device being erased for its own session', async () => {
    const { simulators, mac } = await setup();
    await simulators.start('s1', PRO);
    mac.slow.erase = 60;
    const erased = simulators.erase('s1');
    assert.deepEqual([simulators.states().s1.phase, simulators.states().s1.step], ['starting', 'erase']);
    assert.equal((await simulators.devices()).find((each) => each.udid === PRO)?.sessionId, 's1');
    await assert.rejects(simulators.start('s2', PRO), /another session/);
    assert.notEqual(await simulators.ensure('s2'), PRO);
    await erased;
    assert.equal(simulators.states().s1.phase, 'live');
    await simulators.stop('s1');
    await simulators.stop('s2');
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
