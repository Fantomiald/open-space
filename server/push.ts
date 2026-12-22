// Web Push to the linked phones (RFC 8030, 8291, 8292), with node:crypto only: the second outgoing connection of Open
// Space after Telegram, and only once a device subscribed, to the push services of the allowlist (Google, Mozilla,
// Apple, Microsoft) and nowhere else. The keys (VAPID, P-256) are made on this computer once and kept in
// OFFICE_DIR/push-vapid.json (0600); no publisher's key, no relay. Each message is encrypted for the phone (aes128gcm):
// the push service sees a blob and a time. A subscription belongs to a device (server/devices.ts keeps it with it, so
// unlinking drops it). Nothing here logs an endpoint's address beyond its host, nor any key.
import { createCipheriv, createECDH, createHash, createPrivateKey, createPublicKey, generateKeyPairSync, hkdfSync, randomBytes, sign, type ECDH, type KeyObject } from 'node:crypto';
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { cut } from '../shared/activity.ts';
import { withoutFormats } from '../shared/plain-formats.ts';
import { ID_PATTERN, type PushDetail, type PushPayload } from '../shared/push.ts';
import type { Glance } from '../shared/glance.ts';
import type { AttentionKind, LimitQuestion, PermissionPrompt, SessionInfo } from '../shared/protocol.ts';
import { st } from './i18n/index.ts';
import { ApnsTokens, sendApns, type ApnsConfig, type ApnsRegistration, type ApnsTransport } from './apns.ts';
import { isJson } from './json.ts';

/** A device's subscription as kept: the push service's address, the phone's public key and its auth secret (base64url). */
export interface PushSubscription { endpoint: string; p256dh: string; auth: string }

/** The push services a subscription may lead to: exact names, and the domains whose subdomains are theirs. */
const PUSH_HOSTS: readonly string[] = ['fcm.googleapis.com', 'updates.push.services.mozilla.com'];
const PUSH_DOMAINS: readonly string[] = ['.push.apple.com', '.notify.windows.com'];
const MAX_ENDPOINT = 2048;
/** a P-256 point, uncompressed (65 bytes), and the 16-byte auth secret, in base64url without padding */
const P256DH = /^[A-Za-z0-9_-]{87}$/;
const AUTH = /^[A-Za-z0-9_-]{22}$/;
/** RFC 8188: one record of this size at most, which our short messages always fit */
const RECORD_SIZE = 4096;
/** what the plaintext may weigh: one record, less its delimiter and the AES-GCM tag */
const MAX_PLAINTEXT = RECORD_SIZE - 17;
/** a JWT for the push service lives 12 h (RFC 8292 allows 24) */
const JWT_TTL_S = 12 * 3600;
/** who runs this application server, as RFC 8292 asks: nobody's address, a mailbox that does not exist */
export const VAPID_SUBJECT = 'mailto:open-space@example.com';
/** how long a push service may keep a message for a phone that is off: an old "needs you" is no use after a day */
const MESSAGE_TTL_S = 24 * 3600;
const SEND_TIMEOUT_MS = 10_000;
/** No notification while a page of this computer is in front and its user touched it this recently. */
export const DESK_ACTIVE_MS = 2 * 60_000;
/** Events of one session closer than this make one notification: the last one. */
export const PUSH_DEBOUNCE_MS = 1500;
/** A permission or a question whose notification failed is sent again after these, while it waits. */
export const PUSH_RETRY_MS: readonly number[] = [5000, 30_000];

const b64 = (bytes: Buffer | Uint8Array) => Buffer.from(bytes).toString('base64url');
const unpadded = (value: unknown) => (typeof value === 'string' ? value.replace(/=+$/, '') : '');

/** The push service's address, when it is one of the allowlist: https, its default port, no user, no fragment; null otherwise. */
export function pushEndpoint(raw: unknown): URL | null {
  if (typeof raw !== 'string' || raw.length > MAX_ENDPOINT) return null;
  let url: URL;
  try { url = new URL(raw); } catch { return null; }
  if (url.protocol !== 'https:' || url.username || url.password || url.port || url.hash) return null;
  const host = url.hostname;
  return PUSH_HOSTS.includes(host) || PUSH_DOMAINS.some((domain) => host.endsWith(domain) && host.length > domain.length) ? url : null;
}

