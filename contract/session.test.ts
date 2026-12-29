// The life of a session, as a page sees it: what it sends, and every event the server says back, in order.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { OfficeEvent } from '../shared/protocol.ts';
import { type Page, type Server, start, until } from './harness.ts';

const LIMIT = { timeout: 90_000 };
const INIT = { k: 'init', model: 'claude-haiku-5-5' };
const state = (name: string) => ({ k: 'state', state: name });
const start_ = (text: string) => ({ k: 'start', text });
const say = (text: string) => ({ k: 'say', who: 'chef', text });
const ended = (text: string) => ({ k: 'end', ok: true, text, ms: '<ms>' });

async function create(server: Server, page: Page) {
  const from = page.send({ t: 'create', options: { cwd: server.work, name: 'Alpha' } });
  return (await page.wait('session', { session: { name: 'Alpha' } }, from)).session;
}

async function opened(t: TestContext) {
  const server = await start(t);
  const page = await server.connect();
  const session = await create(server, page);
  return { server, page, session, id: session.id };
}

/** The events of a session heard since `from`, once one of them is `last`. */
async function events(server: Server, page: Page, sessionId: string, from: number, last: object) {
  await page.wait('ev', { sessionId, ev: last }, from);
  return server.stable(page.messages.slice(from).flatMap((message) => (message.t === 'ev' && message.sessionId === sessionId ? [message.ev] : [])));
}

/** Sends a message and gives the events of the turn, up to the session waiting again. */
function turn(server: Server, page: Page, sessionId: string, text: string) {
  return events(server, page, sessionId, page.send({ t: 'send', sessionId, text }), state('wait'));
}

/** The card a message brings up. */
async function card(page: Page, sessionId: string, text: string) {
  const from = page.send({ t: 'send', sessionId, text });
  const { ev } = await page.wait('ev', { sessionId, ev: { k: 'ask' } }, from);
  await page.wait('ev', { sessionId, ev: state('perm') }, from);
  return ev as Extract<OfficeEvent, { k: 'ask' }>;
}

const said = (list: unknown) => (list as OfficeEvent[]).flatMap((ev) => (ev.k === 'say' ? [ev.text] : []));

const alive = (pid: number) => {
  try { process.kill(pid, 0); return true; } catch { return false; }
};

test('a new page is told what the server has', LIMIT, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const hello = await page.wait('hello');
  assert.equal(page.messages[0], hello, 'hello comes first');
  assert.deepEqual(server.stable({ roots: hello.roots, sessions: hello.sessions, onboarded: hello.onboarded, rootsLocked: hello.rootsLocked, found: hello.claude.found, version: hello.claude.version }),
    { roots: ['<root>/work'], sessions: [], onboarded: true, rootsLocked: true, found: true, version: '2.1.337' });
});

test('a message sent again after a lost connection is said taken and goes once', LIMIT, async (t) => {
  const { server, page, id } = await opened(t);
  const { boot } = await page.wait('hello');
  const message = { t: 'send' as const, sessionId: id, text: 'hello', mid: '00000000-0000-4000-8000-000000000001' };
  await page.wait('took', { mid: message.mid }, page.send(message));
  await page.wait('ev', { sessionId: id, ev: state('wait') }, page.messages.findIndex((each) => each.t === 'took'));
  page.close();
  const back = await server.connect();
  assert.equal((await back.wait('hello')).boot, boot, 'the same run of the server');
  await back.wait('took', { mid: message.mid }, back.send(message));
  back.send({ t: 'log', sessionId: id, after: 0 });
  const { events: log } = await back.wait('log', { sessionId: id });
  assert.equal(log.filter(({ ev }) => ev.k === 'start').length, 1);
});

test('a session is made, takes a message and tells the turn', LIMIT, async (t) => {
  const { server, page, session, id } = await opened(t);
  assert.deepEqual(server.stable({ cwd: session.cwd, state: session.state, turns: session.turns, resumable: session.resumable, permissionMode: session.permissionMode }),
    { cwd: '<root>/work/app', state: 'wait', turns: 0, resumable: false, permissionMode: 'auto' });
  const answer = 'new conversation, you said: hello';
  assert.deepEqual(await turn(server, page, id, 'hello'), [start_('hello'), state('starting'), state('work'), INIT, say(answer), ended(answer), state('wait')]);
  const after = await page.wait('session', { session: { id, turns: 1 } });
  assert.equal(after.session.resumable, true);
});

