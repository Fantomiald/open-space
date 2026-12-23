// A folder under the temporary one and the programs started for it: nothing of either stays, however the run ends.
import { type ChildProcess, spawn, type SpawnOptions, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { signalTree } from '../../server/process-tree.ts';

// long enough for the server's own shutdown, which gives up after 10 s
const STOP_MS = 12_000;

const inside = (folder: string, parent: string) => {
  const relative = path.relative(parent, folder);
  return relative !== '' && relative !== '..' && !relative.startsWith(`..${path.sep}`) && !path.isAbsolute(relative);
};

/** Throws unless `folder` is under the temporary folder, and that one does not hold the home folder (TMPDIR set wide). */
export function assertUnderTemporary(folder: string, temporary: string, home: string) {
  const wide = !path.isAbsolute(temporary) || temporary === home || inside(home, temporary);
  if (wide || !inside(path.resolve(folder), temporary)) throw new Error(`refused: ${folder} would not be under the temporary folder (${temporary})`);
}

export function throwaway() {
  const root = mkdtempSync(path.join(os.tmpdir(), 'atrium-bench-'));
  const running = new Set<ChildProcess>();
  let removing: Promise<void> | undefined;
  let interrupted = false;
  const erase = () => rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  // the last resort, for an error nobody caught: nothing can be awaited here
  process.on('exit', () => {
    for (const child of running) {
      // Windows: waited for, since what Node starts is killed as it ends, a taskkill still at work included
      if (process.platform === 'win32') spawnSync(path.join(process.env.SystemRoot ?? String.raw`C:\Windows`, 'System32', 'taskkill.exe'), ['/pid', String(child.pid), '/T', '/F'], { windowsHide: true });
      else signalTree(child.pid, 'SIGKILL');
    }
    erase();
  });

  async function stop(child: ChildProcess, signal: NodeJS.Signals = 'SIGTERM') {
    if (child.exitCode !== null || child.signalCode !== null) return;
    const gone = once(child, 'exit');
    signalTree(child.pid, signal);
    const insist = setTimeout(() => signalTree(child.pid, 'SIGKILL'), STOP_MS);
    await gone;
    clearTimeout(insist);
  }

  function remove() {
    removing ??= Promise.all([...running].map((child) => stop(child))).then(erase);
    return removing;
  }

  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) {
    process.on(signal, () => {
      interrupted = true;
      void remove().finally(() => process.exit(130));
    });
  }

  return {
    root,
    remove,
    /** Stops one of them with `signal`, by force if it does not end. */
    stop,
    interrupted: () => interrupted,
    /** Starts a program in a process group of its own: Ctrl+C reaches the bench only, which then stops them in order. */
    run(command: string, args: string[], options: SpawnOptions = {}) {
      if (removing) throw new Error('stopping');
      const child = spawn(command, args, { stdio: 'ignore', ...options, detached: true });
      running.add(child);
      child.once('exit', () => {
        // what it started and left behind
        signalTree(child.pid, 'SIGKILL');
        running.delete(child);
      });
      return child;
    },
  };
}

export type Throwaway = ReturnType<typeof throwaway>;
