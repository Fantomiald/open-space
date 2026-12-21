import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { cronMatches, isCron, nextCronRun, parseCron, repeatedRun } from './cron.ts';

const at = (year: number, month: number, day: number, hour = 0, minute = 0) => new Date(year, month - 1, day, hour, minute).getTime();

describe('cron expressions', () => {
  it('reads five fields, and refuses what crontab would', () => {
    for (const good of ['* * * * *', '0 8 * * *', '*/15 9-18 * * 1-5', '0 0 1,15 * *', '5/10 * * * 7']) assert.ok(isCron(good), good);
    for (const bad of ['', '* * * *', '60 * * * *', '* 24 * * *', '* * 0 * *', '* * * 13 *', '* * * * 8', '*/0 * * * *', '5-1 * * * *', 'a * * * *', '* * * * * *']) assert.ok(!isCron(bad), bad);
  });

  it('matches the minutes it names, in local time', () => {
    const cron = parseCron('0 8 * * 1-5')!;
    assert.ok(cronMatches(cron, at(2026, 11, 9, 8, 0)), 'a Monday at 8:00');
    assert.ok(!cronMatches(cron, at(2026, 11, 9, 8, 1)));
    assert.ok(!cronMatches(cron, at(2026, 11, 8, 8, 0)), 'a Sunday');
    assert.ok(cronMatches(parseCron('* * * * 7')!, at(2026, 11, 8, 3, 3)), '7 is Sunday too');
  });

  it('runs a day matching either day field when both are restricted (crontab)', () => {
    const cron = parseCron('0 0 13 * 5')!;
    assert.ok(cronMatches(cron, at(2026, 11, 13)), 'the 13th');
    assert.ok(cronMatches(cron, at(2026, 11, 20)), 'a Friday');
    assert.ok(!cronMatches(cron, at(2026, 11, 19)));
  });

  it('reads a day field starting with "*" as unrestricted, so a "*/2" day and a weekday must both match (Vixie cron)', () => {
    const cron = parseCron('0 9 */2 * 1')!;
    assert.ok(cronMatches(cron, at(2026, 11, 9, 9, 0)), 'Monday the 9th, an odd day');
    assert.ok(!cronMatches(cron, at(2026, 11, 16, 9, 0)), 'Monday the 16th, an even day');
    assert.ok(!cronMatches(cron, at(2026, 11, 11, 9, 0)), 'Wednesday the 11th, not a Monday');
    assert.equal(nextCronRun(cron, at(2026, 11, 9, 10, 0)), at(2026, 11, 23, 9, 0));
  });

  it('tells a local minute the clock comes back to from a new one, for a job that is not of every hour', () => {
    const twice = parseCron('*/20 2 * * *')!;
    const fired = { minute: 1000, wall: 500 };
    assert.equal(repeatedRun(twice, fired, { minute: 1020, wall: 460 }), true, '2:00 again, after 2:40');
    assert.equal(repeatedRun(twice, fired, { minute: 1060, wall: 500 }), true, '2:40 again');
    assert.equal(repeatedRun(twice, fired, { minute: 1061, wall: 501 }), false, 'past the hour that came back');
    assert.equal(repeatedRun(twice, fired, { minute: 1020, wall: 160 }), false, 'another time zone, six hours back');
    assert.equal(repeatedRun(parseCron('*/20 * * * *')!, fired, { minute: 1020, wall: 460 }), false, 'a job of every hour');
  });

  it('finds the next run, and none for a day that never comes', () => {
    assert.equal(nextCronRun(parseCron('0 8 * * *')!, at(2026, 11, 9, 7, 59, )), at(2026, 11, 9, 8, 0));
    assert.equal(nextCronRun(parseCron('0 8 * * *')!, at(2026, 11, 9, 8, 0)), at(2026, 11, 10, 8, 0));
    assert.equal(nextCronRun(parseCron('30 6 1 1 *')!, at(2026, 11, 9)), at(2027, 1, 1, 6, 30));
    assert.equal(nextCronRun(parseCron('*/20 * * * *')!, at(2026, 11, 9, 10, 41)), at(2026, 11, 9, 11, 0));
    assert.equal(nextCronRun(parseCron('0 0 31 2 *')!, at(2026, 11, 9)), null);
  });
});
