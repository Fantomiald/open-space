// The shared browser: one Chrome kept signed in to the user's own accounts (Google's to start), which every session and
// every tester drives, each in tabs of its own (see server/browser.ts for the browsers of the sessions themselves).
//
// A login cannot be moved from one browser to another: Google refuses copied cookies and signs the first browser out
// too. So the accounts stay in this one Chrome, under a profile of its own that Open Space never deletes, and the user
// signs in to it by hand from a session's browser view. What an owner (a session's own lane, or one of its testers')
// may see of it is its own tabs only: those it created, which come back with the address Open Space gave them
// (`about:blank#os-<nonce>`, echoed by Chrome before it answers Target.createTarget), and the popups they open.
import { randomBytes } from 'node:crypto';
import { readFile, writeFile } from 'node:fs/promises';
import { WebSocket } from 'ws';
import { sessionOfBrowser } from '../shared/browser.ts';
import { asArray, asJson, asString, isJson } from './json.ts';

/** The folder of the shared browser's profile under OFFICE_DIR/browsers: no session id starts with "_". */
export const SHARED_PROFILE = '_shared';
/**
 * The sites whose logins the shared browser keeps, with their subdomains: what an owner leaves on any other is cleared.
 * Google's always, whatever the user's list (Preferences.keptSites) adds: a Google sign-in spans all of them.
 */
export const KEPT_SITES: readonly string[] = ['google.com', 'youtube.com'];
/** The local Googles (google.fr, google.co.uk…): a Google sign-in sets its cookies there and on YouTube too. */
const LOCAL_GOOGLE = /(?:^|\.)google\.(?:com?\.)?[a-z]{2}$/;

const NONCE = /#os-([0-9a-f]{16})$/;
export const hostOf = (url: string) => { try { return new URL(url).hostname; } catch { return ''; } };
/** A web page's origin (its storage is the origin's, port included), none for another scheme. */
const originOf = (url: string) => { try { return /^https?:$/.test(new URL(url).protocol) ? new URL(url).origin : ''; } catch { return ''; } };

/** The file, in the shared profile, of the sites visited and not cleared yet: Open Space stopping or the Chrome idling out loses none. */
export const SITES_FILE = 'open-space-sites.json';

export async function readSites(file: string): Promise<string[]> {
  try { return asArray(JSON.parse(await readFile(file, 'utf8'))).filter((host): host is string => typeof host === 'string'); } catch { return []; }
}

export function writeSites(file: string, hosts: readonly string[]): Promise<void> {
  return writeFile(file, JSON.stringify(hosts), { mode: 0o600 });
}

export interface TargetInfo { targetId: string; type?: string; url?: string; openerId?: string }

/** Whether `host` (or a cookie's domain, its leading dot aside) is one of the kept sites, or of the user's `added`, or under one. */
export function isKept(host: string, added: readonly string[] = []): boolean {
  const name = host.replace(/^\./, '').toLowerCase();
  return LOCAL_GOOGLE.test(name) || [...KEPT_SITES, ...added].some((site) => name === site || name.endsWith(`.${site}`));
}

const under = (host: string, domain: string) => {
  const name = domain.replace(/^\./, '').toLowerCase();
  return host === name || host.endsWith(`.${name}`);
};

/** The cookies to delete: those sent to one of the `sites` (origins), or with no `sites` every one, the kept sites' (and the user's `kept`) aside. */
export function cookiesToClear<T extends { domain: string }>(cookies: T[], sites?: readonly string[], kept: readonly string[] = []): T[] {
  const hosts = sites?.map(hostOf);
  return cookies.filter((cookie) => !isKept(cookie.domain, kept) && (!hosts || hosts.some((host) => under(host, cookie.domain))));
}

/** Who owns which tab of the shared browser, and the sites each owner's tabs went to. An owner is a browserId. */
export class SharedTabs {
  private readonly owners = new Map<string, string>();
  private readonly expected = new Map<string, string>();
  private readonly visited = new Map<string, Set<string>>();
  /** the user's kept sites (Preferences.keptSites), read at each use: a change in the settings holds at once */
  readonly keptSites: () => readonly string[];

  constructor(keptSites: () => readonly string[] = () => []) {
    this.keptSites = keptSites;
  }

