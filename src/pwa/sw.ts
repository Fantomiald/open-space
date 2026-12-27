// The service worker of Snowkite installed on a linked phone (registered by src/lib/offline.ts, built by
// scripts/pwa.ts into dist/sw.js). The app's page is asked from the network first: only when the computer cannot be
// reached does it open on the page kept from last time (the app then says the computer is out of reach), or, never kept
// yet, on a page saying so. The compiled files are taken from the cache first (their names change with their bytes).
// Everything else goes to the network as if there were no worker, and only a plain 200 is ever kept (shared/pwa.ts).
// It also shows the notifications the computer pushes (server/src/devices/push/): one per session, replaced by the next; a tap
// opens the app on that session, and "Refuser" on a permission denies it from the locked phone, with the device's
// cookie and a proof signed by its key (lib/device-key.ts), never allowing anything.
import { PWA_COLORS } from '../design/pwa.ts';
import { languageOf } from '../../shared/i18n.ts';
import { cacheRule, ICONS, keepable, SHELL, staleCaches } from '../../shared/pwa.ts';
import { parsePushPayload, type PushPayload } from '../../shared/push.ts';
import { deviceProof } from '../lib/device-key.ts';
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
    + `<meta name="theme-color" content="${background}"><title>${words.title} · Snowkite</title>`
    + `<style>:root{color-scheme:dark}body{margin:0;min-height:100vh;display:grid;place-items:center;background:${background};color:${text};font:16px/1.5 system-ui,-apple-system,'Segoe UI',sans-serif}`
    + `main{box-sizing:border-box;max-width:28rem;padding:2.5rem 1rem;display:grid;gap:1rem}h1{margin:0;font-size:1.5rem}p{margin:0;color:${muted}}`
    + `a{justify-self:start;padding:.625rem 1.25rem;border-radius:12px;background:${accent};color:${accentText};font-weight:600;text-decoration:none}</style></head>`
    + `<body><main><h1>${words.title}</h1><p>${words.text}</p><a href="${SHELL}">${words.retry}</a></main></body></html>`;
  return new Response(html, {
    status: 503,
    headers: { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store', 'Content-Security-Policy': "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'" },
  });
}

/** The icon of a notification: the app's, at the size the systems want. */
const ICON = ICONS.find((icon) => icon.sizes === '192x192')?.src ?? '/favicon.svg';

/** What a notification keeps for its tap: the session, its request, why, and the words of what follows. */
type NotificationData = Pick<PushPayload, 'sessionId' | 'requestId' | 'kind' | 'labels'>;
/** NotificationOptions with what the browsers that have them take (Chrome, Edge, Firefox): not in TypeScript's lib. */
type ShownOptions = NotificationOptions & { renotify?: boolean; actions?: { action: string; title: string }[] };

self.addEventListener('push', (event) => {
  let payload: PushPayload | null = null;
  try { payload = parsePushPayload(event.data?.json()); } catch { /* not ours: shown plainly below */ }
  // a push must show something (userVisibleOnly): an unreadable one says only where it comes from
  if (!payload) { event.waitUntil(self.registration.showNotification('Snowkite', { icon: ICON, badge: ICON })); return; }
  const { title, body, sessionId, requestId, kind, labels } = payload;
  const data: NotificationData = { sessionId, ...(requestId ? { requestId } : {}), kind, labels };
  const options: ShownOptions = {
    body, tag: sessionId, icon: ICON, badge: ICON, data,
    // a session that waits on the user rings again even though its notification replaces one shown
    renotify: kind === 'permission' || kind === 'question',
    // iOS shows no actions: a tap opens the request there
    ...(kind === 'permission' && requestId ? { actions: [{ action: 'deny', title: labels.deny }, { action: 'allow', title: labels.allow }] } : {}),
  };
  event.waitUntil(self.registration.showNotification(title, options));
});

self.addEventListener('notificationclick', (event) => {
  const data = event.notification.data as NotificationData | null;
  event.notification.close();
  // "Autoriser" opens the app on the request, which asks to unlock: it is never given from the notification
  if (event.action !== 'deny' || !data?.requestId) { event.waitUntil(openApp(data?.sessionId)); return; }
  const { sessionId, requestId, labels } = data;
  event.waitUntil(deny(sessionId, requestId).then((denied) => (denied
    ? self.registration.showNotification(labels.denied, { tag: sessionId, icon: ICON, badge: ICON, silent: true, data: { sessionId, kind: data.kind, labels } satisfies NotificationData })
    : openApp(sessionId))));
});

/** POST /device/deny with a fresh proof: true once the server denied it (204); anything else, the app opens on the request. */
async function deny(sessionId: string, requestId: string): Promise<boolean> {
  try {
    const answer = await deviceProof();
    if (!('proof' in answer)) return false;
    const response = await fetch('/device/deny', { method: 'POST', cache: 'no-store', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ proof: answer.proof, sessionId, requestId }) });
    return response.status === 204;
  } catch {
    return false;
  }
}

/** The app in front on that session: the window already open is asked to show it (lib/push.ts), else one opens on #session=<id> (App.tsx). */
async function openApp(sessionId: string | undefined) {
  const windows = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
  const open = windows.find((client) => new URL(client.url).origin === self.location.origin);
  if (open) {
    await open.focus().catch(() => null);
    if (sessionId) open.postMessage({ t: 'open-session', sessionId });
    return;
  }
  await self.clients.openWindow(sessionId ? `${SHELL}#session=${sessionId}` : SHELL);
}

/** The push service replaced the subscription (or dropped it): a new one for the same key, and the server told, with a proof. */
self.addEventListener('pushsubscriptionchange', (event) => {
  const change = event as ExtendableEvent & { oldSubscription?: PushSubscription | null; newSubscription?: PushSubscription | null };
  change.waitUntil((async () => {
    const key = change.oldSubscription?.options.applicationServerKey;
    const fresh = change.newSubscription ?? (key ? await self.registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key }).catch(() => null) : null);
    const answer = await deviceProof().catch(() => null);
    if (!answer || !('proof' in answer)) return;
    await fetch('/device/push', { method: 'POST', cache: 'no-store', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ proof: answer.proof, subscription: fresh ? fresh.toJSON() : null }) }).catch(() => null);
  })());
});
