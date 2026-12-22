// The headless Chrome of the bench, driven over its debugging port: the page, what it records, and its memory.
import { execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { WebSocket } from 'ws';
import { findChrome } from '../../server/browser.ts';
import type { Throwaway } from './throwaway.ts';

export const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Tries `check` until it says something, for `seconds` at most. */
export async function until<T>(what: string, seconds: number, check: () => T | Promise<T>): Promise<Exclude<T, false | null | undefined>> {
  const end = Date.now() + seconds * 1000;
  for (;;) {
    const found = await check();
    if (found) return found as Exclude<T, false | null | undefined>;
    if (Date.now() > end) throw new Error(`timed out after ${seconds} s: ${what}`);
    await sleep(100);
  }
}

interface Reply { id?: number; result?: unknown; error?: { message: string } }

async function connect(url: string) {
  const socket = new WebSocket(url, { perMessageDeflate: false, maxPayload: 256_000_000 });
  await once(socket, 'open');
  let last = 0;
  const calls = new Map<number, { resolve: (result: never) => void; reject: (error: Error) => void }>();
  socket.on('message', (data) => {
    const reply = JSON.parse(String(data)) as Reply;
    const call = calls.get(reply.id ?? 0);
    if (!call) return;
    calls.delete(reply.id!);
    if (reply.error) call.reject(new Error(reply.error.message));
    else call.resolve(reply.result as never);
  });
  socket.on('close', () => {
    for (const call of calls.values()) call.reject(new Error('the browser closed'));
    calls.clear();
  });
  return <T = unknown>(method: string, params: object = {}) => new Promise<T>((resolve, reject) => {
    calls.set(++last, { resolve, reject });
    socket.send(JSON.stringify({ id: last, method, params }));
  });
}

/** Records, inside the page, the long tasks and the time from each key press to the frame that shows it. */
const RECORDERS = `
  window.__long = [];
  new PerformanceObserver((list) => { for (const entry of list.getEntries()) window.__long.push(entry.duration); }).observe({ type: 'longtask', buffered: true });
  window.__painted = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => { const channel = new MessageChannel(); channel.port1.onmessage = () => done(); channel.port2.postMessage(0); })));
  window.__shown = (act) => { const from = performance.now(); act(); return window.__painted().then(() => performance.now() - from); };
  window.__keys = [];
  addEventListener('keydown', (event) => { const at = event.timeStamp; requestAnimationFrame(() => { const channel = new MessageChannel(); channel.port1.onmessage = () => window.__keys.push(performance.now() - at); channel.port2.postMessage(0); }); }, true);
`;

export async function openChrome(here: Throwaway, setup: string) {
  const binary = findChrome(process.env);
  if (!binary) throw new Error('no Chrome found: set OFFICE_CHROME to its path');
  const profile = path.join(here.root, 'chrome');
  here.run(binary, [
    '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--window-size=1728,1117', '--force-device-scale-factor=2',
    '--no-first-run', '--no-default-browser-check', '--mute-audio', '--disable-extensions', '--enable-precise-memory-info',
    // nothing of the user's keychain
    '--use-mock-keychain', '--password-store=basic', 'about:blank',
  ], { env: { ...process.env, TMPDIR: path.join(here.root, 'tmp') } });
  const portFile = path.join(profile, 'DevToolsActivePort');
  const [port, browserPath] = await until('Chrome to start', 30, () => {
    const lines = existsSync(portFile) ? readFileSync(portFile, 'utf8').split('\n').filter(Boolean) : [];
    return lines.length > 1 && lines;
  });
  const browser = await connect(`ws://127.0.0.1:${port}${browserPath}`);
  const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json() as { type: string; webSocketDebuggerUrl: string }[];
  const page = await connect(targets.find((target) => target.type === 'page')!.webSocketDebuggerUrl);
  for (const domain of ['Page', 'Runtime', 'HeapProfiler', 'Performance']) await page(`${domain}.enable`);
  await page('Page.addScriptToEvaluateOnNewDocument', { source: `${RECORDERS}\n${setup}` });

  async function evaluate<T = unknown>(expression: string): Promise<T> {
    const reply = await page<{ result: { value: T }; exceptionDetails?: { text: string; exception?: { description?: string } } }>('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.exception?.description ?? reply.exceptionDetails.text);
    return reply.result.value;
  }

  /** The resident memory of the page's process, in MB: what the system's monitor shows. */
  async function rendererMB() {
    const { processInfo } = await browser<{ processInfo: { type: string; id: number }[] }>('SystemInfo.getProcessInfo');
    const sizes = processInfo.filter((each) => each.type === 'renderer').map((each) => Number(execFileSync('/bin/ps', ['-o', 'rss=', '-p', String(each.id)], { encoding: 'utf8' })) / 1024);
    return Math.round(Math.max(...sizes));
  }

  return {
    page,
    evaluate,
    version: (await browser<{ product: string }>('Browser.getVersion')).product,
    async memory() {
      await page('HeapProfiler.collectGarbage');
      const { usedSize } = await page<{ usedSize: number }>('Runtime.getHeapUsage');
      const { nodes } = await page<{ nodes: number }>('Memory.getDOMCounters');
      return { rendererMB: await rendererMB(), heapMB: Math.round(usedSize / 1_048_576), domNodes: nodes };
    },
  };
}

export type Chrome = Awaited<ReturnType<typeof openChrome>>;
