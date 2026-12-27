// The server of a computer of the lab, run as the container's own program: it ends as the server ends, and asks it to
// end when the container is stopped, so that it saves its sessions.
import { spawn } from 'node:child_process';

export function serve() {
  const server = spawn('/usr/local/bin/snowkite-server', { stdio: 'inherit' });
  for (const signal of ['SIGINT', 'SIGTERM'] as const) process.on(signal, () => server.kill(signal));
  server.on('error', (error) => { console.error(error.message); process.exit(1); });
  server.on('exit', (code) => process.exit(code ?? 1));
}
