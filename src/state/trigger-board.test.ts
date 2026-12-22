import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DEFAULT_TRIGGER, type Trigger, type TriggerRun } from '../../shared/triggers.ts';
import { boardStats, DAY, dayMarks, dayTicks, dayTones, lastFive, lastTones, matchesFilter, scriptRunOf, sortTriggers, toneOf, watchOf, weekBars } from './trigger-board.ts';

const now = new Date(2026, 11, 18, 1, 0).getTime();
const trigger = (id: string, input: Partial<Trigger> = {}): Trigger => ({ ...DEFAULT_TRIGGER, name: id, cwd: '/work', prompt: 'go', cron: '0 8 * * *', enabled: true, id, token: 't', createdAt: 0, ...input });
const run = (id: string, triggerId: string, hoursAgo: number, input: Partial<TriggerRun> = {}): TriggerRun => ({ id, triggerId, at: now - hoursAgo * 3_600_000, source: 'cron', outcome: 'started', end: 'succeeded', ...input });

describe('the Automates board', () => {
  const triggers = [trigger('daily'), trigger('early', { cron: '0 3 * * *' }), trigger('hook', { kind: 'webhook', cron: '' }), trigger('off', { enabled: false })];
  const runs = [
    run('a', 'daily', 17), run('b', 'early', 22, { end: 'capped' }), run('c', 'daily', 41, { end: 'errored' }), run('d', 'hook', 3, { source: 'test' }),
    run('e', 'daily', 24 * 9), run('f', 'daily', 24 * 10, { end: 'errored' }),
  ];

  it('counts the week, its success and its trend, what to check and the next start', () => {
    const stats = boardStats(triggers, runs, {}, now);
    assert.equal(stats.runs, 3);
    assert.equal(stats.capped, 1);
    assert.equal(stats.success, 33);
    assert.equal(stats.trend, -17);
    assert.equal(stats.check, 1);
    assert.deepEqual(stats.next, { at: new Date(2026, 11, 18, 3, 0).getTime(), count: 1 });
  });

  it('counts the runs of each of the last seven days, today last', () => {
    assert.deepEqual(weekBars(runs, now), [0, 0, 0, 0, 1, 2, 0]);
  });

  it('filters, sorts by next start, and shows the last five runs oldest first', () => {
    assert.deepEqual(triggers.filter((each) => matchesFilter('webhook', each, undefined)).map((each) => each.id), ['hook']);
    assert.deepEqual(triggers.filter((each) => matchesFilter('paused', each, undefined)).map((each) => each.id), ['off']);
    assert.equal(matchesFilter('check', triggers[0], 'capped'), true);
    assert.deepEqual(sortTriggers(triggers, 'next', now).map((each) => each.id), ['early', 'daily', 'hook', 'off']);
    assert.deepEqual(lastFive(runs, 'daily', {}), [null, 'errored', 'succeeded', 'errored', 'succeeded']);
  });

  it('puts the runs of the last day and the starts of the next on one track', () => {
    const marks = dayMarks(triggers, runs, {}, now);
    assert.deepEqual(marks.map((mark) => [mark.triggerId, mark.tone]), [['early', 'capped'], ['daily', 'ok'], ['early', 'planned'], ['daily', 'planned']]);
    assert.ok(marks.every((mark) => mark.left >= 0 && mark.left <= 1));
    const ticks = dayTicks(now, DAY);
    assert.deepEqual(ticks.map((tick) => tick.hour), [6, 12, 18, 0, 6, 12, 18, 0]);
  });

  it('gives each of the last 14 days the worst end of its runs, tests left out', () => {
    const tones = dayTones(runs, 'daily', {}, now);
    assert.equal(tones.length, 14);
    assert.equal(tones[13], null);
    assert.equal(tones[12], 'ok');
    assert.equal(tones[11], 'bad');
    assert.equal(tones[4], 'ok');
    assert.equal(tones[3], 'bad');
    assert.equal(dayTones(runs, 'hook', {}, now).every((tone) => tone === null), true);
  });

  it('puts a question first, then a bad last run, then a run at work', () => {
    assert.equal(watchOf('perm', 'bad'), 'ask');
    assert.equal(watchOf('work', 'capped'), 'check');
    assert.equal(watchOf('work', 'ok'), 'work');
    assert.equal(watchOf(null, 'ok'), null);
    assert.equal(watchOf(null, undefined), null);
  });

  it('counts a script run alone that failed as to check, and leaves one that found nothing quiet', () => {
    const alone = trigger('alone', { script: { command: 'false', minutes: 1, keys: [], cwd: '', only: true } });
    const failed = run('g', 'alone', 1, { end: 'errored' });
    assert.equal(boardStats([alone], [failed], {}, now).check, 1);
    const nothing = run('h', 'alone', 0, { outcome: 'skipped', end: undefined, times: 12 });
    assert.equal(toneOf('nothing'), 'idle');
    assert.equal(lastTones([nothing, failed], {}).get('alone'), 'idle');
  });

  it('finds the run whose script is at work', () => {
    const working = run('i', 'daily', 0, { outcome: 'script', end: undefined });
    assert.equal(scriptRunOf([working, ...runs], 'daily'), working);
    assert.equal(scriptRunOf(runs, 'daily'), undefined);
    assert.equal(scriptRunOf([working], 'early'), undefined);
  });

});
