// The bench of the screen: a throwaway Snowkite with made up data, a headless Chrome in front of it, and figures for what a
// user feels (typing, Settings, a rename, memory) and for what the server takes meanwhile. macOS and Linux.
//   node scripts/bench/screen.ts [--project <folder>] [--minutes 1] [--json out.json]
// --project measures another checkout (its dependencies installed, its page built first) with this same bench. Nothing of yours is
// read or written: the data, the home folder and the browser profile are all made in a temporary folder, removed at the end.
import { once } from 'node:events';
import { existsSync, realpathSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { type Chrome, openChrome, sleep, until } from './chrome.ts';
import { seed, type Seeded } from './seed.ts';
import { connectDesk, programOf, startServer } from './server.ts';
import { assertUnderTemporary, type Throwaway, throwaway } from './throwaway.ts';

const SESSIONS = 2300;
const RENAMED = 'Renamed by the bench';

const quantile = (list: number[], at: number) => {
  const sorted = [...list].sort((a, b) => a - b);
  return sorted.length ? Math.round(sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * at))]) : null;
};
const spread = (list: number[]) => ({ p50: quantile(list, 0.5), p95: quantile(list, 0.95), max: quantile(list, 1) });

/** The long tasks of the main thread since the last call. */
async function longTasks(chrome: Chrome) {
  const tasks = await chrome.evaluate<number[]>('window.__long.splice(0)');
  return { longestMs: Math.round(Math.max(0, ...tasks)), over200: tasks.filter((ms) => ms > 200).length };
}

/** Types in the message field of a conversation and times each key to the frame that shows it. */
async function typing(chrome: Chrome, sessionId: string, keys: number) {
  const field = `document.getElementById('composer-field-${sessionId}')`;
  const length = () => chrome.evaluate<number>(`${field}.value.length`);
  // a dialog over the page would leave the keys going nowhere, and the figures looking fine
  if (!await chrome.evaluate(`window.__keys = []; ${field}.focus(); document.activeElement === ${field}`)) throw new Error('the message field does not take the focus: something covers the page');
  const before = await length();
  for (let i = 0; i < keys; i++) {
    const key = 'abcdefghij '[i % 11];
    await chrome.page('Input.dispatchKeyEvent', { type: 'keyDown', key, text: key, unmodifiedText: key });
    await chrome.page('Input.dispatchKeyEvent', { type: 'keyUp', key });
    await sleep(90);
  }
  await sleep(500);
  if (await length() !== before + keys) throw new Error('the keys did not reach the message field');
  return spread(await chrome.evaluate<number[]>('window.__keys'));
}

/** Opens and closes Settings five times with its button, and checks that it did. */
async function settings(chrome: Chrome) {
  const button = `document.querySelector('.cp-header__settings')`;
  async function press(open: boolean) {
    const ms = await chrome.evaluate<number>(`window.__shown(() => ${button}.click())`);
    if (await chrome.evaluate(`${button}.getAttribute('aria-pressed')`) !== String(open)) throw new Error(`Settings did not ${open ? 'open' : 'close'}`);
    return ms;
  }
  const opening: number[] = [], closing: number[] = [];
  for (let i = 0; i < 5; i++) {
    opening.push(await press(true));
    await sleep(1200);
    closing.push(await press(false));
    await sleep(1500);
  }
  return { openMs: { p50: quantile(opening, 0.5), max: quantile(opening, 1) }, closeMs: { p50: quantile(closing, 0.5), max: quantile(closing, 1) } };
}

/** From the rename leaving a client to the new name painted in the list. */
async function rename(chrome: Chrome, send: () => void) {
  const shown = chrome.evaluate(`new Promise((done) => {
    const there = () => [...document.querySelectorAll(':is(.cp-list__name, .cp-listed__name)')].some((name) => name.textContent === ${JSON.stringify(RENAMED)});
    const watch = new MutationObserver(() => { if (there()) { watch.disconnect(); window.__painted().then(done); } });
    watch.observe(document.body, { subtree: true, childList: true, characterData: true });
  })`);
  await sleep(100);
  const from = performance.now();
  send();
  await Promise.race([shown, sleep(30_000).then(() => { throw new Error('the new name never showed'); })]);
  const shownMs = Math.round(performance.now() - from);
  await sleep(1000);
  return { shownMs, ...await longTasks(chrome) };
}

