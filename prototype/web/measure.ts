// The React page and the Rune page at a phone's size, one after the other, in a headless Chrome with touch, on the same
// made-up data: what a finger does, what a screen reader is told, what is downloaded and how long until the list shows
// on a slow network. Nothing opens on the screen. Run `npm run build` and prototype/web/build.sh first.
//
//   node prototype/web/measure.ts [folder for the results]
//
// It exits with 1 when something a user does failed. Builds in prototype/web/dist-size and dist-opt are measured too.
import { once } from 'node:events';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import type http from 'node:http';
import type net from 'node:net';
import path from 'node:path';
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';
import { openChrome, sleep, until } from '../../scripts/bench/chrome.ts';
import { seed } from '../../scripts/bench/seed.ts';
import { startServer } from '../../scripts/bench/server.ts';
import { throwaway } from '../../scripts/bench/throwaway.ts';
import { serve, upstreamOf } from './serve.ts';

const repo = path.join(import.meta.dirname, '..', '..');
const out = path.resolve(process.argv[2] ?? path.join(import.meta.dirname, 'results'));
const SESSION = 'Router work, part 1';
const COMPOSED = '日本';
/** Slow 4G, as Lighthouse sets it: 150 ms there and back, 1.6 Mbit/s down, 750 kbit/s up. */
const SLOW = { offline: false, latency: 150, downloadThroughput: 200_000, uploadThroughput: 93_750 };
const FAST = { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 };

const PAGES = {
  react: { folder: path.join(repo, 'dist'), row: '.cp-list__item', rowRole: 'button', back: 'Back to the sessions', box: /^Message/ },
  rune: { folder: path.join(import.meta.dirname, 'dist'), row: '[data-rune-a11y] [role=option]', rowRole: 'option', back: 'Sessions', box: /^Message$/ },
};
type Kind = keyof typeof PAGES;

interface Node { ignored?: boolean; role?: { value: string }; name?: { value?: string }; backendDOMNodeId?: number; properties?: { name: string; value: { value?: unknown } }[] }

const failures: string[] = [];
const results: Record<string, unknown> = {};
function check(what: string, ok: boolean) {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failures.push(what);
}

