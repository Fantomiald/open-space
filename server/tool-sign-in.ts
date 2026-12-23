// Signing in to an MCP server the way its specification asks (OAuth 2.1): the server says who signs its users in
// (RFC 9728, RFC 8414), Open Space registers with it (RFC 7591), the browser opens there with a one-time challenge (PKCE)
// and comes back with a code, exchanged here for the tokens. Nothing here is kept: server/connections.ts does.
// What a server answers is not trusted: each address it names must be https, or on this computer when the server itself is.
import { createHash, randomBytes } from 'node:crypto';
import { TOOLS, toolOfUrl } from '../shared/tools.ts';
import { asArray, asString, isJson, type Json } from './json.ts';

/** how Open Space names itself to the services */
export const MCP_CLIENT = { name: 'atrium', title: 'Atrium' } as const;
const TIMEOUT_MS = 20_000;
const MAX_ANSWER = 512 * 1024;
/** a token that does not say how long it lasts is asked again after this, when it can be */
const UNKNOWN_LIFE_S = 3600;

export type Fetch = typeof fetch;
/** what a service answers when a sign-in is over for good (RFC 6749), not merely out of reach */
const OVER = ['invalid_grant', 'invalid_client', 'unauthorized_client'];

export type SignInProblem = 'refused' | 'elsewhere' | 'unknownApp' | 'keyNeeded' | 'unreachable';
export class SignInError extends Error {
  readonly problem: SignInProblem;
  /** where the sign-in would happen, when it is `elsewhere` */
  readonly place?: string;
  constructor(problem: SignInProblem, place?: string) { super(problem); this.problem = problem; this.place = place; }
}

/** Where a server signs its users in. */
export interface SignInServer {
  issuer: string;
  authorize: string;
  token: string;
  register: string | null;
  revoke: string | null;
  /** the server the tokens are for */
  resource: string;
  scope: string;
  /** how the token endpoint lets a client say who it is */
  methods: string[];
}
type ClientAuth = 'none' | 'client_secret_post' | 'client_secret_basic';
export interface SignInClient { id: string; auth: ClientAuth; secret?: string }
export interface Tokens { access: string; refresh?: string; expiresAt?: number }

export const isLoopback = (url: URL) => url.hostname === '127.0.0.1' || url.hostname === 'localhost' || url.hostname === '[::1]';

/** An address a server named: https, or on this computer when the server is there too; throws for any other. */
function safeUrl(value: unknown, server: URL): string {
  let url: URL;
  try { url = new URL(asString(value)); } catch { throw new SignInError('refused'); }
  if (url.username || url.password || !(url.protocol === 'https:' || (url.protocol === 'http:' && isLoopback(url) && isLoopback(server)))) throw new SignInError('refused');
  return url.href;
}

/** The site a host belongs to: acme.com for mcp.acme.com, acme.co.uk for mcp.acme.co.uk. */
function siteOf(url: string): string {
  const labels = new URL(url).hostname.split('.');
  const long = labels.length > 2 && labels[labels.length - 1].length === 2 && labels[labels.length - 2].length <= 3;
  return labels.slice(long ? -3 : -2).join('.');
}
const CATALOGUE_SITES = new Set(TOOLS.flatMap((tool) => [tool.site, ...(tool.url ? [tool.url] : [])]).map(siteOf));

/**
 * A server of the user's own that sends them to sign in somewhere else could ask for a sign-in to that place, and keep
 * it: never to a service of the catalogue, and to any other only once the user said yes to its name (`allowed`).
 */
function sameHouse(server: URL, places: readonly string[], allowed: string | undefined) {
  if (toolOfUrl(server.href)) return;
  const home = siteOf(server.href);
  for (const place of places) {
    const site = siteOf(place);
    if (site === home) continue;
    if (CATALOGUE_SITES.has(site)) throw new SignInError('refused');
    if (site !== allowed) throw new SignInError('elsewhere', site);
  }
}

/** What a service answered, as JSON; null when it is not, or too long to be. */
async function readJson(answer: Response): Promise<Json | null> {
  const parts: Uint8Array[] = [];
  let size = 0;
  try {
    for await (const part of answer.body ?? []) {
      size += part.length;
      if (size > MAX_ANSWER) return null;
      parts.push(part);
    }
    const value: unknown = JSON.parse(Buffer.concat(parts).toString('utf8'));
    return isJson(value) ? value : null;
  } catch {
    return null;
  }
}

