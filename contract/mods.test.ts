// A mod, as a page sees it: made with a session that writes it, its news seen, its values stored, its settings, removed.
import assert from 'node:assert/strict';
import { createHmac } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { ModAnswer, ModFileState, ModInfo, ModSettings } from '../shared/mods.ts';
import { type Page, start } from './harness.ts';
import { WINDOWS } from './stand-in.ts';

const LIMIT = { timeout: 90_000 };
const SECRET = 'made-up-token-0123456789';

/** The one mod there is, as a `mods` message from `from` on tells it, once it holds `shape`. */
async function told(page: Page, from: number, shape: object = {}) {
  return (await page.wait('mods', { mods: { 0: shape } }, from)).mods[0];
}

/** A server with a mod just asked for. Its Trash is there to be moved to. */
async function made(t: TestContext) {
  // a new mod starts from the kit of the built page
  assert.ok(existsSync(path.join(import.meta.dirname, '..', 'dist', 'mod-kit', 'GUIDE.md')), 'run `npm run build` first: the mods kit is read from dist/');
  const server = await start(t, { prepare: ({ home }) => mkdirSync(path.join(home, '.Trash')) });
  const page = await server.connect();
  const from = page.send({ t: 'createMod', text: 'show the build status' });
  const { id, sessionId } = await page.wait('modCreated', {}, from);
  const mod = await told(page, from, { id });
  const file = (name: string) => path.join(mod.folder, name);
  const json = (name: string) => JSON.parse(readFileSync(file(name), 'utf8')) as Record<string, unknown>;
  return { server, page, id, sessionId, mod, file, json };
}

const settings: ModSettings = { name: 'Build', description: 'the last build', icon: 'bolt', refresh: 300, refreshTrigger: null, env: [{ name: 'BUILD_TOKEN', value: SECRET }] };

test('a mod is made in a folder of its own, with a session there that writes it', LIMIT, async (t) => {
  const { server, page, id, sessionId, mod, file, json } = await made(t);
  assert.equal(path.basename(mod.folder), id);
  assert.equal(path.basename(path.dirname(mod.folder)), 'mods');
  assert.deepEqual([mod.name, mod.draft, mod.unread, mod.envSet], [id, true, false, []]);
  assert.equal(json('mod.json').draft, true);
  assert.ok(existsSync(file('index.html')));
  assert.match(readFileSync(path.join(server.office, 'mods', 'CLAUDE.md'), 'utf8'), /mod/i);
  const { session } = await page.wait('session', { session: { id: sessionId } });
  assert.equal(session.cwd, mod.folder);
  // its page has an address of its own, on the mods' port, with a key in it
  assert.match(mod.url, new RegExp(`^http://${id}\\.localhost:${server.modsPort}/mods/[0-9a-f]{32}/${id}/$`));
});

test('a banner is one from the start, and a change goes to the session that wrote it', LIMIT, async (t) => {
  const { page } = await made(t);
  let from = page.send({ t: 'createMod', text: 'a lighthouse', background: true, banner: true });
  const { id, sessionId } = await page.wait('modCreated', {}, from);
  const banner = page.messages.flatMap((message) => (message.t === 'mods' ? message.mods : [])).findLast((each) => each.id === id);
  assert.deepEqual([banner?.banner, banner?.draft], [true, true]);
  from = page.send({ t: 'changeMod', id, text: 'more sailboats' });
  const { ev } = await page.wait('ev', { sessionId, ev: { k: 'start' } }, from);
  assert.match(JSON.stringify(ev), /more sailboats/);
});

test('the new data of a mod is unread until the user has seen it, across a restart', LIMIT, async (t) => {
  const { server, page, id, file } = await made(t);
  let from = page.messages.length;
  mkdirSync(file('data'));
  writeFileSync(file('data/build.json'), '{"ok":true}\n');
  const news = await told(page, from, { unread: true });
  assert.ok(news.dataAt);
  from = page.send({ t: 'modSeen', id });
  await told(page, from, { unread: false });
  await server.restart();
  const hello = await (await server.connect()).wait('hello');
  assert.deepEqual(hello.mods!.map((each: ModInfo) => [each.id, each.unread]), [[id, false]]);
});

