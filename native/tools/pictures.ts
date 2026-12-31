// One place of Snowkite in the page and in the native window, on the same made up data, side by side in one picture:
// 1440 and 900 px wide, in French and English. No window opens. macOS, where headless.sh draws without the screen.
//
//   node native/tools/pictures.ts --place conversation --out <folder>
import type { ChildProcess } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { WebSocket, WebSocketServer } from 'ws';
import { openChrome, sleep, until } from '../../scripts/bench/chrome.ts';
import { connectDesk } from '../../scripts/bench/server.ts';
import { type Throwaway, throwaway } from '../../scripts/bench/throwaway.ts';
import { buildHere } from '../../scripts/server.ts';

interface Place {
  /** what is clicked in the page, in turn, once it shows the session; "hover:" and "menu:" before a selector point at it, or ask for its menu */
  page: string[];
  /** what is typed then, in the field that has the keyboard */
  types?: string;
  /** there once the page has got there: nothing is pictured before */
  shows?: string;
  /** the piece of the window shown alone (--part) */
  part?: string;
  /** the settings the place needs, told to the server: the page and the window read them */
  preferences?: object;
  /** what the server is made to say of its sessions, by their rank, that made up data cannot: one that asks, a phone */
  says?: Record<number, object>;
  /** more of the server's hello */
  hello?: (sessions: { cwd: string }[]) => object;
  /** what brings the window there, as events of Rune's --script ({"t": 1, "type": "tap", "key": ...}), before 3 s */
  script?: object[];
}

/** A screen not written in the window yet has nothing to bring it there: its picture shows the window as it starts. */
export const PLACES: Record<string, Place> = {
  conversation: { page: [] },
  pipelines: { page: ['.cp-header__tabs button:nth-of-type(2)'], shows: '.cp-teams-page' },
  settings: { page: ['.cp-header__settings', '.cp-settings__nav-group:nth-of-type(2) button'], shows: '.cp-settings__nav [aria-current]' },
  'new-session': { page: ['.cp-list__new'], shows: '.cp-launcher__page', script: [{ t: 1, type: 'tap', key: 'list-new' }] },
  palette: { page: ['.cp-header__search'], shows: '.cp-find', script: [{ t: 1, type: 'tap', key: 'header-search' }] },
  'palette-search': { page: ['.cp-header__search'], types: 'part', shows: '.cp-find__detail mark', script: [{ t: 1, type: 'tap', key: 'header-search' }, { t: 1.2, type: 'type', text: 'part' }] },
  shortcuts: {
    page: ['.cp-header__settings', '.cp-settings__nav-group:nth-of-type(1) button:nth-of-type(3)'], shows: '.cp-keys__row',
    script: [{ t: 1, type: 'tap', key: 'header-settings' }, { t: 1.5, type: 'tap', key: 'settings-to-shortcuts' }],
  },
};