/** Whether these 65 bytes are a point of P-256 (uncompressed). */
function isP256Point(bytes: Buffer): boolean {
  if (bytes.length !== 65 || bytes[0] !== 4) return false;
  try {
    createPublicKey({ key: { kty: 'EC', crv: 'P-256', x: b64(bytes.subarray(1, 33)), y: b64(bytes.subarray(33)) }, format: 'jwk' });
    return true;
  } catch {
    return false;
  }
}

/** A browser's subscription (PushSubscription.toJSON(): `endpoint`, `keys.p256dh`, `keys.auth`), checked field by field; null unless it is one we may send to. */
export function parsePushSubscription(raw: unknown): PushSubscription | null {
  if (!isJson(raw) || !isJson(raw.keys)) return null;
  const url = pushEndpoint(raw.endpoint);
  const p256dh = unpadded(raw.keys.p256dh), auth = unpadded(raw.keys.auth);
  if (!url || !P256DH.test(p256dh) || !AUTH.test(auth) || !isP256Point(Buffer.from(p256dh, 'base64url'))) return null;
  return { endpoint: url.href, p256dh, auth };
}

/** A stored subscription in the browser's shape (the one parsePushSubscription reads). */
export const browserSubscription = ({ endpoint, p256dh, auth }: PushSubscription) => ({ endpoint, keys: { p256dh, auth } });

/** A subscription as devices.json keeps it, checked like a new one. */
export const isPushSubscription = (raw: unknown): raw is PushSubscription => isJson(raw) && Object.keys(raw).length === 3
  && parsePushSubscription(browserSubscription(raw as unknown as PushSubscription))?.endpoint === raw.endpoint;

export interface VapidKeys { privateKey: KeyObject; /** the public key, uncompressed, in base64url: the phone's applicationServerKey */ publicKey: string }

function vapidOf(jwk: unknown): VapidKeys | null {
  if (!isJson(jwk) || jwk.kty !== 'EC' || jwk.crv !== 'P-256' || typeof jwk.x !== 'string' || typeof jwk.y !== 'string' || typeof jwk.d !== 'string') return null;
  try {
    const privateKey = createPrivateKey({ key: { kty: 'EC', crv: 'P-256', x: jwk.x, y: jwk.y, d: jwk.d }, format: 'jwk' });
    const point = Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x, 'base64url'), Buffer.from(jwk.y, 'base64url')]);
    return isP256Point(point) ? { privateKey, publicKey: b64(point) } : null;
  } catch {
    return null;
  }
}

/** The VAPID keys of this computer, made the first time (0600). A file that cannot be read gets new ones: the phones then subscribe again. */
export function readOrCreateVapidKeys(file: string): VapidKeys {
  try {
    const kept = vapidOf(JSON.parse(readFileSync(file, 'utf8')));
    if (kept) return kept;
  } catch { /* first time, or unreadable: new keys */ }
  const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const jwk = privateKey.export({ format: 'jwk' });
  mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  writeFileSync(file, `${JSON.stringify({ kty: jwk.kty, crv: jwk.crv, x: jwk.x, y: jwk.y, d: jwk.d })}\n`, { mode: 0o600 });
  chmodSync(file, 0o600);
  return vapidOf(jwk)!;
}

/** The JWT a push service checks (RFC 8292): for its origin, for 12 h, signed ES256 with our private key. */
export function vapidJwt(keys: VapidKeys, audience: string, now: number): string {
  const part = (json: unknown) => b64(Buffer.from(JSON.stringify(json)));
  const unsigned = `${part({ typ: 'JWT', alg: 'ES256' })}.${part({ aud: audience, exp: Math.floor(now / 1000) + JWT_TTL_S, sub: VAPID_SUBJECT })}`;
  return `${unsigned}.${b64(sign('sha256', Buffer.from(unsigned), { key: keys.privateKey, dsaEncoding: 'ieee-p1363' }))}`;
}

const newSender = () => { const sender = createECDH('prime256v1'); sender.generateKeys(); return sender; };

/**
 * A message encrypted for one phone (RFC 8291, aes128gcm of RFC 8188, one record): `salt` and `sender` (our key pair for
 * this message only) are drawn anew each time; a test gives those of the RFC's example.
 */
