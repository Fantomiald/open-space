// The machines this computer drives (shared/machines.ts), in OFFICE_DIR/machines.json (0600): for each, the cookie it
// gave and the private half of the key this computer made for it. This computer is the client here: it pairs as
// server/devices.ts expects of another computer, over https to the machine's Tailscale name, certificate always checked.
import { generateKeyPairSync, randomBytes, randomInt } from 'node:crypto';
import type { ClientRequestArgs } from 'node:http';
import https from 'node:https';
import { setTimeout as sleep } from 'node:timers/promises';
import { deviceName, OFFER_TTL_MS, verificationCode } from '../shared/devices.ts';
import { MACHINE_ID, machineAddress, MAX_MACHINES, parseOfferLink } from '../shared/machines.ts';
import type { DeviceKey } from './devices.ts';
import { st } from './i18n/index.ts';
import { isJson, type Json } from './json.ts';
import { DEVICE_COOKIE } from './security.ts';
import { readStoredJson, writeWhole } from './stored-file.ts';

/** The key this computer made for a machine, its private half included (JWK). */
export type PrivateKey = DeviceKey & { d: string };
/** `cookie` and `key` go once the machine no longer knows this computer: the entry stays for the user to see. */
export interface Machine { id: string; name: string; address: string; cookie?: string; key?: PrivateKey }

/** How a connection to a machine is opened, for the tests: without it, Node's own TLS, which checks the certificate. */
export type Dial = NonNullable<ClientRequestArgs['createConnection']>;

/** What reaches a machine by its name, whatever opens the connection. */
export const reach = (hostname: string) => ({ servername: hostname, port: 443, defaultPort: 443, rejectUnauthorized: true });

const COOKIE = /^[\w-]{12}\.[\w-]{43}$/;
/** the longest answer read from a machine's pairing and challenge endpoints */
const MAX_ANSWER = 4096;
const ANSWER_MS = 20_000;

interface Answer { status: number; body: Json; cookies: readonly string[] }

/** A POST to a machine, as its /link page would make it. Rejects when nothing answers, in time or in full. */
export function post(address: string, path: string, { body, cookie, dial, signal, timeoutMs = ANSWER_MS }: { body?: unknown; cookie?: string; dial?: Dial | undefined; signal?: AbortSignal | undefined; timeoutMs?: number }): Promise<Answer> {
  const { hostname } = new URL(address);
  const sent = body === undefined ? '' : JSON.stringify(body);
  const timeout = AbortSignal.timeout(timeoutMs);
  return new Promise((resolve, reject) => {
    const request = https.request({
      ...reach(hostname), host: hostname, path, method: 'POST', signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
      // a connection of its own each time: a pooled one may have died while the computer slept
      ...(dial ? { createConnection: dial } : { agent: false }),
      headers: { Origin: address, 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(sent), ...(cookie ? { Cookie: `${DEVICE_COOKIE}=${cookie}` } : {}) },
    }, (response) => {
      let text = '';
      response.setEncoding('utf8');
      response.on('data', (chunk: string) => {
        text += chunk;
        if (text.length > MAX_ANSWER) request.destroy(new Error('the answer is too long'));
      });
      response.on('error', reject);
      response.on('end', () => {
        let parsed: unknown;
        try { parsed = JSON.parse(text); } catch { /* an answer without a body */ }
        resolve({ status: response.statusCode ?? 0, body: isJson(parsed) ? parsed : {}, cookies: response.headers['set-cookie'] ?? [] });
      });
    });
    request.on('error', reject);
    request.end(sent);
  });
}

function refusal(address: string, { status, body }: Answer): string {
  if (status === 404) return st.machines.closed;
  switch (body.reason) {
    case 'refused': return st.machines.refused;
    case 'expired': return st.machines.expired;
    case 'cancelled': return st.machines.cancelled;
    case 'full': return st.machines.noRoom;
    default: return st.machines.unreachable(address);
  }
}

/** A machine as stored, without what does not check out; null for an entry that is none. */
function storedMachine(raw: unknown): Machine | null {
  if (!isJson(raw) || typeof raw.id !== 'string' || !MACHINE_ID.test(raw.id) || machineAddress(raw.address) !== raw.address) return null;
  const name = deviceName(raw.name);
  if (!name) return null;
  const { cookie, key } = raw;
  const keys = typeof cookie === 'string' && COOKIE.test(cookie) && isJson(key) ? { cookie, key: key as unknown as PrivateKey } : {};
  return { id: raw.id, name, address: raw.address as string, ...keys };
}

