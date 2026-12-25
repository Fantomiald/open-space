// One WebSocket to a machine (server/machines.ts), from challenge to close, that comes back by itself. The nonce the
// machine gives is signed with the key made at pairing, then the socket is watched: a silent one (the other computer
// asleep) is dropped. What acts carries a `mid` the machine applies once (server/once.ts), and is kept until it says it
// took it: sent again, in order, to the same run of the machine only and not long after, else said not to have arrived. Everything that
// comes in goes through fromMachine, everything that leaves through toMachine (server/machine-messages.ts).
import { createPrivateKey, randomUUID, sign } from 'node:crypto';
import { WebSocket } from 'ws';
import type { Capability } from '../shared/capabilities.ts';
import type { MachineState } from '../shared/machines.ts';
import type { ClientMessage, TypedText } from '../shared/protocol.ts';
import { typedIn } from './messages.ts';
import { st } from './i18n/index.ts';
import { asArray, isJson, type Json } from './json.ts';
import { fromMachine, toMachine, type FromMachine } from './machine-messages.ts';
import { post, reach, type Dial, type Machine, type Machines } from './machines.ts';
import { DEVICE_COOKIE } from './security.ts';

const TIMING = { pingMs: 10_000, deadMs: 20_000, minRetryMs: 500, maxRetryMs: 15_000, staleMs: 5 * 60_000 };
/** what a machine must speak (shared/capabilities.ts) */
const NEEDED: readonly Capability[] = ['protocol-1', 'computer-1'];
/** reads, and what is of the moment only: never kept, never sent again */
const NOT_KEPT: ReadonlySet<ClientMessage['t']> = new Set<ClientMessage['t']>([
  'log', 'presence', 'directories', 'folderInfo', 'conversations', 'changes', 'previewRewind', 'git', 'gitFiles', 'pr', 'prFiles', 'branches', 'listFolder', 'readFile', 'findPaths', 'inspect',
  'terminalAttach', 'terminalDetach', 'terminalInput', 'terminalResize', 'browserInput',
]);
/** messages sent and not taken yet: past this, the machine is not taking them and no more are */
const MAX_KEPT = 500;
/** the sessions of a machine followed at once: a new one past this is not heard of */
export const MAX_SESSIONS = 1000;
/** the largest message read from a machine: a larger one ends the connection */
const MAX_FRAME = 32_000_000;

export interface LinkOptions {
  machines: Machines;
  id: string;
  /** the version of Atrium here, to say which side is behind */
  version: string;
  /** what the machine says, filtered; a `machine` snapshot comes first at each connection */
  onMessage: (message: FromMachine) => void;
  onState?: (state: MachineState) => void;
  dial?: Dial;
  timing?: Partial<typeof TIMING>;
}

export class MachineLink {
  state: MachineState = 'connecting';
  /** the version of Atrium on the machine, once it said one */
  version: string | undefined;
  /** when it last answered, ms */
  seenAt: number | undefined;
  private readonly options: LinkOptions;
  private readonly timing: typeof TIMING;
  private readonly closing = new AbortController();
  /** the connection, from its upgrade to its close */
  private socket: WebSocket | null = null;
  private retrying: NodeJS.Timeout | undefined;
  private tries = 0;
  /** the run of the machine what is kept was sent to */
  private boot: string | undefined;
  /** what acts and was not taken yet, by mid, in the order sent */
  private readonly kept = new Map<string, { payload: string; at: number }>();
  private readonly sessions = new Set<string>();

  constructor(options: LinkOptions) {
    this.options = options;
    this.timing = { ...TIMING, ...options.timing };
    void this.connect();
  }

  /**
   * Sends a message of the page to the machine; false when it was not: the machine is away (the page keeps the text),
   * the message is not one for it, or too many wait to be taken.
   */
  send(message: ClientMessage & { machine?: string }): boolean {
    const socket = this.socket;
    if (this.state !== 'online' || socket?.readyState !== WebSocket.OPEN) return false;
    const out = toMachine(this.options.id, message);
    if (!out) return false;
    if (NOT_KEPT.has(out.t)) {
      socket.send(JSON.stringify(out));
      return true;
    }
    if (this.kept.size >= MAX_KEPT) return false;
    const mid = randomUUID();
    const payload = JSON.stringify({ ...out, mid });
    this.kept.set(mid, { payload, at: Date.now() });
    socket.send(payload);
    return true;
  }