export function encryptPayload(plaintext: Buffer, subscription: Pick<PushSubscription, 'p256dh' | 'auth'>, salt: Buffer = randomBytes(16), sender: ECDH = newSender()): Buffer {
  if (plaintext.length > MAX_PLAINTEXT) throw new Error('push message too long');
  const uaPublic = Buffer.from(subscription.p256dh, 'base64url');
  const asPublic = sender.getPublicKey();
  const ecdhSecret = sender.computeSecret(uaPublic);
  const keyInfo = Buffer.concat([Buffer.from('WebPush: info\0'), uaPublic, asPublic]);
  const ikm = Buffer.from(hkdfSync('sha256', ecdhSecret, Buffer.from(subscription.auth, 'base64url'), keyInfo, 32));
  const cek = Buffer.from(hkdfSync('sha256', ikm, salt, Buffer.from('Content-Encoding: aes128gcm\0'), 16));
  const nonce = Buffer.from(hkdfSync('sha256', ikm, salt, Buffer.from('Content-Encoding: nonce\0'), 12));
  const cipher = createCipheriv('aes-128-gcm', cek, nonce);
  // the last (and only) record ends with its delimiter, 2
  const ciphertext = Buffer.concat([cipher.update(Buffer.concat([plaintext, Buffer.from([2])])), cipher.final(), cipher.getAuthTag()]);
  const header = Buffer.alloc(21);
  salt.copy(header, 0);
  header.writeUInt32BE(RECORD_SIZE, 16);
  header.writeUInt8(asPublic.length, 20);
  return Buffer.concat([header, asPublic, ciphertext]);
}

/**
 * sent; gone: the push service no longer knows it (404, 410), or refuses it for another key than ours (403: this
 * computer made new keys), drop it; failed: anything else; refused: not an address of the allowlist, never called.
 */
export type PushOutcome = { kind: 'sent' | 'gone' | 'failed' | 'refused'; status?: number };
const OTHER_KEY = /VapidPkHashMismatch|do not correspond to the credentials|public key mismatch/i;
type Fetcher = (url: string, init: RequestInit) => Promise<Response>;

/**
 * One message to one subscription: the address checked again against the allowlist, no redirect followed, 10 s at most.
 * `urgent` asks the push service to wake the phone now (a permission, a question); `topic`, a newer message of the
 * same session replaces one not yet delivered.
 */
export async function sendPush(subscription: PushSubscription, payload: PushPayload, keys: VapidKeys, options: { urgent: boolean; now: number }, fetcher: Fetcher = fetch): Promise<PushOutcome> {
  const url = pushEndpoint(subscription.endpoint);
  if (!url) return { kind: 'refused' };
  const body = encryptPayload(Buffer.from(JSON.stringify(payload)), subscription);
  try {
    const response = await fetcher(url.href, {
      method: 'POST',
      redirect: 'manual',
      signal: AbortSignal.timeout(SEND_TIMEOUT_MS),
      headers: {
        Authorization: `vapid t=${vapidJwt(keys, url.origin, options.now)}, k=${keys.publicKey}`,
        'Content-Encoding': 'aes128gcm',
        'Content-Type': 'application/octet-stream',
        TTL: String(MESSAGE_TTL_S),
        Urgency: options.urgent ? 'high' : 'normal',
        // at most 32 characters of the URL-safe alphabet (RFC 8030 §5.4): the session's id, hashed
        Topic: createHash('sha256').update(payload.sessionId).digest('base64url').slice(0, 32),
      },
      body,
    });
    const otherKey = response.status === 403 && OTHER_KEY.test((await response.text().catch(() => '')).slice(0, 2000));
    if (response.status !== 403) await response.body?.cancel().catch(() => {});
    if (otherKey || response.status === 404 || response.status === 410) return { kind: 'gone', status: response.status };
    return response.status >= 200 && response.status < 300 ? { kind: 'sent', status: response.status } : { kind: 'failed', status: response.status };
  } catch {
    return { kind: 'failed' };
  }
}

/** One page open on Open Space: a browser of this computer (`deviceId` null) or a device's; in front or not; when its user last touched it (this computer's only). */
export interface PageState { deviceId: string | null; active: boolean; inputAt: number }

/**
 * The subscribed devices a notification goes to: none while a page of this computer is in front and was touched in the
 * last DESK_ACTIVE_MS (the user is there), and never a device that has Open Space in front itself.
 */
export function pushRecipients(subscribed: readonly string[], pages: readonly PageState[], now: number): string[] {
  if (pages.some((page) => page.deviceId === null && page.active && now - page.inputAt < DESK_ACTIVE_MS)) return [];
  return subscribed.filter((id) => !pages.some((page) => page.deviceId === id && page.active));
}

