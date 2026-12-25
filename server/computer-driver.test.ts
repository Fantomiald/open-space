import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, afterEach, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import { askCommand, askPermission, type Driver, DriverError, type DriverOptions, driverInstalled, installDriver, openCommand, openPane, macCommand, startDriver } from './computer-driver.ts';

const FAKE = fileURLToPath(new URL('./fixtures/fake-computer.mjs', import.meta.url));
const root = mkdtempSync(path.join(tmpdir(), 'computer-driver-'));
const drivers: Driver[] = [];
after(() => rmSync(root, { recursive: true, force: true }));
afterEach(() => { for (const driver of drivers.splice(0)) driver.kill(); });

const WINDOW = { pid: 501, windowId: 41 };

let cases = 0;
function sandbox() {
  cases += 1;
  const dir = path.join(root, String(cases));
  const [fake, folder] = ['fake', 'computer'].map((name) => path.join(dir, name));
  mkdirSync(fake, { recursive: true });
  return { dir, fake, folder };
}
type Sandbox = ReturnType<typeof sandbox>;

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
const sent = (at: Sandbox) => actions(at).filter(({ tool }) => tool !== 'get_window_state').map(({ tool, args }) => ({ tool, args }));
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

const scripts = { skip: process.platform === 'win32' };
const sha256 = (content: string | Buffer) => createHash('sha256').update(content).digest('hex');
const programOf = ({ folder }: Sandbox) => path.join(folder, 'cua-driver', 'CuaDriver.app', 'Contents', 'MacOS', 'cua-driver');

function released(at: Sandbox): { options: DriverOptions; asked: string[]; program: string } {
  const program = `#!${process.execPath}\nprocess.env.FAKE_COMPUTER = ${JSON.stringify(at.fake)};\nimport(${JSON.stringify(new URL('./fixtures/fake-computer.mjs', import.meta.url).href)});\n`;
  const folder = path.join(at.dir, 'release', 'cua-driver-cli', 'CuaDriver.app', 'Contents', 'MacOS');
  mkdirSync(folder, { recursive: true });
  writeFileSync(path.join(folder, 'cua-driver'), program, { mode: 0o755 });
  const file = path.join(at.dir, 'release.tar.gz');
  execFileSync('tar', ['-czf', file, '-C', path.join(at.dir, 'release'), 'cua-driver-cli']);
  const archive = readFileSync(file);
  const asked: string[] = [];
  return {
    asked,
    program,
    options: {
      env: { HOME: at.fake, TMPDIR: tmpdir(), ANTHROPIC_API_KEY: 'sk-test' },
      release: { archive: 'cua-driver-cli.tar.gz', archiveSha256: sha256(archive), programSha256: sha256(program) },
      download: async (url) => { asked.push(url); return archive; },
    },
  };
}

