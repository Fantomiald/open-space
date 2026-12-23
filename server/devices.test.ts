import assert from 'node:assert/strict';
import { randomBytes, type webcrypto } from 'node:crypto';
import { mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { DEVICE_IDLE_MS, MAX_DEVICES, OFFER_TTL_MS, verificationCode } from '../shared/devices.ts';
import { CHALLENGE_TTL_MS, Devices, MAX_LINK_MISSES, offerUrl, parseLinkInput, RateLimit, TOUCH_WRITE_MS, type DeviceKey } from './devices.ts';

const { subtle } = globalThis.crypto;

/** What the /link page does on the phone: a P-256 key its browser keeps, the public half exported. */
async function phoneKey() {
  const pair = await subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, false, ['sign', 'verify']);
  const { kty, crv, x, y } = await subtle.exportKey('jwk', pair.publicKey);
  return { pair, publicKey: { kty, crv, x, y } as DeviceKey };
}
const sign = async (pair: webcrypto.CryptoKeyPair, nonce: string) => Buffer.from(await subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, pair.privateKey, new TextEncoder().encode(nonce))).toString('base64url');

function clock() {
  const time = { now: 1_800_000_000_000 };
  return { time, devices: new Devices({ file: null, now: () => time.now }) };
}

/** A phone's request on a fresh offer. */
async function ask(devices: Devices, name = 'iPhone') {
  const offer = devices.createOffer('tailscale')!;
  const key = await phoneKey();
  const nonce = randomBytes(16).toString('base64url');
  const outcome = await devices.link({ id: offer.id, code: offer.code, nonce, name, publicKey: key.publicKey }, 'tailscale');
  return { offer, key, nonce, outcome, requestId: outcome.kind === 'requested' ? outcome.requestId : '' };
}

/** A phone linked all the way: asked, approved on the desktop, its token taken. */
async function linked(devices: Devices, name = 'iPhone') {
  const asked = await ask(devices, name);
  devices.decide(asked.requestId, true);
  const claimed = devices.claim(asked.requestId, asked.offer.code, 'tailscale');
  assert.equal(claimed.kind, 'linked');
  return { ...asked, cookie: claimed.kind === 'linked' ? claimed.cookie : '', id: claimed.kind === 'linked' ? claimed.device.id : '' };
}

