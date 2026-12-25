import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import type http from 'node:http';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, afterEach, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import type { ComputerState } from '../shared/computer.ts';
import { type ComputerOutcome, type ComputerRequest, Computers, type ComputersDeps, findApp, macDriver } from './computer.ts';
import { AgreedApps } from './computer-agreed.ts';
import { DriverError, type Target } from './computer-driver.ts';
import { ComputerWatch } from './computer-watch.ts';

// Nothing here touches the Mac: fake-computer.mjs stands in for the driver and for the watcher.
const FAKE = fileURLToPath(new URL('./fixtures/fake-computer.mjs', import.meta.url));
const root = mkdtempSync(path.join(tmpdir(), 'computers-'));
const made: Computers[] = [];
after(() => rmSync(root, { recursive: true, force: true }));
afterEach(() => { for (const each of made.splice(0)) each.shutdown(); });

const EDIT = { bundleId: 'com.apple.TextEdit', name: 'TextEdit' };
const SAFARI = { bundleId: 'com.apple.Safari', name: 'Safari' };
const TERMINAL = { bundleId: 'com.apple.Terminal', name: 'Terminal' };
const APPS = new Map([EDIT, SAFARI, TERMINAL].map((app) => [app.name, app]));

const windowOf = (app: typeof EDIT, pid: number, id: number) =>
  ({ id, pid, bundleId: app.bundleId, owner: app.name, layer: 0, bounds: { x: 100, y: 100, width: 800, height: 600 } });
const EDITING = windowOf(EDIT, 501, 41);
const ALL_OPEN = [EDITING, windowOf(SAFARI, 601, 61), windowOf(TERMINAL, 701, 71)];
/** the user works in this app, a hand on the keyboard */
const userIn = (app: typeof EDIT) => ({ front: { pid: 501, ...app }, idleMs: 0 });

const MOVES = ['set_window_frame', 'agent_display', 'corner', 'show'];
let cases = 0;
/**
 * A Computers over the fake, and what it did. Session `a` is turned on, the others by the test. `wrap` changes the
 * driver that drives the fake.
 */
async function computer(over: Partial<ComputersDeps> = {}, wrap = (driver: ComputersDeps['driver']) => driver) {
  cases += 1;
  const fake = path.join(root, String(cases), 'fake');
  const folder = path.join(root, String(cases), 'computer');
  mkdirSync(fake, { recursive: true });
  const env = { ...process.env, OFFICE_COMPUTER_DRIVER: FAKE, OFFICE_COMPUTER_WATCH: FAKE, FAKE_COMPUTER: fake };
  const states = new Map<string, ComputerState | null>();
  const interrupted: string[] = [];
  const mac = new Computers({
    folder,
    driver: wrap(macDriver(folder, env)),
    watch: (onReading) => new ComputerWatch(onReading, env),
    support: 'yes',
    host: 'Atrium',
    planMode: () => false,
    atriumInBrowser: () => false,
    isAtriumPage: (url) => url.startsWith('http://127.0.0.1:4848/'),
    inTurn: () => true,
    appNames: async (bundleId) => [...APPS.values()].filter((app) => app.bundleId === bundleId).map(({ name }) => [name, name]),
    appIcon: async (bundleId) => Buffer.from(bundleId),
    always: new AgreedApps(path.join(root, String(cases), 'computer-apps.json'), assert.fail),
    onApps: () => {},
    interrupt: (id) => { interrupted.push(id); },
    onState: (id, state) => { states.set(id, state); },
    findApp: async (name) => { const app = APPS.get(name); return app ? { app } : { close: ['TextEdit'] }; },
    ...over,
  });
  made.push(mac);

  const file = path.join(fake, 'actions.jsonl');
  const all = (): { tool: string; args: Record<string, unknown> }[] =>
    existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').map((line) => JSON.parse(line)) : [];
  const at = {
    mac, fake, folder, states, interrupted,
    screen: (value: object) => writeFileSync(path.join(fake, 'screen.json'), JSON.stringify(value)),
    /** what was done in the apps: not the looks, nor where their windows went */
    done: () => all().filter((each) => !['get_window_state', ...MOVES].includes(each.tool)),
    moves: () => all().filter((each) => MOVES.includes(each.tool)).map(({ tool, args }) => (tool === 'set_window_frame' ? [args.window_id, args.x, args.y] : args.action ?? tool)),
    tools: () => at.done().map((each) => each.tool),
    looks: () => all().filter((each) => each.tool === 'get_window_state' && each.args.include_screenshot !== false).length,
    driverPid: (): number => JSON.parse(readFileSync(path.join(fake, 'driver.json'), 'utf8')).pid,
    state: (id = 'a') => mac.state(id)!,
    card: async (id = 'a') => {
      await until(() => !!mac.state(id)?.card);
      return mac.state(id)!.card!;
    },
    answer: async (answer: 'allow' | 'always' | 'refuse', id = 'a') => { mac.answer(id, (await at.card(id)).id, answer); },
    /** turns a session on and has an app agreed and opened */
    opened: async (id = 'a', app = 'TextEdit') => {
      if (!mac.state(id)?.on) await mac.turnOn(id);
      const open: ComputerRequest = { kind: 'open', app };
      const opening = mac.act(id, open);
      await at.answer('allow', id);
      return at.goneOn(opening, open, id);
    },
    /**
     * What a call whose card was allowed ends with. The programs may take longer to start than a short `waitMs` lasts: the
     * call is then over before the yes, which serves the same call made again, as an agent does.
     */
    goneOn: async (call: Promise<ComputerOutcome>, request: ComputerRequest, id = 'a') => {
      const outcome = await call;
      return ok(outcome.done === 'waiting' && outcome.for === 'card' ? await mac.act(id, request) : outcome);
    },
  };
  await mac.turnOn('a');
  return at;
}

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(done: () => boolean, ms = 5000): Promise<void> {
  const limit = Date.now() + ms;
  while (!done()) {
    assert.ok(Date.now() < limit, 'timed out');
    await pause(10);
  }
}
const alive = (pid: number) => { try { return process.kill(pid, 0); } catch { return false; } };
/** The outcome of a call that must end within a second, and how it ended. */
async function quickly(call: Promise<ComputerOutcome>): Promise<ComputerOutcome> {
  const late = pause(1000).then(() => assert.fail('still waiting after 1 s'));
  return Promise.race([call, late]) as Promise<ComputerOutcome>;
}
function ok(outcome: ComputerOutcome) {
  assert.equal(outcome.done, 'ok', JSON.stringify(outcome));
  return outcome as Extract<ComputerOutcome, { done: 'ok' }>;
}

