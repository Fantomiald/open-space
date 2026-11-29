// The service worker of Open Space installed on a linked phone (registered by src/lib/offline.ts, built by
// scripts/pwa.ts into dist/sw.js). The app's page is asked from the network first: only when the computer cannot be
// reached does it open on the page kept from last time (the app then says the computer is out of reach), or, never kept
// yet, on a page saying so. The compiled files are taken from the cache first (their names change with their bytes).
// Everything else goes to the network as if there were no worker, and only a plain 200 is ever kept (shared/pwa.ts).
import { PWA_COLORS } from '../design/pwa.ts';
import { languageOf } from '../../shared/i18n.ts';
import { cacheRule, keepable, SHELL, staleCaches } from '../../shared/pwa.ts';
import { offline as en } from '../i18n/en/offline.ts';
import { offline as fr } from '../i18n/fr/offline.ts';

declare const self: ServiceWorkerGlobalScope;
/** This build's cache (shared/pwa.ts cacheName) and the files it keeps from the start: the shell, the manifest, the icons, the page's compiled files. */
declare const __SW_CACHE__: string;
declare const __SW_PRECACHE__: string[];

const open = () => caches.open(__SW_CACHE__);

self.addEventListener('install', (event) => {
  event.waitUntil((async () => {
    const cache = await open();
    // one by one, without following a redirect: a device unlinked meanwhile gets /link, which is not kept as the shell
    await Promise.all(__SW_PRECACHE__.map(async (path) => {
      const response = await fetch(path, { cache: 'no-cache', redirect: 'manual' }).catch(() => null);
      if (response && keepable(response)) await cache.put(path, response);
    }));
    await self.skipWaiting();
  })());
});

self.addEventListener('activate', (event) => {
  event.waitUntil((async () => {
    await Promise.all(staleCaches(await caches.keys(), __SW_CACHE__).map((name) => caches.delete(name)));
    await self.clients.claim();
  })());
});

self.addEventListener('fetch', (event) => {
  const rule = cacheRule(event.request, self.location.origin);
  if (rule === 'pass') return;
  const { request } = event;
  if (rule === 'asset') event.respondWith(fromCache(request));
  else if (rule === 'static') event.respondWith(fromNetwork(request, request).then((response) => response ?? Response.error()));
  else event.respondWith(fromNetwork(request, SHELL).then((response) => response ?? offlinePage()));
});

/** The cached copy, else the network's answer, kept when it may be. */
async function fromCache(request: Request): Promise<Response> {
  const cache = await open();
  const kept = await cache.match(request);
  if (kept) return kept;
  const response = await fetch(request);
  if (keepable(response, 'asset')) await cache.put(request, response.clone());
  return response;
}

/** The network's answer as it is (kept under `key` when it may be), the kept copy when the network fails, null without one. */
async function fromNetwork(request: Request, key: RequestInfo): Promise<Response | null> {
  const cache = await open();
  try {
    const response = await fetch(request);
    if (keepable(response)) await cache.put(key, response.clone());
    return response;
  } catch {
    return (await cache.match(key)) ?? null;
  }
}

/** Opened while the computer was out of reach, before any page was kept: says so, in the phone's language. */
function offlinePage(): Response {
  const language = languageOf(self.navigator.languages);
  const words = language === 'fr' ? fr : en;
  const { background, text, muted, accent, accentText } = PWA_COLORS;
  const html = `<!doctype html><html lang="${language}"><head><meta charset="utf-8">`
    + '<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">'
    + `<meta name="theme-color" content="${background}"><title>${words.title} · Open Space</title>`
    + `<style>:root{color-scheme:dark}body{margin:0;min-height:100vh;display:grid;place-items:center;background:${background};color:${text};font:16px/1.5 system-ui,-apple-system,'Segoe UI',sans-serif}`
    + `main{box-sizing:border-box;max-width:28rem;padding:2.5rem 1rem;display:grid;gap:1rem}h1{margin:0;font-size:1.5rem}p{margin:0;color:${muted}}`
    + `a{justify-self:start;padding:.625rem 1.25rem;border-radius:12px;background:${accent};color:${accentText};font-weight:600;text-decoration:none}</style></head>`
    + `<body><main><h1>${words.title}</h1><p>${words.text}</p><a href="${SHELL}">${words.retry}</a></main></body></html>`;
  return new Response(html, {
    status: 503,
    headers: { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store', 'Content-Security-Policy': "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'" },
  });
}
