import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { WebSocket, WebSocketServer } from 'ws';
import type { SimulatorState } from '../shared/simulator.ts';
import { type EmulatorControl, keyEvent, textEvent, touchEvent } from './android-control.ts';
import type { RecorderOptions } from './android-video.ts';
import { Emulators, madePoint } from './emulators.ts';
import type { ElementError, Ran, Run } from './simulators.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'emulators-'));
const closing: (() => void)[] = [];
after(() => { for (const close of closing) close(); rmSync(base, { recursive: true, force: true, maxRetries: 10 }); });
const said = (stdout: string | Buffer = '', code = 0): Ran => ({ code, stdout: Buffer.from(stdout), stderr: '' });
const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 1]);
const PIXEL = 'avd:Pixel', OTHER = 'avd:Other', EMPTY = 'avd:Empty';
const MISSING = 'system-images;android-35;default;arm64-v8a';
const settle = async (until: () => boolean) => { for (let tries = 0; tries < 200 && !until(); tries++) await new Promise((resolve) => setTimeout(resolve, 5)); };

/** A computer with an SDK, three emulators (one without its system image), and an `adb` that answers for those on. */
async function setup({ on = [] as string[], control = true, sdk = true, boots = true, listed = true, api = 36, down = { on: false } } = {}) {
  const home = mkdtempSync(path.join(base, 'home-')), root = path.join(home, 'sdk'), avds = path.join(home, 'avd');
  const write = (file: string, text = '') => { mkdirSync(path.dirname(file), { recursive: true }); writeFileSync(file, text); };
  if (sdk) { write(path.join(root, 'platform-tools', 'adb')); write(path.join(root, 'emulator', 'emulator')); }
  write(path.join(root, 'images', `android-${api}`, 'system.img'));
  for (const id of ['Pixel', 'Other', 'Empty']) {
    write(path.join(avds, `${id}.ini`), `path=${path.join(avds, `${id}.avd`)}\n`);
    write(path.join(avds, `${id}.avd`, 'config.ini'), `avd.ini.displayname=${id} 7\nimage.sysdir.1=${id === 'Empty' ? 'system-images/android-35/default/arm64-v8a/' : `images/android-${api}/`}\nhw.lcd.width=1080\nhw.lcd.height=2400\nhw.lcd.density=420\n`);
  }
  const running = new Map(on.map((avd, index) => [avd, `emulator-${5580 + index * 2}`]));
  const asked: string[] = [], launched: string[] = [], killed: string[] = [], sent: Buffer[] = [], turned: number[] = [], pasted: string[] = [];
  const screen = { rotation: 0, dump: '' };
  let fail: ((words: string) => void) | null = null;
  const run: Run = async (_program, args) => {
    const line = args.join(' ');
    asked.push(line);
    if (down.on) return said('', 1);
    if (line === 'devices') return said(`List of devices attached\n${[...running.values()].map((serial) => `${serial}\tdevice`).join('\n')}\n`);
    const [, serial, ...rest] = args, what = rest.join(' '), avd = [...running].find(([, each]) => each === serial)?.[0];
    if (!avd) return said('', 1);
    if (what === 'emu avd name') return said(`${avd}\r\nOK\r\n`);
    if (what === 'emu kill') { running.delete(avd); fail?.(''); return said('OK'); }
    if (what.includes('sys.boot_completed')) return said(boots ? '1\n' : '\n');
    if (what.includes('wm size')) return said(`Physical size: 1080x2400\nmCurrentRotation=ROTATION_${screen.rotation}\n`);
    if (what.includes('screencap')) return said(PNG);
    if (what.includes('uiautomator')) return said(screen.dump);
    return said();
  };
  const recorders: (RecorderOptions & { stopped: boolean })[] = [];
  const states: (SimulatorState | null)[] = [];
  const file = path.join(home, 'emulators.json');
  const env = { ANDROID_HOME: root, ANDROID_AVD_HOME: avds, SECRET_KEY: 'x' };
  const held = new Set<string>();
  const emulators = new Emulators({
    platform: 'linux', env, file, run, runDetached: (_program, args) => { killed.push(args.join(' ')); }, held: (id) => held.has(id),
    launch: (_program, args, given, onEnd) => { launched.push(args.join(' ')); assert.equal(given.SECRET_KEY, undefined); if (listed) running.set(args[1], 'emulator-5554'); fail = onEnd; return () => { killed.push('process'); setTimeout(() => { running.delete(args[1]); onEnd(''); }, 20); }; },
    record: (options) => { const each = { ...options, stopped: false }; recorders.push(each); return { stop: () => { each.stopped = true; } }; },
    connect: () => ({ input: (event: Buffer) => { sent.push(event); }, turn: async (degrees: number) => { turned.push(degrees); screen.rotation = degrees; }, paste: async (text: string) => { pasted.push(text); }, close: () => {} }) as unknown as EmulatorControl,
    onState: (_id, state) => states.push(state), onSupport: () => {}, log: () => {}, pause: () => new Promise((resolve) => setImmediate(resolve)),
  });
  // how to reach an emulator is read where it writes it: given here for all
  if (control) (emulators as unknown as { reach: () => unknown }).reach = () => ({ port: 1, token: 't' });
  await emulators.init();
  closing.push(() => emulators.shutdown());
  return { emulators, asked, launched, killed, running, sent, turned, pasted, screen, recorders, states, held, saved: () => JSON.parse(readFileSync(file, 'utf8')) as { owned: string[]; last: string }, fail: (words: string) => fail?.(words) };
}