/** A page watching the picture: what it was sent. */
function viewer() {
  const sent: Buffer[] = [];
  const events: Record<string, () => void> = {};
  const res = {
    writableLength: 0, status: 0, ended: false, destroyed: false,
    destroy() { res.destroyed = true; return res; },
    writeHead(status: number) { res.status = status; return res; },
    write(data: Buffer | string) { sent.push(Buffer.from(data)); return true; },
    end() { res.ended = true; },
    on(name: string, listener: () => void) { events[name] = listener; return res; },
  };
  return {
    res: res as unknown as http.ServerResponse,
    state: res,
    pictures: () => Buffer.concat(sent).toString('latin1').split('\x89PNG').length - 1,
    head: () => Buffer.concat(sent).toString('latin1'),
    leave: () => events.close?.(),
  };
}

describe('the switch and the agreements', () => {
  it('does nothing for a session that has it off', async () => {
    const at = await computer();
    assert.deepEqual(await at.mac.act('b', { kind: 'look' }), { done: 'off' });
    assert.equal(at.mac.state('b'), null);
    assert.equal(at.state().phase, 'ready');
  });

  it('asks for the first action in an app, and not for the second', async () => {
    const at = await computer();
    const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    const card = await at.card();
    assert.deepEqual({ app: card.app, once: card.once, reason: card.reason }, { app: EDIT, once: false, reason: 'new' });
    assert.equal(at.state().phase, 'waiting');
    assert.deepEqual(at.done(), []);
    at.mac.answer('a', card.id, 'allow');
    const opened = ok(await opening);
    assert.deepEqual(opened.app, EDIT);
    assert.equal(opened.picture?.type, 'image/png');
    assert.deepEqual(opened.picture?.size, { width: 400, height: 300 });
    assert.ok(opened.picture!.data.length > 0);
    assert.equal(at.state().card, null);
    assert.equal(at.state().phase, 'acting');
    assert.equal(at.state().holder, 'a');
    assert.deepEqual(at.state().app, EDIT);
    assert.deepEqual(opened.controls, [{ element: 0, role: 'Button', label: 'Save', value: '' }, { element: 1, role: 'TextField', label: 'Name', value: 'Ada' }]);
    assert.deepEqual(at.tools(), ['start']);

    const last = () => at.done().at(-1)!.args;
    ok(await at.mac.act('a', { kind: 'click', at: { x: 10, y: 20 } }));
    assert.deepEqual([last().x, last().y], [10, 20]);
    ok(await at.mac.act('a', { kind: 'click', at: { element: 1 } }));
    assert.match(String(last().element_token), /:3$/);
    ok(await at.mac.act('a', { kind: 'set', element: 1, text: 'Bob' }));
    assert.equal(last().value, 'Bob');
    ok(await at.mac.act('a', { kind: 'type', text: 'Héllo 🙂' }));
    assert.equal(at.done().at(-1)!.args.text, 'Héllo 🙂');
    assert.equal(at.done().at(-1)!.args.window_id, 41);
    ok(await at.mac.act('a', { kind: 'press', keys: ['cmd+b'] }));
    ok(await at.mac.act('a', { kind: 'scroll', direction: 'down' }));
    // without a point, the middle of the window
    assert.deepEqual([last().x, last().y], [200, 150]);
    assert.deepEqual(at.tools(), ['start', 'click', 'click', 'set_value', 'type_text', 'hotkey', 'scroll']);
    assert.equal(at.state().card, null);
  });

  it('records nothing when the user refuses, and asks again the next time', async () => {
    const at = await computer();
    const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    await at.answer('refuse');
    assert.deepEqual(await opening, { done: 'refused', app: EDIT });
    assert.deepEqual(at.done(), []);
    assert.equal(at.looks(), 0);
    const again = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    await at.answer('refuse');
    await again;
    assert.deepEqual(at.done(), []);
  });

  it('ignores an answer to another card', async () => {
    const at = await computer();
    void at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    const card = await at.card();
    at.mac.answer('a', 'old-card', 'allow');
    assert.equal(at.state().card?.id, card.id);
  });

  it('goes on in its own app while the user works in another one', async () => {
    const at = await computer();
    await at.opened();
    at.screen(userIn(SAFARI));
    ok(await at.mac.act('a', { kind: 'type', text: 'x' }));
    assert.equal(at.state().card, null);
    assert.equal(at.done().at(-1)!.args.window_id, 41);
  });

  it('acts in nothing before an app was opened', async () => {
    const at = await computer();
    assert.deepEqual(await at.mac.act('a', { kind: 'look' }), { done: 'blocked', why: 'noApp' });
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'x' }), { done: 'blocked', why: 'noApp' });
  });

  it('asks a terminal at each action, for that action only', async () => {
    const at = await computer({ limits: { waitMs: 400 } });
    at.screen({ windows: ALL_OPEN });
    await at.opened('a', 'Terminal');
    const ls: ComputerRequest = { kind: 'type', text: 'ls' };
    const first = at.mac.act('a', ls);
    const card = await at.card();
    assert.deepEqual({ app: card.app, once: card.once, reason: card.reason }, { app: TERMINAL, once: true, reason: 'terminal' });
    at.mac.answer('a', card.id, 'allow');
    await at.goneOn(first, ls);
    assert.deepEqual(at.tools(), ['start', 'type_text']);
    assert.equal((await at.mac.act('a', ls)).done, 'waiting');
    // the yes to that card is for what was asked, not for another action
    at.mac.answer('a', at.state().card!.id, 'allow');
    assert.equal((await at.mac.act('a', { kind: 'type', text: 'rm' })).done, 'waiting');
    assert.deepEqual(at.tools(), ['start', 'type_text']);
  });

  it('says on the card all that the yes covers, with what nobody would see', async () => {
    const at = await computer({ limits: { waitMs: 300 } });
    at.screen({ windows: ALL_OPEN });
    await at.opened('a', 'Terminal');
    const asked = async (request: ComputerRequest) => {
      const call = at.mac.act('a', request);
      const card = await at.card();
      at.mac.answer('a', card.id, 'refuse');
      await call;
      return card.asked;
    };
    assert.deepEqual(await asked({ kind: 'type', text: 'ls\r\nrm -rf x\u202e\u200b\n' }), { kind: 'type', text: 'ls\nrm -rf x<U+202E><U+200B>\n' });
    assert.deepEqual(await asked({ kind: 'set', element: 1, text: 'x\u200b' }), { kind: 'type', text: 'x<U+200B>' });
    assert.deepEqual(await asked({ kind: 'press', keys: ['return'] }), { kind: 'press', keys: 'return' });
    assert.deepEqual(await asked({ kind: 'look' }), { kind: 'look' });
    assert.deepEqual(await asked({ kind: 'click', at: { element: 0 } }), { kind: 'click', button: 'left', double: false, at: { x: 30, y: 20, width: 400, height: 300 } });
  });

  it('asks about a window that shows Atrium, and about any browser while Atrium is open in one', async () => {
    const page = { role: 'AXWebArea', label: 'Atrium', url: 'http://127.0.0.1:4848/', actions: [] };
    for (const text of ['type', 'look'] as const) {
      const at = await computer({ limits: { waitMs: 300 } });
      await at.opened();
      // the page came after the agent's last look
      at.screen({ elements: [page] });
      if (text === 'look') await at.mac.act('a', { kind: 'look' });
      assert.equal((await at.mac.act('a', { kind: 'type', text: 'x' })).done, 'waiting');
      assert.equal(at.state().card?.reason, 'atrium');
      assert.deepEqual(at.tools(), ['start']);
    }
    const at = await computer({ atriumInBrowser: () => true, limits: { waitMs: 300 } });
    at.screen({ windows: ALL_OPEN });
    await at.opened('a', 'Safari');
    assert.equal((await at.mac.act('a', { kind: 'type', text: 'x' })).done, 'waiting');
    assert.equal(at.state().card?.reason, 'atrium');
  });

  it('names on the card every app that bears the identifier the yes is for', async () => {
    const at = await computer({ appNames: async () => [['Slack', 'Slack']], findApp: async () => ({ app: { bundleId: 'com.tinyspeck.slackmacgap', name: 'Calculator' } }), limits: { waitMs: 300 } });
    const call = at.mac.act('a', { kind: 'open', app: 'Calculator' });
    const card = await at.card();
    assert.deepEqual(card.app, { bundleId: 'com.tinyspeck.slackmacgap', name: 'Slack / Calculator' });
    at.mac.answer('a', card.id, 'refuse');
    await call;
  });

  it('gives the icon of the app it is in or asks for, and of no other', async () => {
    const at = await computer();
    assert.equal(await at.mac.icon('a', EDIT.bundleId), null);
    await at.opened();
    assert.equal(String(await at.mac.icon('a', EDIT.bundleId)), EDIT.bundleId);
    assert.equal(await at.mac.icon('a', SAFARI.bundleId), null);
    assert.equal(await at.mac.icon('b', EDIT.bundleId), null);
  });

  it('keeps an app agreed to for good, in every session, until it is taken back', async () => {
    const told: string[][] = [];
    const at = await computer({ onApps: (apps) => { told.push(apps.map((app) => app.name)); }, limits: { waitMs: 300 } });
    const open: ComputerRequest = { kind: 'open', app: 'TextEdit' };
    const opening = at.mac.act('a', open);
    assert.equal((await at.card()).always, true);
    await at.answer('always');
    await at.goneOn(opening, open);
    at.mac.turnEnded('a');
    await at.mac.turnOn('b');
    ok(await at.mac.act('b', { kind: 'open', app: 'TextEdit' }));
    at.mac.forgetApp(EDIT.bundleId);
    assert.deepEqual(told, [['TextEdit'], []]);
    at.screen({});
    assert.equal((await at.mac.act('b', { kind: 'look' })).done, 'waiting');
  });

  it('never agrees for good to an app asked each time, nor to one that shares its identifier', async () => {
    const at = await computer({ limits: { waitMs: 300 } });
    at.screen({ windows: ALL_OPEN });
    const open: ComputerRequest = { kind: 'open', app: 'Terminal' };
    const opening = at.mac.act('a', open);
    assert.equal((await at.card()).always, false);
    await at.answer('always');
    await at.goneOn(opening, open);
    assert.deepEqual(at.mac.apps(), []);

    const browser = await computer({ limits: { waitMs: 300 } });
    const surfing = browser.mac.act('a', { kind: 'open', app: 'Safari' });
    assert.equal((await browser.card()).always, false);
    await browser.answer('refuse');
    await surfing;

    const shared = await computer({ appNames: async () => [['TextEdit', 'TextEdit'], ['Other', 'Other']], limits: { waitMs: 300 } });
    const editing = shared.mac.act('a', { kind: 'open', app: 'TextEdit' });
    assert.equal((await shared.card()).always, false);
    await shared.answer('refuse');
    await editing;
  });

  it('does nothing once the turn is over', async () => {
    let turn = true;
    const at = await computer({ inTurn: () => turn });
    await at.opened();
    turn = false;
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'a' }), { done: 'failed', why: 'turnEnded' });
    assert.deepEqual(at.tools(), ['start']);
  });

  it('types a long text in parts, whole characters each', async () => {
    const at = await computer();
    await at.opened();
    const text = `${'a'.repeat(199)}😀${'b'.repeat(30)}`;
    ok(await at.mac.act('a', { kind: 'type', text }));
    const typed = at.done().filter((each) => each.tool === 'type_text').map((each) => String(each.args.text));
    assert.deepEqual(typed, [`${'a'.repeat(199)}😀`, 'b'.repeat(30)]);
  });

  it('keeps the card when the wait is over, and takes the answer at the next call', async () => {
    const at = await computer({ limits: { waitMs: 400 } });
    const open = { kind: 'open', app: 'TextEdit' } as const;
    assert.deepEqual(await at.mac.act('a', open), { done: 'waiting', for: 'card', holder: 'a', app: EDIT });
    assert.ok(at.state().card);
    await at.answer('refuse');
    assert.deepEqual(await at.mac.act('a', open), { done: 'refused', app: EDIT });
    assert.equal(at.state().card, null);
    assert.equal((await at.mac.act('a', open)).done, 'waiting');
    await at.answer('allow');
    ok(await at.mac.act('a', open));
    assert.deepEqual(at.tools(), ['start']);
  });

  it('refuses an app it cannot name for sure, with the close ones', async () => {
    const at = await computer();
    assert.deepEqual(await at.mac.act('a', { kind: 'open', app: 'Text' }), { done: 'unknownApp', close: ['TextEdit'] });
    assert.deepEqual(at.done(), []);
  });

  it('only looks in plan mode', async () => {
    let planMode = false;
    const at = await computer({ planMode: () => planMode });
    await at.opened();
    planMode = true;
    ok(await at.mac.act('a', { kind: 'look' }));
    assert.deepEqual(await at.mac.act('a', { kind: 'click', at: { x: 1, y: 1 } }), { done: 'blocked', why: 'planMode' });
    assert.deepEqual(at.tools(), ['start']);
  });

  it('aims only at what is in the last picture', async () => {
    const at = await computer();
    const click = { kind: 'click', at: { x: 1, y: 1 } } as const;
    assert.deepEqual(await at.mac.act('a', click), { done: 'blocked', why: 'noPicture' });
    await at.opened();
    for (const [x, y] of [[-1, 0], [400, 0], [0, 300], [Number.NaN, 0]]) {
      assert.deepEqual(await at.mac.act('a', { kind: 'click', at: { x, y } }), { done: 'blocked', why: 'outside' });
    }
    assert.deepEqual(await at.mac.act('a', { kind: 'click', at: { element: 2 } }), { done: 'blocked', why: 'noElement' });
    // another window of the same app took its place
    at.screen({ windows: [windowOf(EDIT, 501, 42)] });
    assert.deepEqual(await at.mac.act('a', click), { done: 'blocked', why: 'stalePicture' });
    assert.deepEqual(at.tools(), ['start']);
  });

  it('says a text is confirmed only when each of its parts was', async () => {
    // a driver that could tell what some of the keys did: not the first ones
    const at = await computer({}, (driver) => ({
      ...driver,
      start: async () => {
        const real = await driver.start();
        return Object.assign(real, {
          type: async (_target: object, text: string) => ({ confirmed: text !== 'a' }),
          press: async () => ({ confirmed: true }),
        });
      },
    }));
    await at.opened();
    assert.equal(ok(await at.mac.act('a', { kind: 'type', text: 'b\tb' })).confirmed, true);
    assert.equal(ok(await at.mac.act('a', { kind: 'type', text: 'a\tb' })).confirmed, false);
  });

  it('judges each part of a text on its own: a tab or a return may lead anywhere', async () => {
    let typed = 0;
    const at = await computer({ limits: { waitMs: 1500 } }, (driver) => ({
      ...driver,
      start: async () => {
        const real = await driver.start();
        return Object.assign(Object.create(real), {
          press: async (target: Target, chord: string) => {
            typed += 1;
            if (typed === 3) at.screen({ password: true });
            return real.press(target, chord);
          },
        }) as typeof real;
      },
    }));
    await at.opened();
    ok(await at.mac.act('a', { kind: 'type', text: 'name\tsecret\r\n' }));
    assert.deepEqual(at.done().slice(1).map(({ tool, args }) => [tool, args.text ?? args.key]),
      [['type_text', 'name'], ['press_key', 'tab'], ['type_text', 'secret'], ['press_key', 'return']]);
    // the third key leads to a password field: the rest is not typed
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'one\ntwo' }), { done: 'blocked', why: 'password', typed: 3 });
    assert.equal(at.done().at(-1)!.args.key, 'return');
  });
});

