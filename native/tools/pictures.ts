// One place of Atrium in the page and in the native window, on the same made up data, side by side in one picture:
// 1440 and 900 px wide, in French and English. No window opens. macOS, where headless.sh draws without the screen.
//
//   node native/tools/pictures.ts --place conversation --out <folder> [--ahead]
//
// --ahead: on the left, the page of the commit of main that native/main-ahead.txt names (see ahead.ts).
import type { ChildProcess } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import { openChrome, sleep, until } from '../../scripts/bench/chrome.ts';
import { connectDesk } from '../../scripts/bench/server.ts';
import { type Throwaway, throwaway } from '../../scripts/bench/throwaway.ts';

interface Place {
  /** what is clicked in the page, in turn, once it shows the session */
  page: string[];
  /** what is typed then, in the field that has the keyboard */
  types?: string;
  /** there once the page has got there: nothing is pictured before */
  shows?: string;
  /** the piece of the window shown alone (--part) */
  part?: string;
  /** what brings the window there, as events of Rune's --script ({"t": 1, "type": "tap", "key": ...}), before 3 s */
  script?: object[];
}

/** A screen not written in the window yet has nothing to bring it there: its picture shows the window as it starts. */
export const PLACES: Record<string, Place> = {
  conversation: { page: [] },
  pipelines: { page: ['.cp-header__tabs button:nth-of-type(2)'], shows: '.cp-teams-page' },
  settings: { page: ['.cp-header__settings', '.cp-settings__nav-group:nth-of-type(2) button'], shows: '.cp-settings__nav [aria-current]' },
  'new-session': { page: ['.cp-list__new'], shows: '.cp-launcher__page' },
  palette: { page: ['.cp-header__search'], shows: '.cp-find', script: [{ t: 1, type: 'tap', key: 'header-search' }] },
  'palette-search': { page: ['.cp-header__search'], types: 'part', shows: '.cp-find__detail mark', script: [{ t: 1, type: 'tap', key: 'header-search' }, { t: 1.2, type: 'type', text: 'part' }] },
  shortcuts: {
    page: ['.cp-header__settings', '.cp-settings__nav-group:nth-of-type(1) button:nth-of-type(3)'], shows: '.cp-keys__row',
    script: [{ t: 1, type: 'tap', key: 'header-settings' }, { t: 1.5, type: 'tap', key: 'settings-to-shortcuts' }],
  },
};

const WIDTHS = [1440, 900];
const LANGUAGES = ['fr', 'en'];
const HEIGHT = 900;
/** the fewest serve.ts takes: the list shows no more */
const SESSIONS = 130;
const USAGE = 'usage: node native/tools/pictures.ts --place <place> --out <folder> [--ahead]';

export const namesOf = (place: string) => WIDTHS.flatMap((width) => LANGUAGES.map((language) => `${place}-${width}-${language}.png`));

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
async function serve(here: Throwaway, isAhead: boolean) {
  const child = here.run(process.execPath, [path.join(import.meta.dirname, 'serve.ts'), String(SESSIONS), ...(isAhead ? ['--ahead'] : [])], { env: { ...process.env, TMPDIR: here.root }, stdio: ['ignore', 'pipe', 'pipe'] });
  let said = '';
  const hear = (chunk: Buffer) => { said = `${said}${chunk.toString()}`.slice(-10_000); };
  child.stdout!.on('data', hear);
  child.stderr!.on('data', hear);
  const [pair, root] = await until('the server to start', isAhead ? 300 : 90, () => {
    if (child.exitCode !== null) throw new Error(`the server stopped:\n${said}`);
    const link = /ATRIUM_PAIR='([^']+)'/.exec(said)?.[1];
    const folder = /Its data is under (.+)\. In another terminal/.exec(said)?.[1];
    return link && folder ? [link, folder] : null;
  });
  const { sessions } = JSON.parse(readFileSync(path.join(root, 'office', 'sessions.json'), 'utf8')) as { sessions: { id: string; title: string; resting?: boolean }[] };
  const layout = layoutOf(sessions);
  return { child, pair, port: Number(new URL(pair).port), layout, title: sessions.find((session) => session.id === layout.selectedId)!.title };
}

type Server = Awaited<ReturnType<typeof serve>>;

async function build(here: Throwaway, project: string, isAhead: boolean) {
  console.error('building the page and the window');
  // the page of the commit that is ahead is built by serve.ts, once: it does not change
  if (!isAhead) await done(here.run(process.execPath, [path.join(project, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'error'], { cwd: project, stdio: 'pipe' }), 'the build of the page');
  await done(here.run('cargo', ['build', '--release', '-p', 'atrium-rune', '--features', 'tooling'], { cwd: path.join(project, 'native'), stdio: 'inherit' }), 'the build of the window');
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
    speak: (language: string) => desk.send({ t: 'preferences', preferences: { language } }),
    async picture(place: Place, width: number, language: string, file: string) {
      await size(width, HEIGHT);
      await open();
      await until(`the page to speak ${language}`, 30, () => chrome.evaluate<boolean>(`document.documentElement.lang === '${language}'`));
      for (const selector of place.page) {
        await there(selector);
        await chrome.evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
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
    env: { ...process.env, ATRIUM_PAIR: server.pair, HOME: path.join(here.root, 'home'), CARGO_HOME: process.env.CARGO_HOME ?? path.join(os.homedir(), '.cargo'), RUSTUP_HOME: process.env.RUSTUP_HOME ?? path.join(os.homedir(), '.rustup') },
    stdio: 'pipe',
  }), 'the window', 600);
  if (server.child.exitCode !== null) throw new Error('the server stopped');
  if (!existsSync(file)) throw new Error('the window wrote no picture');
  // a part shown alone has no list
  if (!place.part && !readFileSync(tree, 'utf8').includes(server.title)) throw new Error('the window does not show the data of the server');
}

async function take(here: Throwaway, name: string, out: string, isAhead: boolean) {
  const place = PLACES[name];
  const project = path.join(import.meta.dirname, '..', '..');
  for (const folder of ['home', 'tmp']) mkdirSync(path.join(here.root, folder));
  mkdirSync(out, { recursive: true });
  // a picture of an earlier run must not pass for one of this run
  for (const file of namesOf(name)) rmSync(path.join(out, file), { force: true });

  await build(here, project, isAhead);
  console.error('starting the server and Chrome');
  const server = await serve(here, isAhead);
  const page = await openPage(here, server);
  const [left, right] = ['page.png', 'window.png'].map((each) => path.join(here.root, each));
  for (const language of LANGUAGES) {
    page.speak(language);
    for (const width of WIDTHS) {
      const file = `${name}-${width}-${language}.png`;
      console.error(file);
      await page.picture(place, width, language, left);
      await windowPicture(here, project, server, place, width, right);
      await page.sideBySide(left, right, width, path.join(out, file));
    }
  }
}

function options() {
  const { values } = parseArgs({ options: { place: { type: 'string' }, out: { type: 'string' }, ahead: { type: 'boolean' } } });
  if (!values.place || !values.out) throw new Error('--place and --out are both needed');
  if (!Object.hasOwn(PLACES, values.place)) throw new Error(`no place "${values.place}": ${Object.keys(PLACES).join(', ')}`);
  if (process.platform !== 'darwin') throw new Error('the pictures are taken on macOS: headless.sh draws there without the screen');
  return { place: values.place, out: path.resolve(values.out), ahead: values.ahead ?? false };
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
    await take(here, asked.place, asked.out, asked.ahead);
    console.log(namesOf(asked.place).map((file) => path.join(asked.out, file)).join('\n'));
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