  /** Takes over what another link to the same run of the machine sent and does not know taken: applied once all the same (server/once.ts). */
  adopt(other: MachineLink) {
    if (this.boot === undefined || other.boot !== this.boot) return;
    for (const [mid, kept] of other.kept) {
      this.kept.set(mid, kept);
      if (this.state === 'online' && this.socket?.readyState === WebSocket.OPEN) this.socket.send(kept.payload);
    }
  }

  /** Tries at once instead of waiting out the back off. */
  retry() {
    if (!this.retrying) return;
    this.tries = 0;
    void this.connect();
  }

  /** Has the machine forget this computer, if it is there to hear it, and closes for good. */
  unlink() {
    this.send({ t: 'unlinkMe' });
    // closed after what was just sent, where terminating could drop it
    this.socket?.close();
    this.socket = null;
    this.close();
  }

  close() {
    this.closing.abort();
    clearTimeout(this.retrying);
    this.retrying = undefined;
    this.socket?.terminate();
    this.socket = null;
  }

  private async connect() {
    clearTimeout(this.retrying);
    this.retrying = undefined;
    const machine = this.options.machines.get(this.options.id);
    if (!machine?.cookie || !machine.key) {
      this.revoked();
      return;
    }
    const { signal } = this.closing;
    try {
      const challenge = await post(machine.address, '/device/challenge', { cookie: machine.cookie, dial: this.options.dial, signal, timeoutMs: this.timing.deadMs });
      if (signal.aborted) return;
      if (challenge.status === 401) {
        this.options.machines.revoke(machine.id);
        this.revoked();
        return;
      }
      const { nonce } = challenge.body;
      if (challenge.status !== 200 || typeof nonce !== 'string') {
        this.again();
        return;
      }
      this.open(machine, nonce);
    } catch {
      this.again();
    }
  }

  private open({ address, cookie, key }: Machine, nonce: string) {
    const { hostname } = new URL(address);
    const signature = sign('sha256', Buffer.from(nonce), { key: createPrivateKey({ key: { ...key! }, format: 'jwk' }), dsaEncoding: 'ieee-p1363' }).toString('base64url');
    const { dial } = this.options;
    const { pingMs, deadMs } = this.timing;
    const proof = encodeURIComponent(`${nonce}.${signature}`);
    const socket = new WebSocket(`wss://${hostname}/ws?proof=${proof}`, {
      ...reach(hostname), ...(dial ? { createConnection: dial as never } : {}), maxPayload: MAX_FRAME, handshakeTimeout: deadMs,
      headers: { Origin: address, Cookie: `${DEVICE_COOKIE}=${cookie}` },
    });
    this.socket = socket;
    const dead = setTimeout(() => socket.terminate(), deadMs);
    let ping: NodeJS.Timeout | undefined;
    let since = 0;
    // any byte heard: a long message on a slow link is no silence. Listened to only once `open`: before ws has its own
    // listener, a `data` one takes what came with the upgrade answer, the hello among it
    socket.on('upgrade', (response) => socket.once('open', () => response.socket.on('data', () => dead.refresh())));
    socket.on('open', () => { ping = setInterval(() => socket.ping(), pingMs); });
    socket.on('message', (data) => {
      if (this.socket !== socket) return;
      let raw: unknown;
      try { raw = JSON.parse(String(data)); } catch { return; }
      if (!isJson(raw)) return;
      if (raw.t === 'hello') {
        if (since === 0 && this.welcome(socket, raw)) since = Date.now();
      } else if (since === 0) return;
      else if (raw.t === 'took') {
        if (typeof raw.mid === 'string') this.kept.delete(raw.mid);
      } else {
        const message = fromMachine(this.options.id, raw);
        if (message && this.follows(message)) this.options.onMessage(message);
      }
    });
    // `close` follows every error
    socket.on('error', () => {});
    socket.on('close', () => {
      clearTimeout(dead);
      clearInterval(ping);
      if (this.socket !== socket) return;
      this.socket = null;
      // a connection that held starts the back off over; one that drops at once does not
      if (since && Date.now() - since >= this.timing.maxRetryMs) this.tries = 0;
      this.again();
    });
  }

