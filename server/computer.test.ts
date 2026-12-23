import assert from 'node:assert/strict';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import type http from 'node:http';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, afterEach, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import type { ComputerState } from '../shared/computer.ts';
import { type ComputerOutcome, type ComputerRequest, Computers, type ComputersDeps, findApp, macDriver } from './computer.ts';
import { AgreedApps } from './computer-agreed.ts';
import { DriverError } from './computer-driver.ts';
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
/** The fake screen with this app in front. */
const inFront = (app: typeof EDIT, pid = 601, id = 61) => ({ front: { pid, ...app }, windows: [windowOf(app, pid, id)] });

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
    atriumInFront: () => false,
    atriumShown: () => false,
    inTurn: () => true,
    appNames: async (bundleId) => [...APPS.values()].filter((app) => app.bundleId === bundleId).map(({ name }) => [name, name]),
    appIcon: async (bundleId) => Buffer.from(bundleId),
    always: new AgreedApps(path.join(root, String(cases), 'computer-apps.json'), assert.fail),
    onApps: () => {},
    interrupt: (id) => { interrupted.push(id); },
    onState: (id, state) => { states.set(id, state); },
    findApp: async (name) => { const app = APPS.get(name); return app ? { app } : { close: ['TextEdit'] }; },
    ...over,
    // no time for the hand to settle, but in the tests about it
    limits: { settleMs: 0, ...over.limits },
  });
  made.push(mac);

  const file = path.join(fake, 'actions.jsonl');
  const all = (): { tool: string; args: Record<string, unknown>; at?: { x: number; y: number } }[] =>
    existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').map((line) => JSON.parse(line)) : [];
  const at = {
    mac, fake, folder, states, interrupted,
    screen: (value: object) => writeFileSync(path.join(fake, 'screen.json'), JSON.stringify(value)),
    /** what was done on the screen: not the looks, nor the test's own moves of the pointer */
    done: () => all().filter((each) => each.tool !== 'see' && each.tool !== 'user'),
    tools: () => at.done().map((each) => each.tool),
    looks: () => all().filter((each) => each.tool === 'see').length,
    /** the user moves the mouse */
    move: (x: number, y: number) => appendFileSync(file, `${JSON.stringify({ tool: 'user', at: { x, y } })}\n`),
    driverPid: (): number => JSON.parse(readFileSync(path.join(fake, 'driver.json'), 'utf8')).pid,
    state: (id = 'a') => mac.state(id)!,
    card: async (id = 'a') => {
      await until(() => !!mac.state(id)?.card);
      return mac.state(id)!.card!;
    },
    answer: async (answer: 'allow' | 'always' | 'refuse', id = 'a') => { mac.answer(id, (await at.card(id)).id, answer); },
    /** turns a session on and has TextEdit agreed and opened */
    opened: async (id = 'a') => {
      if (!mac.state(id)?.on) await mac.turnOn(id);
      const opening = mac.act(id, { kind: 'open', app: 'TextEdit' });
      await at.answer('allow', id);
      ok(await opening);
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
    assert.deepEqual(at.done().map(({ tool, args }) => [tool, args]), [['open', ['-b', EDIT.bundleId]]]);

    ok(await at.mac.act('a', { kind: 'click', x: 10, y: 20 }));
    // from the pixels of the picture to the screen's points
    assert.deepEqual(at.done().at(-1)!.at, { x: 120, y: 140 });
    ok(await at.mac.act('a', { kind: 'type', text: 'Héllo 🙂' }));
    assert.equal(at.done().at(-1)!.args.text, 'Héllo 🙂');
    assert.equal(at.done().at(-1)!.args.window_id, 41);
    ok(await at.mac.act('a', { kind: 'press', keys: ['cmd+b'] }));
    ok(await at.mac.act('a', { kind: 'scroll', direction: 'down' }));
    // without a point, the middle of the window
    assert.deepEqual(at.done().at(-2)!.at, { x: 500, y: 400 });
    assert.deepEqual(at.tools(), ['open', 'click', 'type', 'press', 'move', 'scroll']);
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

  it('asks for the app another one put in front between two actions', async () => {
    const at = await computer();
    await at.opened();
    at.screen(inFront(SAFARI));
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    assert.deepEqual((await at.card()).app, SAFARI);
    assert.deepEqual(at.tools(), ['open']);
    await at.answer('refuse');
    assert.equal((await typing).done, 'refused');
    assert.deepEqual(at.tools(), ['open']);
  });

  it('judges again after the card: the app in front changed meanwhile', async () => {
    const at = await computer();
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    const card = await at.card();
    assert.deepEqual(card.app, EDIT);
    at.screen(inFront(SAFARI));
    at.mac.answer('a', card.id, 'allow');
    await until(() => at.state().card?.app.name === 'Safari');
    // TextEdit was brought forward, nothing was typed
    assert.deepEqual(at.tools(), ['open']);
    await at.answer('refuse');
    await typing;
  });

  it('asks a terminal at each action, for that action only', async () => {
    const at = await computer({ limits: { waitMs: 400 } });
    at.screen(inFront(TERMINAL));
    const first = at.mac.act('a', { kind: 'type', text: 'ls' });
    const card = await at.card();
    assert.deepEqual({ once: card.once, reason: card.reason }, { once: true, reason: 'terminal' });
    at.mac.answer('a', card.id, 'allow');
    ok(await first);
    assert.deepEqual(at.tools(), ['open', 'type']);
    assert.equal((await at.mac.act('a', { kind: 'type', text: 'ls' })).done, 'waiting');
    // the yes to that card is for what was asked, not for another action
    at.mac.answer('a', at.state().card!.id, 'allow');
    assert.equal((await at.mac.act('a', { kind: 'type', text: 'rm' })).done, 'waiting');
    assert.deepEqual(at.tools(), ['open', 'type']);
  });

  it('says on the card all that the yes covers, with what nobody would see', async () => {
    const at = await computer({ limits: { waitMs: 300 } });
    at.screen(inFront(TERMINAL));
    const asked = async (request: ComputerRequest) => {
      const call = at.mac.act('a', request);
      const card = await at.card();
      at.mac.answer('a', card.id, 'refuse');
      await call;
      return card.asked;
    };
    assert.deepEqual(await asked({ kind: 'type', text: 'ls\r\nrm -rf x\u202e\u200b\n' }), { kind: 'type', text: 'ls\nrm -rf x<U+202E><U+200B>\n' });
    assert.deepEqual(await asked({ kind: 'press', keys: ['return'] }), { kind: 'press', keys: 'return' });
    assert.deepEqual(await asked({ kind: 'look' }), { kind: 'look' });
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
    const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
    assert.equal((await at.card()).always, true);
    await at.answer('always');
    ok(await opening);
    at.mac.turnEnded('a');
    await at.mac.turnOn('b');
    ok(await at.mac.act('b', { kind: 'open', app: 'TextEdit' }));
    at.mac.forgetApp(EDIT.bundleId);
    assert.deepEqual(told, [['TextEdit'], []]);
    assert.equal((await at.mac.act('b', { kind: 'look' })).done, 'waiting');
  });

  it('never agrees for good to an app asked each time, nor to one that shares its identifier', async () => {
    const at = await computer({ limits: { waitMs: 300 } });
    at.screen(inFront(TERMINAL));
    const typing = at.mac.act('a', { kind: 'type', text: 'ls' });
    assert.equal((await at.card()).always, false);
    await at.answer('always');
    ok(await typing);
    assert.deepEqual(at.mac.apps(), []);

    const browser = await computer({ limits: { waitMs: 300 } });
    const surfing = browser.mac.act('a', { kind: 'open', app: 'Safari' });
    assert.equal((await browser.card()).always, false);
    await browser.answer('refuse');
    await surfing;

    const shared = await computer({ appNames: async () => [['TextEdit', 'TextEdit'], ['Other', 'Other']], limits: { waitMs: 300 } });
    const opening = shared.mac.act('a', { kind: 'open', app: 'TextEdit' });
    assert.equal((await shared.card()).always, false);
    await shared.answer('refuse');
    await opening;
  });

  it('does nothing once the turn is over', async () => {
    let turn = true;
    const at = await computer({ inTurn: () => turn });
    await at.opened();
    turn = false;
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'a' }), { done: 'failed', why: 'turnEnded' });
    assert.deepEqual(at.tools(), ['open']);
  });

  it('types a long text in parts, whole characters each', async () => {
    const at = await computer();
    await at.opened();
    const text = `${'a'.repeat(199)}😀${'b'.repeat(30)}`;
    ok(await at.mac.act('a', { kind: 'type', text }));
    const typed = at.done().filter((each) => each.tool === 'type').map((each) => String(each.args.text));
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
    assert.deepEqual(at.tools(), ['open']);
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
    assert.deepEqual(await at.mac.act('a', { kind: 'click', x: 1, y: 1 }), { done: 'blocked', why: 'planMode' });
    assert.deepEqual(at.tools(), ['open']);
  });

  it('clicks only inside the picture of the window in front', async () => {
    const at = await computer();
    at.screen(inFront(SAFARI));
    const click = { kind: 'click', x: 1, y: 1 } as const;
    assert.deepEqual(await at.mac.act('a', click), { done: 'blocked', why: 'noPicture' });
    at.screen({});
    await at.opened();
    for (const [x, y] of [[-1, 0], [400, 0], [0, 300], [Number.NaN, 0]]) {
      assert.deepEqual(await at.mac.act('a', { kind: 'click', x, y }), { done: 'blocked', why: 'outside' });
    }
    // another window of the same app took its place
    at.screen({ windows: [windowOf(EDIT, 501, 42)] });
    assert.deepEqual(await at.mac.act('a', click), { done: 'blocked', why: 'stalePicture' });
    assert.deepEqual(at.tools(), ['open']);
  });

  it('says a text is confirmed only when each of its parts was', async () => {
    // a driver that could tell what some of the keys did: not the first ones
    const at = await computer({}, (driver) => ({
      ...driver,
      start: async () => {
        const real = await driver.start();
        return Object.assign(real, {
          type: async ({ text }: { text: string }) => ({ confirmed: text !== 'a' }),
          press: async () => ({ confirmed: true }),
        });
      },
    }));
    await at.opened();
    assert.equal(ok(await at.mac.act('a', { kind: 'type', text: 'b\tb' })).confirmed, true);
    assert.equal(ok(await at.mac.act('a', { kind: 'type', text: 'a\tb' })).confirmed, false);
  });

  it('judges each part of a text on its own: a tab or a return may lead anywhere', async () => {
    let judged = 0;
    let from = Number.POSITIVE_INFINITY;
    const at = await computer({ atriumInFront: () => { judged += 1; return judged > from; }, limits: { waitMs: 1500 } });
    await at.opened();
    ok(await at.mac.act('a', { kind: 'type', text: 'name\tsecret\r\n' }));
    assert.deepEqual(at.done().slice(1).map(({ tool, args }) => [tool, args.text ?? args.keys]),
      [['type', 'name'], ['press', ['tab']], ['type', 'secret'], ['press', ['return']]]);
    // from the second part on, a page of Atrium is in front: it is asked about, the rest is not typed
    from = judged + 1;
    const half = await at.mac.act('a', { kind: 'type', text: 'one\ntwo' });
    assert.deepEqual(half, { done: 'waiting', for: 'card', holder: 'a', app: EDIT, typed: 3 });
    assert.equal(at.done().at(-1)!.args.text, 'one');
  });
});

