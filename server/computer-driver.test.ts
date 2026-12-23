import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, afterEach, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import { askPermission, type Driver, DriverError, driverInstalled, installDriver, openCommand, openPane, startDriver } from './computer-driver.ts';

// Nothing here runs Peekaboo, npm or /usr/bin/open: a fake npm, and fake-computer.mjs for the program.
const FAKE = fileURLToPath(new URL('./fixtures/fake-computer.mjs', import.meta.url));
const root = mkdtempSync(path.join(tmpdir(), 'computer-driver-'));
const drivers: Driver[] = [];
after(() => rmSync(root, { recursive: true, force: true }));
afterEach(() => { for (const driver of drivers.splice(0)) driver.kill(); });

let cases = 0;
function sandbox() {
  cases += 1;
  const dir = path.join(root, String(cases));
  const [fake, bin, folder] = ['fake', 'bin', 'computer'].map((name) => path.join(dir, name));
  for (const each of [fake, bin]) mkdirSync(each, { recursive: true });
  return { fake, bin, folder };
}
type Sandbox = ReturnType<typeof sandbox>;

/** What is left of the captures under a home, as paths inside its snapshots folder. */
const kept = (home: string) => {
  const snapshots = path.join(home, '.peekaboo', 'snapshots');
  return existsSync(snapshots) ? readdirSync(snapshots, { recursive: true }).map(String).sort() : [];
};
const ownHome = ({ folder }: Sandbox) => path.join(folder, 'home');
const accountHome = ({ fake }: Sandbox) => path.join(fake, 'account');

/** The environment of a test: the fake program in place of Peekaboo. */
const replaced = ({ fake }: Sandbox): NodeJS.ProcessEnv => ({ ...process.env, OFFICE_COMPUTER_DRIVER: FAKE, FAKE_COMPUTER: fake });

async function start(at: Sandbox, options: { timeoutMs?: number } = {}) {
  const driver = await startDriver(at.folder, { env: replaced(at), home: accountHome(at), ...options });
  drivers.push(driver);
  return driver;
}

const screen = ({ fake }: Sandbox, value: object) => writeFileSync(path.join(fake, 'screen.json'), JSON.stringify(value));
const actions = ({ fake }: Sandbox) => {
  const file = path.join(fake, 'actions.jsonl');
  return existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').map((line) => JSON.parse(line)) : [];
};
const sent = (at: Sandbox) => actions(at).map(({ tool, args }) => ({ tool, args }));
const started = ({ fake }: Sandbox) => JSON.parse(readFileSync(path.join(fake, 'driver.json'), 'utf8'));
const alive = (pid: number) => { try { return process.kill(pid, 0); } catch { return false; } };

