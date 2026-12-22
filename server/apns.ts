// Notifications to the native Open Space app (iOS) through Apple's push service (APNs), with node:crypto and node:http2
// only: the same notifications as Web Push (server/push.ts), for a phone that runs the app instead of the page. It sends
// only once the user gave this computer an APNs key (OFFICE_DIR/apns.json, 0600: the key id, the team id, the app's
// bundle id and the .p8 key) and a device registered its token, and only to Apple's two hosts, under the push services'
// `.push.apple.com` of the allowlist. The token belongs to a device (server/devices.ts keeps it with it, so unlinking
// drops it). Nothing here logs a token or a key.
import { connect, type ClientHttp2Session } from 'node:http2';
import { createHash, createPrivateKey, sign, type KeyObject } from 'node:crypto';
import { readFileSync } from 'node:fs';
import type { Glance } from '../shared/glance.ts';
import type { PushPayload } from '../shared/push.ts';
import { isJson } from './json.ts';

/** A device's registration: its APNs token (hex), and whether the app was built for Apple's sandbox (a development build). */
export interface ApnsRegistration { token: string; sandbox: boolean }

/** What this computer signs with: the key Apple gave the user, its id, their team, and the app it speaks for (the topic). */
export interface ApnsConfig { keyId: string; teamId: string; topic: string; key: KeyObject }

export const APNS_HOSTS = { production: 'api.push.apple.com', sandbox: 'api.sandbox.push.apple.com' } as const;

const TOKEN = /^[0-9a-f]{64,200}$/;
const APPLE_ID = /^[A-Z0-9]{10}$/;
const BUNDLE_ID = /^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$/;
/** Apple refuses a token older than an hour and asks not to make one more often than every 20 minutes. */
const JWT_REUSE_S = 40 * 60;
const SEND_TIMEOUT_MS = 10_000;
const MESSAGE_TTL_S = 24 * 3600;
/** What a Live Activity or a widget shows is worth nothing later: the next change says more. */
const GLANCE_TTL_S = 3600;

/** A registration as a device sends it, or null: a hex token of a plausible length, and the sandbox flag. */
export function parseApnsRegistration(raw: unknown): ApnsRegistration | null {
  if (!isJson(raw) || typeof raw.token !== 'string' || typeof raw.sandbox !== 'boolean') return null;
  const token = raw.token.toLowerCase();
  return TOKEN.test(token) ? { token, sandbox: raw.sandbox } : null;
}

/** The token of a Live Activity as a device sends it, or null for anything else. */
export const parseActivityToken = (raw: unknown): string | null => (typeof raw === 'string' && TOKEN.test(raw.toLowerCase()) ? raw.toLowerCase() : null);

export const isApnsRegistration = (raw: unknown): raw is ApnsRegistration => parseApnsRegistration(raw) !== null && isJson(raw) && Object.keys(raw).length === 2;

/** The APNs settings of OFFICE_DIR/apns.json, or null when there are none (no file, or not usable): then nothing is sent. */
export function readApnsConfig(file: string): ApnsConfig | null {
  let raw: unknown;
  try { raw = JSON.parse(readFileSync(file, 'utf8')); } catch { return null; }
  if (!isJson(raw) || typeof raw.keyId !== 'string' || typeof raw.teamId !== 'string' || typeof raw.topic !== 'string' || typeof raw.key !== 'string') return null;
  if (!APPLE_ID.test(raw.keyId) || !APPLE_ID.test(raw.teamId) || !BUNDLE_ID.test(raw.topic)) return null;
  try {
    const key = createPrivateKey(raw.key);
    return key.asymmetricKeyType === 'ec' ? { keyId: raw.keyId, teamId: raw.teamId, topic: raw.topic, key } : null;
  } catch {
    return null;
  }
}

const b64 = (value: unknown) => Buffer.from(JSON.stringify(value)).toString('base64url');

/** The provider token Apple asks for (ES256), made at `issuedAt` (seconds). */
export function apnsJwt(config: ApnsConfig, issuedAt: number): string {
  const unsigned = `${b64({ alg: 'ES256', kid: config.keyId })}.${b64({ iss: config.teamId, iat: issuedAt })}`;
  const signature = sign('sha256', Buffer.from(unsigned), { key: config.key, dsaEncoding: 'ieee-p1363' }).toString('base64url');
  return `${unsigned}.${signature}`;
}

