// Open Space installed on a linked phone: its service worker (src/pwa/sw.ts) keeps the app's page and compiled files,
// so the app opens and says the computer is out of reach when it is. Registered only by a linked device's page (the
// server said so in `hello.device`): never in the desktop app nor in a browser of the computer. Forgotten, with what it
// kept, once the server no longer knows this device (revoked, or unused for 30 days).
import { ourCaches, SERVICE_WORKER } from '../../shared/pwa.ts';

export function keepOffline() {
  if (!('serviceWorker' in navigator) || !window.isSecureContext) return;
  navigator.serviceWorker.register(SERVICE_WORKER, { scope: '/' }).catch(() => { /* no worker: the app works as before, online only */ });
}

/** Unregisters the worker and drops its caches; never fails (the page goes to /link after it either way). */
export async function forgetOffline() {
  try {
    if ('serviceWorker' in navigator) await Promise.all((await navigator.serviceWorker.getRegistrations()).map((registration) => registration.unregister()));
    if ('caches' in globalThis) await Promise.all(ourCaches(await caches.keys()).map((name) => caches.delete(name)));
  } catch { /* storage refused: nothing kept to forget */ }
}
