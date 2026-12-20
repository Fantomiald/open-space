import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { elapsedLabel, installCommand, loudness, pushSample, waveHeight, withDictated } from './dictation.ts';

describe('dictation', () => {
  it('puts the dictated words after what is typed, with one space between', () => {
    assert.equal(withDictated('', ' bonjour '), 'bonjour');
    assert.equal(withDictated('regarde', 'le test'), 'regarde le test');
    assert.equal(withDictated('regarde\n', 'le test'), 'regarde\nle test');
    assert.equal(withDictated('regarde', '  '), 'regarde');
  });

  it('turns the loudness into a bar height from 0 to 1, silence flat and a shout at the top', () => {
    assert.equal(loudness([]), 0);
    assert.equal(loudness([0.5, -0.5]), 0.5);
    assert.equal(waveHeight(0), 0);
    assert.equal(waveHeight(0.004), 0);
    assert.ok(waveHeight(0.01) > 0);
    assert.equal(waveHeight(0.9), 1);
    const heights = [0.01, 0.03, 0.08, 0.2, 0.5].map(waveHeight);
    assert.deepEqual(heights, [...heights].sort((a, b) => a - b));
  });

  it('keeps the last samples of the wave, the newest at the end', () => {
    assert.deepEqual(pushSample([], 0.5, 3), [0.5]);
    assert.deepEqual(pushSample([0.1, 0.2, 0.3], 0.4, 3), [0.2, 0.3, 0.4]);
    assert.deepEqual(pushSample([0.1, 0.2, 0.3, 0.4], 0.5, 2), [0.4, 0.5]);
  });

  it('gives one install command for the missing tools', () => {
    assert.equal(installCommand(['whisper-cpp']), 'brew install whisper-cpp');
    assert.equal(installCommand(['ffmpeg', 'whisper-cpp']), 'brew install ffmpeg whisper-cpp');
  });

  it('writes the time spent as minutes and seconds', () => {
    assert.equal(elapsedLabel(0), '0:00');
    assert.equal(elapsedLabel(9_400), '0:09');
    assert.equal(elapsedLabel(75_000), '1:15');
    assert.equal(elapsedLabel(-5), '0:00');
  });
});
