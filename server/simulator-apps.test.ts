import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { WebSocketServer } from 'ws';
import type { AppLog, PastLaunch } from '../shared/simulator-app.ts';
import { freePort, metroAt, runningMetro } from './metro.ts';
import { SimulatorApps, type SimulatorAppsDeps, type Started } from './simulator-apps.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'simulator-apps-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
const TARGET = 'isa = PBXNativeTarget;\n name = Randos;\n productType = "com.apple.product-type.application";\n';
const UDID = 'AAAAAAAA-0000-0000-0000-000000000000';
let made = 0;

function folder(files: Record<string, string>) {
  const root = path.join(base, String(++made));
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    writeFileSync(path.join(root, name), content);
  }
  return root;
}
const xcodeApp = () => folder({ 'Randos.xcodeproj/project.pbxproj': TARGET });

const CODE_STARTS = '{"eventMessage":"Running \\"main\\" with {}","subsystem":"com.facebook.react.log"}';

interface Fake { what: string; args: readonly string[]; stopped: boolean; say: (line: string) => void; end: (code: number) => void }

/** The engine with no Xcode: what it starts is held until the test ends it; a build ends by itself with `code`. */
function engine(root: string | null, { code = 0, errors = [] as object[], hold = false, codeStarts = true } = {}) {
  const started: Fake[] = [], ran: string[] = [], logs: AppLog[] = [];
  let mark = 'a', udid: string | null = UDID;
  const beside: string[] = [];
  const deps: SimulatorAppsDeps = {
    run: async (program, args) => {
      ran.push([path.basename(program), ...args].join(' '));
      const told = args.includes('-list') ? { project: { schemes: ['Randos'] } }
        : args.includes('-showBuildSettings') ? [{ target: 'Randos', buildSettings: { PRODUCT_TYPE: 'com.apple.product-type.application', TARGET_BUILD_DIR: '/b', FULL_PRODUCT_NAME: 'Randos.app', PRODUCT_BUNDLE_IDENTIFIER: 'com.exemple.randos', EXECUTABLE_NAME: 'Randos' } }]
        : args.includes('build-results') ? { errors } : {};
      return { code: 0, stdout: Buffer.from(JSON.stringify(told)), stderr: '' };
    },
    start: (program, args, { onLine }) => {
      let end: (value: number) => void = () => {};
      const done = new Promise<number | null>((resolve) => { end = resolve; });
      const what = args.includes('stream') ? 'log' : args.includes('launch') ? 'app' : args.includes('build') ? 'build' : path.basename(program);
      const fake: Fake = { what, args, stopped: false, say: onLine, end: (value) => { fake.stopped = true; end(value); } };
      started.push(fake);
      if (what === 'build' && !hold) end(code);
      if (what === 'app') setTimeout(() => { onLine('com.exemple.randos: 4242'); if (codeStarts) for (const each of started) if (each.what === 'log' && !each.stopped) each.say(CODE_STARTS); }, 0);
      if (what === 'log') setTimeout(() => onLine('Filtering the log data using "process"'), 0);
      return { child: {} as Started['child'], done, stop: () => { fake.stopped = true; end(143); } };
    },
    folderOf: () => root,
    device: async () => UDID,
    liveDevice: () => udid,
    beside: () => beside,
    mark: async () => mark,
    onState: () => {},
    onLog: (_id, entries) => { logs.push(...entries.map((entry) => ({ ...entry }))); },
    log: () => {},
  };
  const apps = new SimulatorApps(deps);
  after(() => apps.shutdown());
  return { apps, deps, started, ran, logs, state: () => apps.states().s1, running: (what: string) => started.filter((each) => each.what === what && !each.stopped), edit: () => { mark += 'b'; }, off: () => { udid = null; }, beside };
}
const until = async (what: () => boolean) => { for (let turn = 0; turn < 200 && !what(); turn++) await new Promise((resolve) => setTimeout(resolve, 10)); assert.ok(what()); };

