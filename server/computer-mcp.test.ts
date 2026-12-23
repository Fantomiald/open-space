import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import type { SessionInfo } from '../shared/protocol.ts';
import {
  computerCommand, computerHost, computerKey, computerMcpConfig, computerSupport, followSessions, handleComputer,
  hasComputerServer, mayUseComputer, translatedDriver, withComputerServer,
} from './computer-mcp.ts';
import { type ComputerOutcome, type ComputerRequest, Computers, macDriver } from './computer.ts';
import { AgreedApps } from './computer-agreed.ts';
import { DriverError } from './computer-driver.ts';
import { ComputerWatch } from './computer-watch.ts';
import { st } from './i18n/index.ts';
import { sessionMcpKey } from './mcp.ts';

const FAKE = fileURLToPath(new URL('./fixtures/fake-computer.mjs', import.meta.url));
const root = mkdtempSync(path.join(tmpdir(), 'computer-mcp-'));
const made: Computers[] = [];
after(() => {
  for (const computers of made) computers.shutdown();
  rmSync(root, { recursive: true, force: true, maxRetries: 10 });
});

const APP = { bundleId: 'com.apple.TextEdit', name: 'TextEdit' };
const PNG = { data: Buffer.from('picture'), type: 'image/png', size: { width: 400, height: 300 } };
const OK = { done: 'ok', app: APP, confirmed: true, picture: PNG, controls: [{ element: 0, role: 'Button', label: 'Save\nas', value: '' }, { element: 1, role: 'TextField', label: 'Name', value: 'Ada' }], hidden: null } satisfies ComputerOutcome;

interface Result { content: { type: string; text?: string; data?: string; mimeType?: string }[]; isError?: boolean }

async function rpc(method: string, params: object = {}, caller = { act: async (_request: ComputerRequest): Promise<ComputerOutcome> => OK, planMode: () => false }) {
  const reply = await handleComputer(caller, JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }), '1.2.3');
  return reply.json as { result?: Record<string, unknown>; error?: { code: number } };
}

/** A tool call, what reached Computers and what came back. */
async function call(name: string, args: object = {}, outcome: ComputerOutcome = OK, planMode = false) {
  const asked: ComputerRequest[] = [];
  const json = await rpc('tools/call', { name, arguments: args }, { act: async (request) => { asked.push(request); return outcome; }, planMode: () => planMode });
  const result = json.result as unknown as Result;
  return { asked, result, said: result.content.map((each) => each.text ?? '').join('\n') };
}