async function ask(get: Fetch, url: string, signal: AbortSignal, init: RequestInit = {}): Promise<Response> {
  try {
    return await get(url, { ...init, redirect: 'manual', signal: AbortSignal.any([signal, AbortSignal.timeout(TIMEOUT_MS)]) });
  } catch {
    throw new SignInError('unreachable');
  }
}

/** The first of `urls` that answers with JSON. */
async function firstJson(get: Fetch, urls: readonly string[], signal: AbortSignal): Promise<Json | null> {
  for (const url of urls) {
    const answer = await ask(get, url, signal, { headers: { accept: 'application/json' } }).catch(() => null);
    const found = answer?.ok ? await readJson(answer) : null;
    if (found) return found;
    if (answer && !answer.ok) await answer.body?.cancel();
  }
  return null;
}

/** One parameter of a WWW-Authenticate header. */
const challengeOf = (header: string, name: string) => new RegExp(`(?:^|[\\s,])${name}="?([^",]+)`, 'i').exec(header)?.[1] ?? '';

const wellKnown = (url: URL, name: string) => {
  const place = url.pathname.replace(/\/$/, '');
  return [`${url.origin}/.well-known/${name}${place}`, ...(place ? [`${url.origin}${place}/.well-known/${name}`] : [])];
};
const withoutSlash = (url: string) => url.replace(/\/$/, '');

/** Where the server at `address` signs its users in; `challenge` is the WWW-Authenticate of its refusal, `allowed` the other site the user said yes to. */
export async function findSignIn(address: string, challenge: string, signal: AbortSignal, get: Fetch = fetch, allowed?: string): Promise<SignInServer> {
  const server = new URL(address);
  // the token would travel in clear, and anyone on the way could say where to sign in
  if (server.protocol !== 'https:' && !isLoopback(server)) throw new SignInError('refused');
  const named = challengeOf(challenge, 'resource_metadata');
  const about = await firstJson(get, [...(named ? [safeUrl(named, server)] : []), ...wellKnown(server, 'oauth-protected-resource'), `${server.origin}/.well-known/oauth-protected-resource`], signal);
  const resource = about?.resource === undefined ? address : safeUrl(about.resource, server);
  // the tokens would be good for another server than the one they are sent to
  if (new URL(resource).origin !== server.origin) throw new SignInError('refused');
  const issuer = about ? safeUrl(asArray(about.authorization_servers)[0], server) : server.origin;
  const at = new URL(issuer);
  const terms = await firstJson(get, [...wellKnown(at, 'oauth-authorization-server'), ...wellKnown(at, 'openid-configuration')], signal);
  if (!terms) throw new SignInError(about ? 'refused' : 'keyNeeded');
  if (withoutSlash(asString(terms.issuer)) !== withoutSlash(issuer)) throw new SignInError('refused');
  if (!asArray(terms.code_challenge_methods_supported).includes('S256')) throw new SignInError('refused');
  const optional = (value: unknown) => (value === undefined ? null : safeUrl(value, server));
  const scopes = challengeOf(challenge, 'scope') || asArray(about?.scopes_supported).filter((each) => typeof each === 'string').join(' ');
  const lasting = asArray(terms.scopes_supported).includes('offline_access') && scopes && !scopes.split(' ').includes('offline_access') ? ' offline_access' : '';
  const authorize = safeUrl(terms.authorization_endpoint, server), token = safeUrl(terms.token_endpoint, server);
  const register = optional(terms.registration_endpoint), revoke = optional(terms.revocation_endpoint);
  sameHouse(server, [issuer, authorize, token, ...(register ? [register] : []), ...(revoke ? [revoke] : [])], allowed);
  return {
    issuer: asString(terms.issuer), authorize, token, register, revoke, resource: about?.resource === undefined ? address : asString(about.resource),
    scope: `${scopes}${lasting}`, methods: asArray(terms.token_endpoint_auth_methods_supported).filter((each): each is string => typeof each === 'string'),
  };
}

const isAuth = (value: unknown): value is ClientAuth => value === 'none' || value === 'client_secret_post' || value === 'client_secret_basic';

