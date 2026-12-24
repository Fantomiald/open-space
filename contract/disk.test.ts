// A data folder of today (contract/office, made up), opened by the server: a page is told everything it holds, one thing
// of each is changed, the server stops, and the files are read back: names, modes, values, and which unknown fields
// stay. A folder written by today's server must open in any server that takes its place, and go back.
import assert from 'node:assert/strict';
import { createECDH, generateKeyPairSync } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import type { ServerMessage } from '../shared/protocol.ts';
import { type Page, start, until } from './harness.ts';

// what the server makes without saying a mode gets the same one on every computer
process.umask(0o022);

const TEMPLATE = path.join(import.meta.dirname, 'office');
const PROJECT = path.dirname(import.meta.dirname);
const LIMIT = { timeout: 90_000 };

const S1 = '11111111-1111-4111-8111-111111111111';
const S2 = '22222222-2222-4222-8222-222222222222';
const S3 = '33333333-3333-4333-8333-333333333333';
const OLD_THREAD = '44444444-4444-4444-8444-444444444444';
const THREAD = '55555555-5555-4555-8555-555555555555';
const NAMED = `${'a'.repeat(64)}.txt`, UNNAMED = `${'b'.repeat(64)}.txt`;

// The bots of the folder make the server call Telegram: every call that leaves goes to this proxy instead, which refuses
// it. Node honours these variables from 22.21 and 24: an older one would reach the network, so these tests are left out.
const [major, minor] = process.versions.node.split('.').map(Number);
const OFFLINE = { ...LIMIT, skip: !(major >= 24 || (major === 22 && minor >= 21)) };

async function deadProxy(t: TestContext) {
  const asked = new Set<string>();
  const proxy = net.createServer((socket) => {
    socket.on('error', () => {});
    socket.once('data', (data) => {
      asked.add(String(data).split(' ')[1]);
      socket.end('HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n');
    });
  });
  await new Promise<void>((resolve) => proxy.listen(0, '127.0.0.1', resolve));
  t.after(() => void proxy.close());
  const url = `http://127.0.0.1:${(proxy.address() as net.AddressInfo).port}`;
  return { asked, env: { NODE_USE_ENV_PROXY: '1', HTTP_PROXY: url, HTTPS_PROXY: url, NO_PROXY: '127.0.0.1,localhost' } };
}

// Where a server is more careful than today's, either is right (contract/README.md says each): a file it rewrites may be
// closed to the computer's other users.
/** the mode today's server leaves on a file others may read, or the one that closes it to them */
const READABLE_OR_PRIVATE = ['644', '600'];
/** the script around a session's Playwright servers: a program that is its own filter writes none */
const FILTER = 'bin/playwright-filter.mjs';
/** the files of the triggers that today's server leaves where they are when it cannot read them */
const TRIGGER_FILES = ['triggers.json', 'trigger-keys.json'];

const UNIT = { d: 86_400_000, h: 3_600_000, m: 60_000 };

/** A file of contract/office with its blanks filled: the folders of this run, dates near now, keys made for the run. */
function filled(text: string, folders: Record<string, string>) {
  const now = Date.now();
  const pair = () => generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const point = createECDH('prime256v1');
  point.generateKeys();
  const { x, y } = pair().publicKey.export({ format: 'jwk' });
  const privateKey = () => JSON.stringify(pair().privateKey.export({ format: 'jwk' }));
  return text
    .replace(/"\{\{(ago|in|hourAgo|minuteAgo) (\d+)([dhm])\}\}"/g, (_, kind: string, count: string, unit: 'd' | 'h' | 'm') => {
      const at = now + (kind === 'in' ? 1 : -1) * Number(count) * UNIT[unit];
      if (kind === 'hourAgo') return String(Math.floor(at / UNIT.h) * UNIT.h);
      return String(kind === 'minuteAgo' ? Math.floor(at / UNIT.m) : at);
    })
    .replaceAll('"{{devicePublicKey}}"', JSON.stringify({ kty: 'EC', crv: 'P-256', x, y }))
    .replaceAll('"{{machinePrivateKey}}"', privateKey)
    .replaceAll('"{{vapid}}"', privateKey)
    .replaceAll('{{pushPublicKey}}', point.getPublicKey('base64url'))
    .replaceAll('{{month}}', new Date(now).toISOString().slice(0, 7))
    .replace(/\{\{(\w+)\}\}/g, (blank, name: string) => folders[name] ?? blank);
}

/** Every file under `folder`, by its path from there, with `/` between names. */
function filesUnder(folder: string, from = ''): string[] {
  return readdirSync(path.join(folder, from), { withFileTypes: true })
    .flatMap((entry) => (entry.isDirectory() ? filesUnder(folder, `${from}${entry.name}/`) : [`${from}${entry.name}`]))
    .sort();
}

/** Claude Code's own files of this computer: a conversation of the work folder, and what an added account links to. */
function claudeHome(home: string, work: string) {
  const claude = path.join(home, '.claude');
  const project = path.join(claude, 'projects', work.replace(/[^a-zA-Z0-9]/g, '-'));
  mkdirSync(project, { recursive: true });
  writeFileSync(path.join(claude, 'CLAUDE.md'), 'Made up.\n');
  writeFileSync(path.join(home, '.claude.json'), JSON.stringify({ mcpServers: { madeUp: { command: 'true' } }, userID: 'made-up' }));
  writeFileSync(path.join(project, `${THREAD}.jsonl`), `${JSON.stringify({ type: 'user', message: { role: 'user', content: 'Export last month' }, cwd: work, sessionId: THREAD, timestamp: new Date().toISOString() })}\n`);
  return project;
}