describe('the screen nobody sees', () => {
  const taken = ['create', 'corner', [41, 5000, 5040], 'show'];
  const givenBack = [[41, 100, 100], 'remove'];

  it('holds the window while the agent uses it, and gives it back when the turn ends', async () => {
    const at = await computer();
    await at.opened();
    ok(await at.mac.act('a', { kind: 'click', at: { element: 0 } }));
    assert.deepEqual(at.moves(), taken);
    at.mac.turnEnded('a');
    await until(() => at.moves().length === taken.length + givenBack.length);
    assert.deepEqual(at.moves().slice(taken.length), givenBack);
  });

  it('gives it back on Stop too, even with an action under way', async () => {
    const at = await computer();
    await at.opened();
    const typing = at.mac.act('a', { kind: 'type', text: 'x'.repeat(2000) });
    await pause(300);
    at.mac.stop('a');
    await typing;
    await until(() => at.moves().length === taken.length + givenBack.length);
  });

  it('gives it back as soon as the user goes to the app, and takes it again once they left', async () => {
    const at = await computer();
    await at.opened();
    at.screen({ front: { pid: 501, ...EDIT } });
    await until(() => at.moves().length === taken.length + givenBack.length);
    ok(await at.mac.act('a', { kind: 'type', text: 'x' }));
    assert.equal(at.moves().length, taken.length + givenBack.length);
    at.screen({});
    await pause(300);
    // a point of the picture taken before the move no longer holds
    assert.deepEqual(await at.mac.act('a', { kind: 'click', at: { x: 1, y: 1 } }), { done: 'blocked', why: 'stalePicture' });
    ok(await at.mac.act('a', { kind: 'look' }));
    ok(await at.mac.act('a', { kind: 'click', at: { x: 1, y: 1 } }));
  });

  it('is done without when it cannot be had', async () => {
    const at = await computer({}, (driver) => ({
      ...driver,
      start: async () => Object.assign(Object.create(await driver.start()), { addAgentScreen: async () => { throw new DriverError('refused', 'No display.'); } }),
    }));
    await at.opened();
    ok(await at.mac.act('a', { kind: 'click', at: { x: 1, y: 1 } }));
    assert.deepEqual(at.moves(), ['show']);
  });
});