  /** Whether a host (or a cookie's domain) is kept: Google's, or one of the user's sites. */
  kept(host: string): boolean {
    return isKept(host, this.keptSites());
  }

  /** The address to create a tab of `owner` with: the tab is known to be its own when Chrome reports it. */
  expect(owner: string): string {
    const nonce = randomBytes(8).toString('hex');
    this.expected.set(nonce, owner);
    return `about:blank#os-${nonce}`;
  }

  /** The owner of a target, found once by its address or its opener and kept: none for a target nobody created. */
  claim(info: TargetInfo): string | undefined {
    if (info.type !== undefined && info.type !== 'page') return undefined;
    const known = this.owners.get(info.targetId);
    if (known) return known;
    const nonce = NONCE.exec(info.url ?? '')?.[1];
    const owner = (nonce && this.expected.get(nonce)) || (info.openerId ? this.owners.get(info.openerId) : undefined);
    if (!owner) return undefined;
    if (nonce) this.expected.delete(nonce);
    this.owners.set(info.targetId, owner);
    return owner;
  }

  ownerOf(targetId: string): string | undefined {
    return this.owners.get(targetId);
  }

  /** A page an owner's tab went to: its site is cleared when the owner goes. Its origin, unless kept or not on the web. */
  visit(targetId: string, url: string): string | undefined {
    const owner = this.owners.get(targetId);
    return owner ? this.visitAs(owner, url) : undefined;
  }

  /** A site an owner reached without a tab of its own (`os-secret cookie` or `auth`): cleared when it goes, like its visits. */
  visitAs(owner: string, url: string): string | undefined {
    const origin = originOf(url);
    if (!origin || this.kept(hostOf(origin))) return undefined;
    const origins = this.visited.get(owner) ?? new Set<string>();
    origins.add(origin);
    this.visited.set(owner, origins);
    return origin;
  }

  /** Whether an owner's tabs went to this origin, a kept site never counting: the only storage it may name. */
  visitedBy(owner: string, origin: string): boolean {
    return !this.kept(hostOf(origin)) && (this.visited.get(owner)?.has(origin) ?? false);
  }

  forget(targetId: string) {
    this.owners.delete(targetId);
  }

  /** The tabs of every owner of a session: its own lane and its testers'. */
  tabsOfSession(sessionId: string): string[] {
    return [...this.owners].filter(([, owner]) => sessionOfBrowser(owner) === sessionId).map(([tab]) => tab);
  }

  /** The owner is gone: its tabs to close and the sites (origins) to clear, the kept ones aside, forgotten here. */
  release(owner: string): { tabs: string[]; origins: string[] } {
    const tabs = [...this.owners].filter(([, each]) => each === owner).map(([tab]) => tab);
    for (const tab of tabs) this.owners.delete(tab);
    for (const [nonce, each] of this.expected) if (each === owner) this.expected.delete(nonce);
    const origins = [...(this.visited.get(owner) ?? [])];
    this.visited.delete(owner);
    return { tabs, origins };
  }
}

export type CdpMessage = Record<string, unknown>;

/** The ids of the filter's own calls to Chrome (letting go of a hidden target), far above Playwright's. */
const OWN_CALLS = 1_000_000_000;
/**
 * Refused on any session: what reads or clears the cookies of every site, or a kept one's (copying the login out would
 * sign the user out, clearing it would too), what makes the shared Chrome crash for everybody, and what Chrome holds
 * once for every owner: the permissions of its one profile, and contexts (one of its own has none of the logins, and
 * would be another owner's to dispose of).
 */
const BLOCKED = new Set([
  'Storage.getCookies', 'Storage.clearCookies', 'Network.getAllCookies', 'Network.getCookies', 'Network.clearBrowserCookies',
  'Storage.clearDataForOrigin', 'Storage.clearDataForStorageKey', 'Browser.crash', 'Browser.crashGpuProcess', 'Page.crash',
  'Browser.grantPermissions', 'Browser.resetPermissions', 'Browser.setPermission', 'Target.createBrowserContext', 'Target.disposeBrowserContext',
  'Target.sendMessageToTarget',
]);
/**
 * Answered here without reaching Chrome: closing the browser of everybody, and the one download folder that each owner's
 * Playwright sets to its own when it connects (the last one would get every download). Downloads stay refused.
 */
