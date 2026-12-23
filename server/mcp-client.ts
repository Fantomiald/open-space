// A first word to an MCP server (Streamable HTTP), only to know how it stands: whether it answers, and whether it wants a sign-in.
import { MCP_CLIENT, SignInError, type Fetch } from './tool-sign-in.ts';

const TIMEOUT_MS = 20_000;
/** the version of MCP Open Space speaks */
export const PROTOCOL = '2025-06-18';

/** `challenge`: the WWW-Authenticate of a server that wants a sign-in. */
export type Greeting = { is: 'open' } | { is: 'signedOut'; challenge: string } | { is: 'failed' };

export async function greet(url: string, token: string | null, signal: AbortSignal, get: Fetch = fetch): Promise<Greeting> {
  const headers = { 'content-type': 'application/json', accept: 'application/json, text/event-stream', ...(token ? { authorization: `Bearer ${token}` } : {}) };
  const until = AbortSignal.any([signal, AbortSignal.timeout(TIMEOUT_MS)]);
  const hello = { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: PROTOCOL, capabilities: {}, clientInfo: { name: MCP_CLIENT.name, version: '1' } } };
  const say = () => get(url, { method: 'POST', headers, body: JSON.stringify(hello), redirect: 'manual', signal: until });
  // a connection cut at its start says nothing of the server: the same word once more, which changes nothing there
  const answer = await say().catch(say).catch(() => { throw new SignInError('unreachable'); });
  await answer.body?.cancel();
  if (answer.status === 401) return { is: 'signedOut', challenge: answer.headers.get('www-authenticate') ?? '' };
  if (!answer.ok) return { is: 'failed' };
  // the server opened a session for this one word: it is told it is over
  const session = answer.headers.get('mcp-session-id');
  if (session) void get(url, { method: 'DELETE', headers: { ...headers, 'mcp-session-id': session }, redirect: 'manual', signal: until }).then((end) => end.body?.cancel(), () => {});
  return { is: 'open' };
}
