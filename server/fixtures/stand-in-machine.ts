// A machine for the tests of the laptop's side: the real web server, devices, scope and once-only filter, wired as
// index.ts wires them, with sessions that are only a list of events. A relay stands between the two, to cut the link or
// to have it swallow what goes through, as a sleeping computer's does.
import { randomUUID } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import type { WebSocket } from 'ws';
import { CAPABILITIES } from '../../shared/capabilities.ts';
import type { LoggedEvent, ServerMessage, SessionInfo } from '../../shared/protocol.ts';
import { computerMay, computerScope, shownTo, type Caller } from '../computer-scope.ts';
import { DEFAULT_DEVICE_PERMISSIONS } from '../../shared/devices.ts';
import { Devices } from '../devices.ts';
import { createWebServer } from '../http.ts';
import { parseClientMessage } from '../messages.ts';
import { resolveInside } from '../paths.ts';
import { Once } from '../once.ts';
import { allowPhone, loopbackPolicy } from '../security.ts';
import { DEFAULT_PREFERENCES } from '../settings.ts';

export const HOST = 'box.example.ts.net';
export const ADDRESS = `https://${HOST}`;

/** A session as the server tells it, with what its required fields need. */
export const session = (id: string, more: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: 'Lina', cwd: '/home/lina/work', model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: 1, createdAt: 1, turns: 0,
  permissions: [], subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 0, ...more,
});

const listen = (server: net.Server) => new Promise<number>((resolve) => server.listen(0, '127.0.0.1', () => resolve((server.address() as net.AddressInfo).port)));

