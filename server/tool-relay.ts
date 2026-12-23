// What a session reaches a connected tool by (server/connections.ts): /relay/<session>/<connection>/<key>, given to every
// agent as an MCP server like any other. A request is passed on to the tool with the connection's token, the answer passed
// back as it comes (Streamable HTTP, events included). The agent sees neither the token nor the tool's sign-in: a refusal is
// told to it in words, or it would try to sign in by itself, to Open Space.
import { createHmac } from 'node:crypto';
import type { ServerResponse } from 'node:http';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import { st } from './i18n/index.ts';
import { asJson } from './json.ts';
import type { Connections } from './connections.ts';
import { reach } from './tool-reach.ts';
import type { Fetch } from './tool-sign-in.ts';

/** The largest request passed on (a file a tool takes, in base64). */
export const MAX_RELAYED_BODY = 16 * 1024 * 1024;
const METHODS = ['POST', 'GET', 'DELETE'];
const PASSED = ['accept', 'content-type', 'last-event-id'];
const RETURNED = ['content-type', 'cache-control', 'retry-after'];
/** what MCP answers in; anything else (a page) keeps its status and loses its body: this address is Open Space's own */
const ANSWERS = ['application/json', 'text/event-stream'];
const SAFE = { 'X-Content-Type-Options': 'nosniff', 'Content-Security-Policy': "sandbox; default-src 'none'" };
/** what a client reads as an error of the server's own (JSON-RPC) */
const SIGNED_OUT = -32001;

export const relayKey = (secret: string, sessionId: string, connection: string) => createHmac('sha256', secret).update(`tool:${sessionId}:${connection}`).digest('base64url');

export interface RelayedRequest { method: string; headers: Record<string, string | string[] | undefined>; body: string }

const isPassed = (name: string, fixed: readonly string[]) => fixed.includes(name) || name.startsWith('mcp-');

/** A refusal in words, as the answer to the call that met it. */
function refuse(res: ServerResponse, { method, body }: RelayedRequest, message: string) {
  if (method !== 'POST') { res.writeHead(method === 'GET' ? 405 : 200).end(); return; }
  let id: unknown;
  try { id = asJson(JSON.parse(body)).id; } catch { /* not a call */ }
  if (id === undefined) { res.writeHead(202).end(); return; }
  res.writeHead(200, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store' }).end(JSON.stringify({ jsonrpc: '2.0', id, error: { code: SIGNED_OUT, message } }));
}

export async function relay(connections: Connections, connection: string, request: RelayedRequest, res: ServerResponse, get: Fetch = fetch) {
  const url = connections.urlOf(connection), name = connections.nameOf(connection) ?? '';
  if (!url || !METHODS.includes(request.method)) { res.writeHead(url ? 405 : 404).end(); return; }
  const stop = new AbortController();
  res.once('close', () => stop.abort());
  const passed = Object.entries(request.headers).flatMap(([header, value]) => (typeof value === 'string' && isPassed(header, PASSED) ? [[header, value]] : []));
  const send = (token: string | null) => get(url, {
    method: request.method, headers: { ...Object.fromEntries(passed), ...(token ? { authorization: `Bearer ${token}` } : {}) },
    ...(request.method === 'POST' ? { body: request.body } : {}), redirect: 'manual', signal: stop.signal,
  });
  const answer = await reach(connections, connection, send);
  if (typeof answer === 'string') {
    if (!stop.signal.aborted) refuse(res, request, answer === 'signedOut' ? st.tools.signedOut(name) : st.tools.unreachable(name));
    return;
  }
  const readable = ANSWERS.includes((answer.headers.get('content-type') ?? '').split(';')[0].trim().toLowerCase());
  res.writeHead(answer.status, { ...Object.fromEntries([...answer.headers].filter(([header]) => isPassed(header, RETURNED) && (readable || header !== 'content-type'))), ...SAFE });
  if (!answer.body || !readable) { await answer.body?.cancel(); res.end(); return; }
  res.flushHeaders();
  await pipeline(Readable.fromWeb(answer.body as Parameters<typeof Readable.fromWeb>[0]), res).catch(() => {});
}
