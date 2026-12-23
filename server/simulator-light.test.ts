import assert from 'node:assert/strict';
import { afterEach, describe, it, mock } from 'node:test';
import { lateness, LightHost } from './simulator-light.ts';

afterEach(() => mock.timers.reset());

/** A process that says where it listens, how many times it was started and stopped. */
function fakeHost() {
  const seen = { started: 0, stopped: 0, gone: () => {}, fails: false };
  return { seen, host: { start: async (gone: () => void) => { seen.started++; seen.gone = gone; if (seen.fails) throw new Error('no'); return `http://light/${seen.started}`; }, stop: () => { seen.stopped++; } } };
}

describe('the light picture’s process', () => {
  it('runs once for all who watch, and a little longer than the last one', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    const { host, seen } = fakeHost(), light = new LightHost(host);
    const first = light.enter(), second = light.enter();
    assert.deepEqual([await first.address, await second.address], ['http://light/1', 'http://light/1']);
    first.leave();
    first.leave();
    mock.timers.tick(60_000);
    assert.equal(seen.stopped, 0, 'leaving twice counts once');
    second.leave();
    mock.timers.tick(5_000);
    const back = light.enter();
    mock.timers.tick(60_000);
    assert.deepEqual([await back.address, seen.stopped], ['http://light/1', 0]);
    back.leave();
    mock.timers.tick(10_000);
    assert.equal(seen.stopped, 1);
    assert.equal(await light.enter().address, 'http://light/2');
  });

  it('is started again after it stopped on its own or could not start', async () => {
    const { host, seen } = fakeHost(), light = new LightHost(host);
    seen.fails = true;
    await assert.rejects(light.enter().address);
    seen.fails = false;
    assert.equal(await light.enter().address, 'http://light/2');
    seen.gone();
    assert.equal(await light.enter().address, 'http://light/3');
    light.stop();
    light.stop();
    assert.equal(seen.stopped, 1);
  });
});

describe('a page that falls behind', () => {
  it('is told after a second and a half of waiting within ten, not for a hitch now and then', () => {
    let at = 100_000;
    const late = lateness(() => at);
    const wait = (ms: number) => { late.stopped(); at += ms; return late.resumed(); };
    assert.deepEqual([wait(700), wait(700), wait(200)], [false, false, true]);
    const patient = lateness(() => at);
    const hitch = () => { at += 11_000; patient.stopped(); at += 1000; return patient.resumed(); };
    assert.deepEqual([hitch(), hitch(), hitch()], [false, false, false]);
  });
});