/** The first made up sessions of serve.ts, by their rank. */
const session = (n: number) => {
  const h = createHash('sha256').update(`s${n}`).digest('hex');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-4${h.slice(13, 16)}-a${h.slice(17, 20)}-${h.slice(20, 32)}`;
};
const tap = (key: string, t = 1) => ({ t, type: 'tap', key });
/** The groups of the settings' menu, in the order of the page (`NAV` of SettingsDialog). */
const SETTINGS = [['general', 'office', 'shortcuts'], ['sessions', 'memory', 'claude', 'browser', 'tags'], ['folders', 'worktrees', 'git'], ['accounts', 'keys', 'devices', 'connections'], ['usage', 'logs', 'about']];
for (const [group, sections] of SETTINGS.entries()) {
  for (const [at, section] of sections.entries()) {
    PLACES[`settings-${section}`] = {
      page: ['.cp-header__settings', `.cp-settings__nav-group:nth-of-type(${group + 1}) button:nth-of-type(${at + 1})`], shows: '.cp-settings__nav [aria-current]',
      script: [tap('header-settings'), tap(`settings-to-${section}`, 1.5)],
    };
  }
}

const question = (prompt: object) => ({ state: 'perm', permissions: [{ requestId: 'r1', who: 'chef', tool: 'Bash', detail: '', canAlways: true, ...prompt }] });
const ASKING = {
  1: question({ tool: 'AskUserQuestion', questions: [{ question: 'Which payment provider do we keep?', header: '', options: [{ label: 'Stripe', description: '' }, { label: 'Adyen', description: '' }], multiSelect: false }] }),
  2: question({ detail: 'npm test -- cart --watch=false' }),
  3: { state: 'error', lastMessage: 'The usage limit is reached.' },
  4: { title: 'A very long title that no list is wide enough for, however far its edge goes', tags: ['one', 'two', 'three', 'four', 'five'] },
};
const KEY = question({ tool: 'os-secret', detail: 'The password of the staging account, to try the new page', canAlways: false, secrets: ['STAGING_PASSWORD'], keys: { stored: [], canSave: true, project: '/work/app' } });
const QUEUED = { queued: [{ id: 'q1', text: 'Then update the changelog too.' }, { id: 'q2', text: 'And check the French texts.', held: true }] };
const LIMIT = { state: 'wait', pausedUntil: Date.now() + 3 * 3_600_000 };
const FULL = { context: { used: 182_000, max: 200_000 } };
const PENDING = { pending: [{ id: 'p1', text: 'Add the key of the store' }] };
const ended = (text: string, minutes: number) => ({ state: 'wait', unread: true, turns: 2, stateSince: Date.now() - minutes * 60_000, result: { turn: 2, text } });
const works = (lastMessage: string, minutes: number) => ({ state: 'work', lastMessage, stateSince: Date.now() - minutes * 60_000, busySince: Date.now() - minutes * 60_000 });
const TODAY = {
  1: { ...ASKING[1], stateSince: Date.now() - 18 * 60_000 },
  2: { ...ASKING[2], stateSince: Date.now() - 6 * 60_000 },
  3: { ...ASKING[3], unread: true, stateSince: Date.now() - 52 * 60_000 },
  4: works('Applies the discount before the split.', 24),
  5: works('Loads the owners in one query.', 9),
  6: works('Checks the 214 links.', 3),
  7: ended('The release notes are ready to publish.', 40),
  8: ended('The product page loads in 0.9 s, down from 2.4 s.', 90),
};
const QUOTA = { fiveHour: 0.36, resetsAt: Date.now() + 5_400_000, windows: [{ name: 'five_hour', utilization: 0.36, resetsAt: Date.now() + 5_400_000 }, { name: 'seven_day', utilization: 0.58, resetsAt: Date.now() + 3 * 86_400_000 }] };
const DOCKED: Record<string, object> = {
  key: KEY,
  permission: ASKING[2],
  question: ASKING[1],
  queue: { state: 'work', ...QUEUED },
  limit: LIMIT,
  context: FULL,
  pending: PENDING,
  several: { ...LIMIT, ...QUEUED, ...FULL, ...PENDING },
  'key-and-more': { ...KEY, ...QUEUED, ...FULL },
};
const tool = (name: string, row: number) => ({ page: ['.cp-panel-button', `.cp-session-card__row:nth-of-type(${row})`], script: [tap(`tools-${session(0)}-trigger`), tap(`tools-${session(0)}-row-${name}`, 1.5)] });

for (const [name, says] of Object.entries(DOCKED)) PLACES[`dock-${name}`] = { says: { 0: says }, page: [] };
Object.assign(PLACES, {
  today: { says: TODAY, hello: () => ({ quota: QUOTA }), page: ['.cp-header__home'], shows: '.cp-recap', script: [tap('rail-recap')] },
  tabs: { page: [], preferences: { sessionLayout: 'tabs' } },
  git: { page: ['.cp-head-button[aria-expanded]'], script: [tap(`head-git-${session(0)}`)] },
  'head-tools': { page: ['.cp-panel-button'], shows: '.cp-session-card', script: [tap(`tools-${session(0)}-trigger`)] },
  'pull-request': { page: ['.cp-pr-chip, .cp-detail__line [aria-haspopup="dialog"]'], script: [tap(`chip-${session(0)}-pull-requests-trigger`)] },
  'message-menu': { page: ['menu:.cp-feed__item:nth-last-child(1 of [data-kind="user"])'], script: [{ t: 1, type: 'secondary-click', key: 'said-1040' }] },
  rows: { says: ASKING, page: [] },
  'row-card': { says: ASKING, page: ['hover:.cp-list__item[data-status="question"]'], script: [{ t: 1, type: 'move', key: session(1) }] },
  question: { says: ASKING, page: ['.cp-list__item[data-status="question"]'], script: [tap(session(1))] },
  dictation: { page: ['.cp-composer [aria-label^="Dictate"], .cp-composer [aria-label^="Dicter"]'], script: [tap(`dictate-${session(0)}`)] },
  'mac-apps': tool('computer', 3),
  browser: tool('browser-0', 2),
  files: tool('files', 1),
  // no phone of this computer is listed nor started: what would reach one stops on the way (drivesAPhone)
  simulator: { ...tool('simulator', 3), hello: (sessions: { cwd: string }[]) => ({ iosFolders: [sessions[0].cwd], simulatorSupport: 'ready' }) },
  // the card of the files sent, with what one of its checks wrote
  'result-card': { page: ['button.cp-result__check'], script: [tap(`feed-${session(0)}-row-1042-check-0`)] },
  'mod-connect': { page: ['.cp-header__tabs button[aria-label="Mods"]', '.cp-own-mod button.cp-tool__open[aria-label$="sentry"]'], script: [tap('rail-mods'), tap('mod-own-sentry', 2)] },
  tools: { page: ['.cp-header__tabs button[aria-label="Tools"], .cp-header__tabs button[aria-label="Outils"]'], script: [tap('rail-tools')] },
  mods: { page: ['.cp-header__tabs button[aria-label="Mods"]'], script: [tap('rail-mods')] },
} satisfies Record<string, Place>);

const WIDTHS = [1440, 900];
const LANGUAGES = ['fr', 'en'];
const HEIGHT = 900;
/** the fewest serve.ts takes: the list shows no more */
const SESSIONS = 130;
const USAGE = 'usage: node native/tools/pictures.ts --place <place>[,<place>] --out <folder> [--width 1440] [--language fr]';

export const namesOf = (place: string, widths = WIDTHS, languages = LANGUAGES) => widths.flatMap((width) => languages.map((language) => `${place}-${width}-${language}.png`));

/** What a picture never lets through to the server: it would list or start a phone of this computer. */
export const drivesAPhone = (type: string) => /^(?:simulator|android)/.test(type);

type Told = { t: string; sessions?: { id: string }[]; session?: { id: string } };

/** A message of the server with its sessions made to say what the place needs, by their rank in `ids`. */
export function worn(message: Told, ids: string[], says: Record<number, object>): Told {
  const dressed = (each: { id: string }) => ({ ...each, ...says[ids.indexOf(each.id)] });
  if (message.t === 'hello') return { ...message, sessions: message.sessions!.map(dressed) };
  return message.t === 'session' ? { ...message, session: dressed(message.session!) } : message;
}

/** The server as the place asked needs it: both the page and the window reach it through here. */
async function between(server: Server, place: () => Place) {
  const { port: real, ids, sessions } = server;
  const heads = (from: http.IncomingHttpHeaders) => ({ ...from, host: `127.0.0.1:${real}`, ...(from.origin && { origin: `http://127.0.0.1:${real}` }) });
  const proxy = http.createServer((asked, answer) => {
    const on = http.request({ port: real, host: '127.0.0.1', method: asked.method, path: asked.url, headers: heads(asked.headers) }, (told) => {
      answer.writeHead(told.statusCode!, told.headers);
      told.pipe(answer);
    });
    on.on('error', () => answer.destroy());
    asked.pipe(on);
  });
  new WebSocketServer({ server: proxy }).on('connection', (near, asked) => {
    const far = new WebSocket(`ws://127.0.0.1:${real}${asked.url}`, { headers: { cookie: asked.headers.cookie ?? '', origin: `http://127.0.0.1:${real}` } });
    const early: string[] = [];
    far.on('open', () => {
      for (const each of early) far.send(each);
    });
    near.on('message', (data) => {
      const text = String(data);
      if (drivesAPhone((JSON.parse(text) as { t: string }).t)) return;
      if (far.readyState === WebSocket.OPEN) far.send(text);
      else early.push(text);
    });
    far.on('message', (data) => {
      const { says = {}, hello } = place();
      const message = worn(JSON.parse(String(data)), ids, says);
      near.send(JSON.stringify(message.t === 'hello' ? { ...message, ...hello?.(sessions) } : message));
    });
    far.on('close', () => near.close());
    near.on('close', () => far.close());
    far.on('error', () => near.close());
  });
  proxy.listen(0, '127.0.0.1');
  await once(proxy, 'listening');
  proxy.unref();
  return (proxy.address() as AddressInfo).port;
}