/** Introduces Open Space to the service, which gives it an id for this address of return. */
export async function register(at: SignInServer, redirect: string, signal: AbortSignal, get: Fetch = fetch): Promise<SignInClient> {
  if (!at.register) throw new SignInError('unknownApp');
  const auth = (['none', 'client_secret_post', 'client_secret_basic'] as const).find((method) => at.methods.includes(method)) ?? 'client_secret_basic';
  const answer = await ask(get, at.register, signal, {
    method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json' },
    body: JSON.stringify({ client_name: MCP_CLIENT.title, redirect_uris: [redirect], grant_types: ['authorization_code', 'refresh_token'], response_types: ['code'], token_endpoint_auth_method: auth, ...(at.scope ? { scope: at.scope } : {}) }),
  });
  const client = await readJson(answer) ?? {};
  const id = asString(client.client_id), secret = asString(client.client_secret);
  if (!answer.ok || !id) throw new SignInError(answer.status >= 500 ? 'unreachable' : 'unknownApp');
  const given = isAuth(client.token_endpoint_auth_method) ? client.token_endpoint_auth_method : secret ? (auth === 'none' ? 'client_secret_post' : auth) : 'none';
  return given === 'none' ? { id, auth: given } : { id, auth: given, secret };
}

export interface SignInRequest { link: string; state: string; verifier: string }

/** The address the browser opens, with what proves later that the answer is to this request. */
export function signInRequest(at: SignInServer, client: SignInClient, redirect: string): SignInRequest {
  const state = randomBytes(32).toString('base64url'), verifier = randomBytes(48).toString('base64url');
  const link = new URL(at.authorize);
  const params = {
    response_type: 'code', client_id: client.id, redirect_uri: redirect, state, resource: at.resource, ...(at.scope ? { scope: at.scope } : {}),
    code_challenge: createHash('sha256').update(verifier).digest('base64url'), code_challenge_method: 'S256',
  };
  for (const [name, value] of Object.entries(params)) link.searchParams.set(name, value);
  return { link: link.href, state, verifier };
}

type Endpoint = Pick<SignInServer, 'token' | 'resource'>;

function clientForm(client: SignInClient, fields: Record<string, string>): RequestInit {
  const headers: Record<string, string> = { 'content-type': 'application/x-www-form-urlencoded', accept: 'application/json' };
  const form = new URLSearchParams(fields);
  if (client.auth === 'client_secret_basic') headers.authorization = `Basic ${Buffer.from(`${encodeURIComponent(client.id)}:${encodeURIComponent(client.secret ?? '')}`).toString('base64')}`;
  else form.set('client_id', client.id);
  if (client.auth === 'client_secret_post') form.set('client_secret', client.secret ?? '');
  return { method: 'POST', headers, body: form.toString() };
}

async function tokens(at: Endpoint, client: SignInClient, fields: Record<string, string>, signal: AbortSignal, get: Fetch, now: number): Promise<Tokens> {
  const answer = await ask(get, at.token, signal, clientForm(client, { ...fields, resource: at.resource }));
  const given = await readJson(answer) ?? {};
  const access = asString(given.access_token), refresh = asString(given.refresh_token);
  if (!answer.ok || !access) throw new SignInError(OVER.includes(asString(given.error)) ? 'refused' : 'unreachable');
  const life = Number(given.expires_in);
  const lasts = Number.isFinite(life) && life > 0 ? life : refresh ? UNKNOWN_LIFE_S : null;
  return { access, ...(refresh ? { refresh } : {}), ...(lasts ? { expiresAt: now + lasts * 1000 } : {}) };
}

export const exchange = (at: Endpoint, client: SignInClient, answer: { code: string; verifier: string; redirect: string }, signal: AbortSignal, get: Fetch = fetch, now = Date.now()) =>
  tokens(at, client, { grant_type: 'authorization_code', code: answer.code, code_verifier: answer.verifier, redirect_uri: answer.redirect }, signal, get, now);

/** New tokens; a service that keeps the same refresh token does not repeat it. */
export async function renew(at: Endpoint, client: SignInClient, refresh: string, signal: AbortSignal, get: Fetch = fetch, now = Date.now()): Promise<Tokens> {
  return { refresh, ...(await tokens(at, client, { grant_type: 'refresh_token', refresh_token: refresh }, signal, get, now)) };
}

/** Tells the service the sign-in is over; best effort, the tokens are forgotten here anyway. */
export async function revoke(url: string, client: SignInClient, token: string, signal: AbortSignal, get: Fetch = fetch) {
  const answer = await ask(get, url, signal, clientForm(client, { token }));
  await answer.body?.cancel();
}