const ANSWERED = new Set(['Browser.close', 'Browser.setDownloadBehavior', 'Page.setDownloadBehavior']);
/** Where a tab may go: the web (chrome:// pages can crash the whole browser, file:// reads the disk). */
const NAVIGABLE = /^(?:https?|about|data):/i;
/** The cookie writes, refused when they touch a kept site. */
const COOKIE_WRITES = new Set(['Network.deleteCookies', 'Network.setCookie', 'Network.setCookies', 'Storage.setCookies']);
/** The domains of a site's storage (local storage, IndexedDB, Cache Storage, its quota and buckets): held to the origins the owner visited. */
const STORAGE_DOMAIN = /^(?:DOMStorage|IndexedDB|CacheStorage|Storage)\./;
/** The storage calls that name no site and reach none (turning events on, a cookie write held by touchesKept, a frame's key): every other one must name only sites visited. */
const SITELESS_STORAGE = new Set(['DOMStorage.enable', 'DOMStorage.disable', 'IndexedDB.enable', 'IndexedDB.disable', 'Storage.setCookies', 'Storage.getStorageKey']);
/** The calls that attach to a target: only in flat mode, where every message names its session and goes through this filter. */
const ATTACHING = new Set(['Target.attachToTarget', 'Target.setAutoAttach', 'Target.autoAttachRelated', 'Target.attachToBrowserTarget']);
/** A cookie's header, in a request or in a response. */
const COOKIE_HEADER = /^(?:set-)?cookie$/i;
/** The calls aimed at one target, refused for a target of another owner. */
const AIMED = new Set(['Target.attachToTarget', 'Target.closeTarget', 'Target.activateTarget', 'Target.getTargetInfo', 'Target.detachFromTarget', 'Target.exposeDevToolsProtocol']);
const DISCOVERED = new Set(['Target.targetCreated', 'Target.targetInfoChanged']);
const GONE = new Set(['Target.targetDestroyed', 'Target.targetCrashed']);
/** The targets inside a tab, held with it when they come through its session. */
const INSIDE = new Set(['iframe', 'worker']);

/** An answer of the filter itself, on the session it was asked on (Playwright would take it for another one's otherwise). */
const refusal = (id: unknown, message: string, session?: string): CdpMessage => ({ id, error: { code: -32000, message }, ...(session !== undefined ? { sessionId: session } : {}) });
const blank = (url: unknown) => url === undefined || url === '' || url === 'about:blank';

/** Whether a cookie write sets or deletes a cookie of a kept site. */
function touchesKept(method: string, params: Record<string, unknown>, tabs: SharedTabs): boolean {
  if (!COOKIE_WRITES.has(method)) return false;
  const cookies = method === 'Network.setCookies' || method === 'Storage.setCookies' ? asArray(params.cookies).map(asJson) : [params];
  return cookies.some((cookie) => {
    const host = asString(cookie.domain) || hostOf(asString(cookie.url));
    return host !== '' && tabs.kept(host);
  });
}

/**
 * The origins a storage call names: an origin, a storage key, a storage id or bucket, a cache's id (its storage key,
 * then `|` and the cache's name). One that is no web origin stays as given, and is never one visited.
 */
function storageOrigins(params: Record<string, unknown>): string[] {
  const storageId = asJson(params.storageId);
  const cacheId = asString(params.cacheId);
  const named = [params.securityOrigin, params.origin, params.storageKey, params.ownerOrigin, params.issuerOrigin, params.topLevelSite, storageId.securityOrigin, storageId.storageKey, asJson(params.storageBucket).storageKey, asJson(params.bucket).storageKey, cacheId ? cacheId.split('|')[0] : undefined];
  return named.filter((each): each is string => typeof each === 'string').map((each) => originOf(each) || each);
}

/** Headers without their cookies: an object of names, a list of `{name, value}`, or their raw text. */
function cookiesOut(holder: Record<string, unknown>): Record<string, unknown> {
  const out: Record<string, unknown> = { ...holder };
  for (const key of ['headers', 'requestHeaders', 'responseHeaders']) {
    const value = out[key];
    if (Array.isArray(value)) out[key] = value.filter((header) => !COOKIE_HEADER.test(asString(asJson(header).name)));
    else if (value && typeof value === 'object') out[key] = Object.fromEntries(Object.entries(value).filter(([name]) => !COOKIE_HEADER.test(name)));
  }
  for (const key of ['headersText', 'requestHeadersText']) if (typeof out[key] === 'string') out[key] = asString(out[key]).replace(/^(?:set-)?cookie:.*(?:\r?\n)?/gim, '');
  for (const key of ['associatedCookies', 'blockedCookies', 'exemptedCookies']) if (key in out) out[key] = [];
  return out;
}

