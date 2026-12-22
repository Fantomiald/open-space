import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { st } from './i18n/index.ts';
import { Seats, SeatTimeout } from './seats.ts';

const MINUTE = 60_000;

function setup(places = 12, limitMinutes = 120) {
  const clock = { now: 0 };
  const live = { count: places };
  const seats = new Seats({
    free: () => places - live.count,
    places: () => places,
    limitMs: limitMinutes * MINUTE,
    timedOut: (minutes, max) => `no place in ${minutes} min (${max}/${max})`,
    now: () => clock.now,
    everyMs: 0,
  });
  return { seats, clock, live };
}

const settled = () => new Promise((resolve) => setImmediate(resolve));

describe('the places of the live processes', () => {
  it('gives one at once when a place is free and nobody waits', async () => {
    const { seats, live } = setup();
    live.count = 11;
    let waited = false;
    const release = await seats.take(() => { waited = true; });
    assert.equal(waited, false);
    assert.equal(seats.waiting, 0);
    release();
  });

  it('makes a run wait while every place is taken, then starts it when one frees', async () => {
    const { seats, live } = setup();
    let waited = 0;
    let started = false;
    void seats.take(() => { waited++; }).then(() => { started = true; });
    seats.check();
    await settled();
    assert.equal(waited, 1, 'told once that it waits');
    assert.equal(started, false);
    assert.equal(seats.waiting, 1);
    live.count = 11;
    seats.check();
    await settled();
    assert.equal(started, true);
    assert.equal(seats.waiting, 0);
  });

  it('hands one freed place to the oldest waiting, and the next only once that one has started', async () => {
    const { seats, live } = setup();
    const order: string[] = [];
    const releases: (() => void)[] = [];
    for (const name of ['first', 'second']) void seats.take().then((release) => { order.push(name); releases.push(release); });
    live.count = 11;
    seats.check();
    seats.check();
    await settled();
    assert.deepEqual(order, ['first'], 'a place handed out counts until its process is up');
    live.count = 12;
    releases[0]!();
    await settled();
    assert.deepEqual(order, ['first'], 'its process took the place');
    live.count = 11;
    seats.check();
    await settled();
    assert.deepEqual(order, ['first', 'second']);
  });

  it('a place handed back unused goes to the next one waiting', async () => {
    const { seats, live } = setup();
    const order: string[] = [];
    let first: (() => void) | undefined;
    void seats.take().then((release) => { order.push('first'); first = release; });
    void seats.take().then(() => { order.push('second'); });
    live.count = 11;
    seats.check();
    await settled();
    first!();
    first!();
    await settled();
    assert.deepEqual(order, ['first', 'second'], 'its start failed: the place is free again, once');
  });

  it('asks for as many places as it hands out, so that idle processes can be let go for each', async () => {
    const asked: number[] = [];
    const seats = new Seats({ free: (wanted) => { asked.push(wanted); return 0; }, places: () => 2, limitMs: MINUTE, timedOut: () => '', everyMs: 0 });
    void seats.take();
    seats.check();
    assert.ok(asked.every((wanted) => wanted === 1));
  });

  it('takes out of the line one no longer wanted, before handing it a place', async () => {
    const { seats, live } = setup();
    let gone: string | null = null;
    const failed = seats.take(undefined, () => gone).then(() => null, (error: unknown) => error);
    let second = false;
    void seats.take().then(() => { second = true; });
    gone = 'pipeline closed';
    live.count = 11;
    seats.check();
    const error = await failed;
    assert.ok(error instanceof Error && !(error instanceof SeatTimeout));
    assert.equal(error.message, 'pipeline closed');
    await settled();
    assert.equal(second, true, 'the place went to the next one');
  });

  it('fails a wait past the limit, with the reason', async () => {
    const { seats, clock } = setup(12, 120);
    const failed = seats.take().then(() => null, (error: unknown) => error);
    clock.now = 119 * MINUTE;
    seats.check();
    assert.equal(seats.waiting, 1);
    clock.now = 120 * MINUTE;
    seats.check();
    const error = await failed;
    assert.ok(error instanceof SeatTimeout);
    assert.equal(error.minutes, 120);
    assert.equal(error.places, 12);
    assert.equal(error.message, 'no place in 120 min (12/12)');
    assert.equal(seats.waiting, 0);
  });

  it('names who waits and since when, oldest first', async () => {
    const { seats, clock, live } = setup();
    void seats.take(undefined, undefined, 'nightly review');
    clock.now = MINUTE;
    void seats.take(undefined, undefined, 'team · Ada');
    assert.deepEqual(seats.waitingList(), [{ title: 'nightly review', since: 0 }, { title: 'team · Ada', since: MINUTE }]);
    live.count = 11;
    seats.check();
    await settled();
    assert.deepEqual(seats.waitingList(), [{ title: 'team · Ada', since: MINUTE }]);
  });

  it('says the number of places in effect when a wait times out, not the one it started with', async () => {
    let places = 10;
    let now = 0;
    const seats = new Seats({ free: () => 0, places: () => places, limitMs: MINUTE, timedOut: (_minutes, max) => `${max} taken`, now: () => now, everyMs: 0 });
    const failed = seats.take().then(() => null, (error: unknown) => error);
    places = 18;
    now = MINUTE;
    seats.check();
    const error = await failed;
    assert.ok(error instanceof SeatTimeout);
    assert.deepEqual([error.places, error.message], [18, '18 taken']);
  });
});

describe('what a run that got no place is told', () => {
  it('counts in the singular and says how many places are really kept', () => {
    const one = st.triggers.noSeat(120, 1, 2, false);
    assert.doesNotMatch(one, /1 places|1 pipelines/);
    assert.match(one, /2 more are kept|2 autres restent/);
    assert.doesNotMatch(st.triggers.noSeat(120, 1, 0, false), /kept|restent?\b/);
    assert.match(st.triggers.noSeat(120, 1, 1, false), /1 more is kept|1 autre reste/);
    const locked = st.triggers.noSeat(120, 10, 2, true);
    assert.match(locked, /OFFICE_MAX_LIVE/);
    assert.doesNotMatch(locked, /Settings|Réglages/);
  });
});
