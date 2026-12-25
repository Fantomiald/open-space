import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { closeSegments, elapsedLabel, heardSoFar, loudness, openPlace, pushSample, type Segment, SpeechCutter, toSpeech, waveHeight, writeDictated } from './dictation.ts';

const RATE = 1000;
const CHUNK = 100;
const said = (seconds: number, level = 0.2) => Array.from({ length: Math.round(seconds * RATE / CHUNK) }, () => new Float32Array(CHUNK).fill(level));
const cut = (cutter: SpeechCutter, chunks: Float32Array[]) => chunks.flatMap((chunk) => { const speech = cutter.push(chunk); return speech ? [speech.length / RATE] : []; });
const segment = (seconds: number, text: string | null = null): Segment => ({ speech: new Int16Array(seconds * RATE), text });

describe('what the microphone gives', () => {
  it('measures a sound and its bar', () => {
    assert.equal(loudness([]), 0);
    assert.equal(loudness([0.5, -0.5]), 0.5);
    assert.equal(waveHeight(0.001), 0);
    assert.equal(waveHeight(1), 1);
    assert.deepEqual(pushSample([1, 2, 3], 4, 3), [2, 3, 4]);
    assert.equal(elapsedLabel(65_400), '1:05');
  });

  it('never wraps a sound too loud', () => {
    assert.deepEqual([...toSpeech([0, 1, -1, 2, -2])], [0, 32_767, -32_767, 32_767, -32_767]);
  });
});

describe('cutting speech while it is said', () => {
  it('cuts at a pause once enough was said, never in the middle of a short sentence', () => {
    const cutter = new SpeechCutter(RATE);
    assert.deepEqual(cut(cutter, [...said(0.2, 0), ...said(2), ...said(1, 0), ...said(4)]), []);
    assert.deepEqual(cut(cutter, said(1, 0)), [7.7]);
  });

  it('cuts someone who never pauses at the quietest moment of the last seconds', () => {
    const cutter = new SpeechCutter(RATE);
    assert.deepEqual(cut(cutter, [...said(16), ...said(0.1, 0.05), ...said(3.9)]), [16]);
    assert.equal(cutter.finish()!.length / RATE, 4);
  });

  it('hears a pause over a steady noise', () => {
    const cutter = new SpeechCutter(RATE);
    assert.equal(cut(cutter, [...said(0.5, 0.02), ...said(7), ...said(1, 0.02)]).length, 1);
  });

  it('has nothing to send of a silence', () => {
    const cutter = new SpeechCutter(RATE);
    assert.deepEqual(cut(cutter, said(30, 0.0005)), []);
    assert.equal(cutter.finish(), null);
  });
});

describe('the end of a dictation', () => {
  it('hears a short one again in one piece', () => {
    const closed = closeSegments([segment(8, 'Je veux que.')], new Int16Array(3 * RATE), RATE);
    assert.deepEqual(closed.map(({ speech, text }) => [speech.length / RATE, text]), [[11, null]]);
  });

  it('only joins the last words of a long one to what came before', () => {
    const closed = closeSegments([segment(20, 'Un.'), segment(20, 'Deux.')], new Int16Array(2 * RATE), RATE);
    assert.deepEqual(closed.map(({ speech, text }) => [speech.length / RATE, text]), [[20, 'Un.'], [22, null]]);
    assert.equal(closeSegments([segment(20, 'Un.'), segment(20, 'Deux.')], new Int16Array(10 * RATE), RATE).length, 3);
    assert.equal(closeSegments([], null, RATE).length, 0);
  });

  it('shows what was heard in order, up to the first piece still missing', () => {
    assert.equal(heardSoFar([segment(1, ' Un. '), segment(1, ''), segment(1, 'Deux.'), segment(1), segment(1, 'Quatre.')]), 'Un. Deux.');
  });
});

describe('where the words go', () => {
  it('at the caret, spaced from what surrounds them', () => {
    const first = writeDictated('Salut toi', openPlace('Salut toi', 5), 'à');
    assert.deepEqual([first.text, first.caret], ['Salut à toi', 7]);
    const second = writeDictated(first.text, first.place, 'à vous et');
    assert.equal(second.text, 'Salut à vous et toi');
    assert.equal(writeDictated('Oui.', openPlace('Oui.', 3), 'merci').text, 'Oui merci.');
  });

  it('keeps what was typed meanwhile', () => {
    const first = writeDictated('', openPlace('', 0), 'Bonjour');
    const second = writeDictated('Bonjour, JD', first.place, 'Bonjour à tous');
    assert.equal(second.text, 'Bonjour à tous, JD');
    assert.equal(writeDictated('tapé', openPlace('', 0), 'dit').text, 'tapé dit');
  });

  it('gives the field back as it was when cancelled', () => {
    const first = writeDictated('Salut toi', openPlace('Salut toi', 5), 'à');
    assert.equal(writeDictated(first.text, first.place, '').text, 'Salut toi');
  });
});
