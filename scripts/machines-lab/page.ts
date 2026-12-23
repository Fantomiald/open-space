// A page of the laptop, for the lab: the same WebSocket, and the thread of a session kept as the page keeps it
// (src/state/log.ts). The thread outlives the page, as a tab's does when its server restarts.
import { once } from 'node:events';
import { setTimeout as sleep } from 'node:timers/promises';
import { WebSocket } from 'ws';
import { SESSION_COOKIE } from '../../server/security.ts';
import type { MachineInfo, MachineLinking } from '../../shared/machines.ts';
import type { ClientMessage, LoggedEvent, ServerMessage, SessionInfo } from '../../shared/protocol.ts';
import { appendLive, mergeLog } from '../../src/state/log.ts';

export class Thread {
  events: LoggedEvent[] = [];
  readonly sessionId: string;

  constructor(sessionId: string) {
    this.sessionId = sessionId;
  }

  /** what asks for everything after the last event held */
  ask(after = this.events.at(-1)?.seq ?? 0): ClientMessage {
    return { t: 'log', sessionId: this.sessionId, after };
  }

  /** Takes in a message of the server; what to ask it then, or null. */
  hear(message: ServerMessage): ClientMessage | null {
    if (message.t === 'machine') return message.sessions.some((session) => session.id === this.sessionId) ? this.ask() : null;
    if ((message.t !== 'ev' && message.t !== 'log') || message.sessionId !== this.sessionId) return null;
    if (message.t === 'log') {
      this.events = mergeLog(this.events, message.events);
      return null;
    }
    const result = appendLive(this.events, { seq: message.seq, at: message.at, ev: message.ev });
    if (result.kind === 'appended') this.events = result.log;
    return result.kind === 'gap' ? this.ask(result.after) : null;
  }
}

export async function openPage(port: number, secret: string, thread?: Thread) {
  const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`, { headers: { cookie: `${SESSION_COOKIE}=${secret}`, origin: `http://127.0.0.1:${port}` }, maxPayload: 256_000_000 });
  const sessions = new Map<string, SessionInfo>();
  const state: { machines: Omit<MachineInfo, 'address'>[]; linking: MachineLinking | null; complaint?: string } = { machines: [], linking: null };
  const send = (message: object) => socket.send(JSON.stringify(message));
  /** the machines this page's own link has heard: until then the server refuses what this page sends them */
  const heard = new Set<string>();
  const keep = (list: SessionInfo[]) => { for (const session of list) sessions.set(session.id, session); };
  socket.on('message', (data) => {
    const message = JSON.parse(String(data)) as ServerMessage;
    if (message.t === 'hello') state.machines = message.machines ?? [];
    else if (message.t === 'machines') Object.assign(state, { machines: message.machines, linking: message.linking });
    else if (message.t === 'machine') { heard.add(message.id); keep(message.sessions); }
    else if (message.t === 'session') keep([message.session]);
    else if (message.t === 'toast' && message.kind === 'error') state.complaint = message.text;
    const ask = thread?.hear(message);
    if (ask) send(ask);
  });
  await once(socket, 'open', { signal: AbortSignal.timeout(10_000) });

  return {
    state,
    sessions,
    send,
    /** Follows a session from here on. */
    follow(followed: Thread) {
      thread = followed;
      send(followed.ask());
    },
    close: () => socket.terminate(),
    /** The machine is online for this page: the server holds a link for each page, beside the one that tells its state. */
    linked() {
      const [machine] = state.machines;
      return machine?.state === 'online' && heard.has(machine.id) ? machine.id : false;
    },
    /** The first thing `pick` finds; fails after `seconds`, saying what was waited for and what the server complained of. */
    async until<T>(what: string, seconds: number, pick: () => T | undefined | false): Promise<T> {
      const end = Date.now() + seconds * 1000;
      for (;;) {
        const found = pick();
        if (found !== undefined && found !== false) return found;
        if (socket.readyState !== WebSocket.OPEN) throw new Error(`the laptop's server hung up while waiting for ${what}`);
        if (Date.now() > end) {
          const machine = `the machine is ${state.machines[0]?.state ?? 'not linked'}`;
          const said = state.complaint ? `, the server said: ${state.complaint}` : '';
          throw new Error(`waited ${seconds} s for ${what}: ${machine}${said}`);
        }
        await sleep(100);
      }
    },
  };
}
export type Page = Awaited<ReturnType<typeof openPage>>;
