// The tools Open Space is signed in to (shared/tools.ts ConnectedTool), for every agent: it signs in once
// (server/tool-sign-in.ts), keeps the tokens, renews them, and hands the sessions an address of its own that reaches the
// tool (server/tool-relay.ts). No agent ever gets a token. A tool can have several connections (two companies' Jira).
// The tokens are in the vault, like the triggers' keys (KeyShelf); what is not secret is in OFFICE_DIR/connections.json.
// The page only gets names, labels and states. Nothing polls: a state is read when the page asks, and when a session uses it.
import { randomBytes } from 'node:crypto';
import { GH_ACCOUNT, GH_TOOL, isModId } from '../shared/mods.ts';
import { knownLogo } from '../shared/tool-logos.ts';
import { cleanLabel, isConnectionId, isServerName, serverUrl, TOOLS, type ConnectedTool, type ConnectionProblem, type ToolConnection, type ToolStatus } from '../shared/tools.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';
import { greet } from './mcp-client.ts';
import { readStoredJson, writeWhole } from './stored-file.ts';
import { exchange, findSignIn, register, renew, revoke, SignInError, signInRequest, type Fetch, type SignInClient, type SignInRequest, type Tokens } from './tool-sign-in.ts';
import type { KeyShelf } from './vault.ts';

/** a sign-in left open in the browser stops waiting after this */
const SIGN_IN_TIMEOUT_MS = 10 * 60_000;
/** a state read this recently is not read again when the page opens */
const FRESH_MS = 60_000;
/** a token is renewed this long before it ends */
const RENEW_BEFORE_MS = 60_000;
const MAX_CONNECTIONS = 60;

/** What a connection needs to be used and renewed, but its secrets. */
interface Access { client: Pick<SignInClient, 'id' | 'auth'>; token: string; revoke: string | null; resource: string; expiresAt?: number }
interface Stored {
  id: string;
  name: string;
  tool: string | null;
  url: string;
  label: string;
  /** null: not signed in, or a server that asks for no sign-in (`open`) */
  access: Access | null;
  open?: true;
}
const ACCESS = 'ACCESS_TOKEN', REFRESH = 'REFRESH_TOKEN', CLIENT = 'CLIENT_SECRET';

function storedConnection(raw: unknown): Stored | null {
  if (!isJson(raw) || !isConnectionId(raw.id) || !isServerName(raw.name)) return null;
  const url = serverUrl(raw.url);
  if (!url) return null;
  const access = isJson(raw.access) ? storedAccess(raw.access) : null;
  const tool = TOOLS.find((each) => each.id === raw.tool)?.id ?? null;
  return { id: raw.id, name: raw.name, tool, url, label: cleanLabel(asString(raw.label)), access, ...(raw.open === true ? { open: true as const } : {}) };
}

function storedAccess(raw: Json): Access | null {
  const client = asJson(raw.client);
  const id = asString(client.id), token = asString(raw.token), resource = asString(raw.resource);
  const auth = (['none', 'client_secret_post', 'client_secret_basic'] as const).find((each) => each === client.auth);
  if (!id || !token || !resource || !auth) return null;
  return { client: { id, auth }, token, resource, revoke: asString(raw.revoke) || null, ...(asNumber(raw.expiresAt) ? { expiresAt: asNumber(raw.expiresAt) } : {}) };
}

export interface ConnectionsDeps {
  file: string;
  /** the tokens, by connection id */
  keys: KeyShelf;
  /** where the browser comes back: Open Space's own address */
  redirect: string;
  openBrowser: (link: string) => void;
  changed: () => void;
  /** a connection is gone: `last` of its tool, or the `first`, which those who chose none were using */
  removed: (gone: { connection: string; name: string; last: boolean; first: boolean }) => void;
  /** a name another server of the sessions has */
  taken: (name: string) => boolean;
  log: (message: string, error?: unknown) => void;
  nameFor?: (connection: { id: string; tool: string | null }) => Promise<string>;
  fetch?: Fetch;
  now?: () => number;
}

interface Known { status: ToolStatus; problem?: ConnectionProblem; place?: string; at: number }
interface Waiting { stop: AbortController; request?: SignInRequest & { issuer: string }; back?: (code: string | null) => void }
/** What the browser brought back (GET /relay/callback). */
export interface SignInAnswer { state: string; code: string | null; issuer: string | null }