/** Whether "Refuser" on a notification may answer this request: it still waits in that session, and is a yes or no (never a question). */
export const deniable = (session: SessionInfo | undefined, requestId: string) => !!session?.permissions.some((prompt) => prompt.requestId === requestId && !prompt.questions);

/**
 * Whether "Autoriser" from the native app's Live Activity may answer this request: as for "Refuser", and never one that
 * asks for keys (a phone never hands secrets over: those are answered on the computer).
 */
export const allowable = (session: SessionInfo | undefined, requestId: string) =>
  !!session?.permissions.some((prompt) => prompt.requestId === requestId && !prompt.questions && !prompt.secrets?.length && !prompt.keys);

/** The tools whose detail is a command, a path or an address: shown in full detail; any other's input (JSON, which may hold anything) is not. */
const SHOWN_DETAIL = new Set(['Bash', 'Read', 'Write', 'Edit', 'MultiEdit', 'NotebookEdit', 'WebFetch', 'WebSearch', 'Glob', 'Grep']);
const SUMMARY = 120;
/** A tool call's detail when it may be shown on a phone, else nothing (SHOWN_DETAIL). */
export const shownDetail = ({ tool, detail }: Pick<PermissionPrompt, 'tool' | 'detail'>) => (SHOWN_DETAIL.has(tool) ? detail : '');

/**
 * What the notification says, at the detail level of the settings: discreet, nothing of the session; name, which one and
 * what it waits for; full, also the tool and a short line (the command or the path, the question, the end of its last
 * message, the error), never a file's content. A permission of this computer carries its request, which "Refuser" answers.
 */
export function pushPayload(session: SessionInfo, kind: AttentionKind, detail: PushDetail): PushPayload {
  const words = st.push;
  const asked = kind === 'permission' || kind === 'question' ? session.permissions.at(-1) : undefined;
  // the buttons of a notification answer this computer's sessions only, never a machine's
  const answerable = kind === 'permission' && asked && !asked.questions && !session.machine;
  const base = { sessionId: session.id, kind, ...(answerable ? { requestId: asked.requestId } : {}), labels: { allow: words.allow, deny: words.deny, denied: words.denied } };
  if (detail === 'discreet') return { ...base, title: 'Atrium', body: words.discreet };
  if (detail === 'name') return { ...base, title: 'Atrium', body: words.waiting[kind](cut(session.title || session.name, 60)) };
  const summary = kind === 'error' ? session.error ?? ''
    : kind === 'finished' ? withoutFormats(session.lastMessage)
      : asked?.questions?.[0]?.question ?? (asked && SHOWN_DETAIL.has(asked.tool) ? words.tool(asked.tool, asked.detail) : asked?.tool ?? '');
  return { ...base, title: cut(`${session.title || session.name} ${st.notifier[kind]}`, 100), body: cut(summary, SUMMARY) };
}

export interface PushTarget { deviceId: string; subscription: PushSubscription }

interface PushSenderDeps {
  keys: () => VapidKeys;
  /** the devices subscribed now, each with its subscription */
  targets: () => PushTarget[];
  /** the pages open now (PageState) */
  pages: () => PageState[];
  /** a session as it is now; undefined once it is gone */
  session: (id: string) => SessionInfo | undefined;
  detail: () => PushDetail;
  /** the push service no longer knows this subscription of the device: it goes, unless the device subscribed anew meanwhile */
  drop: (deviceId: string, endpoint: string) => void;
  log: (message: string) => void;
  now?: () => number;
  fetcher?: Fetcher;
  /** the native app's notifications (server/apns.ts): absent, or a null config, and none goes to Apple */
  apns?: ApnsDeps;
}

export interface ApnsTarget { deviceId: string; registration: ApnsRegistration }

/** What the native app is told of: what waits for an answer, or broke. The end of a turn shows in its list and its Live Activity, not as a notification. */
const APNS_KINDS: ReadonlySet<AttentionKind> = new Set(['permission', 'question', 'error']);

interface ApnsDeps {
  config: () => ApnsConfig | null;
  targets: () => ApnsTarget[];
  /** Apple no longer knows this token: it goes, unless the device registered anew meanwhile */
  drop: (deviceId: string, token: string) => void;
  transport: ApnsTransport;
  /** the provider tokens, shared with server/glance-sender.ts: Apple refuses a computer that makes too many */
  tokens?: ApnsTokens;
  /** the sessions at a glance, for the app's widget (server/glance.ts) */
  glance?: (now: number) => Glance;
}

const isUrgent = (kind: AttentionKind) => kind === 'permission' || kind === 'question';