test('a message still being written is streamed, and an interrupt ends the turn', LIMIT, async (t) => {
  const { server, page, id } = await opened(t);
  const from = page.send({ t: 'send', sessionId: id, text: 'keep writing' });
  const partial = await page.wait('partial', { sessionId: id }, from);
  assert.deepEqual([partial.who, partial.text], ['chef', 'Still writing']);
  page.send({ t: 'interrupt', sessionId: id });
  assert.deepEqual(await events(server, page, id, from, state('wait')),
    [start_('keep writing'), state('starting'), state('work'), INIT, { k: 'end', ok: false, text: '', ms: '<ms>', stopped: true }, state('wait')]);
  // the session goes on
  assert.deepEqual(said(await turn(server, page, id, 'again')), ['new conversation, you said: again']);
});

for (const { decision, allow, answer } of [
  { decision: 'allow', allow: true, answer: 'allowed: echo hello' },
  { decision: 'always', allow: true, answer: 'allowed: echo hello, kept for the session' },
  { decision: 'deny', allow: false, answer: 'refused: The user denied this action. Do something else, or ask them.' },
] as const) {
  test(`a permission card answered "${decision}" reaches Claude Code so`, LIMIT, async (t) => {
    const { server, page, id } = await opened(t);
    const asked = await card(page, id, 'ask permission');
    assert.deepEqual([asked.who, asked.tool, asked.detail, asked.canAlways], ['chef', 'Bash', 'echo hello', true]);
    const from = page.send({ t: 'answer', sessionId: id, requestId: asked.requestId, decision });
    const after = await events(server, page, id, from, state('wait')) as { k: string; ok?: boolean; allow?: boolean }[];
    assert.deepEqual(after.map((ev) => ev.k), ['ask_done', 'state', 'act_done', 'say', 'end', 'state']);
    assert.equal(after[0].allow, allow);
    assert.equal(after[2].ok, allow);
    assert.deepEqual(said(after), [answer]);
  });
}

test('a question of Claude Code is answered', LIMIT, async (t) => {
  const { server, page, id } = await opened(t);
  const asked = await card(page, id, 'ask question');
  assert.deepEqual(asked.questions, [{ question: 'Which color?', header: 'Color', multiSelect: false, options: [{ label: 'Red', description: 'warm' }, { label: 'Blue', description: 'cold' }] }]);
  const from = page.send({ t: 'reply', sessionId: id, requestId: asked.requestId, answers: { 'Which color?': 'Blue' } });
  assert.deepEqual(said(await events(server, page, id, from, state('wait'))), ['answered: {"Which color?":"Blue"}']);
});

test('closing stops Claude Code, and the next message resumes the conversation', LIMIT, async (t) => {
  const { server, page, id } = await opened(t);
  const [pidSaid] = said(await turn(server, page, id, 'your pid'));
  const pid = Number(pidSaid.slice('pid '.length));
  assert.ok(alive(pid));
  const from = page.send({ t: 'close', sessionId: id });
  await page.wait('ev', { sessionId: id, ev: state('closed') }, from);
  await until('Claude Code to stop', 10, () => !alive(pid));
  assert.deepEqual(said(await turn(server, page, id, 'back')), ['resumed conversation, you said: back']);
});

/** The sessions and the thread of one, as a page that connects now is told. */
async function seenBy(server: Server, sessionId: string) {
  const page = await server.connect();
  const { sessions } = await page.wait('hello');
  const from = page.send({ t: 'log', sessionId, after: 0 });
  const log = await page.wait('log', { sessionId }, from);
  return { page, sessions, log: log.events };
}

test('a restarted server has the session and its thread, and resumes it', LIMIT, async (t) => {
  const { server, page, id } = await opened(t);
  await turn(server, page, id, 'hello');
  const before = await seenBy(server, id);
  await server.restart();
  const after = await seenBy(server, id);
  const kept = ({ id, name, cwd, state, turns, resumable }: (typeof after.sessions)[number]) => ({ id, name, cwd, state, turns, resumable });
  assert.deepEqual(after.sessions.map(kept), before.sessions.map(kept));
  assert.equal(after.sessions[0].state, 'wait');
  assert.deepEqual(after.log, before.log);
  assert.deepEqual(said(await turn(server, after.page, id, 'back')), ['resumed conversation, you said: back']);
});