/** The notification's category the app registers, whose action "Refuser" denies a permission (never allows it). */
export const PERMISSION_CATEGORY = 'permission';

/**
 * What Apple delivers to the phone: the alert of the payload (pushPayload, at the detail level of the settings), grouped
 * by session, time-sensitive when a session waits for a yes or an answer; the session and the request ride along for
 * the app (opening the thread, the "Refuser" action), under `body`, where expo-notifications reads a remote
 * notification's data. With `glance`, it also wakes the app a moment, to draw its widget.
 */
export function apnsBody(payload: PushPayload, glance?: Glance) {
  const urgent = payload.kind === 'permission' || payload.kind === 'question';
  return {
    aps: {
      alert: { title: payload.title, body: payload.body },
      sound: 'default',
      'thread-id': payload.sessionId,
      ...(payload.requestId ? { category: PERMISSION_CATEGORY } : {}),
      'interruption-level': urgent ? 'time-sensitive' : 'active',
      ...(glance ? { 'content-available': 1 } : {}),
    },
    body: { sessionId: payload.sessionId, kind: payload.kind, ...(payload.requestId ? { requestId: payload.requestId } : {}), ...(glance ? { glance } : {}) },
  };
}

/**
 * sent; gone: Apple no longer knows the token (410, or a bad token), drop it; failed: anything else, a token for another
 * app (DeviceTokenNotForTopic: the bundle id of apns.json is wrong, every token would say so) included.
 */
export type ApnsOutcome = { kind: 'sent' | 'gone' | 'failed'; status?: number; reason?: string };

/** One HTTP/2 request to Apple: the host, the path, the headers and the body; the status and Apple's reason back. */
export type ApnsTransport = (host: string, request: { path: string; headers: Record<string, string>; body: string }) => Promise<{ status: number; reason?: string }>;

const GONE_REASONS = new Set(['BadDeviceToken', 'Unregistered']);

/** At most 64 bytes: the session's id, hashed, so a newer notification of the same session replaces the one shown. */
const collapseId = (sessionId: string) => createHash('sha256').update(sessionId).digest('base64url').slice(0, 32);

/** Apple's reason for a refusal, from its JSON body; none for an empty or unreadable one. */
function reasonOf(text: string): string | undefined {
  try {
    const parsed: unknown = JSON.parse(text);
    return isJson(parsed) && typeof parsed.reason === 'string' ? parsed.reason : undefined;
  } catch {
    return undefined;
  }
}

/** One notification to one device, to the host its build speaks to; 10 s at most. */
export function sendApns(registration: ApnsRegistration, payload: PushPayload, config: ApnsConfig, jwt: string, now: number, transport: ApnsTransport, glance?: Glance): Promise<ApnsOutcome> {
  const urgent = payload.kind === 'permission' || payload.kind === 'question';
  return deliver(registration, {
    'apns-topic': config.topic,
    'apns-push-type': 'alert',
    'apns-priority': urgent ? '10' : '5',
    'apns-expiration': String(Math.floor(now / 1000) + MESSAGE_TTL_S),
    'apns-collapse-id': collapseId(payload.sessionId),
  }, apnsBody(payload, glance), jwt, transport);
}

/** The Live Activity's name in the app (expo-widgets' createLiveActivity), which picks its layout. */
const ACTIVITY = 'SessionsActivity';

/** The Live Activity's new content, in the shape expo-widgets reads: its name, and its props as JSON text. `ends`: its last, gone at once. */
export function activityBody({ glance, ends }: { glance: Glance; ends: boolean }, now: number) {
  const timestamp = Math.floor(now / 1000);
  return { aps: { timestamp, event: ends ? 'end' : 'update', 'content-state': { name: ACTIVITY, props: JSON.stringify({ ...glance, lines: [] }) }, ...(ends ? { 'dismissal-date': timestamp } : {}) } };
}

/** An update of a running Live Activity (`token`: its own), at once when `urgent`, else when iOS sees fit. */
export function sendApnsActivity(activity: ApnsRegistration, content: { glance: Glance; ends: boolean }, urgent: boolean, config: ApnsConfig, jwt: string, now: number, transport: ApnsTransport): Promise<ApnsOutcome> {
  return deliver(activity, {
    'apns-topic': `${config.topic}.push-type.liveactivity`,
    'apns-push-type': 'liveactivity',
    'apns-priority': urgent ? '10' : '5',
    'apns-expiration': String(Math.floor(now / 1000) + GLANCE_TTL_S),
  }, activityBody(content, now), jwt, transport);
}

