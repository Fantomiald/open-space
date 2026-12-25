// The web side of the bridge: serves the compiled UI, the /pair link that authorises a browser of this computer, the
// /link page and endpoints that link a phone (server/devices.ts), and upgrades /ws to a WebSocket. Every request goes
// through the Host check; the WebSocket also needs the Origin and a cookie good under that Host (security.ts principalOf),
// and a device's its proof.
import { createReadStream, statSync } from 'node:fs';
import { readFile, stat } from 'node:fs/promises';
import http from 'node:http';
import path from 'node:path';
import { pipeline } from 'node:stream/promises';
import { WebSocketServer, type WebSocket } from 'ws';
import { ATTACHMENT_NAME, readBundle, SHOWN_EXTENSIONS, VIDEO_EXTENSIONS } from './attachments.ts';
import { PREVIEW_TYPES, TEXT_EXTENSIONS } from '../shared/protocol.ts';
import { relativePath } from './messages.ts';
import { resolveInside } from './paths.ts';
import { MAX_UPLOAD_BYTES, saveUpload, uploadPath } from './uploads.ts';
import { principalOf, checkUpgrade, clearedSessionCookie, clientAddress, deviceCookie, hasSessionCookie, hostAllowed, hostKind, originAllowed, parseRequestUrl, phoneModsHost, secretsMatch, sessionCookie, viaOf, type AccessPolicy, type DeviceOf, type Principal } from './security.ts';
import type { DeviceKind, DevicePermissions, DeviceVia } from '../shared/devices.ts';
import { PICTURE_QUALITIES, type PictureQuality } from '../shared/simulator.ts';
import { parseClaimInput, parseLinkInput, parseTrustedInput, type ClaimOutcome, type DeviceKey, type LinkInput, type LinkOutcome } from './devices.ts';
import { ID_PATTERN } from '../shared/push.ts';
import { parsePushSubscription, type PushSubscription } from './push.ts';
import { isConnectionId } from '../shared/tools.ts';
import { st } from './i18n/index.ts';
import { isJson } from './json.ts';
import type { SignInAnswer } from './connections.ts';
import { MAX_RELAYED_BODY, type RelayedRequest } from './tool-relay.ts';
import { browserId } from '../shared/browser.ts';
import { isModId, PHONE_MODS_PORT } from '../shared/mods.ts';
import { TESTERS } from './browser.ts';
import { MAX_HOOK_BODY, type TriggerRunOutcome } from '../shared/triggers.ts';
import { MAX_MCP_BODY, type Caller, type McpReply } from './mcp.ts';
import { MANIFEST, SERVICE_WORKER } from '../shared/pwa.ts';
import { latestUpdate, manifestAnswer, openAsset } from './mobile-updates.ts';
import { type Dictation, ModelMissing } from './dictation.ts';
import { speechRate } from '../shared/dictation.ts';
import { type Transcriber, VoiceUnavailable } from './voice.ts';

/** The file types served: the compiled UI's, and what sessions send or publish. */
const TYPES: Record<string, string> = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.woff': 'font/woff', '.mp3': 'audio/mpeg', '.wav': 'audio/wav',
  '.png': 'image/png', '.jpg': 'image/jpeg', '.gif': 'image/gif', '.webp': 'image/webp',
  '.json': 'application/json', '.webmanifest': 'application/manifest+json', '.mp4': 'video/mp4', '.m4v': 'video/mp4', '.webm': 'video/webm', '.mov': 'video/quicktime',
};

/** What who asks for a file of a machine may do here: read a session's files, send a file from Atrium's own page. */
export interface MachineCaller { files: boolean; ownPage: boolean }

export interface WebServerOptions {
  policy: AccessPolicy;
  distDir: string;
  /** sounds made at startup (see sounds.ts), served under /sounds/ in dev mode too */
  soundsDir: string;
  /** pictures sent with messages (see attachments.ts), served under /attachments/ to paired browsers only */
  attachmentsDir: string;
  /** files of any kind the user sends with a message (see uploads.ts), received on POST /upload */
  uploadsDir: string;
  /** dev mode: the UI is served by Vite, the bridge only answers /ws */
  dev: boolean;
  devPort: number;
  /** a WebSocket let in: who it is (a browser of this computer, or a device) and where it comes from */
  onConnection: (socket: WebSocket, caller: Principal, address: string) => void;
  /** the linked devices (server/devices.ts): their cookies and proofs, and the pairing endpoints */
  devices?: {
    /** the device a device cookie's value is good for, if it was linked the way the request came */
    authenticate: DeviceOf;
    challenge: (deviceId: string) => string;
    proofValid: (deviceId: string, proof: string | null) => boolean;
    /** whether that device is another computer (server/computer-scope.ts), not a phone: asked before the phones' permissions */
    computer: (deviceId: string) => boolean;
    /** an answer given to that device, to cut once it is unlinked */
    hold?: (deviceId: string, res: http.ServerResponse) => void;
    /** whether an offer for that kind of device is open through that access: without one, its path answers 404 at once */
    offerOpen: (via: DeviceVia, kind: DeviceKind) => boolean;
    /** a request on the open offer, through that access; null: a body that is not one, counted as a wrong try */
    link: (input: LinkInput | null, via: DeviceVia, kind: DeviceKind) => Promise<LinkOutcome>;
    claim: (requestId: string, code: string, via: DeviceVia) => ClaimOutcome;
    /** whether `tailscale serve` names the computer's own Tailscale account (its Tailscale-User-Login) while the user trusts it */
    trusted: (login: string) => boolean;
    linkTrusted: (name: string, publicKey: DeviceKey, via: DeviceVia) => ClaimOutcome;
    /** "Refuser" on a notification: denies that request if it still waits and is a permission; false otherwise (never allows anything) */
    deny: (deviceId: string, sessionId: string, requestId: string, address: string) => boolean;
    /** "Autoriser" on the native app's Live Activity: allows that request, once, if it still waits, is a permission and asks for no keys; false otherwise */
    allow: (deviceId: string, sessionId: string, requestId: string, address: string) => boolean;
    /** the device's service worker got a new subscription from its push service (pushsubscriptionchange), or none */
    resubscribe: (deviceId: string, subscription: PushSubscription | null) => void;
  };
  /** the real path of a file of a session's folder (see files.ts), previewed by its explorer under /files/ */
  sessionFile?: (sessionId: string, relative: string, fromDevice: boolean) => string | null;
  /** /machines/<id>/…: the files of a linked machine, for a caller let in here (server/machine-files.ts) */
  machineFiles?: (req: http.IncomingMessage, res: http.ServerResponse, url: URL, may: MachineCaller) => void;
  /** what Settings > Devices lets the phones do now (Preferences.devicePermissions): a device reads /files/ only with `files` or `full` */
  devicePermissions?: () => DevicePermissions;
  log: (message: string, error?: unknown) => void;
  transcribe?: Transcriber;
  dictation?: Pick<Dictation, 'status' | 'install' | 'cancelInstall' | 'warm' | 'hear'>;
  /** the sessions' browsers (see browser.ts) */
  /** what a session's os-secret asks for (server/secrets.ts), behind its key */
  /**
   * the updates of the mobile app (server/mobile-updates.ts), signed by its publisher: served without a cookie, under
   * this computer's own names only (the Host check), as expo-updates makes its own requests
   */
  mobileUpdatesDir?: string;
  /** the user's mods: the folder the kit is served from, the port they are served on, each mod's key and its files (server/mods.ts) */
  mods?: { kitDir: string; port: number; key: (id: string) => string; file: (id: string, relative: string) => string | null };
  secrets?: {
    key: (sessionId: string) => string;
    known: (sessionId: string) => boolean;
    answer: (sessionId: string, action: string, form: URLSearchParams) => Promise<{ status: number; text: string }>;
  };
  /** the triggers' webhooks (server/triggers.ts): fires the trigger whose id and token match, with the body as data */
  hooks?: (id: string, token: string, body: string) => Promise<TriggerRunOutcome | 'unknown' | { refused: string }>;
  /** the tools the sessions reach through Open Space (server/tool-relay.ts), and where the browser comes back from their sign-in */
  tools?: {
    /** whether a session may use the connection now, and its key to it */
    known: (sessionId: string, connection: string) => boolean;
    key: (sessionId: string, connection: string) => string;
    relay: (connection: string, request: RelayedRequest, res: http.ServerResponse) => Promise<void>;
    answer: (answer: SignInAnswer) => 'done' | 'refused' | 'unknown';
  };
  /** the open-space MCP server (server/mcp.ts) */
  mcp?: {
    /** a session's key, and whether the session exists */
    key: (sessionId: string) => string;
    known: (sessionId: string) => boolean;
    /** the external program's key, null while that access is off */
    external: () => string | null;
    /** a messenger's agent's key, null for an unknown bot */
    messenger: (botId: string) => string | null;
    handle: (caller: Caller, body: string) => Promise<McpReply>;
  };
  /** the sessions' iOS simulators (see simulators.ts): the live picture, and one of it for the user's message */
  simulators?: {
    follow: (deviceId: string, cut: () => void) => () => void;
    watch: (sessionId: string, res: http.ServerResponse) => Promise<void>;
    /** the live screen as a video */
    stream: (sessionId: string, socket: WebSocket, quality?: PictureQuality) => Promise<void>;
    capture: (sessionId: string) => Promise<Buffer>;
    /** where the last film of its screen is */
    film: (sessionId: string) => string | null;
    /** a file of an app dropped on the page (dropped-apps.ts), false when it is refused */
    drop: (upload: string, name: string, bytes: Buffer) => Promise<boolean>;
  };
  /** the apps of the Mac, for the sessions that have them on (server/computer-mcp.ts, server/computer.ts) */
  computer?: {
    key: (sessionId: string) => string;
    /** whether the session has them on: its address does not exist otherwise */
    on: (sessionId: string) => boolean;
    handle: (sessionId: string, body: string) => Promise<McpReply>;
    watch: (sessionId: string, res: http.ServerResponse, deviceId: string | null) => void;
    icon: (sessionId: string, bundleId: string) => Promise<Buffer | null>;
  };
  browser?: {
    watch: (sessionId: string, lane: number, res: http.ServerResponse) => Promise<void>;
    /** `lane`: the session's own browser (0) or one of its testers' (see shared/browser.ts browserId) */
    version: (sessionId: string, lane: number) => Promise<Record<string, unknown>>;
    key: (sessionId: string) => string;
    known: (sessionId: string) => boolean;
    /** the browser's own WebSocket, launched if needed */
    socket: (sessionId: string, lane: number) => Promise<string>;
    connect: (client: WebSocket, upstreamUrl: string, sessionId: string, lane: number) => void;
    /** the browser shared by every session (see shared-browser.ts), which each owner reaches through Open Space */
    shared?: {
      /** a key of its own, given to the sessions that get the shared browser only (never to a restricted one) */
      key: (sessionId: string) => string;
      version: (sessionId: string, lane: number) => Promise<Record<string, unknown>>;
      /** the shared Chrome's own WebSocket, launched if needed */
      socket: (sessionId: string, lane: number) => Promise<string>;
      connect: (client: WebSocket, upstreamUrl: string, owner: string) => void;
    };
  };
}