const ATRIUM = { bundleId: 'io.github.fantomiald.open-space', name: 'Atrium' };

/** As a Mac: `open` brings the app in front, and Atrium's page has the focus only while Atrium is there. */
async function mac(over: Partial<ComputersDeps> = {}) {
  let show = (_app: typeof EDIT) => {};
  let front = EDIT;
  const at = await computer({ atriumInFront: () => front.bundleId === ATRIUM.bundleId, ...over }, (driver) => ({
    ...driver,
    start: async () => {
      const real = await driver.start();
      return Object.assign(Object.create(real), {
        open: async (bundleId: string) => {
          await real.open(bundleId);
          show([EDIT, TERMINAL, ATRIUM].find((app) => app.bundleId === bundleId)!);
        },
      }) as typeof real;
    },
  }));
  show = (app) => { front = app; at.screen(app === EDIT ? {} : inFront(app)); };
  return Object.assign(at, { show });
}
const opens = (at: Awaited<ReturnType<typeof mac>>, from: number) => at.done().slice(from).map(({ tool, args }) => (tool === 'open' ? `open ${(args as unknown as string[]).at(-1)}` : tool));

describe('the user in Atrium: a click or a message is not another app', () => {
  it('goes on in its app on the next turn, with no card for Atrium', async () => {
    const at = await mac();
    await at.opened();
    at.mac.turnEnded('a');
    for (const request of [{ kind: 'type', text: 'two' }, { kind: 'look' }] as const) {
      at.show(ATRIUM);
      const from = at.done().length;
      assert.deepEqual(ok(await at.mac.act('a', request)).app, EDIT);
      assert.equal(at.state().card, null);
      assert.deepEqual(opens(at, from).slice(0, 1), [`open ${EDIT.bundleId}`]);
    }
  });

  it('goes on in its app after “Let it go on”', async () => {
    const at = await mac();
    await at.opened();
    await pause(300);
    at.move(900, 700);
    await until(() => at.state().phase === 'paused');
    const waiting = at.mac.act('a', { kind: 'type', text: 'second' });
    at.show(ATRIUM);
    const from = at.done().length;
    at.mac.resume();
    ok(await waiting);
    assert.deepEqual(opens(at, from), [`open ${EDIT.bundleId}`, 'type']);
  });

  it('asks about an app it asks each time by that app’s name', async () => {
    const at = await mac();
    const opening = at.mac.act('a', { kind: 'open', app: 'Terminal' });
    await at.answer('allow');
    ok(await opening);
    at.show(ATRIUM);
    const typing = at.mac.act('a', { kind: 'type', text: 'ls' });
    assert.deepEqual((await at.card()).app, TERMINAL);
    await at.answer('refuse');
    assert.equal((await typing).done, 'refused');
  });
});