const here = throwaway();
mkdirSync(out, { recursive: true });
try {
  const data = seed(here.root, 200);
  const server = await startServer(here, repo, data);
  const { port: upstream, path: pairPath } = upstreamOf(server.pair);

  /** The server of a page's folder, which can be cut and put back on the same port. */
  async function front(folder: string, port = 0) {
    const listening: http.Server = serve({ folder, upstream, port });
    const sockets = new Set<net.Socket>();
    listening.on('connection', (socket) => sockets.add(socket));
    await once(listening, 'listening');
    const own = (listening.address() as net.AddressInfo).port;
    return {
      url: `http://127.0.0.1:${own}${pairPath}`,
      port: own,
      cut() {
        listening.close();
        for (const socket of sockets) socket.destroy();
      },
    };
  }

  const chrome = await openChrome(here, `
    localStorage.setItem('poste:onboarded-2', 'true');
    localStorage.setItem('poste:sound', 'false');
    localStorage.setItem('poste:whats-new', '"999.0.0"');`);
  const cdp = chrome.page;
  await cdp('Network.enable');
  await cdp('Accessibility.enable');
  await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 3, mobile: true });
  await cdp('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await cdp('Emulation.setFocusEmulationEnabled', { enabled: true });
  results.chrome = chrome.version;

  const nodes = async () => (await cdp<{ nodes: Node[] }>('Accessibility.getFullAXTree')).nodes.filter((node) => !node.ignored);
  const named = async (role: string, name: string | RegExp) =>
    (await nodes()).find((node) => node.role?.value === role && (typeof name === 'string' ? (node.name?.value ?? '').startsWith(name) : name.test(node.name?.value ?? '')));
  const seen = (role: string, name: string | RegExp, seconds = 20) => until(`a ${role} named ${String(name)}`, seconds, () => named(role, name));
  async function centre(node: Node) {
    const { model } = await cdp<{ model: { content: number[] } }>('DOM.getBoxModel', { backendNodeId: node.backendDOMNodeId });
    const [left, top, , , right, bottom] = model.content as [number, number, number, number, number, number];
    return { x: (left + right) / 2, y: (top + bottom) / 2 };
  }
  async function tap(node: Node) {
    await cdp('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [await centre(node)] });
    await cdp('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  }
  /** Where a row is once it stopped moving: a finger leaves a list gliding, and a tap on a gliding list only stops it. */
  async function still(role: string, name: string) {
    let last = Number.NaN;
    return until(`${name} to stop moving`, 10, async () => {
      await sleep(300);
      const node = await named(role, name);
      const y = node ? (await centre(node)).y : Number.NaN;
      const settled = Math.abs(y - last) < 1;
      last = y;
      return settled ? { node: node!, y } : null;
    });
  }
  /** Scrolls until the row is where a finger can reach it. */
  async function reach(role: string, name: string) {
    for (let tries = 0; tries < 6; tries++) {
      const found = await still(role, name);
      if (found.y > 200 && found.y < 600) return found.node;
      await swipe(Math.max(-300, Math.min(300, 400 - found.y)));
    }
    throw new Error(`${name} cannot be brought on the screen`);
  }
  /** A finger moved by `distance` pixels: down the screen when positive. */
  async function swipe(distance: number) {
    await cdp('Input.synthesizeScrollGesture', { x: 195, y: distance < 0 ? 650 : 250, yDistance: distance, speed: 900, gestureSourceType: 'touch', preventFling: true });
    await sleep(700);
  }
  async function enter() {
    await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' });
    await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
  }
  async function picture(name: string) {
    const { data: png } = await cdp<{ data: string }>('Page.captureScreenshot', { format: 'png' });
    writeFileSync(path.join(out, `${name}.png`), Buffer.from(png, 'base64'));
  }

  /** What a screen reader is told, one line a node, and how many of each role. */
  async function tree(name: string) {
    const skipped = new Set(['generic', 'none', 'InlineTextBox', 'StaticText', 'LineBreak']);
    const told = (await nodes()).filter((node) => !skipped.has(node.role?.value ?? ''));
    const lines = told.map((node) => {
      const level = node.properties?.find((property) => property.name === 'level')?.value.value;
      return [node.role?.value, typeof level === 'number' ? level : null, JSON.stringify(node.name?.value ?? '')].filter((part) => part !== null).join(' ');
    });
    writeFileSync(path.join(out, `${name}.txt`), `${lines.join('\n')}\n`);
    const roles: Record<string, number> = {};
    for (const node of told) roles[node.role!.value] = (roles[node.role!.value] ?? 0) + 1;
    return { roles, headings: told.filter((node) => node.role?.value === 'heading').map((node) => node.name?.value).slice(0, 8) };
  }

  const sizes = (folder: string, files: string[]) => files.map((file) => {
    const bytes = readFileSync(path.join(folder, file));
    return { file, raw: bytes.length, gzip: gzipSync(bytes, { level: 9 }).length, brotli: brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length };
  });
  const total = (files: ReturnType<typeof sizes>) => files.reduce((sum, file) => ({ raw: sum.raw + file.raw, gzip: sum.gzip + file.gzip, brotli: sum.brotli + file.brotli }), { raw: 0, gzip: 0, brotli: 0 });

  /** Every file of `folder` the page asked for since the last call. */
  const asked = new Set<string>();
  const collect = async () => {
    const urls = await chrome.evaluate<string[]>('[location.href, ...performance.getEntriesByType("resource").map((entry) => entry.name)]');
    for (const url of urls) asked.add(new URL(url).pathname);
    return asked;
  };
  const present = (folder: string) => [...asked].map((file) => (file === '/' ? 'index.html' : file.slice(1))).filter((file) => existsSync(path.join(folder, file)) && !file.endsWith('/'));

  /** The page from nothing, on a slow network: how long until the list, and what came down. */
  async function load(row: string, url: string) {
    await cdp('Network.setCacheDisabled', { cacheDisabled: true });
    await cdp('Page.navigate', { url: 'about:blank' });
    const { identifier } = await cdp<{ identifier: string }>('Page.addScriptToEvaluateOnNewDocument', {
      source: `new MutationObserver((_, watch) => { if (document.querySelector('${row}')) { window.__listed = performance.now(); watch.disconnect(); } }).observe(document, { subtree: true, childList: true });`,
    });
    await cdp('Network.emulateNetworkConditions', SLOW);
    await cdp('Page.navigate', { url });
    // or the page's own word that the program failed: nothing will come then
    const came = await until('the list on a slow network', 300, () => chrome.evaluate<number | string | undefined>(`window.__listed ?? (/error/i.test(document.querySelector('#status')?.textContent ?? '') ? document.querySelector('#status').textContent : undefined)`).catch(() => undefined));
    await cdp('Network.emulateNetworkConditions', FAST);
    await cdp('Page.removeScriptToEvaluateOnNewDocument', { identifier });
    if (typeof came === 'string') throw new Error(`the page of ${url.split('/pair')[0]} did not start: ${came}`);
    return Math.round(came);
  }

  const serverGot = (text: string) => {
    const logs = path.join(data.office, 'logs');
    return readdirSync(logs).some((file) => readFileSync(path.join(logs, file), 'utf8').includes(`"text":${JSON.stringify(text)}`));
  };
  const shows = (text: string) => chrome.evaluate<boolean>(`(document.querySelector('[data-rune-a11y]') ?? document.querySelector('.cp-feed') ?? document.body).innerHTML.includes(${JSON.stringify(text)})`);
  const within = async (seconds: number, what: () => Promise<boolean> | boolean) => until('', seconds, what).then(() => true, () => false);

  /** What a user does: scroll the list, open a session, scroll it, write with accents and a composition, go back. */
  async function walk(kind: Kind, url: string) {
    const page = PAGES[kind];
    const found: Record<string, unknown> = {};
    await seen(page.rowRole, SESSION);
    const before = (await still(page.rowRole, SESSION)).y;
    found.list = await tree(`ax-${kind}-list`);
    await picture(`${kind}-list`);
    await swipe(-300);
    const moved = before - (await still(page.rowRole, SESSION)).y;
    check(`${kind}: the list scrolls under a finger (${Math.round(moved)} px)`, moved > 100);

    await tap(await reach(page.rowRole, SESSION));
    const box = await seen('textbox', page.box);
    await sleep(1000);
    found.conversation = await tree(`ax-${kind}-conversation`);
    await picture(`${kind}-conversation`);
    // the React page's conversation is a box of the page: how far down it is. Rune's is drawn, so its button back is looked for.
    const scrolled = () => chrome.evaluate<number>(`Math.max(0, ...[...document.querySelectorAll('.cp-detail *')].map((one) => one.scrollTop))`);
    const start = await scrolled();
    await swipe(400);
    if (kind === 'react') {
      const now = await scrolled();
      check(`${kind}: the conversation scrolls under a finger (${Math.round(start - now)} px)`, start - now > 100);
    } else {
      check(`${kind}: the conversation scrolls under a finger`, await within(5, async () => Boolean(await named('button', 'Jump to the latest message'))));
    }

    // one text for each page: the server keeps both
    const typed = `é à ${kind} `;
    await tap(box);
    await sleep(500);
    await cdp('Input.insertText', { text: typed });
    await cdp('Input.imeSetComposition', { text: 'にほ', selectionStart: 2, selectionEnd: 2 });
    await cdp('Input.imeSetComposition', { text: 'にほん', selectionStart: 3, selectionEnd: 3 });
    await cdp('Input.insertText', { text: COMPOSED });
    await sleep(500);
    check(`${kind}: nothing is sent while typing`, !serverGot(typed + COMPOSED));
    // the React page's own way on a phone is its button; Return makes a line there
    if (kind === 'react') await tap(await seen('button', /^(Send|Queue)/));
    else await enter();
    check(`${kind}: the message with é and a composition reaches the server whole`, await within(20, () => serverGot(typed + COMPOSED)));
    check(`${kind}: and shows in the conversation`, await within(20, () => shows(typed + COMPOSED)));
    await picture(`${kind}-sent`);
    return found;
  }

  async function back(kind: Kind) {
    await tap(await seen('button', PAGES[kind].back));
    check(`${kind}: back gives the list again`, await within(10, async () => Boolean(await named(PAGES[kind].rowRole, SESSION))));
  }

  const address = () => chrome.evaluate<string>('location.href');
  const headed = (name: string) => within(10, async () => Boolean(await named('heading', name)));
  const listed = () => within(10, async () => Boolean(await named('option', SESSION)));

  /** The phone's back gesture, a reload, and a link straight to a conversation. Starts and ends on the list. */
  async function comingBack(url: string) {
    const origin = new URL(url).origin;
    const open = async () => {
      await tap(await reach('option', SESSION));
      await seen('textbox', PAGES.rune.box);
    };
    const close = async () => {
      await tap(await seen('button', PAGES.rune.back));
      await seen('option', SESSION);
    };
    await open();
    await close();
    const steps = () => chrome.evaluate<number>('history.length');
    const once = await steps();
    await open();
    await close();
    await open();
    await close();
    check(`rune: opening and closing adds nothing to the history (${once} steps, then ${await steps()})`, await steps() === once);

    await open();
    const there = await address();
    await cdp('Page.reload');
    await sleep(1000);
    check('rune: a reload while reading shows the same session', await headed(SESSION));
    // put off, so that the answer comes before the page goes
    const gesture = () => cdp('Runtime.evaluate', { expression: 'setTimeout(() => history.back())' });
    await gesture();
    check('rune: and the back gesture then gives the list', await listed());
    await gesture();
    // no answer while the page changes: asked again
    check('rune: from the list the back gesture leaves the page', await within(10, () => address().then((now) => !now.startsWith(origin), () => false)));

    // as a link or a bookmark opens it
    await cdp('Page.navigate', { url: there.replace(/^.*#/, `${origin}/#`) });
    check('rune: a link to a conversation shows it', await headed(SESSION));
    await tap(await seen('button', PAGES.rune.back));
    check('rune: and the button back gives the list, in the page', await listed() && (await address()).startsWith(origin));
  }

  /** The connection is lost, the page is put to sleep, and both come back. */
  async function interrupted(folder: string, served: Awaited<ReturnType<typeof front>>) {
    const box = await seen('textbox', PAGES.rune.box);
    served.cut();
    check('rune: a lost server is said', await within(10, () => shows('The Atrium server is gone')));
    await tap(box);
    await cdp('Input.insertText', { text: 'written while away' });
    await enter();
    check('rune: a message with nowhere to go is said, not dropped', await within(10, () => shows('Not sent: the server is not there.')));
    // as a phone does with a page out of sight
    await cdp('Page.setWebLifecycleState', { state: 'frozen' });
    const again = await front(folder, served.port);
    await sleep(3000);
    await cdp('Page.setWebLifecycleState', { state: 'active' });
    check('rune: it comes back by itself', await within(15, async () => Boolean(await named('status', 'connected'))));
    await sleep(2500);
    check('rune: nothing was sent meanwhile without the user', !serverGot('written while away'));
    await enter();
    check('rune: the text was kept and can be sent', await within(20, () => serverGot('written while away')));
    check('rune: and the conversation goes on after the reconnection', await within(20, () => shows('written while away')));
    await picture('rune-after-reconnect');
    return again;
  }

  async function measure(kind: Kind) {
    const page = PAGES[kind];
    asked.clear();
    let served = await front(page.folder);
    const listed = await load(page.row, served.url);
    await collect();
    const first = sizes(page.folder, present(page.folder));
    const found = await walk(kind, served.url);
    await collect();
    if (kind === 'rune') served = await interrupted(page.folder, served);
    await back(kind);
    if (kind === 'rune') await comingBack(served.url);
    const all = sizes(page.folder, present(page.folder));
    results[kind] = { millisecondsToList: listed, downloadedToList: total(first), downloadedInAll: total(all), files: all, ...found };
    served.cut();
  }

  await measure('react');
  await measure('rune');

  for (const variant of ['dist-size', 'dist-opt']) {
    const folder = path.join(import.meta.dirname, variant);
    if (!existsSync(path.join(folder, 'index.html'))) continue;
    asked.clear();
    const served = await front(folder);
    const listed = await load(PAGES.rune.row, served.url).catch((error: unknown) => String(error));
    check([`${variant}: the list shows`, typeof listed === 'string' ? listed : ''].filter(Boolean).join(': '), typeof listed === 'number');
    await collect();
    const files = sizes(folder, present(folder));
    results[variant] = { millisecondsToList: listed, downloadedToList: total(files), files };
    served.cut();
  }

  // no WebGPU: an older phone, or one that refuses it
  const served = await front(PAGES.rune.folder);
  const { identifier } = await cdp<{ identifier: string }>('Page.addScriptToEvaluateOnNewDocument', { source: `Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined });` });
  await cdp('Page.navigate', { url: served.url });
  check('rune: without WebGPU the list still shows', await within(30, async () => Boolean(await named('option', SESSION))));
  await sleep(1500);
  results.canvasWithoutWebGpu = await chrome.evaluate<string[]>(`[...document.querySelectorAll('canvas')].map((canvas) => Object.keys(canvas.dataset).join(' '))`);
  await picture('rune-no-webgpu');
  await cdp('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  // the program itself does not come: the page says so instead of staying blank
  await cdp('Network.setBlockedURLs', { urls: ['*app_bg.wasm*'] });
  await cdp('Page.navigate', { url: served.url });
  check('rune: a program that does not load is said', await within(30, () => chrome.evaluate<boolean>(`/error|failed/i.test(document.querySelector('#status')?.textContent ?? '')`)));
  served.cut();

  results.failures = failures;
  writeFileSync(path.join(out, 'results.json'), `${JSON.stringify(results, null, 2)}\n`);
  console.log(`\nFigures, screen reader trees and pictures: ${out}`);
} finally {
  await here.remove();
}
process.exit(failures.length ? 1 : 0);
