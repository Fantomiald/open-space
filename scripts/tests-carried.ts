// Which tests of the TypeScript server have not been carried over to the Rust one (server-rs/).
//
//   node scripts/tests-carried.ts server/once.test.ts server/config.test.ts
//
// A Rust test carries the title of the test it comes from in its doc comment, one title a line:
//
//   /// refuses a wrong host
//   #[test]
//   fn refuses_a_wrong_host() {}
//
// A test that cannot apply in Rust is excused, with its reason, anywhere in server-rs/:
//
//   // not carried: the exact title
//   // because: why
//
// Exit 0 when every title is carried or excused, 1 when one is missing or a file holds no test, 2 on a wrong call.
import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const RUST = fileURLToPath(new URL('../server-rs', import.meta.url));

/** A call of `it` or `test` (also `t.test`, `.skip`) at the start of a line, up to its first argument. */
const CALL = /^[ \t]*(?:await )?(?:t\.)?(?:it|test)(?:\.(?:skip|only|todo))?\(\s*/gm;
/** A quoted or template string at the start of the text: the quote, then what it holds. */
const STRING = /^(['"`])((?:\\.|(?!\1)[^\\])*)\1/;

/** The titles a test file gives, and the lines of the calls whose title is not written out. */
export function titlesOf(source: string): { titles: string[]; unread: number[] } {
  const titles: string[] = [];
  const unread: number[] = [];
  for (const call of source.matchAll(CALL)) {
    const string = STRING.exec(source.slice(call.index + call[0].length));
    // trimmed as a doc line is: rustfmt takes away the space a title may end with
    if (string) titles.push(string[2].replaceAll(/\\(.)/g, '$1').trim());
    else unread.push(source.slice(0, call.index).split('\n').length);
  }
  return { titles, unread };
}

/** How many more brackets a line opens than it closes. */
const opened = (line: string) => line.split('[').length - line.split(']').length;

/** What one Rust file carries: the titles above its tests, and the titles it excuses with their reasons. */
export function carried(rust: string): { titles: string[]; excused: Map<string, string> } {
  const titles: string[] = [];
  const excused = new Map<string, string>();
  // the doc comment and attributes read since the last line of code
  let doc: string[] = [];
  let isTest = false;
  let excusing = '';
  // brackets left open by an attribute written over several lines
  let open = 0;
  for (const raw of rust.split('\n')) {
    const line = raw.trim();
    if (open > 0) open += opened(line);
    else if (line.startsWith('///')) doc.push(line.slice(3).trim());
    else if (line.startsWith('#[')) {
      isTest ||= /^#\[(?:tokio::)?test\b/.test(line);
      open = opened(line);
    }
    else if (line.startsWith('// not carried:')) excusing = line.slice('// not carried:'.length).trim();
    else if (line.startsWith('// because:') && excusing) {
      excused.set(excusing, line.slice('// because:'.length).trim());
      excusing = '';
    } else if (line && !line.startsWith('//')) {
      if (isTest) titles.push(...doc);
      doc = [];
      isTest = false;
    }
  }
  return { titles, excused };
}

/** Whether a Rust title is this one; a title made of a template (`of ${kind}`) is any title it can give. */
function matches(title: string): (rust: string) => boolean {
  const parts = title.split(/\$\{[^}]*\}/);
  if (parts.length === 1 || !parts.join('')) return (rust) => rust === title;
  const literal = parts.map((part) => part.replaceAll(/[.*+?^${}()|[\]\\]/g, String.raw`\$&`));
  const pattern = new RegExp(`^${literal.join('.*')}$`);
  return (rust) => rust === title || pattern.test(rust);
}

/** The titles that no Rust source carries (a title borne by two tests needs two carriers), and those it excuses. */
export function compare(titles: string[], rust: string[]): { missing: string[]; excused: [string, string][] } {
  const found = rust.map(carried);
  const free = found.flatMap((each) => each.titles);
  const reasons = new Map(found.flatMap((each) => [...each.excused]));
  const missing: string[] = [];
  const excused: [string, string][] = [];
  // whole titles first: a template must not take the carrier that another title names
  for (const title of [...titles].sort((a, b) => Number(a.includes('${')) - Number(b.includes('${')))) {
    const at = free.findIndex(matches(title));
    const reason = reasons.get(title);
    if (at >= 0) free.splice(at, 1);
    else if (reason) excused.push([title, reason]);
    else missing.push(title);
  }
  return { missing, excused };
}

/** Every .rs file of a folder, build output left out. */
function rustSources(folder: string): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return entry.name === 'target' ? [] : rustSources(path);
    return entry.name.endsWith('.rs') ? [readFileSync(path, 'utf8')] : [];
  });
}

/** Says what is missing among the tests of these files; the exit code of the command. */
function report(files: string[]): number {
  if (!files.length) {
    console.error('node scripts/tests-carried.ts <file.test.ts> ...');
    return 2;
  }
  let titles: { file: string; read: ReturnType<typeof titlesOf> }[];
  try {
    titles = files.map((file) => ({ file, read: titlesOf(readFileSync(file, 'utf8')) }));
  } catch (error) {
    console.error((error as Error).message);
    return 2;
  }
  let failed = false;
  for (const { file, read } of titles) {
    for (const line of read.unread) console.warn(`${file}:${line}: title not written out, check this test by hand`);
    if (!read.titles.length) {
      console.error(`${file}: no test found in it`);
      failed = true;
    }
  }
  const all = titles.flatMap((each) => each.read.titles);
  const { missing, excused } = compare(all, rustSources(RUST));
  for (const [title, reason] of excused) console.log(`not carried: ${title} (${reason})`);
  for (const title of missing) console.log(`missing: ${title}`);
  console.log(`${all.length} tests, ${missing.length} missing, ${excused.length} not carried.`);
  return failed || missing.length ? 1 : 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = report(process.argv.slice(2));
