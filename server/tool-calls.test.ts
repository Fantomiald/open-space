import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { Connections } from './connections.ts';
import { asJson, asString, type Json } from './json.ts';
import { ToolCalls } from './tool-calls.ts';

/** A tool that counts its sessions and answers in events or in JSON; `token` is the one it takes. */
function tool(how: { events?: boolean; token?: string } = {}) {
  const seen: { method: string; session: string | null; auth: string | null }[] = [];
  const state = { sessions: 0, live: new Set<string>(), token: how.token ?? 'good', held: 'good' };
  const lost: string[] = [];
  const connections = {
    urlOf: (id: string) => (id === 'one' ? 'https://tool.example/mcp' : undefined),
    tokenOf: async (_id: string, after?: string) => { if (after !== undefined) state.held = 'renewed'; return { token: state.held }; },
    lost: ({ id }: { id: string }) => { lost.push(id); },
  } as unknown as Connections;
  const fetcher = async (_url: string | URL | Request, init?: RequestInit) => {
    const headers = new Headers(init?.headers), message = asJson(JSON.parse(String(init?.body))), method = asString(message.method), session = headers.get('mcp-session-id');
    seen.push({ method, session, auth: headers.get('authorization') });
    if (headers.get('authorization') !== `Bearer ${state.token}`) return new Response('{}', { status: 401 });
    if (method !== 'initialize' && !state.live.has(session ?? '')) return new Response('{}', { status: 404 });
    if (message.id === undefined) return new Response(null, { status: 202 });
    const params = asJson(message.params);
    const result: Json = method === 'initialize' ? { protocolVersion: '2025-06-18' }
      : method === 'tools/list' ? (params.cursor ? { tools: [{ name: 'b' }] } : { tools: [{ name: 'a' }], nextCursor: 'more' })
      : params.name === 'no' ? { isError: true, content: [{ type: 'text', text: 'not allowed' }] }
      : params.name === 'text' ? { content: [{ type: 'text', text: '{"in":"text"}' }] } : { structuredContent: { got: params.arguments } };
    const made = method === 'initialize' ? `s${++state.sessions}` : null;
    if (made) state.live.add(made);
    const answer = JSON.stringify({ jsonrpc: '2.0', id: message.id, result });
    return new Response(how.events ? `event: message\ndata: {"jsonrpc":"2.0","method":"notifications/progress"}\n\ndata: ${answer}\n\n` : answer, { headers: { 'content-type': how.events ? 'text/event-stream' : 'application/json', ...(made ? { 'mcp-session-id': made } : {}) } });
  };
  return { calls: new ToolCalls(connections, fetcher as typeof fetch), seen, state, lost };
}

describe('Open Space’s own calls to a tool', () => {
  for (const events of [false, true]) it(`opens one session for them all, answers read ${events ? 'from events' : 'as JSON'}`, async () => {
    const { calls, seen } = tool({ events });
    assert.deepEqual(await Promise.all([calls.call('one', 'x', { n: 1 }), calls.call('one', 'text', {})]), [{ got: { n: 1 } }, { in: 'text' }]);
    assert.deepEqual([...await calls.names('one')], ['a', 'b']);
    assert.equal(seen.filter((each) => each.method === 'initialize').length, 1);
  });

  it('opens another when the tool ended it', async () => {
    const { calls, state } = tool();
    await calls.call('one', 'x', {});
    state.live.clear();
    assert.deepEqual(await calls.call('one', 'x', { n: 2 }), { got: { n: 2 } });
    assert.equal(state.sessions, 2);
  });

  it('renews a refused token once, then says the connection is lost', async () => {
    const renewed = tool({ token: 'renewed' });
    assert.deepEqual(await renewed.calls.call('one', 'x', {}), { got: {} });
    assert.deepEqual(renewed.lost, []);
    const gone = tool({ token: 'none of these' });
    await assert.rejects(gone.calls.call('one', 'x', {}), { reason: 'signedOut' });
    assert.deepEqual(gone.lost, ['one']);
    gone.state.token = 'renewed';
    assert.deepEqual(await gone.calls.call('one', 'x', {}), { got: {} }, 'a failed opening is not kept');
  });

  it('gives the tool’s own words when it refuses', async () => {
    const { calls } = tool();
    await assert.rejects(calls.call('one', 'no', {}), { reason: 'refused', message: 'not allowed' });
    await assert.rejects(calls.call('two', 'x', {}), { reason: 'signedOut' });
  });
});
