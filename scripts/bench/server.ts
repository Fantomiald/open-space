// The server the bench measures: the checkout's own, on free ports and on the made up data.
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { WebSocket } from 'ws';
import { until } from './chrome.ts';
import type { Seeded } from './seed.ts';
import { cpuSecondsBetween, megabytes, readProcesses } from './speed/processes.ts';
import { STAMP } from './stamp.ts';
import type { Throwaway } from './throwaway.ts';

export async function freePort() {
  const probe = net.createServer().listen(0, '127.0.0.1');
  await once(probe, 'listening');
  const { port } = probe.address() as net.AddressInfo;
  probe.close();
  return port;
}

/**
 * The program of a checkout whose server is in Rust, where `node scripts/server.ts app` lays it; null for a checkout
 * whose server is still TypeScript, as an older base is.
 */
export function programOf(project: string): string | null {
  if (!existsSync(path.join(project, 'server/Cargo.toml'))) return null;
  return path.join(project, 'out', 'native', `${process.platform}-${process.arch}`, 'atrium-server');
}

/** Counts what the server takes from its `start` to its `read`. */
function meter(pid: number) {
  const take = () => ({ at: performance.now(), processes: readProcesses(pid, { group: false }) });
  let from = take();
  return {
    start() { from = take(); },
    read() {
      const to = take();
      const cpuPercent = cpuSecondsBetween(from.processes, to.processes) / ((to.at - from.at) / 1000) * 100;
      return { cpuPercent: Math.round(cpuPercent * 10) / 10, rssMB: megabytes(to.processes) };
    },
  };
}

/** `maxLive`: the server's OFFICE_MAX_LIVE; null leaves it out, so the limit of the settings counts. */
export async function startServer(here: Throwaway, project: string, data: Seeded, maxLive: string | null = '20', program = programOf(project)) {
  const [port, hooks, mods] = [await freePort(), await freePort(), await freePort()];
  // nothing of the caller's environment, so nothing of theirs is read, and no real agent on the PATH is started
  const env = {
    PATH: [path.dirname(process.execPath), '/usr/bin', '/bin'].join(path.delimiter),
    HOME: path.join(here.root, 'home'), TMPDIR: path.join(here.root, 'tmp'),
    PORT: String(port), OFFICE_HOOKS_PORT: String(hooks), OFFICE_MODS_PORT: String(mods),
    OFFICE_DIR: data.office, OFFICE_ROOTS: data.roots, ...(maxLive === null ? {} : { OFFICE_MAX_LIVE: maxLive }),
    CLAUDE_BIN: path.join(import.meta.dirname, 'fake-claude.ts'),
  };
  const from = performance.now();
  let startedMs: number | undefined;
  const link = /http:\S+pair\?secret=\S+/;
  const server = here.run(program ?? process.execPath, program ? [] : ['server/index.ts'], { cwd: project, env, stdio: ['ignore', 'pipe', 'pipe'] });
  let said = '';
  const hear = (chunk: Buffer) => {
    said = `${said}${chunk.toString()}`.slice(-10_000);
    // here and not where it is awaited, which looks every 100 ms
    if (link.test(said)) startedMs ??= performance.now() - from;
  };
  server.stdout!.on('data', hear);
  server.stderr!.on('data', hear);
  const pair = await until('the server to print its link', 60, () => {
    if (server.exitCode !== null) throw new Error(`the server stopped:\n${said}`);
    return link.exec(said)?.[0];
  });
  let counting: ReturnType<typeof meter> | undefined;
  return {
    port,
    pair,
    pid: server.pid!,
    startedMs: startedMs!,
    start: () => { counting = meter(server.pid!); },
    read: () => counting!.read(),
  };
}

const LINES = new Set(['start', 'say', 'act', 'act_done', 'end']);

/** A second client of the server, as another window: it asks for the writing, and times what comes back. */
export async function connectDesk(port: number, cookie: string) {
  const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`, { headers: { cookie, origin: `http://127.0.0.1:${port}` }, maxPayload: 256_000_000 });
  await once(socket, 'open');
  const seen = new Set<string>();
  // lines: what a conversation shows of the writing; states and partial words depend on timing, these do not
  const heard = { messages: 0, lines: 0, writers: new Set<string>(), ended: new Set<string>(), delays: [] as number[], lastEventAt: 0 };
  socket.on('message', (data) => {
    const text = String(data);
    const message = JSON.parse(text) as { t: string; sessionId?: string; ev?: { k: string } };
    heard.messages++;
    if (message.t !== 'ev') return;
    heard.writers.add(message.sessionId!);
    if (LINES.has(message.ev?.k ?? '')) heard.lines++;
    if (message.ev?.k === 'end') heard.ended.add(message.sessionId!);
    heard.lastEventAt = Date.now();
    const at = STAMP.exec(text)?.[1];
    // the same call comes again in later messages: its first one counts
    if (at && !seen.has(`${message.sessionId} ${at}`)) {
      seen.add(`${message.sessionId} ${at}`);
      heard.delays.push(Date.now() - Number(at));
    }
  });
  return {
    heard,
    send: (message: object) => socket.send(JSON.stringify(message)),
    /** Counts again from now on. */
    reset() {
      heard.messages = 0;
      heard.lines = 0;
      heard.ended.clear();
      heard.writers.clear();
      heard.delays.length = 0;
    },
  };
}
