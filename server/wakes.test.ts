import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import type { SessionInfo } from '../shared/protocol.ts';
import { DEFAULT_TEAM, type TeamMember } from '../shared/teams.ts';
import { Seats, SeatTimeout } from './seats.ts';
import { Teams } from './teams.ts';
import { Wakes, type WakesOptions } from './wakes.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'wakes-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

const tick = () => new Promise((resolve) => setImmediate(resolve));

/** Sessions as index.ts wires them: sending to a sleeping one starts it, and a process takes one of the places. */
function setup(places: number, more: Partial<WakesOptions> = {}) {
  let now = 0;
  const alive = new Set<string>();
  const sent: string[] = [];
  const lost: { id: string; error: unknown }[] = [];
  const waited: string[] = [];
  const unwanted = new Map<string, string>();
  const over = new Set<string>();
  const seats = new Seats({ free: () => places - alive.size, places: () => places, limitMs: 60_000, timedOut: (minutes) => `no place in ${minutes} min`, now: () => now, everyMs: 0 });
  const wakes = new Wakes({
    seats,
    sleeps: (id) => !alive.has(id),
    refused: (id) => unwanted.get(id) ?? null,
    over: (id) => over.has(id),
    title: (id) => `session ${id}`,
    onWait: (id) => waited.push(id),
    onLost: (id, error) => lost.push({ id, error }),
    ...more,
  });
  const send = (id: string, text: string) => wakes.send(id, () => { alive.add(id); sent.push(`${id}: ${text}`); });
  const news = (id: string, text: string) => wakes.send(id, () => { alive.add(id); sent.push(`${id}: ${text}`); }, true);
  const check = async () => { seats.check(); await tick(); };
  return { seats, wakes, send, news, over, check, alive, sent, lost, waited, unwanted, pass: (ms: number) => { now += ms; } };
}