/** /browser/<session>/shared/<key>[/lane/<n>]/devtools: an owner's Playwright connecting to the shared browser. */
/** an os-secret request: a few names and a short text, or one key (shared/secrets.ts MAX_SECRET_LENGTH, url-encoded) */
const MAX_SECRETS_FORM = 128 * 1024;
const MAX_RECORDING_BYTES = 25 * 1024 * 1024;
const SHARED_SOCKET = /^\/browser\/([\w-]{1,100})\/shared\/([^/]+)(?:\/lane\/([1-9]\d?))?\/devtools$/;
/** The WebSocket a session's Playwright reaches its own browser (or a tester's) by, through Open Space: it sees the agent's mouse. */
const OWN_SOCKET = /^\/browser\/([\w-]{1,100})\/cdp\/([^/]+)(?:\/lane\/([1-9]\d?))?\/devtools$/;

/**
 * A page a session published (its Artifact tool) or sent (SendUserFile) runs in a sandbox without allow-same-origin, even opened on its own: an
 * origin of its own, so no cookie, no access to Open Space's page nor to its server (whose Origin check refuses "null").
 * Like on claude.ai, it may load scripts, styles and fonts from the web, and open links in a new tab; only Open Space's
 * page may frame it.
 */
const PAGE_CSP = [
  'sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms',
  "default-src https: data: blob: 'unsafe-inline' 'unsafe-eval'", 'connect-src https:', "frame-ancestors 'self'", "base-uri 'none'",
].join('; ');
/** The same, for a page served with its files (see servePage): it may load them too, and nothing else of Open Space. */
const bundledPageCsp = (files: string) => PAGE_CSP.replace('default-src https:', `default-src ${files} https:`).replace('connect-src https:', `connect-src ${files} https:`);
/** An SVG a session sent is shown as a picture; opened on its own, it may not run anything either. */
/**
 * A mod's page (shared/mods.ts), served on a port of its own under a name of its own (<mod>.localhost): an origin that
 * is neither Open Space's nor another mod's, so its sandbox may keep it, which the players it embeds (YouTube…) need.
 * It loads its files and the kit (`'self'`) and may reach the web like a page; only Open Space's page (`framers`) frames it.
 */
const modCsp = (framers: string) => [
  'sandbox allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-forms allow-presentation',
  "default-src 'self' https: data: blob: 'unsafe-inline' 'unsafe-eval'", "connect-src 'self' https:", `frame-ancestors ${framers}`, "base-uri 'none'",
].join('; ');
/** Where a mod's page is served: <mod>.localhost on the mods port (any *.localhost reaches the loopback). */
const MOD_HOST = /^([a-z0-9][a-z0-9-]{0,39})\.localhost:(\d+)$/;
const SVG_CSP = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

/** The /link page (src/link/): its own script and style, its own endpoints, the installed app's manifest, nothing else. */
const LINK_CSP = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/** Where a request on an offer goes, for each kind of device: a path finds no offer of the other kind. */
const OFFER_PATHS = new Map<string, DeviceKind>([['/link', 'mobile'], ['/link/computer', 'computer']]);
/** What the /link endpoints take: a few short fields. */
const MAX_LINK_BODY = 4096;
/** POST /device/deny and /device/allow: the proof, a session and its request, nothing else (the path is the decision, never "always"). */
const ANSWER_KEYS = ['proof', 'requestId', 'sessionId'];
/** POST /link: a few tries a minute, every phone together; /link/claim is asked every 1.5 s while the desktop decides. */
/** What claude.ai wraps a published page in (the page starts with its own <title> and <style>, without <html> nor <head>). */
const PAGE_SKELETON = '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">'
  + '<style>:root{color-scheme:light}body{margin:0;font:14px system-ui,-apple-system,sans-serif}img{max-width:100%}[hidden]{display:none!important}</style>';

/**
 * Added to every page: Escape pressed in it never reaches Open Space's page around its frame, so the page tells it (the
 * viewer closes on it, Viewer.tsx).
 */
const ESCAPE_RELAY = "<script>addEventListener('keydown',function(e){if(e.key==='Escape')parent.postMessage('open-space:escape','*')})</script>";

const typeOf = (file: string) => TYPES[path.extname(file).toLowerCase()] ?? 'application/octet-stream';
const IMMUTABLE = 'private, max-age=31536000, immutable';
const pageHeaders = (csp: string) => ({
  'Content-Type': 'text/html; charset=utf-8', 'X-Content-Type-Options': 'nosniff', 'Cache-Control': IMMUTABLE,
  'Content-Security-Policy': csp, 'Referrer-Policy': 'no-referrer',
});

/**
 * How a file is answered, decided by the name it is asked by: here, and for the files of a machine (machine-files.ts).
 * `ranged`: a part of it may be asked for; `page`: it is shown as one.
 */
export interface Served { headers: http.OutgoingHttpHeaders; ranged?: boolean; page?: boolean }

/** /attachments/<name>: what a session sent or published, `title` the name to download it under (?name=), null to show it. */
export function attachmentAnswer(name: string, title: string | null): Served {
  const extension = path.extname(name).slice(1);
  const shown = title === null;
  const headers = { 'Content-Type': typeOf(name), 'Cache-Control': IMMUTABLE };
  // a page (an artifact, or an HTML file sent) is shown when asked without a name to download it under, sandboxed (see PAGE_CSP)
  if (name.endsWith('.html') && shown) return { page: true, headers: pageHeaders(PAGE_CSP) };
  // a video is played, by ranges: the browser asks for the parts it needs to start, then to jump ahead
  if (VIDEO_EXTENSIONS.has(extension) && shown) return { ranged: true, headers };
  // a sound too, played in the thread's small player
  const sound = PREVIEW_TYPES[extension.toLowerCase()];
  if (sound?.startsWith('audio/') && shown) return { ranged: true, headers: { ...headers, 'Content-Type': sound } };
  if (TEXT_EXTENSIONS.has(extension) && shown) return { headers: { ...headers, 'Content-Type': 'text/plain; charset=utf-8', 'Content-Security-Policy': 'sandbox' } };
  // pictures are shown; any other file a session sent never runs in the page: it is downloaded
  const saved = (title ?? name).replace(/[^\w.\- ]/g, '_').slice(0, 120) || name;
  return {
    headers: {
      ...headers,
      ...(extension === 'svg' ? { 'Content-Security-Policy': SVG_CSP } : {}),
      ...(shown && SHOWN_EXTENSIONS.has(extension) ? {} : { 'Content-Type': 'application/octet-stream', 'Content-Disposition': `attachment; filename="${saved}"` }),
    },
  };
}