export class Connections {
  private readonly deps: ConnectionsDeps;
  private readonly fetch: Fetch;
  private readonly now: () => number;
  private list: Stored[];
  /** the connection each mod uses, by mod id: here rather than in the mod's folder, which its agent writes */
  private readonly mods: Map<string, string>;
  private readonly known = new Map<string, Known>();
  private readonly waiting = new Map<string, Waiting>();
  /** the servers that let anyone say hello but want a sign-in to be used, with how they asked for it */
  private readonly asking = new Map<string, string>();
  private readonly renewing = new Map<string, Promise<string | null>>();
  private readonly stopping = new AbortController();
  private readonly named = new Set<string>();

  /** the sign-ins under way that add() or connect() started */
  private readonly signingIn = new Map<string, Promise<void>>();

  constructor(deps: ConnectionsDeps) {
    this.deps = deps;
    this.fetch = deps.fetch ?? fetch;
    this.now = deps.now ?? Date.now;
    const raw = readStoredJson(deps.file, (found) => isJson(found) && Array.isArray(found.connections), (message) => deps.log(message));
    const read = asArray(asJson(raw).connections).flatMap((each) => storedConnection(each) ?? []);
    this.list = read.filter((each, at) => read.findIndex((other) => other.id === each.id) === at).slice(0, MAX_CONNECTIONS);
    this.mods = new Map(Object.entries(asJson(asJson(raw).mods)).flatMap(([mod, id]): [string, string][] => (isModId(mod) && typeof id === 'string' && (id === GH_ACCOUNT || this.has(id)) ? [[mod, id]] : [])));
  }

  tools(): ConnectedTool[] {
    const tools = new Map<string, ConnectedTool>();
    for (const each of this.list) {
      const logo = each.tool ? null : knownLogo(each.name, each.url);
      const tool = tools.get(each.name) ?? { name: each.name, tool: each.tool, ...(logo ? { logo } : {}), connections: [] };
      tool.connections.push(this.shown(each));
      tools.set(each.name, tool);
    }
    return [...tools.values()];
  }

  has(id: string) { return this.list.some((each) => each.id === id); }
  nameOf(id: string) { return this.find(id)?.name; }
  urlOf(id: string) { return this.find(id)?.url; }

  usedByMod(mod: string) { return this.mods.get(mod) ?? null; }

  /** The user gives a mod a connection to `tool`; nothing changes when it is one to something else. */
  giveMod(mod: string, tool: string, id: string) {
    if ((id === GH_ACCOUNT ? GH_TOOL : this.nameOf(id)) !== tool) return;
    this.mods.set(mod, id);
    this.save();
  }
  takeFromMod(mod: string) { if (this.mods.delete(mod)) this.save(); }

  /** The mods that are gone lose theirs: another could take their name. */
  keepMods(ids: ReadonlySet<string>) {
    for (const mod of [...this.mods.keys()]) if (!ids.has(mod)) this.takeFromMod(mod);
  }

  /** The one signed in connection to `tool` none of `mods` uses; null when there are several to choose from, or none. */
  onlyFree(tool: string, mods: readonly string[]): { id: string; label: string } | null {
    const used = new Set(mods.map((mod) => this.mods.get(mod)));
    const free = this.list.filter((each) => each.name === tool && this.signed(each) && !used.has(each.id));
    return free.length === 1 ? { id: free[0].id, label: free[0].label } : null;
  }

  private shown(each: Stored): ToolConnection {
    const known = this.known.get(each.id), waiting = this.waiting.get(each.id);
    return {
      id: each.id, label: each.label, status: known?.status ?? (this.signed(each) ? 'checking' : 'signedOut'),
      ...(known?.problem && !waiting ? { problem: known.problem, ...(known.place ? { place: known.place } : {}) } : {}), ...(waiting ? { waiting: { link: waiting.request?.link ?? null } } : {}),
    };
  }

  /** Reads how each connection stands, but those read just before (unless `again`). */
  async refresh(again = false) {
    const due = this.list.filter((each) => !this.waiting.has(each.id) && this.signed(each) && (again || this.now() - (this.known.get(each.id)?.at ?? 0) >= FRESH_MS));
    await Promise.all(due.map((each) => this.check(each)));
  }

