// Open Space installed on a linked phone (a PWA): its manifest, its icons, and what its service worker (src/pwa/sw.ts)
// keeps. The worker caches the app's shell and its compiled files only, so the app still opens and says the computer is
// out of reach when it is; anything else (the WebSocket, a session's files, the uploads, the browser view, /link, the
// pairing) goes to the network untouched, and nothing but a plain 200 is ever kept (a 401, a 403 or a redirect to /link
// reaches the page as the server sent it). Pure, tested without a browser (shared/pwa.test.ts).

export const SERVICE_WORKER = '/sw.js';
export const MANIFEST = '/manifest.webmanifest';
/** The page a launch from the home screen opens, kept to open on when the computer cannot be reached. */
export const SHELL = '/';
export const APPLE_TOUCH_ICON = '/apple-touch-icon.png';
/** The manifest's icons (public/): the favicon drawn at any size, PNGs for the systems that want them, one with room to be cut round. */
export const ICONS = [
  { src: '/favicon.svg', sizes: 'any', type: 'image/svg+xml' },
  { src: '/icon-192.png', sizes: '192x192', type: 'image/png' },
  { src: '/icon-512.png', sizes: '512x512', type: 'image/png' },
  { src: '/icon-maskable-512.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
] as const;
/** The files the worker keeps besides the compiled ones, fetched again whenever the network answers. */
const STATIC_FILES: ReadonlySet<string> = new Set([MANIFEST, APPLE_TOUCH_ICON, ...ICONS.map((icon) => icon.src)]);
/** Vite's output, named by content: a name never comes back with other bytes. */
const ASSETS = '/assets/';

/** The worker's caches, one per build: `open-space-<version>-<build>`. */
const CACHE_PREFIX = 'open-space-';
export const cacheName = (version: string, build: string) => `${CACHE_PREFIX}${version}-${build}`;
/** Of a site's caches, the worker's: all of them when the device is unlinked, those of older builds once a new one runs. */
export const ourCaches = (names: readonly string[]) => names.filter((name) => name.startsWith(CACHE_PREFIX));
export const staleCaches = (names: readonly string[], current: string) => ourCaches(names).filter((name) => name !== current);

/**
 * What the worker does with a request: `pass` leaves it to the browser as if there were no worker; `shell`, the app's
 * page opened, asks the network first and falls back on the kept page (or a page saying the computer is out of reach);
 * `asset`, a compiled file, is taken from the cache first; `static`, the manifest and the icons, from the network first.
 */
export type CacheRule = 'pass' | 'shell' | 'asset' | 'static';

export function cacheRule(request: { method: string; url: string; mode: string }, origin: string): CacheRule {
  if (request.method !== 'GET') return 'pass';
  let url: URL;
  try { url = new URL(request.url); } catch { return 'pass'; }
  if (url.origin !== origin) return 'pass';
  if (request.mode === 'navigate') return url.pathname === SHELL ? 'shell' : 'pass';
  if (url.pathname.startsWith(ASSETS)) return 'asset';
  return STATIC_FILES.has(url.pathname) ? 'static' : 'pass';
}

/**
 * Whether a response may be kept: a whole, plain 200 of this site, never a refusal, a redirect, a part or another site's.
 * A compiled file is never a page: the server answers an unknown /assets/ name with the app's page and a 200.
 */
export const keepable = (response: { status: number; type: string; redirected: boolean; headers?: { get(name: string): string | null } }, rule?: CacheRule) =>
  response.status === 200 && response.type === 'basic' && !response.redirected
  && !(rule === 'asset' && response.headers?.get('Content-Type')?.toLowerCase().includes('text/html'));
