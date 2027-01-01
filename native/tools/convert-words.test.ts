import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('../../', import.meta.url));
const READ = ['package.json', 'shared/i18n.ts', 'shared/automation-templates.ts', 'shared/pipeline-templates.ts', 'src/lib/platform.ts', 'src/i18n'];
const NEEDED = [...READ, 'native/rustfmt.toml', 'native/tools/convert-words.ts', 'native/core/src/words'];

/** As scripts/native.ts: SNOWKITE_NATIVE=skip leaves the window out, and so does a computer without Rust, except under CI. */
const missing = () => process.env.SNOWKITE_NATIVE === 'skip' || (!process.env.CI && spawnSync(process.env.RUSTFMT || 'rustfmt', ['--version']).error !== undefined);
const options = { skip: missing() && 'the native window is left out, or Rust is not installed' };

const script = (root: string, ...args: string[]) => spawnSync(process.execPath, [path.join(root, 'native/tools/convert-words.ts'), ...args], { encoding: 'utf8' });
const check = (root: string) => script(root, '--check');

/** A copy of what the script reads, with one thing changed in it. */
function changed(t: { after: (fn: () => void) => void }, file: string, from: string, to: string) {
  const copy = mkdtempSync(path.join(os.tmpdir(), 'words-'));
  t.after(() => rmSync(copy, { recursive: true, force: true }));
  for (const name of NEEDED) if (existsSync(path.join(ROOT, name))) cpSync(path.join(ROOT, name), path.join(copy, name), { recursive: true });
  symlinkSync(path.join(ROOT, 'node_modules'), path.join(copy, 'node_modules'), 'junction');
  const text = readFileSync(path.join(copy, file), 'utf8');
  assert.ok(text.includes(from), `${from} is no longer in ${file}: pick another word`);
  writeFileSync(path.join(copy, file), text.replace(from, to));
  return copy;
}

const checkAfter = (...change: Parameters<typeof changed>) => check(changed(...change));

test('--check passes on the words as they are', options, () => {
  const run = check(ROOT);
  assert.equal(run.status, 0, run.stderr);
});

test('--check fails when one word of the page changes', options, (t) => {
  const run = checkAfter(t, 'src/i18n/en/common.ts', 'Copied', 'Copied!');
  assert.equal(run.status, 1, run.stderr);
  assert.match(run.stderr, /en\.rs is behind src\/i18n: run node native\/tools\/convert-words\.ts/);
});

test('--check fails when a word only one system shows changes', options, (t) => {
  const run = checkAfter(t, 'src/i18n/fr/settings.ts', "'C:\\\\Users\\\\toi\\\\code'", "'C:\\\\Users\\\\toi\\\\autre'");
  assert.equal(run.status, 1, run.stderr);
  assert.match(run.stderr, /fr\.rs is behind/);
});

test('refuses what it cannot turn into Rust, with the file and the line', options, (t) => {
  const run = checkAfter(t, 'src/i18n/fr/common.ts', '(seconds: number) => `${seconds}s`', '(seconds: number) => new Date(seconds).toISOString()');
  assert.equal(run.status, 1);
  assert.match(run.stderr, /src\/i18n\/fr\/common\.ts:\d+: not translated/);
});

test('a brace written in a sentence stays a brace', options, (t) => {
  const copy = changed(t, 'src/i18n/fr/common.ts', '`depuis ${duration}`', '`{a} depuis ${duration}`');
  const run = script(copy);
  assert.equal(run.status, 0, run.stderr);
  assert.ok(readFileSync(path.join(copy, 'native/core/src/words/fr.rs'), 'utf8').includes('format!("{{a}} depuis {duration}")'));
});

test('refuses a value that is neither words, a list nor a function', options, (t) => {
  const run = checkAfter(t, 'src/i18n/fr/common.ts', "copied: 'Copié',", 'copied: 3,');
  assert.equal(run.status, 1);
  assert.match(run.stderr, /src\/i18n\/fr\/common\.ts:\d+: copied is a number/);
});