/** A server started on a copy of contract/office, a page connected to it. `damage`: files put there with this text instead. */
async function office(t: TestContext, damage: Record<string, string> = {}) {
  const proxy = await deadProxy(t);
  /** each file as it was put there, before the server saw it */
  const given = new Map<string, string>();
  let project = '';
  const server = await start(t, {
    env: proxy.env,
    prepare: ({ office, roots, work, home }) => {
      const folders = { office, roots, work, home, project: PROJECT, realRoots: realpathSync(roots) };
      for (const name of filesUnder(TEMPLATE).filter((file) => file !== '.gitignore')) {
        const file = path.join(office, name);
        const text = damage[name] ?? filled(readFileSync(path.join(TEMPLATE, name), 'utf8'), folders);
        given.set(name, text);
        mkdirSync(path.dirname(file), { recursive: true });
        // open to all, so that a file found private afterwards was made so by the server
        writeFileSync(file, text);
      }
      // old enough for the server to remove what nothing names any more
      const long = new Date(Date.now() - 40 * UNIT.d);
      for (const name of [`attachments/${NAMED}`, `attachments/${UNNAMED}`, 'uploads/0123456789abcdef', 'uploads/fedcba9876543210', `logs/off/${OLD_THREAD}.jsonl`]) utimesSync(path.join(office, name), long, long);
      // two folders whose settings run a command of their own
      for (const name of ['trusted', 'untrusted']) {
        mkdirSync(path.join(roots, name, '.claude'), { recursive: true });
        writeFileSync(path.join(roots, name, '.claude', 'settings.json'), JSON.stringify({ hooks: { Stop: [{ hooks: [{ type: 'command', command: 'true' }] }] } }));
      }
      project = claudeHome(home, realpathSync(work));
      // a mod the user removes goes to the Trash of this made-up home
      mkdirSync(path.join(home, '.Trash'));
    },
  });
  const page = await server.connect();
  const hello = await page.wait('hello');
  const at = (name: string) => path.join(server.office, name);
  const text = (name: string) => readFileSync(at(name), 'utf8');
  return {
    server, page, hello, given, project, asked: proxy.asked, at, text,
    /** a file of the folder, parsed */
    json: <T = Record<string, unknown>>(name: string) => JSON.parse(text(name)) as T,
    /** a file as it was given, parsed */
    was: <T = Record<string, unknown>>(name: string) => JSON.parse(given.get(name)!) as T,
    mode: (name: string) => (statSync(at(name)).mode & 0o777).toString(8),
    /** Waits for the file to hold `part`: a page is often told of a change before it is on disk. */
    written: (name: string, part: string) => until(`${name} to hold ${part}`, 10, () => existsSync(at(name)) && text(name).includes(part)),
    /** Stops the server as a computer shutting down does, and waits for it to be gone. */
    async stop() {
      const pid = server.pid();
      process.kill(pid, 'SIGTERM');
      await until('the server to stop', 15, () => {
        try { process.kill(pid, 0); return false; } catch { return true; }
      });
    },
  };
}

/** Sends, and gives the first message of this type that answers. */
function ask<T extends ServerMessage['t']>(page: Page, message: Parameters<Page['send']>[0], t: T, shape: object = {}) {
  return page.wait(t, shape, page.send(message));
}

/** A message the server answers nothing to is followed by one it answers, so that it has been handled. */
const handled = (page: Page) => ask(page, { t: 'getLogs' }, 'logs');

const without = <T extends object>(value: T, ...keys: string[]) => Object.fromEntries(Object.entries(value).filter(([key]) => !keys.includes(key)));
const byId = <T extends { id: string }>(list: T[], id: string) => list.find((each) => each.id === id)!;

test('the folder keeps its files, and what nothing names any more goes', OFFLINE, async (t) => {
  const { server, page, given, at, text, mode, written, stop } = await office(t);
  // the added account's folder is made ready as it is looked at
  await page.wait('accounts', { accounts: { 1: { loggedIn: true } } });
  const swept = [`attachments/${UNNAMED}`, 'uploads/fedcba9876543210', `logs/off/${OLD_THREAD}.jsonl`, 'browsers/stray-session'];
  await until('the old files to be swept', 20, () => swept.every((name) => !existsSync(at(name))));
  await written('accounts.json', '"": "dev@example.com"');
  await stop();

  const gone = [`attachments/${UNNAMED}`, 'browsers/stray-session/Preferences', 'computer/pictures/last.png', `logs/off/${OLD_THREAD}.jsonl`, 'uploads/fedcba9876543210/leftover.txt'];
  // the two links are to Claude Code's own folder
  const made = ['accounts/side/CLAUDE.md', 'accounts/side/projects', 'bin/os-secret', 'mods/notes/.address', 'mods/spare/.address'];
  // a write the stop cut short may leave its temporary file
  assert.deepEqual(filesUnder(server.office).filter((name) => !name.endsWith('.tmp') && name !== FILTER), [...[...given.keys()].filter((name) => !gone.includes(name)), ...made].sort());

  // what the server only reads is left byte for byte, its mode with it
  for (const name of ['account-keys.json', 'accounts/side/.credentials.json', 'agent-usage.json', 'apns.json', `attachments/${NAMED}`, 'browsers/_shared/open-space-sites.json', 'conversation-tags.json', `logs/${S1}.jsonl`, `logs/off/${THREAD}.jsonl`, 'mcp-key', 'mobile-updates/readme.txt', 'mods-trashed.json', 'mods/notes/.store/list.json', 'mods/notes/data/count.json', 'mods/notes/index.html', 'mods/notes/mod.json', 'mods/spare/index.html', 'mods/spare/mod.json', 'push-vapid.json', 'secret', 'settings.json', 'settings.json.corrupt-1700000000000', 'sounds/error.wav', 'trusted-folders.json', 'uploads/0123456789abcdef/notes.txt', 'vault-keys.json', 'worker-models.json', 'worker-options.json']) {
    assert.equal(text(name), given.get(name), name);
    assert.equal(mode(name), '644', name);
  }
  // what a start rewrites is left private
  for (const name of ['accounts/side/.claude.json', 'agents.json', 'crew.json', 'mods-env.json', 'sessions.json', 'teams.json', 'trigger-keys.json']) assert.equal(mode(name), '600', name);
  assert.equal(mode('bin/os-secret'), '755');
  if (existsSync(at(FILTER))) assert.equal(mode(FILTER), '644');
});