describe('linking a phone', () => {
  it('shows the desktop the code the phone computes, waits for its yes, then hands a token that opens the door', async () => {
    const { devices } = clock();
    const { offer, nonce, requestId } = await ask(devices);
    assert.equal(devices.pairing()?.request?.code, await verificationCode(offer.code, nonce));
    assert.deepEqual(devices.claim(requestId, offer.code, 'tailscale'), { kind: 'pending' });
    assert.equal(devices.decide(requestId, true), 'iPhone');
    const claimed = devices.claim(requestId, offer.code, 'tailscale');
    assert.equal(claimed.kind, 'linked');
    assert.equal(claimed.kind === 'linked' && devices.authenticate(claimed.cookie, 'tailscale')?.name, 'iPhone');
    // the token is handed once
    assert.equal(devices.claim(requestId, offer.code, 'tailscale').kind, 'refused');
    assert.equal(devices.pairing(), null);
  });

  it('cancels the request when a second phone uses the same offer, and links nobody', async () => {
    const { devices } = clock();
    const { offer, requestId } = await ask(devices);
    const intruder = await phoneKey();
    const second = await devices.link({ id: offer.id, code: offer.code, nonce: randomBytes(16).toString('base64url'), name: 'Other', publicKey: intruder.publicKey }, 'tailscale');
    assert.equal(second.kind, 'cancelled');
    assert.equal(devices.pairing(), null);
    assert.equal(devices.decide(requestId, true), null);
    assert.equal(devices.claim(requestId, offer.code, 'tailscale').kind, 'cancelled');
    assert.equal(devices.list().length, 0);
  });

  it('does not burn the offer on a wrong code', async () => {
    const { devices } = clock();
    const offer = devices.createOffer('tailscale')!;
    const key = await phoneKey();
    const input = { id: offer.id, nonce: randomBytes(16).toString('base64url'), name: 'iPhone', publicKey: key.publicKey };
    assert.equal((await devices.link({ ...input, code: randomBytes(32).toString('base64url') }, 'tailscale')).kind, 'refused');
    assert.equal((await devices.link({ ...input, code: offer.code }, 'tailscale')).kind, 'requested');
  });

  it('lets an offer expire after two minutes, scanned or not', async () => {
    const { time, devices } = clock();
    const late = devices.createOffer('tailscale')!;
    time.now += OFFER_TTL_MS + 1;
    const key = await phoneKey();
    assert.equal((await devices.link({ id: late.id, code: late.code, nonce: randomBytes(16).toString('base64url'), name: 'iPhone', publicKey: key.publicKey }, 'tailscale')).kind, 'closed');
    const { offer, requestId } = await ask(devices);
    time.now += OFFER_TTL_MS + 1;
    assert.equal(devices.decide(requestId, true), null);
    assert.equal(devices.claim(requestId, offer.code, 'tailscale').kind, 'expired');
    assert.equal(devices.list().length, 0);
  });

  it('cancels the offer at the 5th wrong try, and the next offer still links', async () => {
    const { devices } = clock();
    const offer = devices.createOffer('tailscale')!;
    const key = await phoneKey();
    const wrong = { id: offer.id, code: randomBytes(32).toString('base64url'), nonce: randomBytes(16).toString('base64url'), name: 'Stranger', publicKey: key.publicKey };
    for (let i = 1; i < MAX_LINK_MISSES; i++) assert.equal((await devices.link(wrong, 'tailscale')).kind, 'refused');
    assert.equal((await devices.link(null, 'tailscale')).kind, 'cancelled');
    assert.equal((await devices.link({ ...wrong, code: offer.code }, 'tailscale')).kind, 'closed');
    assert.equal((await ask(devices)).outcome.kind, 'requested');
  });

  it('tells the phone it was refused', async () => {
    const { devices } = clock();
    const { offer, requestId } = await ask(devices);
    devices.decide(requestId, false);
    assert.equal(devices.claim(requestId, offer.code, 'tailscale').kind, 'refused');
    assert.equal(devices.list().length, 0);
  });

  it(`links ${MAX_DEVICES} devices at most`, async () => {
    const { devices } = clock();
    for (let i = 0; i < MAX_DEVICES; i++) await linked(devices, `Phone ${i}`);
    assert.equal(devices.createOffer('tailscale'), null);
    devices.revoke(devices.list()[0]!.id);
    assert.notEqual(devices.createOffer('tailscale'), null);
  });

  it('takes only a name, a nonce and a P-256 point from the phone', async () => {
    const { publicKey } = await phoneKey();
    const input = { id: 'A'.repeat(12), code: 'B'.repeat(43), nonce: 'C'.repeat(22), name: 'iPhone', publicKey };
    assert.notEqual(parseLinkInput(input), null);
    assert.equal(parseLinkInput({ ...input, extra: 1 }), null);
    assert.equal(parseLinkInput({ ...input, name: '\u0007 ' }), null);
    assert.equal(parseLinkInput({ ...input, publicKey: { ...publicKey, x: publicKey.y } }), null);
    assert.equal(parseLinkInput({ ...input, publicKey: { ...publicKey, crv: 'P-384' } }), null);
  });
});

