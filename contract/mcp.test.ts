// The open-space MCP server, as what connects to it sees it: each caller's list of tools and each tool's answers, word
// for word, against the reference files of contract/mcp/. They hold what today's server says:
// ATRIUM_CONTRACT_RECORD=1 writes them again, to read in the diff.
import assert from 'node:assert/strict';
import { createHmac, randomBytes } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { request } from 'node:http';
import path from 'node:path';
import { after, type TestContext, test } from 'node:test';
import type { ServerMessage } from '../shared/protocol.ts';
import { type Page, type Server, start, until } from './harness.ts';
import { PULL_REQUEST, telegram } from './mcp/world.ts';

const LIMIT = { timeout: 120_000 };
const RECORD = !!process.env.ATRIUM_CONTRACT_RECORD;
const REFERENCES = path.join(import.meta.dirname, 'mcp');
const BOT = 'a1b2c3d4e5f60718';
const VERSION = (JSON.parse(readFileSync(path.join(import.meta.dirname, '..', 'package.json'), 'utf8')) as { version: string }).version;

type Json = Record<string, unknown>;
interface Result { content: { type: string; text: string }[]; isError?: boolean }

// ── the references ──

const reference = (name: string) => path.join(REFERENCES, `${name}.json`);
const readReference = (name: string) => JSON.parse(readFileSync(reference(name), 'utf8')) as unknown;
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
    done: () => { if (!RECORD) assert.deepEqual([...seen].sort(), Object.keys(known).sort()); },
  };
}

// ── the lists of tools ──

function sameTools(name: string, result: Json) {
  if (RECORD) writeReference(name, result);
  assert.deepEqual(result, readReference(name));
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
  await asks.good(me, 'duplicate_session', { sessionId: beta }, '', (result) => ({ [read(result).id as string]: '<copy>', [read(result).name as string]: '<copy name>' }));
  await asks.refused(me, 'duplicate_session', { sessionId: gamma });
  await asks.good(me, 'switch_account', { account: 'main' });
  await asks.refused(me, 'switch_account', { account: 'nobody' });

  await asks.good(me, 'rename_session', { sessionId: gamma, name: 'Delta' });
  await asks.refused(me, 'rename_session', { name: ' ' });
  await asks.good(me, 'tag_session', { tag: 'draft' });
  await asks.refused(me, 'tag_session', { tag: 'absent', remove: true });
  await asks.good(me, 'rename_tag', { from: 'contract', to: 'pact' });
  await asks.refused(me, 'rename_tag', { from: 'pact', to: 'pact' });

  await asks.good(me, 'set_pending', { items: ['Give the key'] });
  await asks.refused(me, 'set_pending', {});
  await asks.refused(external, 'set_pending', { items: [] }, 'not for this caller');

  await asks.good(me, 'rest_session', { sessionId: beta });
  await asks.refused(me, 'rest_session', { sessionId: gamma });

  await asks.good(me, 'keep_signed_in', { site: 'https://www.example.com/app' });
  await asks.refused(me, 'keep_signed_in', { site: 'not a site' });
  await asks.good(me, 'switch_browser', { browser: 'shared' }, 'the one it has');
  await asks.refused(me, 'switch_browser', { browser: 'lynx' });
  await asks.good(me, 'switch_browser', {}, 'to Chrome when none is named');

  // what was asked is so: Beta rests, Gamma has its new name, the copy is there
  const after = stable((read<{ indented?: unknown }[]>(await call(server, external, 'list_sessions', { full: false })))) as { name: string }[];
  assert.deepEqual(after.map((session) => session.name).sort(), ['<copy name>', 'Alpha', 'Delta']);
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

  const rule = { when: [{ kind: 'text', text: 'PROJ-', fields: ['title'] }], actions: [{ kind: 'add', value: 'project' }] };
  const saved = await asks.good(me, 'save_tag_rule', rule, '', (result) => ({ [read(result).id as string]: '<rule>' }));
  await asks.refused(me, 'save_tag_rule', { when: [], actions: [] });
  await asks.good(me, 'set_status_rules', { on: true }, '', (result) => Object.fromEntries(read<{ rows: { id: string }[] }>(result).rows.map((row, index) => [row.id, `<status ${index}>`])));
  await asks.refused(messenger, 'set_status_rules', { on: true });
  await asks.good(me, 'move_tag_rule', { id: read(saved).id, position: 0 });
  await asks.refused(me, 'move_tag_rule', { id: 'none', position: 0 });
  await asks.good(me, 'list_tag_rules');
  await asks.refused(messenger, 'list_tag_rules');
  await asks.good(me, 'delete_tag_rule', { id: read(saved).id });
  await asks.refused(me, 'delete_tag_rule', { id: 'none' });

  await asks.good(me, 'get_settings');
  await asks.refused(messenger, 'get_settings');
  await asks.good(me, 'update_settings', { settings: { timestamps: true, maxLive: 12 } });
  await asks.refused(me, 'update_settings', { settings: { roots: ['/'] } });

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
    members: [{ name: 'Dev', prompt: 'Build it.', finish: 'verdict' }, { name: 'Quinn', prompt: 'Test it.', wait: { kind: 'lead' }, finish: 'verdict' }],
  };

  const made = await asks.good(external, 'create_pipeline', pipeline, '', (result) => ({ [read(result).id as string]: '<build>' }));
  const id = read(made).id as string;
  await asks.refused(external, 'create_pipeline', { ...pipeline, lead: {} });
  await asks.good(me, 'update_pipeline', { id, note: 'made up' });
  await asks.refused(me, 'update_pipeline', { id: 'none', note: 'made up' });
  await asks.good(me, 'list_pipelines', { ids: ['Build'] });
  await asks.refused(me, 'list_pipelines', { ids: ['nothing'] });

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
  await asks.refused(me, 'send_file', { path: path.join(server.home, 'report.txt') });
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

  await asks.good(me, 'link_pull_request', { url: PULL_REQUEST });
  await asks.refused(me, 'link_pull_request', { url: 'https://example.com/nothing' });
  await asks.good(me, 'unwatch_pull_request', { url: PULL_REQUEST });
  await asks.refused(me, 'unwatch_pull_request', { url: 'https://github.com/acme/app/pull/8' });
  await asks.good(me, 'watch_pull_request', { url: PULL_REQUEST });
  await asks.refused(me, 'watch_pull_request', {});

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
  asks.done();
});

test('every tool of the lists had a good call and a refused one', () => {
  const lists = ['tools-session', 'tools-external', 'tools-messenger', 'tools-short'];
  const tools = [...new Set(lists.flatMap((name) => (readReference(name) as { tools: { name: string }[] }).tools.map((tool) => tool.name)))].sort();
  // no argument, and every caller has it: nothing to refuse
  const neverRefused = new Set(['list_accounts']);
  assert.deepEqual(tools.filter((name) => !asked.good.has(name)), [], 'no good call');
  assert.deepEqual(tools.filter((name) => !asked.refused.has(name) && !neverRefused.has(name)), [], 'no refused call');
});

// ── the protocol and the keys ──

const INSTRUCTIONS = 'Drives Atrium, the app the sessions run in: triggers (sessions started on a schedule or by a webhook), new sessions, the crew, the mods and their dashboards, the pull requests a session links, and a few display settings.';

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