export async function standInMachine() {
  const base = mkdtempSync(path.join(os.tmpdir(), 'stand-in-machine-'));
  const devices = new Devices({ file: null });
  const sessions = new Map<string, { info: SessionInfo; events: LoggedEvent[] }>();
  /** what each `send` it applied said */
  const applied: string[] = [];
  /** every message it got, as it arrived */
  const arrived: { t: string; mid?: string }[] = [];
  const sockets = new Set<WebSocket>();
  /** by terminal id: the connections that show the tab */
  const attached = new Map<string, Set<WebSocket>>();
  let once = new Once();
  let boot: string = randomUUID();
  const overrides: { version: string; capabilities: readonly string[] } = { version: '2.6.2', capabilities: CAPABILITIES };
  let connections = 0;

  const policy = loopbackPolicy([0], 'test-secret');
  allowPhone(policy, HOST);

  function onConnection(socket: WebSocket, principal: Caller) {
    connections++;
    const deviceId = principal.kind === 'device' ? principal.deviceId : '';
    const caller: Caller = { ...principal, computer: true };
    const send = (message: ServerMessage) => {
      const shown = shownTo(caller, message, DEFAULT_DEVICE_PERMISSIONS);
      if (shown) socket.send(JSON.stringify(shown));
    };
    sockets.add(socket);
    socket.on('close', () => { sockets.delete(socket); for (const shown of attached.values()) shown.delete(socket); });
    socket.on('message', (data) => {
      const raw = JSON.parse(String(data)) as { t: string; mid?: string };
      arrived.push(raw);
      const message = parseClientMessage(raw);
      void once.apply(deviceId, raw, () => {
        if (!message || !computerMay(message)) return;
        if (message.t === 'send') applied.push(message.text);
        if (message.t === 'terminalAttach') attached.set(message.terminalId, (attached.get(message.terminalId) ?? new Set()).add(socket));
        if (message.t === 'unlinkMe') { devices.revoke(deviceId); socket.terminate(); }
        if (message.t === 'log') {
          const found = sessions.get(message.sessionId);
          if (found) send({ t: 'log', sessionId: message.sessionId, events: found.events.filter((event) => event.seq > message.after), truncated: false });
        }
      }, (mid) => send({ t: 'took', mid }));
    });
    send({
      t: 'hello', claude: { found: true, version: '2.1.0' }, roots: ['/home/lina/work'], sessions: [...sessions.values()].map((each) => each.info),
      commands: [], folderCommands: {}, models: [{ value: 'default', label: 'Default', efforts: [] }], quota: null, build: 'dev', capabilities: [...overrides.capabilities], crew: [],
      preferences: DEFAULT_PREFERENCES, onboarded: true, rootsLocked: false, claudeDefaults: { current: {}, outputStyles: [] }, appUpdate: null, browsers: {}, browserAvailable: false,
      device: { id: deviceId, name: 'laptop', scope: computerScope() }, version: overrides.version, boot,
    });
  }

  const web = createWebServer({
    policy, distDir: base, soundsDir: base, attachmentsDir: base, uploadsDir: base, dev: false, devPort: 5174, log: () => {},
    onConnection,
    // every session works in the machine's folder
    sessionFile: (_sessionId, relative) => resolveInside(base, relative),
    devices: {
      authenticate: (cookie, via) => devices.authenticate(cookie, via)?.id ?? null,
      challenge: (id) => devices.challenge(id),
      proofValid: (id, proof) => devices.proofValid(id, proof),
      computer: (id) => devices.list().some((device) => device.id === id && device.kind === 'computer'),
      offerOpen: (via, kind) => devices.offerOpen(via, kind),
      link: (input, via, kind) => devices.link(input, via, kind),
      claim: (requestId, code, via) => devices.claim(requestId, code, via),
      trusted: () => false,
      linkTrusted: (name, publicKey, via) => devices.linkTrusted(name, publicKey, via),
      deny: () => false, allow: () => false, resubscribe: () => {},
    },
  });
  const port = await listen(web.server);

  const relayed = new Set<net.Socket>();
  let swallow = { up: false, down: false };
  let lumping = 0;
  const relay = net.createServer((near) => {
    const far = net.connect(port, '127.0.0.1');
    for (const socket of [near, far]) {
      relayed.add(socket);
      socket.on('error', () => {});
      // what is held still goes out before the other side is closed
      socket.on('close', () => { relayed.delete(socket); setTimeout(() => { near.destroy(); far.destroy(); }, lumping * 2); });
    }
    near.on('data', (chunk) => { if (!swallow.up) far.write(chunk); });
    let held: Buffer[] = [];
    far.on('data', (chunk: Buffer) => {
      if (swallow.down) return;
      if (!lumping) { near.write(chunk); return; }
      if (!held.length) setTimeout(() => { near.write(Buffer.concat(held)); held = []; }, lumping);
      held.push(chunk);
    });
  });
  const relayPort = await listen(relay);

  return {
    devices, sessions, applied, arrived,
    /** where its pictures, uploads and session files are */
    folder: base,
    get connections() { return connections; },
    /** what the laptop's side connects with, in place of TLS to the machine's name */
    dial: () => net.connect(relayPort, '127.0.0.1'),
    /** the link a `npm run machine -- link` would print */
    offer() {
      const offer = devices.createOffer('tailscale', 'computer')!;
      return `${ADDRESS}/computer#${offer.id}.${offer.code}`;
    },
    /** the user's yes on the request shown */
    approve(allow = true) {
      const request = devices.pairing()?.request;
      if (request) devices.decide(request.id, allow);
      return request;
    },
    add(info: SessionInfo) { sessions.set(info.id, { info, events: [] }); },
    /** an event of a session, kept and told to whoever is connected */
    emit(sessionId: string, text: string) {
      const found = sessions.get(sessionId)!;
      const event: LoggedEvent = { seq: found.events.length + 1, at: 1, ev: { k: 'say', who: 'chef', text } };
      found.events.push(event);
      for (const socket of sockets) socket.send(JSON.stringify({ t: 'ev', sessionId, ...event }));
    },
    /** output of a terminal, to who shows it */
    print(terminalId: string, data: string) { for (const socket of attached.get(terminalId) ?? []) socket.send(JSON.stringify({ t: 'terminalOutput', terminalId, data })); },
    /** whatever is given, as is: what a machine that is not to be trusted sends */
    raw(payload: string) { for (const socket of sockets) socket.send(payload); },
    cut() { for (const socket of relayed) socket.destroy(); },
    swallow(up: boolean, down: boolean) { swallow = { up, down }; },
    /** what the machine sends is held `ms` and arrives in one piece */
    lump(ms: number) { lumping = ms; },
    /** another run of the server: its devices stay, what it had of mids and its boot do not */
    restart() { once = new Once(); boot = randomUUID(); this.cut(); },
    speaks(version: string, capabilities: readonly string[]) { Object.assign(overrides, { version, capabilities }); },
    close() {
      this.cut();
      relay.close();
      web.server.close();
      web.server.closeAllConnections();
      rmSync(base, { recursive: true, force: true, maxRetries: 10 });
    },
  };
}

export type StandIn = Awaited<ReturnType<typeof standInMachine>>;

/** Waits until `ready` is true, or fails after ten seconds. */
export async function until(ready: () => unknown, what = 'what was waited for') {
  for (const end = Date.now() + 10_000; Date.now() < end;) {
    if (ready()) return;
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  throw new Error(`never happened: ${what}`);
}
