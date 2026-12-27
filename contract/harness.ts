// A server started and spoken to from the outside only, as a page does: nothing here knows how it is written, so the
// same tests judge any server. SNOWKITE_SERVER_CMD: the command to run instead of the program `npm run contract` builds.
import { type ChildProcess, spawn } from 'node:child_process';
import { randomInt } from 'node:crypto';
import { EventEmitter, once } from 'node:events';
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, realpathSync, writeFileSync } from 'node:fs';
import { rm } from 'node:fs/promises';
import net from 'node:net';
import path from 'node:path';
import type { TestContext } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { WebSocket } from 'ws';
import { until } from '../scripts/bench/chrome.ts';
import { throwaway } from '../scripts/bench/throwaway.ts';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { claudeBin, systemPath, WINDOWS } from './stand-in.ts';

export { until };

const PROJECT = path.dirname(import.meta.dirname);
/** the server under test */
export const COMMAND = process.env.SNOWKITE_SERVER_CMD || path.join(PROJECT, 'server', 'target', 'debug', 'snowkite-server');
const WAIT_SECONDS = 30;
const LINK = /http:\S+pair\?secret=\S+/;
const ID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const DATE = /\d{4}-\d\d-\d\dT[\d:.]+(?:Z|[+-]\d\d:\d\d)?/g;
/** one folder for the whole test file, removed with every server in it however the run ends */
const here = throwaway();

// the ports of servers and, this much higher, the one that reserves each
const PORTS = 20_000, RESERVE = 6000;

/** A listener on `port` of this computer; null when it is in use, or one Windows keeps for itself. */
async function listening(port: number): Promise<net.Server | null> {
  const server = net.createServer().listen(port, '127.0.0.1');
  return once(server, 'listening').then(() => server, () => null);
}

/**
 * Whether `port` is now this process's to give to a server: no other test process is given it before this one ends, and
 * the system frees the reservation however it ends.
 */
export async function claim(port: number): Promise<boolean> {
  const reservation = await listening(port + RESERVE);
  if (!reservation) return false;
  reservation.unref();
  const probe = await listening(port);
  probe?.close();
  return probe !== null;
}

/**
 * A port for a server to bind later. Never one the system hands out by itself (from 32768 up on Linux, from 49152 on macOS
 * and Windows): asked for any port, another test or an outgoing connection could take it before the server does.
 */
async function freePort(): Promise<number> {
  for (;;) {
    const port = randomInt(PORTS, PORTS + RESERVE);
    if (await claim(port)) return port;
  }
}