  /** Signs in to a tool: a new connection, whatever it already has. Throws why it cannot be. */
  add(asked: { tool: string } | { name: string; url: string }): string {
    const tool = 'tool' in asked ? TOOLS.find((each) => each.id === asked.tool) : undefined;
    const given = 'tool' in asked ? (tool?.url && !tool.claudeOnly ? { name: tool.id, url: tool.url } : null) : asked;
    if (!given) throw new Error(st.tools.unknown);
    if (this.list.length >= MAX_CONNECTIONS) throw new Error(st.tools.tooMany);
    const there = this.list.find((each) => each.name === given.name);
    if (!tool && (there || this.deps.taken(given.name))) throw new Error(st.tools.taken(given.name));
    // the user's own server took the tool's name
    if (tool && there && there.tool !== tool.id) throw new Error(st.tools.taken(given.name));
    const connection: Stored = { id: randomBytes(8).toString('hex'), name: given.name, tool: tool?.id ?? null, url: given.url, label: '', access: null };
    this.list.push(connection);
    this.save();
    this.startSignIn(connection.id);
    return connection.id;
  }

  private startSignIn(id: string) {
    this.signingIn.set(id, this.login(id).finally(() => this.signingIn.delete(id)));
  }

  /** Has the user sign in to a tool: again to the connection it has, else to a new one. */
  connect(tool: string): string {
    const there = this.list.find((each) => each.tool === tool && !this.signed(each));
    if (!there) return this.add({ tool });
    if (!this.signingIn.has(there.id)) this.startSignIn(there.id);
    return there.id;
  }

  /** Whether the tool has a connection signed in. */
  connected(tool: string): boolean { return this.list.some((each) => each.tool === tool && this.signed(each)); }

  /** Once the sign-in connect() started is over: whether the user is signed in. */
  async signedIn(id: string): Promise<boolean> {
    await this.signingIn.get(id);
    const each = this.find(id);
    return !!each && this.signed(each);
  }

  name(id: string, label: string) {
    const each = this.find(id);
    if (!each) return;
    each.label = cleanLabel(label);
    this.save();
    this.deps.changed();
  }

  /** Opens the browser on the service's sign-in, and waits for it to come back. */
  async login(id: string) {
    const each = this.find(id);
    if (!each || this.waiting.has(id)) return;
    // the user was told where the sign-in happens, and asked for it again
    const last = this.known.get(id), allowed = last?.problem === 'elsewhere' ? last.place : undefined;
    const waiting: Waiting = { stop: new AbortController() };
    const signal = AbortSignal.any([waiting.stop.signal, this.stopping.signal]);
    this.waiting.set(id, waiting);
    this.deps.changed();
    let known: Omit<Known, 'at'>;
    try {
      known = await this.signIn(each, waiting, signal, allowed);
    } catch (error) {
      if (!(error instanceof SignInError)) this.deps.log(`sign-in to ${each.name} failed`, error);
      const problem = error instanceof SignInError ? error.problem : 'refused';
      known = { status: 'signedOut', ...(signal.aborted ? {} : { problem, ...(error instanceof SignInError && error.place ? { place: error.place } : {}) }) };
    }
    this.waiting.delete(id);
    if (!this.has(id)) return;
    // given up on: one more connection that never was
    if (waiting.stop.signal.aborted && !this.signed(each) && this.list.some((other) => other.name === each.name && other.id !== id)) { this.forget(each); return; }
    this.know(each, this.signed(each) && known.status !== 'connected' ? { ...known, status: 'connected' } : known);
  }

  private async signIn(each: Stored, waiting: Waiting, signal: AbortSignal, allowed: string | undefined): Promise<Omit<Known, 'at'>> {
    const asked = this.asking.get(each.id);
    const greeting = asked === undefined ? await greet(each.url, null, signal, this.fetch) : { is: 'signedOut' as const, challenge: asked };
    if (greeting.is === 'open') {
      each.open = true;
      this.save();
      return { status: 'connected' };
    }
    if (greeting.is === 'failed') throw new SignInError('unreachable');
    const at = await findSignIn(each.url, greeting.challenge, signal, this.fetch, allowed);
    const client = await register(at, this.deps.redirect, signal, this.fetch);
    const request = signInRequest(at, client, this.deps.redirect);
    const code = await this.comeBack(waiting, { ...request, issuer: at.issuer }, signal);
    if (code === 'timedOut') return { status: 'signedOut', problem: 'timedOut' };
    if (!code) throw new SignInError('refused');
    const tokens = await exchange(at, client, { code, verifier: request.verifier, redirect: this.deps.redirect }, signal, this.fetch, this.now());
    if (!this.has(each.id)) return { status: 'signedOut' };
    this.keep(each, { client: { id: client.id, auth: client.auth }, token: at.token, revoke: at.revoke, resource: at.resource }, tokens, client.secret);
    return this.stands(each, signal);
  }