test('the sessions, their threads and the question of the usage limit', OFFLINE, async (t) => {
  const { server, page, hello, given, text, json, was, mode, stop } = await office(t);
  assert.deepEqual(hello.sessions.map(({ name, state, permissionMode, tags, turns, account, resumable }) => ({ name, state, permissionMode, tags, turns, account, resumable })), [
    { name: 'Alpha', state: 'wait', permissionMode: 'plan', tags: ['billing'], turns: 3, account: undefined, resumable: true },
    // it was at work when the server went, and its entry is from before permission modes and lists of tags
    { name: 'Beta', state: 'closed', permissionMode: 'manual', tags: ['legacy'], turns: 1, account: undefined, resumable: true },
    { name: 'Gamma', state: 'closed', permissionMode: 'auto', tags: undefined, turns: 2, account: 'side', resumable: true },
  ]);
  assert.deepEqual(hello.sessions[0].pending?.map((item) => item.text), ['Choose the colour of the button']);
  assert.deepEqual(hello.sessions[2].team, { runId: 'run00001', teamId: 'team0001', name: 'Build', member: 'm1' });
  assert.deepEqual(hello.limitQuestions?.map(({ id, account, direction, sessions }) => ({ id, account, direction, sessions })), [{ id: 'limit001', account: 'side', direction: 'away', sessions: [S3] }]);
  const thread = await ask(page, { t: 'log', sessionId: S1, after: 0 }, 'log', { sessionId: S1 });
  // the line cut by a crash is skipped
  assert.deepEqual(thread.events.map(({ seq, ev }) => [seq, ev.k]), [[1, 'start'], [2, 'say'], [3, 'end']]);

  page.send({ t: 'presence', active: true, input: true });
  page.send({ t: 'tags', sessionId: S1, tags: ['billing', 'urgent'] });
  await page.wait('session', { session: { id: S1, tags: { 1: 'urgent' } } });
  page.send({ t: 'rename', sessionId: S3, name: 'Delta' });
  await page.wait('session', { session: { id: S3, name: 'Delta' } });
  const from = page.send({ t: 'send', sessionId: S2, text: 'go on' });
  await page.wait('ev', { sessionId: S2, ev: { k: 'state', state: 'wait' } }, from);
  await stop();

  type Stored = Record<string, unknown> & { id: string };
  type File = { version: number; sessions: Stored[]; commands: unknown; limitQuestions: unknown };
  const now = json<File>('sessions.json');
  const before = was<File>('sessions.json');
  assert.equal(mode('sessions.json'), '600');
  assert.equal(now.version, 1);
  // the slash commands are asked again of Claude Code, here the stand-in, which has none
  assert.deepEqual(now.commands, []);
  assert.deepEqual(now.limitQuestions, before.limitQuestions);
  assert.deepEqual(now.sessions.map(({ id }) => id), [S1, S2, S3], 'the entry that is no session is dropped');
  // every field kept as it was; what the server does not know is dropped, what it works out is added
  assert.deepEqual(byId(now.sessions, S1), {
    ...without(byId(before.sessions, S1), 'aFieldOfTheFuture'), tags: ['billing', 'urgent'], manual: { tags: true, added: ['urgent'] },
    project: realpathSync(server.work), subagents: [], permissions: [], lastSeq: 3,
  });
  assert.partialDeepStrictEqual(byId(now.sessions, S3), { ...byId(before.sessions, S3), name: 'Delta' });
  const beta = byId(now.sessions, S2);
  assert.deepEqual([beta.name, beta.state, beta.turns, beta.tags, 'restricted' in beta, 'tag' in beta], ['Beta', 'wait', 2, ['legacy'], false, false]);

  // a thread is only ever added to
  const log = `logs/${S2}.jsonl`;
  assert.ok(text(log).startsWith(given.get(log)!));
  const added = text(log).slice(given.get(log)!.length).trim().split('\n').map((line) => JSON.parse(line) as { seq: number; ev: { k: string; state?: string; text?: string } });
  assert.deepEqual(added.map(({ seq }) => seq), added.map((_, index) => index + 2));
  assert.equal(added[0].ev.state, 'closed');
  // Claude Code was resumed, and given the message (after what Atrium tells it first)
  assert.ok(added.some(({ ev }) => ev.k === 'say' && ev.text?.startsWith('resumed conversation, you said: ') && ev.text.endsWith('go on')));
  assert.equal(text(`logs/${S1}.jsonl`), given.get(`logs/${S1}.jsonl`));
});

test('the tags of past conversations, and the folders trusted', OFFLINE, async (t) => {
  const { server, page, json, mode, written, stop } = await office(t);
  const roots = realpathSync(server.roots);
  const found = await ask(page, { t: 'conversations', cwd: server.work }, 'conversations');
  assert.deepEqual(found.conversations.map(({ id, title, tags }) => ({ id, title, tags })), [{ id: THREAD, title: 'The export of last month', tags: ['billing', 'old'] }]);

  page.send({ t: 'renameTag', from: 'old', to: 'archived' });
  await handled(page);
  // trusted before: started with no question
  const first = await ask(page, { t: 'create', options: { cwd: path.join(roots, 'trusted'), name: 'Trusted' } }, 'session', { session: { name: 'Trusted' } });
  assert.equal(first.session.untrusted, undefined);
  const second = await ask(page, { t: 'create', options: { cwd: path.join(roots, 'untrusted'), name: 'New', trust: 'folder' } }, 'session', { session: { name: 'New' } });
  assert.equal(second.session.untrusted, undefined);
  await written('conversation-tags.json', 'archived');
  await written('trusted-folders.json', 'untrusted');
  await stop();

  assert.deepEqual(json('conversation-tags.json'), { conversations: { [THREAD]: { tags: ['billing', 'archived'], title: 'The export of last month' } } });
  assert.equal(mode('conversation-tags.json'), '600');
  // today's server drops what it does not know of this file; keeping it is as good
  const { extra, ...trusted } = json('trusted-folders.json');
  assert.deepEqual(trusted, { folders: [path.join(roots, 'trusted'), path.join(roots, 'untrusted')] });
  assert.ok(extra === undefined || extra === true);
  assert.equal(mode('trusted-folders.json'), '600');
});

