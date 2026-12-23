import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cpuSecondsBetween, megabytes, parsePs, parseStat } from './processes.ts';

test('ps lines give the pid, the group, the resident size and the processor time in seconds', () => {
  const text = '  123     1   120  45678   0:01.23\n 4567   123   120   1024 125:03.20\n';
  assert.deepEqual(parsePs(text), [
    { pid: 123, pgid: 120, rssKB: 45678, cpuSeconds: 1.23 },
    { pid: 4567, pgid: 120, rssKB: 1024, cpuSeconds: 7503.2 },
  ]);
});

test('ps times with hours and days are counted in full', () => {
  const times = parsePs('1 0 1 0 2:03:04.50\n2 0 2 0 1-00:00:01\n').map((each) => each.cpuSeconds);
  assert.deepEqual(times, [7384.5, 86_401]);
});

test('a stat line is cut after the last bracket, so a name with spaces and brackets shifts nothing', () => {
  const line = '4242 (chrome (gpu) x) S 1 4200 4200 0 -1 4194560 10 0 0 0 731 269 0 0 20 0 1 0 100 0 0\n';
  assert.deepEqual(parseStat(line), { pid: 4242, pgid: 4200, cpuSeconds: 10 });
});

test('processor time between two readings counts a process born in between from zero, and forgets one that left', () => {
  const at = (pid: number, cpuSeconds: number) => ({ pid, pgid: 1, rssKB: 0, cpuSeconds });
  assert.equal(cpuSecondsBetween([at(1, 5), at(2, 3)], [at(1, 7.5), at(3, 1)]), 3.5);
});

test('memory is the sum of the resident sizes, in MB', () => {
  assert.equal(megabytes([{ pid: 1, pgid: 1, rssKB: 1024, cpuSeconds: 0 }, { pid: 2, pgid: 1, rssKB: 2048, cpuSeconds: 0 }]), 3);
});
