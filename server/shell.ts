// A command the user runs with "!" in a session's field, like Claude Code's bash mode in the terminal: Open Space runs it
// itself, in the session's folder, with the user's shell and the environment Claude Code gets, without the model.
// Claude learns of it with the user's next message (see Session.shell), in the terminal's own format.
// The scripts of pipelines and triggers run here too (server/scripts.ts), with the options below.
import { spawn } from 'node:child_process';
import { setTimeout as delay } from 'node:timers/promises';
import { signalTree } from './process-tree.ts';

/** `stopped`: by the user (the signal) or out of time (`timedOut`). `output`: both streams in the order they came. */
export interface ShellResult { code: number | null; stdout: string; stderr: string; output: string; ms: number; timedOut: boolean; stopped: boolean }
/** What a script adds to a "!" command: text on stdin, its own time limit, more environment variables. */
export interface ShellOptions { input?: string; timeoutMs?: number; env?: Record<string, string> }
export type ShellRunner = (command: string, cwd: string, signal?: AbortSignal, options?: ShellOptions) => Promise<ShellResult>;

const TIMEOUT_MS = 120_000;
const KILL_DELAY_MS = 3000;
/** How long after the kill a script's pipes are still read, before they are closed. */
const CUT_DELAY_MS = 500;
/** Kept of each stream: the end, where the useful part of a long output usually is. */
const MAX_CHARS = 30_000;

const keepEnd = (text: string) => (text.length > MAX_CHARS ? `…${text.slice(-MAX_CHARS)}` : text);
const withoutLastBreak = (text: string) => text.replace(/\r?\n$/, '');

const groupAlive = (pid: number) => {
  try { process.kill(-pid, 0); return true; } catch { return false; }
};

/**
 * What is left of a stopped command's group once its output is closed (it was writing elsewhere) has until `deadline` to
 * end, then is killed.
 */
async function endGroup(pid: number | undefined, deadline: number) {
  if (pid === undefined) return;
  while (groupAlive(pid) && Date.now() < deadline) await delay(50);
  signalTree(pid, 'SIGKILL');
}

export function createShellRunner(environment: NodeJS.ProcessEnv): ShellRunner {
  return (command, cwd, signal, options) => new Promise((resolve) => {
    const started = Date.now();
    // its own process group, so a timeout stops what the command started too
    const windows = process.platform === 'win32';
    const file = windows ? environment.ComSpec || 'cmd.exe' : environment.SHELL || '/bin/sh';
    const args = windows ? ['/d', '/s', '/c', `"${command}"`] : ['-c', command];
    const input = options?.input;
    const env = options?.env ? { ...environment, ...options.env } : environment;
    const child = spawn(file, args, { cwd, env, stdio: [input === undefined ? 'ignore' : 'pipe', 'pipe', 'pipe'], detached: !windows, windowsHide: true, windowsVerbatimArguments: windows });
    // a command may end without reading what it is given (EPIPE): its exit code alone says how it went
    child.stdin?.on('error', () => {});
    child.stdin?.end(input);
    let stdout = '', stderr = '', output = '', timedOut = false, stopped = false, stoppedAt = 0;
    let killer: NodeJS.Timeout | undefined, cut: NodeJS.Timeout | undefined;
    const signalGroup = (name: NodeJS.Signals) => signalTree(child.pid, name);
    // a process that left the group survives the kill and would hold the pipes for as long as it lives: a script has to end
    const closePipes = () => {
      child.stdout?.destroy();
      child.stderr?.destroy();
    };
    // a command that ignores SIGTERM (a dev server, a watcher) is killed a moment later
    const kill = () => {
      signalGroup('SIGKILL');
      if (options) cut = setTimeout(closePipes, CUT_DELAY_MS);
    };
    const stop = () => {
      if (stopped) return;
      stopped = true;
      stoppedAt = Date.now();
      signalGroup('SIGTERM');
      killer = setTimeout(kill, KILL_DELAY_MS);
    };
    child.stdout?.setEncoding('utf8').on('data', (text: string) => {
      stdout = keepEnd(stdout + text);
      output = keepEnd(output + text);
    });
    child.stderr?.setEncoding('utf8').on('data', (text: string) => {
      stderr = keepEnd(stderr + text);
      output = keepEnd(output + text);
    });
    const timer = setTimeout(() => {
      if (stopped) return;
      timedOut = true;
      stop();
    }, options?.timeoutMs ?? TIMEOUT_MS);
    signal?.addEventListener('abort', stop, { once: true });
    const finish = async (code: number | null) => {
      clearTimeout(timer);
      clearTimeout(killer);
      clearTimeout(cut);
      signal?.removeEventListener('abort', stop);
      const ms = Date.now() - started;
      if (options && stopped && !windows) await endGroup(child.pid, stoppedAt + KILL_DELAY_MS);
      resolve({ code, stdout: withoutLastBreak(stdout), stderr: withoutLastBreak(stderr), output: withoutLastBreak(output), ms, timedOut, stopped });
    };
    child.on('close', (code) => finish(code));
    child.on('error', (error) => {
      stderr += String(error);
      output += String(error);
      finish(null);
    });
    if (signal?.aborted) stop();
  });
}
