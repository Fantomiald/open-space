// A session on an agent the user added, spoken to over ACP, and a session handed from Claude to it and back.
import assert from 'node:assert/strict';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { OfficeEvent, SessionOptions } from '../shared/protocol.ts';
import { type Page, type Server, start, until } from './harness.ts';

const LIMIT = { timeout: 90_000 };
const AGENT = 'acp-own-fake';
const FAKE_AGENT = path.join(import.meta.dirname, '..', 'server', 'fixtures', 'fake-acp-agent.mjs');
const state = (name: string) => ({ k: 'state', state: name });

/** A server with the fake ACP agent added in the settings, as a page adds one. */
async function added(t: TestContext) {
  const server = await start(t);
  const page = await server.connect();
  const command = `"${process.execPath}" "${FAKE_AGENT}"`;
  const from = page.send({ t: 'preferences', preferences: { agents: [{ id: AGENT, name: 'Fake', command, on: true, model: '' }] } });
  await page.wait('workerStatus', { workers: { [AGENT]: 'ready' } }, from);
  return { server, page };
}

async function create(server: Server, page: Page, options: Partial<SessionOptions> = {}) {
  const from = page.send({ t: 'create', options: { cwd: server.work, name: 'Alpha', ...options } });
  return (await page.wait('session', { session: { name: 'Alpha' } }, from)).session;
}

/** A session on the added agent, which asks before it acts. */
async function onAgent(t: TestContext) {
  const { server, page } = await added(t);
  const session = await create(server, page, { provider: AGENT, permissionMode: 'manual' });
  return { server, page, session, id: session.id };
}

const eventsSince = (page: Page, sessionId: string, from: number) => page.messages.slice(from).flatMap((message) => (message.t === 'ev' && message.sessionId === sessionId ? [message.ev] : []));

/** The events heard since `from`, once the session waits again. */
async function turnSince(page: Page, sessionId: string, from: number) {
  await page.wait('ev', { sessionId, ev: state('wait') }, from);
  return eventsSince(page, sessionId, from);
}

const turn = (page: Page, sessionId: string, text: string) => turnSince(page, sessionId, page.send({ t: 'send', sessionId, text }));

/** A turn sent right after a switch: the server may still be closing what the session leaves, and says to try again. */
async function turnOnceTaken(page: Page, sessionId: string, text: string) {
  const from = await until('the message to be taken', 20, async () => {
    const at = page.send({ t: 'send', sessionId, text });
    const answer = await until('an answer to the message', 20, () => page.messages.slice(at).find((message) => message.t === 'toast' || (message.t === 'ev' && message.sessionId === sessionId && message.ev.k === 'start')));
    return answer.t === 'ev' && at;
  });
  return turnSince(page, sessionId, from);
}

/** The card a message brings up. */
async function card(page: Page, sessionId: string, text: string) {
  const from = page.send({ t: 'send', sessionId, text });
  const { ev } = await page.wait('ev', { sessionId, ev: { k: 'ask' } }, from);
  await page.wait('ev', { sessionId, ev: state('perm') }, from);
  return ev as Extract<OfficeEvent, { k: 'ask' }>;
}

const said = (events: OfficeEvent[]) => events.flatMap((ev) => (ev.k === 'say' ? [ev.text] : []));

/** What a page that connects now is told of a session. */
async function listed(server: Server, sessionId: string) {
  const page = await server.connect();
  const { sessions } = await page.wait('hello');
  return sessions.find((session) => session.id === sessionId)!;
}

test('a session on an added agent takes a message and tells the turn', LIMIT, async (t) => {
  const { server, page, session, id } = await onAgent(t);
  assert.deepEqual([session.provider, session.state, session.permissionMode], [AGENT, 'wait', 'manual']);
  const events = await turn(page, id, 'hello');
  assert.deepEqual(events.map((ev) => ev.k), ['start', 'state', 'state', 'init', 'think', 'say', 'end', 'state']);
  const say = events.find((ev) => ev.k === 'say')!;
  assert.deepEqual([say.who, say.text, say.provider], ['chef', 'fake-small did nothing.', AGENT]);
  const kept = await listed(server, id);
  assert.deepEqual([kept.provider, kept.turns], [AGENT, 1]);
});

for (const { decision, allow, answer } of [
  { decision: 'allow', allow: true, answer: 'fake-small ran echo hello.' },
  { decision: 'deny', allow: false, answer: 'fake-small was refused the command.' },
] as const) {
  test(`a permission card of the added agent answered "${decision}" reaches it so`, LIMIT, async (t) => {
    const { page, id } = await onAgent(t);
    const asked = await card(page, id, 'run');
    assert.deepEqual([asked.who, asked.tool, asked.detail], ['chef', 'Bash', 'echo hello']);
    const after = await turnSince(page, id, page.send({ t: 'answer', sessionId: id, requestId: asked.requestId, decision }));
    assert.deepEqual(after.flatMap((ev) => (ev.k === 'ask_done' ? [ev.allow] : [])), [allow]);
    assert.deepEqual(after.flatMap((ev) => (ev.k === 'act_done' ? [ev.ok] : [])), [allow]);
    assert.deepEqual(said(after), [answer]);
  });
}

test('a question of the added agent is answered', LIMIT, async (t) => {
  const { page, id } = await onAgent(t);
  const asked = await card(page, id, 'ask');
  const [question] = asked.questions!;
  assert.deepEqual(question.options.map((option) => option.label), ['red', 'blue']);
  const from = page.send({ t: 'reply', sessionId: id, requestId: asked.requestId, answers: { [question.question]: 'blue' } });
  assert.deepEqual(said(await turnSince(page, id, from)), ['fake-small heard blue.']);
});

test('a restarted server goes on with the same conversation of the added agent', LIMIT, async (t) => {
  const { server, page, id } = await onAgent(t);
  await turn(page, id, 'hello');
  const before = await listed(server, id);
  const conversation = before.providerConversations?.[AGENT];
  assert.ok(conversation?.startsWith('fake-'), `no conversation kept: ${conversation}`);
  await server.restart();
  const after = await server.connect();
  assert.deepEqual(said(await turn(after, id, 'back')), ['fake-small did nothing.']);
  assert.equal((await listed(server, id)).providerConversations?.[AGENT], conversation);
});

test('a session handed from Claude to the added agent, and back, takes its thread with it', LIMIT, async (t) => {
  const { server, page } = await added(t);
  const { id } = await create(server, page);
  await turn(page, id, 'the plan is settled');

  let from = page.send({ t: 'switchProvider', sessionId: id, to: AGENT });
  await page.wait('session', { session: { id, provider: AGENT } }, from);
  // the fake agent plans when it reads "plan": only the thread handed over holds that word
  const there = await turnOnceTaken(page, id, 'hello');
  assert.deepEqual(said(there), ['fake-small planned.']);
  assert.deepEqual(there.flatMap((ev) => (ev.k === 'start' ? [ev.text] : [])), ['hello'], 'the thread shows the message, not the handover');

  from = page.send({ t: 'switchProvider', sessionId: id, to: 'claude' });
  await page.wait('session', { session: { id } }, from);
  const [heard] = said(await turnOnceTaken(page, id, 'again'));
  assert.match(heard, /^resumed conversation, you said: /);
  assert.match(heard, /hello[\s\S]*fake-small planned\.[\s\S]*again$/);
  assert.equal((await listed(server, id)).provider, undefined);
});
