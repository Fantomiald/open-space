import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DICTATION_LEVELS, elapsedLabel, levelOf, loudness, withDictated } from './dictation.ts';

describe('dictation', () => {
  it('puts the dictated words after what is typed, with one space between', () => {
    assert.equal(withDictated('', ' bonjour '), 'bonjour');
    assert.equal(withDictated('regarde', 'le test'), 'regarde le test');
    assert.equal(withDictated('regarde\n', 'le test'), 'regarde\nle test');
    assert.equal(withDictated('regarde', '  '), 'regarde');
  });

  it('turns the loudness into 0 to 4 bars, silence at 0 and a shout at the top', () => {
    assert.equal(loudness([]), 0);
    assert.equal(loudness([0.5, -0.5]), 0.5);
    assert.equal(levelOf(0), 0);
    assert.equal(levelOf(0.005), 0);
    assert.equal(levelOf(0.012), 1);
    assert.equal(levelOf(0.9), DICTATION_LEVELS);
    const levels = [0.01, 0.03, 0.08, 0.2, 0.5].map(levelOf);
    assert.deepEqual(levels, [...levels].sort((a, b) => a - b));
  });

  it('writes the time spent as minutes and seconds', () => {
    assert.equal(elapsedLabel(0), '0:00');
    assert.equal(elapsedLabel(9_400), '0:09');
    assert.equal(elapsedLabel(75_000), '1:15');
    assert.equal(elapsedLabel(-5), '0:00');
  });
});
