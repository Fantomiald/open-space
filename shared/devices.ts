// The phones (and any other browser) linked to this computer (server/src/devices/linked/devices.rs), and the other computers running Snowkite,
// through Tailscale (shared/access.ts): what the desktop's Settings > Devices shows, and the verification code both screens compute
// during a pairing. Each device has a token of its own, never the master secret, and a key of its own kept by its
// browser (WebCrypto, not extractable).
import { ACCESS_OFF, type AccessState } from './access.ts';
import type { ClientMessage, Preferences } from './protocol.ts';

/** The cookie of a page of this computer, holding the secret of OFFICE_DIR (the server's `SESSION_COOKIE`). */
export const SESSION_COOKIE = 'poste_session';
/** At most this many devices linked at once. */
export const MAX_DEVICES = 5;
/** How long an offer (the QR code) can be scanned, and its request approved. */
export const OFFER_TTL_MS = 2 * 60_000;
/** A device not used for this long is unlinked on its own (sliding: each connection starts it again). */
export const DEVICE_IDLE_MS = 30 * 24 * 3600_000;
export const MAX_DEVICE_NAME = 40;

/**
 * How a device was linked, so how it comes in: under this computer's Tailscale name, the only access there is. Its
 * cookie belongs to that address (a browser keeps cookies per origin). Kept in devices.json, so that a device linked
 * through an access that no longer exists is recognised and dropped (server/src/devices/linked/devices.rs).
 */
export type DeviceVia = 'tailscale';
export const DEVICE_VIAS: readonly DeviceVia[] = ['tailscale'];

/**
 * What a linked device is: a phone (or any browser) showing the page, or another computer's Snowkite. Set by the offer it
 * was linked with, each kind through its own address, and kept in devices.json (`scope`).
 */
export type DeviceKind = 'mobile' | 'computer';
export const DEVICE_KINDS: readonly DeviceKind[] = ['mobile', 'computer'];

/**
 * A device as the desktop's page sees it: never its token, its key nor its subscription. `lastAddress`: '' until it
 * first connected; `notifications`: whether it subscribed to them (server/src/devices/push/).
 */
export interface DeviceInfo { id: string; name: string; kind: DeviceKind; via: DeviceVia; createdAt: number; lastSeenAt: number; lastAddress: string; notifications: boolean }

/**
 * The pairing under way, through one access (`via`), of one `kind` of device: the offer behind the QR code (`url`,
 * https://<name>/link#<id>.<code>, /computer# for a computer), until `expiresAt`, and the request made on it, with its
 * verification code; `approved` once the desktop said yes, until the device takes its token.
 */
export interface PairingState {
  via: DeviceVia;
  kind: DeviceKind;
  url: string;
  expiresAt: number;
  request: { id: string; name: string; code: string; approved?: true } | null;
}

export interface DevicesState {
  devices: DeviceInfo[];
  pairing: PairingState | null;
  max: number;
  /** how a phone reaches this computer: each access as it really is (shared/access.ts) */
  access: Record<DeviceVia, AccessState>;
}

export const NO_DEVICES: DevicesState = { devices: [], pairing: null, max: MAX_DEVICES, access: { tailscale: ACCESS_OFF } };

/**
 * What the desktop lets the linked phones do on top of following and driving the sessions (Settings > Devices,
 * Preferences.devicePermissions): which messages each one opens is server/src/devices/linked/device_scope.rs's. `full`: everything a
 * browser of this computer does, the keys and the devices included, but the permissions themselves.
 */
export const DEVICE_PERMISSIONS = ['notes', 'files', 'branches', 'triggers', 'preferences', 'full'] as const;
export type DevicePermission = (typeof DEVICE_PERMISSIONS)[number];
export type DevicePermissions = Record<DevicePermission, boolean>;
/** A settings file from before these permissions gets them: the notes, and nothing else. */
export const DEFAULT_DEVICE_PERMISSIONS: DevicePermissions = { notes: true, files: false, branches: false, triggers: false, preferences: false, full: false };