describe('installing Cua Driver', () => {
  it('downloads the pinned release, checks it, and leaves only the program', scripts, async () => {
    const at = sandbox();
    const { options, asked } = released(at);
    mkdirSync(path.join(at.folder, 'node_modules', '@steipete'), { recursive: true });
    assert.equal(await driverInstalled(at.folder, options), false);
    await installDriver(at.folder, options);
    assert.deepEqual(asked, ['https://github.com/trycua/cua/releases/download/cua-driver-rs-v0.85.0/cua-driver-cli.tar.gz']);
    assert.equal(await driverInstalled(at.folder, options), true);
    assert.deepEqual(readdirSync(at.folder), ['cua-driver']);
  });

  it('refuses another archive than the expected one before opening it', scripts, async () => {
    const at = sandbox();
    const { options } = released(at);
    await assert.rejects(installDriver(at.folder, { ...options, download: async () => Buffer.from('else') }), failsWith('checksum', /not the expected/));
    assert.equal(existsSync(at.folder), false);
  });

  it('checks the program again at each start', scripts, async () => {
    const at = sandbox();
    const { options, program } = released(at);
    await installDriver(at.folder, options);
    writeFileSync(programOf(at), `${program}// changed\n`);
    await assert.rejects(startDriver(at.folder, options), failsWith('checksum'));
    assert.equal(existsSync(path.join(at.fake, 'driver.json')), false);
  });

  it('says so when it is not installed, or could not be downloaded', async () => {
    const at = sandbox();
    const { options } = released(at);
    await assert.rejects(startDriver(at.folder, options), failsWith('install', /not installed/));
    await assert.rejects(installDriver(at.folder, { ...options, download: async () => { throw new Error('ENOTFOUND'); } }), failsWith('network'));
  });

  it('is skipped when OFFICE_COMPUTER_DRIVER names another program', async () => {
    const at = sandbox();
    await installDriver(at.folder, { env: replaced(at), download: async () => assert.fail('downloaded') });
    assert.equal(await driverInstalled(at.folder, { env: replaced(at) }), true);
  });

  it('is started as an MCP server, with an environment built from nothing of the user’s', scripts, async () => {
    const at = sandbox();
    const { options } = released(at);
    await installDriver(at.folder, options);
    drivers.push(await startDriver(at.folder, options));
    const { args, env } = started(at);
    assert.deepEqual(args, ['mcp', '--embedded', '--direct']);
    const given = Object.fromEntries(Object.entries(env).filter(([name]) => name !== '__CF_USER_TEXT_ENCODING' && name !== 'FAKE_COMPUTER'));
    const home = path.join(at.folder, 'driver-home');
    assert.deepEqual(given, {
      HOME: home,
      CFFIXED_USER_HOME: home,
      TMPDIR: tmpdir(),
      PATH: '/usr/bin:/bin:/usr/sbin:/sbin',
      CUA_DRIVER_EMBEDDED: '1',
      CUA_DRIVER_RS_TELEMETRY_ENABLED: 'false',
      CUA_TELEMETRY_ENABLED: 'false',
      CUA_DRIVER_RS_UPDATE_CHECK: 'false',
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

  it('looks at one window, with its elements', async () => {
    const at = sandbox();
    const seen = await (await start(at)).look(WINDOW, 'agent');
    assert.equal(seen.type, 'image/png');
    assert.equal(seen.picture.subarray(1, 4).toString(), 'PNG');
    assert.deepEqual(seen.size, { width: 400, height: 300 });
    assert.deepEqual(seen.elements?.[1], { id: 's00000001:1', role: 'AXButton', subrole: '', label: 'Save', value: '', url: '', actionable: true, at: { x: 30, y: 20 } });
    assert.equal(seen.elements?.[2].actionable, false);
  });

  it('tells a password field, and gives no list when the driver cut it short', async () => {
    const at = sandbox();
    const driver = await start(at);
    screen(at, { password: true });
    assert.ok((await driver.elements(WINDOW))?.some((each) => each.subrole === 'AXSecureTextField'));
    screen(at, { cut: true });
    assert.equal(await driver.elements(WINDOW), null);
    assert.equal((await driver.look(WINDOW, 'agent')).elements, null);
  });

  it('reads an answer whose text holds a line separator', async () => {
    const at = sandbox();
    screen(at, { elements: [{ role: 'AXStaticText', label: 'one\u2028two', actions: [] }] });
    assert.ok((await (await start(at)).elements(WINDOW))?.some((each) => each.label === 'one\u2028two'));
  });

  it('acts in one window, always in the background', async () => {
    const at = sandbox();
    const driver = await start(at);
    const { snapshot, elements } = await driver.look(WINDOW, 'agent');
    const element = elements![1].id;
    const left = { button: 'left', double: false } as const;
    await driver.click(WINDOW, { spot: { element }, ...left });
    await driver.click(WINDOW, { spot: { snapshot, x: 3, y: 4 }, ...left });
    await driver.click(WINDOW, { spot: { snapshot, x: 3, y: 4 }, button: 'right', double: false });
    await driver.click(WINDOW, { spot: { element }, button: 'left', double: true });
    await driver.setValue(WINDOW, element, 'green');
    await driver.type(WINDOW, 'héllo 👋\u2028');
    await driver.press(WINDOW, 'Command+comma');
    await driver.press(WINDOW, 'Enter');
    assert.deepEqual(await driver.scroll(WINDOW, { x: 5, y: 6, direction: 'down', amount: 3 }), { confirmed: false });
    const at41 = { session: 'agent', pid: 501, window_id: 41 };
    const behind = { ...at41, delivery_mode: 'background' };
    assert.deepEqual(sent(at), [
      { tool: 'click', args: { ...behind, element_token: element, button: 'left' } },
      { tool: 'click', args: { ...behind, x: 3, y: 4, button: 'left', capture_id: snapshot } },
      { tool: 'right_click', args: { ...behind, x: 3, y: 4 } },
      { tool: 'double_click', args: { ...behind, element_token: element } },
      { tool: 'set_value', args: { ...at41, element_token: element, value: 'green' } },
      { tool: 'type_text', args: { ...behind, text: 'héllo 👋\u2028' } },
      { tool: 'hotkey', args: { ...behind, keys: ['cmd', ','] } },
      { tool: 'press_key', args: { ...behind, key: 'return' } },
      { tool: 'scroll', args: { ...behind, x: 5, y: 6, direction: 'down', amount: 3 } },
    ]);
  });

  it('leaves it to the next picture to tell whether an Electron window scrolled', async () => {
    const at = sandbox();
    screen(at, { electron: true });
    assert.deepEqual(await (await start(at)).scroll(WINDOW, { x: 5, y: 6, direction: 'down', amount: 3 }), { confirmed: false });
  });

  it('keeps the agent’s elements when the viewers look, and fails with the driver’s words once they are old', async () => {
    const at = sandbox();
    const driver = await start(at);
    const { elements } = await driver.look(WINDOW, 'agent');
    const click = { spot: { element: elements![1].id }, button: 'left', double: false } as const;
    await driver.look(WINDOW, 'viewers');
    await driver.elements(WINDOW);
    await driver.click(WINDOW, click);
    await driver.look(WINDOW, 'agent');
    await assert.rejects(driver.click(WINDOW, click), failsWith('refused', /stale/));
    assert.equal(driver.alive, true);
  });

  it('starts an app quietly, and asks it for a window only when it has none', async () => {
    const at = sandbox();
    const driver = await start(at);
    assert.equal(await driver.open('com.apple.TextEdit'), 501);
    assert.equal(await driver.open('com.apple.Notes'), 777);
    assert.deepEqual(sent(at), [
      { tool: 'start', args: ['com.apple.TextEdit'] },
      { tool: 'start', args: ['com.apple.Notes'] },
      { tool: 'launch_app', args: { session: 'agent', bundle_id: 'com.apple.Notes' } },
    ]);
  });

  it('finds the largest titled window of an app, on screen or not', async () => {
    const at = sandbox();
    const window = (id: number, title: string, width: number, layer = 0) => ({ id, pid: 501, title, layer, bounds: { x: 0, y: 0, width, height: 100 } });
    screen(at, { windows: [], offScreen: [window(1, '', 900), window(2, 'Small', 100), window(3, 'Main', 800), window(4, 'Menu', 950, 101)] });
    const driver = await start(at);
    assert.deepEqual(await driver.mainWindow(501), { pid: 501, windowId: 3 });
    assert.equal(await driver.mainWindow(502), null);
  });
});

describe('what goes to macOS itself', () => {
  it('goes to the other program when there is one, with none of the user’s variables', async () => {
    const at = sandbox();
    const env = { ...replaced(at), SECRET_TOKEN: 'test-value' };
    await askPermission('screen', { env });
    await askPermission('accessibility', { env });
    await openPane('screen', { env });
    await openPane('accessibility', { env });
    assert.deepEqual(sent(at), [
      { tool: 'permissions', args: ['screen'] },
      { tool: 'permissions', args: ['accessibility'] },
      { tool: 'open', args: ['x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture'] },
      { tool: 'open', args: ['x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility'] },
    ]);
    for (const action of actions(at)) assert.equal(action.env.SECRET_TOKEN, undefined);
  });

  it('says a permission request or a pane failed as any other failure', async () => {
    const env = { OFFICE_COMPUTER_DRIVER: path.join(sandbox().dir, 'absent') };
    await assert.rejects(askPermission('screen', { env }), failsWith('refused', /permission/));
    await assert.rejects(openPane('screen', { env }), failsWith('refused', /settings/));
  });

  it('uses macOS’s own programs otherwise', () => {
    assert.deepEqual(openCommand({}, ['x']), ['/usr/bin/open', ['x']]);
    assert.equal(askCommand({}, 'screen')[0], '/usr/bin/osascript');
    const [program, args] = macCommand({}, 'start', 'com.apple.TextEdit');
    assert.equal(program, '/usr/bin/osascript');
    assert.deepEqual(args.slice(-2), ['--', 'com.apple.TextEdit']);
  });
});

describe('ending the driver', () => {
  it('kills it and all it started within a second while a call hangs', async () => {
    const at = sandbox();
    const driver = await start(at);
    screen(at, { hang: true });
    const calls = [driver.look(WINDOW, 'agent'), driver.type(WINDOW, 'a')];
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
    await assert.rejects(startDriver(at.folder, { env: { OFFICE_COMPUTER_DRIVER: path.join(at.dir, 'absent') } }), failsWith('stopped'));
  });
});
