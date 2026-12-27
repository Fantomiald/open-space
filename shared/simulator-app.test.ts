import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { launchProgress, launchSteps } from './simulator-app.ts';

describe('how far a launch is', () => {
  const usual = { ms: 100_000, built: 40, whole: false };

  it('is told from a past launch like it, and never as over', () => {
    assert.deepEqual(launchProgress({ since: 0, usual }, 25_000), { elapsed: 25_000, left: 75_000, share: 0.25, late: false });
    assert.equal(launchProgress({ since: 0, usual }, 99_999).share, 0.97);
    assert.deepEqual(launchProgress({ since: 0, usual }, 130_000), { elapsed: 130_000, left: null, share: 0.97, late: true });
  });

  it('is not made up without one, as from an older Snowkite', () => {
    for (const none of [null, undefined]) assert.deepEqual(launchProgress({ since: 0, usual: none }, 25_000), { elapsed: 25_000, left: null, share: null, late: false });
  });

  it('counts the steps the app may go through', () => {
    const app = (kind: 'expo' | 'xcode' | 'gradle') => ({ id: kind, name: kind, kind });
    assert.deepEqual(launchSteps(app('expo'), 'Debug', false), ['device', 'project', 'pods', 'metro', 'compile', 'install', 'open']);
    assert.deepEqual(launchSteps(app('expo'), 'Release', true), ['device', 'project', 'compile', 'install', 'open']);
    assert.deepEqual(launchSteps(app('xcode'), 'Debug', false), ['device', 'compile', 'install', 'open']);
  });
});