/** The window shows the first session that is not at rest: the page is given the same one. */
export function layoutOf(sessions: { id: string; resting?: boolean }[]) {
  const first = sessions.find((session) => !session.resting);
  if (!first) throw new Error('the made up data has no session to show');
  return { columns: [[first.id]], selectedId: first.id };
}

export function sheetOf(page: string, native: string, width: number) {
  const side = (name: string, file: string) => `<figure><figcaption>${name}</figcaption><img src="${file}" width="${width}" height="${HEIGHT}"></figure>`;
  return `<!doctype html><meta charset="utf-8"><style>
body { margin: 0; display: flex; gap: 16px; background: #c0307a; font: 16px/32px system-ui, sans-serif; color: #fff }
figure { margin: 0 } figcaption { padding-left: 12px } img { display: block }
</style>${side('Page', page)}${side('Window', native)}`;
}

/** Waits for a program to end well; what it said otherwise. */
async function done(child: ChildProcess, what: string, seconds?: number) {
  let said = '';
  const hear = (chunk: Buffer) => { said = `${said}${chunk.toString()}`.slice(-4000); };
  child.stdout?.on('data', hear);
  child.stderr?.on('data', hear);
  const signal = seconds ? AbortSignal.timeout(seconds * 1000) : undefined;
  const [code] = await once(child, 'close', { signal }).catch((error: unknown) => {
    throw new Error(`${what} did not end:\n${said}`, { cause: error });
  }) as [number | null];
  if (code !== 0) throw new Error(`${what} failed:\n${said}`);
}