  /** Shows the link, opens it, and waits for the code; null when the user or the service said no. */
  private comeBack(waiting: Waiting, request: SignInRequest & { issuer: string }, signal: AbortSignal): Promise<string | 'timedOut' | null> {
    return new Promise((resolve) => {
      const late = setTimeout(() => done('timedOut'), SIGN_IN_TIMEOUT_MS);
      const abort = () => done(null);
      const done = (code: string | null) => {
        clearTimeout(late);
        signal.removeEventListener('abort', abort);
        waiting.back = undefined;
        resolve(code);
      };
      if (signal.aborted) { done(null); return; }
      signal.addEventListener('abort', abort, { once: true });
      waiting.request = request;
      waiting.back = done;
      this.deps.changed();
      this.deps.openBrowser(request.link);
    });
  }

  /** The browser came back from a sign-in; `unknown` when it is none we wait for. */
  answer({ state, code, issuer }: SignInAnswer): 'done' | 'refused' | 'unknown' {
    const waiting = [...this.waiting.values()].find((each) => each.back && each.request?.state === state);
    if (!waiting?.back || !waiting.request) return 'unknown';
    // a code another service gave, brought back in the name of this one (RFC 9207)
    const good = issuer === null || issuer === waiting.request.issuer;
    waiting.back(good ? code : null);
    return good && code ? 'done' : 'refused';
  }

  cancel(id: string) { this.waiting.get(id)?.stop.abort(); }

  /** Signs out of one connection and forgets it. */
  async remove(id: string) {
    const each = this.find(id);
    if (!each) return;
    this.cancel(id);
    const { access } = each, tokens = this.tokensOf(id);
    this.forget(each);
    const token = tokens.refresh ?? tokens.access;
    if (access?.revoke && token) await revoke(access.revoke, { ...access.client, ...(tokens.secret ? { secret: tokens.secret } : {}) }, token, this.stopping.signal, this.fetch).catch(() => {});
  }

  async removeTool(name: string) {
    await Promise.all(this.list.filter((each) => each.name === name).map((each) => this.remove(each.id)));
  }

  /** What opens the tool now, renewed when it is about to end; null when the user must sign in again. `after`: the token just refused. */
  async tokenOf(id: string, after?: string): Promise<{ token: string | null } | null> {
    const each = this.find(id);
    if (!each) return null;
    if (each.open) return after === undefined ? { token: null } : null;
    const { access, refresh } = this.tokensOf(id);
    if (!each.access || !access) return null;
    const ending = each.access.expiresAt !== undefined && each.access.expiresAt - this.now() < RENEW_BEFORE_MS;
    if (access !== after && !(ending && refresh)) return { token: access };
    const token = await this.renewed(each, access);
    return token ? { token } : null;
  }

  /** One renewal at a time: a refresh token is often good once only. */
  private renewed(each: Stored, access: string): Promise<string | null> {
    const running = this.renewing.get(each.id);
    if (running) return running;
    const renewal = this.renew(each, access).finally(() => this.renewing.delete(each.id));
    this.renewing.set(each.id, renewal);
    return renewal;
  }

  private async renew(each: Stored, access: string): Promise<string | null> {
    const { refresh, secret } = this.tokensOf(each.id);
    if (!each.access || !refresh) { this.lost(each, access); return null; }
    // signed in again meanwhile: what this renewal brings is about the sign-in before
    const current = () => { const now = this.tokensOf(each.id).access; return now === access ? null : now ?? null; };
    try {
      const tokens = await renew(each.access, { ...each.access.client, ...(secret ? { secret } : {}) }, refresh, this.stopping.signal, this.fetch, this.now());
      if (!this.has(each.id)) return null;
      if (this.tokensOf(each.id).access !== access) return current();
      this.keep(each, each.access, tokens, secret);
      return tokens.access;
    } catch (error) {
      if (error instanceof SignInError && error.problem === 'refused') { this.lost(each, access); return current(); }
      // the service does not answer: the token at hand is still worth a try
      return access;
    }
  }