test('the settings, with the one agent of an older file', OFFLINE, async (t) => {
  const { server, page, hello, json, was, mode, written, stop } = await office(t);
  const { threadFont, model, agentNote, savedTags, favoriteNotes, maxLive, language, notifications, agents: told } = hello.preferences;
  const before = was('settings.json');
  assert.deepEqual({ threadFont, model, agentNote, savedTags, favoriteNotes, maxLive, language, notifications },
    { threadFont: 'mono', model: 'claude-haiku-5-5', agentNote: 'Keep answers short.', savedTags: before.savedTags, favoriteNotes: ['Ideas.md'], maxLive: 7, language: 'en', notifications: false });
  const agents = [{ id: 'custom', name: 'Stand-in', command: before.customCommand, on: false, model: '' }];
  assert.deepEqual(told, agents);
  assert.equal(hello.onboarded, true);

  await ask(page, { t: 'preferences', preferences: { threadFont: 'inter' } }, 'preferences', { preferences: { threadFont: 'inter' } });
  await written('settings.json', '"inter"');
  await stop();

  const now = json('settings.json');
  assert.partialDeepStrictEqual(now, {
    onboarded: true, onboarding: 2, threadFont: 'inter', model: 'claude-haiku-5-5', agentNote: 'Keep answers short.', savedTags: before.savedTags,
    favoriteNotes: ['Ideas.md'], maxLive: 7, language: 'en', notifications: false, autoTag: false, roots: [server.roots], defaultFolder: server.work, agents,
  });
  for (const dropped of ['aSettingOfTheFuture', 'customName', 'customCommand', 'customWorker', 'customModel']) assert.ok(!(dropped in now), dropped);
  assert.equal(mode('settings.json'), '600');
});

test('the crew and the agents, with the agent a crew member of an older file was', OFFLINE, async (t) => {
  const { page, hello, json, mode, written, stop } = await office(t);
  assert.deepEqual(hello.crew, [{ name: 'Sam', self: true }]);
  const { agents } = await page.wait('agents');
  const own = agents.filter((agent) => !agent.preset || agent.modified);
  assert.deepEqual(own.map(({ name, role, prompt }) => ({ name, role, prompt })), [
    // a preset still under the first name it had takes the name of its role
    { name: 'Developer', role: 'Developer', prompt: 'Build it.' },
    { name: 'Docs', role: 'Docs', prompt: 'Write the guide.' },
    { name: 'Robin', role: 'Reviewer', prompt: 'Read the diff.' },
  ]);

  const writer = { id: 'writer', name: 'Docs', role: 'Docs', prompt: 'Write the guide well.', model: '', effort: 'low' as const, skills: ['proofread'] };
  const saved = await ask(page, { t: 'saveAgent', agent: writer }, 'agents');
  assert.equal(saved.agents.find((agent) => agent.id === 'writer')?.prompt, writer.prompt);
  await written('agents.json', writer.prompt);
  await stop();

  const file = json<{ agents: { id: string; name: string }[] }>('agents.json');
  const robin = file.agents.find((agent) => agent.name === 'Robin')!;
  assert.match(robin.id, /^[0-9a-f]{12}$/);
  assert.deepEqual(file, { agents: [writer, { id: 'developer', name: 'Developer', role: 'Developer', prompt: 'Build it.', model: '', effort: '', skills: [] }, { id: robin.id, name: 'Robin', role: 'Reviewer', prompt: 'Read the diff.', model: '', effort: '', skills: [] }] });
  assert.equal(mode('agents.json'), '600');
  // the member keeps what the server does not know of it; the file's own unknown fields go
  assert.deepEqual(json('crew.json'), { members: [{ name: 'Sam', self: true, look: 'kept as it is' }, { name: 'Robin' }] });
  assert.equal(mode('crew.json'), '600');
});