/** /uploads/<id>: a file the user sent: a picture, a PDF, a video or a sound played, a text read, anything else downloaded. */
export function uploadAnswer(fileName: string, download: boolean): Served {
  const extension = path.extname(fileName).slice(1).toLowerCase(), type = PREVIEW_TYPES[extension];
  if (type && !download) return { ranged: true, headers: { 'Content-Type': type, 'Cache-Control': IMMUTABLE, ...(type === 'image/svg+xml' ? { 'Content-Security-Policy': SVG_CSP } : {}) } };
  if (TEXT_EXTENSIONS.has(extension) && !download) return { headers: { 'Content-Type': 'text/plain; charset=utf-8', 'Content-Security-Policy': 'sandbox' } };
  return { ranged: true, headers: { 'Content-Type': 'application/octet-stream', 'Cache-Control': IMMUTABLE, 'Content-Disposition': `attachment; filename*=UTF-8''${encodeURIComponent(fileName)}` } };
}

/** /files/<session>/<path>: the file changes as the session works: asked again each time; an SVG never runs anything (see SVG_CSP). */
export const previewAnswer = (type: string): Served => ({ ranged: true, headers: { 'Content-Type': type, 'Cache-Control': 'no-cache', ...(type === 'image/svg+xml' ? { 'Content-Security-Policy': SVG_CSP } : {}) } });
/** What the browser shows once back from a tool's sign-in. */
const SIGNED_IN_CSP = "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const signedInPage = ({ title, text }: { title: string; text: string }) => `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Atrium</title>`
  + '<style>:root{color-scheme:dark}body{margin:0;min-height:100vh;display:grid;place-content:center;gap:8px;padding:24px;text-align:center;background:#0c0d11;color:#eceef4;font:15px/1.5 system-ui,-apple-system,sans-serif}h1{margin:0;font-size:22px;letter-spacing:-.02em}p{margin:0;color:#9a9fae}</style>'
  + `<h1>${title}</h1><p>${text}</p>`;

/** What answers with a file or a stream that may last: cut when its device is unlinked. */
const HELD_PATHS = ['/browser/', '/machines/', '/files/', '/uploads/', '/attachments/'];

type McpOptions = NonNullable<WebServerOptions['mcp']>;

/**
 * A request's address as the log keeps it (Settings > Logs, the console): its first segment alone. What follows may be
 * a key (/mcp/<session>/<key>, /secrets, /browser, /mods, /hooks) and the query a secret (/pair?secret=).
 */