describe('an app launched on the simulator', () => {
  it('stays the one chosen after a restart', () => {
    const root = folder({ 'a/Randos.xcodeproj/project.pbxproj': TARGET, 'b/Randos.xcodeproj/project.pbxproj': TARGET });
    const file = path.join(base, 'choices.json');
    const before = new SimulatorApps({ ...engine(root).deps, file });
    before.look('s1');
    before.choose('s1', { app: 'b:Randos', configuration: 'Release', relaunch: true });
    const { chosen, configuration, relaunch } = new SimulatorApps({ ...engine(root).deps, file }).look('s1')!;
    assert.deepEqual([chosen, configuration, relaunch], ['b:Randos', 'Release', true]);
  });

  it('is built, installed and opened on the session’s device', async () => {
    const { apps, ran, started, state } = engine(xcodeApp());
    assert.equal((await apps.launch('s1')).phase, 'running');
    assert.ok(started.find((each) => each.what === 'build')?.args.includes(`id=${UDID}`));
    assert.ok(ran.includes(`xcrun simctl install ${UDID} ${path.join('/b', 'Randos.app')}`));
    assert.deepEqual([state().relaunch, state().configuration, state().metro], [false, 'Debug', null]);
  });

  it('never runs the code of a folder that is not trusted', async () => {
    const { apps, started, ran } = engine(null);
    assert.equal(apps.look('s1'), null);
    await assert.rejects(apps.launch('s1'), /may not run/);
    await assert.rejects(apps.reload('s1'), /may not run/);
    assert.deepEqual([started, ran], [[], []]);
  });

  it('fails with the errors of the compiler, and opens nothing', async () => {
    const { apps, running } = engine(xcodeApp(), { code: 65, errors: [{ message: 'Cannot find x' }] });
    const state = await apps.launch('s1');
    assert.deepEqual([state.phase, state.failure, state.errors[0].message], ['failed', 'build', 'Cannot find x']);
    assert.equal(running('app').length, 0);
  });

  it('gives up a launch for the next one, and when it is stopped', async () => {
    const { apps, started, running, state } = engine(xcodeApp(), { hold: true });
    const first = apps.launch('s1');
    await until(() => running('build').length === 1);
    const second = apps.launch('s1');
    await until(() => started.filter((each) => each.what === 'build').length === 2);
    assert.equal(started.filter((each) => each.what === 'build')[0].stopped, true);
    apps.stop('s1');
    await Promise.all([first, second]);
    assert.equal(state().phase, 'stopped');
    assert.deepEqual(started.filter((each) => !each.stopped), []);
  });

  it('tells an app that crashed from one the user stopped', async () => {
    const { apps, running, state } = engine(xcodeApp());
    await apps.launch('s1');
    running('app')[0].say('Randos/App.swift:15: Fatal error: rando introuvable');
    running('app')[0].end(1);
    await until(() => state().phase === 'crashed');
    assert.match(state().output, /rando introuvable/);
    await apps.launch('s1');
    apps.stop('s1');
    await until(() => !running('app').length);
    assert.equal(state().phase, 'stopped');
  });

  it('leaves nothing running once the simulator goes', async () => {
    const { apps, started, state } = engine(xcodeApp());
    await apps.launch('s1');
    apps.leave('s1', true);
    assert.deepEqual(started.filter((each) => !each.stopped && each.what !== 'build'), []);
    assert.equal(state(), undefined);
  });
});

describe('an app launched again after changes', () => {
  it('is only when asked, and only when the files changed', async () => {
    const { apps, started, edit } = engine(xcodeApp());
    const builds = () => started.filter((each) => each.what === 'build').length;
    await apps.launch('s1');
    edit();
    await apps.turnEnded('s1');
    assert.equal(builds(), 1, 'off by default');
    await apps.act('s1', { kind: 'choose', relaunch: true });
    await apps.turnEnded('s1');
    assert.equal(builds(), 2);
    await apps.turnEnded('s1');
    assert.equal(builds(), 2, 'nothing changed since');
    apps.stop('s1');
    edit();
    await apps.turnEnded('s1');
    assert.equal(builds(), 2, 'the user stopped it');
  });
});