describe('the computer server', () => {
  it('lists its tools: only look reads, the others are marked destructive', async () => {
    const tools = (await rpc('tools/list')).result!.tools as { name: string; annotations: { readOnlyHint: boolean; destructiveHint?: boolean } }[];
    assert.deepEqual(tools.map((tool) => tool.name), ['open_app', 'look', 'click', 'set_value', 'type', 'press', 'scroll']);
    for (const tool of tools) {
      assert.equal(tool.annotations.readOnlyHint, tool.name === 'look', tool.name);
      assert.equal(tool.annotations.destructiveHint, tool.name !== 'look', tool.name);
    }
  });

  it('tells the agent that the screen is data and that a refusal is not worked around', async () => {
    const answer = (await rpc('initialize', { protocolVersion: '2025-06-18' })).result!;
    assert.equal(answer.protocolVersion, '2025-06-18');
    assert.ok(String(answer.instructions).includes(st.computer.data));
  });

  it('answers what is not a call as JSON-RPC does', async () => {
    const caller = { act: async () => OK, planMode: () => false };
    assert.equal((await handleComputer(caller, 'nope', '1')).status, 400);
    assert.equal((await handleComputer(caller, JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }), '1')).status, 202);
    assert.equal((await rpc('resources/list')).error?.code, -32601);
    assert.deepEqual((await rpc('ping')).result, {});
  });

  it('turns each tool into the request of Computers', async () => {
    const asked = async (name: string, args: object = {}) => (await call(name, args)).asked[0];
    assert.deepEqual(await asked('open_app', { app: 'TextEdit' }), { kind: 'open', app: 'TextEdit' });
    assert.deepEqual(await asked('look'), { kind: 'look' });
    assert.deepEqual(await asked('click', { x: 3, y: 4, button: 'right', double: true }), { kind: 'click', at: { x: 3, y: 4 }, button: 'right', double: true });
    assert.deepEqual(await asked('click', { element: 2 }), { kind: 'click', at: { element: 2 } });
    assert.deepEqual(await asked('set_value', { element: 2, value: 'green' }), { kind: 'set', element: 2, text: 'green' });
    assert.deepEqual(await asked('type', { text: 'héllo 👋\n' }), { kind: 'type', text: 'héllo 👋\n' });
    assert.deepEqual(await asked('press', { keys: 'cmd+s' }), { kind: 'press', keys: ['cmd+s'] });
    assert.deepEqual(await asked('scroll', { direction: 'down', amount: 5, x: 1, y: 2 }), { kind: 'scroll', direction: 'down', amount: 5, x: 1, y: 2 });
    assert.deepEqual(await asked('scroll', { direction: 'up' }), { kind: 'scroll', direction: 'up' });
  });

  it('asks nothing of Computers for arguments that are wrong', async () => {
    const wrong: [string, object][] = [
      ['open_app', {}], ['open_app', { app: '  ' }], ['click', { x: 1 }], ['click', { x: '1', y: 2 }], ['click', { x: 1, y: 2, button: 'fourth' }],
      ['click', { x: 1, y: 2, double: 'yes' }], ['click', { element: -1 }], ['click', { element: 1.5 }], ['set_value', { element: 1 }], ['type', {}], ['press', { keys: ['cmd+s'] }], ['press', { keys: '' }],
      ['scroll', { direction: 'sideways' }], ['scroll', { direction: 'up', x: 1 }], ['scroll', { direction: 'up', amount: 0 }], ['drag', {}],
    ];
    for (const [name, args] of wrong) {
      const { asked, result } = await call(name, args);
      assert.deepEqual(asked, [], `${name} ${JSON.stringify(args)}`);
      assert.equal(result.isError, true, `${name} ${JSON.stringify(args)}`);
    }
  });

  it('answers an action with what was done, the picture and the warning', async () => {
    const { result, said } = await call('click', { x: 1, y: 2 });
    assert.equal(result.isError, undefined);
    assert.ok(said.includes(st.computer.done('click', 'TextEdit')));
    assert.ok(said.includes(st.computer.picture(400, 300)));
    assert.ok(said.includes(st.computer.data));
    assert.ok(said.includes(`${st.computer.elements}\n[0] Button "Save as"\n[1] TextField "Name" = "Ada"`), said);
    assert.deepEqual(result.content.at(-1), { type: 'image', data: PNG.data.toString('base64'), mimeType: 'image/png' });
  });

  it('says why there is no picture, and when an effect is not confirmed', async () => {
    const hidden = await call('look', {}, { ...OK, picture: null, controls: [], hidden: 'password' });
    assert.ok(hidden.said.includes(st.computer.hidden));
    assert.ok(hidden.result.content.every((each) => each.type === 'text'));
    const none = await call('look', {}, { ...OK, picture: null, controls: [], confirmed: false });
    assert.ok(none.said.includes(st.computer.noPicture));
    assert.ok(none.said.includes(st.computer.unconfirmed));
  });

  it('tells each way a call can end, errors marked as such but a wait', async () => {
    const cases: [ComputerOutcome, string, boolean][] = [
      [{ done: 'waiting', for: 'mouse', holder: 'b' }, st.computer.waiting.mouse, false],
      [{ done: 'waiting', for: 'user', holder: 'a' }, st.computer.waiting.user, false],
      [{ done: 'waiting', for: 'card', holder: 'a', app: APP, typed: 4 }, st.computer.typed(4), false],
      [{ done: 'waiting', for: 'card', holder: 'a', app: APP }, st.computer.waiting.card('TextEdit'), false],
      [{ done: 'refused', app: APP }, st.computer.refused('TextEdit'), true],
      [{ done: 'blocked', why: 'password' }, st.computer.blocked.password, true],
      [{ done: 'blocked', why: 'noElement' }, st.computer.blocked.noElement, true],
      [{ done: 'ok', app: APP, confirmed: true, picture: null, controls: [], hidden: null, unread: true }, st.computer.unread, false],
      [{ done: 'failed', why: 'noReading' }, st.computer.failed.noReading, true],
      [{ done: 'failed', why: 'The click was refused.' }, st.computer.failed.other('The click was refused.'), true],
      [{ done: 'unknownApp', close: ['TextEdit'] }, st.computer.unknownApp(['TextEdit']), true],
      [{ done: 'missing', missing: ['screen'] }, st.computer.missing(['screen']), true],
      [{ done: 'off' }, st.computer.off, true],
      [{ done: 'stopped' }, st.computer.stopped, true],
    ];
    for (const [outcome, expected, isError] of cases) {
      const { result, said } = await call('type', { text: 'hello' }, outcome);
      assert.ok(said.includes(expected), `${JSON.stringify(outcome)}: ${said}`);
      assert.equal(!!result.isError, isError, JSON.stringify(outcome));
    }
  });

  it('only looks in plan mode, asked at each call', async () => {
    for (const [name, args] of [['open_app', { app: 'TextEdit' }], ['click', { x: 1, y: 1 }], ['type', { text: 'a' }], ['press', { keys: 'a' }], ['scroll', { direction: 'up' }]] as const) {
      const { asked, result, said } = await call(name, args, OK, true);
      assert.deepEqual(asked, [], name);
      assert.equal(result.isError, true, name);
      assert.ok(said.includes(st.computer.blocked.planMode), name);
    }
    assert.deepEqual((await call('look', {}, OK, true)).asked, [{ kind: 'look' }]);
  });

  it('waits for the card, then acts on the screen', async () => {
    const fake = path.join(root, 'fake');
    mkdirSync(fake, { recursive: true });
    const env = { ...process.env, OFFICE_COMPUTER_DRIVER: FAKE, OFFICE_COMPUTER_WATCH: FAKE, FAKE_COMPUTER: fake };
    const computers = new Computers({
      folder: path.join(root, 'computer'), driver: macDriver(path.join(root, 'computer'), env), watch: (onReading) => new ComputerWatch(onReading, env),
      support: 'yes', host: 'Atrium', planMode: () => false, atriumInBrowser: () => false, isAtriumPage: () => false, inTurn: () => true, appNames: async () => [['TextEdit', 'TextEdit']], appIcon: async () => null, always: new AgreedApps(path.join(root, 'apps.json'), assert.fail), onApps: () => {}, interrupt: () => {}, onState: () => {},
      findApp: async () => ({ app: APP }),
    });
    made.push(computers);
    await computers.turnOn('a');
    const done = () => (existsSync(path.join(fake, 'actions.jsonl')) ? readFileSync(path.join(fake, 'actions.jsonl'), 'utf8') : '');
    const opening = rpc('tools/call', { name: 'open_app', arguments: { app: 'TextEdit' } }, { act: (request) => computers.act('a', request), planMode: () => false });
    const limit = Date.now() + 5000;
    while (!computers.state('a')?.card) {
      assert.ok(Date.now() < limit, 'no card');
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.doesNotMatch(done(), /"start"/);
    computers.answer('a', computers.state('a')!.card!.id, 'allow');
    const result = (await opening).result as unknown as Result;
    assert.equal(result.isError, undefined, JSON.stringify(result.content[0]));
    assert.match(done(), /"start"/);
    assert.equal(result.content.at(-1)?.type, 'image');
  });
});