export interface PairOptions {
  /** what the machine printed, as pasted */
  link: string;
  /** the name this computer gives itself, shown on the machine */
  as: string;
  /** told the 6 digits the machine shows too, once it asked its user */
  onCode: (code: string) => void;
  signal?: AbortSignal;
  dial?: Dial;
  pollMs?: number;
}

export class Machines {
  private readonly file: string;
  private machines: Machine[] = [];

  constructor(file: string) {
    this.file = file;
    const raw = readStoredJson(file, (stored) => isJson(stored) && Array.isArray(stored.machines), (message) => console.error(`Atrium: ${message}`));
    if (isJson(raw) && Array.isArray(raw.machines)) this.machines = raw.machines.flatMap((each) => storedMachine(each) ?? []).slice(0, MAX_MACHINES);
  }

  list(): Machine[] { return [...this.machines]; }

  get(id: string): Machine | undefined { return this.machines.find((each) => each.id === id); }

  rename(id: string, raw: string): boolean {
    const machine = this.get(id);
    const name = deviceName(raw);
    if (!machine || !name) return false;
    machine.name = name;
    this.save();
    return true;
  }

  remove(id: string): boolean {
    const before = this.machines.length;
    this.machines = this.machines.filter((each) => each.id !== id);
    if (this.machines.length === before) return false;
    this.save();
    return true;
  }

  /** The machine no longer knows this computer: its cookie and key go. */
  revoke(id: string) {
    const machine = this.get(id);
    if (!machine?.cookie) return;
    delete machine.cookie;
    delete machine.key;
    this.save();
  }

  /**
   * Links the machine that printed `link`: a key made here, the request its user is asked about (the same 6 digits on
   * both sides), then its cookie once they said yes. Throws what to tell the user; an AbortError once `signal` stopped it.
   */
  async pair({ link, as, onCode, signal, dial, pollMs = 1500 }: PairOptions): Promise<Machine> {
    const offer = parseOfferLink(link);
    if (!offer) throw new Error(st.machines.address);
    this.assertRoom();
    const { address, id, code } = offer;
    const { publicKey, privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
    const { x, y } = publicKey.export({ format: 'jwk' });
    const nonce = randomBytes(16).toString('base64url');
    const ask = (path: string, body: unknown) => post(address, path, { body, dial, signal }).catch(() => {
      signal?.throwIfAborted();
      throw new Error(st.machines.unreachable(address));
    });

    const asked = await ask('/link/computer', { id, code, nonce, name: as, publicKey: { kty: 'EC', crv: 'P-256', x, y } });
    const { requestId } = asked.body;
    if (asked.status !== 200 || typeof requestId !== 'string') throw new Error(refusal(address, asked));
    onCode(await verificationCode(code, nonce));

    // as long as the machine keeps the request: the offer's life, then the time to claim once approved
    const until = Date.now() + OFFER_TTL_MS + 60_000;
    while (Date.now() < until) {
      await sleep(pollMs, undefined, signal ? { signal } : {});
      const claim = await ask('/link/claim', { requestId, code });
      const cookie = claim.cookies.map((each) => each.split(';')[0]!.split('=')).find(([name]) => name === DEVICE_COOKIE)?.[1];
      if (claim.status === 200 && cookie && COOKIE.test(cookie)) return this.add(address, cookie, privateKey.export({ format: 'jwk' }) as PrivateKey);
      // 202: the user has not answered yet; 429: asked too often
      if (claim.status !== 202 && claim.status !== 429) throw new Error(refusal(address, claim));
    }
    throw new Error(st.machines.expired);
  }

  private assertRoom() {
    if (this.machines.filter((each) => each.cookie).length >= MAX_MACHINES) throw new Error(st.machines.full);
  }

  /** A machine just linked; it takes the place of one that no longer knows this computer. */
  private add(address: string, cookie: string, key: PrivateKey): Machine {
    this.assertRoom();
    const alphabet = 'abcdefghijklmnopqrstuvwxyz0123456789';
    const id = Array.from({ length: 8 }, () => alphabet[randomInt(alphabet.length)]).join('');
    const machine: Machine = { id, name: deviceName(new URL(address).hostname.split('.')[0]) ?? address, address, cookie, key };
    this.machines = [...this.machines.filter((each) => each.cookie), machine];
    this.save();
    return machine;
  }

  private save() {
    writeWhole(this.file, `${JSON.stringify({ machines: this.machines }, null, 2)}\n`);
  }
}