/**
 * The notifier's events (permission, question, finished, error) to the subscribed phones: one per session after
 * PUSH_DEBOUNCE_MS without another (the last one wins, and its tag replaces the one shown), sent only if what it says
 * still holds (a permission answered meanwhile goes nowhere), to the devices pushRecipients picks. A permission or a
 * question that a device did not get (its push service or Apple failed) is sent to it again (PUSH_RETRY_MS); one held
 * back from a device for having Atrium in front goes to it once that page is gone (pageGone), if it still waits.
 */
export class PushSender {
  private readonly deps: PushSenderDeps;
  /** by session, the notification to send next: after the debounce, or a retry */
  private readonly waiting = new Map<string, ReturnType<typeof setTimeout>>();
  /** by device, the sessions whose permission or question it was not sent for having Atrium in front */
  private readonly heldBack = new Map<string, Map<string, AttentionKind>>();

  constructor(deps: PushSenderDeps) {
    this.deps = deps;
  }

  private get apnsTokens() { return this.deps.apns?.tokens ?? this.ownTokens; }
  private readonly ownTokens = new ApnsTokens();

  private apnsTargets(): ApnsTarget[] {
    return this.deps.apns?.config() ? this.deps.apns.targets() : [];
  }

  attention(kind: AttentionKind, session: SessionInfo) {
    if (!this.deps.targets().length && !this.apnsTargets().length) return;
    this.later(session.id, PUSH_DEBOUNCE_MS, () => this.flush(session.id, kind));
  }

  /**
   * A notice of Atrium about a session (a pipeline member that is KO, late, or waits for a go), to the phones like its
   * events: `brief` at the detail level `name`, `body` at `full`, neither when discreet.
   */
  notice(title: string, body: string, sessionId: string, kind: AttentionKind, brief = body) {
    if ((!this.deps.targets().length && !this.apnsTargets().length) || !ID_PATTERN.test(sessionId)) return;
    const words = st.push;
    const detail = this.deps.detail();
    const payload: PushPayload = {
      title: detail === 'discreet' ? 'Atrium' : cut(title, 100), body: cut(detail === 'discreet' ? words.discreet : detail === 'name' ? brief : body, SUMMARY),
      sessionId, kind, labels: { allow: words.allow, deny: words.deny, denied: words.denied },
    };
    this.send(payload, kind).catch((error: unknown) => this.failed(error));
  }

  /** A device's page in front was hidden or closed, or stopped answering (a phone locked before it said so): what was held back from it and still waits goes to it now. */
  pageGone(deviceId: string) {
    const held = this.heldBack.get(deviceId);
    this.heldBack.delete(deviceId);
    for (const [sessionId, kind] of held ?? []) this.flush(sessionId, kind, 0, new Set([deviceId])).catch((error: unknown) => this.failed(error));
  }

  /** A device's page came in front or left it (hidden, locked, closed): leaving it is pageGone. */
  pageMoved(deviceId: string, before: boolean, after: boolean) {
    if (before && !after) this.pageGone(deviceId);
  }

  /** The session's next notification, replacing one not sent yet. */
  private later(sessionId: string, delay: number, run: () => Promise<void>) {
    clearTimeout(this.waiting.get(sessionId));
    const timer = setTimeout(() => {
      this.waiting.delete(sessionId);
      run().catch((error: unknown) => this.failed(error));
    }, delay);
    timer.unref?.();
    this.waiting.set(sessionId, timer);
  }

  private failed(error: unknown) {
    this.deps.log(`push failed: ${error instanceof Error ? error.message : String(error)}`);
  }

  /** A usage limit asks what its stopped sessions do: one notification for the whole question, opening its first session. */
  limitQuestion(question: LimitQuestion, said: { title: string; body: string }) {
    if ((!this.deps.targets().length && !this.apnsTargets().length) || !question.sessions.length) return;
    const words = st.push;
    const { title, body } = this.deps.detail() === 'discreet' ? { title: 'Atrium', body: words.discreet } : said;
    const payload: PushPayload = { title, body: cut(body, SUMMARY), sessionId: question.sessions[0], kind: 'question', labels: { allow: words.allow, deny: words.deny, denied: words.denied } };
    this.send(payload, 'question').catch((error: unknown) => this.failed(error));
  }

