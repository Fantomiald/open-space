// The React screen: a headless Chrome on the built page, opened as scripts/bench/screen.ts opens it but on one conversation,
// with the same recorders, plus the 5 ms beat of the native window.
import type { ChildProcess } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, readFileSync, rmSync } from 'node:fs';
import path from 'node:path';
import { WebSocket } from 'ws';
import { type Chrome, openChrome, sleep, until } from '../../../scripts/bench/chrome.ts';
import type { Seeded } from '../../../scripts/bench/seed.ts';
import type { Throwaway } from '../../../scripts/bench/throwaway.ts';
import { beatsOf, type Screen, spread, stop } from './sample.ts';

/** Runs in the page before it does. */
function setup(data: Seeded) {
  const layout = JSON.stringify({ columns: [[data.open[0]]], selectedId: data.open[0] });
  return `
  if (!localStorage.getItem('poste:layout')) {
    localStorage.setItem('poste:layout', ${JSON.stringify(layout)});
    localStorage.setItem('poste:onboarded-2', 'true');
    localStorage.setItem('poste:sound', 'false');
    // the news of the version would open over the page
    localStorage.setItem('poste:whats-new', '"999.0.0"');
  }
  // openChrome's own, for a page opened without it
  window.__painted ??= () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => { const channel = new MessageChannel(); channel.port1.onmessage = () => done(); channel.port2.postMessage(0); })));
  window.__beats = [];
  let beat = performance.now();
  setInterval(() => { const now = performance.now(); window.__beats.push(now - beat); beat = now; }, 5);
  // the conversation is drawn at the last frame that changed it, once it stayed still for 0.3 s (as the native window says it)
  let still;
  new MutationObserver((records, watch) => {
    const detail = document.querySelector('.cp-detail');
    if (!detail?.querySelector('.cp-feed .cp-prose') || !records.some((record) => detail.contains(record.target) || record.target.contains(detail))) return;
    window.__painted().then(() => {
      const painted = performance.timeOrigin + performance.now();
      clearTimeout(still);
      still = setTimeout(() => { window.__drawn = painted; watch.disconnect(); }, 300);
    });
  }).observe(document, { subtree: true, childList: true, characterData: true });`;
}

/** The times of the `sent` keys, once the page has painted every one of them: one left out would flatter the figures. */
export async function keyTimes(chrome: Pick<Chrome, 'evaluate'>, sent: number, seconds = 60) {
  await until(`every one of the ${sent} keys to be painted`, seconds, async () => await chrome.evaluate<number>('window.__keys.length') >= sent);
  return chrome.evaluate<number[]>('window.__keys.splice(0)');
}

const portFileOf = (here: Throwaway) => path.join(here.root, 'chrome', 'DevToolsActivePort');

export async function openReact(here: Throwaway, pair: string, data: Seeded) {
  const portFile = portFileOf(here);
  // the one of the launch before would be read as this one's
  rmSync(portFile, { force: true });
  let program: ChildProcess | undefined;
  const launched = Date.now();
  const chrome = await openChrome({ ...here, run: (...args) => (program = here.run(...args)) }, setup(data));
  await chrome.page('Page.navigate', { url: pair });
  const drawnAt = await until('the conversation to be drawn', 90, () => chrome.evaluate<number | undefined>('window.__drawn').catch(() => undefined));

  const about = await chrome.evaluate<Record<string, unknown>>(`(() => {
    const wide = (selector) => Math.round(document.querySelector(selector).getBoundingClientRect().width);
    return { width: innerWidth, height: innerHeight, scale: devicePixelRatio, listWidth: wide('.cp-list'), conversationWidth: wide('.cp-detail'), textWidth: wide('.cp-feed .cp-prose'), elements: document.querySelectorAll('*').length };
  })()`);

  const field = `document.getElementById('composer-field-${data.open[0]}')`;
  const length = () => chrome.evaluate<number>(`${field}.value.length`);
  const layouts = async () => {
    const { metrics } = await chrome.page<{ metrics: { name: string; value: number }[] }>('Performance.getMetrics');
    return metrics.find((metric) => metric.name === 'LayoutCount')!.value;
  };
  let sent = 0;
  let had: number | undefined;
  let laidOut = await layouts();

  const screen: Screen & { rendererMB(): Promise<number> } = {
    pid: program!.pid!,
    // openChrome looks for Chrome every 100 ms: the start figures are taken by reactStarts
    startedMs: Math.round(drawnAt - launched),
    about: { ...about, chrome: chrome.version },
    async press(key) {
      if (had === undefined) {
        // a dialog over the page would leave the keys going nowhere, and the figures looking fine
        if (!await chrome.evaluate(`window.__keys = []; ${field}.focus(); document.activeElement === ${field}`)) throw new Error('the message field does not take the focus: something covers the page');
        had = await length();
      }
      sent++;
      await chrome.page('Input.dispatchKeyEvent', { type: 'keyDown', key, text: key, unmodifiedText: key });
      await chrome.page('Input.dispatchKeyEvent', { type: 'keyUp', key });
    },
    async keys() {
      const times = await keyTimes(chrome, sent);
      const now = await length();
      if (now !== had! + sent) throw new Error('the keys did not reach the message field');
      had = now;
      sent = 0;
      return { ...spread(times) };
    },
    async pauses() {
      const { tasks, beats } = await chrome.evaluate<{ tasks: number[]; beats: number[] }>('({ tasks: window.__long.splice(0), beats: window.__beats.splice(0) })');
      const before = laidOut;
      laidOut = await layouts();
      // Chrome's own long tasks, as scripts/bench/screen.ts reports them
      const longTasks = { longestMs: Math.round(Math.max(0, ...tasks)), over50: tasks.length, over200: tasks.filter((ms) => ms > 200).length };
      return { ...beatsOf(beats), draws: laidOut - before, longTasks };
    },
    async rendererMB() {
      return (await chrome.memory()).rendererMB;
    },
    close: () => stop(program!),
  };
  return screen;
}