/** `value` with what changes from a run to the next replaced: ids (the same one by the same name), dates, durations, and `replaced`. */
export function stable(value: unknown, replaced: Record<string, string> = {}): unknown {
  const ids = new Map<string, string>();
  // the longest first: a folder's real path holds the other one (/private/var, /var)
  const pairs = Object.entries(replaced).sort(([a], [b]) => b.length - a.length);
  const named = (id: string) => ids.get(id) ?? ids.set(id, `<id${ids.size + 1}>`).get(id)!;
  // a path under a replaced folder is written the Unix way, whatever the system
  const slashed = (from: string) => (WINDOWS ? from.replace(/<root>[^\s"']*/g, (under) => under.replaceAll('\\', '/')) : from);
  const text = (from: string) => slashed(pairs.reduce((done, [volatile, name]) => done.replaceAll(volatile, name), from)).replace(DATE, '<time>').replace(ID, named);
  const walk = (item: unknown, key: string): unknown => {
    if (typeof item === 'string') return text(item);
    if (typeof item === 'number') {
      if (key === 'ms') return '<ms>';
      return item >= 1e12 ? '<time>' : replaced[String(item)] ?? item;
    }
    if (Array.isArray(item)) return item.map((inner) => walk(inner, key));
    if (item === null || typeof item !== 'object') return item;
    return Object.fromEntries(Object.entries(item).map(([name, inner]) => [name, walk(inner, name)]));
  };
  return walk(value, '');
}

/** Whether `value` holds all that `shape` says, whatever else it holds. */
function shaped(value: unknown, shape: unknown): boolean {
  if (shape === null || typeof shape !== 'object') return value === shape;
  if (value === null || typeof value !== 'object') return false;
  return Object.entries(shape).every(([key, inner]) => shaped((value as Record<string, unknown>)[key], inner));
}

export type Page = Awaited<ReturnType<typeof open>>;

/** How a page connects, when not as a browser of this computer does: its headers, and the query of its address. */
export interface As { headers: Record<string, string>; query?: string }

/** A page's connection. `said`: the server's output, for the message of a wait that fails. */
async function open(port: number, { headers, query = '' }: As, said: () => string) {
  const socket = new WebSocket(`ws://127.0.0.1:${port}/ws${query}`, { headers, maxPayload: 256_000_000 });
  const messages: ServerMessage[] = [];
  const news = new EventEmitter();
  let closed = false;
  socket.on('message', (data) => {
    messages.push(JSON.parse(String(data)) as ServerMessage);
    news.emit('news');
  });
  socket.on('close', () => {
    closed = true;
    news.emit('news');
  });
  // an upgrade refused is the caller's to catch: this rejects
  await once(socket, 'open', { signal: AbortSignal.timeout(WAIT_SECONDS * 1000) });
  // 'close' follows, and tells whoever waits
  socket.on('error', (error) => console.error('websocket:', error.message));

  return {
    messages,
    close: () => socket.terminate(),
    /** Sends, and gives where the messages that answer it start. */
    send(message: ClientMessage) {
      const from = messages.length;
      socket.send(JSON.stringify(message));
      return from;
    },
    /** The first message from `from` on of this type and shape, waited for if it has not come. */
    async wait<T extends ServerMessage['t']>(t: T, shape: object = {}, from = 0) {
      const wanted = { ...shape, t };
      const signal = AbortSignal.timeout(WAIT_SECONDS * 1000);
      const failed = (why: string) => {
        const heard = messages.slice(from).map((message) => (message.t === 'ev' ? JSON.stringify(message.ev) : message.t)).slice(-15);
        return new Error(`${why} a message like ${JSON.stringify(wanted)}\nheard: ${heard.join('\n  ')}\nthe server printed:\n${said().slice(-2000)}`);
      };
      let at = from;
      for (;;) {
        for (; at < messages.length; at++) {
          if (shaped(messages[at], wanted)) return messages[at] as Extract<ServerMessage, { t: T }>;
        }
        if (closed) throw failed('the connection closed before');
        await once(news, 'news', { signal }).catch(() => { throw failed(`${WAIT_SECONDS} s without`); });
      }
    },
  };
}

export interface Options {
  /** the server's command, split by a shell, run from the repository */
  command?: string;
  /** more of its environment, over what it gets */
  env?: NodeJS.ProcessEnv;
  /**
   * A file that takes the server's error output, from its folder when not absolute. Not a redirect of `command`: Windows
   * reads one with cmd, and a program started by cmd as these are started prints its link where nothing hears it.
   */
  errors?: string;
  /** writes what its folders must hold before it starts; OFFICE_DIR already has settings.json */
  prepare?: (folders: { office: string; roots: string; work: string; home: string }) => void;
}

export type Server = Awaited<ReturnType<typeof start>>;

// longer than the server waits before it writes sessions.json
const SAVED_MS = 6000;
/** Windows cannot ask a program to end, only kill it: what the server writes a moment later is given that moment first. */
export const beforeStop = (signal: NodeJS.Signals = 'SIGTERM') => (WINDOWS && signal !== 'SIGKILL' ? sleep(SAVED_MS) : undefined);

/** A server on folders and ports of its own, stopped and removed when the test `t` ends. */
export async function start(t: Pick<TestContext, 'after'>, { command = COMMAND, env = {}, errors, prepare }: Options = {}) {
  const root = mkdtempSync(path.join(here.root, 'server-'));
  const home = path.join(root, 'home'), tmp = path.join(root, 'tmp'), office = path.join(root, 'office'), roots = path.join(root, 'work');
  const work = path.join(roots, 'app');
  for (const folder of [home, tmp, office, work]) mkdirSync(folder, { recursive: true });
  // past the welcome, and no notification of the computer's own
  writeFileSync(path.join(office, 'settings.json'), JSON.stringify({ onboarded: true, onboarding: 2, notifications: false, language: 'en', autoTag: false, roots: [roots], defaultFolder: work }));
  prepare?.({ office, roots, work, home });
  const port = await freePort(), hooksPort = await freePort(), modsPort = await freePort();
  // the Mac's apps are never the real ones
  const fakeMac = path.join(PROJECT, 'server', 'fixtures', 'fake-computer.mjs');
  // nothing of the caller's environment, so nothing of theirs is read, and Claude Code is the stand-in
  const environment: NodeJS.ProcessEnv = {
    PATH: systemPath(),
    HOME: home, USERPROFILE: home, TMPDIR: tmp, TEMP: tmp, TMP: tmp, SystemRoot: process.env.SystemRoot, ComSpec: process.env.ComSpec, PATHEXT: process.env.PATHEXT,
    PORT: String(port), OFFICE_HOOKS_PORT: String(hooksPort), OFFICE_MODS_PORT: String(modsPort),
    OFFICE_DIR: office, OFFICE_ROOTS: roots,
    CLAUDE_BIN: path.join(import.meta.dirname, 'fake-claude.ts'),
    OFFICE_COMPUTER_DRIVER: fakeMac, OFFICE_COMPUTER_WATCH: fakeMac,
    ...env,
  };
  // the stand-ins as Windows runs them
  if (WINDOWS) {
    environment.CLAUDE_BIN = claudeBin(environment.CLAUDE_BIN!, root);
    if (environment.OFFICE_TAILSCALE) environment.OFFICE_TAILSCALE = environment.OFFICE_TAILSCALE.replace(/\.ts$/, '.cmd');
  }

  let child: ChildProcess | undefined;
  let printed = '';
  const pages: Page[] = [];
  t.after(async () => {
    for (const page of pages) page.close();
    if (child) await here.stop(child);
    // not rmSync, which tries again no refusal of Windows for a folder still held
    await rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  });

  /** Starts the command and gives the link it prints once it listens. */
  async function launch() {
    printed = '';
    let ended: string | undefined;
    const to = errors === undefined ? 'pipe' : openSync(path.resolve(root, errors), 'a');
    const options = { cwd: PROJECT, env: environment, stdio: ['ignore', 'pipe', to] } satisfies Parameters<typeof spawn>[2];
    // exec: the shell becomes the server, so that a signal reaches the server itself
    // Windows has no exec: a program named alone is started itself, so that it is the one signalled
    child = WINDOWS ? here.run(command, [], { ...options, shell: !existsSync(command) && !existsSync(`${command}.exe`) }) : here.run('/bin/sh', ['-c', `exec ${command}`], options);
    // the program has its own handle on the file
    if (typeof to === 'number') closeSync(to);
    const hear = (chunk: Buffer) => { printed = `${printed}${chunk.toString()}`.slice(-10_000); };
    child.stdout!.on('data', hear);
    child.stderr?.on('data', hear);
    child.once('close', (code, signal) => { ended = String(code ?? signal); });
    return until('the server to print its link', 60, () => {
      if (ended !== undefined) throw new Error(`the server ended (${ended})`);
      return LINK.exec(printed)?.[0];
    }).catch((error: Error) => { throw new Error(`${error.message}\n${command} printed:\n${printed}`); });
  }

  const paired = await fetch(await launch(), { redirect: 'manual', signal: AbortSignal.timeout(WAIT_SECONDS * 1000) });
  const cookie = paired.headers.getSetCookie()[0]?.split(';')[0];
  if (!cookie) throw new Error(`the printed link answered ${paired.status} and gave no cookie`);

  const volatile = { [root]: '<root>', [realpathSync(root)]: '<root>', [port]: '<port>', [hooksPort]: '<hooksPort>', [modsPort]: '<modsPort>' };

  return {
    root, office, roots, work, home, port, hooksPort, modsPort, cookie,
    pid: () => child!.pid!,
    stable: (value: unknown) => stable(value, volatile),
    /** A page that connects now: its first message is `hello`. `as`: another computer's or a phone's headers. */
    async connect(as: As = { headers: { cookie, origin: `http://127.0.0.1:${port}` } }) {
      const page = await open(port, as, () => printed);
      pages.push(page);
      return page;
    },
    /** Stops the server with `signal` and starts it again on the same folders and ports. The cookie stays. */
    async restart(signal: NodeJS.Signals = 'SIGTERM') {
      await beforeStop(signal);
      await here.stop(child!, signal);
      await launch();
    },
  };
}
