// The open-space MCP server, as what connects to it sees it: each caller's list of tools and each tool's answers, word
// for word, against the reference files of contract/mcp/. They hold what today's server says:
// SNOWKITE_CONTRACT_RECORD=1 writes them again, to read in the diff.
import assert from 'node:assert/strict';
import { createHmac, randomBytes } from 'node:crypto';
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs';
import { request } from 'node:http';
import path from 'node:path';
import { after, type TestContext, test } from 'node:test';
import type { ClientMessage, ServerMessage } from '../shared/protocol.ts';
import { type Page, type Server, start, until } from './harness.ts';
import { PULL_REQUEST, telegram } from './mcp/world.ts';

const LIMIT = { timeout: 120_000 };
/** the server starts gh.exe on Windows, which the script that stands in for gh cannot be */
const NO_GH = process.platform === 'win32' && 'needs the made up gh: Windows starts a gh.exe only';
/** tools a server has on a Mac only */
const ELSEWHERE = process.platform === 'darwin' ? [] : ['use_mac_apps'];
const RECORD = !!process.env.SNOWKITE_CONTRACT_RECORD;
const REFERENCES = path.join(import.meta.dirname, 'mcp');
const BOT = 'a1b2c3d4e5f60718';
const VERSION = (JSON.parse(readFileSync(path.join(import.meta.dirname, '..', 'package.json'), 'utf8')) as { version: string }).version;

type Json = Record<string, unknown>;
interface Result { content: { type: string; text: string }[]; isError?: boolean }

// ── the references ──

const reference = (name: string) => path.join(REFERENCES, `${name}.json`);
const readReference = (name: string) => JSON.parse(readFileSync(reference(name), 'utf8')) as unknown;
/** A list of tools as this system's server gives it. */
const toolsReference = (name: string) => {
  const list = readReference(name) as { tools: { name: string }[] };
  return { ...list, tools: list.tools.filter((tool) => !ELSEWHERE.includes(tool.name)) };
};
const writeReference = (name: string, value: unknown) => writeFileSync(reference(name), `${JSON.stringify(value, null, 1)}\n`);

/** What each group of tests had answered, by group then by call. */
const answers: Record<string, Record<string, unknown>> = RECORD ? {} : readReference('answers') as Record<string, Record<string, unknown>>;
const asked = { good: new Set<string>(), refused: new Set<string>() };
after(() => { if (RECORD) writeReference('answers', answers); });

