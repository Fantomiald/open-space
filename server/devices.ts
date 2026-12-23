// The devices linked to this computer (a phone or another computer, through `tailscale serve`): each with a token of its own, of which only
// the hash is kept, and the public half of a key its browser keeps (WebCrypto P-256, not extractable). The token rides
// in a cookie; before each WebSocket the browser also signs a nonce the server just gave it, so a copied cookie is not
// enough. Linking goes through an offer the desktop shows as a QR code (2 min, single use), a request the phone makes on
// it with a nonce of its own, and the desktop's yes after both screens showed the same 6 digits (shared/devices.ts).
// Offers, requests and nonces live in memory; the devices in OFFICE_DIR/devices.json (0600). Everything here is pure
// but the file, which a null `file` leaves out (the tests).
import { createHash, createPublicKey, randomBytes, timingSafeEqual, verify } from 'node:crypto';
import { DEVICE_IDLE_MS, DEVICE_KINDS, DEVICE_VIAS, deviceName, MAX_DEVICES, OFFER_TTL_MS, verificationCode, type DeviceInfo, type DeviceKind, type DeviceVia } from '../shared/devices.ts';
import { isJson } from './json.ts';
import { isApnsRegistration, parseActivityToken, type ApnsRegistration } from './apns.ts';
import { isPushSubscription, type PushSubscription } from './push.ts';
import { secretsMatch } from './security.ts';
import { readStoredJson, writeWhole } from './stored-file.ts';

/** The public half of a device's key, as its browser exported it (JWK), nothing else of it. */
export interface DeviceKey { kty: 'EC'; crv: 'P-256'; x: string; y: string }
/**
 * `push`: its subscription to notifications (server/push.ts), one at most; `apns`: the native app's token for Apple's
 * push service instead (server/apns.ts). Both go with the device.
 */
export interface Device extends Omit<DeviceInfo, 'notifications' | 'kind'> { tokenHash: string; publicKey: DeviceKey; scope: DeviceKind; push?: PushSubscription; apns?: ApnsRegistration; /** the token of the native app's running Live Activity (server/glance-sender.ts) */ activity?: string }

/** How long a nonce given before a WebSocket may be signed and used, once. */
export const CHALLENGE_TTL_MS = 30_000;
/** Once the desktop said yes, the phone has this long to take its token (it asks every 1.5 s). */
const CLAIM_GRACE_MS = 60_000;
/** Nonces waiting per device: a page that reconnects in a loop never piles them up. */
const MAX_CHALLENGES = 8;
/** Wrong tries on an open offer before it is cancelled: the phone reads the code from the QR, a wrong one is someone else's. */
export const MAX_LINK_MISSES = 5;
/** How often the phone holding a request may ask for its token (it asks every 1.5 s). */
const CLAIMS_PER_MINUTE = 120;
/** A device's connections are written to the file once a minute at most. */
export const TOUCH_WRITE_MS = 60_000;

/** 9 random bytes (ids), 32 random bytes (offer codes, request ids, tokens, nonces), in base64url. */
export const ID = /^[A-Za-z0-9_-]{12}$/;
export const SECRET = /^[A-Za-z0-9_-]{43}$/;
const PHONE_NONCE = /^[A-Za-z0-9_-]{22,86}$/;
/** an ECDSA P-256 signature as WebCrypto makes it: r and s, 32 bytes each */
const SIGNATURE = /^[A-Za-z0-9_-]{86}$/;
const COORDINATE = /^[A-Za-z0-9_-]{43}$/;

const newId = () => randomBytes(9).toString('base64url');
const newSecret = () => randomBytes(32).toString('base64url');
const digest = (token: string) => createHash('sha256').update(token).digest();

/** A P-256 public key in JWK, rebuilt from its coordinates only; null unless it is a point of the curve. */
export function parseDeviceKey(raw: unknown): DeviceKey | null {
  if (!isJson(raw) || raw.kty !== 'EC' || raw.crv !== 'P-256' || typeof raw.x !== 'string' || typeof raw.y !== 'string') return null;
  if (!COORDINATE.test(raw.x) || !COORDINATE.test(raw.y)) return null;
  const key: DeviceKey = { kty: 'EC', crv: 'P-256', x: raw.x, y: raw.y };
  try {
    createPublicKey({ key: { ...key }, format: 'jwk' });
    return key;
  } catch {
    return null;
  }
}

