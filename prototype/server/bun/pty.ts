// node-pty's part that server/terminal.ts uses, on the pseudo-terminal Bun has of its own: node-pty 1.1.0 loads under
// Bun 1.5.0 but its reads fail at once (EAGAIN), so the shell stays silent. Not for Windows: not tried there.
import type { PtyModule } from '../../../server/terminal.ts';

// a background program may hold the terminal open after the shell: its exit does not wait for it longer than this
const DRAIN_MS = 200;

export const spawn: PtyModule['spawn'] = (file, args, { name, cols, rows, cwd, env }) => {
  const data: ((text: string) => void)[] = [], exit: ((event: { exitCode: number }) => void)[] = [];
  const decoder = new TextDecoder();
  const drained = Promise.withResolvers<void>();
  const child = Bun.spawn([file, ...args], {
    cwd,
    env: { ...env, TERM: env.TERM ?? name },
    terminal: {
      name, cols, rows,
      data: (_, bytes) => { const text = decoder.decode(bytes, { stream: true }); for (const listener of data) listener(text); },
      exit: () => drained.resolve(),
    },
  });
  const terminal = child.terminal!;
  void child.exited.then(async (exitCode) => {
    await Promise.race([drained.promise, Bun.sleep(DRAIN_MS)]);
    terminal.close();
    for (const listener of exit) listener({ exitCode });
  });
  return {
    pid: child.pid,
    onData: (listener) => data.push(listener),
    onExit: (listener) => exit.push(listener),
    write: (text) => { if (!terminal.closed) terminal.write(text); },
    resize: (width, height) => { if (!terminal.closed) terminal.resize(width, height); },
    kill: () => child.kill('SIGHUP'),
  };
};
