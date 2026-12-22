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

/** The environment of a test: the fake program in place of Peekaboo. */
const replaced = ({ fake }: Sandbox): NodeJS.ProcessEnv => ({ ...process.env, OFFICE_COMPUTER_DRIVER: FAKE, FAKE_COMPUTER: fake });

async function start(at: Sandbox, options: { timeoutMs?: number } = {}) {
  const driver = await startDriver(at.folder, { env: replaced(at), ...options });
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
  it('asks npm for the pinned version, with no script and none of the user’s keys, and checks the program', async () => {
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

  it('refuses another program than the expected one, and never starts it', async () => {
    const at = sandbox();
    const env = withNpm(at, program(at));
    // the real constant: what the fake npm wrote is not Peekaboo
    await assert.rejects(installDriver(at.folder, { env }), failsWith('checksum', /not the expected/));
    assert.equal(await driverInstalled(at.folder, { env }), false);
    await assert.rejects(startDriver(at.folder, { env }), failsWith('checksum'));
    assert.equal(existsSync(path.join(at.fake, 'driver.json')), false);
  });

  it('checks the program again at each start', async () => {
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

  it('says plainly that there is no network', async () => {
    const at = sandbox();
    const env = withNpm(at, '', 'npm error code ENOTFOUND\nnpm error network request to https://registry.npmjs.org failed');
    await assert.rejects(installDriver(at.folder, { env }), failsWith('network', /network/));
  });

  it('gives npm’s own words for another failure', async () => {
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
  it('is started as an MCP server, with an environment built from nothing of the user’s', async () => {
    const at = sandbox();
    const options = { env: withNpm(at, program(at)), sha256: sha256(program(at)) };
    await installDriver(at.folder, options);
    drivers.push(await startDriver(at.folder, { ...options, env: { ...options.env, TMPDIR: tmpdir(), SHELL: '/bin/zsh', LANG: 'fr_FR.UTF-8' } }));
    const { args, env } = started(at);
    assert.deepEqual(args, ['mcp', 'serve', '--allow-foreground']);
    // macOS adds this one by itself, and the fake program sets its folder
    const given = Object.fromEntries(Object.entries(env).filter(([name]) => name !== '__CF_USER_TEXT_ENCODING' && name !== 'FAKE_COMPUTER'));
    assert.deepEqual(given, {
      HOME: at.fake,
      TMPDIR: tmpdir(),
      PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
      PEEKABOO_ALLOW_TOOLS: 'see,click,type,press,scroll,move,app,permissions',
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
    assert.deepEqual({ ...args, path: path.dirname(args.path) }, { window_id: 41, include_elements: true, path: path.join(at.folder, 'pictures') });
    assert.deepEqual(readdirSync(path.join(at.folder, 'pictures')), []);
  });

  it('gives the elements a password field is told by', async () => {
    const at = sandbox();
    screen(at, { secure: true });
    const seen = await (await start(at)).look(41);
    assert.ok(seen.elements?.some((each) => each.axRole === 'AXSecureTextField' && each.roleDescription === 'secure text field'));
  });

  it('reads an answer whose text holds a line separator', async () => {
    const at = sandbox();
    screen(at, { front: { pid: 501, bundleId: 'com.apple.TextEdit', name: 'Text\u2028Edit' } });
    assert.equal((await (await start(at)).look(41)).type, 'image/png');
  });

  it('clicks at a pixel of the picture it was given', async () => {
    const at = sandbox();
    const driver = await start(at);
    const { snapshot } = await driver.look(41);
    await driver.click({ snapshot, x: 10, y: 20, button: 'left', double: false });
    await driver.click({ snapshot, x: 10, y: 20, button: 'right', double: false });
    await driver.click({ snapshot, x: 1.5, y: 2, button: 'left', double: true });
    const click = { coords: '10,20', coordinate_space: 'image_pixels', coordinate_reference: snapshot, snapshot, foreground: true, accept_dispatched: true };
    assert.deepEqual(sent(at).slice(1), [
      { tool: 'click', args: click },
      { tool: 'click', args: { ...click, right: true } },
      { tool: 'click', args: { ...click, coords: '1.5,2', double: true } },
    ]);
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

  it('uses /usr/bin/open for them otherwise', () => {
    assert.deepEqual(openCommand({}, ['-b', 'com.apple.TextEdit']), ['/usr/bin/open', ['-b', 'com.apple.TextEdit']]);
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
