// Whether the code of a folder changed since: its files' names, sizes and times, as one short text. What a build writes
// (libraries, products, Xcode's own notes) does not count, nor what is hidden.
import { createHash } from 'node:crypto';
import { readdir, stat } from 'node:fs/promises';
import path from 'node:path';

const MAX_FILES = 20_000;
const SKIPPED = new Set(['node_modules', 'Pods', 'DerivedData', 'build', 'dist', 'out', 'vendor', 'xcuserdata', 'xcshareddata']);

export async function sourceMark(folder: string): Promise<string> {
  const marks: string[] = [];
  let level = [folder], left = MAX_FILES;
  while (level.length && left > 0) {
    const next: string[] = [];
    for (const each of level) {
      const entries = (await readdir(each, { withFileTypes: true }).catch(() => [])).filter((entry) => !entry.name.startsWith('.') && !SKIPPED.has(entry.name) && !entry.name.endsWith('.log'));
      next.push(...entries.filter((entry) => entry.isDirectory()).map((entry) => path.join(each, entry.name)));
      const files = entries.filter((entry) => entry.isFile()).slice(0, left);
      left -= files.length;
      marks.push(...await Promise.all(files.map(async (entry) => {
        const file = path.join(each, entry.name);
        const { size, mtimeMs } = await stat(file).catch(() => ({ size: 0, mtimeMs: 0 }));
        return `${file}:${size}:${mtimeMs}`;
      })));
    }
    level = next;
  }
  return createHash('sha1').update(marks.sort().join('\n')).digest('hex');
}