/**
 * A Network or Fetch event without the cookies its requests and responses carry (the ExtraInfo events hold the
 * HttpOnly ones): the cookies are refused to read on every site (BLOCKED), through these events too.
 */
export function withoutCookies(message: CdpMessage): CdpMessage {
  if (!/^(?:Network|Fetch)\./.test(asString(message.method)) || !isJson(message.params)) return message;
  const params = cookiesOut(message.params);
  for (const key of ['request', 'response', 'redirectResponse']) if (isJson(params[key])) params[key] = cookiesOut(asJson(params[key]));
  return { ...message, params };
}

/**
 * The shared browser as one owner's Playwright sees it: the CDP traffic between them, with every target of another owner
 * left out. Chrome attaches every client to every tab (Target.setAutoAttach), so the tabs of others are let go of here,
 * resumed first when they wait for the debugger (they would stay paused for everyone otherwise). The Target and Browser
 * domains reach the whole browser from any session, a tab's own included, so their rules hold on every session.
 */
export class SharedCdpFilter implements CdpFilter {
  private readonly owner: string;
  private readonly tabs: SharedTabs;
  /** the sessions of this owner's targets (its tabs, their frames and workers), the only ones it may send to */
  private readonly held = new Set<string>();
  /** the sessions of others' targets that Chrome attached this connection to, until they are let go of */
  private readonly hidden = new Set<string>();
  /** sessions on the browser itself (Target.attachToBrowserTarget, behind Playwright's newCDPSession) */
  private readonly browserSessions = new Set<string>();
  /** the targets this owner was shown, so that it hears when they go even once they are forgotten */
  private readonly shown = new Set<string>();
  private readonly listing = new Set<unknown>();
  private readonly attaching = new Set<unknown>();
  private readonly opening = new Set<unknown>();
  private next = OWN_CALLS;

  constructor(owner: string, tabs: SharedTabs) {
    this.owner = owner;
    this.tabs = tabs;
  }

  /** A message of Playwright: passed on to Chrome, or answered here when it reaches beyond the owner. */
  fromClient(message: CdpMessage): { upstream?: CdpMessage; client?: CdpMessage; close?: true } {
    const { id, method } = message;
    const params = asJson(message.params);
    const session = typeof message.sessionId === 'string' ? message.sessionId : undefined;
    if (typeof method !== 'string') return { client: refusal(id, 'Not a command', session) };
    if (BLOCKED.has(method) || touchesKept(method, params, this.tabs)) return { client: refusal(id, `${method} is not allowed in the shared browser`, session) };
    if (STORAGE_DOMAIN.test(method) && !this.storageAllowed(method, params)) return { client: refusal(id, `${method} reaches only the sites this browser's own tabs visited`, session) };
    if (ATTACHING.has(method) && params.flatten === false) return { client: refusal(id, 'Only flat sessions in the shared browser', session) };
    if (session !== undefined && !this.held.has(session) && !this.browserSessions.has(session)) return { client: refusal(id, 'Session with given id not found.', session) };
    if (ANSWERED.has(method)) return { client: { id, result: {}, ...(session !== undefined ? { sessionId: session } : {}) }, ...(method === 'Browser.close' ? { close: true as const } : {}) };
    if (method === 'Page.navigate' && !NAVIGABLE.test(asString(params.url))) return { client: refusal(id, 'Only web pages open in the shared browser', session) };
    if (method === 'Target.createTarget') {
      if (!blank(params.url)) return { client: refusal(id, 'Only about:blank opens in the shared browser', session) };
      // in a window of its own: a background tab of a shared window gets no animation frame, so its owner could not click in it
      return { upstream: { ...message, params: { ...params, url: this.tabs.expect(this.owner), newWindow: true } } };
    }
    if (AIMED.has(method)) {
      if (typeof params.targetId === 'string' && this.tabs.ownerOf(params.targetId) !== this.owner) return { client: refusal(id, 'No target with given id found', session) };
      if (typeof params.sessionId === 'string' && !this.held.has(params.sessionId) && !this.browserSessions.has(params.sessionId)) return { client: refusal(id, 'Session with given id not found.', session) };
    }
    if (method === 'Target.getTargets') this.listing.add(id);
    if (method === 'Target.attachToTarget') this.attaching.add(id);
    if (method === 'Target.attachToBrowserTarget') this.opening.add(id);
    return { upstream: message };
  }

