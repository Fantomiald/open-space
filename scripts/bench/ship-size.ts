// The bytes of what is downloaded and installed, the older server's side and this one's, into a result file.
//   node scripts/bench/ship-size.ts <out.json> <base|branch>:<what>=<path>[+<path>...] ...
import { lstatSync, readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

export function bytesOf(file: string): number {
  const stat = lstatSync(file);
  if (stat.isDirectory()) return readdirSync(file).reduce((sum, name) => sum + bytesOf(path.join(file, name)), 0);
  return stat.isFile() ? stat.size : 0;
}

if (import.meta.main) {
  const [out, ...wanted] = process.argv.slice(2);
  const sides: Record<string, Record<string, number>> = { base: {}, branch: {} };
  for (const each of wanted) {
    const [, side, what, files] = /^(base|branch):([^=]+)=(.+)$/.exec(each) ?? [];
    if (!files) throw new Error(`not <base|branch>:<what>=<path>: ${each}`);
    sides[side!]![what!] = files.split('+').reduce((sum, file) => sum + bytesOf(file), 0);
  }
  writeFileSync(out!, `${JSON.stringify({ measured: new Date().toISOString().slice(0, 10), ...sides }, null, 2)}\n`);
}