describe('linking a computer', () => {
  /** A request on a computer offer, sent through the door of `door`. */
  async function askOn(devices: Devices, offer: { id: string; code: string }, door: 'mobile' | 'computer') {
    const key = await phoneKey();
    return devices.link({ id: offer.id, code: offer.code, nonce: randomBytes(16).toString('base64url'), name: 'Laptop', publicKey: key.publicKey }, 'tailscale', door);
  }

  it('closes a computer offer to a phone, and a phone offer to a computer, without counting the try', async () => {
    const { devices } = clock();
    const computer = devices.createOffer('tailscale', 'computer')!;
    assert.equal(devices.offerOpen('tailscale', 'mobile'), false);
    for (let i = 0; i < MAX_LINK_MISSES + 1; i++) assert.equal((await askOn(devices, computer, 'mobile')).kind, 'closed');
    assert.equal((await askOn(devices, computer, 'computer')).kind, 'requested');
    const phone = devices.createOffer('tailscale', 'mobile')!;
    assert.equal(devices.offerOpen('tailscale', 'computer'), false);
    assert.equal((await askOn(devices, phone, 'computer')).kind, 'closed');
    assert.equal((await askOn(devices, phone, 'mobile')).kind, 'requested');
  });

  it('shows the kind of the offer, keeps it on the device, and reads it back after a restart', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-computer-'));
    const file = path.join(folder, 'devices.json');
    try {
      const devices = new Devices({ file });
      const offer = devices.createOffer('tailscale', 'computer')!;
      assert.equal(devices.pairing()?.kind, 'computer');
      const asked = await askOn(devices, offer, 'computer');
      const requestId = asked.kind === 'requested' ? asked.requestId : '';
      devices.decide(requestId, true);
      assert.equal(devices.claim(requestId, offer.code, 'tailscale').kind, 'linked');
      await linked(devices);
      assert.deepEqual(devices.list().map((device) => device.kind), ['computer', 'mobile']);
      assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')).devices.map((device: { scope: string }) => device.scope), ['computer', 'mobile']);
      assert.deepEqual(new Devices({ file }).list().map((device) => device.kind), ['computer', 'mobile']);
    } finally {
      rmSync(folder, { recursive: true, force: true });
    }
  });

  it('drops a stored device of a kind it does not know', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-kind-'));
    const file = path.join(folder, 'devices.json');
    try {
      await linked(new Devices({ file }));
      const stored = JSON.parse(readFileSync(file, 'utf8'));
      writeFileSync(file, JSON.stringify({ devices: [{ ...stored.devices[0], scope: 'server' }] }));
      assert.equal(new Devices({ file }).list().length, 0);
    } finally {
      rmSync(folder, { recursive: true, force: true });
    }
  });

  it('cancels a computer offer two requests used, and links nobody', async () => {
    const { devices } = clock();
    const offer = devices.createOffer('tailscale', 'computer')!;
    assert.equal((await askOn(devices, offer, 'computer')).kind, 'requested');
    assert.equal((await askOn(devices, offer, 'computer')).kind, 'cancelled');
    assert.equal(devices.pairing(), null);
    assert.equal(devices.list().length, 0);
  });

  it('gives a computer its own address to paste, the phone keeps /link', () => {
    const offer = { offerId: 'id', code: 'code' };
    assert.equal(offerUrl('https://box.example.ts.net', { ...offer, kind: 'computer' }), 'https://box.example.ts.net/computer#id.code');
    assert.equal(offerUrl('https://box.example.ts.net', { ...offer, kind: 'mobile' }), 'https://box.example.ts.net/link#id.code');
  });
});