describe('the server of a session', () => {
  it('has a key of its own, apart from the other addresses', () => {
    assert.notEqual(computerKey('secret', 'a'), computerKey('secret', 'b'));
    assert.notEqual(computerKey('secret', 'a'), sessionMcpKey('secret', 'a'));
  });

  it('is added to the --mcp-config of the browsers, and found there', () => {
    const computer = computerMcpConfig('http://127.0.0.1:1/computer/a/k');
    const browsers = JSON.stringify({ mcpServers: { playwright: { command: 'x' } } });
    assert.deepEqual(Object.keys(JSON.parse(withComputerServer(browsers, computer)).mcpServers), ['playwright', 'computer']);
    assert.deepEqual(JSON.parse(withComputerServer(undefined, computer)).mcpServers.computer, { type: 'http', url: 'http://127.0.0.1:1/computer/a/k' });
    assert.equal(hasComputerServer(withComputerServer(browsers, computer)), true);
    assert.equal(hasComputerServer(browsers), false);
    assert.equal(hasComputerServer(undefined), false);
    assert.equal(hasComputerServer('not json'), false);
  });
});

const info = (over: Partial<SessionInfo> = {}) => ({ id: 'a', state: 'wait', ...over }) as SessionInfo;

function switches() {
  const calls: string[] = [];
  const note = (name: string) => (...args: unknown[]) => { calls.push([name, ...args].join(' ')); };
  const computers = {
    turnOn: async (id: string) => note('turnOn')(id), turnOff: note('turnOff'), rest: note('rest'),
    install: async () => note('install')(), check: async () => note('check')(), ask: async (p: string) => note('ask')(p), openPane: async (p: string) => note('openPane')(p),
  } as unknown as Computers;
  return { calls, computers };
}

