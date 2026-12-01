// Access control for the local bridge: Host/Origin allow-lists, a request-target parser that never throws,
// and the session cookie. The cookie value is a secret kept in OFFICE_DIR (0600) so it survives restarts:
// a browser is authorised once through the /pair link, then http://127.0.0.1:<port> keeps working. The phone, once the
// user turns its access on, comes through `tailscale serve` (server/tailscale.ts) under https://<this computer>.ts.net.
// Only readOrCreateSecret touches the disk; everything else is pure and unit-tested directly.
import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import type { IncomingMessage } from 'node:http';
import path from 'node:path';

export interface AccessPolicy {
  /** exact `Host` header values accepted, e.g. "127.0.0.1:4848"; the phone's Tailscale name joins them while its access is on */
  allowedHosts: Set<string>;
  /** exact `Origin` header values accepted for WebSocket upgrades */
  allowedOrigins: Set<string>;
  secret: string;
}

export type AccessDecision = 'ok' | 'bad-host' | 'bad-origin' | 'bad-cookie';

export const SESSION_COOKIE = 'poste_session';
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
    secret,
  };
}

/** Lets the phone's browser in under this computer's Tailscale name (https://<name>, through `tailscale serve`). */
export function allowPhone(policy: AccessPolicy, name: string) {
  for (const host of [name, `${name}:443`]) policy.allowedHosts.add(host);
  policy.allowedOrigins.add(`https://${name}`);
}

export function forgetPhone(policy: AccessPolicy, name: string) {
  for (const host of [name, `${name}:443`]) policy.allowedHosts.delete(host);
  policy.allowedOrigins.delete(`https://${name}`);
}

/** How many connected machines relay through each Host (two daemons may pick the same port), by policy. */
const relayHosts = new WeakMap<AccessPolicy, Map<string, number>>();

/**
 * Lets in the requests a remote machine's daemon relays to this bridge (server/machine-link.ts): its sessions reach the
 * open-space MCP server at 127.0.0.1:<relayPort> on the machine, so that is their Host. Only the Host: the MCP routes
 * ask for no Origin, and everything else still needs the cookie. A Host the policy had already (this bridge's own
 * port) is never taken back by disallowRelayHost.
 */
export function allowRelayHost(policy: AccessPolicy, port: number) {
  const host = `127.0.0.1:${port}`;
  const counts = relayHosts.get(policy) ?? new Map<string, number>();
  relayHosts.set(policy, counts);
  const count = counts.get(host);
  if (count === undefined && policy.allowedHosts.has(host)) return;
  counts.set(host, (count ?? 0) + 1);
  policy.allowedHosts.add(host);
}

export function disallowRelayHost(policy: AccessPolicy, port: number) {
  const host = `127.0.0.1:${port}`;
  const counts = relayHosts.get(policy);
  const count = counts?.get(host);
  if (!counts || !count) return;
  if (count > 1) { counts.set(host, count - 1); return; }
  counts.delete(host);
  policy.allowedHosts.delete(host);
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

export const hasSessionCookie = (policy: AccessPolicy, req: IncomingMessage) => secretsMatch(policy.secret, readCookie(req.headers.cookie, SESSION_COOKIE));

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

/** Everything a WebSocket upgrade must satisfy: Host, Origin and the session cookie. */
export function checkUpgrade(policy: AccessPolicy, req: IncomingMessage): AccessDecision {
  if (!hostAllowed(policy, req)) return 'bad-host';
  const origin = req.headers.origin;
  if (typeof origin !== 'string' || !policy.allowedOrigins.has(origin)) return 'bad-origin';
  if (!hasSessionCookie(policy, req)) return 'bad-cookie';
  return 'ok';
}