/** The permissions found in untrusted JSON, a permission missing or not a boolean taking its default; null when it is no object. */
export function parseDevicePermissions(raw: unknown): DevicePermissions | null {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return null;
  const found = raw as Record<string, unknown>;
  return Object.fromEntries(DEVICE_PERMISSIONS.map((permission) => [permission, typeof found[permission] === 'boolean' ? found[permission] : DEFAULT_DEVICE_PERMISSIONS[permission]])) as DevicePermissions;
}

/**
 * What a linked device may send now, as the server tells its page (hello.device.scope, then `deviceScope` when the
 * desktop changes the permissions): the message types, and the settings a `preferences` message of its may carry.
 * The page hides the rest; the server refuses it whatever the page shows. `full`: the desktop gave it full access, the
 * page then shows everything as a browser of this computer does.
 */
/** Settings no device changes, a full one included: its own permissions and the lines that launch a program (the added agents'). */
export const MASTER_ONLY_PREFERENCES = ['devicePermissions', 'agents', 'projectScripts', 'worktreesFolder', 'lidAwake', 'cachesFreed'] as const satisfies readonly (keyof Preferences)[];
export interface DeviceScope { messages: ClientMessage['t'][]; preferences: (keyof Preferences)[]; full?: true }

/** The device's name as typed: control characters out, spaces folded, bounded; null when nothing is left. */
export function deviceName(raw: unknown): string | null {
  if (typeof raw !== 'string') return null;
  // biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what this removes
  const name = raw.replace(/[\u0000-\u001f\u007f-\u009f]/g, '').replace(/\s+/g, ' ').trim().slice(0, MAX_DEVICE_NAME);
  return name || null;
}

/**
 * A name to start from, "<browser> · <device>" ("Firefox · Android", "Safari · iPhone"): pairing binds one browser, and the
 * name says which. A part the user agent does not give is left out; none: \`fallback\`.
 */
export function guessedDeviceName(userAgent: string, touchPoints: number, fallback: string): string {
  const browser = /\b(?:Firefox|FxiOS)\//.test(userAgent) ? 'Firefox'
    : /\b(?:EdgA?|EdgiOS)\//.test(userAgent) ? 'Edge'
    : /\bOPR\//.test(userAgent) ? 'Opera'
    : /\bSamsungBrowser\//.test(userAgent) ? 'Samsung Internet'
    : /\b(?:Chrome|CriOS)\//.test(userAgent) ? 'Chrome'
    : /\bVersion\/[\d.]+.*\bSafari\//.test(userAgent) ? 'Safari'
    : '';
  const device = /\biPhone\b/.test(userAgent) ? 'iPhone'
    : /\biPad\b/.test(userAgent) || (/\bMacintosh\b/.test(userAgent) && touchPoints > 1) ? 'iPad'
    : /\bAndroid\b/.test(userAgent) ? 'Android'
    : '';
  return [browser, device].filter(Boolean).join(' · ').slice(0, MAX_DEVICE_NAME) || fallback;
}

/**
 * The 6 digits both screens show while a phone asks to be linked: HMAC-SHA256 keyed by the offer's code (from the QR)
 * over the phone's nonce, cut down as HOTP does (RFC 4226 §5.3, with SHA-256 as TOTP allows, RFC 6238). Someone who photographed the QR and asks first sends
 * another nonce, so the desktop shows digits that differ from the user's phone. WebCrypto: the same code in Node and
 * in the browser.
 */
export async function verificationCode(code: string, nonce: string): Promise<string> {
  const encoder = new TextEncoder();
  const key = await crypto.subtle.importKey('raw', encoder.encode(code), { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  const mac = new Uint8Array(await crypto.subtle.sign('HMAC', key, encoder.encode(nonce)));
  const offset = mac[mac.length - 1]! & 0x0f;
  const value = ((mac[offset]! & 0x7f) << 24) | (mac[offset + 1]! << 16) | (mac[offset + 2]! << 8) | mac[offset + 3]!;
  return String(value % 1_000_000).padStart(6, '0');
}

/** "418207" as shown: "418 207". */
export const spacedCode = (code: string) => `${code.slice(0, 3)} ${code.slice(3)}`;
