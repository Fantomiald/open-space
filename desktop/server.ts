// The server of the app: the program atrium-server (server-rs/), a child that talks one JSON message a line on its stdin
// and stdout (shared/app-port.ts). What it prints comes on stderr.
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import type { AppMessage, AppNews } from '../shared/app-port.ts';

export interface ServerHandlers {
  message(message: AppMessage): void;
  log(line: string): void;
  /** once: the program ended, or never started, and how */
  exit(why: string): void;
}

export interface ServerChild {
  readonly pid: number | undefined;
  post(news: AppNews): void;
  /** asks it to end: it saves its sessions first */
  stop(): void;
  kill(): void;
}

/** A server that does not end when asked is ended: past the 10 s it gives itself to stop. */
const STOP_WITHIN_MS = 15_000;

export function startServer(program: string, args: string[], { env, cwd }: { env: NodeJS.ProcessEnv; cwd: string }, handlers: ServerHandlers): ServerChild {
  const child = spawn(program, args, { cwd, env: { ...env, OPEN_SPACE_APP: 'stdio' }, stdio: 'pipe', windowsHide: true });
  let ended = false;
  const end = (why: string) => {
    if (ended) return;
    ended = true;
    handlers.exit(why);
  };
  // not 'close': a process the server started may outlive it with its pipes
  child.on('exit', (code, signal) => end(signal ?? `exit ${code}`));
  child.on('error', (error) => { if (child.pid === undefined) end(error.message); });
  // written to as it ends: what was for it is of no use any more
  child.stdin.on('error', () => {});
  createInterface({ input: child.stdout }).on('line', (line) => {
    let message: unknown;
    // a line that cannot be read may hold a secret: not a word of it
    try { message = JSON.parse(line); } catch { return; }
    if (typeof (message as AppMessage | null)?.t === 'string') handlers.message(message as AppMessage);
  });
  createInterface({ input: child.stderr }).on('line', (line) => handlers.log(line));

  const post = (news: AppNews) => { if (child.stdin.writable) child.stdin.write(`${JSON.stringify(news)}\n`); };
  return {
    pid: child.pid,
    post,
    stop: () => {
      if (ended) return;
      // Windows has no SIGTERM: kill() ends the program at once, before it closes its sessions
      if (process.platform === 'win32') post({ t: 'shutdown' });
      else child.kill();
      setTimeout(() => { if (!ended) child.kill('SIGKILL'); }, STOP_WITHIN_MS).unref();
    },
    kill: () => { child.kill('SIGKILL'); },
  };
}
