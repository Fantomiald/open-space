// Keeps the computer awake while a session works, when no desktop app does it (npm start): macOS only, by its own
// caffeinate, which ends with this process. The display may still sleep, and closing the lid still puts it to sleep (server/lid.ts otherwise).
import { spawn } from 'node:child_process';

interface Running { kill: () => unknown; once: (event: 'exit' | 'error', told: () => void) => unknown }
type Starter = () => Running;
const caffeinate: Starter = () => spawn('/usr/bin/caffeinate', ['-i', '-w', String(process.pid)], { stdio: 'ignore' });

export class Awake {
  private readonly start: Starter | null;
  private child: Running | null = null;

  constructor(start: Starter | null = process.platform === 'darwin' ? caffeinate : null) { this.start = start; }

  keep(on: boolean) {
    if (!on) { this.child?.kill(); this.child = null; return; }
    if (this.child || !this.start) return;
    const child = this.start();
    this.child = child;
    const gone = () => { if (this.child === child) this.child = null; };
    child.once('exit', gone);
    child.once('error', gone);
  }
}