/** A click with Shift on a row of the list: that conversation alone, in place of what was open. */
async function openAlone(chrome: Chrome, title: string) {
  const name = JSON.stringify(title);
  const found = await chrome.evaluate(`(() => {
    const row = [...document.querySelectorAll(':is(.cp-list__item, .cp-listed)')].find((item) => item.querySelector(':is(.cp-list__name, .cp-listed__name)')?.textContent === ${name});
    row?.dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: true }));
    return !!row;
  })()`);
  if (!found) throw new Error(`no row in the list for ${title}`);
  await until(`${title} to be shown`, 30, () => chrome.evaluate<boolean>(`(() => {
    const open = document.querySelectorAll('.cp-detail');
    return open.length === 1 && open[0].textContent.includes(${name}) && !!open[0].querySelector('.cp-feed .cp-prose');
  })()`));
  await sleep(500);
}

async function load(chrome: Chrome, pair: string) {
  await chrome.page('Page.navigate', { url: pair });
  await until('the conversations to be drawn', 90, () => chrome.evaluate<boolean>(`document.querySelectorAll('.cp-feed .cp-prose').length > 50`).catch(() => false));
  await sleep(3000);
  return {
    windows: await chrome.evaluate<number>(`document.querySelectorAll('.cp-detail').length`),
    elements: await chrome.evaluate<number>(`document.querySelectorAll('*').length`),
  };
}

/** How busy the main thread was since `from`, in percent of the time. */
async function mainThread(chrome: Chrome) {
  const read = async () => {
    const { metrics } = await chrome.page<{ metrics: { name: string; value: number }[] }>('Performance.getMetrics');
    return new Map(metrics.map((metric) => [metric.name, metric.value]));
  };
  const start = await read();
  return async () => {
    const end = await read();
    const spent = end.get('Timestamp')! - start.get('Timestamp')!;
    const percent = (name: string) => Math.round(((end.get(name)! - start.get(name)!) / spent) * 100);
    return { tasks: percent('TaskDuration'), script: percent('ScriptDuration'), layout: percent('LayoutDuration'), style: percent('RecalcStyleDuration') };
  };
}

type Desk = Awaited<ReturnType<typeof connectDesk>>;
type Server = Awaited<ReturnType<typeof startServer>>;

/** The eight sessions writing: two of the open ones and six pipeline agents. What the user does meanwhile is timed. */
async function busy(chrome: Chrome, server: Server, desk: Desk, data: Seeded, minutes: number) {
  // they are stopped by hand: a slow checkout takes longer than the minutes asked
  const seconds = Math.round(minutes * 60) + 1800;
  for (const sessionId of data.writers) {
    desk.send({ t: 'send', sessionId, text: `write for ${seconds}s` });
    await sleep(100);
  }
  await sleep(6000);
  await longTasks(chrome);
  desk.reset();
  server.start();
  const from = Date.now();
  const busyness = await mainThread(chrome);
  const keys = await typing(chrome, data.open[0], 150);
  const main = await busyness();
  const messagesPerSecond = Math.round(desk.heard.messages / ((Date.now() - from) / 1000));
  const typingTasks = await longTasks(chrome);
  const toggled = await settings(chrome);
  const settingsTasks = await longTasks(chrome);
  const renamed = await rename(chrome, () => desk.send({ t: 'rename', sessionId: data.renamed, name: RENAMED }));
  await sleep(Math.max(0, minutes * 60_000 - (Date.now() - from)));
  const restTasks = await longTasks(chrome);
  const serverNumbers = server.read();
  const outputToClientMs = { samples: desk.heard.delays.length, ...spread(desk.heard.delays) };
  const writers = data.writers.filter((id) => desk.heard.writers.has(id)).length;
  if (writers < data.writers.length) throw new Error(`only ${writers} of the ${data.writers.length} sessions wrote`);
  const memory = await chrome.memory();
  for (const sessionId of data.writers) desk.send({ t: 'interrupt', sessionId });
  await until('the writing to stop', 60, () => Date.now() - desk.heard.lastEventAt > 3000);
  await longTasks(chrome);
  return {
    screen: { writers, messagesPerSecond, typingMs: keys, typingTasks, mainThreadPercent: main, settings: toggled, settingsTasks, rename: renamed, restTasks, memory },
    server: { outputToClientMs, ...serverNumbers },
  };
}