describe('a linked device', () => {
  it('keeps only the hash of its token, in a 0600 file, across a restart', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-devices-'));
    const file = path.join(folder, 'devices.json');
    try {
      const { cookie } = await linked(new Devices({ file }));
      const token = cookie.split('.')[1]!;
      assert.equal(readFileSync(file, 'utf8').includes(token), false);
      if (process.platform !== 'win32') assert.equal(statSync(file).mode & 0o777, 0o600);
      assert.equal(new Devices({ file }).authenticate(cookie, 'tailscale')?.name, 'iPhone');
      assert.equal(new Devices({ file }).authenticate(`${cookie.split('.')[0]}.${'x'.repeat(43)}`, 'tailscale'), null);
    } finally {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10 });
    }
  });

  it('keeps its notifications’ subscription across a restart, and loses it with the device', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-devices-'));
    const file = path.join(folder, 'devices.json');
    const push = { endpoint: 'https://fcm.googleapis.com/fcm/send/abc', p256dh: 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4', auth: 'BTBZMqHH6r4Tts7J_aSIgg' };
    try {
      const { cookie, id } = await linked(new Devices({ file }));
      new Devices({ file }).setPush(id, push);
      const restarted = new Devices({ file });
      assert.equal(restarted.authenticate(cookie, 'tailscale')?.id, id, 'still linked');
      assert.deepEqual(restarted.pushTargets(), [{ deviceId: id, subscription: push }]);
      assert.equal(restarted.list()[0]?.notifications, true);
      restarted.revoke(id);
      assert.deepEqual(new Devices({ file }).pushTargets(), []);
    } finally {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10 });
    }
  });

  it('stays linked when its stored subscription is not valid, without it', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-devices-'));
    const file = path.join(folder, 'devices.json');
    try {
      const { cookie, id } = await linked(new Devices({ file }));
      const stored = JSON.parse(readFileSync(file, 'utf8'));
      stored.devices[0].push = { endpoint: 'https://evil.example/x', p256dh: 'x', auth: 'y' };
      writeFileSync(file, JSON.stringify(stored));
      const restarted = new Devices({ file });
      assert.equal(restarted.authenticate(cookie, 'tailscale')?.id, id);
      assert.deepEqual(restarted.pushTargets(), []);
    } finally {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10 });
    }
  });

  it('moves an unreadable devices file aside rather than writing over it', async (t) => {
    t.mock.method(console, 'error', () => {});
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-devices-'));
    const file = path.join(folder, 'devices.json');
    try {
      writeFileSync(file, '{"devices": [{"id": "abc');
      const devices = new Devices({ file });
      assert.deepEqual(devices.list(), []);
      await linked(devices);
      const aside = readdirSync(folder).filter((name) => name.startsWith('devices.json.corrupt-'));
      assert.equal(aside.length, 1);
      assert.equal(readFileSync(path.join(folder, aside[0]!), 'utf8'), '{"devices": [{"id": "abc');
    } finally {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10 });
    }
  });

  it('gives a subscription or an APNs token to one device only: the one that registered it last', async () => {
    const { devices } = clock();
    const before = await linked(devices, 'iPhone');
    const after = await linked(devices, 'iPhone again');
    const push = { endpoint: 'https://fcm.googleapis.com/fcm/send/abc', p256dh: 'BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4', auth: 'BTBZMqHH6r4Tts7J_aSIgg' };
    const apns = { token: 'a'.repeat(64), sandbox: false };
    devices.setPush(before.id, push);
    devices.setApns(before.id, apns);
    devices.setPush(after.id, push);
    devices.setApns(after.id, apns);
    assert.deepEqual(devices.pushTargets(), [{ deviceId: after.id, subscription: push }]);
    assert.deepEqual(devices.apnsTargets(), [{ deviceId: after.id, registration: apns }]);
    assert.equal(devices.pushOn(before.id), false);
  });

  it('is unlinked after 30 days without a connection, each connection starting them again', async () => {
    const { time, devices } = clock();
    const { cookie, id } = await linked(devices);
    time.now += DEVICE_IDLE_MS - 1000;
    devices.touch(id, '100.64.0.2');
    time.now += DEVICE_IDLE_MS - 1000;
    assert.notEqual(devices.authenticate(cookie, 'tailscale'), null);
    time.now += 2000;
    assert.equal(devices.authenticate(cookie, 'tailscale'), null);
    assert.equal(devices.list().length, 0);
  });

  it('is refused at its proof once idle 30 days, even before any sweep, and its connections are to be closed', async () => {
    const time = { now: 1_800_000_000_000 };
    const forgotten: string[] = [];
    const devices = new Devices({ file: null, now: () => time.now, onForget: (gone) => forgotten.push(...gone.map((device) => device.id)) });
    const { id, key } = await linked(devices);
    const nonce = devices.challenge(id);
    const proof = `${nonce}.${await sign(key.pair, nonce)}`;
    time.now += DEVICE_IDLE_MS + 1;
    assert.equal(devices.proofValid(id, proof), false);
    assert.deepEqual(forgotten, [id]);
  });

  it('writes its connections once a minute at most', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-devices-'));
    const file = path.join(folder, 'devices.json');
    const time = { now: 1_800_000_000_000 };
    const written = () => (JSON.parse(readFileSync(file, 'utf8')) as { devices: { lastAddress: string }[] }).devices[0]?.lastAddress;
    try {
      const devices = new Devices({ file, now: () => time.now });
      const { id } = await linked(devices);
      devices.touch(id, '100.64.0.1');
      devices.touch(id, '100.64.0.2');
      assert.equal(written(), '100.64.0.1');
      time.now += TOUCH_WRITE_MS;
      devices.touch(id, '100.64.0.3');
      assert.equal(written(), '100.64.0.3');
    } finally {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10 });
    }
  });

  it('lets a device connect when its file cannot be written', async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'office-devices-'));
    try {
      const devices = new Devices({ file: path.join(folder, 'data', 'devices.json') });
      const { id } = await linked(devices);
      // its folder replaced by a file: every write now fails
      rmSync(path.join(folder, 'data'), { recursive: true });
      writeFileSync(path.join(folder, 'data'), '');
      assert.equal(devices.touch(id, '100.64.0.1'), true);
    } finally {
      rmSync(folder, { recursive: true, force: true, maxRetries: 10 });
    }
  });

  it('stops working at once when revoked, alone or with all the others', async () => {
    const { devices } = clock();
    const first = await linked(devices, 'iPhone');
    const second = await linked(devices, 'iPad');
    devices.revoke(first.id);
    assert.equal(devices.authenticate(first.cookie, 'tailscale'), null);
    assert.notEqual(devices.authenticate(second.cookie, 'tailscale'), null);
    devices.revokeAll();
    assert.equal(devices.authenticate(second.cookie, 'tailscale'), null);
  });
});