describe('an app on the devices beside', () => {
  const OTHER = 'CCCCCCCC-0000-0000-0000-000000000000';

  it('is opened there once it runs, on one that comes later too, and closed with it', async () => {
    const { apps, started, state, beside } = engine(xcodeApp());
    const there = () => started.filter((each) => each.args.includes(OTHER) && !each.stopped);
    beside.push(OTHER);
    await apps.launch('s1');
    await until(() => state().beside[OTHER] === 'running');
    assert.equal(there().length, 1);
    beside.length = 0;
    apps.besideChanged('s1', null);
    assert.deepEqual([state().beside, there()], [{}, []]);
    beside.push(OTHER);
    apps.besideChanged('s1', { udid: OTHER, phase: 'live' });
    await until(() => state().beside[OTHER] === 'running');
    apps.stop('s1');
    assert.deepEqual([state().beside, there()], [{}, []]);
  });

  it('is told when it ends there, and closed even once the session’s own has crashed', async () => {
    const { apps, started, running, state, beside } = engine(xcodeApp());
    beside.push(OTHER);
    await apps.launch('s1');
    await until(() => state().beside[OTHER] === 'running');
    running('app').find((each) => !each.args.includes(OTHER))!.end(1);
    await until(() => state().phase === 'crashed');
    assert.equal(state().beside[OTHER], 'running', 'it goes on there');
    apps.stop('s1');
    assert.equal(started.filter((each) => each.args.includes(OTHER) && !each.stopped).length, 0);
    await apps.launch('s1');
    await until(() => state().beside[OTHER] === 'running');
    running('app').find((each) => each.args.includes(OTHER))!.end(1);
    await until(() => state().beside[OTHER] === 'crashed');
    assert.equal(state().phase, 'running');
  });

  it('says where it does not install, without a word on the session’s own', async () => {
    const { apps, deps, state, beside } = engine(xcodeApp());
    const run = deps.run;
    deps.run = async (program, args, options) => (args.includes('install') && args.includes(OTHER) ? { code: 1, stdout: Buffer.alloc(0), stderr: 'requires a newer iOS' } : run(program, args, options));
    beside.push(OTHER);
    await apps.launch('s1');
    await until(() => state().beside[OTHER] === 'failed');
    assert.equal(state().phase, 'running');
  });
});

it('tells when a launch is over, however it ends, and at once when there is none', async () => {
  const { apps, running, state } = engine(xcodeApp(), { hold: true });
  await apps.ended('s1');
  const launch = apps.launch('s1');
  await until(() => running('build').length === 1);
  let over = false;
  const ended = apps.ended('s1').then(() => { over = true; });
  await new Promise((resolve) => setTimeout(resolve, 20));
  assert.equal(over, false);
  running('build')[0].end(0);
  await Promise.all([launch, ended]);
  assert.equal(state().phase, 'running');
  const again = apps.launch('s1');
  await until(() => running('build').length === 1);
  const stopped = apps.ended('s1');
  apps.stop('s1');
  await Promise.all([again, stopped]);
  assert.equal(state().phase, 'stopped');
});

it('expects a launch to take as long as the last one like it', async () => {
  const { deps, running } = engine(xcodeApp(), { hold: true });
  let now = 1_000_000;
  deps.now = () => now;
  const timed = new SimulatorApps(deps);
  after(() => timed.shutdown());
  const usual = () => timed.states().s1.usual;
  const launch = async (files: number, ms: number) => {
    const done = timed.launch('s1');
    await until(() => running('build').length === 1);
    for (let at = 0; at < files; at++) { now += 1000; running('build')[0].say(`CompileC /b/o.o /src/f${at}.m normal arm64 objective-c com.apple`); }
    const expected = usual();
    now = timed.states().s1.since + ms;
    running('build')[0].end(0);
    await done;
    return expected;
  };
  assert.equal(await launch(3, 200_000), null, 'nothing is known of the first one');
  assert.equal(timed.states().s1.built, 3);
  assert.equal(await launch(1, 20_000), null, 'the first one built the whole app');
  assert.deepEqual(await launch(1, 25_000), { ms: 20_000, built: 1, whole: false });
});

it('keeps no time of a launch that failed', async () => {
  const timesFile = path.join(base, 'failed.json'), kept = async (code: number) => {
    const apps = new SimulatorApps({ ...engine(xcodeApp(), { code }).deps, timesFile });
    after(() => apps.shutdown());
    return (await apps.launch('s1')).phase;
  };
  assert.deepEqual([await kept(65), existsSync(timesFile)], ['failed', false]);
  assert.deepEqual([await kept(0), existsSync(timesFile)], ['running', true]);
});

