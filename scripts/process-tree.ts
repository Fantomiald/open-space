import { execFile } from 'node:child_process';
import path from 'node:path';

/** Unix process groups and Windows process trees need different termination APIs. */
export function signalTree(pid: number | undefined, signal: NodeJS.Signals) {
  if (pid === undefined) return;
  if (process.platform === 'win32') {
    execFile(path.join(process.env.SystemRoot ?? String.raw`C:\Windows`, 'System32', 'taskkill.exe'), ['/pid', String(pid), '/T', '/F'], { windowsHide: true }, () => {});
  } else {
    try { process.kill(-pid, signal); } catch { /* already gone */ }
  }
}
