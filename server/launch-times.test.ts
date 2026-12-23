import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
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

  it('starts from nothing with a file that does not read', () => {
    const file = path.join(base, 'broken.json');
    for (const content of ['{', '[]', '{"app":[{"ms":"x"}]}', '{"app":3}']) {
      writeFileSync(file, content);
      assert.equal(new LaunchTimes(file).usual('app', true, 0), null, content);
    }
  });
});