describe('waking a sleeping session', () => {
  it('keeps what a stop holds back when no place came in time for the news', async () => {
    const { wakes, send, news, check, alive, sent, lost, pass } = setup(1);
    alive.add('busy');
    send('a', 'pipeline');
    wakes.hold('a');
    news('a', 'news');
    pass(60_001);
    await check();
    assert.equal(lost.length, 1);
    alive.delete('busy');
    wakes.resume('a');
    await check();
    assert.deepEqual(sent, ['a: pipeline']);
  });

  it('sends at once to a session whose process is there, its errors let through', () => {
    const { wakes, send, alive, sent } = setup(0);
    alive.add('a');
    send('a', 'hello');
    assert.deepEqual(sent, ['a: hello']);
    assert.throws(() => wakes.send('a', () => { throw new Error('closing'); }), /closing/);
  });

  it('keeps the messages of a sleeping one until a place frees, then sends each once, in order', async () => {
    const { wakes, send, check, alive, sent, waited, seats } = setup(1);
    alive.add('busy');
    send('a', 'first');
    send('a', 'second');
    await check();
    assert.deepEqual(sent, []);
    assert.equal(wakes.isWaiting('a'), true);
    assert.equal(seats.waiting, 1, 'one place for the session, not one per message');
    assert.deepEqual(waited, ['a'], 'said once');
    assert.deepEqual(seats.waitingList().map((each) => each.title), ['session a']);
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, ['a: first', 'a: second']);
    assert.equal(wakes.isWaiting('a'), false);
    await check();
    assert.equal(sent.length, 2);
  });

  it('takes a free place without saying it waits', async () => {
    const { send, sent, waited } = setup(1);
    send('a', 'first');
    await tick();
    assert.deepEqual(sent, ['a: first']);
    assert.deepEqual(waited, []);
  });

  it('gives the place back once sent, so the next sleeping one takes its turn', async () => {
    const { send, check, alive, sent } = setup(1);
    alive.add('busy');
    send('a', 'for a');
    send('b', 'for b');
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, ['a: for a']);
    alive.delete('a');
    await check();
    assert.deepEqual(sent, ['a: for a', 'b: for b']);
  });

  it('sends them all, older first, once the user woke the session by hand', async () => {
    const { wakes, send, check, alive, sent } = setup(1);
    alive.add('busy');
    send('a', 'first');
    alive.add('a');
    assert.equal(wakes.isWaiting('a'), false);
    send('a', 'second');
    assert.deepEqual(sent, ['a: first', 'a: second']);
    await check();
    assert.equal(sent.length, 2, 'nothing twice once its place in line is looked at');
  });

  it('leaves the line without a new message when the user woke the session', async () => {
    const { send, check, alive, sent, seats, lost } = setup(1);
    alive.add('busy');
    send('a', 'first');
    alive.add('a');
    await check();
    assert.deepEqual(sent, ['a: first']);
    assert.equal(seats.waiting, 0);
    assert.deepEqual(lost, []);
  });

  it('drops the messages of a session not wanted any more', async () => {
    const { wakes, send, check, alive, sent, unwanted, lost, seats } = setup(1);
    alive.add('busy');
    send('a', 'first');
    unwanted.set('a', 'closed');
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, []);
    assert.equal(wakes.isWaiting('a'), false);
    assert.equal(seats.waiting, 0);
    assert.deepEqual(lost, [], 'nothing to tell the user');
  });

  it('drops quietly those of a session gone, which no message could start', async () => {
    const gone = new Set<string>();
    const { send, check, alive, sent, unwanted, lost } = setup(1, { sleeps: (id) => !gone.has(id) });
    alive.add('busy');
    send('a', 'first');
    gone.add('a');
    unwanted.set('a', 'gone');
    await check();
    assert.deepEqual(sent, []);
    assert.deepEqual(lost, []);
  });

  it('once its run is over, drops what the pipeline wrote and still sends the news from outside', async () => {
    const { wakes, send, news, over, check, alive, sent, lost } = setup(1);
    alive.add('busy');
    send('a', 'from the pipeline');
    news('a', 'checks failed');
    over.add('a');
    assert.equal(wakes.isWaiting('a'), true);
    assert.deepEqual(wakes.sessions(), ['a']);
    news('a', 'changes asked');
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, ['a: checks failed', 'a: changes asked']);
    assert.deepEqual(lost, []);
  });

  it('gives up its place in line when its run ends and only pipeline messages waited', async () => {
    const { wakes, send, over, check, alive, sent, seats } = setup(1);
    alive.add('busy');
    send('a', 'from the pipeline');
    over.add('a');
    await check();
    assert.equal(seats.waiting, 0);
    assert.equal(wakes.isWaiting('a'), false);
    assert.deepEqual(wakes.sessions(), []);
    assert.deepEqual(sent, []);
  });

  it('stopped, keeps the pipeline messages back and lets the news take its turn', async () => {
    const { wakes, send, news, check, alive, sent } = setup(1);
    alive.add('busy');
    send('a', 'from the pipeline');
    news('a', 'checks failed');
    assert.equal(wakes.hold('a'), true);
    assert.equal(wakes.isWaiting('a'), true, 'the news still waits');
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, ['a: checks failed']);
    assert.deepEqual(wakes.sessions(), ['a'], 'the rest is kept');
  });

  it('stopped, then news arrives: only the news goes, the pipeline messages once it goes on', async () => {
    const { wakes, send, news, check, alive, sent } = setup(1);
    alive.add('busy');
    send('a', 'from the pipeline');
    wakes.hold('a');
    news('a', 'checks failed');
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, ['a: checks failed']);
    news('a', 'changes asked');
    assert.deepEqual(sent, ['a: checks failed', 'a: changes asked']);
    alive.delete('a');
    wakes.resume('a');
    await tick();
    assert.deepEqual(sent, ['a: checks failed', 'a: changes asked', 'a: from the pipeline']);
  });

  it('asks again whether it is wanted once the place is there', async () => {
    const { send, sent, unwanted } = setup(1);
    send('a', 'first');
    unwanted.set('a', 'closed');
    await tick();
    assert.deepEqual(sent, []);
  });

  it('tells when no place came in time, and keeps nothing', async () => {
    const { wakes, send, check, alive, sent, lost, pass } = setup(1);
    alive.add('busy');
    send('a', 'first');
    pass(60_000);
    await check();
    assert.equal(wakes.isWaiting('a'), false);
    assert.deepEqual(lost.map((each) => each.id), ['a']);
    assert.ok(lost[0]!.error instanceof SeatTimeout);
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, []);
  });

  it('tells once when what waited cannot be sent', async () => {
    const { wakes, check, alive, lost } = setup(1);
    alive.add('busy');
    wakes.send('a', () => { throw new Error('the folder is gone'); });
    wakes.send('a', () => { throw new Error('the folder is gone'); });
    alive.delete('busy');
    await check();
    assert.deepEqual(lost.map((each) => String(each.error)), ['Error: the folder is gone']);
  });

  it('held out of the line, takes no place until a new message, then sends everything', async () => {
    const { wakes, send, check, alive, sent, seats } = setup(1);
    alive.add('busy');
    send('a', 'first');
    assert.equal(wakes.hold('a'), true);
    assert.equal(wakes.hold('a'), false, 'it does not wait any more');
    assert.equal(wakes.isWaiting('a'), false);
    alive.delete('busy');
    await check();
    assert.deepEqual(sent, []);
    assert.equal(seats.waiting, 0);
    send('a', 'go on');
    await tick();
    assert.deepEqual(sent, ['a: first', 'a: go on']);
  });

  it('takes its turn again once resumed, without a new message', async () => {
    const { wakes, send, check, alive, sent } = setup(1);
    alive.add('busy');
    send('a', 'first');
    wakes.hold('a');
    wakes.resume('a');
    wakes.resume('a');
    wakes.resume('nobody');
    assert.equal(wakes.isWaiting('a'), true);
    alive.delete('busy');
    await check();
    await check();
    assert.deepEqual(sent, ['a: first']);
  });

  it('can send at once what it holds, whatever the places', () => {
    const { wakes, send, alive, sent } = setup(1);
    alive.add('busy');
    send('a', 'first');
    wakes.flush('a');
    assert.deepEqual(sent, ['a: first']);
    assert.equal(wakes.isWaiting('a'), false);
  });

  it('names the sessions whose messages wait, those still wanted', () => {
    const { wakes, send, alive, unwanted } = setup(1);
    alive.add('busy');
    send('a', 'first');
    send('b', 'first');
    send('c', 'first');
    wakes.hold('b');
    wakes.hold('c');
    unwanted.set('c', 'closed');
    assert.deepEqual(wakes.sessions(), ['a', 'b']);
  });
});

