import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { nativeRun, readOptions, readyToWrite, summary } from './compare.ts';

const read = (argv: string[], platform: NodeJS.Platform = 'darwin', locked = false) => readOptions(argv, platform, () => locked);

test('without options, three runs of a minute on the three screens', () => {
  assert.deepEqual(read([]), { minutes: 1, runs: 3, sides: ['react', 'gpui', 'rune'], display: false, json: undefined });
  assert.deepEqual(read(['--only', 'rune']).sides, ['rune']);
  // the Rune window is never on screen: it has no figure to give there
  assert.deepEqual(read(['--display']).sides, ['react', 'gpui']);
  assert.deepEqual(read(['--minutes', '0.5', '--runs', '1', '--only', 'gpui', '--json', 'out.json', '--display']), { minutes: 0.5, runs: 1, sides: ['gpui'], display: true, json: 'out.json' });
});

test('what cannot be measured is refused with what to do', () => {
  assert.throws(() => read(['--minutes', '0']), /--minutes takes a number above 0/);
  assert.throws(() => read(['--runs', '1.5']), /--runs takes a whole number, 1 or more/);
  assert.throws(() => read(['--runs', '0']), /--runs takes a whole number, 1 or more/);
  assert.throws(() => read(['--only', 'x']), /--only takes react, gpui or rune/);
  assert.throws(() => read(['--display', '--only', 'rune']), /the Rune window is never on screen/);
  assert.throws(() => read(['--fast']), /--fast/);
  assert.throws(() => read(['--json', '']), /--json takes a file/);
  assert.throws(() => read([], 'linux'), /on macOS only/);
  assert.throws(() => read(['--display', '--only', 'react']), /--display is about the native window/);
  assert.throws(() => read(['--display'], 'darwin', true), /the screen is locked: --display shows the window and needs it unlocked/);
  // the hidden window needs no screen
  assert.equal(read([], 'darwin', true).display, false);
});

test('the Rune window is run where it cannot reach the screen, and its rendered run says so', () => {
  const plain = nativeRun('rune', '/made-up', 'http://127.0.0.1:1/pair?secret=a', '800x600', false);
  assert.equal(plain.command[0], '/usr/bin/sandbox-exec');
  assert.match(plain.command[2], /prototype\/rune\/no-window\.sb$/);
  assert.match(plain.command[3], /prototype\/rune\/target\/release\/atrium-rune-bench$/);
  assert.equal(plain.command[4], '--bench');
  assert.deepEqual(plain.env, { PATH: '/usr/bin:/bin', HOME: '/made-up/home', TMPDIR: '/made-up/tmp', ATRIUM_PAIR: 'http://127.0.0.1:1/pair?secret=a', ATRIUM_BENCH_SIZE: '800x600' });
  assert.deepEqual(nativeRun('rune-picture', '/made-up', 'p', '800x600', false).env.ATRIUM_BENCH_PICTURE, '1');
});

test('the GPUI window is run as its build, on screen only when asked', () => {
  assert.match(nativeRun('gpui', '/made-up', 'p', '800x600', false).command[0], /atrium-gpui-bench$/);
  assert.match(nativeRun('gpui-picture', '/made-up', 'p', '800x600', false).command[0], /atrium-gpui-picture$/);
  assert.equal(nativeRun('gpui', '/made-up', 'p', '800x600', false).env.ATRIUM_BENCH_DISPLAY, undefined);
  assert.equal(nativeRun('gpui', '/made-up', 'p', '800x600', true).env.ATRIUM_BENCH_DISPLAY, '1');
});

test('a screen is summed up by the median of its runs, the worse of typing and rest for pauses', () => {
  const run = (p95: number, pause: number) => ({
    loadBefore: 2,
    quiet: { cpuPercent: 1 },
    idle: { typingMs: { p50: 10, p95: 20 }, cpuPercent: 3 },
    busy: { drawsPerSecond: p95, typingMs: { p50: 11, p95 }, typingPauses: { longestMs: pause, over50: 1, over200: 0 }, restPauses: { longestMs: 8, over50: 0, over200: 0 }, cpuPercent: 40 },
    memory: { start: { topMB: 100, rssMB: 150 }, end: { topMB: 120, rssMB: 170 } },
  });
  assert.deepEqual(summary([run(30, 60), run(50, 90), run(40, 70)]), {
    idleTypingP50: 10, idleTypingP95: 20, busyTypingP50: 11, busyTypingP95: 40,
    longestPauseMs: 70, pausesOver50: 1, pausesOver200: 0, longestLongTaskMs: null,
    quietCpuPercent: 1, idleCpuPercent: 3, busyCpuPercent: 40,
    drawsPerSecond: 40, memoryStartMB: 100, memoryEndMB: 120, rssEndMB: 170, load: 2,
  });
});

test('for a page, the long tasks Chrome counts itself are given beside the beat', () => {
  const run = { loadBefore: 1, quiet: { cpuPercent: 1 }, idle: { typingMs: { p50: 1, p95: 1 }, cpuPercent: 1 }, memory: { start: { topMB: 1, rssMB: 1 }, end: { topMB: 1, rssMB: 1 } } };
  const pauses = (longestMs: number) => ({ longestMs, over50: 0, over200: 0, longTasks: { longestMs } });
  assert.equal(summary([{ ...run, busy: { drawsPerSecond: 1, typingMs: { p50: 1, p95: 1 }, typingPauses: pauses(0), restPauses: pauses(57), cpuPercent: 1 } }]).longestLongTaskMs, 57);
});

test('the file for the figures is sure to be writable before anything is measured', (t) => {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'atrium-compare-test-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const file = path.join(folder, 'docs', 'measures', 'out.json');
  readyToWrite(file);
  assert.equal(existsSync(path.dirname(file)), true);
  // nothing is left there if the run then fails
  assert.equal(existsSync(file), false);
  writeFileSync(file, 'kept');
  readyToWrite(file);
  assert.equal(readFileSync(file, 'utf8'), 'kept');
  assert.throws(() => readyToWrite(folder), /--json cannot be written/);
  assert.throws(() => readyToWrite(path.join(file, 'below-a-file.json')), /--json cannot be written/);
});
