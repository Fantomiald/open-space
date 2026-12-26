// Made up changes for the first conversation of the throwaway server: a small repository with files its session wrote,
// for the diff (`--part diff`). With `everyKind`, also those that have no lines to show.
import { execFileSync } from 'node:child_process';
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';

const billing = (price: string, vat: number) => [
  'export interface Item {', '  price: number;', '  quantity: number;', '}', '',
  'export function total(items: Item[]) {', '  let sum = 0;', '  for (const item of items) {', `    ${price}`, '  }', '  return sum;', '}', '',
  ...Array.from({ length: 30 }, (_, i) => `export const step${i} = (amount: number) => amount + ${i};`),
  '', `export const VAT = ${vat};`, '',
].join('\n');

const RETRY = `/** How long to wait before the next try, in milliseconds. */
export const delay = (attempt: number) => Math.min(30_000, 1_000 * 2 ** attempt);

export const WHY = 'A call that fails is tried again after a longer wait each time, so that a server which is struggling is not hit harder by everyone at once when it comes back.';
`;

export function seedChanges(root: string, cwd: string, session: string, everyKind: boolean) {
  const repository = path.join(cwd, 'shop');
  mkdirSync(repository, { recursive: true });
  // git from the PATH: Windows has none in /usr/bin, and needs SystemRoot to run. Git for Windows reads /dev/null as such.
  const env = { PATH: process.env.PATH, SystemRoot: process.env.SystemRoot, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null' };
  // eslint-disable-next-line sonarjs/no-os-command-from-path -- installed where its user chose
  const git = (...args: string[]) => execFileSync('git', ['-c', 'user.name=Sample', '-c', 'user.email=sample@example.com', ...args], { cwd: repository, env, stdio: 'pipe' });
  const written: string[] = [];
  const write = (file: string, content: string | Uint8Array) => {
    writeFileSync(path.resolve(repository, file), content);
    written.push(path.resolve(repository, file));
  };
  const table = (word: string) => Array.from({ length: 5000 }, (_, i) => `INSERT INTO lines VALUES (${i}, '${word} ${i}');\n`).join('');

  git('init', '-q');
  writeFileSync(path.join(repository, 'billing.ts'), billing('sum += item.price;', 0.19));
  writeFileSync(path.join(repository, 'legacy.ts'), 'export function oldTotal(prices: number[]) {\n  return prices.reduce((a, b) => a + b, 0);\n}\n');
  if (everyKind) {
    writeFileSync(path.join(repository, 'logo.png'), new Uint8Array([137, 80, 78, 71, 0, 1]));
    writeFileSync(path.join(repository, 'seed.sql'), table('before'));
  }
  git('add', '-A');
  git('commit', '-qm', 'Start');

  if (everyKind) {
    write('logo.png', new Uint8Array([137, 80, 78, 71, 0, 2]));
    write('seed.sql', table('after'));
    write('../notes.txt', 'Outside any repository.\n');
  }
  write('retry.ts', RETRY);
  rmSync(path.join(repository, 'legacy.ts'));
  written.push(path.join(repository, 'legacy.ts'));
  write('billing.ts', billing('sum += item.price * item.quantity;', 0.2));

  // what Claude Code writes of each call: where the server finds the files a session wrote
  // in the folder Claude Code names after the project's path, every character but letters and digits as "-"
  const transcripts = path.join(root, 'home', '.claude', 'projects', cwd.replace(/[^a-zA-Z0-9]/g, '-'));
  mkdirSync(transcripts, { recursive: true });
  const calls = written.map((file) => JSON.stringify({ type: 'assistant', message: { content: [{ type: 'tool_use', name: 'Edit', input: { file_path: file } }] } }));
  writeFileSync(path.join(transcripts, `${session}.jsonl`), `${calls.join('\n')}\n`);
}