/** A server killed while a session writes, then started again. */
async function killed(t: TestContext, resumeWork: boolean) {
  const { server, page, id } = await opened(t);
  await page.wait('preferences', {}, page.send({ t: 'preferences', preferences: { resumeWork } }));
  const from = page.send({ t: 'send', sessionId: id, text: 'keep writing' });
  await page.wait('partial', { sessionId: id }, from);
  // the list is written a moment after it changes: killed before that, there would be nothing to interrupt
  const file = path.join(server.office, 'sessions.json');
  const working = () => (JSON.parse(readFileSync(file, 'utf8')) as { sessions: { id: string; state: string }[] }).sessions.some((session) => session.id === id && session.state === 'work');
  await until('the session to be saved as working', 10, () => existsSync(file) && working());
  await server.restart('SIGKILL');
  return { server, id };
}

test('a server killed during a turn comes back with the session in error when work is not resumed', LIMIT, async (t) => {
  const { server, id } = await killed(t, false);
  const after = await seenBy(server, id);
  assert.equal(after.sessions[0].state, 'error');
  assert.deepEqual(after.log.at(-1)?.ev, { k: 'state', state: 'error', reason: 'The server stopped while they were working.' });
});

test('a server killed during a turn goes on with it', LIMIT, async (t) => {
  const { server, id } = await killed(t, true);
  const page = await server.connect();
  const said = async () => {
    const { events } = await page.wait('log', { sessionId: id }, page.send({ t: 'log', sessionId: id, after: 0 }));
    return events.some(({ ev }) => ev.k === 'say' && ev.text.startsWith('resumed conversation, you said: Snowkite stopped'));
  };
  await until('the turn to go on', 20, said);
});

// a page asks for the thread of every session it shows, at once when it comes back
test('a page that asks at once for more than 8 MB of threads gets each one, and stays', { timeout: 120_000 }, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const from = page.send({ t: 'create', options: { cwd: server.work } });
  const { session } = await page.wait('session', {}, from);
  for (let turn = 0; turn < 10; turn++) {
    const sent = page.send({ t: 'send', sessionId: session.id, text: 'long '.repeat(99_000) });
    await page.wait('ev', { sessionId: session.id, ev: { k: 'end' } }, sent);
  }
  const other = await server.connect();
  await other.wait('hello');
  for (let asked = 0; asked < 8; asked++) other.send({ t: 'log', sessionId: session.id, after: 0 });
  await until('the eight threads', 30, () => other.messages.filter((message) => message.t === 'log').length === 8);
  assert.ok(JSON.stringify(other.messages).length > 64_000_000, 'far past the mark');
});

test('a message no process can start for waits in the queue, and reaches the agent once', LIMIT, async (t) => {
  const server = await start(t, { env: { OFFICE_MAX_LIVE: '1' } });
  const page = await server.connect();
  const { id } = await create(server, page);
  await turn(server, page, id, 'hello');
  page.send({ t: 'rest', sessionId: id });
  await page.wait('session', { session: { id, resting: true } });
  // the only place is taken by another one at work
  const beta = page.send({ t: 'create', options: { cwd: server.work, name: 'Beta' } });
  const other = (await page.wait('session', { session: { name: 'Beta' } }, beta)).session.id;
  await page.wait('partial', { sessionId: other }, page.send({ t: 'send', sessionId: other, text: 'keep writing' }));
  const from = page.send({ t: 'send', sessionId: id, text: 'again' });
  const told = await page.wait('session', { session: { id, queued: [{ text: 'again' }] } }, from);
  assert.equal(told.session.queued?.length, 1);
  assert.deepEqual(page.messages.slice(from).filter((message) => message.t === 'toast'), [], 'not told as failed: the page would put it back in the box');
  // a place again: what waited leaves, once
  await events(server, page, other, page.send({ t: 'interrupt', sessionId: other }), state('wait'));
  page.send({ t: 'rest', sessionId: other });
  await page.wait('session', { session: { id: other, resting: true } });
  const answer = await events(server, page, id, page.send({ t: 'sendNow', sessionId: id }), state('wait'));
  assert.deepEqual((answer as OfficeEvent[]).filter((ev) => ev.k === 'start'), [start_('again')]);
});