const member = (id: string, name: string): TeamMember => ({ id, name, job: '', command: '', prompt: '', model: '', effort: '', after: [] });

/** A pipeline of one agent gone to rest, its places all taken, its messages going through Wakes as in index.ts. */
async function restingPipeline() {
  const states = new Map<string, SessionInfo['state']>();
  const sent: { sessionId: string; text: string }[] = [];
  const alive = new Set<string>();
  let places = 10;
  let count = 0;
  const seats = new Seats({ free: () => places - alive.size, places: () => places, limitMs: 60_000, timedOut: () => 'no place', everyMs: 0 });
  const wakes: Wakes = new Wakes({
    seats,
    sleeps: (id) => !alive.has(id),
    refused: () => null,
    over: (id) => !!teams.runOf(id)?.run.ended,
    title: (id) => id,
    onWait: (id) => teams.waitsForSeat(id, places),
    onLost: (id) => { void teams.turnEnded(id, 'exited'); },
  });
  const teams: Teams = new Teams({
    file: path.join(mkdtempSync(path.join(base, 'office-')), 'teams.json'),
    start: async () => {
      const id = `s${++count}`;
      states.set(id, 'work');
      alive.add(id);
      return { id } as SessionInfo;
    },
    send: (sessionId, text) => wakes.send(sessionId, () => { alive.add(sessionId); states.set(sessionId, 'work'); sent.push({ sessionId, text }); }),
    sessionState: (id) => { const state = states.get(id); return state && wakes.isWaiting(id) ? 'starting' : state ?? null; },
    interrupt: (id) => { if (wakes.hold(id)) void teams.turnEnded(id, 'interrupted'); },
    unline: (id) => { wakes.hold(id); },
    reline: (id) => wakes.resume(id),
    lastWords: () => '',
    allowedFolder: (cwd) => cwd,
    user: () => 'Julien',
    onChange: () => {},
    log: () => {},
  });
  const saved = await teams.save(undefined, { ...DEFAULT_TEAM, name: 'App', cwd: '/work/app', lead: { name: 'Nora', prompt: '', model: '', effort: '' }, members: [member('m1', 'Malo')] });
  assert.ok('team' in saved);
  const run = await teams.launch(saved.team.id, 'Ship it');
  assert.ok('teamId' in run);
  const lead = run.leadSessionId!;
  const malo = run.members[0]!.sessionId!;
  // Malo's process goes to rest, and every place is then taken by something else
  const rest = (id: string) => { alive.delete(id); states.set(id, 'wait'); };
  rest(malo);
  places = alive.size;
  const free = async () => { places++; seats.check(); await tick(); };
  const now = () => teams.run(run.id)!;
  const news = (id: string, text: string) => wakes.send(id, () => { alive.add(id); states.set(id, 'work'); sent.push({ sessionId: id, text }); }, true);
  return { teams, wakes, seats, news, run: now, lead, malo, sent, states, rest, free, toMalo: () => sent.filter((each) => each.sessionId === malo).map((each) => each.text) };
}

