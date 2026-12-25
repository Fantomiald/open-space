// One data folder opened by an older server, then by this one, then by the older again, each making changes: what one
// wrote, the other reads and writes back with the same values. Then both killed in the middle of their writes.
// ATRIUM_OLD_SERVER_CMD names the older one, `node <checkout>/server/index.ts` of a version before the server in Rust:
// with none there is nothing to go between, and those tests are left out. The others try this server's care of a folder.
import assert from 'node:assert/strict';
import { appendFileSync, mkdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { type TestContext, test } from 'node:test';
import { seed } from '../scripts/bench/seed.ts';
import { signalTree } from '../scripts/process-tree.ts';
import { beforeStop, COMMAND, type Page, start, until } from './harness.ts';
import { deadProxy, filesUnder, filled, NO_PROXY_SUPPORT, TEMPLATE } from './office-data.ts';

process.umask(0o022);

const OLD = process.env.ATRIUM_OLD_SERVER_CMD ?? '';
const NEW = COMMAND;
// the harness starts one command: this one runs whichever server the file beside the data folder names
// what it says goes to a file there too
// Windows has no sh to read it with: the server under test is started, and nothing goes to another one there
const EITHER = process.platform === 'win32' ? `"${COMMAND}" 2>>"%OFFICE_DIR%\\..\\said"` : `sh -c 'exec $(cat "$OFFICE_DIR/../server") 2>>"$OFFICE_DIR/../said"'`;
const NO_PROXY = NO_PROXY_SUPPORT && 'needs a Node that takes a proxy';
const BOTH = { timeout: 300_000, skip: (process.platform === 'win32' && 'changes the command between two starts, which sh does') || (!OLD && 'needs ATRIUM_OLD_SERVER_CMD, the server to go to and come back from') || NO_PROXY };
const ALONE = { timeout: 90_000, skip: NO_PROXY };
const PROJECT = path.dirname(import.meta.dirname);
const LARGE = 2300;

const S1 = '11111111-1111-4111-8111-111111111111';
const S2 = '22222222-2222-4222-8222-222222222222';
const S3 = '33333333-3333-4333-8333-333333333333';

type Json = Record<string, unknown>;

/** What a saved session can hold beyond the plain ones of the generator: one of these each, in turn. */
function extras(work: string, now: number): Json[] {
  return [
    { title: 'Totaux « à revoir » 🚀  second line', tags: ['été', 'a b'], manual: { tags: true, added: ['été'], removed: ['old'] } },
    { effort: 'high', ultracode: true, fastMode: true, context: { used: 1200.5, max: 200_000 } },
    { queued: [{ id: 'q1', text: 'then "this"\n\tand that', at: now }], pausedUntil: now + 3_600_000, pausedCrons: 2 },
    { pending: [{ id: 'p1', text: 'Choose the colour', since: now - 1000 }], dismissedPending: ['Old line'] },
    { resting: true, hidden: true, restWhenDone: true, spawned: true, spawnedBy: S1, fromRun: true, strictModes: true },
    { error: 'It stopped', runEnd: 'succeeded', role: 'developer', allowedTools: ['Bash(git log:*)'] },
    { conversationId: S2, forkOf: S1, quietFrom: 0, seenSeq: 7, lastWords: 'Done.', result: { text: 'All fine.', turn: 3 } },
    { project: work, repo: { root: work, main: work, branch: 'main' }, firstMessage: 'x'.repeat(300), untrusted: true },
    { provider: 'codex', providerConversations: { codex: 'thread-1' }, providerSeen: { claude: 0, codex: 4 }, providerModels: { codex: 'gpt-made-up' }, agentOptions: [{ id: 'reasoning', value: 'high' }] },
    { toldPlace: work, toldSharedBrowser: true, toldChrome: true, toldSecrets: true, toldWorkers: true, accountsBrowser: 'shared', account: 'side', accountChosen: true, suggestedTag: 'billing' },
  ];
}

/** contract/office in `office`, with `count` more sessions, their long threads and their pipeline runs. */
function fill({ office, roots, work, home }: { office: string; roots: string; work: string; home: string }, count: number) {
  const read = (name: string) => JSON.parse(readFileSync(path.join(office, name), 'utf8')) as Record<string, Json[]>;
  seed(path.dirname(office), count);
  const big = { sessions: read('sessions.json').sessions, ...read('teams.json') } as Record<string, Json[]>;
  const folders = { office, roots, work, home, project: PROJECT, realRoots: realpathSync(roots) };
  for (const name of filesUnder(TEMPLATE).filter((file) => file !== '.gitignore')) {
    mkdirSync(path.dirname(path.join(office, name)), { recursive: true });
    writeFileSync(path.join(office, name), filled(readFileSync(path.join(TEMPLATE, name), 'utf8'), folders));
  }
  const more = extras(work, Date.now());
  const merge = (name: string, keys: Record<string, Json[]>) => {
    const file = read(name);
    for (const [key, list] of Object.entries(keys)) file[key] = [...file[key], ...list];
    writeFileSync(path.join(office, name), JSON.stringify(file));
  };
  const sessions = big.sessions.map((session, at) => ({ ...session, ...more[at % more.length] }));
  // one only: each such session is reconnected to claude.ai at every start
  sessions[sessions.length - 1] = { ...sessions.at(-1), remoteSession: 'cse_abc123' };
  merge('sessions.json', { sessions });
  merge('teams.json', { teams: big.teams, runs: big.runs });
}

/** A data folder both servers open in turn. `count`: how many sessions more than contract/office holds. */
async function folder(t: TestContext, count = 0, damage: Record<string, string> = {}, first = OLD) {
  const proxy = await deadProxy(t);
  const server = await start(t, {
    command: EITHER,
    env: proxy.env,
    prepare: (folders) => {
      writeFileSync(path.join(folders.office, '..', 'server'), first);
      fill(folders, count);
      for (const [name, text] of Object.entries(damage)) writeFileSync(path.join(folders.office, name), text);
      mkdirSync(path.join(folders.home, '.Trash'));
    },
  });
  return {
    server,
    at: (name: string) => path.join(server.office, name),
    /** Stops the server, and waits for it to be gone: what it wrote is all there. */
    async stop(signal: NodeJS.Signals = 'SIGTERM') {
      await beforeStop(signal);
      const pid = server.pid();
      // Windows: the pid is cmd's, the server is its child
      if (process.platform === 'win32') signalTree(pid, signal);
      else process.kill(pid, signal);
      await until('the server to stop', 30, () => {
        try { process.kill(pid, 0); return false; } catch { return true; }
      });
    },
    /** Starts `command` on the folder, once the other is stopped, and gives a page of it. */
    async open(command: string) {
      writeFileSync(path.join(server.root, 'server'), command);
      await server.restart();
      return server.connect();
    },
  };
}

type Folder = Awaited<ReturnType<typeof folder>>;

/** Made new by each server at its start, or its own: not the user's data. Nor what the screen driver of before left in computer/. */
const NOT_DATA = /\.tmp$|^bin\/|\/\.address$|\.lock$|^computer\/(?:pictures|home)\//;

const parsed = (text: string): unknown => {
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
};

/** Every file of the folder as values: JSON parsed, a thread line by line, anything else (a cut line too) as its text. */
function values({ server, at }: Folder) {
  return Object.fromEntries(filesUnder(server.office).filter((name) => !NOT_DATA.test(name)).map((name) => {
    const text = readFileSync(at(name), 'utf8');
    return [name, name.endsWith('.jsonl') ? text.split('\n').filter(Boolean).map(parsed) : parsed(text)];
  }));
}

/** `after` holds what `before` did, file by file and session by session: a difference says where it is. */
function same(after: Json, before: Json, when: string) {
  assert.deepEqual(Object.keys(after).sort(), Object.keys(before).sort(), `${when}: the files`);
  for (const [name, value] of Object.entries(before)) {
    if (name === 'sessions.json') {
      const { sessions: now, ...rest } = after[name] as { sessions: Json[] };
      const { sessions: was, ...others } = value as { sessions: Json[] };
      assert.deepEqual(rest, others, `${when}: ${name}`);
      assert.equal(now.length, was.length, `${when}: ${name}`);
      for (const [at, session] of was.entries()) assert.deepEqual(now[at], session, `${when}: session ${String(session.id)}`);
    } else assert.deepEqual(after[name], value, `${when}: ${name}`);
  }
}

const ask = <T extends Parameters<Page['wait']>[0]>(page: Page, message: Parameters<Page['send']>[0], t: T, shape: object = {}) => page.wait(t, shape, page.send(message));

/** One change of each kind of data, named after `turn`. */
async function change({ server }: Folder, page: Page, turn: number) {
  const hello = await page.wait('hello');
  const { state: triggers } = await page.wait('triggers');
  const { accounts } = await page.wait('accounts');
  const { agents } = await page.wait('agents');
  const named = (name: string) => `${name} ${turn}`;

  page.send({ t: 'presence', active: true, input: true });
  page.send({ t: 'rename', sessionId: S1, name: named('Alpha') });
  await page.wait('session', { session: { id: S1, name: named('Alpha') } });
  let from = page.send({ t: 'send', sessionId: S2, text: named('go on') });
  await page.wait('ev', { sessionId: S2, ev: { k: 'state', state: 'wait' } }, from);
  // a session that leaves keeps its tags under its conversation
  const { session } = await ask(page, { t: 'create', options: { cwd: server.work, name: named('Passing') } }, 'session', { session: { name: named('Passing') } });
  page.send({ t: 'tags', sessionId: session.id, tags: [named('gone')] });
  from = page.send({ t: 'send', sessionId: session.id, text: 'hello' });
  await page.wait('ev', { sessionId: session.id, ev: { k: 'end', ok: true } }, from);
  await ask(page, { t: 'forget', sessionId: session.id }, 'forgotten', { sessionId: session.id });

  // a folder of its own, trusted
  const cwd = path.join(server.roots, `turn-${turn}`);
  mkdirSync(path.join(cwd, '.claude'), { recursive: true });
  writeFileSync(path.join(cwd, '.claude', 'settings.json'), JSON.stringify({ hooks: { Stop: [{ hooks: [{ type: 'command', command: 'true' }] }] } }));
  await ask(page, { t: 'create', options: { cwd, name: named('Trusted'), trust: 'folder' } }, 'session', { session: { name: named('Trusted') } });

  await ask(page, { t: 'preferences', preferences: { maxLive: 7 + turn, favoriteNotes: ['Ideas.md', `Note ${turn}.md`] } }, 'preferences', { preferences: { maxLive: 7 + turn } });
  page.send({ t: 'saveTrigger', id: 'trig0002', trigger: { ...triggers.triggers[1], name: named('On a merge') } });
  await page.wait('triggers', { state: { triggers: { 1: { name: named('On a merge') } } } });
  await ask(page, { t: 'triggerKeys', id: 'trig0002', entries: [{ name: `KEY_${turn}`, value: named('made up') }] }, 'triggers');
  page.send({ t: 'renameTeamRun', runId: 'run00000', name: named('Footer') });
  await page.wait('teams', { state: { runs: [] } });
  page.send({ t: 'deviceRename', id: 'phone0000001', name: named('Pocket') });
  await page.wait('devices', { state: { devices: { 0: { name: named('Pocket') } } } });
  page.send({ t: 'machineRename', id: 'box00001', name: named('Workshop') });
  await page.wait('machines', { machines: { 0: { name: named('Workshop') } } });
  page.send({ t: 'saveMessenger', id: 'bot00001', messenger: { name: named('Pocket bot'), allSessions: false, model: '' } });
  await page.wait('triggers', { state: { messengers: { 0: { name: named('Pocket bot') } } } });
  page.send({ t: 'renameAccount', id: 'side', name: named('Weekend') });
  await page.wait('accounts', { accounts: { 1: { name: named('Weekend') } } });
  await ask(page, { t: 'updateApiAccount', id: 'router', api: { ...accounts[2].api!, budget: 40 + turn }, key: named('made-up-router-key') }, 'accounts', { accounts: { 2: { api: { budget: 40 + turn } } } });
  const writer = agents.find((agent) => agent.id === 'writer')!;
  await ask(page, { t: 'saveAgent', agent: { ...writer, prompt: named('Write the guide') } }, 'agents');
  await ask(page, { t: 'modStoreSet', id: 'notes', name: `turn-${turn}`, value: { turn, text: 'é 🚀 ' } }, 'modStore', { name: `turn-${turn}` });
  page.send({ t: 'configureMod', id: 'notes', settings: { name: named('Lists'), description: 'Lists', icon: 'puzzle', refresh: 0, refreshTrigger: null, env: [...(hello.mods![0].envSet ?? []), `MOD_${turn}`].map((name) => ({ name, value: name === `MOD_${turn}` ? named('made up') : '' })) } });
  await page.wait('mods', { mods: { 0: { name: named('Lists') } } });
}

/** What the changes of `turns` left, as the files hold it. */
function holds(all: Json, turns: number[]) {
  const text = (name: string) => JSON.stringify(all[name]);
  for (const turn of turns) {
    for (const [name, part] of [
      ['sessions.json', `"Alpha ${turns.at(-1)}"`], ['sessions.json', `"Trusted ${turn}"`], [`logs/${S2}.jsonl`, `"go on ${turn}"`], ['conversation-tags.json', `"gone ${turn}"`],
      ['trusted-folders.json', `turn-${turn}"`], ['settings.json', `"Note ${turns.at(-1)}.md"`], ['triggers.json', `"On a merge ${turns.at(-1)}"`], ['trigger-keys.json', `"KEY_${turn}"`],
      ['teams.json', `"Footer ${turns.at(-1)}"`], ['devices.json', `"Pocket ${turns.at(-1)}"`], ['machines.json', `"Workshop ${turns.at(-1)}"`], ['messengers.json', `"Pocket bot ${turns.at(-1)}"`],
      ['accounts.json', `"Weekend ${turns.at(-1)}"`], ['account-keys.json', `"made-up-router-key ${turns.at(-1)}"`], ['agents.json', `"Write the guide ${turns.at(-1)}"`],
      [`mods/notes/.store/turn-${turn}.json`, `"turn":${turn}`], ['mods-env.json', `"MOD_${turn}"`],
    ]) assert.ok(text(name)?.includes(part), `${name} holds ${part}`);
  }
}

/** Files that hold a key, a token or what was said: for this account only, whichever server wrote them last. */
const PRIVATE = ['account-keys.json', 'conversation-tags.json', 'devices.json', 'machines.json', 'messengers.json', 'mods-env.json', 'sessions.json', 'settings.json', 'teams.json', 'trigger-keys.json', 'triggers.json', 'trusted-folders.json'];

function private0600({ at }: Folder) {
  if (process.platform === 'win32') return;
  for (const name of PRIVATE) assert.equal((statSync(at(name)).mode & 0o777).toString(8), '600', name);
}

/** What a page is told of the sessions, but the version of Claude Code each runs: that is not saved. */
const told = async (page: Page) => (await page.wait('hello')).sessions.map(({ claudeVersion: _, ...session }) => session);

/**
 * One more start of the server that wrote the folder: what a server makes of its own writes at its next start (a context
 * of unknown size is left out, say) is no difference between the two.
 */
async function settle({ open, stop }: Folder, command: string) {
  await (await open(command)).wait('hello');
  await stop();
}

test('a large folder goes there and back with every value, each server changing it', BOTH, async (t) => {
  const data = await folder(t, LARGE);
  const { open, stop } = data;

  await change(data, await data.server.connect(), 1);
  await stop();
  await settle(data, OLD);
  const first = values(data);
  holds(first, [1]);
  assert.ok((first['sessions.json'] as { sessions: unknown[] }).sessions.length > LARGE);

  // this one reads it all and saves it back
  let page = await open(NEW);
  const seen = await told(page);
  await stop();
  same(values(data), first, 'opened and closed by this one');
  private0600(data);

  page = await open(NEW);
  assert.deepEqual(await told(page), seen);
  await change(data, page, 2);
  await stop();
  await settle(data, NEW);
  const second = values(data);
  holds(second, [1, 2]);
  private0600(data);

  await open(OLD);
  await stop();
  same(values(data), second, 'opened and closed by the older again');

  await change(data, await open(OLD), 3);
  await stop();
  holds(values(data), [1, 2, 3]);
  private0600(data);
});

for (const [first, then] of [[OLD, NEW], [NEW, OLD]]) {
  const who = first === OLD ? 'the older server' : 'this server';
  test(`${who} killed in the middle of its writes leaves nothing the next one cannot read`, BOTH, async (t) => {
    const data = await folder(t, 0, {}, first);
    let page = await data.server.connect();
    await page.wait('hello');
    const from = page.send({ t: 'send', sessionId: S2, text: 'keep writing' });
    await page.wait('ev', { sessionId: S2, ev: { k: 'state', state: 'work' } }, from);
    // many saves of the same files under way when it dies
    for (let at = 0; at < 200; at++) {
      page.send({ t: 'preferences', preferences: { favoriteNotes: [`Note ${at}.md`] } });
      page.send({ t: 'rename', sessionId: S1, name: `Alpha ${at}` });
    }
    await page.wait('session', { session: { id: S1, name: 'Alpha 100' } }, from);
    await data.stop('SIGKILL');
    // and the line it was writing, cut in two
    appendFileSync(data.at(`logs/${S2}.jsonl`), '{"seq":900,"at":1,"ev":{"k":"say","te');

    page = await data.open(then);
    const hello = await page.wait('hello');
    assert.match(hello.sessions.find(({ id }) => id === S1)!.name, /^(Alpha|Alpha \d+)$/);
    assert.ok(hello.sessions.some(({ id }) => id === S2), 'the session that was at work is there');
    assert.ok(hello.preferences.favoriteNotes!.every((note) => /^(Ideas|Note \d+)\.md$/.test(note)));
    const log = await ask(page, { t: 'log', sessionId: S2, after: 0 }, 'log', { sessionId: S2 });
    assert.ok(log.events.some(({ ev }) => JSON.stringify(ev).includes('keep writing')), 'what was said is kept');
    assert.deepEqual(filesUnder(data.server.office).filter((name) => /\.corrupt-/.test(name) && !name.endsWith('-1700000000000')), [], 'nothing was left unreadable');
  });
}

const CUT = '{ "cut": ';
/** every file of the user's own the server reads back, the caches of what cannot be worked out again included */
const DAMAGED = [
  'absence.json', 'account-keys.json', 'accounts.json', 'agent-usage.json', 'agents.json', 'conversation-tags.json', 'crew.json', 'devices.json', 'machines.json',
  'messengers.json', 'mods-env.json', 'mods-seen.json', 'mods-trashed.json', 'mods/notes/.store/list.json', 'mods/notes/mod.json', 'sessions.json', 'teams.json',
  'trigger-keys.json', 'triggers.json', 'trusted-folders.json', 'usage-cache.json', 'worker-models.json', 'worker-options.json',
];

/** cut short, or valid JSON that is not what the file holds */
for (const bad of [CUT, '[1]', 'null']) {
  test(`a file the server cannot read (${bad}) is moved aside whole and told, never replaced`, ALONE, async (t) => {
    // the bots are a list, and what a mod's page saved may be anything
    const damaged = DAMAGED.filter((name) => bad !== '[1]' || (name !== 'messengers.json' && name !== 'mods/notes/.store/list.json'))
      .filter((name) => bad !== 'null' || name !== 'mods/notes/.store/list.json');
    const data = await folder(t, 0, Object.fromEntries(damaged.map((name) => [name, bad])), NEW);
    const page = await data.server.connect();
    await page.wait('hello');
    // what would write over them
    page.send({ t: 'presence', active: true, input: true });
    await ask(page, { t: 'modStoreGet', id: 'notes', name: 'list' }, 'modStore');
    await ask(page, { t: 'modStoreSet', id: 'notes', name: 'list', value: ['new'] }, 'modStore');
    page.send({ t: 'configureMod', id: 'notes', settings: { name: 'Lists', description: '', icon: 'puzzle', refresh: 0, refreshTrigger: null, env: [] } });
    await page.wait('mods', { mods: { 0: { name: 'Lists' } } });
    page.send({ t: 'renameAccount', id: '', name: 'Home' });
    await page.wait('accounts', { accounts: { 0: { name: 'Home' } } });
    await ask(page, { t: 'costs', fresh: true }, 'costs', { report: { scanning: false } });
    await data.stop();

    const files = filesUnder(data.server.office);
    const said = readFileSync(path.join(data.server.root, 'said'), 'utf8');
    const lost = damaged.filter((name) => {
      const aside = files.filter((file) => file.startsWith(`${name}.corrupt-`));
      return aside.length !== 1 || readFileSync(data.at(aside[0]), 'utf8') !== bad || !said.includes(path.basename(aside[0]));
    });
    assert.deepEqual(lost, []);
  });
}

test('a list set aside as damaged does not cost what it named its browser profile or its variables', ALONE, async (t) => {
  const damaged = ['accounts/side/.claude.json', 'mods-trashed.json', 'sessions.json'];
  const data = await folder(t, 0, Object.fromEntries(damaged.map((name) => [name, CUT])), NEW);
  await (await data.server.connect()).wait('accounts', { accounts: { 1: { loggedIn: true } } });
  await data.stop();
  // at the next start the damaged files are no longer there: only their copies say that the lists are not whole
  await (await data.open(NEW)).wait('hello');
  await (await data.open(NEW)).wait('hello');
  await data.stop();

  const files = filesUnder(data.server.office);
  for (const name of damaged) assert.ok(files.some((file) => file.startsWith(`${name}.corrupt-`) && readFileSync(data.at(file), 'utf8') === CUT), `${name} is kept`);
  assert.ok(files.includes(`browsers/${S1}/Preferences`), 'the profile of a session of the damaged list is there');
  assert.match(readFileSync(data.at('mods-env.json'), 'utf8'), /made-up-old-key/, 'the variables of a mod in the Trash are kept');
});

const FILED = { sections: [{ id: 'sec1', name: 'Later' }], placed: { [S1]: 'sec1', 'run:run00001': 'sec1' }, pinned: [S2] };

for (const name of ['sessions.json', 'teams.json']) {
  test(`a ${name} cut in half costs no pin nor filing, and they are right once it is put back`, ALONE, async (t) => {
    const data = await folder(t, 0, {}, NEW);
    const page = await data.server.connect();
    await page.wait('hello');
    await ask(page, { t: 'preferences', preferences: { listSections: FILED } }, 'preferences', { preferences: { listSections: { pinned: [S2] } } });
    await data.stop();
    const filed = () => (parsed(readFileSync(data.at('settings.json'), 'utf8')) as { listSections: typeof FILED }).listSections;
    assert.deepEqual(filed(), FILED);

    const whole = readFileSync(data.at(name), 'utf8');
    writeFileSync(data.at(name), whole.slice(0, whole.length / 2));
    await (await data.open(NEW)).wait('hello');
    await data.stop();
    assert.deepEqual(filed(), FILED, 'with the file set aside');

    for (const copy of filesUnder(data.server.office).filter((file) => file.startsWith(`${name}.corrupt-`))) rmSync(data.at(copy));
    writeFileSync(data.at(name), whole);
    await (await data.open(NEW)).wait('hello');
    await data.stop();
    assert.deepEqual(filed(), FILED, 'once it is put back');
  });
}

test('with a teams.json set aside, the runs made since still hold their agents in the sections', ALONE, async (t) => {
  const data = await folder(t, 0, {}, NEW);
  await (await data.server.connect()).wait('hello');
  await data.stop();
  // the copy of a damaged one, beside the runs saved since; an agent of one of them filed by its session
  writeFileSync(data.at('teams.json.corrupt-1'), CUT);
  const settings = parsed(readFileSync(data.at('settings.json'), 'utf8')) as object;
  writeFileSync(data.at('settings.json'), JSON.stringify({ ...settings, listSections: { ...FILED, placed: { [S3]: 'sec1' }, pinned: ['run:gone'] } }));
  await (await data.open(NEW)).wait('hello');
  await data.stop();
  const { listSections } = parsed(readFileSync(data.at('settings.json'), 'utf8')) as { listSections: typeof FILED };
  assert.deepEqual([listSections.placed, listSections.pinned], [{ 'run:run00001': 'sec1' }, ['run:gone']]);
});
