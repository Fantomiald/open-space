// The files a session changed with a command (sed, a script, git mv) rather than an editing tool: nothing names them, so
// a file git says changed is the session's when it was last touched while one of its commands ran in that repository.
// What another session wrote itself, or could have written at the same moment, is left out.
import { stat } from 'node:fs/promises';
import path from 'node:path';
import { parseStatus, runGit } from './git.ts';
import type { ShellRun } from './shell-runs.ts';

const SLACK_MS = 250;
const LOOKED_AT = 2000;

/** When a file last changed; a deleted one: when its folder did. */
async function touchedAt(file: string, root: string): Promise<number[]> {
  for (let at = file; at.length >= root.length; at = path.dirname(at)) {
    const found = await stat(at).catch(() => null);
    if (found) return [found.mtimeMs, found.ctimeMs];
  }
  return [];
}

const during = (runs: readonly ShellRun[], times: readonly number[]) => runs.some((run) => times.some((time) => time >= run.from - SLACK_MS && time <= run.to + SLACK_MS));

/** The files of `root` not committed that the commands `mine` changed, without those the commands of others (`theirs`) may have. */
export async function shellWrites(root: string, mine: readonly ShellRun[], theirs: readonly ShellRun[]): Promise<string[]> {
  if (!mine.length) return [];
  const status = await runGit(root, ['status', '--porcelain=v1', '-z', '--untracked-files=all', '--ignore-submodules=all']);
  if (status.code !== 0) return [];
  const files = parseStatus(status.stdout).slice(0, LOOKED_AT).map((entry) => path.join(root, entry.path));
  const kept = await Promise.all(files.map(async (file) => {
    const times = await touchedAt(file, root);
    return during(mine, times) && !during(theirs, times);
  }));
  return files.filter((_, index) => kept[index]);
}
