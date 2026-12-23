// What the HTTP tests share: a request sent exactly as written (fetch sets its own Host and tidies the address up), the
// headers that decide what a browser does with an answer, and the keys a session is given.
import { once } from 'node:events';
import { existsSync, readFileSync } from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { type Page, type Server, until } from './harness.ts';

const WAIT_MS = 30_000;

export interface Answer { status: number; headers: http.IncomingHttpHeaders; body: Buffer; text: string }

export interface Asked {
  method?: string;
  headers?: http.OutgoingHttpHeaders;
  body?: string | Buffer;
}

/**
 * One request to 127.0.0.1. A Content-Length above 0 with no body sends the headers alone, as a refusal for a size said
 * too big must answer without reading; a WebSocket upgrade that is let in answers 101.
 */
export function ask(port: number, target: string, { method = 'GET', headers = {}, body }: Asked = {}): Promise<Answer> {
  return new Promise((resolve, reject) => {
    const request = http.request({ host: '127.0.0.1', port, path: target, method, headers, agent: false, signal: AbortSignal.timeout(WAIT_MS) });
    let answered = false;
    const done = (status: number, said: http.IncomingHttpHeaders, chunks: Buffer[]) => {
      const bytes = Buffer.concat(chunks);
      resolve({ status, headers: said, body: bytes, text: bytes.toString('utf8') });
      request.destroy();
    };
    request.on('response', (response) => {
      answered = true;
      const chunks: Buffer[] = [];
      response.on('data', (chunk: Buffer) => chunks.push(chunk));
      // a refusal may cut the connection right after its answer
      response.on('error', () => {});
      response.on('close', () => done(response.statusCode!, response.headers, chunks));
    });
    request.on('upgrade', (response, socket) => { socket.destroy(); done(response.statusCode!, response.headers, []); });
    request.on('error', (error) => { if (!answered) reject(new Error(`${method} ${target}: ${error.message}`)); });
    if (body !== undefined) request.end(body);
    else if (Number(headers['content-length']) > 0) request.flushHeaders();
    else request.end();
  });
}

/** A WebSocket upgrade asked by hand: 101 when let in. */
export const upgrade = (port: number, target: string, headers: http.OutgoingHttpHeaders) =>
  ask(port, target, { headers: { connection: 'Upgrade', upgrade: 'websocket', 'sec-websocket-version': '13', 'sec-websocket-key': 'dGhlIHNhbXBsZSBub25jZQ==', ...headers } });

/** Bytes as they are on the wire, and all that comes back before the server closes. */
export async function raw(port: number, bytes: string): Promise<string> {
  const socket = net.connect(port, '127.0.0.1');
  let heard = '';
  socket.on('data', (chunk) => { heard += chunk.toString(); });
  // a reset is an answer too: 'close' follows
  socket.on('error', () => {});
  socket.write(bytes);
  await once(socket, 'close', { signal: AbortSignal.timeout(WAIT_MS) });
  return heard;
}

const DECIDING = ['content-type', 'cache-control', 'content-security-policy', 'content-disposition', 'referrer-policy', 'x-content-type-options', 'x-frame-options', 'accept-ranges', 'content-range', 'allow', 'location', 'set-cookie'];

/** The status and every header that decides what a browser does with the answer: one more or one less shows. */
export function head({ status, headers }: Answer) {
  return { status, ...Object.fromEntries(DECIDING.flatMap((name) => (headers[name] === undefined ? [] : [[name, headers[name]]]))) };
}

/** A stand-in that also writes down what it was given (see spy-claude.ts): CLAUDE_BIN for a test that needs a session's keys. */
export const SPY = path.join(import.meta.dirname, 'spy-claude.ts');

/** A session that has taken one message. */
export async function session(server: Server, page: Page) {
  const from = page.send({ t: 'create', options: { cwd: server.work, name: 'Alpha' } });
  const { id } = (await page.wait('session', { session: { name: 'Alpha' } }, from)).session;
  const sent = page.send({ t: 'send', sessionId: id, text: 'hello' });
  await page.wait('ev', { sessionId: id, ev: { k: 'end' } }, sent);
  return id;
}

/** The addresses, keys included, that the session's Claude Code was started with. The server must run SPY. */
export async function keysOf(server: Server) {
  const file = path.join(server.work, '.claude-got.json');
  const got = await until('the stand-in to say what it got', 10, () => (existsSync(file) ? (JSON.parse(readFileSync(file, 'utf8')) as { args: string[]; env: Record<string, string> }) : undefined));
  const mcp = /http:\/\/127\.0\.0\.1:\d+(\/mcp\/[\w-]+\/[\w-]+)/.exec(got.args.join(' '))?.[1];
  const secrets = got.env.OPEN_SPACE_SECRETS;
  if (!mcp || !secrets) throw new Error(`the session was not given its addresses: mcp ${mcp}, secrets ${secrets}`);
  return { mcp, secrets: new URL(secrets).pathname };
}
