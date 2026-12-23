// biome-ignore-all lint/suspicious/noTemplateCurlyInString: titles written as templates are what is read here
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { carried, compare, titlesOf } from './tests-carried.ts';

const SCRIPT = fileURLToPath(new URL('tests-carried.ts', import.meta.url));

/** A test file holding these lines; the calls are put together here so that this file's own titles stay real ones. */
const source = (...lines: string[]) => lines.join('\n');
const it = 'it';

test('reads the titles of a test file, whatever quotes them', () => {
  const read = titlesOf(source(
    "describe('the group', () => {",
    `  ${it}('refuses a wrong host', () => {});`,
    `  ${it}("keeps the user's name", async () => {});`,
    `  ${it}('doesn\\'t lose it', { skip: true }, () => {});`,
    `  test.skip(\`waits for \${name} to end\`, () => {});`,
    `  await t.test(`,
    `    'on the next line', () => {});`,
    `  // ${it}('commented out', () => {});`,
    '});',
  ));
  assert.deepEqual(read.titles, ['refuses a wrong host', "keeps the user's name", "doesn't lose it", 'waits for ${name} to end', 'on the next line']);
  assert.deepEqual(read.unread, []);
});

test('says which title it cannot read instead of passing over it', () => {
  assert.deepEqual(titlesOf(source('for (const name of names) {', `  ${it}(name, () => {});`, '}')).unread, [2]);
});

test('a title is carried by the doc comment of a Rust test only', () => {
  const rust = source(
    '/// plain test',
    '#[test]',
    'fn a() {}',
    '/// async test',
    '/// second title of the same test',
    '#[cfg(unix)]',
    '#[tokio::test(start_paused = true)]',
    'async fn b() {}',
    '    /// inside a module',
    '    #[test]',
    '    fn c() {}',
    '/// documents a function, not a test',
    'fn d() {}',
    '#[test]',
    'fn e() { let title = "only in a string"; }',
    '// not carried: needs a browser',
    '// because: the page is not served by this crate',
    '// not carried: gives no reason',
    'mod f {}',
  );
  assert.deepEqual(carried(rust).titles, ['plain test', 'async test', 'second title of the same test', 'inside a module']);
  assert.deepEqual([...carried(rust).excused], [['needs a browser', 'the page is not served by this crate']]);
});

test('names the titles found in no Rust test, one for each test that bears it', () => {
  const found = compare(['carried', 'twice', 'twice', 'not there', 'needs a browser', 'masks ${kind} keys'], [
    '/// carried\n#[test]\nfn a() {}\n/// twice\n#[test]\nfn b() {}\n/// masks ${kind} keys\n#[test]\nfn c() {}',
    '// not carried: needs a browser\n// because: no page here',
  ]);
  assert.deepEqual(found.missing, ['twice', 'not there']);
  assert.deepEqual(found.excused, [['needs a browser', 'no page here']]);
});

test('a title made of a template is carried by any of the titles it can give', () => {
  const rust = '/// rejects "//" without throwing\n#[test]\nfn a() {}';
  assert.deepEqual(compare(['rejects ${JSON.stringify(target)} without throwing', 'keeps ${name} (${kind})'], [rust]).missing, ['keeps ${name} (${kind})']);
  // the part a case adds to the title may be empty
  assert.deepEqual(compare(["keeps the words${refused ? ', and passes them on' : ''}"], ['/// keeps the words\n#[test]\nfn a() {}']).missing, []);
  // a title that is nothing but a template would be carried by anything: only by itself
  assert.deepEqual(compare(['${name}'], [rust]).missing, ['${name}']);
});

test('spaces around a title do not count, since rustfmt strips them from a doc comment', () => {
  const titles = titlesOf(source(`${it}('keeps a preset, ', () => {});`, `${it}(' needs a browser ', () => {});`)).titles;
  const found = compare(titles, ['/// keeps a preset,\n#[test]\nfn a() {}\n// not carried: needs a browser \n// because: no page here']);
  assert.deepEqual(found.missing, []);
  assert.deepEqual(found.excused, [['needs a browser', 'no page here']]);
});

test('an attribute written over several lines keeps the doc comment above it', () => {
  const rust = source(
    '/// slow one',
    '#[tokio::test(',
    '    start_paused = true',
    ')]',
    'async fn a() {}',
    '/// not on every system',
    '#[cfg(any(',
    '    target_os = "linux",',
    '))]',
    '#[test] // a note',
    'fn b() {}',
    '/// only a list in a function',
    'const C: [u8; 1] = [0];',
    '#[test]',
    'fn d() {}',
  );
  assert.deepEqual(carried(rust).titles, ['slow one', 'not on every system']);
});

/** Runs the script on these files and gives its exit code and everything it said. */
function run(...args: string[]): { code: number; said: string } {
  try {
    return { code: 0, said: execFileSync(process.execPath, [SCRIPT, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }) };
  } catch (error) {
    const failed = error as { status: number; stdout: string; stderr: string };
    return { code: failed.status, said: failed.stdout + failed.stderr };
  }
}

test('the command fails on a title that is in no Rust test, and on a file that holds no test', (t) => {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'tests-carried-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const file = path.join(folder, 'made-up.test.ts');
  writeFileSync(file, `${it}('a title no Rust test will ever bear 7c1f', () => {});\n`);
  const missing = run(file);
  assert.equal(missing.code, 1);
  assert.match(missing.said, /a title no Rust test will ever bear 7c1f/);

  const empty = path.join(folder, 'empty.test.ts');
  writeFileSync(empty, '// nothing\n');
  assert.equal(run(empty).code, 1);
  assert.equal(run().code, 2);
  assert.equal(run(path.join(folder, 'absent.test.ts')).code, 2);
});