  /** Whether a storage call names only sites this owner's tabs visited, or is one that names none (SITELESS_STORAGE). */
  private storageAllowed(method: string, params: Record<string, unknown>): boolean {
    const origins = storageOrigins(params);
    if (!origins.length) return SITELESS_STORAGE.has(method);
    return origins.every((origin) => this.tabs.visitedBy(this.owner, origin));
  }

  /** A message of Chrome: passed on to Playwright when it concerns this owner's targets. */
  fromUpstream(message: CdpMessage): { client?: CdpMessage; upstream: CdpMessage[] } {
    if (message.id !== undefined) return this.answer(message);
    const method = asString(message.method);
    const params = asJson(message.params);
    const session = typeof message.sessionId === 'string' ? message.sessionId : undefined;
    if (session !== undefined && !this.held.has(session) && !this.browserSessions.has(session)) return { upstream: [] };
    if (!method.startsWith('Target.')) return { client: withoutCookies(message), upstream: [] };
    if (method === 'Target.attachedToTarget') {
      const info = asJson(params.targetInfo);
      if (session !== undefined && this.held.has(session) && INSIDE.has(asString(info.type))) {
        this.held.add(asString(params.sessionId));
        return { client: message, upstream: [] };
      }
      return this.attached(message, params, session);
    }
    if (method === 'Target.detachedFromTarget') {
      const detached = asString(params.sessionId);
      if (this.browserSessions.delete(detached)) return { client: message, upstream: [] };
      if (this.hidden.delete(detached) || !this.held.delete(detached)) return { upstream: [] };
      return { client: message, upstream: [] };
    }
    if (method === 'Target.receivedMessageFromTarget' && !this.held.has(asString(params.sessionId))) return { upstream: [] };
    if (DISCOVERED.has(method)) return this.mine(asJson(params.targetInfo)) ? { client: message, upstream: [] } : { upstream: [] };
    if (GONE.has(method)) return this.shown.delete(asString(params.targetId)) ? { client: message, upstream: [] } : { upstream: [] };
    return { client: message, upstream: [] };
  }

  private mine(info: Record<string, unknown>): boolean {
    const target = asString(info.targetId);
    const mine = this.tabs.claim({ targetId: target, type: typeof info.type === 'string' ? info.type : undefined, url: asString(info.url), openerId: typeof info.openerId === 'string' ? info.openerId : undefined }) === this.owner;
    if (mine) this.shown.add(target);
    return mine;
  }

  /** A target Chrome attached this connection to, on `session` (none: the root): kept if it is the owner's, let go of there otherwise. */
  private attached(message: CdpMessage, params: Record<string, unknown>, session: string | undefined): { client?: CdpMessage; upstream: CdpMessage[] } {
    const child = asString(params.sessionId);
    const info = asJson(params.targetInfo);
    // the browser itself is only ever attached to on this connection's request (Target.attachToBrowserTarget)
    if (info.type === 'browser') {
      this.browserSessions.add(child);
      return { client: message, upstream: [] };
    }
    if (this.mine(info)) {
      this.held.add(child);
      return { client: message, upstream: [] };
    }
    this.hidden.add(child);
    const release: CdpMessage[] = [];
    if (params.waitingForDebugger === true) release.push({ id: ++this.next, method: 'Runtime.runIfWaitingForDebugger', sessionId: child, params: {} });
    release.push({ id: ++this.next, method: 'Target.detachFromTarget', params: { sessionId: child }, ...(session !== undefined ? { sessionId: session } : {}) });
    return { upstream: release };
  }