describe('the user in the same app', () => {
  it('has the agent wait, then go on by itself once they stop', async () => {
    const at = await computer();
    await at.opened();
    at.screen(userIn(EDIT));
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    await until(() => at.state().phase === 'paused');
    await pause(300);
    assert.deepEqual(at.tools(), ['start']);
    at.screen({ front: { pid: 501, ...EDIT } });
    ok(await typing);
    assert.equal(at.state().phase, 'acting');
  });

  it('has it say that it waits when they do not stop, and lets it look meanwhile', async () => {
    const at = await computer({ limits: { waitMs: 400 } });
    await at.opened();
    at.screen(userIn(EDIT));
    assert.deepEqual(await at.mac.act('a', { kind: 'press', keys: ['return'] }), { done: 'waiting', for: 'user', holder: 'a' });
    assert.ok(ok(await at.mac.act('a', { kind: 'look' })).picture);
    assert.deepEqual(at.tools(), ['start']);
  });
});

describe('a linked device that is revoked', () => {
  it('has its picture stream cut, not the computer’s page', async () => {
    const at = await computer();
    const phone = viewer();
    const desk = viewer();
    at.mac.watch('a', phone.res, 'phone');
    at.mac.watch('a', desk.res);
    at.mac.cutOff(['phone']);
    assert.equal(phone.state.destroyed, true);
    assert.equal(desk.state.destroyed, false);
    await at.opened();
    assert.equal(phone.pictures(), 0);
    assert.ok(desk.pictures() > 0);
  });
});

