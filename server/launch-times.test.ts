import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { LaunchTimes } from './launch-times.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'launch-times-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
const WHOLE = { ms: 290_000, built: 900, whole: true };
const SMALL = { ms: 32_000, built: 4, whole: false };

describe('how long an app takes to launch', () => {
  it('never tells the time of a whole build for a launch after a change', () => {
    const times = new LaunchTimes();
    assert.equal(times.knows('app'), false);
    times.add('app', WHOLE);
    assert.equal(times.knows('app'), true);
    assert.equal(times.usual('app', false, 0), null);
    times.add('app', SMALL);
    assert.deepEqual(times.usual('app', false, 0), SMALL);
    assert.deepEqual(times.usual('app', true, 0), WHOLE);
    assert.equal(times.usual('other', true, 0), null);
  });

  it('sees a launch thought to be short build the whole app', () => {
    const times = new LaunchTimes();
    times.add('app', WHOLE);
    times.add('app', SMALL);
    assert.deepEqual(times.usual('app', false, 20), SMALL, 'a few files more are no whole build');
    assert.deepEqual(times.usual('app', false, 120), WHOLE);
    assert.deepEqual(times.usual('app', false, 5000), SMALL, 'nothing like it is known');
  });

  it('takes the last one that compiled as much', () => {
    const times = new LaunchTimes(), large = { ms: 80_000, built: 30, whole: false };
    times.add('app', large);
    times.add('app', SMALL);
    assert.deepEqual(times.usual('app', false, 4), SMALL);
    assert.deepEqual(times.usual('app', false, 5), large);
  });

  it('is kept from a start to the next, small changes never pushing the whole build out', () => {
    const file = path.join(base, 'launches.json'), times = new LaunchTimes(file);
    times.add('app', WHOLE);
    for (let at = 1; at <= 20; at++) times.add('app', { ...SMALL, ms: at * 1000 });
    const again = new LaunchTimes(file);
    assert.deepEqual(again.usual('app', true, 0), WHOLE);
    assert.equal(again.usual('app', false, 0)?.ms, 20_000);
  });

  it('counts a launch as whole from what it compiled, whatever was thought of it', () => {
    const cleared = new LaunchTimes(), built = { ms: 280_000, built: 300, whole: false }, short = { ms: 20_000, built: 2, whole: false };
    cleared.add('app', { ...built, whole: true });
    cleared.add('app', built);
    assert.equal(cleared.usual('app', false, 0), null, 'its products were cleared');
    cleared.add('app', short);
    assert.deepEqual(cleared.usual('app', false, 0), short);
    cleared.add('app', { ms: 60_000, built: 80, whole: false });
    assert.equal(cleared.usual('app', false, 0)?.built, 80, 'many files, yet far from all');

    const before = new LaunchTimes();
    before.add('app', { ...short, whole: true });
    assert.deepEqual(before.usual('app', false, 0), short, 'built before its times were kept');

    const late = new LaunchTimes(), some = { ms: 40_000, built: 12, whole: true };
    late.add('app', some);
    assert.deepEqual(late.usual('app', true, 0), some, 'a small app');
    late.add('app', built);
    assert.deepEqual(late.usual('app', true, 0), { ...built, whole: true });
    assert.deepEqual(late.usual('app', false, 0), { ...some, whole: false }, 'the first one was no whole build after all');
  });

  it('keeps three launches of a kind, and the last 200 apps', () => {
    const file = path.join(base, 'many.json'), times = new LaunchTimes(file);
    for (let at = 1; at <= 5; at++) times.add('app', { ...SMALL, ms: at });
    const kept = () => JSON.parse(readFileSync(file, 'utf8')) as Record<string, { ms: number }[]>;
    assert.deepEqual(kept().app.map((each) => each.ms), [3, 4, 5]);
    for (let at = 0; at < 199; at++) times.add(`other ${at}`, SMALL);
    assert.equal(times.knows('app'), true);
    times.add('one more', SMALL);
    assert.deepEqual([times.knows('app'), Object.keys(kept()).length], [false, 200]);
  });

  it('starts from nothing with a file that does not read', () => {
    const file = path.join(base, 'broken.json');
    for (const content of ['{', '[]', '{"app":[{"ms":"x"}]}', '{"app":3}']) {
      writeFileSync(file, content);
      assert.equal(new LaunchTimes(file).usual('app', true, 0), null, content);
    }
  });
});
