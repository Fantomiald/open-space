// Access control for the local bridge: Host/Origin allow-lists, a request-target parser that never throws,
// and the cookies. The master cookie's value is a secret kept in OFFICE_DIR (0600) so it survives restarts:
// a browser is authorised once through the /pair link, then http://127.0.0.1:<port> keeps working. It is only good
// under this computer's own names (127.0.0.1, localhost). The phone, once the user turns its access on, comes through
// `tailscale serve` (server/tailscale.ts) under https://<this computer>.ts.net, where only a device cookie is good (a
// token of its own, server/devices.ts), never the master one.
// Only readOrCreateSecret touches the disk; everything else is pure and unit-tested directly.
import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import type { IncomingMessage } from 'node:http';
import path from 'node:path';
import type { DeviceVia } from '../shared/devices.ts';

export interface AccessPolicy {
  /** exact `Host` header values accepted, e.g. "127.0.0.1:4848"; the phone's Tailscale name joins them while its access is on */
  allowedHosts: Set<string>;
  /** exact `Origin` header values accepted for WebSocket upgrades */
  allowedOrigins: Set<string>;
  /** of `allowedHosts`, the phone's Tailscale name: there, the master cookie is not good, only a device's */
  phoneHosts: Set<string>;
  secret: string;
}

export type AccessDecision = 'ok' | 'bad-host' | 'bad-origin' | 'bad-cookie';

/** Who a request comes from: a browser of this computer holding the master cookie, or a linked device. */
export type Principal = { kind: 'master' } | { kind: 'device'; deviceId: string };

/** Which of our names a request came under: this computer's own, or the phone's Tailscale name. */
export type HostKind = 'local' | 'phone';

export const SESSION_COOKIE = 'poste_session';
/** A device's own cookie ("<id>.<token>", server/devices.ts), under another name than the master one. */
export const DEVICE_COOKIE = 'os_device';
/** 400 days, the longest lifetime browsers accept */
const COOKIE_MAX_AGE_S = 400 * 24 * 3600;
const SECRET_PATTERN = /^[A-Za-z0-9_-]{43,}$/;

export const createSecret = () => randomBytes(32).toString('base64url');

/** The secret stored in `file`, created (0600, in a 0700 folder) on first use or when the file is unreadable. */
export function readOrCreateSecret(file: string): string {
  try {
    const stored = readFileSync(file, 'utf8').trim();
    if (SECRET_PATTERN.test(stored)) return stored;
  } catch { /* first launch */ }
  mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  const secret = createSecret();
  writeFileSync(file, `${secret}\n`, { mode: 0o600 });
  return secret;
}

/** Builds the allow-lists for the loopback addresses of the given ports. */
export function loopbackPolicy(ports: number[], secret: string): AccessPolicy {
  const names = ['localhost', '127.0.0.1'];
  return {
    allowedHosts: new Set(ports.flatMap((port) => names.map((name) => `${name}:${port}`))),
    allowedOrigins: new Set(ports.flatMap((port) => names.map((name) => `http://${name}:${port}`))),
    phoneHosts: new Set(),
    secret,
  };
}

/** Lets the phone's browser in under this computer's Tailscale name (https://<name>, through `tailscale serve`). */
export function allowPhone(policy: AccessPolicy, name: string) {
  for (const host of [name, `${name}:443`]) { policy.allowedHosts.add(host); policy.phoneHosts.add(host); }
  policy.allowedOrigins.add(`https://${name}`);
}

export function forgetPhone(policy: AccessPolicy, name: string) {
  for (const host of [name, `${name}:443`]) { policy.allowedHosts.delete(host); policy.phoneHosts.delete(host); }
  policy.allowedOrigins.delete(`https://${name}`);
}

/** The phone's name when `host` is its mods address (<name>:8443, see allowPhone), else null. */
export function phoneModsHost(policy: AccessPolicy, host: string, modsPort: number): string | null {
  const suffix = `:${modsPort}`;
  if (!host.endsWith(suffix)) return null;
  const name = host.slice(0, -suffix.length);
  return policy.allowedOrigins.has(`https://${name}`) ? name : null;
}

/** Constant-time comparison (both sides hashed first so lengths never leak). */
export function secretsMatch(expected: string, provided: unknown): boolean {
  if (typeof provided !== 'string' || provided.length === 0) return false;
  const digest = (value: string) => createHash('sha256').update(value).digest();
  return timingSafeEqual(digest(expected), digest(provided));
}

/** The value of one cookie in a `Cookie` header, or null. */
export function readCookie(header: string | undefined, name: string): string | null {
  for (const part of (header ?? '').split(';')) {
    const separator = part.indexOf('=');
    if (separator > 0 && part.slice(0, separator).trim() === name) return part.slice(separator + 1).trim();
  }
  return null;
}