test('what a mod page stores is told to every page and kept across a restart', LIMIT, async (t) => {
  const { server, page, id, file, json } = await made(t);
  const other = await server.connect();
  const value = { seen: [1, 2], at: 'noon' };
  const from = other.messages.length;
  page.send({ t: 'modStoreSet', id, name: 'progress', value });
  assert.deepEqual((await other.wait('modStore', { id, name: 'progress' }, from)).value, value);
  await server.restart();
  const again = await server.connect();
  const asked = again.send({ t: 'modStoreGet', id, name: 'progress' });
  assert.deepEqual((await again.wait('modStore', { id, name: 'progress' }, asked)).value, value);
  assert.deepEqual(json('.store/progress.json'), value);
  const none = again.send({ t: 'modStoreGet', id, name: 'nothing' });
  assert.equal((await again.wait('modStore', { id, name: 'nothing' }, none)).value, null);
  assert.ok(existsSync(file('mod.json')));
});

test('the settings of a mod are written in it, its variables kept apart and given to the page that asks', LIMIT, async (t) => {
  const { server, page, id, file, json } = await made(t);
  const other = await server.connect();
  let from = page.send({ t: 'configureMod', id, settings });
  const mod = await told(page, from, { name: 'Build', envSet: { 0: 'BUILD_TOKEN' } });
  assert.deepEqual([mod.description, mod.icon, mod.refresh], ['the last build', 'bolt', 300]);
  const manifest = json('mod.json');
  assert.deepEqual([manifest.name, manifest.icon, manifest.refresh, manifest.draft], ['Build', 'bolt', 300, true]);
  assert.ok(!readFileSync(file('mod.json'), 'utf8').includes(SECRET), 'the value is not in the folder the session reads');
  assert.ok(![...page.messages, ...other.messages].some((message) => JSON.stringify(message).includes(SECRET)), 'no page was sent the value unasked');

  from = page.send({ t: 'modEnv', id });
  assert.deepEqual((await page.wait('modEnv', { id }, from)).env, { BUILD_TOKEN: SECRET });
  // saved again without a value: the one given before stays
  from = page.send({ t: 'configureMod', id, settings: { ...settings, name: 'Builds', env: [{ name: 'BUILD_TOKEN', value: '' }] } });
  await told(page, from, { name: 'Builds' });
  await server.restart();
  const again = await server.connect();
  from = again.send({ t: 'modEnv', id });
  assert.deepEqual((await again.wait('modEnv', { id }, from)).env, { BUILD_TOKEN: SECRET });
  assert.ok(!other.messages.some((message) => message.t === 'modEnv'), 'only the page that asked');
});

test('a mod removed leaves the list and its folder goes to the Trash', LIMIT, async (t) => {
  const { server, page, id, sessionId, mod } = await made(t);
  const other = await server.connect();
  const before = other.messages.length;
  const from = page.send({ t: 'deleteMod', id });
  await page.wait('mods', { mods: { length: 0 } }, from);
  await other.wait('mods', { mods: { length: 0 } }, before);
  // the session that wrote it is closed: on Windows a folder a process works in cannot be moved
  await other.wait('session', { session: { id: sessionId, state: 'closed' } }, before);
  assert.ok(!existsSync(mod.folder));
  // Windows: the Recycle Bin, not a folder a test can look into
  if (!WINDOWS) assert.ok(existsSync(path.join(server.home, '.Trash', id, 'mod.json')));
  await server.restart();
  assert.deepEqual((await (await server.connect()).wait('hello')).mods, []);
});

