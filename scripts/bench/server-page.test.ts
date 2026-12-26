import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { PAGE, tables, withTables } from './server-page.ts';

const figures = (startMs: number) => ({ startMs, idleMB: 50, writingMB: 60, peakMB: 70, processorPercent: 4.5, delayP50: 3, delayP95: 9, delays: 8, lines: 229, load: startMs / 1000 });

test('the tables of the page are written from the result files alone', (t) => {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'server-page-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const side = (commit: string, startMs: number) => ({ commit, median: figures(startMs), rounds: [figures(startMs)] });
  writeFileSync(path.join(folder, 'server-linux-arm64.json'), JSON.stringify({ measured: '2026-01-02', machine: { cpu: 'A chip', cores: 8, system: 'linux 6', node: '24.0.0' }, sessions: 2300, steps: 10, base: side('aaaa1111', 12_000), branch: side('bbbb2222', 500) }));
  writeFileSync(path.join(folder, 'size-linux-arm64.json'), JSON.stringify({ measured: '2026-01-02', base: { 'server download': 104_857_600 }, branch: { 'server download': 10_485_760 } }));
  const text = tables(folder);
  assert.match(text, /### Linux, arm64, in a container/);
  assert.match(text, /A chip, 8 cores, linux 6, Node 24\.0\.0, 2026-01-02, load of the computer 0\.5 to 12\./);
  assert.match(text, /\| \| Before \(aaaa1111, Node\) \| After \(bbbb2222, Rust\) \|/);
  assert.match(text, /\| server download \| 100\.0 MB \| 10\.0 MB \|/);
  assert.match(text, /\| start \| 12000 ms \| 500 ms \|/);
  assert.match(text, /\| lines received \| 229 \| 229 \|/);

  // a folder that git archive made has no commit to say
  writeFileSync(path.join(folder, 'server-linux-arm64.json'), JSON.stringify({ measured: '2026-01-02', machine: { cpu: 'A chip', cores: 8, system: 'linux 6', node: '24.0.0' }, sessions: 2300, steps: 10, base: { ...side('', 1), commit: undefined }, branch: side('bbbb2222', 500) }));
  assert.match(tables(folder), /\| \| Before \(Node\) \|/);

  // several rounds: each cell gives the median, then what the rounds ranged over
  const machine = { cpu: 'A chip', cores: 8, system: 'linux 6', node: '24.0.0' };
  const rounds = (commit: string, ...starts: number[]) => ({ commit, median: figures(starts[1]!), rounds: starts.map(figures) });
  writeFileSync(path.join(folder, 'server-linux-arm64.json'), JSON.stringify({ measured: '2026-01-02', machine, sessions: 2300, steps: 10, base: rounds('aaaa1111', 11_000, 12_000, 13_000), branch: rounds('bbbb2222', 450, 500, 550) }));
  const three = tables(folder);
  assert.match(three, /load of the computer 0\.45 to 13\. 3 rounds a side: each figure is the median, with the lowest and highest round\./);
  assert.match(three, /\| start \| 12000 ms \(11000 to 13000\) \| 500 ms \(450 to 550\) \|/);
  assert.match(three, /\| processor while they write \| 4\.5 % \| 4\.5 % \|/);
  assert.match(three, /\| server download \| 100\.0 MB \| 10\.0 MB \|/);

  const speed = JSON.stringify({ base: 'aaaa1111ffff', rounds: [1, 2, 3], machine, medians: { base: { start: 400 }, branch: { start: 401 } }, verdicts: [{ name: 'start', verdict: 'slower' }] });
  writeFileSync(path.join(folder, 'speed-linux-arm64.json'), speed);
  assert.match(tables(folder), /3 rounds a side, against aaaa1111\)\.[\s\S]*\| start \| 400 ms \| 401 ms \| slower \|/);

  const page = 'Before.\n\n<!-- figures -->\nold\n<!-- /figures -->\n\nAfter.\n';
  assert.equal(withTables(page, 'new\n'), 'Before.\n\n<!-- figures -->\n\nnew\n\n<!-- /figures -->\n\nAfter.\n');
  assert.throws(() => withTables('no marks', 'new'), /figures/);
});

// every figure of the page comes from a kept result file: a number typed or edited by hand fails here
test('docs/server-measures.md shows the kept results', () => {
  const page = readFileSync(PAGE, 'utf8').replaceAll('\r\n', '\n');
  assert.equal(page, withTables(page, tables()), 'write them again: node scripts/bench/server-page.ts');
});