async function until(done: () => boolean): Promise<void> {
  const limit = Date.now() + 5000;
  while (!done()) {
    assert.ok(Date.now() < limit, 'timed out');
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}

const failsWith = (reason: string, message?: RegExp) => (error: unknown) => {
  assert.ok(error instanceof DriverError, String(error));
  assert.equal(error.reason, reason);
  if (message) assert.match(error.message, message);
  return true;
};

// The fake npm and the program it installs are scripts run by their first line, which Windows cannot do. Peekaboo is
// installed on a Mac only.
const scripts = { skip: process.platform === 'win32' };

/** What the fake npm installs as Peekaboo: the fake program, which finds its folder by itself. */
const program = ({ fake }: Sandbox) => `#!${process.execPath}\nprocess.env.FAKE_COMPUTER = ${JSON.stringify(fake)};\nimport(${JSON.stringify(new URL('./fixtures/fake-computer.mjs', import.meta.url).href)});\n`;
const sha256 = (content: string) => createHash('sha256').update(content).digest('hex');

/** An environment whose npm writes `content` where the package's program goes, or fails with `error`. */
function withNpm(at: Sandbox, content: string, error = ''): NodeJS.ProcessEnv {
  const npm = path.join(at.bin, 'npm');
  writeFileSync(npm, `#!${process.execPath}
const fs = require('node:fs');
const args = process.argv.slice(2);
fs.writeFileSync(${JSON.stringify(path.join(at.fake, 'npm.json'))}, JSON.stringify({ args, env: process.env }));
if (${JSON.stringify(error)}) { console.error(${JSON.stringify(error)}); process.exit(1); }
const to = args[args.indexOf('--prefix') + 1] + '/node_modules/@steipete/peekaboo';
fs.mkdirSync(to, { recursive: true });
fs.writeFileSync(to + '/peekaboo', ${JSON.stringify(content)}, { mode: 0o755 });
`);
  chmodSync(npm, 0o755);
  return { PATH: at.bin, HOME: at.fake, ANTHROPIC_API_KEY: 'sk-test', GH_TOKEN: 'ghp-test', CLAUDE_CODE_OAUTH_TOKEN: 'oauth-test' };
}

describe('installing Peekaboo', () => {
  it('asks npm for the pinned version, with no script and none of the user’s keys, and checks the program', scripts, async () => {
    const at = sandbox();
    const env = withNpm(at, program(at));
    assert.equal(await driverInstalled(at.folder, { env, sha256: sha256(program(at)) }), false);
    await installDriver(at.folder, { env, sha256: sha256(program(at)) });
    const asked = JSON.parse(readFileSync(path.join(at.fake, 'npm.json'), 'utf8'));
    assert.deepEqual(asked.args, ['install', '--ignore-scripts', '--no-audit', '--no-fund', '--prefix', at.folder, '@steipete/peekaboo@4.11.0']);
    assert.equal(asked.env.HOME, at.fake);
    for (const name of ['ANTHROPIC_API_KEY', 'GH_TOKEN', 'CLAUDE_CODE_OAUTH_TOKEN']) assert.equal(asked.env[name], undefined, name);
    assert.equal(await driverInstalled(at.folder, { env, sha256: sha256(program(at)) }), true);
  });

  it('refuses another program than the expected one, and never starts it', scripts, async () => {
    const at = sandbox();
    const env = withNpm(at, program(at));
    // the real constant: what the fake npm wrote is not Peekaboo
    await assert.rejects(installDriver(at.folder, { env }), failsWith('checksum', /not the expected/));
    assert.equal(await driverInstalled(at.folder, { env }), false);
    await assert.rejects(startDriver(at.folder, { env }), failsWith('checksum'));
    assert.equal(existsSync(path.join(at.fake, 'driver.json')), false);
  });

  it('checks the program again at each start', scripts, async () => {
    const at = sandbox();
    const options = { env: withNpm(at, program(at)), sha256: sha256(program(at)) };
    await installDriver(at.folder, options);
    writeFileSync(path.join(at.folder, 'node_modules/@steipete/peekaboo/peekaboo'), `${program(at)}// changed\n`);
    await assert.rejects(startDriver(at.folder, options), failsWith('checksum'));
    assert.equal(existsSync(path.join(at.fake, 'driver.json')), false);
  });

  it('says so when it is not installed', async () => {
    const at = sandbox();
    await assert.rejects(startDriver(at.folder, { env: { PATH: at.bin } }), failsWith('install', /not installed/));
  });

  it('says plainly that npm is missing', async () => {
    const at = sandbox();
    await assert.rejects(installDriver(at.folder, { env: { PATH: at.bin } }), failsWith('npm', /npm was not found/));
  });

  it('says plainly that there is no network', scripts, async () => {
    const at = sandbox();
    const env = withNpm(at, '', 'npm error code ENOTFOUND\nnpm error network request to https://registry.npmjs.org failed');
    await assert.rejects(installDriver(at.folder, { env }), failsWith('network', /network/));
  });

  it('says so when its folder cannot be used', async () => {
    const at = sandbox();
    mkdirSync(path.dirname(at.folder), { recursive: true });
    writeFileSync(at.folder, 'a file where the folder goes');
    await assert.rejects(installDriver(at.folder, { env: withNpm(at, '') }), failsWith('install'));
  });

  it('gives npm’s own words for another failure', scripts, async () => {
    const at = sandbox();
    const env = withNpm(at, '', 'npm error code ENOSPC\nnpm error no space left on device');
    await assert.rejects(installDriver(at.folder, { env }), failsWith('install', /no space left/));
  });

  it('is skipped when OFFICE_COMPUTER_DRIVER names another program', async () => {
    const at = sandbox();
    await installDriver(at.folder, { env: { ...withNpm(at, ''), OFFICE_COMPUTER_DRIVER: FAKE } });
    assert.equal(existsSync(path.join(at.fake, 'npm.json')), false);
    assert.equal(await driverInstalled(at.folder, { env: replaced(at) }), true);
  });
});

describe('the installed program', () => {
  it('is started as an MCP server, with an environment built from nothing of the user’s', scripts, async () => {
    const at = sandbox();
    const options = { env: withNpm(at, program(at)), sha256: sha256(program(at)) };
    await installDriver(at.folder, options);
    drivers.push(await startDriver(at.folder, { ...options, env: { ...options.env, TMPDIR: tmpdir(), SHELL: '/bin/zsh', LANG: 'fr_FR.UTF-8' } }));
    const { args, env } = started(at);
    assert.deepEqual(args, ['mcp', 'serve', '--allow-foreground']);
    // macOS adds this one by itself, and the fake program sets its folder
    const given = Object.fromEntries(Object.entries(env).filter(([name]) => name !== '__CF_USER_TEXT_ENCODING' && name !== 'FAKE_COMPUTER'));
    assert.deepEqual(given, {
      // its captures and settings stay in Atrium's folder
      HOME: ownHome(at),
      CFFIXED_USER_HOME: ownHome(at),
      TMPDIR: tmpdir(),
      PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
      PEEKABOO_ALLOW_TOOLS: 'see,click,type,press,scroll,move,permissions',
      PEEKABOO_NO_REMOTE: '1',
      PEEKABOO_AI_PROVIDERS: '',
      PEEKABOO_CONFIG_DIR: path.join(at.folder, 'config'),
      PEEKABOO_CONFIG_DISABLE_MIGRATION: '1',
    });
  });
});

describe('talking to the driver', () => {
  it('reads the two permissions', async () => {
    const at = sandbox();
    const driver = await start(at);
    assert.deepEqual(await driver.permissions(), { screen: true, accessibility: true });
    screen(at, { permissions: { screen: false, accessibility: false } });
    assert.deepEqual(await driver.permissions(), { screen: false, accessibility: false });
  });

  it('looks at one window and leaves no picture on the disk', async () => {
    const at = sandbox();
    const driver = await start(at);
    const seen = await driver.look(41);
    assert.equal(seen.type, 'image/png');
    assert.equal(seen.picture.subarray(1, 4).toString(), 'PNG');
    assert.deepEqual(seen.size, { width: 400, height: 300 });
    assert.deepEqual(seen.bounds, { x: 100, y: 100, width: 800, height: 600 });
    assert.match(seen.snapshot, /^ps1_[0-9a-f]{32}$/);
    assert.deepEqual(seen.elements, [{ id: 'B1', role: 'button', axRole: 'AXButton', roleDescription: 'button', label: 'Save', title: null, value: null, bounds: { x: 110, y: 110, width: 80, height: 24 } }]);
    const [{ args }] = actions(at);
    // a tree from its cache may be of another screen, and its own limits cut most apps short
    assert.deepEqual({ ...args, path: path.dirname(args.path) }, { window_id: 41, include_elements: true, fresh: true, max_depth: 40, max_elements: 3000, max_children: 500, path: path.join(at.folder, 'pictures') });
    assert.deepEqual(readdirSync(path.join(at.folder, 'pictures')), []);
  });

  it('gives the elements a password field is told by', async () => {
    const at = sandbox();
    screen(at, { secure: true });
    const seen = await (await start(at)).look(41);
    // as a real Mac says it: the role of any text field, told apart by its description
    assert.ok(seen.elements?.some((each) => each.axRole === 'AXTextField' && each.roleDescription === 'secure text field'));
  });

  for (const cut of ['truncated', 'incomplete']) {
    it(`gives no element list when the driver says it was ${cut}: a password field may be missing from it`, async () => {
      const at = sandbox();
      screen(at, { cut });
      assert.equal((await (await start(at)).look(41)).elements, null);
    });
  }

  it('reads an answer whose text holds a line separator', async () => {
    const at = sandbox();
    screen(at, { front: { pid: 501, bundleId: 'com.apple.TextEdit', name: 'Text\u2028Edit' } });
    assert.equal((await (await start(at)).look(41)).type, 'image/png');
  });

  it('clicks at a pixel of the picture it was given', async () => {
    const at = sandbox();
    const driver = await start(at);
    const expected = [];
    for (const [spot, more, button, double] of [
      [{ x: 10, y: 20 }, {}, 'left', false],
      [{ x: 10, y: 20 }, { right: true }, 'right', false],
      [{ x: 1.5, y: 2 }, { double: true }, 'left', true],
    ] as const) {
      // a click uses its picture up
      const { snapshot } = await driver.look(41);
      await driver.click({ snapshot, ...spot, button, double });
      expected.push({ tool: 'click', args: { coords: `${spot.x},${spot.y}`, coordinate_space: 'image_pixels', coordinate_reference: snapshot, snapshot, foreground: true, accept_dispatched: true, ...more } });
    }
    assert.deepEqual(sent(at).filter(({ tool }) => tool === 'click'), expected);
  });

  it('shrinks a very large picture, and clicks where its pixel was', { skip: process.platform !== 'darwin' }, async () => {
    const at = sandbox();
    screen(at, { windows: [{ id: 41, pid: 501, bundleId: 'com.apple.TextEdit', owner: 'TextEdit', layer: 0, bounds: { x: 0, y: 0, width: 8000, height: 4000 } }] });
    const driver = await start(at);
    const { size, picture, snapshot } = await driver.look(41);
    assert.deepEqual(size, { width: 2000, height: 1000 });
    assert.deepEqual([picture.readUInt32BE(16), picture.readUInt32BE(20)], [2000, 1000]);
    await driver.click({ snapshot, x: 500, y: 250, button: 'left', double: false });
    assert.equal(sent(at).at(-1)?.args.coords, '1000,500');
    assert.deepEqual(readdirSync(path.join(at.folder, 'pictures')), []);
  });

  it('types and presses in one window, in front', async () => {
    const at = sandbox();
    const driver = await start(at);
    const text = 'héllo 👋 \\n "quoted"\nsecond line\u2028third';
    await driver.type({ windowId: 41, text });
    await driver.press({ windowId: 41, keys: ['cmd+b'] });
    assert.deepEqual(sent(at), [
      { tool: 'type', args: { text, window_id: 41, foreground: true } },
      { tool: 'press', args: { keys: ['cmd+b'], window_id: 41, foreground: true, accept_dispatched: true } },
    ]);
  });

  it('moves the pointer to the place, then scrolls there', async () => {
    const at = sandbox();
    await (await start(at)).scroll({ x: 500.4, y: 400, direction: 'down', amount: 3 });
    assert.deepEqual(sent(at), [
      { tool: 'move', args: { to: '500,400', foreground: true } },
      { tool: 'scroll', args: { direction: 'down', amount: 3, foreground: true } },
    ]);
  });

  it('says an action is confirmed only when the driver could tell', async () => {
    const at = sandbox();
    const driver = await start(at);
    // Peekaboo answers an error to typing and scrolling in front even when the keys and the wheel went
    assert.deepEqual(await driver.type({ windowId: 41, text: 'a' }), { confirmed: false });
    assert.deepEqual(await driver.scroll({ x: 500, y: 400, direction: 'up', amount: 1 }), { confirmed: false });
    assert.deepEqual(await driver.press({ windowId: 41, keys: ['Return'] }), { confirmed: false });
  });

  it('fails with the driver’s words when nothing was done', async () => {
    const at = sandbox();
    const driver = await start(at);
    await assert.rejects(driver.click({ snapshot: 'ps1_gone', x: 1, y: 1, button: 'left', double: false }), failsWith('refused', /snapshot is unavailable/));
    assert.equal(driver.alive, true);
  });

  it('opens an app and macOS’s permission windows through the other program when there is one, never through macOS', async () => {
    const at = sandbox();
    const driver = await start(at);
    await driver.open('com.apple.TextEdit');
    await askPermission(at.folder, 'screen', { env: replaced(at) });
    await askPermission(at.folder, 'accessibility', { env: replaced(at) });
    await openPane('screen', { env: replaced(at) });
    await openPane('accessibility', { env: replaced(at) });
    assert.deepEqual(sent(at), [
      { tool: 'open', args: ['-b', 'com.apple.TextEdit'] },
      { tool: 'permissions', args: ['request', 'screen-recording'] },
      { tool: 'permissions', args: ['request', 'event-synthesizing'] },
      { tool: 'open', args: ['x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture'] },
      { tool: 'open', args: ['x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility'] },
    ]);
  });

  it('gives what it opens none of the user’s variables: an app opened by macOS gets its caller’s', async () => {
    const at = sandbox();
    const env = { ...replaced(at), SECRET_TOKEN: 'test-secret' };
    const driver = await startDriver(at.folder, { env });
    drivers.push(driver);
    await driver.open('com.apple.TextEdit');
    await openPane('screen', { env });
    assert.equal(actions(at).length, 2);
    for (const action of actions(at)) assert.equal(action.env.SECRET_TOKEN, undefined);
  });

  it('says a permission request or a pane failed as any other failure', async () => {
    const at = sandbox();
    const env = { OFFICE_COMPUTER_DRIVER: path.join(at.bin, 'absent') };
    await assert.rejects(askPermission(at.folder, 'screen', { env }), failsWith('refused', /permission/));
    await assert.rejects(openPane('screen', { env }), failsWith('refused', /settings/));
  });

  it('uses /usr/bin/open for them otherwise', () => {
    assert.deepEqual(openCommand({}, ['-b', 'com.apple.TextEdit']), ['/usr/bin/open', ['-b', 'com.apple.TextEdit']]);
  });
});

describe('the captures the driver keeps', () => {
  const click = (snapshot: string) => ({ snapshot, x: 1, y: 1, button: 'left' as const, double: false });

  it('are in a folder of its own, without their picture, the last one only, and gone once clicked', async () => {
    const at = sandbox();
    const driver = await start(at);
    const first = await driver.look(41);
    assert.deepEqual(kept(ownHome(at)), [first.snapshot, path.join(first.snapshot, 'snapshot.json')]);
    const second = await driver.look(41);
    assert.deepEqual(kept(ownHome(at)), [second.snapshot, path.join(second.snapshot, 'snapshot.json')]);
    await driver.click(click(second.snapshot));
    assert.deepEqual(kept(ownHome(at)), []);
  });

  it('are gone when a click fails too', async () => {
    const at = sandbox();
    const driver = await start(at);
    await driver.look(41);
    await assert.rejects(driver.click(click('ps1_gone')), failsWith('refused'));
    const { snapshot } = await driver.look(41);
    screen(at, { die: true });
    await assert.rejects(driver.click(click(snapshot)), failsWith('stopped'));
    assert.deepEqual(kept(ownHome(at)), []);
  });

  it('are gone when the driver is killed', async () => {
    const at = sandbox();
    const driver = await start(at);
    await driver.look(41);
    driver.kill();
    assert.deepEqual(kept(ownHome(at)), []);
  });

  it('of an earlier run are gone at the next start, pictures too', async () => {
    const at = sandbox();
    for (const left of [path.join(ownHome(at), '.peekaboo/snapshots/ps1_old/raw.png'), path.join(at.folder, 'pictures/old.png')]) {
      mkdirSync(path.dirname(left), { recursive: true });
      writeFileSync(left, 'left by a crash');
    }
    await start(at);
    assert.deepEqual(kept(ownHome(at)), []);
    assert.deepEqual(readdirSync(path.join(at.folder, 'pictures')), []);
  });

  it('are removed from the account’s home too, should the driver not heed its own', async () => {
    const at = sandbox();
    screen(at, { ignoresHome: true });
    const driver = await start(at);
    const { snapshot } = await driver.look(41);
    assert.deepEqual(kept(accountHome(at)), [snapshot, path.join(snapshot, 'snapshot.json')]);
    await driver.click(click(snapshot));
    assert.deepEqual(kept(accountHome(at)), []);
    await driver.look(41);
    driver.kill();
    assert.deepEqual(kept(accountHome(at)), []);
  });

  it('leave the user’s own Peekaboo captures alone', async () => {
    const at = sandbox();
    screen(at, { ignoresHome: true });
    const theirs = path.join(accountHome(at), '.peekaboo/snapshots/ps1_theirs');
    mkdirSync(theirs, { recursive: true });
    const driver = await start(at);
    await driver.look(41);
    driver.kill();
    assert.deepEqual(kept(accountHome(at)), ['ps1_theirs']);
  });
});

describe('ending the driver', () => {
  it('kills it and all it started within a second while a call hangs', async () => {
    const at = sandbox();
    const driver = await start(at);
    screen(at, { hang: true });
    const calls = [driver.look(41), driver.type({ windowId: 41, text: 'a' })];
    const rejected = Promise.all(calls.map((call) => assert.rejects(call, failsWith('stopped'))));
    await until(() => !!started(at).helper);
    const { pid, helper } = started(at);
    const before = Date.now();
    driver.kill();
    await rejected;
    await until(() => !alive(pid) && !alive(helper));
    assert.ok(Date.now() - before < 1000);
    assert.equal(driver.alive, false);
    await assert.rejects(driver.permissions(), failsWith('stopped'));
  });

  it('kills a driver that does not answer in time, so that nothing happens late', async () => {
    const at = sandbox();
    const driver = await start(at, { timeoutMs: 500 });
    screen(at, { hang: true });
    await assert.rejects(driver.permissions(), failsWith('timeout', /did not answer/));
    assert.equal(driver.alive, false);
    await until(() => !alive(started(at).pid));
  });

  it('fails the call under way when the program ends by itself', async () => {
    const at = sandbox();
    const driver = await start(at);
    screen(at, { die: true });
    await assert.rejects(driver.permissions(), failsWith('stopped'));
    assert.equal(driver.alive, false);
  });

  it('fails the start when the program cannot run', async () => {
    const at = sandbox();
    await assert.rejects(startDriver(at.folder, { env: { OFFICE_COMPUTER_DRIVER: path.join(at.bin, 'absent') } }), failsWith('stopped'));
  });
});
