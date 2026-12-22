import assert from 'node:assert/strict';
import path from 'node:path';
import { describe, it } from 'node:test';
import { loadConfig } from './config.ts';

describe('loadConfig', () => {
  it('has safe defaults: no root until the user chooses some, data outside Documents', () => {
    const config = loadConfig({}, '/home/max');
    assert.deepEqual(config.roots, []);
    assert.equal(config.rootsLocked, false);
    assert.equal(config.dataDir, path.resolve('/home/max/.open-space'));
    assert.equal(config.port, 4848);
    assert.equal(config.hooksPort, 4849);
    assert.equal(config.modsPort, 4850);
    assert.equal(config.maxLive, 12);
    assert.equal(config.seatWaitMs, 120 * 60_000);
    assert.equal(config.idleMs, 30 * 60_000);
    assert.deepEqual(config.passthrough, []);
  });

  it('reads roots like PATH, expands ~, makes them absolute, keeps those that exist, and locks them', () => {
    const config = loadConfig({ OFFICE_ROOTS: ['~/a', '/srv/b', '/gone', ' '].join(path.delimiter) }, '/home/max', (folder) => folder !== path.resolve('/gone'));
    assert.deepEqual(config.roots, [path.resolve('/home/max/a'), path.resolve('/srv/b')]);
    assert.equal(config.rootsLocked, true);
  });

  it('ignores invalid numbers', () => {
    const config = loadConfig({ PORT: 'abc', OFFICE_MAX_LIVE: '-3', OFFICE_IDLE_MINUTES: '1.5', OFFICE_SEAT_WAIT_MINUTES: '0' }, '/h');
    assert.deepEqual([config.port, config.maxLive, config.idleMs, config.seatWaitMs], [4848, 12, 30 * 60_000, 120 * 60_000]);
    assert.equal(loadConfig({ OFFICE_SEAT_WAIT_MINUTES: '30' }, '/h').seatWaitMs, 30 * 60_000);
  });

  it('locks the number of live sessions when OFFICE_MAX_LIVE is a positive whole number', () => {
    assert.deepEqual([loadConfig({ OFFICE_MAX_LIVE: '8' }, '/h'), loadConfig({ OFFICE_MAX_LIVE: '60' }, '/h')].map((config) => [config.maxLive, config.maxLiveLocked]), [[8, true], [60, true]]);
    for (const raw of [undefined, '', 'abc', '-3', '0', '1.5']) {
      const config = loadConfig({ OFFICE_MAX_LIVE: raw }, '/h');
      assert.deepEqual([config.maxLive, config.maxLiveLocked], [12, false], String(raw));
    }
  });
});