/** HttpOnly: page scripts never see it. SameSite=Strict: no other site can make the browser send it. */
export const sessionCookie = (secret: string) => `${SESSION_COOKIE}=${secret}; Path=/; Max-Age=${COOKIE_MAX_AGE_S}; HttpOnly; SameSite=Strict`;

/** Secure as well: it is only ever set under the phone's https addresses. */
export const deviceCookie = (value: string) => `${DEVICE_COOKIE}=${value}; Path=/; Max-Age=${COOKIE_MAX_AGE_S}; HttpOnly; Secure; SameSite=Strict`;
/** Takes back the master cookie a phone was given by the old /pair link: it is no longer good there. */
export const clearedSessionCookie = `${SESSION_COOKIE}=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict`;

export const hasSessionCookie = (policy: AccessPolicy, req: IncomingMessage) => secretsMatch(policy.secret, readCookie(req.headers.cookie, SESSION_COOKIE));

/** Which of our names a request came under (HostKind); null for any other. */
export function hostKind(policy: AccessPolicy, req: IncomingMessage): HostKind | null {
  if (!hostAllowed(policy, req)) return null;
  const host = String(req.headers.host).toLowerCase();
  return policy.phoneHosts.has(host) ? 'phone' : 'local';
}

/** The way a device comes in under that kind of name (shared/devices.ts DeviceVia); null under this computer's own. */
export const viaOf = (kind: HostKind | null): DeviceVia | null => (kind === 'phone' ? 'tailscale' : null);

/**
 * Who a request comes from: the master cookie under this computer's own names only, a device's cookie under the
 * phone's names only (`deviceOf`: the device a cookie value is good for, if it was linked that way, server/devices.ts).
 * Null: nobody we know.
 */
export function principalOf(policy: AccessPolicy, req: IncomingMessage, deviceOf: DeviceOf): Principal | null {
  const kind = hostKind(policy, req);
  if (kind === 'local') return hasSessionCookie(policy, req) ? { kind: 'master' } : null;
  const via = viaOf(kind);
  if (!via) return null;
  const value = readCookie(req.headers.cookie, DEVICE_COOKIE);
  const deviceId = value ? deviceOf(value, via) : null;
  return deviceId ? { kind: 'device', deviceId } : null;
}

/** The device a device cookie's value is good for, when it was linked the way the request came (`via`); else null. */
export type DeviceOf = (cookie: string, via: DeviceVia) => string | null;

/**
 * Parses a request target ("/path?query"). Returns null for anything that is not a plain
 * origin-form target: "//host/x" and "/\host" would otherwise be read as a different authority,
 * and `new URL` throws on some of them.
 */
export function parseRequestUrl(target: string | undefined): URL | null {
  if (target?.[0] !== '/' || target[1] === '/' || target[1] === '\\') return null;
  try {
    return new URL(target, 'http://localhost');
  } catch {
    return null;
  }
}

/** DNS-rebinding guard: the Host header must be one of our own loopback names. */
export function hostAllowed(policy: AccessPolicy, req: IncomingMessage): boolean {
  const host = req.headers.host;
  return typeof host === 'string' && policy.allowedHosts.has(host.toLowerCase());
}

/**
 * Where a request comes from, for Settings > Devices: under the phone's name it reaches us from `tailscale serve` on
 * this computer, which names the device's Tailscale address in X-Forwarded-For; otherwise the socket's own.
 */
export function clientAddress(policy: AccessPolicy, req: IncomingMessage): string {
  const forwarded = hostKind(policy, req) === 'phone' ? String(req.headers['x-forwarded-for'] ?? '').split(',')[0]!.trim() : '';
  return /^[0-9A-Fa-f:.]{2,45}$/.test(forwarded) ? forwarded : req.socket?.remoteAddress ?? '';
}

/** Whether a request comes from Open Space's own page (its Origin), as the WebSocket and the uploads must. */
export function originAllowed(policy: AccessPolicy, req: IncomingMessage): boolean {
  const origin = req.headers.origin;
  return typeof origin === 'string' && policy.allowedOrigins.has(origin);
}

/**
 * Everything a WebSocket upgrade must satisfy: Host, Origin and a cookie good under that Host (principalOf). A device's
 * also needs its proof, checked by the caller (server/devices.ts proofValid).
 */
export function checkUpgrade(policy: AccessPolicy, req: IncomingMessage, deviceOf: DeviceOf): { decision: AccessDecision; caller: Principal | null } {
  if (!hostAllowed(policy, req)) return { decision: 'bad-host', caller: null };
  if (!originAllowed(policy, req)) return { decision: 'bad-origin', caller: null };
  const caller = principalOf(policy, req, deviceOf);
  return caller ? { decision: 'ok', caller } : { decision: 'bad-cookie', caller: null };
}