  /** The service refused `token` for good (null: it was given none); nothing happens when another took its place since. */
  lost(at: { id: string }, token: string | null, challenge?: string) {
    const each = this.find(at.id);
    if (!each || (this.tokensOf(each.id).access ?? null) !== token) return;
    if (each.open && challenge !== undefined) this.asking.set(each.id, challenge);
    this.deps.keys.drop(each.id);
    each.access = null;
    delete each.open;
    this.save();
    this.know(each, { status: 'signedOut' });
  }

  stop() { this.stopping.abort(); }

  private find(id: string) { return this.list.find((each) => each.id === id); }
  private signed(each: Stored) { return !!each.open || (!!each.access && !!this.tokensOf(each.id).access); }

  private tokensOf(id: string): { access?: string; refresh?: string; secret?: string } {
    const held = new Map(this.deps.keys.entries(id).map(({ name, value }) => [name, value]));
    return { access: held.get(ACCESS), refresh: held.get(REFRESH), secret: held.get(CLIENT) };
  }

  private keep(each: Stored, access: Omit<Access, 'expiresAt'>, tokens: Tokens, secret: string | undefined) {
    const kept = [{ name: ACCESS, value: tokens.access }, ...(tokens.refresh ? [{ name: REFRESH, value: tokens.refresh }] : []), ...(secret ? [{ name: CLIENT, value: secret }] : [])];
    if (this.deps.keys.set(each.id, kept).length !== kept.length) throw new SignInError('refused');
    if (!tokens.refresh) this.deps.keys.drop(each.id, REFRESH);
    const { client, token, revoke: end, resource } = access;
    each.access = { client: { id: client.id, auth: client.auth }, token, revoke: end, resource, ...(tokens.expiresAt ? { expiresAt: tokens.expiresAt } : {}) };
    delete each.open;
    this.save();
  }

  private async check(each: Stored) {
    try {
      this.know(each, await this.stands(each, this.stopping.signal));
    } catch {
      this.know(each, { status: 'failed' });
    }
  }

  private async stands(each: Stored, signal: AbortSignal): Promise<Omit<Known, 'at'>> {
    const held = await this.tokenOf(each.id);
    if (!held) return { status: 'signedOut' };
    const greeting = await greet(each.url, held.token, signal, this.fetch).catch(() => ({ is: 'failed' as const }));
    if (greeting.is !== 'signedOut') return { status: greeting.is === 'open' ? 'connected' : 'failed' };
    const again = await this.tokenOf(each.id, held.token ?? '');
    const second = again && again.token !== held.token ? await greet(each.url, again.token, signal, this.fetch).catch(() => null) : null;
    if (second?.is === 'open') return { status: 'connected' };
    if (second?.is === 'signedOut') this.lost(each, again?.token ?? null);
    return { status: this.signed(each) ? 'failed' : 'signedOut' };
  }

  private know(each: Stored, known: Omit<Known, 'at'>) {
    if (!this.has(each.id)) return;
    this.known.set(each.id, { ...known, at: this.now() });
    if (known.status === 'connected' && !each.label) void this.nameItself(each);
    this.deps.changed();
  }

  private async nameItself(each: Stored) {
    if (!this.deps.nameFor || this.named.has(each.id)) return;
    this.named.add(each.id);
    const label = await this.deps.nameFor({ id: each.id, tool: each.tool });
    if (label && !each.label && this.has(each.id)) this.name(each.id, label);
  }

  private forget(each: Stored) {
    const siblings = this.list.filter((other) => other.name === each.name);
    this.list = this.list.filter((other) => other.id !== each.id);
    for (const [mod, id] of [...this.mods]) if (id === each.id) this.mods.delete(mod);
    this.known.delete(each.id);
    this.deps.keys.drop(each.id);
    this.save();
    this.asking.delete(each.id);
    this.deps.removed({ connection: each.id, name: each.name, last: siblings.length === 1, first: siblings[0]?.id === each.id });
    this.deps.changed();
  }

  private save() { writeWhole(this.deps.file, `${JSON.stringify({ version: 1, connections: this.list, mods: Object.fromEntries(this.mods) }, null, 2)}\n`); }
}