/** POST /link: the offer scanned (`id`, `code`), the phone's nonce, the name it gives itself and its public key. */
export interface LinkInput { id: string; code: string; nonce: string; name: string; publicKey: DeviceKey }

export function parseLinkInput(raw: unknown): LinkInput | null {
  if (!isJson(raw) || Object.keys(raw).length !== 5) return null;
  const { id, code, nonce } = raw;
  const name = deviceName(raw.name);
  const publicKey = parseDeviceKey(raw.publicKey);
  if (typeof id !== 'string' || !ID.test(id) || typeof code !== 'string' || !SECRET.test(code) || typeof nonce !== 'string' || !PHONE_NONCE.test(nonce) || !name || !publicKey) return null;
  return { id, code, nonce, name, publicKey };
}

/** POST /link/tailscale: the name and key of a device of the computer's own Tailscale account. */
export function parseTrustedInput(raw: unknown): { name: string; publicKey: DeviceKey } | null {
  if (!isJson(raw) || Object.keys(raw).length !== 2) return null;
  const name = deviceName(raw.name);
  const publicKey = parseDeviceKey(raw.publicKey);
  return name && publicKey ? { name, publicKey } : null;
}

/** POST /link/claim: the request the phone made, and the offer's code again. */
export function parseClaimInput(raw: unknown): { requestId: string; code: string } | null {
  if (!isJson(raw) || Object.keys(raw).length !== 2) return null;
  const { requestId, code } = raw;
  return typeof requestId === 'string' && SECRET.test(requestId) && typeof code === 'string' && SECRET.test(code) ? { requestId, code } : null;
}

/** `closed`: no offer open, the request counted for nothing; `cancelled`: the offer is gone (a second request, or too many wrong tries) and the desktop is told. */
export type LinkOutcome = { kind: 'requested'; requestId: string; name: string } | { kind: 'cancelled' } | { kind: 'refused' } | { kind: 'closed' };
/** `busy`: the phone that holds the request asks too often. */
export type ClaimOutcome = { kind: 'pending' } | { kind: 'linked'; cookie: string; device: Device } | { kind: 'refused' | 'expired' | 'cancelled' | 'full' | 'busy' };

interface Request { id: string; name: string; publicKey: DeviceKey; code: string; status: 'pending' | 'approved' | 'refused' | 'cancelled'; expiresAt: number; polls: RateLimit }
/**
 * `via`: the access the QR code leads to, the only one its requests and claims are taken from. `kind`: what it links, a
 * request for the other kind finds no offer. `misses`: the wrong
 * tries on it (a wrong code, a malformed body); at MAX_LINK_MISSES the offer is cancelled.
 */
interface Offer { id: string; code: string; via: DeviceVia; kind: DeviceKind; expiresAt: number; burned: boolean; misses: number; request: Request | null }

/** What the desktop is shown of the pairing under way (shared/devices.ts PairingState, without its address). */
export interface Pairing { offerId: string; code: string; via: DeviceVia; kind: DeviceKind; expiresAt: number; request: { id: string; name: string; code: string; approved?: true } | null }

/** The address an offer is given at (the QR code, or what is pasted on the other computer): each kind has its page. */
export const offerUrl = (address: string, { kind, offerId, code }: Pick<Pairing, 'kind' | 'offerId' | 'code'>) => `${address}/${kind === 'computer' ? 'computer' : 'link'}#${offerId}.${code}`;

const isDevice = (raw: unknown): raw is Device => isJson(raw) && typeof raw.id === 'string' && ID.test(raw.id) && deviceName(raw.name) === raw.name
  && typeof raw.tokenHash === 'string' && /^[0-9a-f]{64}$/.test(raw.tokenHash) && parseDeviceKey(raw.publicKey) !== null
  && typeof raw.createdAt === 'number' && typeof raw.lastSeenAt === 'number' && typeof raw.lastAddress === 'string' && DEVICE_KINDS.includes(raw.scope as DeviceKind)
  && (raw.via === undefined || DEVICE_VIAS.includes(raw.via as DeviceVia));

