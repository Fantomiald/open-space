import assert from 'node:assert/strict';
import { after, before, describe, it } from 'node:test';
import type { ClientMessage } from '../../shared/protocol.ts';
import { syncPush } from './push.ts';

const KEY = 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4';
const OLD_KEY = 'BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8';
const bytes = (key: string) => Uint8Array.from(Buffer.from(key, 'base64url'));

/** A browser's subscription, for the key it was made with. */
function fakeSubscription(endpoint: string, key: string, events: string[]) {
  return {
    endpoint,
    options: { applicationServerKey: bytes(key).buffer },
    toJSON: () => ({ endpoint, keys: { p256dh: KEY, auth: 'BTBZMqHH6r4Tts7J_aSIgg' } }),
    unsubscribe: async () => { events.push(`unsubscribe ${endpoint}`); return true; },
  };
}

/** A phone's page: notifications granted, its service worker holding `held`. */
function phone(held: ReturnType<typeof fakeSubscription>, events: string[]) {
  const registration = {
    pushManager: {
      getSubscription: async () => held,
      subscribe: async (options: { applicationServerKey: Uint8Array }) => {
        events.push(`subscribe ${Buffer.from(options.applicationServerKey).toString('base64url')}`);
        return fakeSubscription('https://fcm.googleapis.com/fcm/send/new', Buffer.from(options.applicationServerKey).toString('base64url'), events);
      },
    },
  };
  return { serviceWorker: { getRegistration: async () => registration } };
}

describe('the phone’s notifications at each connection', () => {
  const saved = new Map<string, PropertyDescriptor | undefined>();
  const stub = (name: string, value: unknown) => {
    if (!saved.has(name)) saved.set(name, Object.getOwnPropertyDescriptor(globalThis, name));
    Object.defineProperty(globalThis, name, { value, configurable: true, writable: true });
  };
  before(() => {
    stub('window', { isSecureContext: true, PushManager: class {}, Notification: class {} });
    stub('Notification', { permission: 'granted' });
  });
  after(() => {
    for (const [name, descriptor] of saved) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor);
      else Reflect.deleteProperty(globalThis, name);
    }
  });

  it('subscribes again for the computer’s key when the one the browser holds is for keys made before', async () => {
    const events: string[] = [];
    stub('navigator', phone(fakeSubscription('https://fcm.googleapis.com/fcm/send/old', OLD_KEY, events), events));
    const sent: ClientMessage[] = [];
    await syncPush(true, KEY, (message) => { sent.push(message); return true; });
    assert.deepEqual(events, ['unsubscribe https://fcm.googleapis.com/fcm/send/old', `subscribe ${KEY}`]);
    assert.deepEqual(sent.map((message) => message.t === 'pushSubscribe' && message.subscription.endpoint), ['https://fcm.googleapis.com/fcm/send/new']);
  });

  it('hands the server the subscription it holds for the computer’s key as it is', async () => {
    const events: string[] = [];
    stub('navigator', phone(fakeSubscription('https://fcm.googleapis.com/fcm/send/kept', KEY, events), events));
    const sent: ClientMessage[] = [];
    await syncPush(true, KEY, (message) => { sent.push(message); return true; });
    assert.deepEqual(events, []);
    assert.deepEqual(sent.map((message) => message.t === 'pushSubscribe' && message.subscription.endpoint), ['https://fcm.googleapis.com/fcm/send/kept']);
  });
});