describe('a password field with the focus: nothing is opened or brought to the front', () => {
  const locked = { done: 'blocked', why: 'password' };
  const inAtrium = (at: Awaited<ReturnType<typeof mac>>, secure: boolean) => {
    at.show(ATRIUM);
    at.screen({ ...inFront(ATRIUM), secure });
  };

  it('does not go back to its app, for any action, and does once the field is left', async () => {
    const at = await mac();
    await at.opened();
    ok(await at.mac.act('a', { kind: 'look' }));
    at.mac.turnEnded('a');
    inAtrium(at, true);
    const from = at.done().length;
    const requests: ComputerRequest[] = [
      { kind: 'type', text: 'two' }, { kind: 'press', keys: ['return'] }, { kind: 'look' }, { kind: 'scroll', direction: 'down' },
    ];
    for (const request of requests) {
      assert.deepEqual(await at.mac.act('a', request), locked, request.kind);
      assert.equal(at.state().card, null, request.kind);
    }
    assert.deepEqual(opens(at, from), []);
    inAtrium(at, false);
    ok(await at.mac.act('a', { kind: 'type', text: 'two' }));
    assert.deepEqual(opens(at, from), [`open ${EDIT.bundleId}`, 'type']);
  });

  it('keeps the yes of a card until the field is left, then brings the app back', async () => {
    for (const request of [{ kind: 'type', text: 'two' }, { kind: 'scroll', direction: 'down' }] as const) {
      const at = await mac();
      const first = at.mac.act('a', request);
      await at.card();
      inAtrium(at, true);
      await at.answer('allow');
      assert.deepEqual(await first, locked, request.kind);
      assert.deepEqual(await at.mac.act('a', request), locked, request.kind);
      assert.equal(at.state().card, null, request.kind);
      assert.deepEqual(at.done(), [], request.kind);
      inAtrium(at, false);
      ok(await at.mac.act('a', request));
      assert.equal(at.state().card, null, request.kind);
      // the fake records the pointer's move before a scroll
      assert.deepEqual(opens(at, 0).filter((each) => each !== 'move'), [`open ${EDIT.bundleId}`, request.kind], request.kind);
    }
  });

  it('opens no app', async () => {
    const at = await mac();
    await at.opened();
    at.mac.turnEnded('a');
    inAtrium(at, true);
    const from = at.done().length;
    assert.deepEqual(await at.mac.act('a', { kind: 'open', app: 'TextEdit' }), locked);
    assert.deepEqual(await at.mac.act('a', { kind: 'open', app: 'Terminal' }), locked);
    assert.equal(at.state().card, null);
    assert.deepEqual(opens(at, from), []);
    inAtrium(at, false);
    ok(await at.mac.act('a', { kind: 'open', app: 'TextEdit' }));
    assert.deepEqual(opens(at, from), [`open ${EDIT.bundleId}`]);
  });
});