test('the triggers, their keys and the access of another program', OFFLINE, async (t) => {
  const { server, page, text, json, mode, written, stop } = await office(t);
  const { state } = await page.wait('triggers');
  assert.deepEqual(state.triggers.map(({ id, name, token }) => ({ id, name, token })), [
    { id: 'trig0001', name: 'Morning check', token: 'made-up-token-of-the-morning-check-0001' },
    { id: 'trig0002', name: 'On a push', token: 'made-up-token-of-the-push-webhook-00002' },
  ]);
  assert.partialDeepStrictEqual(state.triggers[1], { kind: 'webhook', model: 'claude-haiku-5-5', effort: 'low', permissionMode: 'plan', allowedTools: ['Bash(git log:*)'], maxCost: 1.5, maxMinutes: 20 });
  // a call still waiting when the server stopped is lost, and says so
  assert.deepEqual(state.runs.map(({ id, outcome }) => [id, outcome]), [['frun0001', 'started'], ['frun0002', 'failed']]);
  // keys are only ever named, and those of a trigger gone are forgotten
  assert.deepEqual(state.keys, { trig0002: ['DEPLOY_TOKEN'] });
  assert.deepEqual(state.history.trig0002.map(({ input }) => input.name), ['On every push']);
  assert.deepEqual(state.deleted.map(({ trigger }) => trigger.name), ['Old sweep']);
  assert.equal(state.externalMcp, `http://127.0.0.1:${server.port}/mcp/external/made-up-external-mcp-key-made-up-external-0`);
  const keys = await page.wait('keys');
  assert.deepEqual(keys.state.unreachable, { triggers: { trig0001: ['VAULTED_TOKEN'] }, mods: { notes: ['VAULTED_KEY'] } });
  // the pairing link the server printed, which gave this page its cookie, holds the stored secret
  assert.ok(server.cookie.endsWith(`=${text('secret').trim()}`));

  page.send({ t: 'saveTrigger', id: 'trig0002', trigger: { ...state.triggers[1], name: 'On every merge' } });
  await page.wait('triggers', { state: { triggers: { 1: { name: 'On every merge' } } } });
  page.send({ t: 'triggerKeys', id: 'trig0002', entries: [{ name: 'SECOND_TOKEN', value: 'made-up-second-token' }] });
  await page.wait('triggers', { state: { keys: { trig0002: { 1: 'SECOND_TOKEN' } } } });
  page.send({ t: 'externalMcp', enabled: false });
  await page.wait('triggers', { state: { externalMcp: null } });
  const renewed = await ask(page, { t: 'externalMcp', enabled: true }, 'triggers');
  await written('triggers.json', 'On every merge');
  await stop();

  type Saved = { triggers: Record<string, unknown>[]; runs: Record<string, unknown>[]; history: Record<string, { input: { name: string } }[]>; deleted: unknown[] };
  const saved = json<Saved>('triggers.json');
  assert.deepEqual(Object.keys(saved).sort(), ['checkedAt', 'deleted', 'history', 'runs', 'triggers']);
  assert.deepEqual(saved.triggers.map(({ id, name, token }) => [id, name, token]), [['trig0001', 'Morning check', 'made-up-token-of-the-morning-check-0001'], ['trig0002', 'On every merge', 'made-up-token-of-the-push-webhook-00002']]);
  assert.ok(!('extra' in saved.triggers[0]));
  // an edit made in the page keeps no version of what was there
  assert.deepEqual(saved.history.trig0002.map(({ input }) => input.name), ['On every push']);
  assert.equal(saved.deleted.length, 1);
  assert.partialDeepStrictEqual(saved.runs[0], { id: 'frun0001', outcome: 'started', sessionId: S3, end: 'succeeded', told: true });
  assert.equal(mode('triggers.json'), '600');
  assert.deepEqual(json('trigger-keys.json'), { trig0002: { DEPLOY_TOKEN: 'made-up-deploy-token', SECOND_TOKEN: 'made-up-second-token' } });
  assert.equal(mode('trigger-keys.json'), '600');
  const key = text('mcp-key');
  assert.match(key, /^[\w-]{43}\n$/);
  assert.ok(renewed.state.externalMcp?.endsWith(`/${key.trim()}`));
  assert.equal(mode('mcp-key'), '600');
});

test('the bots, their tokens never told to a page', OFFLINE, async (t) => {
  const { page, asked, text, json, was, mode, stop } = await office(t);
  const { state } = await page.wait('triggers');
  assert.deepEqual(state.messengers.map(({ id, name, username, linked, allSessions, model }) => ({ id, name, username, linked, allSessions, model })), [
    { id: 'bot00001', name: 'Phone bot', username: 'made_up_bot', linked: true, allSessions: true, model: '' },
    { id: 'bot00002', name: 'Unlinked bot', username: null, linked: false, allSessions: false, model: 'claude-haiku-5-5' },
  ]);

  await until('the stale link code to be replaced', 10, () => !text('messengers.json').includes('old-code'));
  page.send({ t: 'saveMessenger', id: 'bot00001', messenger: { name: 'Pocket bot', allSessions: false, model: '' } });
  await page.wait('triggers', { state: { messengers: { 0: { name: 'Pocket bot' } } } });
  await until('the bots to have called Telegram', 10, () => asked.has('api.telegram.org:443'));
  await stop();
  assert.ok(!JSON.stringify(page.messages).includes('made-up-bot-token'), 'no token reaches a page');
  // nothing else was called, but the made-up machine
  assert.deepEqual([...asked].filter((host) => !host.endsWith('.invalid.ts.net:443')), ['api.telegram.org:443']);

  type Bot = Record<string, unknown> & { id: string; linkCode: string | null };
  const now = json<Bot[]>('messengers.json');
  const before = was<Bot[]>('messengers.json');
  assert.deepEqual(now.map(({ id }) => id), ['bot00001', 'bot00002'], 'an entry with no token is dropped');
  assert.deepEqual(now[0], { ...before[0], name: 'Pocket bot', allSessions: false, markRelayed: false });
  // a link code with no date is stale: another is made, and dated
  assert.notEqual(now[1].linkCode, 'old-code');
  assert.deepEqual(now[1], { ...before[1], linkCode: now[1].linkCode, linkCodeAt: now[1].linkCodeAt });
  assert.equal(typeof now[1].linkCodeAt, 'number');
  assert.equal(mode('messengers.json'), '600');
});