export function loggedPath(url: string | undefined): string {
  const whole = String(url ?? '');
  const first = /^\/[^/?#]{0,60}/.exec(whole)?.[0] ?? '';
  return whole.length > first.length ? `${first}/…` : first;
}

/** Who an MCP address is for, when its key matches: /<session>/<key>, /external/<key> or /messenger/<bot>/<key>. */
function mcpCaller(mcp: McpOptions, parts: readonly string[]): Caller | null {
  const [who = '', first = '', second, ...rest] = parts;
  if (rest.length) return null;
  if (who === 'messenger') {
    const key = second === undefined ? null : mcp.messenger(first);
    return key && secretsMatch(key, second ?? '') ? { messenger: first } : null;
  }
  if (second !== undefined) return null;
  if (who === 'external') {
    const key = mcp.external();
    return key && secretsMatch(key, first) ? { external: true } : null;
  }
  return /^[\w-]{1,100}$/.test(who) && mcp.known(who) && secretsMatch(mcp.key(who), first) ? { session: who } : null;
}

export function createWebServer(options: WebServerOptions) {
  const { policy, distDir, soundsDir, attachmentsDir, uploadsDir, dev, devPort, log } = options;
  const deviceOf: DeviceOf = (cookie, via) => options.devices?.authenticate(cookie, via) ?? null;
  /** a browser of this computer with the master cookie, or a linked device under the phone's name (security.ts principalOf) */
  const principalOfRequest = (req: http.IncomingMessage) => principalOf(policy, req, deviceOf);
  const authorised = (req: http.IncomingMessage) => principalOfRequest(req) !== null;
  const fromComputer = (caller: Principal | null) => caller?.kind === 'device' && !!options.devices?.computer(caller.deviceId);
  /**
   * A session's files: a linked computer reads them; a phone only while the desktop lets phones read them or gave them
   * full access (asked again on each request).
   */
  const mayReadFiles = (caller: Principal) => {
    if (caller.kind !== 'device' || fromComputer(caller)) return true;
    const permissions = options.devicePermissions?.();
    return !!(permissions?.files || permissions?.full);
  };
  // the WebSocket under each name the page may be opened by (wss for the phone's https): Safari does not count it as 'self'
  const appCsp = () => [
    "default-src 'self'", "script-src 'self'", "style-src 'self' 'unsafe-inline'", `img-src 'self' data: blob:`,
    "font-src 'self' data:", "media-src 'self' blob: data:", "worker-src 'self' blob:",
    `connect-src 'self' ${[...policy.allowedHosts].flatMap((host) => [`ws://${host}`, `wss://${host}`]).join(' ')}`, "object-src 'none'", "base-uri 'none'", "frame-ancestors 'none'",
    ...(options.mods ? [`frame-src 'self' http://*.localhost:${options.mods.port} ${[...policy.allowedOrigins].filter((origin) => origin.startsWith('https://')).map((origin) => `${origin}:${PHONE_MODS_PORT}`).join(' ')}`] : []),
  ].join('; ');

  /** A file sent whole, or the one range asked for ("bytes=start-end", "bytes=start-", "bytes=-suffix"). */
  function serveRanges(file: string, req: http.IncomingMessage, res: http.ServerResponse, more: http.OutgoingHttpHeaders = {}) {
    const size = statSync(file).size;
    const headers = { 'Content-Type': TYPES[path.extname(file).toLowerCase()] ?? 'application/octet-stream', 'X-Content-Type-Options': 'nosniff', 'Accept-Ranges': 'bytes', 'Cache-Control': 'private, max-age=31536000, immutable', ...more };
    const asked = /^bytes=(\d*)-(\d*)$/.exec(req.headers.range ?? '');
    if (!asked || (!asked[1] && !asked[2])) {
      res.writeHead(200, { ...headers, 'Content-Length': size });
      createReadStream(file).pipe(res);
      return;
    }
    const start = asked[1] ? Number(asked[1]) : Math.max(0, size - Number(asked[2]));
    const end = asked[1] && asked[2] ? Math.min(Number(asked[2]), size - 1) : size - 1;
    if (start > end || start >= size) { res.writeHead(416, { 'Content-Range': `bytes */${size}` }).end(); return; }
    res.writeHead(206, { ...headers, 'Content-Range': `bytes ${start}-${end}/${size}`, 'Content-Length': end - start + 1 });
    createReadStream(file, { start, end }).pipe(res);
  }

  async function serveFile(file: string, res: http.ServerResponse, headers: http.OutgoingHttpHeaders) {
    const info = await stat(file);
    if (!info.isFile()) throw Object.assign(new Error(`not a file: ${file}`), { code: 'EISDIR' });
    res.writeHead(200, { 'Content-Type': TYPES[path.extname(file).toLowerCase()] ?? 'application/octet-stream', 'X-Content-Type-Options': 'nosniff', 'Content-Length': info.size, ...headers });
    createReadStream(file).on('error', () => res.destroy()).pipe(res);
  }

  /**
   * /pair?secret=... sets the session cookie and goes back to the app (the link printed at startup, opened by `npm start`),
   * under this computer's own names only: under the phone's, a device is linked from Settings > Devices (/link).
   * /pair alone tells the page whether this browser is authorised (204) or not (401), so it can explain a refused WebSocket.
   */
  function pair(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const headers = { 'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer' };
    const secret = url.searchParams.get('secret');
    if (secret === null) { res.writeHead(authorised(req) ? 204 : 401, headers).end(); return; }
    if (hostKind(policy, req) !== 'local') { res.writeHead(403, headers).end('This link only works on the computer itself. Link a phone from Settings > Devices.'); return; }
    if (!secretsMatch(policy.secret, secret)) { res.writeHead(403, headers).end('Invalid authorisation link.'); return; }
    res.writeHead(303, { ...headers, 'Set-Cookie': sessionCookie(policy.secret), Location: '/' }).end();
  }

  /**
   * A file the user sends with a message (POST, the file as the body, its name in ?name=): kept in uploads/, answered
   * with its id, which the message then names. Like the WebSocket, only from Open Space's own page (Origin) with the
   * session cookie: another site cannot drop files here.
   */
  async function upload(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    if (req.method !== 'POST') { res.writeHead(405, { Allow: 'POST' }).end(); return; }
    if (!originAllowed(policy, req) || !authorised(req)) { res.writeHead(403).end(); return; }
    const declared = Number(req.headers['content-length']);
    if (!Number.isFinite(declared) || declared > MAX_UPLOAD_BYTES) { res.writeHead(413).end(); req.resume(); return; }
    const chunks: Buffer[] = [];
    let size = 0;
    for await (const chunk of req as AsyncIterable<Buffer>) {
      size += chunk.length;
      if (size > MAX_UPLOAD_BYTES) { res.writeHead(413).end(); req.destroy(); return; }
      chunks.push(chunk);
    }
    const id = saveUpload(uploadsDir, url.searchParams.get('name') ?? '', Buffer.concat(chunks));
    res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify({ id, size }));
  }

  function serveDictation(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    req.resume();
    const caller = principalOfRequest(req);
    const { dictation } = options;
    if (!caller || fromComputer(caller)) { res.writeHead(403).end(); return; }
    if (!dictation) { res.writeHead(404).end(); return; }
    const canInstall = caller.kind === 'master';
    if (req.method !== 'GET') {
      if (!originAllowed(policy, req)) { res.writeHead(403).end(); return; }
      const acts: Partial<Record<string, () => void>> = { 'POST /dictation/warm': () => dictation.warm(), 'POST /dictation/model': () => dictation.install(), 'DELETE /dictation/model': () => dictation.cancelInstall() };
      const act = acts[`${req.method} ${url.pathname}`];
      if (!act) { res.writeHead(404).end(); return; }
      if (!canInstall && url.pathname === '/dictation/model') { res.writeHead(403).end(); return; }
      act();
    } else if (url.pathname !== '/dictation/model') { res.writeHead(404).end(); return; }
    sendJson(res, 200, dictation.status(canInstall), { 'Cache-Control': 'no-store' });
  }

  async function transcribe(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    if (req.method !== 'POST') { res.writeHead(405, { Allow: 'POST' }).end(); return; }
    const caller = principalOfRequest(req);
    if (!originAllowed(policy, req) || !caller || fromComputer(caller)) { res.writeHead(403).end(); return; }
    const rate = speechRate(req.headers['content-type']);
    if (rate ? !options.dictation : !options.transcribe) { res.writeHead(404).end(); return; }
    const locale = url.searchParams.get('locale') ?? '';
    if (!rate && !/^[a-z]{2,3}(-[A-Z]{2})?$/.test(locale)) { res.writeHead(400).end(); return; }
    const declared = Number(req.headers['content-length']);
    if (!Number.isFinite(declared) || declared > MAX_RECORDING_BYTES) { res.writeHead(413).end(); req.resume(); return; }
    const chunks: Buffer[] = [];
    let size = 0;
    for await (const chunk of req as AsyncIterable<Buffer>) {
      size += chunk.length;
      if (size > MAX_RECORDING_BYTES) { res.writeHead(413).end(); req.destroy(); return; }
      chunks.push(chunk);
    }
    try {
      const bytes = Buffer.concat(chunks);
      const text = rate ? await options.dictation!.hear(bytes, rate) : await options.transcribe!(bytes, locale);
      sendJson(res, 200, { text }, { 'Cache-Control': 'no-store' });
    } catch (error) {
      if (error instanceof ModelMissing) { sendJson(res, 503, { model: 'missing' }); return; }
      if (error instanceof VoiceUnavailable) { sendJson(res, 503, { missing: error.missing }); return; }
      log('http: cannot transcribe a recording', error);
      res.writeHead(500).end();
    }
  }

  function sendPage(res: http.ServerResponse, page: string, csp: string) {
    res.writeHead(200, pageHeaders(csp));
    res.end(`${/^\s*<!doctype/i.test(page) ? page : `${PAGE_SKELETON}${page}`}${ESCAPE_RELAY}`);
  }

  /**
   * A published page with the files it loads (see bundlePage), at /pages/<bundle>/ and /pages/<bundle>/<published path>.
   * Its sandbox gives it an origin of its own, so the browser sends no cookie with what it loads: the bundle's name, the
   * hash of what it holds, is what lets a request in. Its links open in the browser, which has no cookie either.
   */
  async function servePage(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const [hash = '', ...rest] = url.pathname.slice('/pages/'.length).split('/');
    const bundle = /^[0-9a-f]{64}$/.test(hash) ? await readBundle(attachmentsDir, hash) : null;
    if (!bundle) { res.writeHead(404).end(); return; }
    let published: string;
    try { published = decodeURIComponent(rest.join('/')); } catch { res.writeHead(400).end(); return; }
    const isPage = published === '' || published === 'index.html';
    const name = isPage ? bundle.page : bundle.files[published];
    const stored = name && ATTACHMENT_NAME.test(name) ? resolveInside(attachmentsDir, name) : null;
    if (!name || !stored || !statSync(stored).isFile()) { res.writeHead(404).end(); return; }
    const own = `http://${req.headers.host}/pages/${hash}/`;
    if (name.endsWith('.html')) {
      // an uploaded asset is named from the root of the page's site ("/_blob/<id>"), here under the bundle
      const page = await readFile(stored, 'utf8');
      sendPage(res, isPage ? page.replaceAll('/_blob/', `/pages/${hash}/_blob/`) : page, bundledPageCsp(own));
      return;
    }
    await serveFile(stored, res, {
      'Cache-Control': 'private, max-age=31536000, immutable',
      ...(name.endsWith('.svg') ? { 'Content-Security-Policy': SVG_CSP } : {}),
    });
  }

  /** POST /simulator-app?upload=<id>&name=<path>: a file of an app (.app) dropped on a simulator, from Open Space's own page on this computer. */
  async function dropApp(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    if (!options.simulators || req.method !== 'POST' || principalOfRequest(req)?.kind !== 'master') { res.writeHead(404).end(); return; }
    if (!originAllowed(policy, req)) { res.writeHead(403).end(); return; }
    const chunks: Buffer[] = [];
    let size = 0;
    for await (const chunk of req as AsyncIterable<Buffer>) {
      size += chunk.length;
      if (size > MAX_UPLOAD_BYTES) { res.writeHead(413, { Connection: 'close' }).end(); return; }
      chunks.push(chunk);
    }
    const kept = await options.simulators.drop(url.searchParams.get('upload') ?? '', url.searchParams.get('name') ?? '', Buffer.concat(chunks));
    res.writeHead(kept ? 204 : 400).end();
  }

  /** /simulator/<session>/view: the live screen of a session's iOS simulator as pictures (as a video by a WebSocket, /live: see the upgrades), /shot: its screen now, to a page holding the session cookie; /film: its last film, to this computer's page or a device with full access. */
  async function serveSimulator(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const matched = /^\/simulator\/([\w-]{1,100}(?:\.\d)?)\/(view|shot|film)$/.exec(url.pathname);
    if (!options.simulators || req.method !== 'GET' || !matched) { res.writeHead(404).end(); return; }
    if (!authorised(req)) { res.writeHead(401).end(); return; }
    // the simulators stay at this computer, as the Mac's apps do: a linked computer sees none
    if (fromComputer(principalOfRequest(req))) { res.writeHead(404).end(); return; }
    const [, sessionId, kind] = matched;
    if (kind === 'view') {
      const viewer = principalOfRequest(req);
      if (viewer?.kind === 'device') res.on('close', options.simulators.follow(viewer.deviceId, () => { res.destroy(); }));
      await options.simulators.watch(sessionId, res);
      return;
    }
    if (kind === 'film') {
      const film = options.simulators.film(sessionId);
      if (!film || (principalOfRequest(req)?.kind !== 'master' && !options.devicePermissions?.().full)) { res.writeHead(404).end(); return; }
      serveRanges(film, req, res, { 'Content-Type': 'video/mp4', 'Cache-Control': 'no-store' });
      return;
    }
    const picture = await options.simulators.capture(sessionId).catch(() => null);
    if (!picture) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'Content-Type': 'image/png', 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff' }).end(picture);
  }

  /**
   * /browser/<session>/view?lane=n: the picture of a session's browser (lane: see browserId), to a page holding the session cookie.
   * /browser/<session>/cdp/<key>[/lane/<n>]/json/version/: asked by the session's Playwright before it connects (no
   * cookie: the key, given in its --mcp-config, is what lets it in), /lane/<n> by its nth tester's. Launches the browser.
   * /browser/<session>/shared/<key>[/lane/<n>]/json/version/: the same for the shared browser, whose WebSocket is then
   * Open Space's own (see SHARED_SOCKET), so that each owner sees its own tabs only.
   */
  async function serveBrowser(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const [sessionId = '', kind = '', key = '', ...rest] = url.pathname.slice('/browser/'.length).split('/');
    const browser = options.browser;
    if (!browser || req.method !== 'GET' || !/^[\w-]{1,100}$/.test(sessionId) || !browser.known(sessionId)) { res.writeHead(404).end(); return; }
    if (kind === 'view' && !key) {
      if (!authorised(req)) { res.writeHead(401).end(); return; }
      const lane = Number(url.searchParams.get('lane') ?? 0);
      await browser.watch(sessionId, Number.isInteger(lane) && lane >= 0 && lane < 100 ? lane : 0, res);
      return;
    }
    const asked = rest.filter(Boolean).join('/');
    const matched = /^(?:lane\/([1-9]\d?)\/)?json\/version$/.exec(asked);
    // the lanes of testers that exist only: the view of the shared browser is a lane too, never reached with this key
    const lane = matched && Number(matched[1] ?? 0) <= TESTERS ? matched : null;
    if (kind === 'shared') {
      if (!browser.shared || !lane || req.headers.origin !== undefined || !secretsMatch(browser.shared.key(sessionId), key)) { res.writeHead(404).end(); return; }
      const number = Number(lane[1] ?? 0);
      const version = await browser.shared.version(sessionId, number);
      const socket = `ws://${req.headers.host}/browser/${sessionId}/shared/${key}${number ? `/lane/${number}` : ''}/devtools`;
      res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify({ ...version, webSocketDebuggerUrl: socket }));
      return;
    }
    if (kind !== 'cdp' || !lane || req.headers.origin !== undefined || !secretsMatch(browser.key(sessionId), key)) { res.writeHead(404).end(); return; }
    const number = Number(lane[1] ?? 0);
    const version = await browser.version(sessionId, number);
    const socket = `ws://${req.headers.host}/browser/${sessionId}/cdp/${key}${number ? `/lane/${number}` : ''}/devtools`;
    res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify({ ...version, webSocketDebuggerUrl: socket }));
  }

  /**
   * POST /secrets/<session>/<key>/<action>, a form: what the session's os-secret asks for. No cookie: the key, in the
   * session's environment only, lets it in; never a page's request (no Origin).
   */
  async function serveSecrets(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const [sessionId = '', key = '', action = '', ...rest] = url.pathname.slice('/secrets/'.length).split('/');
    const secrets = options.secrets;
    if (!secrets || req.method !== 'POST' || rest.length || req.headers.origin !== undefined || !/^[\w-]{1,100}$/.test(sessionId) || !secrets.known(sessionId) || !secretsMatch(secrets.key(sessionId), key)) { res.writeHead(404).end(); return; }
    const chunks: Buffer[] = [];
    let size = 0;
    for await (const chunk of req as AsyncIterable<Buffer>) {
      size += chunk.length;
      if (size > MAX_SECRETS_FORM) { res.writeHead(413).end(); req.destroy(); return; }
      chunks.push(chunk);
    }
    const reply = await secrets.answer(sessionId, action, new URLSearchParams(Buffer.concat(chunks).toString('utf8')));
    res.writeHead(reply.status, { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store' }).end(reply.text);
  }

  /** A request's body as text, or null once it grows past `max` (answered 413). */
  async function readBody(req: http.IncomingMessage, res: http.ServerResponse, max: number): Promise<string | null> {
    const chunks: Buffer[] = [];
    let size = 0;
    for await (const chunk of req as AsyncIterable<Buffer>) {
      size += chunk.length;
      if (size > max) { res.writeHead(413).end(); req.destroy(); return null; }
      chunks.push(chunk);
    }
    return Buffer.concat(chunks).toString('utf8');
  }

  /**
   * POST /hooks/<trigger>/<token>: a webhook starting a trigger's run (server/triggers.ts). The only request let in
   * without the cookie nor our Host: a service (Jira) reaches it through a tunnel the user runs, which may pass its own
   * public name as Host. The DNS-rebinding guard the Host check is for protects what a page could read or drive; here a
   * caller learns nothing (202 or 404, no data back) and does nothing without the trigger's long random token, compared
   * in constant time. A browser's request (it carries an Origin) is refused, the body is bounded and handed to the
   * session as data, never as instructions.
   */
  async function serveHook(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const [id = '', token = '', ...rest] = url.pathname.slice('/hooks/'.length).split('/');
    if (!options.hooks || req.method !== 'POST' || rest.length || req.headers.origin !== undefined || !/^[a-z0-9]{8,32}$/.test(id) || !/^[\w-]{32,100}$/.test(token)) { res.writeHead(404).end(); req.resume(); return; }
    const declared = Number(req.headers['content-length'] ?? 0);
    if (declared > MAX_HOOK_BODY) { res.writeHead(413).end(); req.resume(); return; }
    const body = await readBody(req, res, MAX_HOOK_BODY);
    if (body === null) return;
    const outcome = await options.hooks(id, token, body);
    if (outcome === 'unknown') { res.writeHead(404).end(); return; }
    // a launch choice that fits nothing: the caller is told why, and nothing started
    if (typeof outcome === 'object') { res.writeHead(400, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify({ error: outcome.refused })); return; }
    res.writeHead(202, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify({ outcome }));
  }

  /**
   * POST /mcp/<session>/<key>, /mcp/external/<key> or /mcp/messenger/<bot>/<key>: the open-space MCP server
   * (server/mcp.ts). No cookie: the key, in the session's --mcp-config, given to the user's program or to a messenger's
   * agent, lets it in; never a page's request (no Origin), never under the phone's names (a key read on the computer
   * does not open it from the tailnet).
   */
  async function serveMcp(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const parts = url.pathname.slice('/mcp/'.length).split('/');
    const mcp = options.mcp;
    const caller = mcp && req.headers.origin === undefined && hostKind(policy, req) === 'local' ? mcpCaller(mcp, parts) : null;
    const allowed = !!caller;
    if (!allowed) { res.writeHead(404).end(); req.resume(); return; }
    // no stream opened by a GET, no session to end: a POST per message
    if (req.method !== 'POST') { res.writeHead(405, { Allow: 'POST' }).end(); req.resume(); return; }
    const body = await readBody(req, res, MAX_MCP_BODY);
    if (body === null) return;
    const reply = await mcp!.handle(caller!, body);
    if (reply.json === null) { res.writeHead(reply.status).end(); return; }
    const payload = JSON.stringify(reply.json);
    if (reply.sent) res.once('finish', reply.sent);
    if (!reply.notification) {
      res.writeHead(reply.status, { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(payload), 'Cache-Control': 'no-store' }).end(payload);
      return;
    }
    // something to tell the agent before the answer: both as the events of a stream (MCP's Streamable HTTP)
    const event = (data: string) => `event: message\ndata: ${data}\n\n`;
    res.writeHead(reply.status, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store' });
    res.write(event(JSON.stringify(reply.notification)));
    await reply.ready;
    res.end(event(payload));
  }

  /**
   * /computer/<session>/view: the picture of the app the session's agent uses, to a page holding the session cookie.
   * /computer/<session>/icon?app=<bundle id>: the icon of the app it is in or asks for, to the same pages.
   * /computer/<session>/<key>: the MCP server `computer` of that session, let in as serveMcp lets the other one.
   */
  async function serveComputer(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const [sessionId = '', key = '', ...rest] = url.pathname.slice('/computer/'.length).split('/');
    const computer = options.computer;
    if (!computer || rest.length || !/^[\w-]{1,100}$/.test(sessionId)) { res.writeHead(404).end(); req.resume(); return; }
    // the Mac's apps stay at the Mac: a linked computer sees neither their picture nor which one it is
    if (fromComputer(principalOfRequest(req))) { res.writeHead(404).end(); req.resume(); return; }
    if (key === 'view' && req.method === 'GET') {
      const caller = principalOfRequest(req);
      if (!caller) { res.writeHead(401).end(); return; }
      computer.watch(sessionId, res, caller.kind === 'device' ? caller.deviceId : null);
      return;
    }
    if (key === 'icon' && req.method === 'GET') {
      if (!principalOfRequest(req)) { res.writeHead(401).end(); return; }
      const icon = await computer.icon(sessionId, url.searchParams.get('app') ?? '');
      if (icon) res.writeHead(200, { 'Content-Type': 'image/png', 'Cache-Control': 'private, max-age=3600', 'X-Content-Type-Options': 'nosniff' }).end(icon);
      else res.writeHead(404).end();
      return;
    }
    const allowed = req.headers.origin === undefined && hostKind(policy, req) === 'local' && secretsMatch(computer.key(sessionId), key) && computer.on(sessionId);
    if (!allowed) { res.writeHead(404).end(); req.resume(); return; }
    if (req.method !== 'POST') { res.writeHead(405, { Allow: 'POST' }).end(); req.resume(); return; }
    const body = await readBody(req, res, MAX_MCP_BODY);
    if (body === null) return;
    const reply = await computer.handle(sessionId, body);
    if (reply.json === null) res.writeHead(reply.status).end();
    else sendJson(res, reply.status, reply.json);
  }

  /**
   * /relay/<session>/<connection>/<key>: a tool, for a session (server/tool-relay.ts), let in like /mcp/: by its key, never
   * from a page nor from a phone.
   */
  async function serveTool(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const [session = '', connection = '', key = '', ...rest] = url.pathname.slice('/relay/'.length).split('/');
    const tools = options.tools;
    const allowed = !!tools && !rest.length && req.headers.origin === undefined && req.headers['sec-fetch-mode'] !== 'navigate' && hostKind(policy, req) === 'local' && /^[\w-]{1,100}$/.test(session) && isConnectionId(connection)
      && secretsMatch(tools.key(session, connection), key) && tools.known(session, connection);
    if (!allowed) { res.writeHead(404).end(); req.resume(); return; }
    const body = await readBody(req, res, MAX_RELAYED_BODY);
    if (body === null) return;
    await tools.relay(connection, { method: req.method ?? '', headers: req.headers, body }, res);
  }

  /**
   * GET /relay/callback: the browser back from a tool's sign-in, from another site, so without our cookie: the state it
   * brings, made for this one sign-in, is what lets it in (server/connections.ts). It only ever gets a line of text.
   */
  function serveSignIn(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    req.resume();
    if (!options.tools || req.method !== 'GET' || hostKind(policy, req) !== 'local') { res.writeHead(404).end(); return; }
    const { searchParams: given } = url;
    const outcome = options.tools.answer({ state: given.get('state') ?? '', code: given.get('code'), issuer: given.get('iss') });
    const words = st.tools.back[outcome];
    res.writeHead(outcome === 'done' ? 200 : 400, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer', 'Content-Security-Policy': SIGNED_IN_CSP }).end(signedInPage(words));
  }

  /**
   * The mods port, under <mod>.localhost: /mods/<key>/<mod>/<file>, a file of that mod's folder, to its page (no cookie:
   * the key, in the address the page was given, lets it in), asked again each time since its session changes it;
   * /mod-kit/<file>, the kit every mod loads.
   */
  async function serveMod(req: http.IncomingMessage, res: http.ServerResponse) {
    const mods = options.mods;
    const url = parseRequestUrl(req.url);
    const host = String(req.headers.host).toLowerCase();
    const named = MOD_HOST.exec(host);
    // on the phone (tailscale serve), all mods share <name>:8443 and the path alone names the mod
    const onPhone = phoneModsHost(policy, host, PHONE_MODS_PORT) !== null;
    if (!mods || !url || !(onPhone || (named && Number(named[2]) === mods.port)) || (req.method !== 'GET' && req.method !== 'HEAD')) { res.writeHead(404).end(); return; }
    let parts: string[];
    try { parts = url.pathname.split('/').slice(1).map(decodeURIComponent); } catch { res.writeHead(400).end(); return; }
    if (parts[0] === 'mod-kit') {
      const file = resolveInside(mods.kitDir, parts.slice(1).join('/'));
      if (!file || !statSync(file).isFile()) { res.writeHead(404).end(); return; }
      await serveFile(file, res, { 'Cache-Control': 'no-cache' });
      return;
    }
    const [root = '', key = '', id = '', ...rest] = parts;
    const file = root === 'mods' && (onPhone || id === named?.[1]) && isModId(id) && secretsMatch(mods.key(id), key) ? mods.file(id, rest.join('/')) : null;
    if (!file) { res.writeHead(404).end(); return; }
    if (file.endsWith('.html')) {
      res.writeHead(200, {
        'Content-Type': 'text/html; charset=utf-8', 'X-Content-Type-Options': 'nosniff', 'Cache-Control': 'no-store',
        // its origin only, never the key in its path: a player (YouTube) refuses to play for a page that sends none
        'Content-Security-Policy': modCsp([...policy.allowedOrigins].join(' ')), 'Referrer-Policy': 'strict-origin',
      });
      res.end(await readFile(file));
      return;
    }
    await serveFile(file, res, { 'Cache-Control': 'no-store', ...(file.endsWith('.svg') ? { 'Content-Security-Policy': SVG_CSP } : {}) });
  }

  const sendJson = (res: http.ServerResponse, status: number, json: unknown, headers: http.OutgoingHttpHeaders = {}) => {
    const payload = JSON.stringify(json);
    res.writeHead(status, { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(payload), 'Cache-Control': 'no-store', ...headers }).end(payload);
  };

  /**
   * The phone linking itself (server/devices.ts), under the phone's Tailscale name only and from the /link page only
   * (its Origin); another computer links the same way, through POST /link/computer and /link/claim:
   * GET /link, the page (no cookie needed); POST /link, its request on the offer scanned; POST /link/claim, asked until
   * the desktop decides, which hands it its device cookie; POST /device/challenge, the nonce a linked device signs
   * before each WebSocket. Bodies are short JSON, checked field by field (devices.ts parseLinkInput), wrong tries counted per offer (5 cancel it), a request's claims bounded.
   */
  /** A short JSON body (MAX_LINK_BODY): null when it is none (not JSON, another type), undefined once answered (too long). */
  async function readJson(req: http.IncomingMessage, res: http.ServerResponse): Promise<unknown> {
    const json = String(req.headers['content-type']).startsWith('application/json') && Number(req.headers['content-length'] ?? 0) <= MAX_LINK_BODY;
    let body: string | null = '';
    if (json) body = await readBody(req, res, MAX_LINK_BODY);
    else req.resume();
    if (body === null) return undefined;
    try { return JSON.parse(body); } catch { return null; }
  }

  async function serveLink(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const headers = { 'Referrer-Policy': 'no-referrer' };
    if (url.pathname === '/link' && (req.method === 'GET' || req.method === 'HEAD')) {
      const page = dev ? null : resolveInside(distDir, 'link.html');
      if (!page || !statSync(page).isFile()) { res.writeHead(404).end(); return; }
      await serveFile(page, res, { ...headers, 'Cache-Control': 'no-cache', 'Content-Security-Policy': LINK_CSP, 'X-Frame-Options': 'DENY' });
      return;
    }
    const devices = options.devices;
    const via = viaOf(hostKind(policy, req));
    if (!devices || req.method !== 'POST' || !via) { res.writeHead(404).end(); req.resume(); return; }
    if (!originAllowed(policy, req)) { res.writeHead(403).end(); req.resume(); return; }
    if (url.pathname === '/device/challenge') {
      req.resume();
      const caller = principalOfRequest(req);
      if (caller?.kind !== 'device') { res.writeHead(401, headers).end(); return; }
      sendJson(res, 200, { nonce: devices.challenge(caller.deviceId) }, headers);
      return;
    }
    if (url.pathname === '/device/deny' || url.pathname === '/device/allow' || url.pathname === '/device/push') {
      // a linked device's service worker, which has no WebSocket: its cookie first (a stranger learns nothing more), then
      // a nonce it was just given, signed by its key, as before a WebSocket
      const caller = principalOfRequest(req);
      if (caller?.kind !== 'device') { res.writeHead(401, headers).end(); req.resume(); return; }
      // a phone's notifications, which a linked computer has none of
      if (fromComputer(caller)) { res.writeHead(403, headers).end(); req.resume(); return; }
      const raw = await readJson(req, res);
      if (raw === undefined) return;
      if (!isJson(raw) || !devices.proofValid(caller.deviceId, typeof raw.proof === 'string' ? raw.proof : null)) { res.writeHead(401, headers).end(); return; }
      if (url.pathname === '/device/push') {
        const subscription = raw.subscription === null ? null : parsePushSubscription(raw.subscription);
        if (Object.keys(raw).length !== 2 || (raw.subscription !== null && !subscription)) { res.writeHead(400, headers).end(); return; }
        devices.resubscribe(caller.deviceId, subscription);
        res.writeHead(204, headers).end();
        return;
      }
      const { sessionId, requestId } = raw;
      const shaped = Object.keys(raw).sort().join() === ANSWER_KEYS.join() && typeof sessionId === 'string' && ID_PATTERN.test(sessionId) && typeof requestId === 'string' && ID_PATTERN.test(requestId);
      if (!shaped) { res.writeHead(400, headers).end(); return; }
      const decide = url.pathname === '/device/allow' ? devices.allow : devices.deny;
      res.writeHead(decide(caller.deviceId, sessionId, requestId, clientAddress(policy, req)) ? 204 : 409, headers).end();
      return;
    }
    if (url.pathname === '/link/tailscale') {
      const login = req.headers['tailscale-user-login'];
      if (typeof login !== 'string' || !devices.trusted(login)) { res.writeHead(403, headers).end(); req.resume(); return; }
      const raw = await readJson(req, res);
      if (raw === undefined) return;
      const input = parseTrustedInput(raw);
      if (!input) { res.writeHead(400, headers).end(); return; }
      const outcome = devices.linkTrusted(input.name, input.publicKey, via);
      if (outcome.kind === 'linked') sendJson(res, 200, { linked: true }, { ...headers, 'Set-Cookie': [deviceCookie(outcome.cookie), clearedSessionCookie] });
      else sendJson(res, 403, { reason: outcome.kind }, headers);
      return;
    }
    const kind = OFFER_PATHS.get(url.pathname);
    if (!kind && url.pathname !== '/link/claim') { res.writeHead(404).end(); req.resume(); return; }
    // no offer open: nothing to try, nothing counted (the tries are counted per offer, devices.ts link)
    if (kind && !devices.offerOpen(via, kind)) { res.writeHead(404, headers).end(); req.resume(); return; }
    const raw = await readJson(req, res);
    if (raw === undefined) return;
    if (kind) {
      // a malformed body is a wrong try on the open offer too
      const outcome = await devices.link(parseLinkInput(raw), via, kind);
      if (outcome.kind === 'requested') sendJson(res, 200, { requestId: outcome.requestId }, headers);
      else if (outcome.kind === 'closed') res.writeHead(404, headers).end();
      else sendJson(res, 403, { reason: outcome.kind }, headers);
      return;
    }
    const input = parseClaimInput(raw);
    if (!input) { res.writeHead(400, headers).end(); return; }
    const outcome = devices.claim(input.requestId, input.code, via);
    if (outcome.kind === 'pending') sendJson(res, 202, { pending: true }, headers);
    else if (outcome.kind === 'busy') res.writeHead(429, { ...headers, 'Retry-After': '60' }).end();
    // the master cookie an older link gave this phone goes: it is no longer good here
    else if (outcome.kind === 'linked') sendJson(res, 200, { linked: true }, { ...headers, 'Set-Cookie': [deviceCookie(outcome.cookie), clearedSessionCookie] });
    else sendJson(res, 403, { reason: outcome.kind }, headers);
  }

  /** GET /mobile-updates/manifest (Expo Updates protocol v1, iOS) and /mobile-updates/assets/<sha-256 hex>. */
  async function serveMobileUpdates(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    req.resume();
    const dir = options.mobileUpdatesDir;
    if (!dir || (req.method !== 'GET' && req.method !== 'HEAD')) { res.writeHead(404).end(); return; }
    if (url.pathname === '/mobile-updates/manifest') {
      const header = (name: string) => (typeof req.headers[name] === 'string' ? req.headers[name] : '');
      const update = header('expo-platform') === 'ios' ? await latestUpdate(dir, header('expo-runtime-version')) : null;
      const answer = manifestAnswer(update, { expectSignature: header('expo-expect-signature') !== '', currentUpdateId: header('expo-current-update-id') || null });
      res.writeHead(answer.status, answer.headers).end(answer.body);
      return;
    }
    const asset = url.pathname.startsWith('/mobile-updates/assets/') ? await openAsset(dir, url.pathname.slice('/mobile-updates/assets/'.length)) : null;
    if (!asset) { res.writeHead(404).end(); return; }
    try {
      res.writeHead(200, { 'Content-Type': 'application/octet-stream', 'X-Content-Type-Options': 'nosniff', 'Content-Length': asset.size, 'Cache-Control': 'public, max-age=31536000, immutable' });
      if (req.method === 'HEAD') res.end();
      else await pipeline(asset.chunks(), res);
    } catch {
      res.destroy();
    } finally {
      await asset.close();
    }
  }

  /** The files of a linked machine, under this computer's rules: a linked computer reaches none (no chains). */
  function serveMachine(req: http.IncomingMessage, res: http.ServerResponse, url: URL) {
    const caller = principalOfRequest(req);
    if (!caller) { res.writeHead(401).end(); req.resume(); return; }
    if (!options.machineFiles || fromComputer(caller)) { res.writeHead(404).end(); req.resume(); return; }
    options.machineFiles(req, res, url, { files: mayReadFiles(caller), ownPage: originAllowed(policy, req) });
  }

  async function route(req: http.IncomingMessage, res: http.ServerResponse) {
    const url = parseRequestUrl(req.url);
    // a webhook comes through the user's tunnel, under another Host (see serveHook)
    if (url?.pathname.startsWith('/hooks/')) { await serveHook(req, res, url); return; }
    if (!hostAllowed(policy, req)) { res.writeHead(403).end('Forbidden host.'); return; }
    if (!url) { res.writeHead(400).end('Bad request.'); return; }
    if (options.devices?.hold && HELD_PATHS.some((prefix) => url.pathname.startsWith(prefix))) {
      const caller = principalOfRequest(req);
      if (caller?.kind === 'device') options.devices.hold(caller.deviceId, res);
    }
    // by the address as written: one that climbs out of a machine is refused there, never resolved to a path of ours
    if (req.url?.startsWith('/machines/')) { serveMachine(req, res, url); return; }
    if (url.pathname.startsWith('/mcp/')) { await serveMcp(req, res, url); return; }
    if (url.pathname === '/relay/callback') { serveSignIn(req, res, url); return; }
    if (url.pathname.startsWith('/relay/')) { await serveTool(req, res, url); return; }
    if (url.pathname === '/pair') { pair(req, res, url); return; }
    if (url.pathname.startsWith('/mobile-updates/')) { await serveMobileUpdates(req, res, url); return; }
    if (OFFER_PATHS.has(url.pathname) || url.pathname === '/link/claim' || url.pathname === '/link/tailscale' || url.pathname.startsWith('/device/')) { await serveLink(req, res, url); return; }
    if (url.pathname === '/upload') { await upload(req, res, url); return; }
    if (url.pathname.startsWith('/dictation/')) { serveDictation(req, res, url); return; }
    if (url.pathname === '/transcribe') { await transcribe(req, res, url); return; }
    if (url.pathname.startsWith('/attachments/')) {
      // the user's screenshots: only for a browser holding the session cookie, named by content so cached for good
      const name = url.pathname.slice('/attachments/'.length);
      if (!authorised(req)) { res.writeHead(401).end(); return; }
      const stored = ATTACHMENT_NAME.test(name) ? resolveInside(attachmentsDir, name) : null;
      if (!stored || !statSync(stored).isFile()) { res.writeHead(404).end(); return; }
      const answer = attachmentAnswer(name, url.searchParams.get('name'));
      if (answer.page) sendPage(res, await readFile(stored, 'utf8'), PAGE_CSP);
      else if (answer.ranged) serveRanges(stored, req, res, answer.headers);
      else await serveFile(stored, res, answer.headers);
      return;
    }
    if (url.pathname.startsWith('/uploads/')) {
      // a file the user sent, shown in their message: a picture, a PDF, a video or a sound played, a text read, anything else downloaded
      if (!authorised(req)) { res.writeHead(401).end(); return; }
      let id = '';
      try { id = decodeURIComponent(url.pathname.slice('/uploads/'.length)); } catch { /* a bad escape: not found */ }
      const file = uploadPath(uploadsDir, id);
      if (!file) { res.writeHead(404).end(); return; }
      const answer = uploadAnswer(path.basename(file), url.searchParams.has('download'));
      if (answer.ranged) serveRanges(file, req, res, answer.headers);
      else await serveFile(file, res, answer.headers);
      return;
    }
    if (url.pathname.startsWith('/files/')) {
      // a picture, a PDF, a video or a sound of a session's folder, previewed by its explorer: /files/<session>/<path>
      const caller = principalOfRequest(req);
      if (!caller) { res.writeHead(401).end(); return; }
      if (!mayReadFiles(caller)) { res.writeHead(404).end(); return; }
      // a linked computer never reads Atrium's own files, nor a phone without full access
      const computer = fromComputer(caller);
      let relative: string | null = null, sessionId = '';
      try {
        const [id = '', ...names] = url.pathname.slice('/files/'.length).split('/').map(decodeURIComponent);
        sessionId = id;
        relative = relativePath(names.join('/'));
      } catch { /* a bad escape: not found */ }
      const type = relative ? PREVIEW_TYPES[path.extname(relative).slice(1).toLowerCase()] : undefined;
      const file = relative && type ? options.sessionFile?.(sessionId, relative, computer || (caller.kind === 'device' && !options.devicePermissions?.().full)) : null;
      if (!file || !type) { res.writeHead(404).end(); return; }
      serveRanges(file, req, res, previewAnswer(type).headers);
      return;
    }
    if (url.pathname.startsWith('/pages/')) { await servePage(req, res, url); return; }
    if (url.pathname.startsWith('/browser/')) { await serveBrowser(req, res, url); return; }
    if (url.pathname === '/simulator-app') { await dropApp(req, res, url); return; }
    if (url.pathname.startsWith('/simulator/')) { await serveSimulator(req, res, url); return; }
    if (url.pathname.startsWith('/computer/')) { await serveComputer(req, res, url); return; }
    if (url.pathname.startsWith('/secrets/')) { await serveSecrets(req, res, url); return; }
    if (url.pathname.startsWith('/sounds/')) {
      const sound = resolveInside(soundsDir, `.${url.pathname.slice('/sounds'.length)}`);
      if (!sound || !statSync(sound).isFile()) { res.writeHead(404).end(); return; }
      await serveFile(sound, res, { 'Cache-Control': 'public, max-age=3600' });
      return;
    }
    if (dev) { res.writeHead(404).end(`Dev mode: the UI is served by Vite on http://localhost:${devPort}`); return; }
    let pathname: string;
    try { pathname = decodeURIComponent(url.pathname); } catch { res.writeHead(400).end('Bad request.'); return; }
    // real-path check: anything missing, a directory, or leading outside dist/ falls back to the app shell
    const real = resolveInside(distDir, `.${pathname}`);
    const file = real && statSync(real).isFile() ? real : path.join(distDir, 'index.html');
    const ext = path.extname(file);
    // the installed app's worker and manifest (shared/pwa.ts): for a browser that may open the app (the page asks them
    // with its cookie), asked again each time so a new build reaches the phone; never the shell in their place
    const pwaFile = pathname === SERVICE_WORKER || pathname === MANIFEST;
    if (pwaFile && !authorised(req)) { res.writeHead(401, { 'Cache-Control': 'no-store' }).end(); return; }
    if (pwaFile && file !== real) { res.writeHead(404).end(); return; }
    // under the phone's names, a page without a device's cookie goes to /link, which says how to link it; one that
    // holds the master cookie was authorised by the old /pair link, which no longer works there: it is told so
    if (ext === '.html' && viaOf(hostKind(policy, req)) && !authorised(req)) {
      const old = hasSessionCookie(policy, req);
      res.writeHead(303, { Location: old ? '/link?reason=old' : '/link', 'Cache-Control': 'no-store', ...(old ? { 'Set-Cookie': clearedSessionCookie } : {}) }).end();
      return;
    }
    await serveFile(file, res, {
      'Cache-Control': ext === '.html' || pwaFile ? 'no-cache' : 'public, max-age=3600',
      ...(ext === '.html' ? { 'Content-Security-Policy': appCsp(), 'Referrer-Policy': 'no-referrer' } : {}),
    });
  }

  const server = http.createServer((req, res) => {
    route(req, res).catch((error: unknown) => {
      log(`request failed: ${req.method} ${loggedPath(req.url)}`, error);
      if (!res.headersSent) res.writeHead(500);
      res.end();
    });
  });

  // the webhooks alone, for a tunnel to point at: Jira reaches the triggers without reaching the rest of Open Space
  const hooksServer = http.createServer((req, res) => {
    const url = parseRequestUrl(req.url);
    if (!url?.pathname.startsWith('/hooks/')) { res.writeHead(404).end(); req.resume(); return; }
    serveHook(req, res, url).catch((error: unknown) => {
      log('webhook failed', error);
      if (!res.headersSent) res.writeHead(500);
      res.end();
    });
  });

  // room for a message with its pictures (MAX_IMAGES, shrunk by the page before they are sent)
  const wss = new WebSocketServer({ noServer: true, maxPayload: 32_000_000 });
  // an owner's Playwright and the shared Chrome: CDP messages, a page's picture among them
  const relays = new WebSocketServer({ noServer: true, perMessageDeflate: false, maxPayload: 64_000_000 });
  /** The owner a shared-browser connection is for: a known session, its key, no page behind it (no Origin). */
  const sharedOwner = (req: http.IncomingMessage, url: URL | null) => {
    const shared = options.browser?.shared;
    const match = url && SHARED_SOCKET.exec(url.pathname);
    if (!shared || !match || req.headers.origin !== undefined || !hostAllowed(policy, req)) return null;
    const [, sessionId = '', key = '', lane] = match;
    if (Number(lane ?? 0) > TESTERS || !options.browser?.known(sessionId) || !secretsMatch(shared.key(sessionId), key)) return null;
    return { shared, sessionId, lane: Number(lane ?? 0) };
  };
  /** The session a connection to its own browser (or a tester's) is for, as sharedOwner. */
  const ownBrowser = (req: http.IncomingMessage, url: URL | null) => {
    const browser = options.browser;
    const match = url && OWN_SOCKET.exec(url.pathname);
    if (!browser || !match || req.headers.origin !== undefined || !hostAllowed(policy, req)) return null;
    const [, sessionId = '', key = '', lane] = match;
    if (Number(lane ?? 0) > TESTERS || !browser.known(sessionId) || !secretsMatch(browser.key(sessionId), key)) return null;
    return { browser, sessionId, lane: Number(lane ?? 0) };
  };
  server.on('upgrade', (req, socket, head) => {
    const url = parseRequestUrl(req.url);
    const owner = sharedOwner(req, url);
    if (owner) {
      relays.handleUpgrade(req, socket, head, (client) => {
        owner.shared.socket(owner.sessionId, owner.lane)
          .then((upstream) => owner.shared.connect(client, upstream, browserId(owner.sessionId, owner.lane)))
          .catch((error: unknown) => { log('cannot reach the shared browser', error); client.close(); });
      });
      return;
    }
    const own = ownBrowser(req, url);
    if (own) {
      relays.handleUpgrade(req, socket, head, (client) => {
        own.browser.socket(own.sessionId, own.lane)
          .then((upstream) => own.browser.connect(client, upstream, own.sessionId, own.lane))
          .catch((error: unknown) => { log('cannot reach the browser', error); client.close(); });
      });
      return;
    }
    const watched = /^\/simulator\/([\w-]{1,100}(?:\.\d)?)\/live$/.exec(url?.pathname ?? '');
    const proves = (who: Principal | null) => who?.kind !== 'device' || !!options.devices?.proofValid(who.deviceId, url?.searchParams.get('proof') ?? null);
    const watcher = watched && options.simulators ? checkUpgrade(policy, req, deviceOf) : null;
    if (watched && options.simulators && watcher?.decision === 'ok' && proves(watcher.caller) && !fromComputer(watcher.caller)) {
      const { simulators } = options, { caller } = watcher;
      relays.handleUpgrade(req, socket, head, (viewer) => { if (caller?.kind === 'device') viewer.on('close', simulators.follow(caller.deviceId, () => { viewer.terminate(); })); simulators.stream(watched[1], viewer, PICTURE_QUALITIES.find((each) => each === url?.searchParams.get('quality'))).catch((error: unknown) => { log('cannot show the simulator', error); viewer.close(); }); });
      return;
    }
    const { decision, caller } = url?.pathname === '/ws' ? checkUpgrade(policy, req, deviceOf) : { decision: 'bad-host', caller: null };
    // a device's cookie is not enough: the nonce it was just given, signed by the key its browser keeps (devices.ts)
    const proved = proves(caller);
    if (decision !== 'ok' || !caller || !proved) {
      socket.write('HTTP/1.1 403 Forbidden\r\n\r\n');
      socket.destroy();
      return;
    }
    wss.handleUpgrade(req, socket, head, (ws) => options.onConnection(ws, caller, clientAddress(policy, req)));
  });
  // a malformed request or a reset socket must never take the bridge down
  server.on('clientError', (_error, socket) => { socket.destroy(); });

  // the mods alone, each under a name of its own (see serveMod)
  const modsServer = http.createServer((req, res) => {
    serveMod(req, res).catch((error: unknown) => {
      log(`mod request failed: ${loggedPath(req.url)}`, error);
      if (!res.headersSent) res.writeHead(500);
      res.end();
    });
  });

  return { server, wss, hooksServer, modsServer };
}