const infoOf = ({ id, name, scope, via, createdAt, lastSeenAt, lastAddress, push, apns }: Device): DeviceInfo => ({ id, name, kind: scope, via, createdAt, lastSeenAt, lastAddress, notifications: !!push || !!apns });

export class Devices {
  private readonly file: string | null;
  private readonly now: () => number;
  private readonly onForget: (gone: Device[]) => void;
  /** when each device's last connection was written to the file (touch writes once a minute at most) */
  private readonly written = new Map<string, number>();
  private devices: Device[] = [];
  /** one pairing at a time: a new offer replaces the one before */
  private offer: Offer | null = null;
  private readonly challenges = new Map<string, { nonce: string; expiresAt: number }[]>();

  /** `onForget`: devices just unlinked for being idle DEVICE_IDLE_MS, whose connections are to be closed as on a revocation. */
  constructor({ file, now = Date.now, onForget = () => {} }: { file: string | null; now?: () => number; onForget?: (gone: Device[]) => void }) {
    this.file = file;
    this.now = now;
    this.onForget = onForget;
    if (!file) return;
    const raw = readStoredJson(file, (stored) => isJson(stored) && Array.isArray(stored.devices), (message) => console.error(`Atrium: ${message}`));
    if (!isJson(raw) || !Array.isArray(raw.devices)) return;
    // a device linked before `via` existed came through Tailscale
    // a subscription that no longer checks out is dropped alone: the device stays linked
    this.devices = raw.devices.filter(isDevice).slice(0, MAX_DEVICES).map(({ push, apns, activity, ...device }) => ({
      ...device, via: device.via ?? 'tailscale', ...(isPushSubscription(push) ? { push } : {}), ...(isApnsRegistration(apns) ? { apns } : {}), ...(parseActivityToken(activity) ? { activity } : {}),
    }));
  }

  list(): DeviceInfo[] {
    this.forgetIdle();
    return this.devices.map(infoOf);
  }

  /** A new offer for the QR code, leading to one access; null when MAX_DEVICES are linked already. */
  createOffer(via: DeviceVia, kind: DeviceKind = 'mobile'): { id: string; code: string; expiresAt: number } | null {
    this.forgetIdle();
    if (this.devices.length >= MAX_DEVICES) return null;
    this.offer = { id: newId(), code: newSecret(), via, kind, expiresAt: this.now() + OFFER_TTL_MS, burned: false, misses: 0, request: null };
    return { id: this.offer.id, code: this.offer.code, expiresAt: this.offer.expiresAt };
  }

  cancelOffer() { this.offer = null; }

  /** The pairing to show: none once it expired, was refused or cancelled. */
  pairing(): Pairing | null {
    const offer = this.liveOffer();
    if (!offer || (offer.request && offer.request.status !== 'pending' && offer.request.status !== 'approved')) return null;
    const { request } = offer;
    return {
      offerId: offer.id, code: offer.code, via: offer.via, kind: offer.kind, expiresAt: request?.expiresAt ?? offer.expiresAt,
      request: request && { id: request.id, name: request.name, code: request.code, ...(request.status === 'approved' ? { approved: true as const } : {}) },
    };
  }

  /**
   * Whether an offer is open (shown, or its request waiting), through this access and for this kind of device: without
   * one, /link and /link/computer answer at once and count nothing (an offer for the other one is none here).
   */
  offerOpen(via: DeviceVia, kind: DeviceKind = 'mobile'): boolean {
    const offer = this.liveOffer();
    return !!offer && offer.via === via && offer.kind === kind && (!offer.request || offer.request.status === 'pending' || offer.request.status === 'approved');
  }