test('the pipelines and their runs', OFFLINE, async (t) => {
  const { page, json, was, mode, written, stop } = await office(t);
  const { state } = await page.wait('teams');
  assert.deepEqual(state.teams.map(({ name, note, members }) => ({ name, note, members: members.map((member) => member.name) })), [{ name: 'Build', note: 'Build then review', members: ['Dee', 'Kit'] }]);
  // the agent that was at work when the server stopped is told as interrupted
  assert.deepEqual(state.runs.map(({ id, task, members, ended }) => ({ id, task, steps: members.map((member) => member.step), ended })), [
    { id: 'run00001', task: 'Add the export button', steps: ['interrupted', 'waiting'], ended: undefined },
    { id: 'run00000', task: 'Fix the footer', steps: ['done'], ended: true },
  ]);

  page.send({ t: 'renameTeamRun', runId: 'run00000', name: 'Footer' });
  await page.wait('teams', { state: { runs: { 1: { teamName: 'Footer' } } } });
  await written('teams.json', 'Footer');
  await stop();

  type Run = Record<string, unknown> & { members: object[]; feed: object[] };
  type File = { teams: Record<string, unknown>[]; runs: Run[] };
  const saved = json<File>('teams.json');
  const before = was<File>('teams.json');
  assert.deepEqual(Object.keys(saved), ['teams', 'runs']);
  assert.deepEqual(saved.teams, [without(before.teams[0], 'extra')]);
  const [first, second] = before.runs;
  assert.deepEqual(saved.runs[0], {
    ...without(first, 'extra'),
    members: [{ ...first.members[0], step: 'interrupted' }, first.members[1]],
    feed: [first.feed[0], { ...saved.runs[0].feed[1], kind: 'interrupted', members: ['m1'], id: 2 }],
  });
  assert.deepEqual(saved.runs[1], { ...second, teamName: 'Footer' });
  assert.equal(mode('teams.json'), '600');
});

test('the linked devices and what their notifications need', OFFLINE, async (t) => {
  const { page, given, text, json, was, mode, stop } = await office(t);
  const { state } = await page.wait('devices');
  assert.deepEqual(state.devices.map(({ id, name, kind, via, notifications }) => ({ id, name, kind, via, notifications })), [
    { id: 'phone0000001', name: "Sam's phone", kind: 'mobile', via: 'tailscale', notifications: true },
    // linked before the way in was recorded; the one idle for a month is unlinked
    { id: 'laptop000001', name: 'Old laptop', kind: 'computer', via: 'tailscale', notifications: false },
  ]);

  page.send({ t: 'deviceRename', id: 'phone0000001', name: 'Pocket' });
  await page.wait('devices', { state: { devices: { 0: { name: 'Pocket' } } } });
  await stop();

  const [phone, laptop] = was<{ devices: object[] }>('devices.json').devices;
  // a device keeps what the server does not know of it; the file's own unknown fields go
  assert.deepEqual(json('devices.json'), { devices: [{ ...phone, name: 'Pocket' }, { ...laptop, via: 'tailscale' }] });
  assert.equal(mode('devices.json'), '600');
  for (const name of ['push-vapid.json', 'apns.json']) assert.equal(text(name), given.get(name), name);
});

test('the linked machine and what lets this computer in', OFFLINE, async (t) => {
  const { page, hello, json, was, mode, stop } = await office(t);
  // one machine at most: the others, and an address that is no machine's, are left out
  assert.deepEqual(hello.machines?.map(({ id, name, address }) => ({ id, name, address })), [{ id: 'box00001', name: 'Build box', address: 'https://made-up-box.invalid.ts.net' }]);
  assert.notEqual(hello.machines?.[0].state, 'revoked', 'its cookie and key were read');

  page.send({ t: 'machineRename', id: 'box00001', name: 'Workshop' });
  await page.wait('machines', { machines: { 0: { name: 'Workshop' } } });
  await stop();
  assert.ok(!JSON.stringify(page.messages).includes('made-up-cookie'), 'the cookie stays on this computer');

  const [box] = was<{ machines: object[] }>('machines.json').machines;
  // today's server drops what it does not know of a machine; keeping it is as good
  const saved = json<{ machines: { extra?: number }[] }>('machines.json');
  const { extra, ...machine } = saved.machines[0];
  assert.deepEqual({ ...saved, machines: [machine, ...saved.machines.slice(1)] }, { machines: [{ ...without(box, 'extra'), name: 'Workshop' }] });
  assert.ok(extra === undefined || extra === 1);
  assert.equal(mode('machines.json'), '600');
});

test('the accounts and their keys', OFFLINE, async (t) => {
  const { server, page, json, was, at, mode, written, stop } = await office(t);
  const { accounts } = await page.wait('accounts');
  assert.deepEqual(accounts.map(({ id, name, color, pinnedEmail, spent }) => ({ id, name, color, pinnedEmail, spent })), [
    { id: '', name: 'Work', color: 'orange', pinnedEmail: undefined, spent: undefined },
    { id: 'side', name: 'Side project', color: 'teal', pinnedEmail: 'dev@example.com', spent: undefined },
    { id: 'router', name: 'Router', color: undefined, pinnedEmail: undefined, spent: 1.5 },
  ]);
  assert.equal(accounts[2].loggedIn, true, 'its key is there');
  assert.equal(accounts[2].api?.budget, 25);
  await page.wait('accounts', { accounts: { 1: { loggedIn: true } } });

  page.send({ t: 'renameAccount', id: 'side', name: 'Weekend' });
  await page.wait('accounts', { accounts: { 1: { name: 'Weekend' } } });
  page.send({ t: 'updateApiAccount', id: 'router', api: { ...accounts[2].api!, budget: 40 }, key: 'made-up-new-router-key' });
  await page.wait('accounts', { accounts: { 2: { api: { budget: 40 } } } });
  await written('accounts.json', '"": "dev@example.com"');
  await written('accounts.json', '"budget": 40');
  await stop();
  assert.ok(!JSON.stringify(page.messages).includes('made-up-router-key'), 'no key reaches a page');

  const router = was<{ accounts: { api?: object }[] }>('accounts.json').accounts[1];
  assert.deepEqual(json('accounts.json'), {
    main: 'Work',
    accounts: [{ id: 'side', name: 'Weekend' }, { ...router, api: { ...router.api, url: 'https://openrouter.ai/api', budget: 40 } }],
    // the main account is pinned to the email it is seen with; an email of an account gone is forgotten
    emails: { side: 'dev@example.com', '': 'dev@example.com' },
    colors: { side: 'teal', '': 'orange' },
  });
  // unlike the other files, today's server leaves this one readable by the computer's other users
  assert.ok(READABLE_OR_PRIVATE.includes(mode('accounts.json')), mode('accounts.json'));
  assert.deepEqual(json('account-keys.json'), { router: { API_KEY: 'made-up-new-router-key' } });
  assert.equal(mode('account-keys.json'), '600');
  // an added account's own folder: who is signed in there stays, the user's MCP servers follow, the rest is linked
  assert.deepEqual(json('accounts/side/.claude.json'), { oauthAccount: { emailAddress: 'dev@example.com' }, mcpServers: { madeUp: { command: 'true' } }, ownThing: true });
  assert.equal(mode('accounts/side/.claude.json'), '600');
  assert.equal(realpathSync(at('accounts/side/CLAUDE.md')), realpathSync(path.join(server.home, '.claude', 'CLAUDE.md')));
});