describe('the rules come before the app is brought back: nothing is opened that they refuse or ask about', () => {
  const windowIn = (bundleId: string, owner: string, layer = 0) => ({ ...windowOf({ bundleId, name: owner }, 77, 77), layer });
  /** The user in Atrium, with these windows over it. */
  const inAtrium = (at: Awaited<ReturnType<typeof mac>>, ...over: object[]) => {
    at.show(ATRIUM);
    at.screen({ ...inFront(ATRIUM), windows: [...over, windowOf(ATRIUM, 601, 61)] });
  };
  const openedTerminal = async (at: Awaited<ReturnType<typeof mac>>) => {
    const opening = at.mac.act('a', { kind: 'open', app: 'Terminal' });
    await at.answer('allow');
    ok(await opening);
  };

  for (const request of [{ kind: 'type', text: 'ls' }, { kind: 'look' }] as const) {
    it(`asks about a terminal before it comes to the front (${request.kind})`, async () => {
      const at = await mac();
      await openedTerminal(at);
      inAtrium(at);
      const from = at.done().length;
      const refused = at.mac.act('a', request);
      const card = await at.card();
      assert.deepEqual([card.app, card.once, card.reason], [TERMINAL, true, 'terminal']);
      assert.deepEqual(opens(at, from), []);
      await at.answer('refuse');
      assert.deepEqual(await refused, { done: 'refused', app: TERMINAL });
      assert.deepEqual(opens(at, from), []);

      const allowed = at.mac.act('a', request);
      await at.card();
      assert.deepEqual(opens(at, from), []);
      await at.answer('allow');
      assert.deepEqual(ok(await allowed).app, TERMINAL);
      assert.deepEqual(opens(at, from), [`open ${TERMINAL.bundleId}`, ...(request.kind === 'type' ? ['type'] : [])]);
    });
  }

  const overIt = [
    { name: 'a macOS security window', window: windowIn('com.apple.SecurityAgent', 'SecurityAgent'), why: 'systemWindow' },
    { name: 'Spotlight', window: windowIn('com.apple.Spotlight', 'Spotlight', 23), why: 'systemWindow' },
    { name: 'a terminal’s drop-down', window: windowIn('com.googlecode.iterm2', 'iTerm2', 25), why: 'floating' },
  ];
  for (const { name, window, why } of overIt) {
    it(`opens nothing under ${name}, and goes on once it is gone`, async () => {
      const at = await mac();
      await at.opened();
      at.mac.turnEnded('a');
      inAtrium(at, window);
      const from = at.done().length;
      const typing = { kind: 'type', text: 'two' } as const;
      const { done, why: said } = await at.mac.act('a', typing) as { done: string; why?: string };
      assert.deepEqual([done, said], ['blocked', why]);
      assert.deepEqual(opens(at, from), []);
      inAtrium(at);
      ok(await at.mac.act('a', typing));
      assert.equal(at.state().card, null);
      assert.deepEqual(opens(at, from), [`open ${EDIT.bundleId}`, 'type']);
    });
  }

  it('keeps the yes of a card until the security window is gone, then brings the app back', async () => {
    const at = await mac();
    const typing = { kind: 'type', text: 'two' } as const;
    const first = at.mac.act('a', typing);
    await at.card();
    inAtrium(at, overIt[0].window);
    await at.answer('allow');
    assert.deepEqual(await first, { done: 'blocked', why: 'systemWindow' });
    assert.deepEqual(at.done(), []);
    // not Atrium: only the yes brings the app back from here
    at.show(TERMINAL);
    ok(await at.mac.act('a', typing));
    assert.deepEqual(opens(at, 0), [`open ${EDIT.bundleId}`, 'type']);
  });

  it('opens nothing for keys or a click refused in any app', async () => {
    const at = await mac();
    await at.opened();
    inAtrium(at);
    const from = at.done().length;
    assert.deepEqual(await at.mac.act('a', { kind: 'press', keys: ['cmd+tab'] }), { done: 'blocked', why: 'shortcut' });
    assert.deepEqual(await at.mac.act('a', { kind: 'press', keys: ['a', 'b'] }), { done: 'blocked', why: 'sequence' });
    assert.deepEqual(opens(at, from), []);
    // the click works, but a security window comes before the look that follows it: its picture is used up
    at.show(EDIT);
    ok(await at.mac.act('a', { kind: 'look' }));
    const clicking = at.mac.act('a', { kind: 'click', x: 1, y: 1 });
    await until(() => at.tools().includes('click'));
    at.screen({ windows: [overIt[0].window, windowOf(EDIT, 501, 41)] });
    assert.equal(ok(await clicking).picture, null);
    inAtrium(at);
    const then = at.done().length;
    assert.deepEqual(await at.mac.act('a', { kind: 'click', x: 1, y: 1 }), { done: 'blocked', why: 'stalePicture' });
    assert.deepEqual(opens(at, then), []);
  });

  it('asks for no terminal when the keys are refused anyway', async () => {
    const at = await mac();
    await openedTerminal(at);
    inAtrium(at);
    assert.deepEqual(await quickly(at.mac.act('a', { kind: 'press', keys: ['cmd+tab'] })), { done: 'blocked', why: 'shortcut' });
    assert.equal(at.state().card, null);
  });

  it('brings an agreed app back for a look in plan mode, and for nothing else', async () => {
    let planMode = false;
    const at = await mac({ planMode: () => planMode });
    await at.opened();
    planMode = true;
    inAtrium(at);
    const from = at.done().length;
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'x' }), { done: 'blocked', why: 'planMode' });
    assert.deepEqual(opens(at, from), []);
    assert.deepEqual(ok(await at.mac.act('a', { kind: 'look' })).app, EDIT);
    assert.equal(at.state().card, null);
    assert.deepEqual(opens(at, from), [`open ${EDIT.bundleId}`]);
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
    at.screen(inFront(SAFARI));
    await at.mac.act('a', { kind: 'type', text: 'x' });
    assert.ok(at.state().card);
    at.screen({});
    await at.mac.turnOn('b');
    assert.equal((await at.mac.act('b', { kind: 'open', app: 'TextEdit' })).done, 'waiting');
    assert.deepEqual(at.tools(), ['open']);
  });

  it('pauses when the user moves the mouse, until they let it go on', async () => {
    const at = await computer({ limits: { waitMs: 400 } });
    await at.opened();
    ok(await at.mac.act('a', { kind: 'click', x: 10, y: 10 }));
    await pause(400);
    assert.equal(at.state().phase, 'acting', 'the click itself is no move of the user');
    at.move(700, 700);
    await until(() => at.state().phase === 'paused');
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'x' }), { done: 'waiting', for: 'user', holder: 'a' });
    assert.deepEqual(at.tools(), ['open', 'click']);
    at.mac.resume();
    ok(await at.mac.act('a', { kind: 'type', text: 'x' }));
    await pause(400);
    assert.equal(at.state().phase, 'acting');
  });

  it('does not judge on a reading of the very millisecond of the call: it may show the screen from before', async () => {
    let clock = 1000;
    const seenAt = (app: typeof EDIT) => ({
      at: clock, pointer: { x: 0, y: 0 }, front: { pid: 601, ...app }, windows: [windowOf(app, 601, 61)],
      usable: [{ x: 0, y: 25, width: 1440, height: 875 }], secure: false,
    });
    let last = seenAt(EDIT);
    let tell = () => {};
    const at = await computer({
      now: () => clock,
      watch: (onReading) => {
        tell = () => onReading(last);
        return { start: () => {}, stop: () => {}, last: () => last, secureName: () => 'secure text field' };
      },
    });
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    await pause(100);
    assert.equal(at.state().card, null, 'nothing is judged yet');
    clock = 1200;
    last = seenAt(SAFARI);
    tell();
    assert.deepEqual((await at.card()).app, SAFARI);
    at.mac.stop('a');
    await typing;
  });

  it('stays paused when the mouse is freed: after a while, at the end of the turn, when the driver dies', async () => {
    const freeings: ((at: Awaited<ReturnType<typeof computer>>) => Promise<unknown>)[] = [
      async (at) => { await until(() => at.state().holder === null); },
      async (at) => { at.mac.turnEnded('a'); },
      async (at) => {
        process.kill(at.driverPid(), 'SIGKILL');
        await pause(200);
        await at.mac.act('a', { kind: 'look' });
      },
    ];
    for (const free of freeings) {
      const at = await computer({ limits: { waitMs: 300, mouseIdleMs: 600 } });
      await at.opened();
      at.move(700, 700);
      await until(() => at.state().phase === 'paused');
      await free(at);
      await until(() => at.state().holder === null);
      assert.equal(at.state().phase, 'paused', 'the button to go on stays in sight');
      assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'x' }), { done: 'waiting', for: 'user', holder: 'a' });
      assert.deepEqual(at.tools(), ['open']);
      at.mac.resume();
      ok(await at.mac.act('a', { kind: 'type', text: 'x' }));
    }
  });

  it('lifts the pause when the paused session is stopped or turned off and no other one waits', async () => {
    for (const end of ['stop', 'turnOff'] as const) {
      const at = await computer({ limits: { waitMs: 300 } });
      await at.opened();
      at.move(700, 700);
      await until(() => at.state().phase === 'paused');
      at.mac[end]('a');
      await at.opened('b');
      assert.equal(at.state('b').phase, 'acting');
    }
  });

  it('keeps the pause for the one that waits, and for any other session that is turned off', async () => {
    const at = await computer({ limits: { waitMs: 300 } });
    await at.opened();
    await at.mac.turnOn('b');
    await at.mac.turnOn('c');
    at.move(700, 700);
    await until(() => at.state().phase === 'paused');
    assert.equal((await at.mac.act('b', { kind: 'look' })).done, 'waiting');
    at.mac.turnOff('c');
    at.mac.stop('a');
    assert.equal(at.state('b').phase, 'paused');
    assert.deepEqual(await at.mac.act('b', { kind: 'look' }), { done: 'waiting', for: 'user', holder: 'b' });
  });

  it('takes no pause from the move to the card', async () => {
    const at = await computer();
    await at.opened();
    at.screen(inFront(SAFARI));
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    const card = await at.card();
    at.move(700, 700);
    await pause(400);
    at.mac.answer('a', card.id, 'allow');
    ok(await typing);
    assert.equal(at.state().phase, 'acting');
  });
});

