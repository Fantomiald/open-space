// The server the bench measures: the checkout's own, on free ports and on the made up data, with the probe inside.
import type { ChildProcess } from 'node:child_process';
import { once } from 'node:events';
import { writeFileSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { WebSocket } from 'ws';
import { findChrome } from '../../server/browser.ts';
import { until } from './chrome.ts';
import type { ServerNumbers } from './probe.ts';
import type { Seeded } from './seed.ts';
import { STAMP } from './stamp.ts';
import type { Throwaway } from './throwaway.ts';

async function freePort() {
  const probe = net.createServer().listen(0, '127.0.0.1');
  await once(probe, 'listening');
  const { port } = probe.address() as net.AddressInfo;
  probe.close();
  return port;
}

async function ask(server: ChildProcess, message: 'bench:start' | 'bench:read') {
  const answer = once(server, 'message', { signal: AbortSignal.timeout(30_000) });
  server.send(message);
  return (await answer)[0] as unknown;
}

/**
 * The Chrome the server opens for a session. On macOS, one that leaves the keychain alone: under a made up HOME there is
 * none, so Chrome asks for one on the screen and loads no page until it is answered.
 */
export function chromeOf(root: string, env: NodeJS.ProcessEnv): { OFFICE_CHROME?: string } {
  const chrome = findChrome(env);
  if (!chrome) return {};
  if (process.platform !== 'darwin') return { OFFICE_CHROME: chrome };
  const wrapper = path.join(root, 'chrome-without-keychain');
  const quoted = chrome.replaceAll("'", String.raw`'\''`);
  writeFileSync(wrapper, `#!/bin/sh\nexec '${quoted}' --use-mock-keychain "$@"\n`, { mode: 0o755 });
  return { OFFICE_CHROME: wrapper };
}

/** `maxLive`: the server's OFFICE_MAX_LIVE; null leaves it out, so the limit of the settings counts. */
export async function startServer(here: Throwaway, project: string, data: Seeded, maxLive: string | null = '20') {
  const [port, hooks, mods] = [await freePort(), await freePort(), await freePort()];
  // nothing of the caller's environment, so nothing of theirs is read, and no real agent on the PATH is started
  const env = {
    PATH: [path.dirname(process.execPath), '/usr/bin', '/bin'].join(path.delimiter),
    HOME: path.join(here.root, 'home'), TMPDIR: path.join(here.root, 'tmp'),
    PORT: String(port), OFFICE_HOOKS_PORT: String(hooks), OFFICE_MODS_PORT: String(mods),
    OFFICE_DIR: data.office, OFFICE_ROOTS: data.roots, ...(maxLive === null ? {} : { OFFICE_MAX_LIVE: maxLive }),
    CLAUDE_BIN: path.join(import.meta.dirname, 'fake-claude.ts'), ...chromeOf(here.root, process.env),
  };
  const from = performance.now();
  let startedMs: number | undefined;
  const link = /http:\S+pair\?secret=\S+/;
  const server = here.run(process.execPath, ['--import', pathToFileURL(path.join(import.meta.dirname, 'probe.ts')).href, 'server/index.ts'], { cwd: project, env, stdio: ['ignore', 'pipe', 'pipe', 'ipc'] });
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
  return {
    port,
    pair,
    pid: server.pid!,
    startedMs: startedMs!,
    start: () => ask(server, 'bench:start'),
    read: async () => await ask(server, 'bench:read') as ServerNumbers,
  };
}

/** A second client of the server, as another window: it asks for the writing, and times what comes back. */
export async function connectDesk(port: number, cookie: string) {
  const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`, { headers: { cookie, origin: `http://127.0.0.1:${port}` }, maxPayload: 256_000_000 });
  await once(socket, 'open');
  const seen = new Set<string>();
  const heard = { messages: 0, writers: new Set<string>(), delays: [] as number[], lastEventAt: 0 };
  socket.on('message', (data) => {
    const text = String(data);
    const message = JSON.parse(text) as { t: string; sessionId?: string };
    heard.messages++;
    if (message.t !== 'ev') return;
    heard.writers.add(message.sessionId!);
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
      heard.writers.clear();
      heard.delays.length = 0;
    },
  };
}
