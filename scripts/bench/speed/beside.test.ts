import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, test } from 'node:test';
import { figuresFile, packageSizes, parseBeside, table } from './beside.ts';

const scratch = mkdtempSync(path.join(os.tmpdir(), 'beside-test-'));
after(() => rmSync(scratch, { recursive: true, force: true }));

describe('npm run speed -- --native', () => {
  test('takes rounds, minutes of writing, a base and a file for the figures', () => {
    assert.deepEqual(parseBeside(['--native']), { rounds: 3, minutes: 10, alone: false, gpuWait: true, base: undefined, json: undefined });
    assert.deepEqual(parseBeside(['--native', '--rounds', '2', '--minutes', '1', '--base', 'abc', '--json', 'a.json']), { rounds: 2, minutes: 1, alone: false, gpuWait: true, base: 'abc', json: 'a.json' });
    for (const wrong of [['--rounds', '0'], ['--minutes', '0'], ['--minutes', 'x'], ['--summary', 'a']]) assert.throws(() => parseBeside(['--native', ...wrong]), wrong.join(' '));
  });

  test('can measure the native window alone, without the page beside it', () => {
    assert.equal(parseBeside(['--native', '--alone']).alone, true);
    assert.equal(parseBeside(['--native', '--no-gpu-wait']).gpuWait, false);
    assert.equal(table(undefined, [{ memory: 200 }, { memory: 210 }]), ['| Figure | Native window |', '|---|---|', '| memory | 205 MB (200 to 210) |'].join('\n'));
  });

  test('sets the pauses without the wait for the GPU beside the whole pauses of the page', () => {
    assert.equal(table([{ 'longest-pause': 100 }], [{ 'longest-pause': 120, 'longest-pause-unwaited': 40 }]), [
      '| Figure | Page (today\'s app) | Native window | |',
      '|---|---|---|---|',
      '| longest pause | 100 ms | 120 ms | worse |',
      '| longest pause, without the wait for the GPU | 100 ms | 40 ms | better |',
    ].join('\n'));
  });

  test('weighs what is downloaded and what is installed', () => {
    const release = path.join(scratch, 'release');
    const app = path.join(release, 'mac-arm64', 'Snowkite.app', 'Contents');
    mkdirSync(app, { recursive: true });
    writeFileSync(path.join(app, 'program'), Buffer.alloc(3 * 1_048_576));
    // a framework of macOS names its own files twice over, by links: what they weigh is counted once
    symlinkSync('.', path.join(app, 'Current'));
    symlinkSync('program', path.join(app, 'also'));
    writeFileSync(path.join(release, 'Snowkite-1.0.0-arm64.dmg'), Buffer.alloc(2 * 1_048_576));
    writeFileSync(path.join(release, 'Snowkite-1.0.0-arm64-mac.zip'), Buffer.alloc(1_048_576));
    writeFileSync(path.join(release, 'Snowkite-1.0.0-arm64-mac.zip.blockmap'), 'x');
    assert.deepEqual(packageSizes(release), { dmg: 2, zip: 1, installed: 3 });
    assert.throws(() => packageSizes(scratch + '/release/mac-arm64'), /no \.dmg/);
  });

  test('says what is worse in the native window first, with the range of the rounds', () => {
    const said = table(
      [{ 'typing-p50': 8, memory: 500 }, { 'typing-p50': 10, memory: 520 }],
      [{ 'typing-p50': 12, memory: 200 }, { 'typing-p50': 14, memory: 210 }],
    );
    assert.equal(said, [
      '| Figure | Page (today\'s app) | Native window | |',
      '|---|---|---|---|',
      '| typing p50 | 9 ms (8 to 10) | 13 ms (12 to 14) | worse |',
      '| memory | 510 MB (500 to 520) | 205 MB (200 to 210) | better |',
    ].join('\n'));
  });
});

test('the command reaches it, and refuses what it cannot take before anything is built', () => {
  const run = spawnSync(process.execPath, [path.join(import.meta.dirname, 'compare.ts'), '--native', '--rounds', '0'], { encoding: 'utf8', timeout: 30_000 });
  assert.equal(run.status, 2, run.stderr);
  assert.match(run.stderr, /--rounds takes a whole number above 0\nusage: npm run speed -- --native/);
});

test('the file of figures names the commit measured against, not the words that asked for it', () => {
  const said = JSON.parse(figuresFile({ sha: 'abc123', how: '--base main' }, { rounds: 1, minutes: 1, alone: false, gpuWait: true, base: 'main', json: 'a.json' }, { page: [], native: [] }, { page: {}, native: {} })) as { base: string; rounds: number };
  assert.equal(said.base, 'abc123');
  assert.equal(said.rounds, 1);
});
