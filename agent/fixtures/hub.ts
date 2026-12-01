// The hub's end of a daemon connection, for tests: frames sent as lines, frames received kept in order.
import net from 'node:net';
import type { Readable, Writable } from 'node:stream';
import { AGENT_PROTOCOL, type DaemonFrame, type HubFrame } from '../../shared/agent-protocol.ts';

export class TestHub {
  frames: DaemonFrame[] = [];
  closed: Promise<void>;
  private output: Writable;
  private waiters: { match: (frame: DaemonFrame) => boolean; resolve: (frame: DaemonFrame) => void }[] = [];

  constructor(input: Readable, output: Writable) {
    this.output = output;
    let rest = '';
    input.setEncoding('utf8');
    input.on('data', (chunk: string) => {
      const lines = (rest + chunk).split('\n');
      rest = lines.pop() ?? '';
      for (const line of lines) {
        const frame = JSON.parse(line) as DaemonFrame;
        this.frames.push(frame);
        const ready = this.waiters.filter((waiter) => waiter.match(frame));
        this.waiters = this.waiters.filter((waiter) => !ready.includes(waiter));
        for (const waiter of ready) waiter.resolve(frame);
      }
    });
    this.closed = new Promise((resolve) => input.on('close', () => resolve()));
  }

  /** Connects to a daemon's socket and, unless told otherwise, says hello and waits for the welcome. */
  static async connect(socketPath: string, protocol: number | null = AGENT_PROTOCOL): Promise<TestHub> {
    const socket = net.connect(socketPath);
    await new Promise((resolve, reject) => { socket.once('connect', resolve); socket.once('error', reject); });
    const hub = new TestHub(socket, socket);
    if (protocol !== null) {
      hub.send({ t: 'hello', protocol });
      if (protocol === AGENT_PROTOCOL) await hub.next((frame) => frame.t === 'welcome');
    }
    return hub;
  }

  send(frame: HubFrame) { this.sendRaw(`${JSON.stringify(frame)}\n`); }

  sendRaw(text: string) { this.output.write(text); }

  /** The first frame received (already, or later) that matches. */
  next(match: (frame: DaemonFrame) => boolean, timeoutMs = 10_000): Promise<DaemonFrame> {
    const found = this.frames.find(match);
    if (found) return Promise.resolve(found);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('no such frame came')), timeoutMs);
      this.waiters.push({ match, resolve: (frame) => { clearTimeout(timer); resolve(frame); } });
    });
  }

  /** The `msg` frames of a session whose claude line has this type (and, for a result, this text). */
  messages(sid: string, type?: string) {
    return this.frames.filter((frame) => frame.t === 'msg' && frame.sid === sid && (type === undefined || JSON.parse(frame.line).type === type)) as Extract<DaemonFrame, { t: 'msg' }>[];
  }

  async close() {
    this.output.end();
    (this.output as net.Socket).destroy?.();
    await this.closed;
  }
}

/** A user message as the hub writes it. */
export const userLine = (text: string) => JSON.stringify({ type: 'user', message: { role: 'user', content: text } });

/** Waits until `check` holds, for what has no event to wait on (a file another process writes). */
export async function until(check: () => boolean, timeoutMs = 10_000) {
  for (const start = Date.now(); !check();) {
    if (Date.now() - start > timeoutMs) throw new Error('timed out');
    await new Promise((resolve) => setTimeout(resolve, 20));
  }
}