describe('one mouse', () => {
  it('makes a second session wait, then act once the first turn ends', async () => {
    const at = await computer();
    await at.opened();
    await at.mac.turnOn('b');
    const second = at.mac.act('b', { kind: 'open', app: 'TextEdit' });
    await until(() => at.state('b').phase === 'waiting');
    assert.equal(at.state('b').holder, 'a');
    assert.equal(at.state('b').card, null);
    at.mac.turnEnded('a');
    await at.answer('allow', 'b');
    ok(await second);
    assert.equal(at.state('a').holder, 'b');
    assert.equal(at.state('a').phase, 'ready');
    // turned off and on again it was not: the agreement of `a` stands
    at.mac.turnEnded('b');
    ok(await at.mac.act('a', { kind: 'look' }));
  });

  it('answers that it still waits, and keeps the place', async () => {
    const at = await computer({ limits: { waitMs: 200 } });
    const open = { kind: 'open', app: 'TextEdit' } as const;
    await at.mac.act('a', open);
    await at.mac.turnOn('b');
    await at.mac.turnOn('c');
    assert.deepEqual(await at.mac.act('b', open), { done: 'waiting', for: 'mouse', holder: 'a' });
    await at.mac.act('c', open);
    at.mac.turnEnded('a');
    assert.equal(at.state('c').holder, 'b');
    assert.equal(at.state('c').phase, 'waiting');
  });

  it('frees the mouse after a while without an action', async () => {
    const at = await computer({ limits: { mouseIdleMs: 300 } });
    await at.opened();
    await at.mac.turnOn('b');
    const second = at.mac.act('b', { kind: 'open', app: 'TextEdit' });
    await at.answer('allow', 'b');
    ok(await second);
    await until(() => at.state().holder === null);
    assert.equal(at.state('b').phase, 'ready');
  });

  it('lets no session act while a card is open', async () => {
    const at = await computer({ limits: { waitMs: 300 } });
    await at.opened();
    await at.mac.act('a', { kind: 'open', app: 'Safari' });
    assert.ok(at.state().card);
    await at.mac.turnOn('b');
    assert.equal((await at.mac.act('b', { kind: 'open', app: 'TextEdit' })).done, 'waiting');
    assert.deepEqual(at.tools(), ['start']);
  });

  it('does not judge on a reading of the very millisecond of the call: it may show the screen from before', async () => {
    let clock = 1000;
    const seen = (secure: boolean) => ({ at: clock, front: { pid: 501, ...EDIT }, windows: [EDITING], secure, idleMs: 60_000 });
    let last = seen(false);
    let tell = () => {};
    const at = await computer({
      now: () => clock,
      watch: (onReading) => {
        tell = () => onReading(last);
        return { start: () => {}, stop: () => {}, last: () => last };
      },
    });
    const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    await pause(100);
    assert.equal(at.state().card, null, 'nothing is judged yet');
    clock = 1200;
    last = seen(false);
    tell();
    assert.deepEqual((await at.card()).app, EDIT);
    at.mac.stop('a');
    await opening;
  });
});

