import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DEFAULT_TRIGGER, type Trigger, type TriggerRun } from '../../shared/triggers.ts';
import { byFolder, byStart, dayTones, lastRuns, lastTones, matchesFilter, needsCheck, saysQuery, scriptRunOf, sortTriggers, toneOf, watchOf } from './trigger-board.ts';

const now = new Date(2026, 11, 18, 1, 0).getTime();
const trigger = (id: string, input: Partial<Trigger> = {}): Trigger => ({ ...DEFAULT_TRIGGER, name: id, cwd: '/work', prompt: 'go', cron: '0 8 * * *', enabled: true, id, token: 't', createdAt: 0, ...input });
const run = (id: string, triggerId: string, hoursAgo: number, input: Partial<TriggerRun> = {}): TriggerRun => ({ id, triggerId, at: now - hoursAgo * 3_600_000, source: 'cron', outcome: 'started', end: 'succeeded', ...input });

describe('the Automates board', () => {
  const triggers = [trigger('daily'), trigger('early', { cron: '0 3 * * *' }), trigger('hook', { kind: 'webhook', cron: '' }), trigger('off', { enabled: false })];
  const runs = [
    run('a', 'daily', 17), run('b', 'early', 22, { end: 'capped' }), run('c', 'daily', 41, { end: 'errored' }), run('d', 'hook', 3, { source: 'test' }),
    run('e', 'daily', 24 * 9), run('f', 'daily', 24 * 10, { end: 'errored' }),
  ];

  it('filters, sorts by next start, and shows the last seven runs oldest first', () => {
    assert.deepEqual(triggers.filter((each) => matchesFilter('webhook', each, undefined)).map((each) => each.id), ['hook']);
    assert.deepEqual(triggers.filter((each) => matchesFilter('paused', each, undefined)).map((each) => each.id), ['off']);
    assert.equal(matchesFilter('check', triggers[0], 'capped'), true);
    assert.deepEqual(sortTriggers(triggers, 'next', now).map((each) => each.id), ['early', 'daily', 'hook', 'off']);
    assert.deepEqual(lastRuns(runs, 'daily', {}), [null, null, null, 'errored', 'succeeded', 'errored', 'succeeded']);
  });

  it('puts together those of a folder, with those of its pipelines', () => {
    const teams = [{ id: 'team00000001', name: 'Release', cwd: '/work/App' }];
    const all = [trigger('a', { cwd: '/work/shop' }), trigger('b', { cwd: '', team: 'team00000001' }), trigger('c', { cwd: '/home/shop' }), trigger('d', { cwd: '/work/shop' })];
    assert.deepEqual(byFolder(all, teams).map(([folder, held]) => [folder, held.map((each) => each.id)]), [['/work/App', ['b']], ['/home/shop', ['c']], ['/work/shop', ['a', 'd']]]);
    assert.deepEqual(all.filter((each) => saysQuery(each, teams, ' SHOP ')).map((each) => each.id), ['a', 'c', 'd']);
    assert.deepEqual(all.filter((each) => saysQuery(each, teams, 'rélease')).map((each) => each.id), ['b']);
  });

  it('groups them by when they start, the paused last', () => {
    const all = [trigger('off', { enabled: false }), trigger('never', { cron: '0 0 31 2 *' }), trigger('hook', { kind: 'webhook', cron: '' }), trigger('monday', { cron: '0 9 * * 1' }), trigger('past', { cron: '30 0 * * *' }), trigger('soon')];
    assert.deepEqual(byStart(all, now).map(([group, held]) => [group, held[0].id]), [['today', 'soon'], ['tomorrow', 'past'], ['later', 'monday'], ['onCall', 'hook'], ['never', 'never'], ['paused', 'off']]);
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
    const failed = run('g', 'alone', 1, { end: 'errored' });
    assert.equal(needsCheck(lastTones([failed], {}).get('alone')), true);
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