async function measure(here: Throwaway, project: string, minutes: number) {
  // the server's OFFICE_DIR is made there: never a real one
  assertUnderTemporary(path.join(realpathSync(here.root), 'office'), realpathSync(os.tmpdir()), realpathSync(os.homedir()));
  const data = seed(here.root, SESSIONS);
  console.error('building the page');
  const vite = here.run(process.execPath, [path.join(project, 'node_modules/vite/bin/vite.js'), 'build', '--logLevel', 'error'], { cwd: project, stdio: ['ignore', 'inherit', 'inherit'] });
  const [code] = await once(vite, 'exit') as [number | null];
  if (code !== 0) throw new Error('the build failed');
  if (programOf(project)) {
    console.error('building the server');
    const cargo = here.run(process.execPath, ['scripts/server.ts', 'app'], { cwd: project, stdio: ['ignore', 'inherit', 'inherit'] });
    const [built] = await once(cargo, 'exit') as [number | null];
    if (built !== 0) throw new Error('the server did not build');
  }
  console.error('starting the server and Chrome');
  const server = await startServer(here, project, data);
  const layout = JSON.stringify({ columns: [[data.open[0]], [data.open[1]], [data.salon]], selectedId: data.open[0] });
  const chrome = await openChrome(here, `if (!localStorage.getItem('poste:layout')) {
    localStorage.setItem('poste:layout', ${JSON.stringify(layout)});
    localStorage.setItem('poste:onboarded-2', 'true');
    localStorage.setItem('poste:sound', 'false');
    // the news of the version would open over the page
    localStorage.setItem('poste:whats-new', '"999.0.0"');
    localStorage.setItem('poste:tours', '["automata","pipelines","tools","mods","dashboards"]');
    localStorage.setItem('poste:first-steps', '{"done":[],"closed":true}');
  }`);
  const loaded = await load(chrome, server.pair);
  const start = { ...loaded, tasks: await longTasks(chrome), memory: await chrome.memory() };

  console.error('idle');
  const idleTyping = await typing(chrome, data.open[0], 100);
  const idleTypingTasks = await longTasks(chrome);
  const idleSettings = await settings(chrome);
  const idle = { typingMs: idleTyping, typingTasks: idleTypingTasks, settings: idleSettings, settingsTasks: await longTasks(chrome) };

  console.error(`8 sessions writing for ${minutes} min`);
  const { cookies } = await chrome.page<{ cookies: { name: string; value: string }[] }>('Network.getCookies', { urls: [`http://127.0.0.1:${server.port}`] });
  const desk = await connectDesk(server.port, cookies.map((cookie) => `${cookie.name}=${cookie.value}`).join('; '));
  const writing = await busy(chrome, server, desk, data, minutes);

  console.error('20 conversations opened then left');
  for (const { title } of data.visited) await openAlone(chrome, title);
  const openTasks = await longTasks(chrome);
  const wide = await settings(chrome);
  const wideTasks = await longTasks(chrome);
  await sleep(1500);

  return {
    machine: { chrome: chrome.version, cpu: os.cpus()[0].model, cores: os.cpus().length, system: `${os.platform()} ${os.release()}` },
    project,
    minutes,
    sessions: SESSIONS,
    start,
    idle,
    busy: writing.screen,
    server: writing.server,
    after: { openTasks, settingsOneWide: wide, settingsTasks: wideTasks, memory: await chrome.memory() },
  };
}

/** One line per figure, to read in a terminal. */
function print(result: Awaited<ReturnType<typeof measure>>) {
  for (const [section, value] of Object.entries(result)) {
    if (typeof value !== 'object') { console.log(`${section}: ${value}`); continue; }
    console.log(`${section}:`);
    for (const [name, figure] of Object.entries(value)) {
      if (name === 'syncCalls') for (const call of figure as object[]) console.log(`  syncCall ${JSON.stringify(call)}`);
      else console.log(`  ${name}: ${JSON.stringify(figure)}`);
    }
  }
}

function options() {
  const { values } = parseArgs({ options: { project: { type: 'string' }, minutes: { type: 'string', default: '1' }, json: { type: 'string' } } });
  const project = path.resolve(values.project ?? path.join(import.meta.dirname, '..', '..'));
  const minutes = Number(values.minutes);
  if (Number.isNaN(minutes) || minutes <= 0) throw new Error('--minutes takes a number above 0');
  if (!['server/Cargo.toml', 'server/index.ts'].some((file) => existsSync(path.join(project, file))) || !existsSync(path.join(project, 'node_modules'))) throw new Error(`${project} is not a checkout with its dependencies installed (npm ci)`);
  if (process.platform === 'win32') throw new Error('the bench runs on macOS and Linux');
  return { project, minutes, json: values.json };
}

function optionsOrLeave() {
  try {
    return options();
  } catch (error) {
    console.error(`${(error as Error).message}\nusage: node scripts/bench/screen.ts [--project <folder>] [--minutes 1] [--json out.json]`);
    process.exit(1);
  }
}

const { project, minutes, json } = optionsOrLeave();
const here = throwaway();
try {
  const result = await measure(here, project, minutes);
  print(result);
  if (json) writeFileSync(json, `${JSON.stringify(result, null, 2)}\n`);
} catch (error) {
  // after Ctrl+C everything fails at once: that is no news
  if (!here.interrupted()) console.error(error);
  process.exitCode = 1;
} finally {
  await here.remove();
}
// the sockets to what was stopped would hold the process open
if (!here.interrupted()) process.exit();
