import { readFileSync, realpathSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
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

const COMMAND_FOLDER = /(?:^|[;&|(\n])\s*(?:cd|git\s+-C)\s+(?:"([^"\n]+)"|'([^'\n]+)'|((?:\\.|[^\s;&|()<>"'\\])+))/g;

export function commandFolders(command: string, home: string = homedir()): string[] {
  const folders = [...command.matchAll(COMMAND_FOLDER)].map(([, double, single, bare]) => {
    if (single !== undefined) return single;
    const folder = (double ?? bare?.replace(/\\(.)/g, '$1') ?? '').replace(/^(?:\$HOME|\$\{HOME\})(?=\/|$)/, home);
    return double === undefined ? folder.replace(/^~(?=\/|$)/, home) : folder;
  });
  return [...new Set(folders.filter((folder) => path.isAbsolute(folder)))];
}

const isFolder = (target: string) => { try { return statSync(target).isDirectory(); } catch { return false; } };

/** The repository of a file, or of a folder itself (where an agent runs a command). */
export function codeRepoOf(file: string): CodeRepo | null {
  if (!path.isAbsolute(file)) return null;
  const target = real(path.resolve(file));
  return repoAround(isFolder(target) ? target : path.dirname(target));
}

export function codeRepoOfCommand(command: string): CodeRepo | null {
  for (const folder of commandFolders(command)) {
    const repo = repoAround(real(folder));
    if (repo) return repo;
  }
  return null;
}

function repoAround(folder: string): CodeRepo | null {
  let top = folder;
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