  /** The machine's `hello`: whether it can be worked with. What was not taken goes again before anything newer. */
  private welcome(socket: WebSocket, hello: Json): boolean {
    this.seenAt = Date.now();
    this.version = typeof hello.version === 'string' ? hello.version : undefined;
    const capabilities = asArray(hello.capabilities);
    if (!NEEDED.every((name) => capabilities.includes(name))) {
      this.become((this.version ?? '').localeCompare(this.options.version, undefined, { numeric: true }) > 0 ? 'newer' : 'older');
      socket.close();
      return false;
    }
    const snapshot = fromMachine(this.options.id, hello);
    if (!snapshot || typeof hello.boot !== 'string') {
      socket.terminate();
      return false;
    }
    const restarted = this.boot !== undefined && this.boot !== hello.boot;
    this.boot = hello.boot;
    // hours later, a permission given or a message sent may no longer be what the user wants
    const lost = this.drop(({ at }) => restarted || Date.now() - at > this.timing.staleMs);
    for (const { payload } of this.kept.values()) socket.send(payload);
    this.become('online');
    if (this.follows(snapshot)) this.options.onMessage(snapshot);
    this.notArrived(lost);
    return true;
  }

  /** Whether what a machine says is passed on; the sessions it can make this computer hold are bounded. */
  private follows(message: FromMachine): boolean {
    if (message.t === 'machine') {
      message.sessions.length = Math.min(message.sessions.length, MAX_SESSIONS);
      this.sessions.clear();
      for (const { id } of message.sessions) this.sessions.add(id);
    } else if (message.t === 'session') {
      if (!this.sessions.has(message.session.id) && this.sessions.size >= MAX_SESSIONS) return false;
      this.sessions.add(message.session.id);
    } else if (message.t === 'forgotten') this.sessions.delete(message.sessionId);
    return true;
  }

  private drop(which: (kept: { at: number }) => boolean): string[] {
    const dropped = [...this.kept].filter(([, kept]) => which(kept));
    for (const [mid] of dropped) this.kept.delete(mid);
    return dropped.map(([, { payload }]) => payload);
  }

  /** Says what did not arrive; a page waiting for a session among them (SessionOptions.ref) is told by the last one's id. */
  private notArrived(lost: readonly string[]) {
    if (!lost.length) return;
    const messages = lost.map((payload) => JSON.parse(payload) as ClientMessage);
    const ref = messages.flatMap((message) => (message.t === 'create' && message.options.ref ? [message.options.ref] : [])).at(-1);
    const back = messages.flatMap((message): TypedText[] => {
      const typed = typedIn(message);
      return typed ? [{ ...typed, sessionId: `${this.options.id}_${typed.sessionId}` }] : [];
    });
    const name = this.options.machines.get(this.options.id)?.name ?? '';
    this.options.onMessage({ t: 'toast', kind: 'error', text: st.machines.notArrived(name), machine: this.options.id, ...(ref ? { ref } : {}), ...(back.length ? { back } : {}) });
  }

  private revoked() {
    this.notArrived(this.drop(() => true));
    this.become('revoked');
  }

  private again() {
    if (this.closing.signal.aborted) return;
    if (this.state === 'online' || this.state === 'connecting') this.become('offline');
    const { minRetryMs, maxRetryMs } = this.timing;
    this.retrying = setTimeout(() => void this.connect(), Math.min(minRetryMs * 2 ** this.tries++, maxRetryMs));
  }

  private become(state: MachineState) {
    if (state === this.state) return;
    if (this.state === 'online') this.seenAt = Date.now();
    this.state = state;
    this.options.onState?.(state);
  }
}
