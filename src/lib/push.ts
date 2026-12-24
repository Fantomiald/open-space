// The notifications of a linked phone (server/src/devices/push/ sends them, src/pwa/sw.ts shows them): its browser's push
// subscription, made with the computer's key (hello.device.push.key) after a tap (Notification.requestPermission
// needs one), handed to the server, and kept in step with it at each connection. The state shown is the real one:
// on only when the browser holds a subscription and the server too.
import type { ClientMessage } from '../../shared/protocol.ts';

/** on / off; blocked: the user refused them in the browser; unsupported: no Web Push here (an iPhone's Safari tab: the app must be installed). */
export type PushState = 'on' | 'off' | 'blocked' | 'unsupported';

export const pushSupported = () => typeof window !== 'undefined' && window.isSecureContext && 'serviceWorker' in navigator && 'PushManager' in window && 'Notification' in window;

const keyBytes = (key: string) => Uint8Array.from(atob(key.replace(/-/g, '+').replace(/_/g, '/')), (char) => char.charCodeAt(0));

async function current(): Promise<PushSubscription | null> {
  const registration = await navigator.serviceWorker.getRegistration('/');
  return (await registration?.pushManager.getSubscription()) ?? null;
}

/** What the phone's switch shows, the server's word (`on`) checked against the browser's. */
export async function pushState(on: boolean): Promise<PushState> {
  if (!pushSupported()) return 'unsupported';
  if (Notification.permission === 'denied') return 'blocked';
  return on && Notification.permission === 'granted' && (await current().catch(() => null)) ? 'on' : 'off';
}

/** The subscription message to send for this subscription. */
const subscribeMessage = (subscription: PushSubscription): ClientMessage | null => {
  const { endpoint, keys } = subscription.toJSON();
  return endpoint && keys?.p256dh && keys.auth ? { t: 'pushSubscribe', subscription: { endpoint, keys: { p256dh: keys.p256dh, auth: keys.auth } } } : null;
};

/** After the user's tap: the browser asked, a subscription made for the computer's key (a stale one, for another key, replaced), handed to the server. */
export async function turnPushOn(key: string, send: (message: ClientMessage) => boolean): Promise<PushState> {
  if (!pushSupported()) return 'unsupported';
  const permission = await Notification.requestPermission();
  if (permission === 'denied') return 'blocked';
  if (permission !== 'granted') return 'off';
  const subscription = await subscriptionFor(await navigator.serviceWorker.ready, key);
  const message = subscribeMessage(subscription);
  return message && send(message) ? 'on' : 'off';
}

const sameBytes = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((byte, index) => byte === b[index]);

/** The browser's subscription for the computer's key (`key`, base64url): one made for another key (the computer made new ones) replaced. */
export async function subscriptionFor(registration: Pick<ServiceWorkerRegistration, 'pushManager'>, key: string): Promise<PushSubscription> {
  const applicationServerKey = keyBytes(key);
  const subscription = await registration.pushManager.getSubscription();
  const kept = subscription?.options.applicationServerKey;
  if (subscription && kept && sameBytes(new Uint8Array(kept), applicationServerKey)) return subscription;
  await subscription?.unsubscribe();
  return registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey });
}

/** Off on both sides: the browser's subscription dropped, the server told. */
export async function turnPushOff(send: (message: ClientMessage) => boolean) {
  await (await current().catch(() => null))?.unsubscribe().catch(() => false);
  send({ t: 'pushUnsubscribe' });
}

/**
 * At each connection of a linked phone: a subscription the browser holds goes to the server again (it may have dropped
 * it, its push service having forgotten it), made anew first when it is for another key than the computer's (`key`),
 * and one the server holds without the browser's is dropped there.
 */
export async function syncPush(on: boolean, key: string, send: (message: ClientMessage) => boolean) {
  if (!pushSupported() || Notification.permission !== 'granted') { if (on) send({ t: 'pushUnsubscribe' }); return; }
  const registration = await navigator.serviceWorker.getRegistration('/').catch(() => undefined);
  const held = await registration?.pushManager.getSubscription().catch(() => null);
  const subscription = registration && held ? await subscriptionFor(registration, key).catch(() => null) : null;
  const message = subscription && subscribeMessage(subscription);
  if (message) send(message);
  else if (on) send({ t: 'pushUnsubscribe' });
}

/** A tap on a notification while the app is open: the worker asks it to open that session (#session=<id>, App.tsx). */
export function followNotificationClicks() {
  if (!('serviceWorker' in navigator)) return;
  navigator.serviceWorker.addEventListener('message', (event: MessageEvent<unknown>) => {
    const data = event.data as { t?: unknown; sessionId?: unknown } | null;
    if (data?.t === 'open-session' && typeof data.sessionId === 'string' && /^[\w-]{1,100}$/.test(data.sessionId)) location.hash = `session=${data.sessionId}`;
  });
}