describe('stop', () => {
  it('ends a hung action at once, kills the driver, interrupts the turn and frees the mouse', async () => {
    const at = await computer();
    await at.opened();
    at.screen({ hang: true });
    const hung = at.mac.act('a', { kind: 'type', text: 'x' });
    await pause(400);
    const pid = at.driverPid();
    at.mac.stop('a');
    assert.deepEqual(await quickly(hung), { done: 'stopped' });
    await until(() => !alive(pid), 1000);
    assert.deepEqual(at.interrupted, ['a']);
    assert.equal(at.state().on, false);
    assert.equal(at.state().holder, null);
    at.screen({});
    await at.opened('b');
  });

  it('ends the driver of an action under way whatever another session was turned on meanwhile', async () => {
    for (const end of ['turnOff', 'turnEnded', 'rest'] as const) {
      const at = await computer();
      await at.opened();
      at.screen({ hang: true });
      const hung = at.mac.act('a', { kind: 'type', text: 'x' });
      await pause(400);
      const pid = at.driverPid();
      // its check of the permissions would hang too: the holder's call is under way
      void at.mac.turnOn('b');
      await pause(200);
      at.mac[end]('a');
      await quickly(hung);
      await until(() => !alive(pid), 1000);
    }
  });

  it('ends a call that waits for the mouse, and leaves the holder alone', async () => {
    const at = await computer();
    await at.opened();
    const pid = at.driverPid();
    await at.mac.turnOn('b');
    const second = at.mac.act('b', { kind: 'look' });
    await pause(100);
    at.mac.stop('b');
    assert.deepEqual(await quickly(second), { done: 'stopped' });
    assert.ok(alive(pid));
    assert.equal(at.state().holder, 'a');
    ok(await at.mac.act('a', { kind: 'look' }));
  });

  it('ends a call that waits on a card, and closes the card', async () => {
    const at = await computer();
    const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    const card = await at.card();
    at.mac.stop('a');
    assert.deepEqual(await quickly(opening), { done: 'stopped' });
    assert.equal(at.state().card, null);
    at.mac.answer('a', card.id, 'allow');
    await pause(300);
    assert.deepEqual(at.done(), []);
  });

  it('ends a call that waits for the user to leave the app', async () => {
    const at = await computer();
    await at.opened();
    at.screen(userIn(EDIT));
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    await until(() => at.state().phase === 'paused');
    at.mac.stop('a');
    assert.deepEqual(await quickly(typing), { done: 'stopped' });
    assert.deepEqual(at.tools(), ['start']);
  });

  it('turns the session off and ends its turn even when the driver cannot be stopped cleanly', async () => {
    const at = await computer({}, (driver) => ({
      ...driver,
      start: async () => {
        const each = await driver.start();
        const { kill } = each;
        each.kill = () => { kill.call(each); throw new Error('EPERM'); };
        return each;
      },
    }));
    await at.opened();
    at.mac.stop('a');
    await until(() => at.interrupted.length === 1);
    assert.equal(at.state().on, false);
  });

  it('does not wait for the interrupt', async () => {
    const at = await computer({ interrupt: () => new Promise<void>(() => {}) });
    at.mac.stop('a');
    assert.equal(at.state().on, false);
  });
});

describe('a driver or a watcher that dies', () => {
  it('fails the action under way and frees the mouse', async () => {
    const at = await computer();
    await at.opened();
    at.screen({ hang: true });
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    await pause(400);
    process.kill(at.driverPid(), 'SIGKILL');
    assert.equal((await quickly(typing)).done, 'failed');
    assert.equal(at.state().holder, null);
    at.screen({});
    ok(await at.mac.act('a', { kind: 'look' }));
  });

  it('reads the screen once the driver is there, not before it was started', async () => {
    for (const change of ['password', 'user'] as const) {
      let slow = false;
      const at = await computer({ limits: { driverIdleMs: 1500, waitMs: 1500 } }, (driver) => ({
        ...driver,
        start: async () => {
          if (slow) await pause(1000);
          return driver.start();
        },
      }));
      await at.opened();
      const pid = at.driverPid();
      await until(() => !alive(pid));
      slow = true;
      const call = at.mac.act('a', { kind: 'type', text: 'secret' });
      await pause(400);
      at.screen(change === 'password' ? { secure: true, front: { pid: 501, ...EDIT } } : userIn(EDIT));
      assert.deepEqual(await call, change === 'password' ? { done: 'blocked', why: 'password' } : { done: 'waiting', for: 'user', holder: 'a' });
      assert.deepEqual(at.tools(), ['start']);
    }
  });

  it('goes on with nothing once the screen cannot be read', async () => {
    const at = await computer();
    const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    await at.card();
    at.screen({ die: true });
    assert.deepEqual(await quickly(opening), { done: 'failed', why: 'noReading' });
    assert.equal(at.state().card, null);
    assert.equal(at.state().holder, null);
    assert.deepEqual(at.done(), []);
  });
});