describe('the proof before a WebSocket', () => {
  it('takes a fresh nonce signed by the device key, once', async () => {
    const { devices } = clock();
    const { id, key } = await linked(devices);
    const nonce = devices.challenge(id);
    const proof = `${nonce}.${await sign(key.pair, nonce)}`;
    assert.equal(devices.proofValid(id, proof), true);
    assert.equal(devices.proofValid(id, proof), false);
  });

  it('refuses a signature by another key, a nonce of another device, and a stale nonce', async () => {
    const { time, devices } = clock();
    const phone = await linked(devices, 'iPhone');
    const other = await linked(devices, 'iPad');
    const stolen = await phoneKey();
    const first = devices.challenge(phone.id);
    assert.equal(devices.proofValid(phone.id, `${first}.${await sign(stolen.pair, first)}`), false);
    const theirs = devices.challenge(other.id);
    assert.equal(devices.proofValid(phone.id, `${theirs}.${await sign(phone.key.pair, theirs)}`), false);
    const stale = devices.challenge(phone.id);
    time.now += CHALLENGE_TTL_MS + 1;
    assert.equal(devices.proofValid(phone.id, `${stale}.${await sign(phone.key.pair, stale)}`), false);
  });
});

describe('the tries of /link', () => {
  it('lets 5 a minute in, then waits for the minute to pass', () => {
    let now = 0;
    const limit = new RateLimit(5, 60_000, () => now);
    for (let i = 0; i < 5; i++) assert.equal(limit.take(), true);
    assert.equal(limit.take(), false);
    now += 60_000;
    assert.equal(limit.take(), true);
  });
});