/** One call of a page to a file of its mod, and what it is answered. */
let calls = 0;
async function asks(page: Page, id: string, operation: 'file-read' | 'file-write', args: Record<string, unknown>) {
  const call = `file-${++calls}`;
  const from = page.send({ t: 'modCall', id, call, operation, args });
  return (await page.wait('modAnswer', { call }, from)).answer as ModAnswer;
}

test('a mod saves a value in a file outside its folder once the user allowed it, and never without', LIMIT, async (t) => {
  const { server, page, id, sessionId, file } = await made(t);
  const target = path.join(server.home, 'team', 'limits.json');
  mkdirSync(path.dirname(target));
  writeFileSync(target, '{"max":1}\n');
  let from = page.messages.length;
  writeFileSync(file('mod.json'), JSON.stringify({ name: 'Limits', files: [{ name: 'limits', path: '~/team/limits.json', label: 'The limits of the team' }] }));
  const mod = await told(page, from, { name: 'Limits' });
  const real = realpathSync(target);
  assert.deepEqual([mod.files, mod.fileStates], [[{ name: 'limits', path: '~/team/limits.json', label: 'The limits of the team' }], [{ name: 'limits', real, state: 'ask' } satisfies ModFileState]]);

  const refused = async () => {
    for (const [operation, args] of [['file-read', { name: 'limits' }], ['file-write', { name: 'limits', text: '{"max":9}\n', version: '' }]] as const) {
      const answer = await asks(page, id, operation, args);
      assert.ok(!answer.ok && answer.reason === 'disconnected', JSON.stringify(answer));
    }
  };
  await refused();
  assert.equal(readFileSync(target, 'utf8'), '{"max":1}\n');

  // an answer about a path the user was not shown is refused, and nothing is allowed
  from = page.send({ t: 'allowModFiles', id, files: [{ name: 'limits', real: `${real}.other` }], allow: true });
  await page.wait('toast', { kind: 'error' }, from);
  await refused();

  from = page.send({ t: 'allowModFiles', id, files: [{ name: 'limits', real }], allow: true });
  await told(page, from, { fileStates: { 0: { state: 'allowed' } } });
  const read = await asks(page, id, 'file-read', { name: 'limits' });
  assert.ok(read.ok, JSON.stringify(read));
  const { text, version } = read.value as { text: string; version: string };
  assert.equal(text, '{"max":1}\n');
  const saved = await asks(page, id, 'file-write', { name: 'limits', text: '{"max":2}\n', version });
  assert.ok(saved.ok && (saved.value as { saved: boolean }).saved, JSON.stringify(saved));
  assert.equal(readFileSync(target, 'utf8'), '{"max":2}\n');

  // an agent does not save through the yes given to the page
  const key = createHmac('sha256', readFileSync(path.join(server.office, 'secret'), 'utf8').trim()).update(`mcp:${sessionId}`).digest('base64url');
  const response = await fetch(`http://127.0.0.1:${server.port}/mcp/${sessionId}/${key}`, {
    method: 'POST', headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream' }, signal: AbortSignal.timeout(30_000),
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'act_on_mod', arguments: { id, action: 'file-write', args: { name: 'limits', text: 'agent', version: '' } } } }),
  });
  const { result } = await response.json() as { result: { isError?: boolean } };
  assert.equal(result.isError, true);
  assert.equal(readFileSync(target, 'utf8'), '{"max":2}\n');

  await server.restart();
  const again = await server.connect();
  assert.equal((await again.wait('hello')).mods![0]!.fileStates[0]!.state, 'allowed');
  const kept = await asks(again, id, 'file-read', { name: 'limits' });
  assert.ok(kept.ok, JSON.stringify(kept));
  const after = await asks(again, id, 'file-write', { name: 'limits', text: '{"max":3}\n', version: (kept.value as { version: string }).version });
  assert.ok(after.ok, JSON.stringify(after));
  assert.equal(readFileSync(target, 'utf8'), '{"max":3}\n');
});
