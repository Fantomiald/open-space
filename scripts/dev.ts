// npm run dev: the server (built and started again when its sources change) and Vite (hot reload) side by side.
import { spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { develop } from './server.ts';

const server = develop();
const vite = spawn(process.execPath, [fileURLToPath(new URL('../node_modules/vite/bin/vite.js', import.meta.url))], { stdio: 'inherit' });
/** both ended, the server given the time to save its sessions */
const stop = async () => {
  vite.kill('SIGINT');
  await server.stop();
  process.exit();
};
for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP'] as const) process.on(signal, stop);
vite.on('exit', (code) => {
  if (!code) return;
  process.exitCode = code;
  void stop();
});
