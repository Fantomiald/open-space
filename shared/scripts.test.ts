import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { conditionOf, DEFAULT_SCRIPT_MINUTES, MAX_SCRIPT_COMMAND, MAX_SCRIPT_KEYS, MAX_SCRIPT_MINUTES, NOTHING_TO_DO, parseScript, parseTriggerScript, sameScript } from './scripts.ts';

describe('parseScript', () => {
  it('fills in what is left out and drops what it does not know', () => {
    assert.deepEqual(parseScript({ command: 'npm test', other: 1 }), { command: 'npm test', minutes: DEFAULT_SCRIPT_MINUTES, keys: [] });
  });

  it('keeps the command as written, the duration and each key once', () => {
    assert.deepEqual(parseScript({ command: ' make\ncheck ', minutes: 30, keys: ['GH_TOKEN', 'GH_TOKEN', '_b2'] }), { command: ' make\ncheck ', minutes: 30, keys: ['GH_TOKEN', '_b2'] });
  });

  it('takes the limits themselves', () => {
    const script = parseScript({ command: 'x'.repeat(MAX_SCRIPT_COMMAND), minutes: MAX_SCRIPT_MINUTES, keys: Array.from({ length: MAX_SCRIPT_KEYS }, (_, index) => `K${index}`) });
    assert.equal(script?.keys.length, MAX_SCRIPT_KEYS);
    assert.equal(parseScript({ command: 'x', minutes: 1 })?.minutes, 1);
  });

  it('refuses what does not fit', () => {
    const refused: unknown[] = [
      null, undefined, 'npm test', ['npm test'], {}, { command: 3 }, { command: '' }, { command: ' \n ' }, { command: 'echo \0' }, { command: 'x'.repeat(MAX_SCRIPT_COMMAND + 1) },
      { command: 'x', minutes: 0 }, { command: 'x', minutes: MAX_SCRIPT_MINUTES + 1 }, { command: 'x', minutes: 1.5 }, { command: 'x', minutes: '10' }, { command: 'x', minutes: null }, { command: 'x', minutes: Number.NaN },
      { command: 'x', keys: 'TOKEN' }, { command: 'x', keys: [1] }, { command: 'x', keys: ['A-B'] }, { command: 'x', keys: ['1A'] }, { command: 'x', keys: [''] }, { command: 'x', keys: Array.from({ length: MAX_SCRIPT_KEYS + 1 }, (_, index) => `K${index}`) },
    ];
    for (const raw of refused) assert.equal(parseScript(raw), null, JSON.stringify(raw)?.slice(0, 80));
  });
});

describe('parseTriggerScript', () => {
  it('has a folder, empty when left out, and the two switches only when on', () => {
    assert.deepEqual(parseTriggerScript({ command: 'x', only: false }), { command: 'x', minutes: DEFAULT_SCRIPT_MINUTES, keys: [], cwd: '' });
    assert.deepEqual(parseTriggerScript({ command: 'x', cwd: '~/work', only: true, give: true }), { command: 'x', minutes: DEFAULT_SCRIPT_MINUTES, keys: [], cwd: '~/work', only: true, give: true });
  });

  it('refuses what does not fit', () => {
    const refused: unknown[] = [{ command: '' }, { command: 'x', cwd: 3 }, { command: 'x', cwd: 'a\0b' }, { command: 'x', only: 'yes' }, { command: 'x', give: 1 }];
    for (const raw of refused) assert.equal(parseTriggerScript(raw), null, JSON.stringify(raw));
  });
});

describe('sameScript', () => {
  const script = { command: 'x', minutes: 10, keys: ['A'], cwd: '/work' };

  it('is true for two absent ones and for the same content, in any order of fields', () => {
    assert.equal(sameScript(undefined, undefined), true);
    assert.equal(sameScript(script, { cwd: '/work', keys: ['A'], minutes: 10, command: 'x' }), true);
  });

  it('is false when one is absent or anything differs', () => {
    assert.equal(sameScript(script, undefined), false);
    assert.equal(sameScript(undefined, script), false);
    for (const change of [{ command: 'y' }, { minutes: 11 }, { keys: [] }, { keys: ['B'] }, { cwd: '/other' }, { only: true as const }, { give: true as const }]) {
      assert.equal(sameScript(script, { ...script, ...change }), false, JSON.stringify(change));
    }
  });
});

describe('conditionOf', () => {
  const outcome = { code: 0, ms: 1, output: '' };

  it('goes on 0, has nothing to do on 118 only', () => {
    assert.equal(conditionOf(outcome), 'go');
    assert.equal(NOTHING_TO_DO, 118);
    assert.equal(conditionOf({ ...outcome, code: NOTHING_TO_DO }), 'nothing');
  });

  it('is an error for any other code, no code, a timeout and a stop', () => {
    for (const code of [1, 2, 77, 126, 127, 255, null]) assert.equal(conditionOf({ ...outcome, code }), 'error', String(code));
    assert.equal(conditionOf({ ...outcome, timedOut: true }), 'error');
    assert.equal(conditionOf({ ...outcome, code: NOTHING_TO_DO, stopped: true }), 'error');
  });
});
