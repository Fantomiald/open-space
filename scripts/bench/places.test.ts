// The limits end to end: the real server, the fake claude, webhook calls and a page's socket. Every wait follows a state
// the server sends, never a fixed time.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { test, type TestContext } from 'node:test';
import { fileURLToPath } from 'node:url';
import { WebSocket } from 'ws';
import type { ServerMessage, SessionState } from '../../shared/protocol.ts';
import type { TriggerRun } from '../../shared/triggers.ts';
import { until } from './chrome.ts';
import { seed } from './seed.ts';
import { buildHere } from '../server.ts';
import { startServer } from './server.ts';
import { throwaway } from './throwaway.ts';

const project = fileURLToPath(new URL('../..', import.meta.url));
// built once for the file; without Rust these are left out, but in CI, where nothing may pass unchecked
const program = process.platform === 'win32' ? null : buildHere();
const skip = process.platform === 'win32' || (program === null && !process.env.CI);
const HOOK = 'abcdef1234';
const TOKEN = 't'.repeat(40);

/** A server with one webhook trigger, its limit read from the settings (absent: the default), and a page on its socket. */
async function start(t: TestContext, { seconds, atOnce, maxLive }: { seconds: number; atOnce?: number; maxLive?: number }) {
  const here = throwaway();
  t.after(() => here.remove());
  const data = seed(here.root, 130);
  const work = path.join(data.roots, 'app');
  const settings = path.join(data.office, 'settings.json');
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, 'utf8')) as object, maxLive }));
  const trigger = { id: HOOK, name: 'Hook', cwd: work, prompt: `write for ${seconds}s`, kind: 'webhook', token: TOKEN, enabled: true, atOnce };
  writeFileSync(path.join(data.office, 'triggers.json'), JSON.stringify({ triggers: [trigger] }));

  assert.ok(typeof program === 'string', 'the server did not build');
  const server = await startServer(here, project, data, null, program);
  const paired = await fetch(server.pair, { redirect: 'manual' });
  const cookie = paired.headers.getSetCookie().map((line) => line.split(';')[0]).join('; ');
  const socket = new WebSocket(`ws://127.0.0.1:${server.port}/ws`, { headers: { cookie, origin: `http://127.0.0.1:${server.port}` }, maxPayload: 256_000_000 });

  const states = new Map<string, SessionState>();
  const seeded = new Set<string>();
  const page = {
    work,
    states,
    seeded,
    runs: [] as TriggerRun[],
    places: null as Extract<ServerMessage, { t: 'places' }> | null,
    /** when each session was made */
    created: new Map<string, number>(),
    /** the most runs ever seen at work together */
    most: 0,
    send: (message: object) => socket.send(JSON.stringify(message)),
    /** the runs' sessions at work now */
    working: () => page.runs.filter((run) => run.sessionId && states.get(run.sessionId) === 'work').length,
    /** posts one call; its answer comes once the run has a place, or says it waits its turn */
    async call() {
      const answer = await fetch(`http://127.0.0.1:${server.port}/hooks/${HOOK}/${TOKEN}`, { method: 'POST' });
      assert.equal(answer.status, 202);
      return ((await answer.json()) as { outcome: string }).outcome;
    },
  };
  socket.on('message', (raw) => {
    const message = JSON.parse(String(raw)) as ServerMessage;
    if (message.t === 'hello') for (const session of message.sessions) {
      seeded.add(session.id);
      states.set(session.id, session.state);
    }
    if (message.t === 'session') {
      states.set(message.session.id, message.session.state);
      page.created.set(message.session.id, message.session.createdAt);
    }
    if (message.t === 'places') page.places = message;
    if (message.t === 'triggers') {
      // oldest first: the order the calls were made in
      page.runs = message.state.runs.toSorted((a, b) => a.at - b.at);
    }
    page.most = Math.max(page.most, page.working());
  });
  await once(socket, 'open');
  t.after(() => socket.close());
  await until('the server to greet the page', 30, () => seeded.size > 0 && page.places);
  return page;
}

const calls = async (page: Awaited<ReturnType<typeof start>>, count: number) => {
  const outcomes: string[] = [];
  for (let n = 0; n < count; n++) outcomes.push(await page.call());
  return outcomes;
};

test('a trigger set to 5 has 5 runs at work', { skip }, async (t) => {
  const page = await start(t, { seconds: 60, atOnce: 5 });
  assert.deepEqual(await calls(page, 5), Array(5).fill('started'));
  await until('5 runs at work together', 30, () => page.working() === 5);
});

test('a trigger that says nothing has 3 at work, and the two others start later, in order', { skip }, async (t) => {
  const page = await start(t, { seconds: 5 });
  assert.deepEqual(await calls(page, 5), ['started', 'started', 'started', 'queued', 'queued']);
  await until('3 runs at work together', 30, () => page.working() === 3);
  assert.deepEqual(page.runs.map((run) => run.outcome), ['started', 'started', 'started', 'queued', 'queued']);
  await until('the two others to start', 60, () => page.runs.every((run) => run.sessionId && page.created.has(run.sessionId)));
  // two places freed together are reported in any order: when each session was made tells which went first
  const [fourth, fifth] = page.runs.slice(3).map((run) => page.created.get(run.sessionId!)!);
  assert.ok(fourth <= fifth, 'the fourth call starts before the fifth');
  assert.equal(page.most, 3);
});

test('with the shared places full of runs, sessions opened by hand still start', { skip }, async (t) => {
  // 5 places in all: 3 for the runs, 2 kept
  const page = await start(t, { seconds: 60, atOnce: 5, maxLive: 5 });
  // a call that waits for a place is answered only once it has one: none is awaited here
  for (let n = 0; n < 5; n++) page.call().catch(() => {});
  await until('3 runs at work and 2 waiting for a place', 30, () => page.working() === 3 && page.places?.waiting.length === 2);
  await until('3 places taken', 30, () => page.places?.live === 3);

  const byHand = () => [...page.states].filter(([id, state]) => !page.seeded.has(id) && !page.runs.some((run) => run.sessionId === id) && state === 'work').length;
  for (let n = 1; n <= 2; n++) {
    page.send({ t: 'create', options: { cwd: page.work, text: 'write for 60s' } });
    await until(`session ${n} opened by hand to work`, 30, () => byHand() === n);
  }
  await until('the 5 places to be taken', 30, () => page.places?.live === 5);
  assert.equal(page.places?.waiting.length, 2);
  assert.equal(page.working(), 3);
});