it('leaves the start of the device out of the time kept, and adds it to the one expected', async () => {
  const { deps } = engine(xcodeApp());
  let now = 1_000_000, boot = 60_000;
  Object.assign(deps, { now: () => now, device: async () => { now += boot; return UDID; }, timesFile: path.join(base, 'boot.json') });
  const run = deps.run;
  deps.run = async (program, args, options) => { if (args.includes('install')) now += 20_000; return run(program, args, options); };
  const apps = new SimulatorApps(deps);
  after(() => apps.shutdown());
  await apps.launch('s1');
  boot = 5000;
  assert.equal((await apps.launch('s1')).usual?.ms, 25_000);
});

it('expects nothing of a version from another one', async () => {
  const { apps, state } = engine(xcodeApp());
  await apps.launch('s1');
  await apps.launch('s1');
  assert.ok(state().usual);
  await apps.act('s1', { kind: 'choose', configuration: 'Release' });
  await apps.launch('s1');
  assert.equal(state().usual, null);
});

describe('what changes under a launch', () => {
  const two = () => folder({ 'Randos.xcodeproj/project.pbxproj': TARGET + TARGET.replace('Randos', 'Admin') });

  it('launches again, rather than reloads, once another app or version is chosen', async () => {
    const { apps, started, state } = engine(two());
    await apps.launch('s1');
    assert.equal(state().outdated, false);
    await apps.act('s1', { kind: 'choose', app: state().apps[1].id });
    assert.equal(state().outdated, true);
    await apps.act('s1', { kind: 'choose', app: state().apps[0].id });
    assert.equal(state().outdated, false);
    await apps.act('s1', { kind: 'choose', configuration: 'Release' });
    await apps.reload('s1');
    assert.ok(started.filter((each) => each.what === 'build')[1].args.includes('Release'));
    assert.equal(state().outdated, false);
  });

  it('ends with the device it was for', async () => {
    const { apps, state, running } = engine(xcodeApp());
    await apps.launch('s1');
    apps.deviceChanged('s1', { udid: UDID, phase: 'live' });
    assert.equal(state().phase, 'running');
    apps.deviceChanged('s1', { udid: 'BBBBBBBB-0000-0000-0000-000000000000', phase: 'starting' });
    assert.deepEqual([state().phase, running('app').length], ['idle', 0]);
  });

  it('is not said stopped on a device it was never launched on', async () => {
    const { apps, state } = engine(xcodeApp());
    await apps.launch('s1');
    apps.stop('s1');
    assert.equal(state().phase, 'stopped');
    apps.deviceChanged('s1', { udid: 'BBBBBBBB-0000-0000-0000-000000000000', phase: 'live' });
    assert.equal(state().phase, 'idle');
  });

  it('takes what a turn changed while it was building', async () => {
    const { apps, started, edit } = engine(xcodeApp(), { hold: true });
    const builds = () => started.filter((each) => each.what === 'build');
    apps.look('s1');
    await apps.act('s1', { kind: 'choose', relaunch: true });
    const first = apps.launch('s1');
    await until(() => builds().length === 1);
    edit();
    await apps.turnEnded('s1');
    builds()[0].end(0);
    await first;
    await until(() => builds().length === 2);
    apps.stop('s1');
  });

  it('never builds the same project twice at once', async () => {
    const { apps, started } = engine(xcodeApp(), { hold: true });
    const builds = () => started.filter((each) => each.what === 'build');
    const both = [apps.launch('s1'), apps.launch('s2')];
    await until(() => builds().length === 1);
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(builds().length, 1);
    builds()[0].end(0);
    await until(() => builds().length === 2);
    builds()[1].end(0);
    await Promise.all(both);
  });

  it('reads no file out of the folder for an error that names one', async () => {
    const secret = path.join(folder({ 'secret.txt': 'top secret' }), 'secret.txt');
    const { apps } = engine(xcodeApp(), { code: 65, errors: [{ message: 'x', sourceURL: `file://${secret}#StartingLineNumber=0` }] });
    assert.equal((await apps.launch('s1')).errors[0].code, '');
  });
});