/** A silent push that wakes the app to draw its widget: iOS delivers it when it sees fit, and only the latest one. */
export function sendApnsGlance(registration: ApnsRegistration, glance: Glance, config: ApnsConfig, jwt: string, now: number, transport: ApnsTransport): Promise<ApnsOutcome> {
  return deliver(registration, {
    'apns-topic': config.topic,
    'apns-push-type': 'background',
    'apns-priority': '5',
    'apns-expiration': String(Math.floor(now / 1000) + GLANCE_TTL_S),
    'apns-collapse-id': 'glance',
  }, { aps: { 'content-available': 1 }, body: { glance } }, jwt, transport);
}

async function deliver({ token, sandbox }: ApnsRegistration, headers: Record<string, string>, body: unknown, jwt: string, transport: ApnsTransport): Promise<ApnsOutcome> {
  try {
    const { status, reason } = await transport(sandbox ? APNS_HOSTS.sandbox : APNS_HOSTS.production, {
      path: `/3/device/${token}`, headers: { authorization: `bearer ${jwt}`, ...headers }, body: JSON.stringify(body),
    });
    if (status === 410 || (status === 400 && reason && GONE_REASONS.has(reason))) return { kind: 'gone', status, reason };
    return status === 200 ? { kind: 'sent', status } : { kind: 'failed', status, ...(reason ? { reason } : {}) };
  } catch {
    return { kind: 'failed' };
  }
}

/** The provider token, made again once it is JWT_REUSE_S old, or at once for another key or team (apns.json changed). */
export class ApnsTokens {
  private made: { jwt: string; at: number; signer: string } | null = null;
  token(config: ApnsConfig, nowMs: number): string {
    const now = Math.floor(nowMs / 1000);
    const signer = `${config.keyId}|${config.teamId}`;
    if (!this.made || this.made.signer !== signer || now - this.made.at >= JWT_REUSE_S) this.made = { jwt: apnsJwt(config, now), at: now, signer };
    return this.made.jwt;
  }
}

/**
 * The real transport: one HTTP/2 connection per host, opened on the first send and kept (Apple asks for that). A request
 * that fails or times out ends its connection (one that died while the Mac slept answers nothing): the next opens anew.
 * `open` and `timeoutMs`: for the tests.
 */
export function http2Transport(open: (host: string) => ClientHttp2Session = (host) => connect(`https://${host}`), timeoutMs = SEND_TIMEOUT_MS): ApnsTransport {
  const sessions = new Map<string, ClientHttp2Session>();
  const forget = (host: string, session: ClientHttp2Session) => { if (sessions.get(host) === session) sessions.delete(host); };
  const sessionTo = (host: string) => {
    const kept = sessions.get(host);
    if (kept && !kept.closed && !kept.destroyed) return kept;
    const session = open(host);
    session.on('error', () => forget(host, session));
    session.on('close', () => forget(host, session));
    session.on('goaway', () => forget(host, session));
    session.unref();
    sessions.set(host, session);
    return session;
  };
  const drop = (host: string, session: ClientHttp2Session) => { forget(host, session); session.destroy(); };
  return (host, { path, headers, body }) => new Promise((resolve, reject) => {
    if (host !== APNS_HOSTS.production && host !== APNS_HOSTS.sandbox) { reject(new Error('not an APNs host')); return; }
    const session = sessionTo(host);
    const stream = session.request({ ':method': 'POST', ':path': path, ...headers, 'content-type': 'application/json' });
    stream.setTimeout(timeoutMs, () => { stream.close(); drop(host, session); reject(new Error('timeout')); });
    let status = 0;
    let text = '';
    stream.on('response', (head) => { status = Number(head[':status']); });
    stream.on('data', (chunk: Buffer) => { if (text.length < 4096) text += chunk.toString('utf8'); });
    stream.on('end', () => {
      const reason = reasonOf(text);
      resolve({ status, ...(reason ? { reason } : {}) });
    });
    stream.on('error', (error) => { drop(host, session); reject(error); });
    stream.end(body);
  });
}
