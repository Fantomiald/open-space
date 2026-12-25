import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ahead } from './ahead.ts';

const ROOT = fileURLToPath(new URL('../../', import.meta.url));
/** Where the script reads the words from: main's while native/main-ahead.txt names a commit. */
const PAGE = path.relative(ROOT, ahead(ROOT));
const READ = ['package.json', 'shared/i18n.ts', 'src/lib/platform.ts', 'src/i18n'];
const NEEDED = [...new Set([...READ, ...READ.map((name) => path.join(PAGE, name)), 'native/main-ahead.txt', 'native/rustfmt.toml', 'native/tools/ahead.ts', 'native/tools/convert-words.ts', 'native/core/src/words'])];
/** A file of the words the script takes from main. */
const main = (file: string) => path.join(PAGE, file);

/** As scripts/native.ts: ATRIUM_NATIVE=skip leaves the window out, and so does a computer without Rust, except under CI. */
const missing = () => process.env.ATRIUM_NATIVE === 'skip' || (!process.env.CI && spawnSync(process.env.RUSTFMT || 'rustfmt', ['--version']).error !== undefined);
const options = { skip: missing() && 'the native window is left out, or Rust is not installed' };

const script = (root: string, ...args: string[]) => spawnSync(process.execPath, [path.join(root, 'native/tools/convert-words.ts'), ...args], { encoding: 'utf8' });
const check = (root: string) => script(root, '--check');

/** A copy of what the script reads, with one thing changed in it. */
function changed(t: { after: (fn: () => void) => void }, file: string, from: string, to: string) {
  const copy = mkdtempSync(path.join(os.tmpdir(), 'words-'));
  t.after(() => rmSync(copy, { recursive: true, force: true }));
  for (const name of NEEDED) if (existsSync(path.join(ROOT, name))) cpSync(path.join(ROOT, name), path.join(copy, name), { recursive: true });
  // the copy is no repository: it has the folder ahead.ts wrote, with the commit it was written from
  if (PAGE) cpSync(path.join(ROOT, PAGE, '.ahead-commit'), path.join(copy, PAGE, '.ahead-commit'));
  symlinkSync(path.join(ROOT, 'node_modules'), path.join(copy, 'node_modules'), 'junction');
  if (PAGE) symlinkSync(path.join(ROOT, 'node_modules'), path.join(copy, PAGE, 'node_modules'), 'junction');
  const text = readFileSync(path.join(copy, file), 'utf8');
  assert.ok(text.includes(from), `${from} is no longer in ${file}: pick another word`);
  writeFileSync(path.join(copy, file), text.replace(from, to));
  return copy;
}

const checkAfter = (...change: Parameters<typeof changed>) => check(changed(...change));

test('--check passes on the words as they are, and prints those kept for screens not carried over', options, () => {
  const run = check(ROOT);
  assert.equal(run.status, 0, run.stderr);
  if (PAGE) assert.match(run.stdout, /kept for screens not carried over yet \(\d+\):\n {2}[\w.]+\n/);
});

test('--check fails when one word of main changes', options, (t) => {
  const run = checkAfter(t, main('src/i18n/en/common.ts'), 'Copied', 'Copied!');
  assert.equal(run.status, 1, run.stderr);
  assert.match(run.stderr, /en\.rs is behind src\/i18n: run node native\/tools\/convert-words\.ts/);
});

test('--check fails when a word only one system shows changes', options, (t) => {
  const run = checkAfter(t, main('src/i18n/fr/settings.ts'), "'C:\\\\Users\\\\toi\\\\code'", "'C:\\\\Users\\\\toi\\\\autre'");
  assert.equal(run.status, 1, run.stderr);
  assert.match(run.stderr, /fr\.rs is behind/);
});

test('a word main took away is read from the page of this branch while a screen uses it', options, (t) => {
  if (!PAGE) return t.skip('nothing is ahead');
  const run = checkAfter(t, 'src/i18n/en/mods.ts', "back: '", "back: 'Way ");
  assert.equal(run.status, 1, run.stderr);
  assert.match(run.stderr, /en\.rs is behind/);
});

test('refuses to keep a word main has', options, (t) => {
  if (!PAGE) return t.skip('nothing is ahead');
  const run = checkAfter(t, main('src/i18n/fr/focus.ts'), 'export const focus = {', "export const focus = {\n  panelOpen: 'x',");
  assert.equal(run.status, 1);
  assert.match(run.stderr, /focus\.panelOpen is main's: take it off KEPT/);
});

test('refuses what it cannot turn into Rust, with the file and the line', options, (t) => {
  const run = checkAfter(t, main('src/i18n/fr/common.ts'), '(seconds: number) => `${seconds}s`', '(seconds: number) => new Date(seconds).toISOString()');
  assert.equal(run.status, 1);
  assert.match(run.stderr, /src\/i18n\/fr\/common\.ts:\d+: not translated/);
});

test('a brace written in a sentence stays a brace', options, (t) => {
  const copy = changed(t, main('src/i18n/fr/common.ts'), '`depuis ${duration}`', '`{a} depuis ${duration}`');
  const run = script(copy);
  assert.equal(run.status, 0, run.stderr);
  assert.ok(readFileSync(path.join(copy, 'native/core/src/words/fr.rs'), 'utf8').includes('format!("{{a}} depuis {duration}")'));
});

test('refuses a value that is neither words, a list nor a function', options, (t) => {
  const run = checkAfter(t, main('src/i18n/fr/common.ts'), "copied: 'Copié',", 'copied: 3,');
  assert.equal(run.status, 1);
  assert.match(run.stderr, /src\/i18n\/fr\/common\.ts:\d+: copied is a number/);
});