  /**
   * A phone's request on the offer it scanned (`null`: a body that is not one): the offer is burned by the first one. A
   * second one cancels both (someone else holds the QR code), and so do MAX_LINK_MISSES wrong tries: the desktop is told,
   * nothing is linked. A stranger can thus cancel the offer open, never keep the next one from working.
   */
  async link(input: LinkInput | null, via: DeviceVia, kind: DeviceKind = 'mobile'): Promise<LinkOutcome> {
    const offer = this.liveOffer();
    if (!offer || !this.offerOpen(via, kind)) return { kind: 'closed' };
    if (!input || offer.id !== input.id || !secretsMatch(offer.code, input.code)) {
      if (++offer.misses < MAX_LINK_MISSES) return { kind: 'refused' };
      this.cancel(offer);
      return { kind: 'cancelled' };
    }
    if (offer.burned) {
      this.cancel(offer);
      return { kind: 'cancelled' };
    }
    // burned before the wait: a second request coming meanwhile sees it
    offer.burned = true;
    const code = await verificationCode(offer.code, input.nonce);
    if (this.offer !== offer) return { kind: 'refused' };
    const request: Request = { id: newSecret(), name: input.name, publicKey: input.publicKey, code, status: 'pending', expiresAt: offer.expiresAt, polls: new RateLimit(CLAIMS_PER_MINUTE, 60_000, this.now) };
    // a second request that came during the wait cancelled the offer
    if (offer.request === null && this.offer === offer) offer.request = request;
    return { kind: 'requested', requestId: request.id, name: request.name };
  }

  /** The desktop's answer to the request shown; returns the device's name, or null when there is no such request (any more). */
  decide(requestId: string, allow: boolean): string | null {
    const request = this.liveOffer()?.request;
    if (request?.status !== 'pending' || !secretsMatch(request.id, requestId)) return null;
    request.status = allow ? 'approved' : 'refused';
    if (allow) request.expiresAt = this.now() + CLAIM_GRACE_MS;
    return request.name;
  }

  /**
   * The phone asking for its token, through the access its offer leads to: it waits for the desktop, then gets it once
   * (`cookie`: what the device cookie holds), and comes in that way only.
   */
  claim(requestId: string, code: string, via: DeviceVia): ClaimOutcome {
    const offer = this.offer;
    const request = offer?.request;
    if (!offer || !request || offer.via !== via || !secretsMatch(request.id, requestId) || !secretsMatch(offer.code, code)) return { kind: 'refused' };
    if (request.expiresAt < this.now()) { this.offer = null; return { kind: 'expired' }; }
    if (!request.polls.take()) return { kind: 'busy' };
    if (request.status === 'pending') return { kind: 'pending' };
    if (request.status !== 'approved') return { kind: request.status };
    this.offer = null;
    this.forgetIdle();
    if (this.devices.length >= MAX_DEVICES) return { kind: 'full' };
    const token = newSecret();
    const at = this.now();
    const device: Device = { id: newId(), name: request.name, via, tokenHash: digest(token).toString('hex'), publicKey: request.publicKey, createdAt: at, lastSeenAt: at, lastAddress: '', scope: offer.kind };
    this.devices.push(device);
    this.save();
    return { kind: 'linked', cookie: `${device.id}.${token}`, device };
  }

  /** A device of the computer's own Tailscale account, linked without an offer (Preferences.tailscaleTrust): a phone, never a computer. */
  linkTrusted(name: string, publicKey: DeviceKey, via: DeviceVia): ClaimOutcome {
    this.forgetIdle();
    if (this.devices.length >= MAX_DEVICES) return { kind: 'full' };
    const token = newSecret();
    const at = this.now();
    const device: Device = { id: newId(), name, via, tokenHash: digest(token).toString('hex'), publicKey, createdAt: at, lastSeenAt: at, lastAddress: '', scope: 'mobile' };
    this.devices.push(device);
    this.save();
    return { kind: 'linked', cookie: `${device.id}.${token}`, device };
  }

  /**
   * The device a device cookie is for, while its token matches and it was used within DEVICE_IDLE_MS, and only when it
   * comes the way it was linked (`via`: its cookie belongs to that address anyway).
   */
  authenticate(cookie: string, via: DeviceVia): Device | null {
    const separator = cookie.indexOf('.');
    const id = cookie.slice(0, separator), token = cookie.slice(separator + 1);
    if (separator < 0 || !ID.test(id) || !SECRET.test(token)) return null;
    this.forgetIdle();
    const device = this.devices.find((each) => each.id === id);
    return device && device.via === via && timingSafeEqual(Buffer.from(device.tokenHash, 'hex'), digest(token)) ? device : null;
  }

