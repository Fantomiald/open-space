import assert from 'node:assert/strict';
import { test } from 'node:test';
import { beatsOf, cpuPercent, median, memoryOf, parsePs, parseTopMemory, spread, treeOf } from './sample.ts';

// pid, ppid, group, resident KB, processor time: as `ps -o pid=,ppid=,pgid=,rss=,time=` prints them
const PS = `
    1     0     1    12000   0:10.00
  100     1   100   204800   0:01.50
  101   100   100   102400   1:02.25
  102   101   100    51200   0:00.50
  200     1   100     1024   0:00.01
  300     1   300     9999   0:05.00
  301   100   301     2048   1:00:00.10
`;

test('reads what ps prints, the processor time in seconds', () => {
  const rows = parsePs(PS);
  assert.equal(rows.length, 7);
  assert.deepEqual(rows[2], { pid: 101, ppid: 100, group: 100, rssMB: 100, cpuSeconds: 62.25 });
  assert.equal(rows[6].cpuSeconds, 3600.1);
});

test('a screen is its process, what descends from it and what stayed in its group', () => {
  assert.deepEqual(treeOf(parsePs(PS), 100).map((each) => each.pid), [100, 101, 102, 200, 301]);
  assert.deepEqual(treeOf(parsePs(PS), 4000), []);
});

test('reads the memory column of top, whatever its unit', () => {
  const memory = parseTopMemory('Processes: 500 total\nPhysMem: 20G used\n\nPID    MEM\n301    1536K\n200    1.5G\n102    68M+\n101    12M-\n100    512B\n');
  assert.deepEqual([...memory], [[301, 1.5], [200, 1536], [102, 68], [101, 12], [100, 512 / 1_048_576]]);
});

test('processor use is the time spent between two samples, a process born in between included', () => {
  const at = (ms: number, times: [number, number][]) => ({ at: ms, processes: times.map(([pid, cpuSeconds]) => ({ pid, cpuSeconds })) });
  assert.equal(cpuPercent(at(1000, [[100, 1.5], [101, 62.25]]), at(3000, [[100, 2.5], [101, 62.75], [103, 0.5]])), 100);
});

test('memory is summed over the processes, as ps counts it and as top does', () => {
  const rows = parsePs('1 0 1 102400 0:00.00\n2 1 1 51200 0:00.00\n');
  assert.deepEqual(memoryOf(rows, new Map([[1, 60], [2, 20.2], [9, 500]])), { processes: 2, rssMB: 150, topMB: 80 });
});

test('percentiles are those of scripts/bench/screen.ts, to a tenth', () => {
  const hundred = Array.from({ length: 100 }, (_, i) => 100 - i);
  assert.deepEqual(spread(hundred), { samples: 100, p50: 51, p95: 96, max: 100 });
  assert.deepEqual(spread([1.26]), { samples: 1, p50: 1.3, p95: 1.3, max: 1.3 });
  assert.deepEqual(spread([]), { samples: 0, p50: null, p95: null, max: null });
});

test('the median of the runs, what was not measured left out', () => {
  assert.equal(median([3, 1, 2]), 2);
  assert.equal(median([4, 1, 2, 3]), 2.5);
  assert.equal(median([null, 5, null]), 5);
  assert.equal(median([null]), null);
});

test('the beats of the page are counted as those of the native window (src/bench.rs)', () => {
  assert.deepEqual(beatsOf([6, 6, 6, 51, 250, 49]), { beats: 6, p50Ms: 49, longestMs: 250, over50: 2, over200: 1 });
  assert.deepEqual(beatsOf([]), { beats: 0, p50Ms: null, longestMs: null, over50: 0, over200: 0 });
});