describe('the log', () => {
  it('counts what is wrong, and starts over when cleared', async () => {
    const { apps, running, logs, state } = engine(xcodeApp());
    await apps.launch('s1');
    running('log')[0].say('{"eventMessage":"rando absente","messageType":"Error"}');
    running('app')[0].say('prête');
    await until(() => logs.length === 2);
    assert.deepEqual(apps.logs('s1').map((entry) => [entry.level, entry.text]), [['error', 'rando absente'], ['info', 'prête']]);
    assert.equal(state().failed, 1);
    await apps.act('s1', { kind: 'clearLog' });
    assert.deepEqual([apps.logs('s1'), state().failed], [[], 0]);
  });
});

describe('Metro', { skip: process.platform === 'win32' }, () => {
  const expoApp = () => folder({ 'package.json': '{"dependencies":{"expo":"57"}}', 'app.json': '{"expo":{"name":"Carnet"}}', 'node_modules/.bin/expo': '', 'ios/Randos.xcodeproj/project.pbxproj': TARGET });
  const served = async (root: string) => {
    const server = http.createServer((_req, res) => { res.setHeader('X-React-Native-Project-Root', encodeURI(root)); res.end('packager-status:running'); });
    await new Promise<void>((resolve) => { void freePort().then((port) => server.listen(port, '127.0.0.1', resolve)); });
    after(() => server.close());
    return { server, port: (server.address() as AddressInfo).port };
  };

  it('of the user is used as it is, and never stopped', async () => {
    const root = expoApp(), { server, port } = await served(root);
    assert.equal(await runningMetro(root), port);
    assert.equal(await runningMetro(xcodeApp()), null, 'another folder’s is not taken');
    assert.notEqual(await freePort(new Set(), port), port, 'taken on this computer only');
    const { apps, started, ran, state } = engine(root);
    await apps.launch('s1');
    assert.equal(state().metro, 'theirs');
    assert.deepEqual(started.filter((each) => each.what === 'expo'), []);
    assert.ok(ran.some((each) => each.endsWith(`RCT_jsLocation localhost:${port}`)));
    apps.leave('s1', true);
    assert.equal(server.listening, true);
    assert.notEqual(await metroAt(port), null);
  });

  it('serves the code of an app told as launched once it runs it, or closed', async () => {
    const root = expoApp();
    await served(root);
    const { apps, running, state } = engine(root, { codeStarts: false });
    const launch = async () => {
      let told = false;
      const launched = apps.launch('s1').then(() => { told = true; });
      await until(() => state()?.phase === 'running');
      await new Promise((resolve) => setTimeout(resolve, 30));
      assert.equal(told, false, 'its screen is still empty');
      return launched;
    };
    const first = launch();
    await until(() => state()?.phase === 'running');
    await new Promise((resolve) => setTimeout(resolve, 60));
    running('log')[0].say(CODE_STARTS);
    await first;
    const second = launch();
    await new Promise((resolve) => setTimeout(resolve, 20));
    await until(() => state().phase === 'running');
    await new Promise((resolve) => setTimeout(resolve, 60));
    apps.stop('s1');
    await second;
  });

  it('is not waited for more than 15 s', async (context) => {
    const root = expoApp(), wait = globalThis.setTimeout, moment = () => new Promise((resolve) => { wait(resolve, 5); });
    await served(root);
    context.mock.timers.enable({ apis: ['setTimeout'] });
    const { apps, state } = engine(root, { codeStarts: false });
    let told = false;
    void apps.launch('s1').then(() => { told = true; });
    for (let turn = 0; turn < 400 && state()?.phase !== 'running'; turn++) { await moment(); context.mock.timers.tick(1); }
    context.mock.timers.tick(14_000);
    await moment();
    assert.deepEqual([state().phase, told], ['running', false]);
    context.mock.timers.tick(1000);
    await moment();
    assert.equal(told, true);
  });

  it('of ours that cannot read the code lets the launch end', async () => {
    const root = expoApp(), { apps, deps, started, state } = engine(root, { codeStarts: false }), start = deps.start;
    deps.start = (program, args, options) => {
      const at = args.indexOf('--port');
      if (at >= 0) {
        const server = http.createServer((_req, res) => { res.setHeader('X-React-Native-Project-Root', encodeURI(root)); res.end('packager-status:running'); }).listen(Number(args[at + 1]), '127.0.0.1');
        after(() => server.close());
      }
      return start(program, args, options);
    };
    const launched = apps.launch('s1'), from = Date.now();
    await until(() => state()?.phase === 'running');
    started.find((each) => each.what === 'expo')!.say('iOS Bundling failed 120ms index.js');
    await launched;
    assert.ok(Date.now() - from < 10_000);
  });

  it('is not waited for by an app that falls at its opening on Android, or that does not open', async () => {
    const apk = 'android/app/build/outputs/apk/debug';
    const root = folder({
      'package.json': '{"dependencies":{"expo":"57"}}', 'app.json': '{"expo":{"name":"Carnet"}}', 'node_modules/.bin/expo': '', 'android/gradlew': '', 'android/gradlew.bat': '', 'android/settings.gradle': '', 'android/app/build.gradle': 'plugins { id("com.android.application") }',
      [`${apk}/output-metadata.json`]: JSON.stringify({ applicationId: 'com.exemple.carnet', variantName: 'debug', elements: [{ outputFile: 'a.apk' }] }), [`${apk}/a.apk`]: '',
    });
    await served(root);
    for (const [opens, phase] of [[true, 'crashed'], [false, 'failed']] as const) {
      const { deps } = engine(root), start = deps.start;
      deps.device = async () => 'avd:Pixel_7';
      deps.start = (program, args, options) => { const fake = start(program, args, options); if (args.some((each) => each.includes(':app:assembleDebug'))) fake.stop(); return { ...fake, done: Promise.resolve(0) }; };
      deps.adb = () => async (args) => {
        const asked = args.join(' ');
        const said = asked.startsWith('install') ? 'Success' : asked.includes('resolve-activity') ? 'com.exemple.carnet/.MainActivity' : asked.includes('logcat') ? 'E/AndroidRuntime: java.lang.IllegalStateException: carte' : asked.includes('am start') && !opens ? 'Error: Activity not started' : '';
        return { code: 0, stdout: Buffer.from(said), stderr: '' };
      };
      const apps = new SimulatorApps(deps);
      after(() => apps.shutdown());
      const from = Date.now();
      await apps.launch('s1');
      await apps.ended('s1');
      assert.equal(apps.states().s1.phase, phase);
      assert.ok(Date.now() - from < 10_000, phase);
    }
  });

  it('comes after libraries to install, which the whole app is then built with', async () => {
    const root = expoApp(), native = path.join(root, 'ios'), timesFile = path.join(base, 'pods.json');
    await served(root);
    const whole: PastLaunch = { ms: 280_000, built: 300, whole: true }, short: PastLaunch = { ms: 20_000, built: 2, whole: false };
    writeFileSync(timesFile, JSON.stringify({ [[native, 'Randos', 'Debug'].join('\n')]: [whole, short], [[native, '.:expo', 'Debug'].join('\n')]: [whole, short] }));
    const { deps, running } = engine(root), apps = new SimulatorApps({ ...deps, timesFile, now: () => 0 });
    after(() => apps.shutdown());
    assert.deepEqual((await apps.launch('s1')).usual, short);
    writeFileSync(path.join(native, 'Podfile'), '');
    const again = apps.launch('s1');
    await until(() => running('pod').length === 1);
    assert.deepEqual(apps.states().s1.usual, whole);
    running('pod')[0].end(0);
    await again;
  });

  it('is asked for the code again, told once the app runs it', async () => {
    const root = expoApp(), { server } = await served(root), sockets = new WebSocketServer({ server });
    const asked: string[] = [];
    sockets.on('connection', (socket) => socket.on('message', (data) => asked.push(String(data))));
    after(() => sockets.close());
    const { apps, started, running } = engine(root);
    await apps.launch('s1');
    let told = false;
    const reload = apps.reload('s1').then(() => { told = true; });
    await until(() => asked.length === 1);
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(told, false, 'the screen is still black');
    running('log')[0].say(CODE_STARTS);
    await reload;
    assert.equal(started.filter((each) => each.what === 'build').length, 1);
  });

  it('of ours serves both sessions of a folder, and ends with the last', async () => {
    const root = expoApp(), { apps, deps, started, state } = engine(root);
    const servers: http.Server[] = [];
    const start = deps.start;
    deps.start = (program, args, options) => {
      const at = args.indexOf('--port');
      if (at >= 0) {
        const server = http.createServer((_req, res) => { res.setHeader('X-React-Native-Project-Root', encodeURI(root)); res.end('packager-status:running'); }).listen(Number(args[at + 1]), '127.0.0.1');
        servers.push(server);
        after(() => server.close());
      }
      return start(program, args, options);
    };
    await Promise.all([apps.launch('s1'), apps.launch('s2')]);
    const metros = () => started.filter((each) => each.what === 'expo');
    assert.deepEqual([metros().length, state().metro], [1, 'ours']);
    assert.ok(metros()[0].args.includes('localhost'), 'to this computer only');
    apps.leave('s1', true);
    assert.equal(metros()[0].stopped, false);
    apps.leave('s2', true);
    assert.equal(metros()[0].stopped, true);
    servers[0].close();
  });

  it('gives its level to a warning of several lines, whichever of the two logs tells it first', async () => {
    const root = expoApp(), { apps, deps, started, running, state } = engine(root), start = deps.start;
    deps.start = (program, args, options) => {
      const at = args.indexOf('--port');
      if (at >= 0) {
        const server = http.createServer((_req, res) => { res.setHeader('X-React-Native-Project-Root', encodeURI(root)); res.end('packager-status:running'); }).listen(Number(args[at + 1]), '127.0.0.1');
        after(() => server.close());
      }
      return start(program, args, options);
    };
    await apps.launch('s1');
    const metro = started.find((each) => each.what === 'expo')!, system = running('log')[0];
    const cycle = (name: string) => JSON.stringify({ eventMessage: `Require cycle: ${name}\n\nRequire cycles are allowed.`, messageType: 'Info', subsystem: 'com.facebook.react.log' });
    system.say(cycle('a.ts'));
    for (const line of [' WARN  Require cycle: a.ts', '', 'Require cycles are allowed.', ' WARN  Require cycle: b.ts']) metro.say(line);
    system.say(cycle('b.ts'));
    system.say(cycle('c.ts'));
    assert.deepEqual(apps.logs('s1').map(({ level }) => level), ['warn', 'warn', 'info']);
    assert.equal(state().warned, 2);
  });

  it('is seen on the port of one just closed', async () => {
    const first = await served(xcodeApp()), root = expoApp();
    assert.notEqual(await metroAt(first.port), null);
    await new Promise((resolve) => { first.server.close(resolve); first.server.closeAllConnections(); });
    const next = http.createServer((_req, res) => { res.setHeader('X-React-Native-Project-Root', encodeURI(root)); res.end('packager-status:running'); });
    await new Promise<void>((resolve) => { next.listen(first.port, '127.0.0.1', resolve); });
    after(() => next.close());
    assert.equal(await metroAt(first.port), root);
  });

  it('is asked for nothing in Release, and packages must be installed', async () => {
    const root = expoApp(), { apps, started, state } = engine(root);
    apps.look('s1');
    await apps.act('s1', { kind: 'choose', configuration: 'Release' });
    assert.equal((await apps.launch('s1')).phase, 'running');
    assert.deepEqual([state().metro, started.filter((each) => each.what === 'expo')], [null, []]);
    rmSync(path.join(root, 'node_modules'), { recursive: true });
    assert.equal((await apps.launch('s1')).failure, 'modules');
  });
});

it('does not wait for ever for a server that starts an answer and never ends it', async () => {
  const server = http.createServer((_req, res) => { res.writeHead(200); res.write('packager'); });
  await new Promise<void>((resolve) => { server.listen(0, '127.0.0.1', resolve); });
  after(() => { server.closeAllConnections(); server.close(); });
  assert.equal(await metroAt((server.address() as AddressInfo).port), null);
});