/** A text of an answer: what it says when it is JSON, noting that it came indented. */
function said(text: string): unknown {
  if (!/^[[{]/.test(text)) return text;
  const json = JSON.parse(text) as unknown;
  return text.includes('\n') ? { indented: json } : json;
}

// ── a server and its callers ──

/** One address of the MCP server. */
interface Door { path: string }

const post = (server: Server, door: Door, body: string, headers: Record<string, string> = {}) => fetch(`http://127.0.0.1:${server.port}${door.path}`, {
  method: 'POST', headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream', ...headers }, body, signal: AbortSignal.timeout(30_000),
});

/** A request whose answer comes back as JSON; gives its result. */
async function rpc(server: Server, door: Door, method: string, params?: object) {
  const response = await post(server, door, JSON.stringify({ jsonrpc: '2.0', id: 7, method, params }));
  assert.equal(response.status, 200, `${method} at ${door.path.split('/', 3).join('/')}`);
  assert.equal(response.headers.get('content-type'), 'application/json');
  const answer = await response.json() as Json;
  assert.deepEqual([answer.jsonrpc, answer.id], ['2.0', 7]);
  return answer.result as Json;
}

const call = async (server: Server, door: Door, name: string, args: object = {}) => await rpc(server, door, 'tools/call', { name, arguments: args }) as unknown as Result;

/** The first text of an answer, read. */
const read = <T = Json>(result: Result) => JSON.parse(result.content[0].text) as T;

const hmac = (server: Server, what: string) => createHmac('sha256', readFileSync(path.join(server.office, 'secret'), 'utf8').trim()).update(what).digest('base64url');
function sessionDoor(server: Server, sessionId: string): Door {
  const key = hmac(server, `mcp:${sessionId}`);
  return { path: `/mcp/${sessionId}/${key}` };
}

/**
 * A server with its made up world: a bot linked to a chat, the external access on, a folder with a role, OpenCode as the
 * only external agent, and a Claude session "Alpha" opened from a page.
 */
async function office(t: TestContext) {
  // older Nodes would let the bot reach the real Telegram
  assert.ok(process.allowedNodeEnvironmentFlags.has('--use-env-proxy'), 'these tests need Node 22.21 or later');
  const chat = await telegram(t);
  const key = randomBytes(32).toString('base64url');
  const server = await start(t, {
    env: chat.env,
    prepare: ({ office: data, work }) => {
      const file = path.join(data, 'settings.json');
      const settings = JSON.parse(readFileSync(file, 'utf8')) as Json;
      // the agents installed on this computer change nothing: these three are off, OpenCode is the stand-in
      writeFileSync(file, JSON.stringify({ ...settings, maxLive: 20, imageAgent: 'auto', codexWorker: false, geminiWorker: false, kimiWorker: false, forges: { github: true } }));
      writeFileSync(path.join(data, 'mcp-key'), `${key}\n`);
      writeFileSync(path.join(data, 'messengers.json'), JSON.stringify([{ id: BOT, kind: 'telegram', name: 'Relay', token: 'made-up', chatId: 4242, username: 'relay_bot', linkCode: null, allSessions: false, model: 'haiku', conversation: null }]));
      mkdirSync(path.join(work, '.claude', 'agents'), { recursive: true });
      writeFileSync(path.join(work, '.claude', 'agents', 'reviewer.md'), '---\nname: reviewer\ndescription: Reads a change\n---\nRead the change.\n');
    },
  });
  const page = await server.connect();
  // the external agents are looked for after the start
  await until('OpenCode to be found', 30, () => page.messages.some((message) => {
    if (message.t === 'hello') return message.workerStatus?.opencode === 'ready';
    return message.t === 'workerStatus' && message.workers.opencode === 'ready';
  }));
  const botKey = hmac(server, `mcp-messenger:${BOT}`);
  const names = new Map<string, string>();
  const alpha = await open(page, server.work, 'Alpha');
  names.set(alpha, '<alpha>');
  const doors = {
    external: { path: `/mcp/external/${key}` },
    messenger: { path: `/mcp/messenger/${BOT}/${botKey}` },
    alpha: sessionDoor(server, alpha),
  };

  /** `value` with what changes from a run to the next replaced, the ids learnt on the way by their names. */
  const stable = (value: unknown) => {
    let text = JSON.stringify(value);
    for (const [id, name] of names) text = text.replaceAll(id, name);
    return server.stable(JSON.parse(text));
  };
  return { server, page, doors, alpha, names, stable, sent: chat.sent };
}

type Office = Awaited<ReturnType<typeof office>>;

async function open(page: Page, cwd: string, name: string, options: object = {}) {
  const from = page.send({ t: 'create', options: { cwd, name, ...options } });
  return (await page.wait('session', { session: { name } }, from)).session.id;
}

/** The end of the turn a session is on, or starts, from `from`. */
const turnEnd = (page: Page, sessionId: string, from: number) => page.wait('ev', { sessionId, ev: { k: 'state', state: 'wait' } }, from);

async function turn(page: Page, sessionId: string, text: string) {
  await turnEnd(page, sessionId, page.send({ t: 'send', sessionId, text }));
}

/** What a group of tests asks, each answer compared with the reference's. */
function group({ server, stable, names }: Office, name: string) {
  if (RECORD) answers[name] = {};
  const known = answers[name] ?? {};
  const seen = new Set<string>();
  async function check(kind: 'good' | 'refused', door: Door, tool: string, args: object, label: string, learn?: (result: Result) => Record<string, string>) {
    const result = await call(server, door, tool, args);
    const title = [`${tool}: ${kind}`, label].filter(Boolean).join(', ');
    assert.ok(!seen.has(title), `two calls named "${title}"`);
    seen.add(title);
    asked[kind].add(tool);
    assert.equal(result.isError === true, kind === 'refused', `${title} answered ${JSON.stringify(result)}`);
    for (const [id, as] of Object.entries(learn?.(result) ?? {})) names.set(id, as);
    const answer = stable(result.content.map((block) => {
      assert.equal(block.type, 'text');
      return said(block.text);
    }));
    if (RECORD) known[title] = answer;
    else assert.deepEqual(answer, known[title], title);
    return result;
  }
  return {
    good: (door: Door, tool: string, args: object = {}, label = '', learn?: (result: Result) => Record<string, string>) => check('good', door, tool, args, label, learn),
    refused: (door: Door, tool: string, args: object = {}, label = '', learn?: (result: Result) => Record<string, string>) => check('refused', door, tool, args, label, learn),
    /** every call of the reference was made */
    done: () => { if (!RECORD) assert.deepEqual([...seen].sort(), Object.keys(known).filter((title) => !ELSEWHERE.some((tool) => title.startsWith(`${tool}:`))).sort()); },
  };
}

// ── the lists of tools ──

function sameTools(name: string, result: Json) {
  if (RECORD) writeReference(name, result);
  assert.deepEqual(result, toolsReference(name));
}

test('each caller is listed its tools, word for word', LIMIT, async (t) => {
  const { server, doors } = await office(t);
  sameTools('tools-session', await rpc(server, doors.alpha, 'tools/list'));
  sameTools('tools-external', await rpc(server, doors.external, 'tools/list'));
  sameTools('tools-messenger', await rpc(server, doors.messenger, 'tools/list'));
});

/** The messages of an answer sent as an event stream, one by one. */
async function* events(response: Response) {
  let text = '';
  for await (const chunk of response.body!.pipeThrough(new TextDecoderStream())) {
    text += chunk;
    let end = text.indexOf('\n\n');
    for (; end >= 0; end = text.indexOf('\n\n')) {
      const [event, data] = text.slice(0, end).split('\n');
      assert.equal(event, 'event: message');
      yield JSON.parse(data.slice('data: '.length)) as Json;
      text = text.slice(end + 2);
    }
  }
}

test('an agent on a short list is told when find_tools adds to it', LIMIT, async (t) => {
  const world = await office(t);
  const { server, page, names } = world;
  const id = await open(page, server.work, 'Otto', { provider: 'opencode' });
  names.set(id, '<otto>');
  const door = sessionDoor(server, id);
  const asks = group(world, 'short list');
  // the address the agent was handed is this one
  const from = page.send({ t: 'send', sessionId: id, text: 'your servers' });
  const { ev } = await page.wait('ev', { sessionId: id, ev: { k: 'say' } }, from) as Extract<ServerMessage, { t: 'ev' }>;
  const handed = JSON.parse((ev as { text: string }).text) as { name: string; url: string }[];
  assert.equal(handed.find((each) => each.name === 'open-space')?.url, `http://127.0.0.1:${server.port}${door.path}`);
  await turnEnd(page, id, from);

  assert.deepEqual((await rpc(server, door, 'initialize', { protocolVersion: '2025-06-18' })).capabilities, { tools: { listChanged: true } });
  sameTools('tools-short', await rpc(server, door, 'tools/list'));
  await asks.refused(door, 'find_tools', { names: [] });
  await asks.refused(door, 'switch_browser', {}, 'not for this agent');

  const response = await post(server, door, JSON.stringify({ jsonrpc: '2.0', id: 8, method: 'tools/call', params: { name: 'find_tools', arguments: { names: ['list_sessions', 'nope', 'set_pending'] } } }));
  assert.deepEqual([response.status, response.headers.get('content-type')], [200, 'text/event-stream']);
  const stream = events(response);
  assert.deepEqual((await stream.next()).value, { jsonrpc: '2.0', method: 'notifications/tools/list_changed' });
  const listed = await rpc(server, door, 'tools/list') as { tools: { name: string }[] };
  assert.ok(listed.tools.some((tool) => tool.name === 'list_sessions'), 'the tool is in the list read on the notification');
  const answer = (await stream.next()).value as Json;
  assert.deepEqual([answer.id, answer.result], [8, { content: [{ type: 'text', text: 'Added to your tools: list_sessions. Call them directly now. Already in your tools: set_pending. No such tool: nope.' }] }]);
  assert.equal((await stream.next()).done, true);
  asked.good.add('find_tools');
  asks.done();
});

// ── every tool, a good call and a refused one ──

test('the tools on sessions', LIMIT, async (t) => {
  const world = await office(t);
  const { server, page, doors, alpha, names, stable } = world;
  const { external, messenger, alpha: me } = doors;
  const asks = group(world, 'sessions');
  await turn(page, alpha, 'hello');

  let from = page.messages.length;
  const created = await asks.good(me, 'create_session', { prompt: 'first', name: 'Beta', tags: ['contract'] }, '', (result) => ({ [read(result).id as string]: '<beta>' }));
  const beta = read(created).id as string;
  await turnEnd(page, beta, from);
  const gamma = await open(page, server.work, 'Gamma');
  names.set(gamma, '<gamma>');
  await asks.refused(me, 'create_session', { prompt: 'first', section: 'Nowhere' });

  await asks.good(external, 'list_sessions', {}, 'whole');
  await asks.good(me, 'list_sessions', { name: 'bet' }, 'one row');
  await asks.refused(me, 'list_sessions', { ids: ['nobody'] });

  from = page.messages.length;
  await asks.good(external, 'send_message', { sessionId: beta, text: 'again' });
  await turnEnd(page, beta, from);
  await asks.refused(external, 'send_message', { sessionId: beta, text: ' ' });

  from = page.send({ t: 'send', sessionId: beta, text: 'ask permission' });
  const { ev } = await page.wait('ev', { sessionId: beta, ev: { k: 'ask' } }, from) as Extract<ServerMessage, { t: 'ev' }>;
  const requestId = (ev as { requestId: string }).requestId;
  names.set(requestId, '<request>');
  await page.wait('session', { session: { id: beta, state: 'perm' } }, from);
  await asks.good(external, 'list_sessions', { ids: ['Beta'] }, 'one that waits');
  await asks.refused(external, 'answer_permission', { sessionId: beta, requestId: 'none', decision: 'allow' });
  // never a session, which could approve its own requests, nor a bot
  await asks.refused(me, 'answer_permission', { sessionId: beta, requestId, decision: 'allow' }, 'a session');
  await asks.refused(messenger, 'answer_permission', { sessionId: beta, requestId, decision: 'allow' }, 'a bot');
  await asks.refused(external, 'answer_permission', { sessionId: beta, requestId, decision: 'maybe' }, 'no such decision');
  await asks.good(external, 'answer_permission', { sessionId: beta, requestId, decision: 'allow' });
  await turnEnd(page, beta, from);

  from = page.send({ t: 'send', sessionId: beta, text: 'keep writing' });
  await page.wait('partial', { sessionId: beta }, from);
  await asks.good(external, 'stop_session', { sessionId: beta });
  await turnEnd(page, beta, from);
  await asks.refused(messenger, 'stop_session', { sessionId: 'nobody' });

  await asks.good(external, 'set_remote', { sessionId: beta, enabled: true });
  await asks.refused(external, 'set_remote', { sessionId: beta });

  await asks.good(me, 'tune_session', { sessionId: beta, effort: 'low' });
  await asks.refused(me, 'tune_session', { sessionId: gamma, effort: 'low' });
  // one it started, but in a mode a session never raises
  await asks.good(me, 'tune_session', { sessionId: beta, permissionMode: 'plan' }, 'down to plan');
  await asks.refused(me, 'tune_session', { sessionId: beta, permissionMode: 'auto' }, 'a mode up');
  await asks.good(me, 'duplicate_session', { sessionId: beta }, '', (result) => ({ [read(result).id as string]: '<copy>', [read(result).name as string]: '<copy name>' }));
  await asks.refused(me, 'duplicate_session', { sessionId: gamma });
  await asks.good(me, 'switch_account', { account: 'main' });
  await asks.refused(me, 'switch_account', { account: 'nobody' });
  await asks.refused(me, 'switch_account', { sessionId: gamma, account: 'main' }, 'a session it did not start');

  await asks.good(me, 'rename_session', { sessionId: gamma, name: 'Delta' });
  await asks.refused(me, 'rename_session', { name: ' ' });
  await asks.good(me, 'tag_session', { tag: 'draft' });
  await asks.refused(me, 'tag_session', { tag: 'absent', remove: true });
  await asks.good(me, 'tag_session', { tag: 'draft', sessionId: gamma }, 'a session it did not start');
  await asks.good(me, 'tag_session', { tag: 'draft', sessionId: gamma, remove: true }, 'taken off a session it did not start');
  await asks.good(me, 'rename_tag', { from: 'contract', to: 'pact' });
  await asks.refused(me, 'rename_tag', { from: 'pact', to: 'pact' });

  await asks.good(me, 'set_pending', { items: ['Give the key'] });
  await asks.refused(me, 'set_pending', {});
  await asks.refused(external, 'set_pending', { items: [] }, 'not for this caller');

  await asks.good(me, 'rest_session', { sessionId: beta });
  await asks.refused(me, 'rest_session', { sessionId: alpha });

  await asks.good(me, 'keep_signed_in', { site: 'https://www.example.com/app' });
  await asks.refused(me, 'keep_signed_in', { site: 'not a site' });
  await asks.good(me, 'switch_browser', { browser: 'shared' }, 'the one it has');
  await asks.refused(me, 'switch_browser', { browser: 'lynx' });
  await asks.good(me, 'switch_browser', {}, 'to Chrome when none is named');

  // what was asked is so: Beta rests, Gamma has its new name, the copy is there
  const after = stable((read<{ indented?: unknown }[]>(await call(server, external, 'list_sessions', { full: false })))) as { name: string }[];
  assert.deepEqual(after.map((session) => session.name).sort(), ['<copy name>', 'Alpha', 'Delta']);
  await asks.good(me, 'rest_session', { sessionId: gamma }, 'a session it did not start');
  asks.done();
});

test('the tools on sections, tag rules, settings, mods and dashboards', LIMIT, async (t) => {
  const world = await office(t);
  const { server, doors, names } = world;
  const { messenger, alpha: me } = doors;
  const asks = group(world, 'settings');

  await asks.good(me, 'move_to_section', { section: 'Later', create: true });
  await asks.refused(me, 'move_to_section', { section: 'Nowhere' });
  await asks.good(me, 'list_section', { section: 'later' });
  await asks.refused(me, 'list_section', { section: 'Nowhere' });
  await asks.good(me, 'manage_section', { section: 'Later', rename: 'Soon' });
  await asks.refused(me, 'manage_section', { section: 'Soon' });
  await asks.good(me, 'pin_session', { pinned: true });
  await asks.refused(me, 'pin_session', {});

  const rule = { when: [{ kind: 'text', text: 'PROJ-', fields: ['title'] }], actions: [{ kind: 'add', value: 'project' }, { kind: 'section', value: 'Soon' }] };
  const saved = await asks.good(me, 'save_tag_rule', rule, '', (result) => ({ [read(result).id as string]: '<rule>' }));
  await asks.refused(me, 'save_tag_rule', { when: [], actions: [] });
  await asks.good(me, 'set_status_rules', { on: true }, '', (result) => Object.fromEntries(read<{ rows: { id: string }[] }>(result).rows.map((row, index) => [row.id, `<status ${index}>`])));
  await asks.refused(messenger, 'set_status_rules', { on: true });
  await asks.good(me, 'move_tag_rule', { id: read(saved).id, position: 0 });
  await asks.refused(me, 'move_tag_rule', { id: 'none', position: 0 });
  await asks.good(me, 'list_tag_rules');
  await asks.good(me, 'manage_section', { section: 'Soon', rename: 'Much later' }, 'one a rule files in');
  await asks.good(me, 'rename_tag', { from: 'project', to: 'plan' }, 'one a rule adds');
  await asks.good(me, 'list_tag_rules', {}, 'once its tag and its section are renamed');
  await asks.refused(messenger, 'list_tag_rules');
  await asks.good(me, 'delete_tag_rule', { id: read(saved).id });
  await asks.refused(me, 'delete_tag_rule', { id: 'none' });

  await asks.good(me, 'get_settings');
  await asks.refused(messenger, 'get_settings');
  await asks.good(me, 'update_settings', { settings: { timestamps: true, maxLive: 12 } });
  await asks.refused(me, 'update_settings', { settings: { roots: ['/'] } });

  const colors = { bg: '#ffd9e8', surface: '#fff5f9', border: '#ffc2d9', text: '#5a2338', muted: '#a05a78', accent: '#e8437f' };
  const style = read(await asks.good(me, 'save_style', { name: 'Pink', colors }, '', (result) => ({ [read(result).id as string]: '<style>' }))).id;
  await asks.refused(me, 'save_style', { name: 'Pink', colors: { bg: '#ffd9e8' } });
  const picture = path.join(server.work, 'bows.png');
  writeFileSync(picture, Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==', 'base64'));
  const wallpaper = read(await asks.good(me, 'add_wallpaper', { path: picture })).id;
  await asks.refused(me, 'add_wallpaper', { path: path.join(server.office, 'settings.json') });
  await asks.refused(me, 'update_settings', { settings: { panelOpacity: 140 } }, 'a value of the look');
  await asks.good(me, 'get_settings', {}, 'with a look of the user’s own');
  await asks.good(me, 'delete_wallpaper', { id: wallpaper });
  await asks.refused(me, 'delete_wallpaper', { id: wallpaper });
  await asks.good(me, 'delete_style', { id: style });
  await asks.refused(me, 'delete_style', { id: style });
  await asks.refused(messenger, 'save_style', { name: 'Pink', colors }, 'a bot');

  // the rules for writing a mod are the folder's own file, given whole
  const made = await call(server, me, 'create_mod', { request: 'Show the costs' });
  assert.ok(!made.isError, `no mod was made (the page's build holds its kit: npm run build): ${made.content[0].text}`);
  const mod = read<{ id: string; guide: string }>(made);
  assert.equal(mod.guide, readFileSync(path.join(server.office, 'mods', 'CLAUDE.md'), 'utf8'));
  names.set(JSON.stringify(mod.guide).slice(1, -1), '<guide>');
  await asks.good(me, 'create_mod', { request: 'Show the builds' });
  await asks.refused(me, 'create_mod', { request: ' ' });
  await asks.good(me, 'list_mods');
  await asks.refused(messenger, 'list_mods');
  await asks.good(me, 'configure_mod', { id: mod.id, name: 'Costs', icon: 'chart', refresh: 60 });
  await asks.refused(me, 'configure_mod', { id: 'none', name: 'Costs' });
  await asks.good(me, 'update_mod', { id: mod.id, request: 'A bigger title' }, '', (result) => ({ [read(result).sessionId as string]: '<mod session>' }));
  await asks.refused(me, 'update_mod', { id: 'none', request: 'A bigger title' });

  const dashboard = await asks.good(me, 'save_dashboard', { name: 'Today', tiles: [{ mod: mod.id, w: 6 }] }, '', (result) => ({ [read(result).id as string]: '<dashboard>' }));
  await asks.refused(me, 'save_dashboard', { name: 'Today', tiles: [{ mod: 'none' }] });
  await asks.good(me, 'list_dashboards');
  await asks.refused(messenger, 'list_dashboards');
  await asks.good(me, 'delete_dashboard', { id: read(dashboard).id });
  await asks.refused(me, 'delete_dashboard', { id: 'none' });
  await asks.good(me, 'delete_mod', { id: mod.id });
  await asks.refused(me, 'delete_mod', { id: 'none' });
  asks.done();
});

test('the tools on triggers, accounts and agents', LIMIT, async (t) => {
  const world = await office(t);
  const { server, page, doors, names, alpha } = world;
  const { external, messenger, alpha: me } = doors;
  const asks = group(world, 'triggers');
  await turn(page, alpha, 'hello');
  const trigger = { name: 'Morning', prompt: 'look around', kind: 'cron', cron: '0 8 * * 1-5', cwd: server.work };
  const idAs = (as: string) => (result: Result) => ({ [read(result).id as string]: as });

  const made = await asks.good(external, 'create_trigger', trigger, '', idAs('<morning>'));
  const morning = read(made).id as string;
  await asks.refused(external, 'create_trigger', { ...trigger, cron: 'noon' });
  await asks.good(me, 'update_trigger', { id: morning, cron: '0 9 * * *' });
  await asks.refused(me, 'update_trigger', { id: morning, allowedTools: ['Bash(echo *)'] });
  await asks.good(external, 'list_triggers', {}, 'whole');
  await asks.good(me, 'list_triggers', {}, 'one row each');
  await asks.refused(me, 'list_triggers', { ids: ['nothing'] });

  let from = page.messages.length;
  const ran = await asks.good(me, 'run_trigger', { id: morning }, '', (result) => ({ [read(result).sessionId as string]: '<run session>', [read(result).id as string]: '<run>' }));
  const run = read(ran).sessionId as string;
  await turnEnd(page, run, from);
  await asks.refused(me, 'run_trigger', { id: 'none' });
  await asks.refused(me, 'finish_run', {});
  await asks.good(sessionDoor(server, run), 'finish_run', { quiet: true });

  const widened = await call(server, external, 'create_trigger', { ...trigger, name: 'Widened', allowedTools: ['Bash(echo *)'] });
  const id = read(widened).id as string;
  names.set(id, '<widened>');
  await asks.refused(me, 'run_trigger', { id }, 'with rights of its own');
  from = page.messages.length;
  const approved = await asks.good(me, 'with_approval', { tool: 'run_trigger', name: 'Widened', arguments: { id } }, '', (result) => ({ [read(result).sessionId as string]: '<approved session>', [read(result).id as string]: '<approved run>' }));
  await turnEnd(page, read(approved).sessionId as string, from);
  await asks.refused(me, 'with_approval', { tool: 'run_trigger', name: 'Morning', arguments: { id } });
  // only Claude Code asks the user before these two: from any other agent they would run unasked
  const other = await open(page, server.work, 'Otto', { provider: 'opencode' });
  names.set(other, '<otto>');
  await asks.refused(sessionDoor(server, other), 'with_approval', { tool: 'run_trigger', name: 'Widened', arguments: { id } }, 'another agent');
  await asks.refused(sessionDoor(server, other), 'keep_signed_in', { site: 'example.com' }, 'another agent');

  await asks.good(external, 'delete_trigger', { id });
  await asks.refused(external, 'delete_trigger', { id: 'none' });

  await asks.good(me, 'list_accounts');
  await asks.good(me, 'list_roles');
  await asks.refused(messenger, 'list_roles');
  await asks.good(me, 'create_agent', { name: 'Ada', role: 'Designer', prompt: 'Draw first.' }, '', idAs('<ada>'));
  await asks.refused(me, 'create_agent', { name: ' ' });
  await asks.good(me, 'list_agents');
  await asks.refused(messenger, 'list_agents');
  asks.done();
});

/** The session of a pipeline's run that goes by this name, once its first turn is over. */
async function teammate({ page, names }: Office, name: string) {
  const { session } = await page.wait('session', { session: { name } });
  await turnEnd(page, session.id, 0);
  names.set(session.id, `<${name.toLowerCase()}>`);
  return session.id;
}

test('the tools on pipelines', LIMIT, async (t) => {
  const world = await office(t);
  const { server, doors, names } = world;
  const { external, alpha: me } = doors;
  const asks = group(world, 'pipelines');
  const pipeline = {
    name: 'Build', cwd: server.work, lead: { name: 'Lena', prompt: 'Lead.' },
    members: [{ name: 'Dev', prompt: 'Build it.', finish: 'verdict', recruit: { max: 2 } }, { name: 'Quinn', prompt: 'Test it.', wait: { kind: 'lead' }, finish: 'verdict' }],
  };

  const made = await asks.good(external, 'create_pipeline', pipeline, '', (result) => ({ [read(result).id as string]: '<build>' }));
  const id = read(made).id as string;
  await asks.refused(external, 'create_pipeline', { ...pipeline, lead: {} });
  await asks.good(me, 'update_pipeline', { id, note: 'made up' });
  await asks.refused(me, 'update_pipeline', { id: 'none', note: 'made up' });
  await asks.good(me, 'list_pipelines', { ids: ['Build'] });
  await asks.refused(me, 'list_pipelines', { ids: ['nothing'] });

  // the lead starts without what its restrict turns off, as an agent does
  const withLead = (restrict?: object) => ({ id, lead: { name: 'Lena', prompt: 'Lead.', restrict } });
  const restrictionOfLead = async (label: string) => read<{ lead: { restrict?: { tools?: string[] } } }[]>(await asks.good(me, 'list_pipelines', { ids: ['Build'] }, label))[0].lead.restrict;
  await asks.good(me, 'update_pipeline', withLead({ tools: ['Workflow', 'CronCreate'] }), 'tools of the lead');
  assert.deepEqual((await restrictionOfLead('the lead without tools'))?.tools, ['Workflow', 'CronCreate']);
  await asks.refused(me, 'update_pipeline', withLead({ claudeMd: ['**/CLAUDE.md'] }), 'CLAUDE.md of the lead');
  await asks.refused(me, 'update_pipeline', withLead({ tools: ['Bash(rm *)'] }), 'a rule for a tool name');
  await asks.good(me, 'update_pipeline', withLead(), 'a lead without restrict');
  assert.deepEqual((await restrictionOfLead('the restrictions kept'))?.tools, ['Workflow', 'CronCreate']);
  await asks.good(me, 'update_pipeline', withLead({}), 'no restriction left');
  assert.equal(await restrictionOfLead('the restrictions cleared'), undefined);

  const launched = await asks.good(external, 'launch_pipeline', { id, task: 'the contract' }, '', (result) => ({ [read(result).runId as string]: '<pipeline run>', [read(result).leadSessionId as string]: '<lena>' }));
  const { runId } = read<{ runId: string }>(launched);
  await asks.refused(external, 'launch_pipeline', { id: 'none', task: 'the contract' });
  const lead = sessionDoor(server, await teammate(world, 'Lena'));
  const devId = await teammate(world, 'Dev');
  const dev = sessionDoor(server, devId);

  await asks.good(lead, 'pipeline_status');
  await asks.refused(me, 'pipeline_status');
  await asks.good(dev, 'pipeline_say', { text: 'Building.', news: true });
  await asks.refused(dev, 'pipeline_say', { text: ' ' });
  await asks.good(lead, 'pipeline_rename', { name: 'Build of the contract' });
  await asks.refused(dev, 'pipeline_rename', { name: 'Mine' });
  await asks.good(dev, 'pipeline_tag', { tag: 'contract' });
  await asks.refused(me, 'pipeline_tag', { tag: 'contract' });
  const lot = { name: 'Docs', task: 'Write the page.', folders: ['docs'] };
  await asks.refused(dev, 'pipeline_recruit', { lots: [{ ...lot, folders: ['../elsewhere'] }] });
  await asks.good(dev, 'pipeline_recruit', { lots: [lot] });
  await asks.refused(dev, 'start_pipeline_agent', { name: 'Quinn' });
  await asks.good(lead, 'start_pipeline_agent', { name: 'Quinn' });
  await teammate(world, 'Quinn');
  await asks.refused(dev, 'pipeline_send_back', { name: 'Quinn', note: 'Too soon.' });
  await asks.good(dev, 'pipeline_verdict', { ok: true, reason: 'green' });
  await asks.refused(lead, 'pipeline_verdict', { ok: true, reason: 'green' });
  // done once the turn after its verdict ends
  await turn(world.page, devId, 'that is all');
  await asks.good(lead, 'pipeline_send_back', { name: 'Dev', note: 'One more case.' });

  names.set(runId, '<pipeline run>');
  await asks.good(external, 'pipeline_run', { runId, action: 'halt' }, 'halt');
  await asks.refused(lead, 'start_pipeline_agent', { name: 'Quinn' }, 'halted by the user');
  await asks.good(external, 'pipeline_run', { runId, action: 'stop' });
  await asks.refused(external, 'pipeline_run', { runId });
  asks.done();
});

test('the tools on the chat of a bot', LIMIT, async (t) => {
  const world = await office(t);
  const { server, doors, alpha, sent } = world;
  const { external, messenger, alpha: me } = doors;
  const asks = group(world, 'bot');
  writeFileSync(path.join(server.work, 'report.txt'), 'all is well');

  await asks.good(messenger, 'follow_session', { sessionId: alpha, mode: 'mute' });
  await asks.refused(messenger, 'follow_session', { sessionId: alpha, mode: 'sometimes' });
  await asks.good(messenger, 'set_model', { model: 'sonnet' });
  await asks.refused(messenger, 'set_model', { model: 'gpt' });

  await asks.good(me, 'notify', { text: 'Come and see.' });
  await asks.refused(me, 'notify', { text: ' ' });
  await asks.good(external, 'notify', { text: 'From outside.' }, 'from another program');
  await asks.good(messenger, 'send_file', { path: path.join(server.work, 'report.txt'), caption: 'The report' });
  // files that are there, outside the allowed folders: by their own path, through a link in one, from where the server runs
  const outside = path.join(server.home, 'report.txt');
  writeFileSync(outside, 'not to be sent');
  symlinkSync(outside, path.join(server.work, 'link.txt'));
  await asks.refused(me, 'send_file', { path: outside });
  await asks.refused(messenger, 'send_file', { path: path.join(server.work, 'link.txt') }, 'a link that leaves');
  await asks.refused(me, 'send_file', { path: 'package.json' }, 'a relative path');
  // a session's text leads with its name, the other program's goes as it is
  assert.deepEqual(sent.map((message) => message.method), ['sendMessage', 'sendMessage', 'sendDocument']);
  assert.equal((JSON.parse(sent[0].body) as Json).text, 'Alpha : Come and see.');
  assert.equal((JSON.parse(sent[1].body) as Json).text, 'From outside.');
  assert.match(sent[2].body, /name="caption"\r\n\r\nThe report[\s\S]*filename="report\.txt"[\s\S]*all is well/);
  asks.done();
});

test('the tools on pull requests and external agents', LIMIT, async (t) => {
  const world = await office(t);
  const { server, doors } = world;
  const { external, alpha: me } = doors;
  const asks = group(world, 'pull requests and agents');

  await t.test('a session links, watches and lets go of a pull request', { skip: NO_GH }, async () => {
    await asks.good(me, 'link_pull_request', { url: PULL_REQUEST });
    await asks.refused(me, 'link_pull_request', { url: 'https://example.com/nothing' });
    await asks.good(me, 'unwatch_pull_request', { url: PULL_REQUEST });
    await asks.refused(me, 'unwatch_pull_request', { url: 'https://github.com/acme/app/pull/8' });
    await asks.good(me, 'watch_pull_request', { url: PULL_REQUEST });
    await asks.refused(me, 'watch_pull_request', {});
  });

  const worker = (result: Result) => ({ [read(result).id as string]: '<worker>' });
  const given = await asks.good(me, 'delegate', { worker: 'opencode', kind: 'task', task: 'slow' }, '', worker);
  await asks.refused(me, 'delegate', { worker: 'codex', kind: 'task', task: 'slow' });
  await asks.good(me, 'list_workers');
  await asks.refused(external, 'list_workers');
  await asks.good(me, 'stop_worker', { id: read(given).id });
  await asks.refused(me, 'stop_worker', { id: 'none' });
  // its name is free for the next one once it is gone
  await until('the agent to be gone', 10, async () => read<unknown[]>(await call(server, me, 'list_workers')).length === 0);
  await asks.good(me, 'generate_image', { prompt: 'a red square' }, '', (result) => ({ [read(result).id as string]: '<painter>' }));
  await asks.refused(me, 'generate_image', { prompt: ' ' });
  // without gh the reference holds calls that were not made
  if (!NO_GH) asks.done();
});

test('a request for keys is answered in the page only', LIMIT, async (t) => {
  const world = await office(t);
  const { server, page, doors, alpha, names, stable } = world;
  const asks = group(world, 'keys');
  // what the session's os-secret sends during a turn, held until the user answers
  await page.wait('partial', { sessionId: alpha }, page.send({ t: 'send', sessionId: alpha, text: 'keep writing' }));
  const key = createHmac('sha256', readFileSync(path.join(server.office, 'secret'), 'utf8').trim()).update(`secrets:${alpha}`).digest('hex').slice(0, 32);
  const left = new AbortController();
  const held = fetch(`http://127.0.0.1:${server.port}/secrets/${alpha}/${key}/ask`, { method: 'POST', body: new URLSearchParams({ names: 'API_KEY', why: 'a test' }), signal: left.signal })
    .then((response) => response.status, () => 'left');
  await page.wait('ev', { sessionId: alpha, ev: { k: 'ask' } });
  const waiting = read<{ waitsFor: { requestId: string }[] }[]>(await call(server, doors.external, 'list_sessions', { ids: ['Alpha'], full: false }));
  const { requestId } = waiting[0].waitsFor[0];
  names.set(requestId, '<request>');
  assert.equal((stable(waiting[0].waitsFor[0]) as { kind: string }).kind, 'keys');
  await asks.refused(doors.external, 'answer_permission', { sessionId: alpha, requestId, decision: 'allow' }, 'keys');
  left.abort();
  assert.equal(await held, 'left');
  asks.done();
});

/** A trigger's run, started by the external program, once its first turn is over. */
async function runOf({ server, page, doors }: Office, id: string) {
  const from = page.messages.length;
  const { sessionId } = read<{ sessionId: string }>(await call(server, doors.external, 'run_trigger', { id }));
  await turnEnd(page, sessionId, from);
  return { sessionId, door: sessionDoor(server, sessionId) };
}

/** What the external program makes, by its name in the answers. */
async function make({ server, doors, names }: Office, tool: string, args: object, as: string) {
  const { id } = read<{ id: string }>(await call(server, doors.external, tool, args));
  names.set(id, as);
  return id;
}

test('a session takes no right that only the user gives', LIMIT, async (t) => {
  const world = await office(t);
  const { server, page, doors, names } = world;
  const { external, messenger, alpha: me } = doors;
  const asks = group(world, 'rights');
  const careful = sessionDoor(server, await open(page, server.work, 'Paula', { permissionMode: 'manual' }));
  const trigger = { prompt: 'look around', kind: 'cron', cron: '0 8 * * 1-5', cwd: server.work };
  const team = { cwd: server.work, lead: { name: 'Lena' }, members: [{ name: 'Dev', prompt: 'Build it.' }] };
  const free = await make(world, 'create_pipeline', { ...team, name: 'Free', permissionMode: 'auto' }, '<free>');
  const trusted = await make(world, 'create_pipeline', { ...team, name: 'Trusted', members: [{ name: 'Dev', allowedTools: ['Bash(echo *)'] }] }, '<trusted>');
  const slow = await make(world, 'create_pipeline', { ...team, name: 'Slow', permissionMode: 'plan' }, '<slow>');
  const plain = await make(world, 'create_trigger', { ...trigger, name: 'Plain', permissionMode: 'manual' }, '<plain>');
  const teamed = await make(world, 'create_trigger', { ...trigger, name: 'Teamed', permissionMode: 'manual', team: slow }, '<teamed>');
  const widened = await make(world, 'create_trigger', { ...trigger, name: 'Widened', allowedTools: ['Bash(echo *)'] }, '<widened>');

  // the fields of a trigger that are set in Snowkite or by the user's own program
  const claudeMd = { claudeMd: ['**/CLAUDE.md'] };
  const fields: [string, unknown][] = [['browser', 'chrome'], ['launchChoices', true], ['provider', 'opencode'], ['mayStart', [plain]], ['spawned', 'keep'], ['restrict', claudeMd]];
  for (const [field, value] of fields) await asks.refused(me, 'update_trigger', { id: plain, [field]: value }, field);
  await asks.refused(me, 'run_trigger', { id: plain, provider: 'opencode' }, 'on another agent');

  // what the user's rights were given for stays, and nothing runs more freely than before
  await asks.refused(me, 'update_trigger', { id: widened, prompt: 'something else' }, 'the message of a trigger with rights');
  await asks.refused(me, 'update_trigger', { id: plain, team: trusted }, 'to a pipeline with rights');
  await asks.refused(me, 'update_trigger', { id: plain, team: free }, 'to a freer pipeline');
  await asks.refused(me, 'update_trigger', { id: teamed, permissionMode: 'auto' }, 'a mode up');
  await asks.refused(me, 'create_trigger', { ...trigger, name: 'Borrowed', team: trusted }, 'for a pipeline with rights');
  await asks.refused(me, 'launch_pipeline', { id: trusted, task: 'x' }, 'with rights of its own');
  await asks.refused(careful, 'launch_pipeline', { id: free, task: 'x' }, 'freer than the session');

  // what a session makes is never freer than itself
  const newId = (as: string) => (result: Result) => ({ [read(result).id as string]: as });
  const from = page.messages.length;
  const child = await asks.good(careful, 'create_session', { prompt: 'first', name: 'Child', permissionMode: 'auto' }, 'capped', (result) => ({ [read(result).id as string]: '<child>' }));
  await turnEnd(page, read(child).id as string, from);
  await asks.good(careful, 'create_trigger', { ...trigger, name: 'Capped', permissionMode: 'auto' }, 'capped', newId('<capped>'));
  await asks.good(careful, 'create_pipeline', { ...team, name: 'Capped', permissionMode: 'auto', members: [{ name: 'Dev', permissionMode: 'auto' }] }, 'capped', newId('<capped pipeline>'));
  await asks.good(external, 'list_pipelines', { ids: ['Capped'] }, 'capped, whole');

  // the agents of a pipeline
  const change = (member: object) => ({ id: free, members: [{ name: 'Dev', prompt: 'Build it.', ...member }] });
  await asks.refused(me, 'update_pipeline', change({ allowedTools: ['Bash(rm *)'] }), 'rules of an agent');
  await asks.refused(me, 'update_pipeline', change({ cwd: server.root }), 'folder of an agent');
  await asks.refused(me, 'update_pipeline', change({ permissionMode: 'manual' }), 'mode of an agent');
  await asks.refused(me, 'update_pipeline', change({ restrict: claudeMd }), 'CLAUDE.md of an agent');
  await asks.refused(me, 'update_pipeline', change({ provider: 'opencode' }), 'provider of an agent');
  await asks.refused(me, 'update_pipeline', { id: free, cwd: server.root }, 'its folder');
  await asks.refused(me, 'update_pipeline', { id: free, permissionMode: 'plan' }, 'its mode');
  await asks.refused(me, 'update_pipeline', { id: free, spawned: 'keep' }, 'spawned');

  // a command Snowkite runs itself is written on the page only
  const script = { command: 'true' };
  await asks.refused(external, 'create_trigger', { ...trigger, name: 'Command', script }, 'a command');
  await asks.refused(external, 'create_pipeline', { ...team, name: 'Command', members: [{ name: 'Check', script }] }, 'a command');
  page.send({ t: 'saveTrigger', trigger: { ...trigger, name: 'Scripted', enabled: false, script } } as ClientMessage);
  page.send({ t: 'saveTeam', team: { ...team, name: 'Checked', members: [{ id: 'check', name: 'Check', script, after: [] }] } } as unknown as ClientMessage);
  const saved = async (tool: string, name: string) => {
    const found = await until(`${name} to be saved`, 10, async () => {
      const result = await call(server, external, tool, { ids: [name] });
      return result.isError ? null : result;
    });
    return read<{ id: string; members?: object[] }[]>(found)[0];
  };
  const scripted = await saved('list_triggers', 'Scripted');
  names.set(scripted.id, '<scripted>');
  const checked = await saved('list_pipelines', 'Checked');
  names.set(checked.id, '<checked>');
  await asks.refused(external, 'update_trigger', { id: scripted.id, cwd: server.root }, 'the folder of a command');
  await asks.refused(external, 'update_pipeline', { id: checked.id, members: [{ ...checked.members![0], script: { command: 'false' } }] }, 'the command of a step');
  await asks.refused(external, 'update_pipeline', { id: checked.id, members: [{ ...checked.members![0], wait: { kind: 'you' } }] }, 'when a step runs');
  // nor does its lead run it again, or before its time
  const { leadSessionId } = read<{ leadSessionId: string }>(await call(server, external, 'launch_pipeline', { id: checked.id, task: 'x' }));
  await turnEnd(page, leadSessionId, 0);
  names.set(leadSessionId, '<lead>');
  const lead = sessionDoor(server, leadSessionId);
  await asks.refused(lead, 'pipeline_send_back', { name: 'Check', note: 'Again.' }, 'a script');
  await asks.refused(lead, 'start_pipeline_agent', { name: 'Check' }, 'a script');

  await asks.refused(me, 'create_session', { prompt: 'first', provider: 'codex' }, 'an agent turned off');

  await asks.refused(messenger, 'create_session', { prompt: 'first', provider: 'opencode' }, 'a bot choosing the agent');
  asks.done();
});

test('a run of an automation and an agent of a pipeline change nothing of what runs without the user', LIMIT, async (t) => {
  const world = await office(t);
  const { server, doors, names } = world;
  const { external } = doors;
  const asks = group(world, 'runs');
  const trigger = { prompt: 'look around', kind: 'cron', cron: '0 8 * * 1-5', cwd: server.work };
  const chained = await make(world, 'create_trigger', { ...trigger, name: 'Chained' }, '<chained>');
  const other = await make(world, 'create_trigger', { ...trigger, name: 'Other' }, '<other>');
  const nightly = await make(world, 'create_trigger', { ...trigger, name: 'Nightly', mayStart: [chained] }, '<nightly>');
  const rehearsal = await make(world, 'create_trigger', { ...trigger, name: 'Rehearsal', permissionMode: 'plan' }, '<rehearsal>');
  const team = await make(world, 'create_pipeline', { name: 'Build', cwd: server.work, lead: { name: 'Lena' }, members: [{ name: 'Dev', wait: { kind: 'lead' } }] }, '<build>');
  const run = await runOf(world, nightly);
  names.set(run.sessionId, '<run>');
  const test_ = await runOf(world, rehearsal);
  names.set(test_.sessionId, '<test run>');

  const pipeline = { name: 'Mine', cwd: server.work, lead: { name: 'Lena' }, members: [] };
  await asks.refused(run.door, 'create_trigger', { ...trigger, name: 'More' }, 'from a run');
  await asks.refused(run.door, 'update_trigger', { id: nightly, prompt: 'more' }, 'from a run');
  await asks.refused(run.door, 'update_trigger', { id: nightly, atOnce: 5 }, 'places of a webhook');
  await asks.refused(run.door, 'delete_trigger', { id: other }, 'another one than its own');
  await asks.refused(test_.door, 'delete_trigger', { id: rehearsal }, 'from a test');
  await asks.refused(run.door, 'run_trigger', { id: other }, 'one its trigger does not list');
  await asks.good(run.door, 'run_trigger', { id: chained }, 'one its trigger lists', (result) => ({ [read(result).sessionId as string]: '<chained run>', [read(result).id as string]: '<chained id>' }));
  await asks.refused(run.door, 'update_settings', { settings: { maxLive: 40 } }, 'places, from a run');
  await asks.refused(run.door, 'update_settings', { settings: { automataPaused: true } }, 'pause, from a run');
  await asks.refused(run.door, 'create_pipeline', pipeline, 'from a run');
  await asks.refused(run.door, 'create_agent', { name: 'Ada' }, 'from a run');
  await asks.refused(run.door, 'create_session', { prompt: 'first', provider: 'opencode' }, 'a run choosing the agent');
  await asks.refused(test_.door, 'launch_pipeline', { id: team, task: 'x' }, 'from a test');

  const { leadSessionId } = read<{ leadSessionId: string }>(await call(server, external, 'launch_pipeline', { id: team, task: 'x' }));
  await turnEnd(world.page, leadSessionId, 0);
  names.set(leadSessionId, '<lead>');
  const lead = sessionDoor(server, leadSessionId);
  await asks.refused(lead, 'create_trigger', { ...trigger, name: 'More', team }, 'from a pipeline');
  await asks.refused(lead, 'update_settings', { settings: { maxLive: 40 } }, 'places, from a pipeline');
  await asks.refused(lead, 'create_pipeline', pipeline, 'from a pipeline');
  await asks.refused(lead, 'create_agent', { name: 'Ada' }, 'from a pipeline');
  await asks.refused(lead, 'launch_pipeline', { id: team, task: 'x' }, 'from a pipeline');
  await asks.refused(lead, 'pipeline_run', { runId: 'any', action: 'stop' }, 'from a pipeline');
  asks.done();
});

test('the tools on going back, linked computers, result cards, mods\' services and what the user says yes to', LIMIT, async (t) => {
  const world = await office(t);
  const { server, page, doors, alpha, names } = world;
  const { external, messenger, alpha: me } = doors;
  const asks = group(world, 'added');
  await turn(page, alpha, 'hello');
  let from = page.messages.length;
  const made = await call(server, me, 'create_session', { prompt: 'first', name: 'Beta' });
  const beta = read(made).id as string;
  names.set(beta, '<beta>');
  await turnEnd(page, beta, from);
  const gamma = await open(page, server.work, 'Gamma');
  names.set(gamma, '<gamma>');

  from = page.messages.length;
  await asks.good(me, 'send_message', { sessionId: beta, text: 'ready?' }, 'to one it started');
  await turnEnd(page, beta, from);
  await asks.refused(me, 'send_message', { sessionId: alpha, text: 'me' }, 'itself');

  const messages = read<{ seq: number }[]>(await call(server, me, 'session_messages', { sessionId: beta }));
  const before = messages.at(-1)!.seq;
  await asks.good(me, 'session_messages', { sessionId: beta });
  await asks.good(me, 'session_messages', { sessionId: gamma }, 'a session it did not start');
  await asks.refused(me, 'session_messages', { sessionId: 'nobody' });
  // the stand-in keeps no message of Claude Code to go back to: rewind and retry are only refused here
  await asks.refused(me, 'rewind_session', { sessionId: beta, before }, 'nothing kept');
  await asks.refused(me, 'rewind_session', { sessionId: gamma, before });
  await asks.refused(me, 'retry_session', { sessionId: gamma });
  await asks.good(me, 'fork_session', { sessionId: beta }, '', (result) => ({ [read(result).id as string]: '<fork>', [read(result).name as string]: '<fork name>' }));
  await asks.refused(me, 'fork_session', { before: 'x' });
  await asks.good(me, 'mark_unread', { sessionId: beta });
  await asks.refused(me, 'mark_unread', { sessionId: 'nobody' });

  await asks.good(external, 'list_machines');
  await asks.refused(messenger, 'list_machines', {}, 'not for this caller');
  await asks.refused(me, 'start_on_machine', { machine: 'Nowhere', cwd: server.work, prompt: 'go' });
  if (!ELSEWHERE.includes('use_mac_apps')) await asks.refused(me, 'use_mac_apps', { reason: 'Notes' }, 'no yes was given');
  await asks.refused(me, 'connect_tool', { tool: 'figma' });

  writeFileSync(path.join(server.work, 'after.png'), 'not really a picture');
  await asks.good(me, 'show_result', { title: 'Export', items: [{ path: path.join(server.work, 'after.png'), label: 'After' }] });
  await asks.refused(me, 'show_result', { title: 'Export' });
  await asks.good(me, 'review_points', { points: [] });
  await asks.refused(external, 'review_points', { points: [] }, 'not for this caller');
  await asks.refused(me, 'pull_request_points', { points: [] });

  await asks.good(me, 'install_mod', {}, 'the catalogue');
  await asks.refused(me, 'install_mod', { entry: 'nope' });
  const mod = read(await call(server, me, 'create_mod', { request: 'a list' })).id as string;
  await asks.good(me, 'read_mod', { id: mod });
  await asks.refused(me, 'read_mod', { id: 'nope' });
  await asks.good(me, 'act_on_mod', { id: mod, action: 'save', args: { name: 'tasks', value: [] } });
  await asks.refused(me, 'act_on_mod', { id: mod, action: 'save', args: { name: '../x', value: 1 } });
  asks.done();
});

test('every tool of the lists had a good call and a refused one', () => {
  const lists = ['tools-session', 'tools-external', 'tools-messenger', 'tools-short'];
  const tools = [...new Set(lists.flatMap((name) => toolsReference(name).tools.map((tool) => tool.name)))].sort();
  // no good call here: a linked computer, a yes clicked at the Mac, a tool's own sign-in, a pull request's points and a
  // message to go back to are not made up in these tests (cargo test covers them)
  for (const name of ['start_on_machine', 'use_mac_apps', 'connect_tool', 'pull_request_points', 'rewind_session', 'retry_session']) asked.good.add(name);
  // no argument, and every caller has it: nothing to refuse
  const neverRefused = new Set(['list_accounts']);
  for (const name of NO_GH ? ['link_pull_request', 'unwatch_pull_request', 'watch_pull_request'] : []) {
    asked.good.add(name);
    asked.refused.add(name);
  }
  assert.deepEqual(tools.filter((name) => !asked.good.has(name)), [], 'no good call');
  assert.deepEqual(tools.filter((name) => !asked.refused.has(name) && !neverRefused.has(name)), [], 'no refused call');
});

// ── the protocol and the keys ──

const INSTRUCTIONS = 'Drives Snowkite, the app the sessions run in: triggers (sessions started on a schedule or by a webhook), new sessions, here or on a linked computer, messages between sessions, forks and rewinds, the crew, the mods and their dashboards, the Mac\'s apps and the tools to connect, the pull requests a session links, and how Snowkite looks (themes, wallpaper, banner) with a few settings.';

test('a caller and the server agree on a version of the protocol', LIMIT, async (t) => {
  const { server, doors } = await office(t);
  for (const door of Object.values(doors)) {
    for (const [wanted, given] of [['2025-06-18', '2025-06-18'], ['2025-03-26', '2025-03-26'], ['2024-11-05', '2024-11-05'], ['2099-01-01', '2025-06-18'], [undefined, '2025-06-18']]) {
      assert.deepEqual(await rpc(server, door, 'initialize', { protocolVersion: wanted }), {
        protocolVersion: given, capabilities: { tools: { listChanged: false } }, serverInfo: { name: 'open-space', version: VERSION }, instructions: INSTRUCTIONS,
      });
    }
    assert.deepEqual(await rpc(server, door, 'ping'), {});
  }
});

/** A POST as it is, and what came back. */
async function raw(server: Server, door: Door, body: string) {
  const response = await post(server, door, body);
  const text = await response.text();
  return [response.status, text ? JSON.parse(text) as unknown : ''];
}

const error = (id: unknown, code: number, message: string) => ({ jsonrpc: '2.0', id, error: { code, message } });
const ping = { jsonrpc: '2.0', id: 1, method: 'ping' };
const notification = { jsonrpc: '2.0', method: 'notifications/initialized' };
const pong = { jsonrpc: '2.0', id: 1, result: {} };

test('notifications, batches and what is not JSON-RPC', LIMIT, async (t) => {
  const { server, doors } = await office(t);
  const answered = (body: unknown) => raw(server, doors.alpha, typeof body === 'string' ? body : JSON.stringify(body));

  assert.deepEqual(await answered(notification), [202, '']);
  assert.deepEqual(await answered([ping, notification, { jsonrpc: '2.0', id: 'b', method: 'resources/list' }]), [200, [pong, error('b', -32601, 'Method not found: resources/list')]]);
  assert.deepEqual(await answered([notification, notification]), [202, '']);
  assert.deepEqual(await answered([]), [202, '']);
  assert.deepEqual(await answered('{"jsonrpc":'), [400, error(null, -32700, 'Parse error')]);
  assert.deepEqual(await answered(''), [400, error(null, -32700, 'Parse error')]);
  assert.deepEqual(await answered('"ping"'), [200, error(null, -32600, 'Invalid request')]);
  assert.deepEqual(await answered({ id: 3, method: 'ping' }), [200, error(3, -32600, 'Invalid request')]);
  assert.deepEqual(await answered({ jsonrpc: '2.0', id: 4 }), [200, error(4, -32600, 'Invalid request')]);
  assert.deepEqual(await answered({ jsonrpc: '2.0', id: 5, method: 'sampling/createMessage' }), [200, error(5, -32601, 'Method not found: sampling/createMessage')]);
  for (const [params, name] of [[{ name: 'format_disk' }, 'format_disk'], [undefined, '']] as const) {
    assert.deepEqual(await answered({ jsonrpc: '2.0', id: 6, method: 'tools/call', params }), [200, { jsonrpc: '2.0', id: 6, result: { content: [{ type: 'text', text: `Unknown tool: ${name}` }], isError: true } }]);
  }
});

/** The status of a request made by hand, for the headers fetch does not let through. */
function status(server: Server, door: Door, headers: Record<string, string>, method = 'POST') {
  return new Promise<number>((resolve, reject) => {
    const asked = request({ host: '127.0.0.1', port: server.port, path: door.path, method, headers, signal: AbortSignal.timeout(30_000) }, (response) => {
      response.resume();
      resolve(response.statusCode!);
    });
    asked.on('error', reject);
    asked.end(method === 'POST' ? JSON.stringify(ping) : undefined);
  });
}

test('only the key of a door opens it, from this computer and no page', LIMIT, async (t) => {
  const { server, page, doors, alpha } = await office(t);
  const other = await open(page, server.work, 'Other');
  const last = (door: Door) => door.path.slice(door.path.lastIndexOf('/') + 1);
  const unknown = '0b0f6c1e-9d1a-4c56-8f3e-2a7d5b9c1e11';
  const wrong = 'x'.repeat(43);
  const shut = [
    `/mcp/${alpha}/${wrong}`, `/mcp/${alpha}/${last(sessionDoor(server, other))}`, sessionDoor(server, unknown).path, `/mcp/${alpha}`, `${doors.alpha.path}/more`,
    `/mcp/external/${wrong}`, `/mcp/external/${last(doors.alpha)}`,
    `/mcp/messenger/${BOT}/${wrong}`, `/mcp/messenger/ffffffffffffffff/${hmac(server, 'mcp-messenger:ffffffffffffffff')}`, `/mcp/messenger/${BOT}`,
  ];
  for (const address of shut) assert.equal((await post(server, { path: address }, JSON.stringify(ping))).status, 404, address.slice(0, 30));
  for (const door of Object.values(doors)) {
    assert.deepEqual(await raw(server, door, JSON.stringify(ping)), [200, pong]);
    assert.equal(await status(server, door, { Origin: `http://127.0.0.1:${server.port}` }), 404, 'a page');
    assert.equal(await status(server, door, { Host: 'example.com' }), 403, 'another name');
    assert.equal(await status(server, door, {}, 'GET'), 405);
    assert.equal(await status(server, door, {}, 'DELETE'), 405);
  }
  // a request over 256 KB
  const large = await post(server, doors.alpha, JSON.stringify({ ...ping, params: { padding: 'x'.repeat(300_000) } })).then((response) => response.status, () => 'cut');
  assert.equal(large, 413);
});

test('the external access ends with its key', LIMIT, async (t) => {
  const { server, page, doors } = await office(t);
  const answers = async (door: Door) => (await post(server, door, JSON.stringify(ping))).status;
  const file = () => readFileSync(path.join(server.office, 'mcp-key'), 'utf8').trim();

  page.send({ t: 'externalMcp', enabled: false });
  await until('the access to close', 10, async () => (await answers(doors.external)) === 404);
  const from = page.send({ t: 'externalMcp', enabled: true });
  const { state } = await page.wait('triggers', {}, from) as Extract<ServerMessage, { t: 'triggers' }>;
  const renewed = { path: `/mcp/external/${file()}` };
  assert.ok(state.externalMcp?.endsWith(renewed.path), 'the page is given the address of the new key');
  assert.equal(await answers(renewed), 200);
  assert.equal(await answers(doors.external), 404, 'the key before');
});

test('Claude Code is given the address of its session', LIMIT, async (t) => {
  const { server, page, doors, alpha } = await office(t);
  const from = page.send({ t: 'send', sessionId: alpha, text: 'your servers' });
  const { ev } = await page.wait('ev', { sessionId: alpha, ev: { k: 'say' } }, from) as Extract<ServerMessage, { t: 'ev' }>;
  assert.deepEqual(JSON.parse((ev as { text: string }).text), { mcpServers: { 'open-space': { type: 'http', url: `http://127.0.0.1:${server.port}${doors.alpha.path}` } } });
});