test('the mods, their variables and what their pages saved', OFFLINE, async (t) => {
  const { server, page, hello, given, text, json, was, mode, written, stop } = await office(t);
  assert.deepEqual(hello.mods?.map(({ id, name, description, envSet, unread }) => ({ id, name, description, envSet, unread })), [
    { id: 'notes', name: 'Notes', description: 'A list of things', envSet: ['NOTES_KEY'], unread: true },
    { id: 'spare', name: 'Spare', description: '', envSet: ['SPARE_KEY'], unread: false },
  ]);
  const keys = await page.wait('keys');
  assert.deepEqual(keys.state.trashedMods, { oldmod: 'Old mod' });
  assert.deepEqual((await ask(page, { t: 'modEnv', id: 'notes' }, 'modEnv')).env, { NOTES_KEY: 'made-up-notes-key' });
  assert.deepEqual((await ask(page, { t: 'modStoreGet', id: 'notes', name: 'list' }, 'modStore')).value, { items: ['milk', 'stamps'] });
  // the address its session opens it at, with the port of this run
  assert.ok(hello.mods![0].url.startsWith(`http://notes.localhost:${server.modsPort}/mods/`));
  assert.equal(text('mods/notes/.address'), `${hello.mods![0].url}\n`);

  page.send({ t: 'configureMod', id: 'notes', settings: { name: 'Lists', description: 'Two lists', icon: 'puzzle', refresh: 0, refreshTrigger: null, env: [{ name: 'NOTES_KEY', value: '' }, { name: 'SECOND_KEY', value: 'made-up-second-key' }] } });
  await page.wait('mods', { mods: { 0: { name: 'Lists' } } });
  await ask(page, { t: 'modStoreSet', id: 'notes', name: 'done', value: ['stamps'] }, 'modStore', { name: 'done' });
  page.send({ t: 'modSeen', id: 'notes' });
  await page.wait('mods', { mods: { 0: { unread: false } } });
  const emptied = await ask(page, { t: 'deleteMod', id: 'spare' }, 'mods');
  assert.deepEqual(emptied.mods.map((mod) => mod.id), ['notes']);
  await written('mods-trashed.json', 'spare');
  await stop();

  assert.deepEqual(json('mods/notes/mod.json'), { ...was('mods/notes/mod.json'), name: 'Lists', description: 'Two lists', refresh: 0, refreshTrigger: null });
  assert.ok(READABLE_OR_PRIVATE.includes(mode('mods/notes/mod.json')), mode('mods/notes/mod.json'));
  // a variable left empty keeps its value; those of a mod that is neither there nor in the Trash are forgotten
  // those of a mod in the Trash stay, for it may be put back
  assert.deepEqual(json('mods-env.json'), { notes: { NOTES_KEY: 'made-up-notes-key', SECOND_KEY: 'made-up-second-key' }, oldmod: { OLD_KEY: 'made-up-old-key' }, spare: { SPARE_KEY: 'made-up-spare-key' } });
  assert.equal(mode('mods-env.json'), '600');
  assert.deepEqual(json('mods/notes/.store/done.json'), ['stamps']);
  assert.equal(text('mods/notes/.store/list.json'), given.get('mods/notes/.store/list.json'));
  const seen = json<Record<string, number>>('mods-seen.json');
  assert.deepEqual(Object.keys(seen), ['notes']);
  assert.ok(seen.notes > 1);
  assert.ok(READABLE_OR_PRIVATE.includes(mode('mods-seen.json')), mode('mods-seen.json'));
  const spare = path.join(server.home, '.Trash', 'spare');
  assert.deepEqual(json('mods-trashed.json'), { ...was('mods-trashed.json'), spare: { name: 'Spare', path: spare } });
  assert.ok(READABLE_OR_PRIVATE.includes(mode('mods-trashed.json')), mode('mods-trashed.json'));
  assert.ok(existsSync(path.join(spare, 'mod.json')));
});