/** The server of serve.ts, its link and its sessions. It removes its own folder when stopped. */
async function serve(here: Throwaway) {
  const child = here.run(process.execPath, [path.join(import.meta.dirname, 'serve.ts'), String(SESSIONS)], { env: { ...process.env, TMPDIR: here.root }, stdio: ['ignore', 'pipe', 'pipe'] });
  let said = '';
  const hear = (chunk: Buffer) => { said = `${said}${chunk.toString()}`.slice(-10_000); };
  child.stdout!.on('data', hear);
  child.stderr!.on('data', hear);
  const [pair, root] = await until('the server to start', 90, () => {
    if (child.exitCode !== null) throw new Error(`the server stopped:\n${said}`);
    const link = /SNOWKITE_PAIR='([^']+)'/.exec(said)?.[1];
    const folder = /Its data is under (.+)\. In another terminal/.exec(said)?.[1];
    return link && folder ? [link, folder] : null;
  });
  const { sessions } = JSON.parse(readFileSync(path.join(root, 'office', 'sessions.json'), 'utf8')) as { sessions: { id: string; title: string; cwd: string; resting?: boolean }[] };
  const layout = layoutOf(sessions);
  return { child, pair, port: Number(new URL(pair).port), layout, sessions, ids: sessions.map((each) => each.id), title: sessions.find((session) => session.id === layout.selectedId)!.title };
}

type Server = Awaited<ReturnType<typeof serve>>;