describe('the Android emulators of this computer', () => {
  it('are listed with their Android, and without their image told not to start', async () => {
    const { emulators } = await setup({ on: ['Other'] });
    assert.deepEqual((await emulators.devices()).map(({ udid, name, version, booted, broken }) => [udid, name, version, booted, broken]), [[OTHER, 'Other 7', 'Android 16', true, undefined], [PIXEL, 'Pixel 7', 'Android 16', false, undefined], [EMPTY, 'Empty 7', 'Android 15', false, MISSING]]);
    await emulators.start('s1', EMPTY);
    assert.deepEqual(emulators.states().s1.failure, { reason: 'boot', detail: `system image missing: ${MISSING}` });
  });

  it('are none without the SDK, and `adb` is never started for nothing', async () => {
    const without = await setup({ sdk: false });
    assert.equal(without.emulators.support, 'noSdk');
    await assert.rejects(without.emulators.start('s1', PIXEL), /noSdk/);
    const { emulators, asked } = await setup();
    assert.deepEqual([emulators.support, asked], ['ready', []]);
  });
});

describe('a session’s emulator', () => {
  it('starts with no window, and goes off with the session only if it was started here', async () => {
    const { emulators, launched, running, saved } = await setup({ on: ['Other'] });
    await emulators.start('s1', PIXEL);
    assert.match(launched[0], /^-avd Pixel -no-window /);
    assert.deepEqual([emulators.states().s1.phase, emulators.states().s1.size, saved().owned], ['live', { width: 1080, height: 2400 }, ['Pixel']]);
    await assert.rejects(emulators.start('s2', PIXEL), /another session/);
    await emulators.start('s2', OTHER);
    await emulators.stop('s2');
    await emulators.stop('s1');
    assert.deepEqual([[...running.keys()], saved().owned, launched.length], [['Other'], [], 1]);
  });

  it('goes down with Atrium while it still starts, and is remembered in case it does not', async () => {
    const { emulators, killed, launched, saved } = await setup({ listed: false });
    void emulators.start('s1', PIXEL);
    await settle(() => launched.length === 1);
    emulators.shutdown();
    assert.deepEqual([killed, saved().owned], [['process'], ['Pixel']]);
  });

  it('is started again as its own once the first one is over', async () => {
    const { emulators, launched } = await setup({ listed: false });
    const first = emulators.start('s1', PIXEL);
    await settle(() => launched.length === 1);
    void emulators.stop('s1');
    const again = emulators.start('s1', PIXEL);
    await new Promise((resolve) => setTimeout(resolve, 5));
    assert.equal(launched.length, 1, 'not while the first one is still going');
    await settle(() => launched.length === 2);
    await emulators.stop('s1');
    await Promise.all([first, again]);
    assert.deepEqual([launched.length, emulators.states()], [2, {}]);
  });

  it('is shut down after a crash, and those of the user are not', async () => {
    const { emulators, running, asked } = await setup({ on: ['Pixel', 'Other'] });
    (emulators as unknown as { saved: object }).saved = { owned: ['Pixel'], last: 'Pixel' };
    await emulators.init();
    assert.deepEqual([...running.keys()], ['Other']);
    assert.equal(asked.filter((each) => each.endsWith('emu kill')).length, 1);
  });

  it('stopped before it answers, ends its process; refused by the emulator, says why', async () => {
    const { emulators, killed, launched, fail, running } = await setup({ boots: false });
    const starting = emulators.start('s1', PIXEL);
    await settle(() => launched.length === 1);
    await emulators.stop('s1');
    await starting;
    assert.deepEqual([[...running.keys()], killed, emulators.states()], [[], [], {}], 'by its name once it has one');
    const again = emulators.start('s1', PIXEL);
    await settle(() => launched.length === 2);
    fail('PANIC: Cannot find AVD system path');
    await again;
    assert.deepEqual([emulators.states().s1.phase, emulators.states().s1.failure], ['failed', { reason: 'boot', detail: 'PANIC: Cannot find AVD system path' }]);
  });

  it('may stand beside the iPhone of the session, in a place that is free', async () => {
    const { emulators, held } = await setup();
    assert.equal(await emulators.startBeside('s1', PIXEL), null, 'nothing to be beside');
    held.add('s1').add('s1.1');
    assert.equal(await emulators.startBeside('s1', PIXEL), 's1.2');
    await emulators.stopOne('s1.2');
  });
});