test('what was spent, what the agents offer, and when the user was last there', OFFLINE, async (t) => {
  const { server, page, hello, project, json, was, mode, written, stop } = await office(t);
  type Away = { activeAt: number; absence: { from: number; to: number } };
  const before = was<Away>('absence.json');
  assert.deepEqual([hello.activeAt, hello.absence], [before.activeAt, before.absence]);
  assert.deepEqual(hello.workerDetails?.custom?.models, [{ id: 'made-up-small', name: 'Small' }, { id: 'made-up-big', name: 'made-up-big' }]);
  const spent = await ask(page, { t: 'costs' }, 'costs', { report: { scanning: false } });
  // from the cache alone: the transcript it was read from is gone
  assert.deepEqual(spent.report.projects.map(({ project, model, tokens }) => [project, model, tokens.input, tokens.output]), [['cached-project', 'claude-haiku-5-5', 100, 200]]);
  // the last 90 days only
  assert.deepEqual(spent.report.agents?.map(({ provider, turns, tokens }) => [provider, turns, tokens]), [['codex', 3, 1200]]);

  const usage = { input_tokens: 7, output_tokens: 11 };
  writeFileSync(path.join(project, `${S1}.jsonl`), `${JSON.stringify({ type: 'assistant', requestId: 'req_1', sessionId: S1, cwd: '/made/up/app', timestamp: new Date().toISOString(), message: { id: 'msg_1', role: 'assistant', model: 'claude-haiku-5-5', content: [{ type: 'text', text: 'Done.' }], usage } })}\n`);
  await ask(page, { t: 'costs', fresh: true }, 'costs', { report: { scanning: false } });
  const back = await ask(page, { t: 'presence', active: true, input: true }, 'absence');
  assert.equal(back.absence.from, before.activeAt);
  // the agent added to the settings, switched on, takes a turn: what it offers and what it spent are kept
  await ask(page, { t: 'preferences', preferences: { agents: hello.preferences.agents!.map((agent) => ({ ...agent, on: true })) } }, 'preferences');
  const { session } = await ask(page, { t: 'create', options: { cwd: server.work, name: 'Other', provider: 'custom' } }, 'session', { session: { name: 'Other' } });
  const from = page.send({ t: 'send', sessionId: session.id, text: 'hello' });
  await page.wait('ev', { sessionId: session.id, ev: { k: 'end', ok: true } }, from);
  await page.wait('workerStatus', { details: { custom: { models: { 0: { id: 'fake-small' } } } } });
  await written('worker-models.json', 'fake-large');
  await written('worker-options.json', 'reasoning');
  await stop();

  type Cache = { version: number; files: Record<string, unknown> };
  const cache = json<Cache>('usage-cache.json');
  assert.equal(cache.version, 2);
  const [cached] = Object.entries(was<Cache>('usage-cache.json').files);
  assert.deepEqual(cache.files[cached[0]], cached[1]);
  assert.equal(Object.keys(cache.files).filter((file) => file.endsWith(`${S1}.jsonl`)).length, 1);
  assert.equal(mode('usage-cache.json'), '600');
  const away = json<Away>('absence.json');
  assert.deepEqual(away.absence, back.absence);
  assert.ok(away.activeAt > before.activeAt);
  assert.equal(mode('absence.json'), '600');
  type Models = Record<string, { id: string }[]>;
  const models = json<Models>('worker-models.json');
  assert.deepEqual(models.custom.map((model) => model.id), ['fake-small', 'fake-large']);
  assert.deepEqual(Object.keys(models), ['custom'], 'the models of an agent this computer has not are forgotten');
  assert.equal(mode('worker-models.json'), '600');
  assert.ok(json<Record<string, unknown[]>>('worker-options.json').custom.length > 0);
  assert.equal(mode('worker-options.json'), '600');
  const [kept] = was<{ buckets: object[] }>('agent-usage.json').buckets;
  const { buckets } = json<{ buckets: { provider: string; turns: number }[] }>('agent-usage.json');
  // the bucket past 90 days is dropped, the turn just made is added
  assert.deepEqual(buckets[0], kept);
  assert.deepEqual(buckets.slice(1).map(({ provider, turns }) => [provider, turns]), [['custom', 1]]);
  assert.equal(mode('agent-usage.json'), '600');
});

test('a file that cannot be read is moved aside, left as it is, or for the pipelines written over', OFFLINE, async (t) => {
  const garbage = '{ "cut": ';
  const moved = ['devices.json', 'machines.json', 'messengers.json', 'sessions.json', 'settings.json'];
  const left = ['accounts.json', 'agents.json', 'conversation-tags.json', 'crew.json', 'mcp-key', 'trigger-keys.json', 'triggers.json'];
  const damage = { ...Object.fromEntries([...moved, ...left, 'teams.json'].map((name) => [name, garbage])), secret: 'too short\n' };
  const { server, page, hello, text, json, mode, stop } = await office(t, damage);
  assert.deepEqual([hello.sessions, hello.crew, hello.machines, hello.onboarded], [[], [], [], false]);
  const { state } = await page.wait('triggers');
  assert.deepEqual([state.triggers, state.messengers, state.keys, state.externalMcp], [[], [], {}, null]);
  assert.deepEqual((await page.wait('teams')).state, { teams: [], runs: [] });
  assert.deepEqual((await page.wait('devices')).state.devices, []);
  await stop();

  const files = filesUnder(server.office);
  for (const name of moved) {
    const aside = files.filter((file) => file.startsWith(`${name}.corrupt-`) && !file.endsWith('-1700000000000'));
    assert.equal(aside.length, 1, `${name} is moved aside`);
    assert.equal(text(aside[0]), garbage, aside[0]);
  }
  for (const name of left) {
    // the triggers and their keys may be set aside whole instead: what is saved next then writes over nothing
    const aside = TRIGGER_FILES.includes(name) && files.find((file) => file.startsWith(`${name}.corrupt-`));
    assert.equal(text(aside || name), garbage, aside || name);
  }
  // today's loss: no copy of the pipelines' file is kept, the stop writes an empty one over it; a copy kept is whole
  assert.deepEqual(json('teams.json'), { teams: [], runs: [] });
  for (const copy of files.filter((file) => file.startsWith('teams.json.'))) assert.equal(text(copy), garbage, copy);
  // a secret that is none is made anew
  assert.match(text('secret'), /^[\w-]{43}\n$/);
  assert.ok(server.cookie.endsWith(`=${text('secret').trim()}`));
  // today's server writes over the old file, whose mode it keeps
  assert.ok(READABLE_OR_PRIVATE.includes(mode('secret')), mode('secret'));
});