/** `check` every 2 ms until it says something: until() of scripts/bench looks every 100 ms. */
async function soon<T>(what: string, check: () => T | Promise<T>) {
  const end = Date.now() + 30_000;
  for (;;) {
    const found = await check();
    if (found) return found as Exclude<T, false | null | undefined | ''>;
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await sleep(2);
  }
}

/**
 * A connection to the debugging port, enough to open a page and ask it one thing. A call Chrome refuses answers with
 * nothing; one it can no longer answer fails.
 */
export async function devtools(url: string) {
  const socket = new WebSocket(url, { perMessageDeflate: false });
  await once(socket, 'open');
  const waiting = new Map<number, { answer: (result: unknown) => void; fail: (error: Error) => void }>();
  const closed = () => new Error('Chrome closed');
  socket.on('message', (data) => {
    const reply = JSON.parse(String(data)) as { id?: number; result?: unknown };
    waiting.get(reply.id ?? 0)?.answer(reply.result);
  });
  socket.on('error', () => { /* the close that follows says it */ });
  socket.on('close', () => {
    for (const call of waiting.values()) call.fail(closed());
  });
  let last = 0;
  return <T>(method: string, params: object = {}) => new Promise<T | undefined>((resolve, reject) => {
    if (socket.readyState !== WebSocket.OPEN) {
      reject(closed());
      return;
    }
    waiting.set(++last, { answer: resolve as (result: unknown) => void, fail: reject });
    socket.send(JSON.stringify({ id: last, method, params }));
  });
}

async function startOnce(here: Throwaway, launch: Parameters<Throwaway['run']>, pair: string, data: Seeded) {
  const portFile = portFileOf(here);
  rmSync(portFile, { force: true });
  const launched = Date.now();
  const program = here.run(...launch);
  try {
    const port = await soon('Chrome to start', () => {
      const lines = existsSync(portFile) ? readFileSync(portFile, 'utf8').split('\n').filter(Boolean) : [];
      return lines.length > 1 && lines[0];
    });
    const page = await soon('the page of Chrome', async () => {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json() as { type: string; webSocketDebuggerUrl: string }[];
      return targets.find((target) => target.type === 'page');
    });
    const call = await devtools(page.webSocketDebuggerUrl);
    await call('Page.enable');
    await call('Page.addScriptToEvaluateOnNewDocument', { source: setup(data) });
    await call('Page.navigate', { url: pair });
    const drawnAt = await soon('the conversation to be drawn', async () => (await call<{ result: { value?: number } }>('Runtime.evaluate', { expression: 'window.__drawn', returnByValue: true }))?.result.value);
    return Math.round(drawnAt - launched);
  } finally {
    await stop(program);
  }
}

/**
 * From launching Chrome to the conversation drawn, `count` times. openChrome would add the time it takes to notice Chrome
 * and to set up its own recorders: Chrome is launched here with its arguments and asked every few ms.
 */
export async function reactStarts(here: Throwaway, pair: string, data: Seeded, count: number) {
  let launch: Parameters<Throwaway['run']> | undefined;
  // a first launch, not counted, fills the profile and the caches, and says how Chrome is launched
  const first = await openReact({ ...here, run: (...args) => {
    launch = args;
    return here.run(...args);
  } }, pair, data);
  await first.close();
  const times: number[] = [];
  for (let i = 0; i < count; i++) times.push(await startOnce(here, launch!, pair, data));
  return times;
}
