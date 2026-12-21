import { readFileSync, realpathSync, statSync } from 'node:fs';
import path from 'node:path';
import type { CodeRepo } from '../shared/tag-rules.ts';
import { projectOf } from './worktrees.ts';

const real = (folder: string) => { try { return realpathSync(folder); } catch { return folder; } };

function gitFolderOf(root: string): string | null {
  const dotGit = path.join(root, '.git');
  try {
    if (statSync(dotGit).isDirectory()) return dotGit;
    const gitdir = /^gitdir:\s*(.+?)\s*$/m.exec(readFileSync(dotGit, 'utf8'))?.[1];
    return gitdir ? path.resolve(root, gitdir) : null;
  } catch {
    return null;
  }
}

export function branchAt(root: string): string | undefined {
  const folder = gitFolderOf(root);
  if (!folder) return undefined;
  try {
    return /^ref:\s*refs\/heads\/(.+?)\s*$/m.exec(readFileSync(path.join(folder, 'HEAD'), 'utf8'))?.[1];
  } catch {
    return undefined;
  }
}

export function codeRepoOf(file: string): CodeRepo | null {
  if (!path.isAbsolute(file)) return null;
  let top = path.dirname(real(path.resolve(file)));
  for (;;) {
    try {
      statSync(path.join(top, '.git'));
      const branch = branchAt(top);
      return { root: top, main: projectOf(top), ...(branch ? { branch } : {}) };
    } catch { /* not here */ }
    const up = path.dirname(top);
    if (up === top) return null;
    top = up;
  }
}