  /** A nonce for the device to sign before it opens a WebSocket: single use, for CHALLENGE_TTL_MS. */
  challenge(deviceId: string): string {
    const nonce = newSecret();
    const kept = this.openChallenges(deviceId);
    kept.push({ nonce, expiresAt: this.now() + CHALLENGE_TTL_MS });
    this.challenges.set(deviceId, kept.slice(-MAX_CHALLENGES));
    return nonce;
  }

  /** Whether `proof` ("<nonce>.<signature>") is a nonce given to this device, still fresh, signed by its key. The nonce is used up either way. */
  proofValid(deviceId: string, proof: unknown): boolean {
    if (typeof proof !== 'string') return false;
    // a device idle too long is unlinked here too, whether or not anything swept it before
    this.forgetIdle();
    const [nonce = '', signature = '', ...rest] = proof.split('.');
    const device = this.devices.find((each) => each.id === deviceId);
    if (rest.length || !SECRET.test(nonce) || !SIGNATURE.test(signature) || !device) return false;
    const kept = this.openChallenges(deviceId);
    const index = kept.findIndex((each) => secretsMatch(each.nonce, nonce));
    if (index < 0) return false;
    kept.splice(index, 1);
    this.challenges.set(deviceId, kept);
    try {
      const key = createPublicKey({ key: { ...device.publicKey }, format: 'jwk' });
      return verify('sha256', Buffer.from(nonce), { key, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url'));
    } catch {
      return false;
    }
  }

  /**
   * A device connected or spoke (from `address`): its idle time starts again. True the first time it connects. Written
   * to the file once a minute at most per device (the first time at once); a write that fails is logged, never thrown:
   * it must not cost the connection.
   */
  touch(deviceId: string, address: string): boolean {
    const device = this.devices.find((each) => each.id === deviceId);
    if (!device) return false;
    const first = device.lastAddress === '';
    const now = this.now();
    device.lastSeenAt = now;
    device.lastAddress = address;
    if (!first && now - (this.written.get(deviceId) ?? Number.NEGATIVE_INFINITY) < TOUCH_WRITE_MS) return first;
    this.written.set(deviceId, now);
    try {
      this.save();
    } catch (error) {
      console.error('Atrium: cannot write the devices file', error);
    }
    return first;
  }

  rename(deviceId: string, raw: string): boolean {
    const device = this.devices.find((each) => each.id === deviceId);
    const name = deviceName(raw);
    if (!device || !name) return false;
    device.name = name;
    this.save();
    return true;
  }

  /**
   * A device's subscription to notifications, replacing the one before (null: none any more); false for an unknown
   * device. Another device holding the same one (the same browser, linked again) loses it: one notification, not two.
   */
  setPush(deviceId: string, subscription: PushSubscription | null): boolean {
    const device = this.devices.find((each) => each.id === deviceId);
    if (!device) return false;
    if (subscription) device.push = subscription;
    else delete device.push;
    for (const other of this.devices) if (other !== device && subscription && other.push?.endpoint === subscription.endpoint) delete other.push;
    this.save();
    return true;
  }

  /**
   * The native app's APNs token for this device, replacing the one before (null: none any more); false for an unknown
   * device. Another device holding the same token (the same app, linked again) loses it.
   */
  setApns(deviceId: string, registration: ApnsRegistration | null): boolean {
    const device = this.devices.find((each) => each.id === deviceId);
    if (!device) return false;
    if (registration) device.apns = registration;
    else { delete device.apns; delete device.activity; }
    for (const other of this.devices) if (other !== device && registration && other.apns?.token === registration.token) delete other.apns;
    this.save();
    return true;
  }

  /** Apple no longer knows this token: it goes, unless the device registered anew meanwhile. */
  dropApns(deviceId: string, token: string) {
    const device = this.devices.find((each) => each.id === deviceId);
    if (device?.apns?.token === token) this.setApns(deviceId, null);
  }

  /** The token of the Live Activity this device's app runs, null once it runs none; false for a device without an APNs token. */
  setActivity(deviceId: string, token: string | null): boolean {
    const device = this.devices.find((each) => each.id === deviceId);
    if (!device?.apns) return false;
    if (device.activity === (token ?? undefined)) return true;
    if (token) device.activity = token;
    else delete device.activity;
    this.save();
    return true;
  }

  /** This Live Activity is over: its token goes, unless the app started another meanwhile. */
  dropActivity(deviceId: string, token: string) {
    if (this.devices.find((each) => each.id === deviceId)?.activity === token) this.setActivity(deviceId, null);
  }

  /** The devices with an APNs token now (an idle one is unlinked first, and its token with it). */
  apnsTargets(): { deviceId: string; registration: ApnsRegistration; activity?: string }[] {
    this.forgetIdle();
    return this.devices.flatMap((device) => (device.apns ? [{ deviceId: device.id, registration: device.apns, ...(device.activity ? { activity: device.activity } : {}) }] : []));
  }

  /** Whether the server holds this device's subscription or its APNs token. */
  pushOn(deviceId: string): boolean {
    const device = this.devices.find((each) => each.id === deviceId);
    return !!device?.push || !!device?.apns;
  }

  /** The push service no longer knows this subscription: it goes, unless the device subscribed anew meanwhile. */
  dropPush(deviceId: string, endpoint: string) {
    const device = this.devices.find((each) => each.id === deviceId);
    if (device?.push?.endpoint === endpoint) this.setPush(deviceId, null);
  }

  /** The devices subscribed to notifications now (an idle one is unlinked first, and its subscription with it). */
  pushTargets(): { deviceId: string; subscription: PushSubscription }[] {
    this.forgetIdle();
    return this.devices.flatMap((device) => (device.push ? [{ deviceId: device.id, subscription: device.push }] : []));
  }

  /** Unlinks a device (its token stops working at once); returns it, or null when unknown. */
  revoke(deviceId: string): Device | null {
    const device = this.devices.find((each) => each.id === deviceId);
    if (!device) return null;
    this.devices = this.devices.filter((each) => each !== device);
    this.challenges.delete(deviceId);
    this.save();
    return device;
  }

  revokeAll(): Device[] {
    const gone = this.devices;
    this.devices = [];
    this.challenges.clear();
    if (gone.length) this.save();
    return gone;
  }

  /** The offer while it holds; an expired one stays until replaced, so that the phone learns it expired (claim). */
  private liveOffer(): Offer | null {
    const offer = this.offer;
    return offer && (offer.request?.expiresAt ?? offer.expiresAt) >= this.now() ? offer : null;
  }

  private openChallenges(deviceId: string) {
    return (this.challenges.get(deviceId) ?? []).filter((each) => each.expiresAt >= this.now());
  }

  /** The offer cancelled: its request, or the offer itself when nobody asked yet. */
  private cancel(offer: Offer) {
    if (offer.request) offer.request.status = 'cancelled';
    else this.offer = null;
  }

  /** Unlinks the devices idle DEVICE_IDLE_MS, and has their connections closed (onForget) as on a revocation. */
  private forgetIdle() {
    const now = this.now();
    const gone = this.devices.filter((device) => now - device.lastSeenAt > DEVICE_IDLE_MS);
    if (!gone.length) return;
    this.devices = this.devices.filter((device) => !gone.includes(device));
    for (const device of gone) { this.challenges.delete(device.id); this.written.delete(device.id); }
    this.save();
    this.onForget(gone);
  }

  private save() {
    if (!this.file) return;
    writeWhole(this.file, `${JSON.stringify({ devices: this.devices }, null, 2)}\n`);
  }
}

/** At most `max` calls per `windowMs` (a request's claims: every phone comes in from 127.0.0.1 through Tailscale, so not per address). */
export class RateLimit {
  private readonly max: number;
  private readonly windowMs: number;
  private readonly now: () => number;
  private times: number[] = [];

  constructor(max: number, windowMs: number, now: () => number = Date.now) {
    this.max = max;
    this.windowMs = windowMs;
    this.now = now;
  }

  take(): boolean {
    const now = this.now();
    this.times = this.times.filter((at) => now - at < this.windowMs);
    if (this.times.length >= this.max) return false;
    this.times.push(now);
    return true;
  }
}