  /** The session's notification, to the devices of `only` when given; the devices it failed to reach get it again while it waits. */
  private async flush(sessionId: string, kind: AttentionKind, attempt = 0, only?: ReadonlySet<string>) {
    const session = this.deps.session(sessionId);
    if (!session || (isUrgent(kind) && !session.permissions.length)) return;
    const missed = await this.send(pushPayload(session, kind, this.deps.detail()), kind, only, isUrgent(kind) ? sessionId : undefined);
    const delay = PUSH_RETRY_MS[attempt];
    if (isUrgent(kind) && missed.size && delay !== undefined) this.later(sessionId, delay, () => this.flush(sessionId, kind, attempt + 1, missed));
  }

  /**
   * Sends to the recipients (those of `only`, when given); the devices it failed to reach. `heldFor`: the session whose
   * notification a device with Atrium in front does not get now, kept for pageGone.
   */
  private async send(payload: PushPayload, kind: AttentionKind, only?: ReadonlySet<string>, heldFor?: string): Promise<Set<string>> {
    const now = (this.deps.now ?? Date.now)();
    const targets = this.deps.targets().filter((target) => !only || only.has(target.deviceId));
    const apnsTargets = this.apnsTargets().filter((target) => !only || only.has(target.deviceId));
    const ids = [...targets, ...apnsTargets].map((target) => target.deviceId);
    const pages = this.deps.pages();
    const to = new Set(pushRecipients(ids, pages, now));
    if (heldFor) this.holdBack(heldFor, kind, ids, to, pushRecipients(ids, pages.filter((page) => page.deviceId === null), now));
    if (!to.size) return new Set();
    const missed = await Promise.all([
      this.sendWeb(targets.filter((target) => to.has(target.deviceId)), payload, kind, now),
      this.sendApns(APNS_KINDS.has(kind) ? apnsTargets.filter((target) => to.has(target.deviceId)) : [], payload, now),
    ]);
    return new Set(missed.flat());
  }

  /** Keeps the devices that did not get the session's notification only for having Atrium in front (`reachable`: those that would have without their own page). */
  private holdBack(sessionId: string, kind: AttentionKind, ids: readonly string[], to: ReadonlySet<string>, reachable: readonly string[]) {
    for (const id of ids) {
      const held = this.heldBack.get(id) ?? new Map<string, AttentionKind>();
      if (to.has(id) || !reachable.includes(id)) held.delete(sessionId);
      else held.set(sessionId, kind);
      if (held.size) this.heldBack.set(id, held);
      else this.heldBack.delete(id);
    }
  }

  private async sendApns(targets: ApnsTarget[], payload: PushPayload, now: number): Promise<string[]> {
    const apns = this.deps.apns;
    const config = apns?.config();
    if (!apns || !config || !targets.length) return [];
    const jwt = this.apnsTokens.token(config, now);
    const outcomes = await Promise.all(targets.map(async ({ deviceId, registration }) => {
      const outcome = await sendApns(registration, payload, config, jwt, now, apns.transport, apns.glance?.(now));
      if (outcome.kind === 'gone') {
        apns.drop(deviceId, registration.token);
        this.deps.log(`push: Apple no longer knows a device's token (${outcome.status}${outcome.reason ? ` ${outcome.reason}` : ''}), dropped`);
      } else if (outcome.kind !== 'sent') this.deps.log(`push to Apple ${outcome.kind}${outcome.status ? ` (${outcome.status}${outcome.reason ? ` ${outcome.reason}` : ''})` : ''}`);
      return outcome.kind === 'failed' ? [deviceId] : [];
    }));
    return outcomes.flat();
  }

  private async sendWeb(targets: PushTarget[], payload: PushPayload, kind: AttentionKind, now: number): Promise<string[]> {
    if (!targets.length) return [];
    const keys = this.deps.keys();
    const outcomes = await Promise.all(targets.map(async ({ deviceId, subscription }) => {
      const outcome = await sendPush(subscription, payload, keys, { urgent: isUrgent(kind), now }, this.deps.fetcher);
      // the host only: the rest of the address is the phone's own
      const host = pushEndpoint(subscription.endpoint)?.host ?? '?';
      if (outcome.kind === 'gone') {
        this.deps.drop(deviceId, subscription.endpoint);
        this.deps.log(`push: ${host} no longer knows a device's subscription (${outcome.status}), dropped`);
      } else if (outcome.kind !== 'sent') this.deps.log(`push to ${host} ${outcome.kind}${outcome.status ? ` (${outcome.status})` : ''}`);
      return outcome.kind === 'failed' ? [deviceId] : [];
    }));
    return outcomes.flat();
  }
}