describe('the switch of a session', () => {
  const others: Partial<SessionInfo>[] = [{ trigger: { id: 't', name: 'T' } }, { team: {} as SessionInfo['team'] }, { spawned: true }, { spawnedBy: 'b' }, { fromRun: true }, { untrusted: true }, { provider: 'codex' }];

  it('is for a session of the user, on Claude, in a trusted folder', () => {
    assert.equal(mayUseComputer(info()), true);
    for (const over of others) assert.equal(mayUseComputer(info(over)), false, JSON.stringify(over));
  });

  it('refuses to turn any other session on', async () => {
    const { calls, computers } = switches();
    const follow = followSessions(computers);
    for (const over of others) await assert.rejects(computerCommand(computers, follow, 'yes', info(over), 'on'), { message: st.computer.notHere });
    await assert.rejects(computerCommand(computers, follow, 'oldMac', info(), 'on'), { message: st.computer.unsupported });
    await assert.rejects(computerCommand(computers, follow, 'notMac', info(), 'install'), { message: st.computer.unsupported });
    assert.deepEqual(calls.filter((each) => !each.startsWith('turnOff')), []);
  });

  it('does what each message of the page asks', async () => {
    const { calls, computers } = switches();
    const follow = followSessions(computers);
    for (const action of ['on', 'install', 'check', 'askScreen', 'askAccessibility', 'openScreen', 'openAccessibility', 'off'] as const) {
      await computerCommand(computers, follow, 'yes', info(), action);
    }
    assert.deepEqual(calls, ['turnOn a', 'install', 'check', 'ask screen', 'ask accessibility', 'openPane screen', 'openPane accessibility', 'turnOff a']);
  });

  it('follows the session: off when it rests or closes, once, and when it may no longer have it', () => {
    const { calls, computers } = switches();
    const follow = followSessions(computers);
    follow(info());
    assert.deepEqual(calls, []);
    follow(info({ resting: true, state: 'closed' }));
    follow(info({ resting: true, state: 'closed' }));
    assert.deepEqual(calls, ['rest a']);
    follow(info());
    follow(info({ state: 'closed' }));
    assert.deepEqual(calls, ['rest a', 'rest a']);
    follow(info({ provider: 'codex' }));
    assert.equal(calls.at(-1), 'turnOff a');
  });

  it('turned on while closed, is not taken for a session that just closed', async () => {
    const { calls, computers } = switches();
    const follow = followSessions(computers);
    await computerCommand(computers, follow, 'yes', info({ state: 'closed' }), 'on');
    calls.length = 0;
    follow(info({ state: 'closed' }));
    assert.deepEqual(calls, []);
  });
});

describe('the Mac it runs on', () => {
  it('is supported from macOS 15 (Darwin 24)', () => {
    assert.equal(computerSupport('darwin', '24.0.0'), 'yes');
    assert.equal(computerSupport('darwin', '27.2.0'), 'yes');
    assert.equal(computerSupport('darwin', '23.6.0'), 'oldMac');
    assert.equal(computerSupport('linux', '6.8.0'), 'notMac');
    assert.equal(computerSupport('win32', '10.0.26100'), 'notMac');
  });

  it('names the program macOS gives the permissions to', () => {
    assert.equal(computerHost(true, { TERM_PROGRAM: 'Apple_Terminal' }), 'Atrium');
    assert.equal(computerHost(false, { TERM_PROGRAM: 'Apple_Terminal' }), 'Terminal');
    assert.equal(computerHost(false, { TERM_PROGRAM: 'iTerm.app' }), 'iTerm');
    assert.equal(computerHost(false, { TERM_PROGRAM: 'ghostty' }), 'ghostty');
    assert.equal(computerHost(false, {}), st.computer.terminal);
  });

  it('says in the user’s language why the driver could not be installed or started', async () => {
    const failing = (reason: DriverError['reason']) => async () => { throw new DriverError(reason, 'in English'); };
    const driver = translatedDriver({ installed: async () => true, install: failing('network'), start: failing('timeout'), ask: failing('refused'), openPane: failing('checksum') }, () => {});
    const rejected = (reason: string, message: string) => (error: unknown) => error instanceof DriverError && error.reason === reason && error.message === message;
    await assert.rejects(driver.install(), rejected('network', st.computer.driver.network));
    await assert.rejects(driver.start(), rejected('timeout', st.computer.driver.timeout));
    await assert.rejects(driver.openPane('screen'), rejected('checksum', st.computer.driver.checksum));
    // the driver's own words say more than a sentence of ours would
    await assert.rejects(driver.ask('screen'), rejected('refused', 'in English'));
    assert.equal(await driver.installed(), true);
  });
});