describe('the hand still on its way after a click in Atrium', () => {
  it('pauses nothing just after an answer, and does once it moves later', async () => {
    const at = await computer({ limits: { settleMs: 3000 } });
    await at.opened();
    at.move(700, 700);
    await pause(300);
    ok(await at.mac.act('a', { kind: 'press', keys: ['cmd+n'] }));
    at.move(900, 720);
    await pause(300);
    assert.equal(at.state().phase, 'acting');
    // where it settled is where it is expected from then on
    await pause(3000);
    assert.equal(at.state().phase, 'acting');
    at.move(300, 300);
    await until(() => at.state().phase === 'paused');
  });

  it('nor just after “Let it go on”', async () => {
    const at = await computer({ limits: { settleMs: 1500 } });
    await at.opened();
    await pause(1700);
    at.move(700, 700);
    await until(() => at.state().phase === 'paused');
    at.mac.resume();
    ok(await at.mac.act('a', { kind: 'type', text: 'x' }));
    at.move(900, 720);
    await pause(300);
    assert.equal(at.state().phase, 'acting');
  });
});

describe('a panel over the app in front', () => {
  const LAUNCHER = { bundleId: 'com.example.launcher', name: 'Launcher' };
  const panel = { ...windowOf(LAUNCHER, 700, 70), layer: 8 };

  it('takes no key of the agent, and is named', async () => {
    const at = await computer();
    await at.opened();
    at.screen({ windows: [panel, windowOf(EDIT, 501, 41)] });
    const refused = { done: 'blocked', why: 'floating', app: LAUNCHER };
    assert.deepEqual(await at.mac.act('a', { kind: 'type', text: 'a' }), refused);
    assert.deepEqual(await at.mac.act('a', { kind: 'press', keys: ['return'] }), refused);
    assert.deepEqual(at.tools(), ['open']);
    at.screen({});
    ok(await at.mac.act('a', { kind: 'type', text: 'a' }));
  });

  it('is not Atrium’s own window over the app to bring back', async () => {
    const at = await mac();
    await at.opened();
    at.show(ATRIUM);
    const browser = { bundleId: 'com.example.browser', name: 'Browser' };
    at.screen({ front: { pid: 601, ...browser }, windows: [windowOf(browser, 601, 61), windowOf(EDIT, 501, 41)] });
    ok(await at.mac.act('a', { kind: 'type', text: 'two' }));
    assert.deepEqual(opens(at, 1), [`open ${EDIT.bundleId}`, 'type']);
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

  it('ends a call that waits on a pause', async () => {
    const at = await computer();
    await at.opened();
    at.move(700, 700);
    await until(() => at.state().phase === 'paused');
    const typing = at.mac.act('a', { kind: 'type', text: 'x' });
    await pause(100);
    at.mac.stop('a');
    assert.deepEqual(await quickly(typing), { done: 'stopped' });
    assert.deepEqual(at.tools(), ['open']);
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
    for (const change of ['password', 'mouse'] as const) {
      let slow = false;
      const at = await computer({ limits: { driverIdleMs: 500, waitMs: 1500 } }, (driver) => ({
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
      const call = at.mac.act('a', change === 'password' ? { kind: 'type', text: 'secret' } : { kind: 'scroll', direction: 'down' });
      await pause(400);
      if (change === 'password') at.screen({ secure: true });
      else at.move(700, 700);
      assert.deepEqual(await call, change === 'password' ? { done: 'blocked', why: 'password' } : { done: 'waiting', for: 'user', holder: 'a' });
      assert.deepEqual(at.tools(), ['open']);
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
    at.screen({ secure: true });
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
    at.screen({ cut: 'truncated' });
    const looked = ok(await at.mac.act('a', { kind: 'look' }));
    assert.equal(looked.picture, null);
    assert.equal(looked.hidden, 'password');
    const page = viewer();
    at.mac.watch('a', page.res);
    assert.equal(page.pictures(), 0);
    assert.deepEqual(await at.mac.act('a', { kind: 'click', x: 1, y: 1 }), { done: 'blocked', why: 'noPicture' });
  });

  describe('of a window the driver cannot read', () => {
    const main = windowOf(EDIT, 501, 41);
    /** what TextEdit lays over its window while one types: a window of its own, no window for Accessibility */
    const bubble = { ...main, id: 42, bounds: { x: 200, y: 200, width: 120, height: 40 }, unreadable: true };
    const pid = { front: { pid: 501, ...EDIT } };

    it('shows the window under the app’s suggestion bubble, which can be clicked and typed in', async () => {
      const at = await computer();
      await at.opened();
      at.screen({ ...pid, windows: [bubble, main] });
      const typed = ok(await at.mac.act('a', { kind: 'type', text: 'hello' }));
      assert.deepEqual(typed.picture?.size, { width: 400, height: 300 });
      assert.deepEqual(ok(await at.mac.act('a', { kind: 'look' })).picture?.size, { width: 400, height: 300 });
      ok(await at.mac.act('a', { kind: 'type', text: 'again' }));
      assert.equal(at.done().at(-1)!.args.window_id, 41);
      ok(await at.mac.act('a', { kind: 'click', x: 10, y: 20 }));
      assert.deepEqual(at.done().at(-1)!.at, { x: 120, y: 140 });
    });

    it('takes the picture again when the bubble came while it was taken', async () => {
      let during = () => {};
      const at = await computer({}, (driver) => ({
        ...driver,
        start: async () => {
          const real = await driver.start();
          return Object.assign(Object.create(real), {
            look: async (id: number) => { const seen = await real.look(id); during(); return seen; },
          }) as typeof real;
        },
      }));
      await at.opened();
      during = () => at.screen({ ...pid, windows: [bubble, main] });
      assert.ok(ok(await at.mac.act('a', { kind: 'type', text: 'hello' })).picture);
    });

    it('withholds the window under it too when it holds a password field', async () => {
      const at = await computer({}, (driver) => ({
        ...driver,
        start: async () => {
          const real = await driver.start();
          return Object.assign(Object.create(real), {
            look: async (id: number) => ({ ...await real.look(id), elements: [{ id: 'T1', role: 'textField', axRole: 'AXSecureTextField', roleDescription: null, label: null, title: null, value: null, bounds: null }] }),
          }) as typeof real;
        },
      }));
      at.screen({ ...pid, windows: [bubble, main] });
      const opening = at.mac.act('a', { kind: 'open', app: 'TextEdit' });
      await at.answer('allow');
      const opened = ok(await opening);
      assert.deepEqual([opened.picture, opened.hidden], [null, 'password']);
    });

    it('never shows another document in its place', async () => {
      const at = await computer();
      await at.opened();
      at.screen({ ...pid, windows: [{ ...main, id: 43, unreadable: true }, main] });
      const typed = ok(await at.mac.act('a', { kind: 'type', text: 'x' }));
      assert.deepEqual([typed.picture, typed.unread], [null, true]);
    });

    it('tries once more', async () => {
      const at = await computer();
      await at.opened();
      at.screen({ ...pid, windows: [{ ...main, unreadable: 'once' }] });
      assert.ok(ok(await at.mac.act('a', { kind: 'look' })).picture);
    });

    it('says what was done all the same, and that the picture is missing', async () => {
      const at = await computer();
      at.screen({ ...pid, windows: [{ ...main, unreadable: true }] });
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
    ok(await at.mac.act('a', { kind: 'click', x: 10, y: 10 }));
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
    at.screen(inFront(SAFARI));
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
    const at = await computer({ limits: { driverIdleMs: 300 } });
    await at.opened();
    const pid = at.driverPid();
    await until(() => !alive(pid), 2000);
    ok(await at.mac.act('a', { kind: 'look' }));
  });

  it('kills all and empties the pictures when the server stops, and at its start', async () => {
    const at = await computer();
    await at.opened();
    const pid = at.driverPid();
    const left = path.join(at.folder, 'pictures', 'left.png');
    writeFileSync(left, 'x');
    at.mac.shutdown();
    await until(() => !alive(pid), 1000);
    assert.equal(existsSync(left), false);
    mkdirSync(path.dirname(left), { recursive: true });
    writeFileSync(left, 'x');
    await computer({ folder: at.folder });
    assert.ok(!existsSync(path.dirname(left)) || !readdirSync(path.dirname(left)).includes('left.png'));
  });
});

describe('what is missing', () => {
  const driverWith = (over: Partial<ComputersDeps['driver']>): ComputersDeps['driver'] => ({
    installed: async () => true,
    install: async () => {},
    start: async () => { throw new DriverError('install', 'Peekaboo is not installed.'); },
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
    let failure: DriverError | null = new DriverError('npm', 'npm was not found.');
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
    assert.deepEqual(at.state().missing, ['npm', 'install']);
    assert.equal(at.state().failure, 'npm was not found.');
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