  private answer(message: CdpMessage): { client?: CdpMessage; upstream: CdpMessage[] } {
    if (typeof message.id === 'number' && message.id > OWN_CALLS) return { upstream: [] };
    const result = asJson(message.result);
    if (this.attaching.delete(message.id) && typeof result.sessionId === 'string') this.held.add(result.sessionId);
    if (this.opening.delete(message.id) && typeof result.sessionId === 'string') this.browserSessions.add(result.sessionId);
    if (this.listing.delete(message.id)) {
      const targetInfos = asArray(result.targetInfos).filter((info) => this.mine(asJson(info)));
      return { client: { ...message, result: { ...result, targetInfos } }, upstream: [] };
    }
    return { client: message, upstream: [] };
  }
}

/** What a relay does with each message: the shared browser's filter, or nothing at all for a browser of one owner. */
export interface CdpFilter {
  fromClient?(message: CdpMessage): { upstream?: CdpMessage; client?: CdpMessage; close?: true };
  fromUpstream?(message: CdpMessage): { client?: CdpMessage; upstream: CdpMessage[] };
}

type Frame = string | Buffer;

/** A browser of one owner (a session's own, a tester's): every message goes through as it is. */
export const PASS_THROUGH: CdpFilter = {};

/**
 * One owner's Playwright connected to the shared Chrome through Open Space (`client`, its WebSocket on Open Space's server),
 * every message going through the owner's filter. Either side closing closes the other: a Playwright whose browser went
 * away connects again at its next call. False, and nothing relayed, for a client already gone.
 */
export function relaySharedCdp(client: WebSocket, upstreamUrl: string, owner: string, tabs: SharedTabs, onCommand?: (message: CdpMessage) => void): boolean {
  return relayCdp(client, upstreamUrl, new SharedCdpFilter(owner, tabs), onCommand);
}

/** A Playwright connected to a Chrome through Open Space, which sees each of its commands (`onCommand`) on the way. */
export function relayCdp(client: WebSocket, upstreamUrl: string, filter: CdpFilter, onCommand?: (message: CdpMessage) => void): boolean {
  // gone while the Chrome started (see Browsers.relay): its close already happened, nothing would end the relay
  if (client.readyState !== WebSocket.OPEN) return false;
  const upstream = new WebSocket(upstreamUrl, { perMessageDeflate: false, maxPayload: 64_000_000 });
  const waiting: Frame[] = [];
  let ended = false;
  const end = () => {
    if (ended) return;
    ended = true;
    client.close();
    if (upstream.readyState === WebSocket.CONNECTING) upstream.terminate();
    else upstream.close();
  };
  const parse = (data: Buffer): CdpMessage | null => {
    try { return { ...asJson(JSON.parse(String(data))) }; } catch { return null; }
  };
  const toChrome = (data: Frame) => {
    if (upstream.readyState === WebSocket.OPEN) upstream.send(data, { binary: false });
    else waiting.push(data);
  };
  const toPlaywright = (data: Frame) => { if (client.readyState === WebSocket.OPEN) client.send(data, { binary: false }); };
  const encoded = (message: CdpMessage, parsed: CdpMessage, data: Buffer): Frame => (message === parsed ? data : JSON.stringify(message));
  client.on('message', (raw) => {
    const data = raw as Buffer;
    if (!filter.fromClient && !onCommand) { toChrome(data); return; }
    const message = parse(data);
    if (!message) return;
    const result: ReturnType<NonNullable<CdpFilter['fromClient']>> = filter.fromClient ? filter.fromClient(message) : { upstream: message };
    if (result.upstream) { onCommand?.(result.upstream); toChrome(encoded(result.upstream, message, data)); }
    if (result.client) toPlaywright(encoded(result.client, message, data));
    if (result.close) end();
  });
  upstream.on('open', () => { for (const data of waiting.splice(0)) upstream.send(data, { binary: false }); });
  upstream.on('message', (raw) => {
    const data = raw as Buffer;
    if (!filter.fromUpstream) { toPlaywright(data); return; }
    const message = parse(data);
    if (!message) return;
    const result = filter.fromUpstream(message);
    for (const call of result.upstream) toChrome(JSON.stringify(call));
    if (result.client) toPlaywright(encoded(result.client, message, data));
  });
  client.on('close', end);
  upstream.on('close', end);
  client.on('error', end);
  upstream.on('error', end);
  return true;
}