describe('a pipeline agent woken while the places are full', () => {
  it('gets two messages once each, in order, after a place frees, the room saying it waits', async () => {
    const { teams, lead, run, free, toMalo } = await restingPipeline();
    await teams.say(lead, '@Malo first question');
    await teams.say(lead, '@Malo second question');
    assert.deepEqual(toMalo(), []);
    assert.deepEqual(run().feed!.filter((post) => post.kind === 'seat').map((post) => post.from), ['m1']);
    await free();
    const got = toMalo();
    assert.equal(got.length, 2);
    assert.ok(got[0]!.includes('first question') && got[1]!.includes('second question'));
  });

  it('keeps the pipeline open and the agent working meanwhile', async () => {
    const { teams, lead, malo, run, states, rest } = await restingPipeline();
    await teams.say(lead, '@Malo still there?');
    rest(lead);
    states.set(lead, 'closed');
    states.set(malo, 'closed');
    teams['sweep']();
    assert.equal(run().ended, undefined);
    assert.equal(teams.isWorking(run().id), true);
    assert.equal(run().members[0]!.step, 'started');
  });

  it('sends nothing when the run is closed while it waits', async () => {
    const { teams, lead, run, free, toMalo, wakes, malo } = await restingPipeline();
    await teams.say(lead, '@Malo too late');
    await teams.end(run().id);
    await free();
    assert.deepEqual(toMalo(), []);
    assert.equal(wakes.isWaiting(malo), false);
  });

  it('gets the news of its pull request after the run ended, once a place frees', async () => {
    const { teams, lead, malo, run, news, free, toMalo } = await restingPipeline();
    await teams.say(lead, '@Malo too late');
    await teams.end(run().id);
    news(malo, 'checks failed');
    assert.deepEqual(toMalo(), []);
    await free();
    assert.deepEqual(toMalo(), ['checks failed']);
  });

  it('gets the news waiting when the user stops the run and then ends it', async () => {
    const { teams, malo, run, news, free, toMalo } = await restingPipeline();
    news(malo, 'checks failed');
    await teams.halt(run().id);
    await teams.end(run().id);
    await free();
    assert.deepEqual(toMalo(), ['checks failed']);
  });

  it('shows the agent interrupted when Atrium stops before a place freed, without writing to the lead', async () => {
    const { teams, wakes, lead, run, sent } = await restingPipeline();
    await teams.say(lead, '@Malo not in time');
    const before = sent.length;
    await teams.cutOff(wakes.sessions());
    assert.equal(run().members[0]!.step, 'interrupted');
    assert.equal(run().feed!.at(-1)?.kind, 'interrupted');
    assert.equal(sent.length, before);
  });

  it('stopped by the user, keeps an agent already done from waking until the pipeline goes on', async () => {
    const { teams, lead, malo, run, free, toMalo } = await restingPipeline();
    await teams.turnEnded(malo, 'done');
    await teams.say(lead, '@Malo one more thing');
    await teams.halt(run().id);
    await free();
    await free();
    assert.deepEqual(toMalo(), []);
    assert.equal(run().members[0]!.step, 'done');
    await teams.continue(run().id);
    await tick();
    assert.equal(toMalo().length, 1);
  });

  it('stopped by the user while it waits, wakes only once the pipeline goes on, with its messages', async () => {
    const { teams, lead, run, free, toMalo } = await restingPipeline();
    await teams.say(lead, '@Malo keep this');
    await teams.halt(run().id);
    await free();
    await free();
    assert.deepEqual(toMalo(), []);
    assert.equal(run().members[0]!.step, 'interrupted');
    await teams.continue(run().id);
    await tick();
    const got = toMalo();
    assert.equal(got.length, 2);
    assert.ok(got[0]!.includes('keep this'));
  });
});