describe('what is done in it', () => {
  it('touches the screen as it was made, whichever way it is turned', async () => {
    assert.deepEqual([0, 1, 2, 3].map((quarters) => madePoint(quarters, { x: 0.25, y: 0.5 })), [{ x: 0.25, y: 0.5 }, { x: 0.5, y: 0.25 }, { x: 0.75, y: 0.5 }, { x: 0.5, y: 0.75 }]);
    const { emulators, sent, turned } = await setup();
    await emulators.start('s1', PIXEL);
    await emulators.input('s1', { kind: 'touch', type: 'begin', x: 0.5, y: 1 });
    assert.deepEqual(sent.pop(), touchEvent([{ x: 540, y: 2399, down: true }]));
    await emulators.act('s1', { kind: 'rotate' });
    assert.deepEqual([turned, emulators.states().s1.orientation], [[90], 'landscape_left']);
    await emulators.input('s1', { kind: 'pinch', type: 'end', x: 0.25, y: 0.5 });
    assert.deepEqual(sent.pop(), touchEvent([{ x: 540, y: 600, down: false }, { x: 540, y: 1800, down: false }]));
    await emulators.act('s1', { kind: 'back' });
    assert.deepEqual(sent.pop(), keyEvent('GoBack'));
    await emulators.stop('s1');
  });

  it('types plain letters as keys, and pastes the others', async () => {
    const { emulators, sent, pasted, asked } = await setup();
    await emulators.start('s1', PIXEL);
    await emulators.input('s1', { kind: 'text', text: 'ete\nété' });
    assert.deepEqual([sent, pasted, asked.at(-1)?.endsWith('input keyevent 279')], [[textEvent('ete'), keyEvent('Enter')], ['été'], true]);
    await emulators.stop('s1');
  });

  it('goes by adb for one that keeps its service to itself, the text whole for the device’s shell', async () => {
    const { emulators, asked } = await setup({ control: false, on: ['Pixel'] });
    await emulators.start('s1', PIXEL);
    asked.length = 0;
    await emulators.touch('s1', 0.5, 0.5);
    await emulators.input('s1', { kind: 'text', text: "a 'b'; reboot" });
    await settle(() => asked.length >= 3);
    assert.deepEqual(asked.map((each) => each.split(' shell ')[1]), ['cmd input motionevent DOWN 540 1200', 'cmd input motionevent UP 540 1200', "input text 'a%s'\\''b'\\'';%sreboot'"]);
    asked.length = 0;
    await emulators.input('s1', { kind: 'text', text: '50%s' });
    assert.deepEqual(asked.map((each) => each.split(' shell ')[1]), ["input text '50%'", "input text 's'"], 'no space');
    await assert.rejects(emulators.input('s1', { kind: 'text', text: 'é' }), /plain letters/);
    await emulators.stop('s1');
  });

  it('gives the agent the elements by name, and touches them where they are', async () => {
    const { emulators, screen } = await setup();
    const button = (top: number, text = 'Ajouter') => `<node class="android.widget.Button" package="a" clickable="true" enabled="true" text="${text}" bounds="[0,${top}][1080,${top + 200}]" />`;
    await emulators.start('s1', PIXEL);
    await assert.rejects(emulators.listElements('s1'), (error: ElementError) => error.why === 'none');
    screen.dump = `<hierarchy>${button(400)}</hierarchy>`;
    assert.equal(await emulators.listElements('s1'), '@e1 Button "Ajouter"');
    screen.dump = `<hierarchy>${button(1100)}${button(1400, 'Fini')}</hierarchy>`;
    assert.equal(await emulators.touchElement('s1', '@e1', false), 'touched Button "Ajouter"\nscreen: stable\nnothing named changed');
    assert.deepEqual([emulators.states().s1.pointer?.x, emulators.states().s1.pointer?.y], [0.5, 0.5]);
    await assert.rejects(emulators.touchElement('s1', '@e9', false), (error: ElementError) => error.why === 'gone');
    await emulators.stop('s1');
  });

  it('is touched as its app turned it, with nobody watching', async () => {
    const { emulators, screen, sent } = await setup();
    await emulators.start('s1', PIXEL);
    screen.rotation = 90;
    assert.deepEqual(await emulators.look('s1').then(({ width, height }) => [width, height]), [2400, 1080]);
    await emulators.touch('s1', 0.25, 0.5, 0);
    assert.deepEqual(sent.at(-1), touchEvent([{ x: 540, y: 600, down: false }]));
    await emulators.stop('s1');
  });

  it('films three minutes at most before Android 14', async () => {
    const { emulators, asked } = await setup({ api: 33 });
    await emulators.start('s1', PIXEL);
    await emulators.act('s1', { kind: 'film' }).catch(() => {});
    assert.ok(asked.some((each) => each.includes('screenrecord --time-limit 180 ')));
    await emulators.stop('s1');
  });

  it('films the screen for each page, lighter for the one that asks, again when it turns, and stops with it', async () => {
    const { emulators, recorders, screen } = await setup();
    await emulators.start('s1', PIXEL);
    const server = new WebSocketServer({ port: 0, host: '127.0.0.1' });
    closing.push(() => server.close());
    server.on('connection', (socket, req) => { void emulators.stream('s1', socket, req.url === '/light' ? 'light' : 'sharp'); });
    await new Promise((resolve) => server.once('listening', resolve));
    const watch = (kind: string) => new WebSocket(`ws://127.0.0.1:${(server.address() as AddressInfo).port}/${kind}`);
    const light = watch('light'), closed = new Promise((resolve) => light.once('close', resolve));
    await settle(() => recorders.length === 1);
    assert.deepEqual([recorders[0].size, recorders[0].bitRate], [{ width: 544, height: 1200 }, 2_000_000]);
    screen.rotation = 90;
    await (emulators as unknown as { watchAll(): Promise<void> }).watchAll();
    await closed;
    await settle(() => recorders[0].stopped);
    assert.deepEqual([recorders[0].stopped, emulators.states().s1.orientation], [true, 'landscape_left']);
    const sharp = watch('sharp');
    await settle(() => recorders.length === 2);
    assert.equal(recorders[1].size, undefined);
    await settle(() => sharp.readyState === WebSocket.OPEN);
    sharp.close();
    await settle(() => recorders[1].stopped);
    assert.equal(recorders[1].stopped, true);
    await emulators.stop('s1');
  });

  it('says it is off once it left adb’s list for good, not when adb starts again', async () => {
    const down = { on: false }, { emulators, running, fail } = await setup({ down });
    await emulators.start('s1', PIXEL);
    const look = () => (emulators as unknown as { watchAll(): Promise<void> }).watchAll();
    down.on = true;
    await look();
    await look();
    down.on = false;
    assert.equal(emulators.states().s1.phase, 'live');
    running.clear();
    fail('');
    await look();
    assert.equal(emulators.states().s1.phase, 'live');
    await look();
    assert.deepEqual([emulators.states().s1.phase, emulators.states().s1.failure?.reason], ['failed', 'off']);
    await emulators.stop('s1');
  });
});