describe('pictures', () => {
  it('gives none of a password field, to the agent nor to the viewers, and drops the last one', async () => {
    const at = await computer({ limits: { lookMs: 100 } });
    await at.opened();
    at.screen({ secure: true, front: { pid: 501, ...EDIT } });
    await until(() => at.state().hidden === 'password');
    const page = viewer();
    at.mac.watch('a', page.res);
    await pause(400);
    assert.equal(page.pictures(), 0);
    assert.deepEqual(await at.mac.act('a', { kind: 'look' }), { done: 'blocked', why: 'password' });
    assert.equal(page.pictures(), 0);
    at.screen({});
    await until(() => page.pictures() > 0);
    assert.equal(at.state().hidden, null);
  });

  it('gives none when the list of what is on screen is cut short: a password field may be missing from it', async () => {
    const at = await computer();
    await at.opened();
    at.screen({ cut: true });
    const looked = ok(await at.mac.act('a', { kind: 'look' }));
    assert.equal(looked.picture, null);
    assert.equal(looked.hidden, 'password');
    const page = viewer();
    at.mac.watch('a', page.res);
    assert.equal(page.pictures(), 0);
    assert.deepEqual(await at.mac.act('a', { kind: 'click', at: { x: 1, y: 1 } }), { done: 'blocked', why: 'noPicture' });
  });

  it('gives one of an app whose window is not on screen, which can be used all the same', async () => {
    const at = await computer();
    at.screen({ windows: [], offScreen: [{ ...EDITING, title: 'Untitled' }] });
    const opened = await at.opened();
    assert.ok(opened.picture);
    ok(await at.mac.act('a', { kind: 'click', at: { element: 0 } }));
    at.screen({ windows: [], offScreen: [] });
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'x' }), { done: 'blocked', why: 'noWindow' });
  });

  describe('of a window the driver cannot read', () => {
    const main = EDITING;
    /** what TextEdit lays over its window while one types: a window of its own, no window for Accessibility */
    const bubble = { ...main, id: 42, bounds: { x: 200, y: 200, width: 120, height: 40 }, unreadable: true };

    it('shows the window under the app’s suggestion bubble, which can be clicked and typed in', async () => {
      const at = await computer();
      await at.opened();
      at.screen({ windows: [bubble, main] });
      const typed = ok(await at.mac.act('a', { kind: 'type', text: 'hello' }));
      assert.deepEqual(typed.picture?.size, { width: 400, height: 300 });
      assert.deepEqual(ok(await at.mac.act('a', { kind: 'look' })).picture?.size, { width: 400, height: 300 });
      ok(await at.mac.act('a', { kind: 'type', text: 'again' }));
      assert.equal(at.done().at(-1)!.args.window_id, 41);
      ok(await at.mac.act('a', { kind: 'click', at: { x: 10, y: 20 } }));
      assert.equal(at.done().at(-1)!.args.window_id, 41);
    });

    it('takes the picture again when the bubble came while it was taken', async () => {
      let during = () => {};
      const at = await computer({}, (driver) => ({
        ...driver,
        start: async () => {
          const real = await driver.start();
          return Object.assign(Object.create(real), {
            look: async (...asked: Parameters<typeof real.look>) => { const seen = await real.look(...asked); during(); return seen; },
          }) as typeof real;
        },
      }));
      await at.opened();
      during = () => at.screen({ windows: [bubble, main] });
      assert.ok(ok(await at.mac.act('a', { kind: 'type', text: 'hello' })).picture);
    });

    it('withholds the window under it too when it holds a password field', async () => {
      const at = await computer();
      at.screen({ windows: [bubble, main], password: true });
      const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
      await at.answer('allow');
      const opened = ok(await opening);
      assert.deepEqual([opened.picture, opened.hidden], [null, 'password']);
    });

    it('neither types in another document of the app nor shows it, when it cannot be read', async () => {
      const at = await computer();
      await at.opened();
      at.screen({ windows: [{ ...main, id: 43, unreadable: true }, main] });
      assert.equal((await at.mac.act('a', { kind: 'type', text: 'x' })).done, 'failed');
      assert.equal((await at.mac.act('a', { kind: 'look' })).done, 'failed');
      assert.deepEqual(at.tools(), ['start']);
    });

    it('tries once more', async () => {
      const at = await computer();
      await at.opened();
      at.screen({ windows: [{ ...main, unreadable: 'once' }] });
      assert.ok(ok(await at.mac.act('a', { kind: 'look' })).picture);
    });

    it('says what was done all the same, and that the picture is missing', async () => {
      const at = await computer();
      at.screen({ windows: [{ ...main, unreadable: true }] });
      const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
      await at.answer('allow');
      const opened = ok(await opening);
      assert.deepEqual([opened.app, opened.picture, opened.hidden, opened.unread], [EDIT, null, null, true]);
      assert.equal((await at.mac.act('a', { kind: 'look' })).done, 'failed');
    });
  });

  it('streams the last one, then one now and then while someone watches and the session has the mouse', async () => {
    const at = await computer({ limits: { lookMs: 100 } });
    await at.opened();
    const taken = at.looks();
    await pause(300);
    assert.equal(at.looks(), taken, 'nobody watches');
    const page = viewer();
    at.mac.watch('a', page.res);
    assert.equal(page.state.status, 200);
    assert.match(page.head(), /^--frame\r\nContent-Type: image\/png\r\n\r\n/);
    assert.equal(page.pictures(), 1);
    await until(() => page.pictures() >= 3);
    // the agent's click still goes through: it names the latest look
    ok(await at.mac.act('a', { kind: 'click', at: { element: 0 } }));
    at.mac.turnEnded('a');
    await pause(200);
    const after = at.looks();
    await pause(300);
    assert.equal(at.looks(), after, 'no mouse, no look');
    page.leave();
  });

  it('never looks at an app that was not agreed', async () => {
    const at = await computer({ limits: { lookMs: 100 } });
    await at.opened();
    const page = viewer();
    at.mac.watch('a', page.res);
    at.mac.forgetApp(EDIT.bundleId);
    await pause(400);
    const taken = at.looks();
    await pause(300);
    assert.equal(at.looks(), taken);
  });
});

