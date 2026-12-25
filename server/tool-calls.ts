// Open Space's own calls to a connected tool (server/connections.ts), as an MCP client (Streamable HTTP): what the mods show
// of it goes through here (server/mod-services.ts), with the connection the user already made, so no key is pasted.
// A session with the tool is opened at the first call and kept for the next ones; the tool ending it opens another.
import type { Connections } from './connections.ts';
import { asArray, asJson, asString, isJson, type Json } from './json.ts';
import { PROTOCOL } from './mcp-client.ts';
import { reach } from './tool-reach.ts';
import { MCP_CLIENT, type Fetch } from './tool-sign-in.ts';

const TIMEOUT_MS = 30_000;
const MAX_ANSWER = 8 * 1024 * 1024;
const MAX_PAGES = 10;

/** `refused`: the tool answered no, `message` in its words. */
export class ToolCallError extends Error {
  readonly reason: 'signedOut' | 'unreachable' | 'refused';
  constructor(reason: 'signedOut' | 'unreachable' | 'refused', message = '') {
    super(message);
    this.reason = reason;
  }
}

interface Session { id: string | null; protocol: string; names: ReadonlySet<string>; inputs: ReadonlyMap<string, ReadonlySet<string>> }

export class ToolCalls {
  private readonly connections: Connections;
  private readonly fetch: Fetch;
  private readonly sessions = new Map<string, Promise<Session>>();
  private count = 0;

  constructor(connections: Connections, get: Fetch = fetch) {
    this.connections = connections;
    this.fetch = get;
  }

  /** The names of what the tool lets this connection do. */
  async names(connection: string) { return (await this.session(connection)).names; }

  /** Whether the tool's `name` takes this argument: what a service adds to its tools is used only once it is there. */
  async takes(connection: string, name: string, argument: string) { return (await this.session(connection)).inputs.get(name)?.has(argument) ?? false; }

  /** What the tool's `name` gives, as JSON. */
  async call(connection: string, name: string, args: Json, prose = false): Promise<Json> {
    const ask = async (session: Session) => this.ask(connection, 'tools/call', { name, arguments: args }, session);
    const opened = this.session(connection);
    const session = await opened;
    let result = await ask(session);
    if (result === 'ended') {
      if (this.sessions.get(connection) === opened) this.sessions.delete(connection);
      result = await ask(await this.session(connection));
    }
    if (result === 'ended') throw new ToolCallError('unreachable');
    const text = asArray(result.content).filter(isJson).filter((part) => part.type === 'text').map((part) => asString(part.text)).join('\n');
    if (result.isError === true) throw new ToolCallError('refused', text);
    if (isJson(result.structuredContent)) return result.structuredContent;
    try {
      const said: unknown = JSON.parse(text);
      return Array.isArray(said) ? { items: said } : asJson(said);
    } catch { if (prose) return {}; throw new ToolCallError('refused'); }
  }

  /** The user signed in again, or signed out: what the tool allows may have changed. */
  forget(connection: string) { this.sessions.delete(connection); }

  private session(connection: string): Promise<Session> {
    const known = this.sessions.get(connection);
    if (known) return known;
    const opening = this.open(connection);
    this.sessions.set(connection, opening);
    opening.catch(() => { if (this.sessions.get(connection) === opening) this.sessions.delete(connection); });
    return opening;
  }

  private async open(connection: string): Promise<Session> {
    const session: Session = { id: null, protocol: PROTOCOL, names: new Set(), inputs: new Map() };
    const hello = await this.ask(connection, 'initialize', { protocolVersion: PROTOCOL, capabilities: {}, clientInfo: { name: MCP_CLIENT.name, version: '1' } }, session);
    if (hello === 'ended') throw new ToolCallError('unreachable');
    session.protocol = asString(hello.protocolVersion) || PROTOCOL;
    await this.post(connection, { jsonrpc: '2.0', method: 'notifications/initialized' }, session).then((answer) => answer.body?.cancel());
    const names = new Set<string>(), inputs = new Map<string, ReadonlySet<string>>();
    let cursor = '';
    for (let page = 0; page < MAX_PAGES; page++) {
      const found = await this.ask(connection, 'tools/list', cursor ? { cursor } : {}, session);
      if (found === 'ended') throw new ToolCallError('unreachable');
      for (const tool of asArray(found.tools)) if (isJson(tool)) {
        names.add(asString(tool.name));
        inputs.set(asString(tool.name), new Set(Object.keys(asJson(asJson(tool.inputSchema).properties))));
      }
      cursor = asString(found.nextCursor);
      if (!cursor) break;
    }
    return { ...session, names, inputs };
  }

  private async post(connection: string, message: Json, session: Session): Promise<Response> {
    const url = this.connections.urlOf(connection);
    if (!url) throw new ToolCallError('signedOut');
    const answer = await reach(this.connections, connection, (token) => this.fetch(url, {
      method: 'POST', redirect: 'manual', signal: AbortSignal.timeout(TIMEOUT_MS), body: JSON.stringify(message),
      headers: {
        'content-type': 'application/json', accept: 'application/json, text/event-stream', ...(token ? { authorization: `Bearer ${token}` } : {}),
        ...(message.method === 'initialize' ? {} : { 'mcp-protocol-version': session.protocol }), ...(session.id ? { 'mcp-session-id': session.id } : {}),
      },
    }));
    if (typeof answer === 'string') throw new ToolCallError(answer);
    return answer;
  }

  /** The result of one request; `ended`: the tool no longer knows the session. */
  private async ask(connection: string, method: string, params: Json, session: Session): Promise<Json | 'ended'> {
    const id = ++this.count;
    const answer = await this.post(connection, { jsonrpc: '2.0', id, method, params }, session);
    if (answer.status === 404 && session.id) { await answer.body?.cancel(); return 'ended'; }
    if (!answer.ok) { await answer.body?.cancel(); throw new ToolCallError('unreachable'); }
    if (method === 'initialize') session.id = answer.headers.get('mcp-session-id');
    const reply = await replyTo(id, answer).catch(() => null);
    if (!reply) throw new ToolCallError('unreachable');
    if (isJson(reply.error)) throw new ToolCallError('refused', asString(reply.error.message));
    return asJson(reply.result);
  }
}

/** The answer to the request `id`: the body itself, or one of its events. */
async function replyTo(id: number, answer: Response): Promise<Json | null> {
  const events = (answer.headers.get('content-type') ?? '').toLowerCase().startsWith('text/event-stream');
  const reader = answer.body?.getReader();
  if (!reader) return null;
  const decoder = new TextDecoder();
  let held = '', size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (value) { size += value.byteLength; held += decoder.decode(value, { stream: true }); }
      if (size > MAX_ANSWER) return null;
      if (events) {
        const blocks = (done ? `${held}\n\n` : held).split(/\r?\n\r?\n/);
        held = blocks.pop() ?? '';
        for (const block of blocks) {
          const found = parsed(block.split(/\r?\n/).filter((line) => line.startsWith('data:')).map((line) => line.slice(5).trimStart()).join('\n'));
          if (found?.id === id) return found;
        }
      }
      if (done) return events ? null : parsed(held);
    }
  } finally { await reader.cancel().catch(() => {}); }
}

function parsed(text: string): Json | null {
  try { return asJson(JSON.parse(text)); } catch { return null; }
}