async function build(here: Throwaway, project: string) {
  console.error('building the page and the window');
  await done(here.run(process.execPath, [path.join(project, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'error'], { cwd: project, stdio: 'pipe' }), 'the build of the page');
  await done(here.run('/bin/sh', [path.join(project, 'native/preview.sh')], { stdio: 'inherit' }), 'the build of the window');
  if (typeof buildHere() !== 'string') throw new Error('the server could not be built');
}

/** The page in a headless Chrome, showing the server's session: what takes its picture and lays two side by side. */
async function openPage(here: Throwaway, server: Server) {
  const chrome = await openChrome(here, `if (location.protocol !== 'file:') {
    localStorage.clear();
    localStorage.setItem('poste:layout', ${JSON.stringify(JSON.stringify(server.layout))});
    localStorage.setItem('poste:onboarded-2', 'true');
    localStorage.setItem('poste:sound', 'false');
    // the news of the version would open over the page
    localStorage.setItem('poste:whats-new', '"999.0.0"');
  }`);
  // a headless page may leave what opens with a motion at its first frame, unseen
  await chrome.page('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }, { name: 'prefers-reduced-motion', value: 'reduce' }] });
  const size = (width: number, height: number) => chrome.page('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false });
  const shoot = async (file: string) => writeFileSync(file, Buffer.from((await chrome.page<{ data: string }>('Page.captureScreenshot')).data, 'base64'));
  const there = (selector: string) => until(`the page to show ${selector}`, 30, () => chrome.evaluate<boolean>(`!!document.querySelector(${JSON.stringify(selector)})`));
  const open = async () => {
    await chrome.page('Page.navigate', { url: server.pair });
    await there('[id^="composer-field-"]');
  };

  await size(WIDTHS[0], HEIGHT);
  await open();
  const { cookies } = await chrome.page<{ cookies: { name: string; value: string }[] }>('Network.getCookies', { urls: [`http://127.0.0.1:${server.port}`] });
  const desk = await connectDesk(server.port, cookies.map((cookie) => `${cookie.name}=${cookie.value}`).join('; '));

  return {
    /** The server keeps it, and tells the page and the window. */
    speak: (language: string, preferences: object = {}) => desk.send({ t: 'preferences', preferences: { language, ...preferences } }),
    async picture(place: Place, width: number, language: string, file: string) {
      await size(width, HEIGHT);
      await open();
      await until(`the page to speak ${language}`, 30, () => chrome.evaluate<boolean>(`document.documentElement.lang === '${language}'`));
      for (const step of place.page) {
        const [, action = 'click', selector = step] = /^(hover|menu):(.*)$/.exec(step) ?? [];
        await there(selector);
        const found = `document.querySelector(${JSON.stringify(selector)})`;
        if (action === 'click') await chrome.evaluate(`${found}.click()`);
        else {
          const [x, y] = await chrome.evaluate<[number, number]>(`(() => { const box = ${found}.getBoundingClientRect(); return [box.x + Math.min(40, box.width / 2), box.y + Math.min(14, box.height / 2)]; })()`);
          if (action === 'hover') await chrome.page('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
          else await chrome.evaluate(`${found}.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: ${x}, clientY: ${y} }))`);
        }
        await sleep(300);
      }
      if (place.types) await chrome.page('Input.insertText', { text: place.types });
      if (place.shows) await there(place.shows);
      // what opens with a motion is at rest
      await sleep(1000);
      await shoot(file);
    },
    async sideBySide(page: string, native: string, width: number, file: string) {
      const sheet = path.join(here.root, 'sheet.html');
      writeFileSync(sheet, sheetOf(pathToFileURL(page).href, pathToFileURL(native).href, width));
      await size(width * 2 + 16, HEIGHT + 32);
      await chrome.page('Page.navigate', { url: pathToFileURL(sheet).href });
      await until('both pictures to show', 30, () => chrome.evaluate<boolean>(`location.protocol === 'file:' && document.images.length === 2 && [...document.images].every((image) => image.complete && image.naturalWidth > 0)`));
      await sleep(100);
      await shoot(file);
    },
  };
}

async function windowPicture(here: Throwaway, project: string, server: Server, place: Place, width: number, file: string) {
  const tree = path.join(here.root, 'tree.json'), script = path.join(here.root, 'script.json');
  for (const each of [file, tree]) rmSync(each, { force: true });
  const options = ['--shot', file, '--tree', tree, '--size', `${width}x${HEIGHT}`, '--theme', 'dark'];
  if (place.part) options.push('--part', place.part);
  if (place.script) {
    writeFileSync(script, JSON.stringify(place.script));
    options.push('--script', script);
  }
  await done(here.run('/bin/sh', [path.join(project, 'native/headless.sh'), ...options], {
    // nothing of the user's is read by the window; cargo keeps its own folders
    env: { ...process.env, SNOWKITE_PAIR: server.pair, HOME: path.join(here.root, 'home'), CARGO_HOME: process.env.CARGO_HOME ?? path.join(os.homedir(), '.cargo'), RUSTUP_HOME: process.env.RUSTUP_HOME ?? path.join(os.homedir(), '.rustup') },
    stdio: 'pipe',
  }), 'the window', 600);
  if (server.child.exitCode !== null) throw new Error('the server stopped');
  if (!existsSync(file)) throw new Error('the window wrote no picture');
  // a part shown alone has no list
  if (!place.part && !readFileSync(tree, 'utf8').includes(server.title)) throw new Error('the window does not show the data of the server');
}

async function take(here: Throwaway, { places: names, out, widths, languages }: ReturnType<typeof options>) {
  let place = PLACES[names[0]];
  const project = path.join(import.meta.dirname, '..', '..');
  for (const folder of ['home', 'tmp']) mkdirSync(path.join(here.root, folder));
  mkdirSync(out, { recursive: true });
  // a picture of an earlier run must not pass for one of this run
  for (const file of names.flatMap((name) => namesOf(name, widths, languages))) rmSync(path.join(out, file), { force: true });

  await build(here, project);
  console.error('starting the server and Chrome');
  const served = await serve(here);
  const port = await between(served, () => place);
  const server = { ...served, port, pair: served.pair.replace(`:${served.port}/`, `:${port}/`) };
  const page = await openPage(here, server);
  const [left, right] = ['page.png', 'window.png'].map((each) => path.join(here.root, each));
  for (const name of names) {
    place = PLACES[name];
    for (const language of languages) {
      page.speak(language, place.preferences);
      for (const width of widths) {
        const file = `${name}-${width}-${language}.png`;
        console.error(file);
        await page.picture(place, width, language, left);
        await windowPicture(here, project, server, place, width, right);
        await page.sideBySide(left, right, width, path.join(out, file));
      }
    }
  }
}

function options() {
  const { values } = parseArgs({ options: { place: { type: 'string' }, out: { type: 'string' }, width: { type: 'string' }, language: { type: 'string' } } });
  if (!values.place || !values.out) throw new Error('--place and --out are both needed');
  const places = values.place.split(',');
  const unknown = places.find((place) => !Object.hasOwn(PLACES, place));
  if (unknown !== undefined) throw new Error(`no place "${unknown}": ${Object.keys(PLACES).join(', ')}`);
  if (process.platform !== 'darwin') throw new Error('the pictures are taken on macOS: headless.sh draws there without the screen');
  const widths = values.width ? values.width.split(',').map(Number) : WIDTHS;
  const languages = values.language ? values.language.split(',') : LANGUAGES;
  if (!widths.every((width) => width >= 320) || !languages.every((language) => LANGUAGES.includes(language))) throw new Error('--width takes pixels, --language fr or en');
  return { places, out: path.resolve(values.out), widths, languages };
}

async function main() {
  let asked: ReturnType<typeof options>;
  try {
    asked = options();
  } catch (error) {
    console.error(`${(error as Error).message}\n${USAGE}`);
    process.exit(2);
  }
  const here = throwaway();
  try {
    await take(here, asked);
    console.log(asked.places.flatMap((place) => namesOf(place, asked.widths, asked.languages)).map((file) => path.join(asked.out, file)).join('\n'));
  } catch (error) {
    // after Ctrl+C everything fails at once: that is no news
    if (!here.interrupted()) console.error((error as Error).message);
    process.exitCode = 1;
  } finally {
    await here.remove();
  }
  // the sockets to what was stopped would hold the process open
  if (!here.interrupted()) process.exit();
}

if (process.argv[1] && path.resolve(process.argv[1]) === import.meta.filename) await main();