describe('rest, forget and the end', () => {
  it('forgets the agreements and the pictures when the session rests', async () => {
    const at = await computer();
    await at.opened();
    const page = viewer();
    at.mac.watch('a', page.res);
    at.mac.rest('a');
    assert.equal(at.state().on, false);
    assert.equal(at.state().app, null);
    assert.ok(page.state.ended);
    assert.equal(at.state().holder, null);
    await at.mac.turnOn('a');
    const fresh = viewer();
    at.mac.watch('a', fresh.res);
    assert.equal(fresh.pictures(), 0);
    void at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    assert.deepEqual((await at.card()).app, EDIT);
  });

  it('forgets a session', async () => {
    const at = await computer();
    at.mac.forget('a');
    assert.equal(at.mac.state('a'), null);
    assert.equal(at.states.get('a'), null);
    assert.deepEqual(at.mac.states(), {});
  });

  it('kills the driver long after the last action', async () => {
    const at = await computer({ limits: { driverIdleMs: 1500 } });
    await at.opened();
    const pid = at.driverPid();
    await until(() => !alive(pid));
    ok(await at.mac.act('a', { kind: 'look' }));
  });

  it('kills the driver when the server stops', async () => {
    const at = await computer();
    await at.opened();
    const pid = at.driverPid();
    at.mac.shutdown();
    await until(() => !alive(pid), 1000);
  });
});

describe('what is missing', () => {
  const driverWith = (over: Partial<ComputersDeps['driver']>): ComputersDeps['driver'] => ({
    installed: async () => true,
    install: async () => {},
    start: async () => { throw new DriverError('install', 'Not installed.'); },
    ask: async () => {},
    openPane: async () => {},
    ...over,
  });

  it('says the permissions macOS has not given, and checks them again', async () => {
    const at = await computer();
    at.screen({ permissions: { screen: false, accessibility: false } });
    await at.mac.check();
    assert.deepEqual(at.state().missing, ['screen', 'accessibility']);
    assert.equal(at.state().phase, 'missing');
    assert.deepEqual(await at.mac.act('a', { kind: 'look' }), { done: 'missing', missing: ['screen', 'accessibility'] });
    await at.mac.ask('screen');
    await at.mac.openPane('accessibility');
    assert.deepEqual(at.tools(), ['permissions', 'open']);
    at.screen({});
    await at.mac.check();
    assert.deepEqual(at.state().missing, []);
    assert.equal(at.state().phase, 'ready');
    assert.equal(at.state().host, 'Atrium');
  });

  it('installs the driver, and says why it could not', async () => {
    let installed = false;
    let failure: DriverError | null = new DriverError('network', 'No network.');
    const phases: string[] = [];
    const at = await computer({
      driver: driverWith({
        installed: async () => installed,
        install: async () => {
          phases.push(at.state().phase);
          if (failure) throw failure;
          installed = true;
        },
        start: async () => ({ alive: true, permissions: async () => ({ screen: true, accessibility: true }), kill: () => {} }) as never,
      }),
    });
    assert.deepEqual(at.state().missing, ['install']);
    await at.mac.install();
    assert.deepEqual(phases, ['installing']);
    assert.deepEqual(at.state().missing, ['install']);
    assert.equal(at.state().failure, 'No network.');
    failure = null;
    await at.mac.install();
    assert.deepEqual(at.state().missing, []);
    assert.equal(at.state().failure, undefined);
  });

  it('does not keep what a check saw while the install was under way', async () => {
    let installed = false;
    let slow = false;
    let answer = () => {};
    const at = await computer({
      driver: driverWith({
        installed: async () => {
          const was = installed;
          if (slow) {
            slow = false;
            await new Promise<void>((resolve) => { answer = resolve; });
          }
          return was;
        },
        install: async () => {
          slow = true;
          void at.mac.check();
          installed = true;
          setTimeout(() => answer(), 50);
        },
        start: async () => ({ alive: true, permissions: async () => ({ screen: true, accessibility: true }), kill: () => {} }) as never,
      }),
    });
    await at.mac.install();
    assert.deepEqual(at.state().missing, []);
  });

  it('starts nothing on a Mac too old', async () => {
    const at = await computer({ support: 'oldMac', driver: driverWith({ installed: async () => assert.fail('asked the driver') }) });
    assert.deepEqual(at.state().missing, ['system']);
  });
});

describe('the name of an app', () => {
  const folder = (name: string, apps: Record<string, string>) => {
    const dir = path.join(root, 'apps', name);
    for (const [app, bundleId] of Object.entries(apps)) {
      mkdirSync(path.join(dir, app), { recursive: true });
      writeFileSync(path.join(dir, app, 'id'), bundleId);
    }
    return dir;
  };
  const places = [
    folder('system', { 'TextEdit.app': 'com.apple.TextEdit', 'Notes.app': 'com.apple.Notes' }),
    folder('user', { 'Google Chrome.app': 'com.google.Chrome', 'Notes.app': 'org.other.notes', 'Broken.app': '', 'TextEdit.app': 'com.apple.TextEdit' }),
    path.join(root, 'apps', 'absent'),
  ];
  const find = (name: string) => findApp(name, places, async (app) => readFileSync(path.join(app, 'id'), 'utf8'));

  it('finds it, whatever the case, with or without .app', async () => {
    assert.deepEqual(await find(' textedit.app '), { app: EDIT });
    assert.deepEqual(await find('Google Chrome'), { app: { bundleId: 'com.google.Chrome', name: 'Google Chrome' } });
  });

  it('refuses a doubtful or unknown name, with the close ones', async () => {
    assert.deepEqual(await find('chrome'), { close: ['Google Chrome'] });
    assert.deepEqual(await find('notes'), { close: ['Notes'] });
    assert.deepEqual(await find('Broken'), { close: ['Broken'] });
    assert.deepEqual(await find('Photoshop'), { close: [] });
    assert.deepEqual(await find(''), { close: [] });
  });
});
