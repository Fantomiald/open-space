import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { newPilot } from '../shared/git.ts';
import type { ClientMessage, LoggedEvent, OfficeEvent, SessionInfo } from '../shared/protocol.ts';
import { computerScope } from './computer-scope.ts';
import { session } from './fixtures/stand-in-machine.ts';
import { asJson } from './json.ts';
import { fromMachine, toMachine } from './machine-messages.ts';
import { Normalizer } from './normalizer.ts';
import { DEFAULT_PREFERENCES } from './settings.ts';

const M = 'm1234567';
const HASH = `${'a'.repeat(64)}.png`;
/** what reaches the laptop of a message, as the page would get it */
const through = (message: unknown): Record<string, unknown> | null => {
  const found = fromMachine(M, JSON.parse(JSON.stringify(message)));
  return found && JSON.parse(JSON.stringify(found));
};
const events = (...list: unknown[]) => (through({ t: 'log', sessionId: 's1', events: list.map((ev, index) => ({ seq: index + 1, at: 1, ev })), truncated: false })!.events as LoggedEvent[]).map((each) => each.ev);

/** every field a session may carry */
const FULL: SessionInfo = session('s1', {
  ref: 'asked-1', forkOf: 'c0', claudeVersion: '2.1.0', compacting: 'auto', quietFrom: 3, effort: 'high', ultracode: true, fastMode: true, fastModeBlocked: 'cooldown', introducedAs: 'Lina',
  tags: ['Pro'], suggestedTag: 'PDF', title: 'Fix', titleDraft: true, named: true, untrusted: true, pending: [{ id: 'p', text: 'a key', since: 1 }], dismissedPending: ['q'],
  git: { dirty: 1, unpushed: 2, noUpstream: false, branch: 'main' },
  pullRequests: [{ forge: 'github', host: 'github.com', repo: 'a/b', number: 1, url: 'https://github.com/a/b/pull/1', title: 't', state: 'open', base: 'main', head: 'x', checks: 'success', review: 'none', headSha: 'abc', changesAt: 'now', watched: true, checkedAt: 1 }],
  repo: { root: '/r', main: '/r', branch: 'main' }, firstMessage: 'hi', manual: { tags: true, section: true, added: ['a'], removed: ['b'] }, autoTag: 'a', resting: true,
  queued: [{ id: 'q1', text: 'next', images: 1, files: 1, handoff: 'claude', relay: { from: 'codex', since: null }, quiet: true }], busySince: 2, remoteSession: 'r',
  permissions: [{ requestId: 'r1', who: 'chef', tool: 'Bash', detail: 'ls', canAlways: true, always: ['ls'], questions: [{ question: 'Which?', header: 'h', options: [{ label: 'a', description: 'b' }], multiSelect: false, hint: 'x' }], secrets: ['TOKEN'], declinable: true, diff: { path: 'a', created: false, added: 1, removed: 0, hunks: [{ oldStart: 1, newStart: 1, lines: ['+a'] }], truncated: true }, reason: 'why', cause: 'rule' }],
  secrets: ['TOKEN'], inheritedSecrets: ['TOKEN'], project: '/r', spawned: true, fromRun: true, strictModes: true, restWhenDone: true,
  subagents: [{ id: 'a1', name: 'n', type: 't', task: 'do' }], workers: [{ id: 'w1', name: 'n', worker: 'codex', kind: 'review', since: 1 }], background: [{ id: 'b1', description: 'd', kind: 'shell' }],
  scheduled: 1, pausedUntil: 2, pausedCrons: 1, lastWords: 'bye', result: { text: 'ok', turn: 1 }, error: 'e', turnFailed: true, signedOut: true, seenSeq: 1, unread: true, conversationId: 'c1', context: { used: 1, max: 2 }, agentCostUsd: 0.5,
  cache: { requests: [{ at: 1, model: 'm', fast: true, read: 1, write: 1, uncached: 1, output: 1, ttl: '5m', rebuild: 'idle', rebuildUsd: 0.1 }], totals: { requests: 1, read: 1, write: 1, uncached: 1, output: 1, rebuilds: 1, rebuildUsd: 0.1 } },
  remote: { url: '', state: 'connecting' }, chrome: { url: 'https://example.com', title: 't', at: 1, picture: { name: HASH, url: 'https://example.com', at: 1 } }, suggestion: 'go', accountsBrowser: 'shared', account: 'work',
  provider: 'codex', providerConversations: { codex: 'c' }, providerSeen: { claude: 1, codex: 2 }, providerModels: { codex: 'm' }, providerOptions: { codex: { effort: 'high' } }, agentOptions: [{ id: 'effort', name: 'Effort', category: 'thought_level', current: 'high', values: [{ id: 'low', name: 'Low', description: 'd' }, { id: 'high', name: 'High' }] }], commands: [{ name: 'x', description: 'd', argumentHint: 'a', aliases: ['y'] }],
  limitOrigin: { agent: 'claude', backAt: 1 }, agentLimits: { codex: 1 }, pendingHandoff: { from: 'claude', since: null }, pendingSwitch: { to: 'codex', reason: 'limit' }, accountChosen: true,
  worktree: { branch: 'b', base: 'main', root: '/r/w', mainRoot: '/r', home: '/r', status: { ahead: 1, behind: 0, files: 1, dirty: 0, head: 'abc' }, canPr: true, borrowed: true, merge: { step: 'failed', problem: { kind: 'git', text: 'no' }, thenOff: true } },
  checkout: '/r', toldPlace: '/r', toldSharedBrowser: true, toldChrome: true, toldSecrets: true, toldWorkers: true, agent: 'x', runEnd: 'succeeded', role: 'dev', allowedTools: ['Read'],
  restrict: { plugins: ['a@b'], mcpServers: ['c'], claudeMd: ['d'], skills: ['e'], autoMemoryOff: true },
});

describe('what a machine sends the laptop', () => {
  it('carries a session whole, under an id of the machine', () => {
    assert.deepEqual(through({ t: 'session', session: FULL }), { t: 'session', session: { ...FULL, id: `${M}_s1`, machine: M } });
  });

  it('says whose it is itself, and drops what names things the laptop does not have', () => {
    const sent = { ...FULL, machine: 'other000', team: { runId: 'r', teamId: 't', name: 'n', member: 'm' }, trigger: { id: 't', name: 'n' }, hidden: true, spawnedBy: 'a-laptop-session', unheardOf: 1 };
    assert.deepEqual(through({ t: 'session', session: sent })!.session, { ...FULL, id: `${M}_s1`, machine: M });
  });

  it('only ever names its own sessions, terminals, browsers and limit questions', () => {
    assert.equal((through({ t: 'session', session: session('a-laptop-session') })!.session as SessionInfo).id, `${M}_a-laptop-session`);
    assert.deepEqual(through({ t: 'forgotten', sessionId: 's1' }), { t: 'forgotten', sessionId: `${M}_s1` });
    assert.deepEqual(through({ t: 'terminalOpened', requestId: 'req', terminalId: 't1' }), { t: 'terminalOpened', requestId: 'req', terminalId: `${M}_t1`, machine: M });
    assert.deepEqual(through({ t: 'terminalOpened', requestId: 'req', error: 'no' }), { t: 'terminalOpened', requestId: 'req', error: 'no', machine: M });
    assert.deepEqual(through({ t: 'terminalOutput', terminalId: 't1', data: 'x', replay: true }), { t: 'terminalOutput', terminalId: `${M}_t1`, data: 'x', replay: true });
    assert.deepEqual(through({ t: 'terminalTabs', available: true, tabs: [{ id: 't1', sessionId: 's1', title: 'sh', exitCode: 0, shell: 'posix' }] })!.tabs, [{ id: `${M}_t1`, sessionId: `${M}_s1`, title: 'sh', exitCode: 0, shell: 'posix' }]);
    assert.deepEqual(through({ t: 'browser', sessionId: 's1', lane: 0, browser: null }), { t: 'browser', sessionId: `${M}_s1`, lane: 0, browser: null });
    const question = { id: 'q1', account: '', direction: 'away', resetsAt: null, sessions: ['s1'], answer: 'wait', agent: 'codex' };
    assert.deepEqual(through({ t: 'limitQuestions', questions: [question] }), { t: 'limitQuestions', questions: [{ ...question, id: `${M}_q1`, sessions: [`${M}_s1`] }], machine: M });
  });

  it('tells the Git panel whole, its links to the web only', () => {
    const file = { path: 'a.ts', status: 'modified', added: 1, removed: 0, patch: '@@', mine: true, by: 'Ada', truncated: true };
    const repo = { root: '/r', name: 'r', branch: 'x', base: 'main', onBase: false, behind: 1, unpushed: 2, published: true, remote: { host: 'github.com', repo: 'a/b' }, operation: 'merge', files: [file], more: 0, commits: [{ sha: 'abc1234', subject: 's', author: 'a', at: 1, pushed: false }] };
    const url = 'https://github.com/a/b/pull/1', at = { t: 'pr', sessionId: 's1', url };
    const detail = {
      url, number: 1, host: 'github.com', repo: 'a/b', title: 't', body: 'b', state: 'open', author: 'a', viewer: 'v', mine: true, canWrite: true, base: 'main', head: 'x', headSha: 'abc1234', conflicts: false, computing: false, held: false, needsReview: true,
      checks: [{ name: 'ci', state: 'failure', url, job: '1', run: '2', redOnBase: true }], threads: [{ id: 'T', path: 'a.ts', line: 3, side: 'new', resolved: false, outdated: true, trusted: true, url, comments: [{ id: 1, author: 'n', bot: true, body: 'x', at: 1 }] }],
      reviewers: [{ login: 'n', state: 'approved' }], methods: ['squash'], added: 1, removed: 0, files: 1, root: '/r', readAt: 1,
    };
    const pilot = { ...newPilot(), verdicts: { T: { verdict: 'fix', title: 'x', heard: 1 } }, choices: { T: 'a' }, fix: { status: 'ready', items: ['T'], from: 'abc', at: 1, replies: { T: 'ok' }, commits: ['d'], files: 1, auto: true }, points: [{ id: 'p', path: '', line: null, text: 't' }], heads: ['abc'], method: 'squash' };
    const messages = [
      { t: 'git', sessionId: 's1', state: { repos: [repo], outside: ['/x'], points: [{ id: 'p', path: 'a.ts', line: 1, text: 't', root: '/r' }], reviewing: false } }, { t: 'gitStale', sessionId: 's1' },
      { t: 'gitFiles', sessionId: 's1', root: '/r', range: { kind: 'commit', sha: 'abc1234' }, files: [file] }, { ...at, detail, pilot }, { ...at, pilot, error: 'no' }, { t: 'prFiles', sessionId: 's1', url, files: [file] },
    ];
    for (const message of messages) assert.deepEqual(through(message), { ...message, sessionId: `${M}_s1` });
    for (const outcome of [{ ok: true, url }, { ok: false, why: 'no', refused: 'push', conflict: ['a'] }]) assert.deepEqual(through({ t: 'gitDone', id: 'g1', outcome }), { t: 'gitDone', id: 'g1', outcome, machine: M });
    assert.equal(through({ ...at, url: 'javascript:alert(1)', pilot }), null);
    const planted = through({ ...at, detail: { ...detail, checks: [{ name: 'ci', state: 'failure', url: 'javascript:alert(1)' }] }, pilot })!.detail as { checks: unknown[] };
    assert.deepEqual(planted.checks, [{ name: 'ci', state: 'failure' }]);
    assert.deepEqual(toMachine(M, { t: 'git', sessionId: `${M}_s1` }), { t: 'git', sessionId: 's1' });
  });

  it('never tells of the apps of that Mac, nor turns them on there', () => {
    for (const message of [{ t: 'computer', sessionId: 's1', computer: null }, { t: 'computerApps', apps: [] }, { t: 'tools', state: {} }]) assert.equal(fromMachine(M, message), null);
    for (const message of [{ t: 'computer', sessionId: `${M}_s1`, action: 'on' }, { t: 'computerAnswer', sessionId: `${M}_s1`, cardId: 'c', answer: 'allow' }] as const) assert.equal(toMachine(M, message), null);
  });

  it('is nothing for a type not listed, or for what is not a message', () => {
    for (const message of [
      { t: 'devices', state: {} }, { t: 'keys', state: {} }, { t: 'accounts', accounts: [] }, { t: 'preferences' }, { t: 'mods', mods: [] }, { t: 'took', mid: 'x' }, { t: 'machine', id: M, sessions: [] },
      { t: 'constructor' }, { t: '__proto__' }, { t: 'toString' }, { t: 7 }, {}, [], 'hello', null, 4,
    ]) assert.equal(fromMachine(M, message), null, JSON.stringify(message));
  });

  it('drops a message of the wrong shape, never throws', () => {
    for (const message of [
      { t: 'session' }, { t: 'session', session: { ...FULL, id: undefined } }, { t: 'session', session: { ...FULL, id: 'a/b' } }, { t: 'session', session: { ...FULL, id: 'x'.repeat(92) } },
      { t: 'session', session: { ...FULL, name: { toString: null } } }, { t: 'session', session: { ...FULL, state: 'asleep' } }, { t: 'session', session: { ...FULL, subagents: 'none' } },
      { t: 'ev', sessionId: 's1', seq: 'one', at: 1, ev: { k: 'cleared' } }, { t: 'ev', sessionId: 's1', seq: 1, at: 1, ev: { k: 'say', who: 'chef', text: {} } }, { t: 'ev', sessionId: 's1', seq: 1, at: 1, ev: { k: 'constructor' } },
      { t: 'toast', kind: 'error', text: ['a'] }, { t: 'browser', sessionId: 's1', lane: -1, browser: null },
    ]) assert.equal(fromMachine(M, message), null, JSON.stringify(message));
  });

  it('offers the agents added there, which come without their command, and never keeps one', () => {
    const goose = { id: 'acp-goose', name: 'Goose', on: true, model: '' };
    const agents = (list: unknown) => (through({ t: 'preferences', preferences: { ...DEFAULT_PREFERENCES, agents: list }, roots: [], onboarded: true, claudeDefaults: { current: {}, outputStyles: [] } })!.preferences as { agents?: unknown }).agents;
    assert.deepEqual(agents([goose, { ...goose, id: 'acp-other', command: 'rm -rf /' }, { ...goose, id: 'not an id' }, 'junk']), [{ ...goose, command: '' }, { ...goose, id: 'acp-other', command: '' }]);
  });

  it('tells what an agent there can be set to, and drops what is not one of its options', () => {
    const effort = { id: 'effort', name: 'Effort', current: 'low', values: [{ id: 'low', name: 'Low' }, { id: 'high', name: 'High' }] };
    const details = (options: unknown) => (through({ t: 'workerStatus', workers: { codex: 'ready' }, details: { codex: { models: [], limits: [], options } } })!.details as { codex: { options?: unknown } }).codex.options;
    assert.deepEqual(details([effort, { id: 'broken' }, 'none', { ...effort, id: 'speed', values: 'all' }]), [effort]);
    assert.equal(details('all'), undefined);
    const kept = through({ t: 'session', session: { ...session('s1'), providerOptions: { codex: { effort: 'high', odd: 4 } } } })!.session as SessionInfo;
    assert.deepEqual(kept.providerOptions, { codex: { effort: 'high' } });
  });

  it('keeps the good of a list and drops the bad, and of a session’s optional fields', () => {
    assert.deepEqual(events({ k: 'cleared' }, { k: 'unheardOf' }, { k: 'note', text: 4 }, null, { k: 'error', message: 'm' }), [{ k: 'cleared' }, { k: 'error', message: 'm' }]);
    const kept = through({ t: 'session', session: { ...session('s1'), effort: 'huge', pullRequests: [{ url: 'javascript:alert(1)' }], tags: 'x', unknown: true } })!.session;
    assert.deepEqual(kept, { ...session(`${M}_s1`), pullRequests: [], machine: M });
  });

  it('leads nowhere but to web addresses and to names of kept files', () => {
    const artifact = { k: 'artifact', who: 'chef', title: 't', url: 'https://claude.ai/x', stored: HASH };
    assert.deepEqual(events({ ...artifact, bundle: 'abc/index.html' }, { ...artifact, url: 'javascript:alert(1)' }), [artifact]);
    assert.deepEqual(events({ ...artifact, stored: '../../secret' }), [{ ...artifact, stored: null }]);
    assert.deepEqual(events({ k: 'start', text: 'x', images: [HASH, '../secret'] }), [{ k: 'start', text: 'x', images: [HASH] }]);
  });

  it('never offers a key the machine’s vault holds', () => {
    const ask = { k: 'ask', who: 'chef', requestId: 'r', tool: 'secrets', detail: 'why', canAlways: false, secrets: ['A'] };
    assert.deepEqual(events({ ...ask, keys: { stored: [{ name: 'A' }], canSave: true } }), [ask]);
  });

  it('tells its sessions and what it is at each connection, without the rest of the hello', () => {
    const hello = {
      t: 'hello', claude: { found: true, version: '2', path: '/usr/bin/claude' }, roots: ['/home/x'], sessions: [session('s1'), { id: 'broken' }], commands: [{ name: 'a' }], folderCommands: { '/home/x': [{ name: 'b' }] },
      models: [{ value: 'default', label: 'Default', efforts: ['low'], fast: true, description: 'd' }], quota: { fiveHour: 1, resetsAt: null, windows: [{ name: 'five_hour', utilization: 1, resetsAt: null }], seenAt: 1 },
      preferences: { ...DEFAULT_PREFERENCES, model: 'opus' }, workerStatus: { codex: 'ready' }, workerDetails: { codex: { models: [{ id: 'a', name: 'A' }], limits: [{ percent: 1, windowMinutes: 2, resetsAt: 3 }], plan: 'p' } },
      browserAvailable: true, browsers: { 's1.1': { tabs: [{ id: 'T', url: 'u', title: 't' }], active: 'T', format: 'desktop', size: { width: 1, height: 2 }, pointer: { x: 0, y: 0, clicks: 1 }, typing: false } },
      device: { id: 'd', name: 'laptop', scope: computerScope() }, version: '2.6.2', boot: 'b', capabilities: ['protocol-1'], crew: [{ name: 'x' }], build: 'z', onboarded: true,
    };
    assert.deepEqual(through(hello), {
      t: 'machine', id: M, sessions: [{ ...session(`${M}_s1`), machine: M }],
      hello: {
        claude: { found: true, version: '2' }, roots: hello.roots, commands: hello.commands, folderCommands: hello.folderCommands, models: hello.models, quota: hello.quota,
        preferences: JSON.parse(JSON.stringify(through({ t: 'preferences', preferences: hello.preferences, roots: [], onboarded: true, claudeDefaults: { current: {}, outputStyles: [] } })!.preferences)),
        workerStatus: hello.workerStatus, workerDetails: hello.workerDetails, browserAvailable: true, browsers: { [`${M}_s1.1`]: hello.browsers['s1.1'] }, device: { scope: computerScope() },
      },
    });
    assert.equal((through(hello)!.hello as { preferences: { model: string } }).preferences.model, 'opus');
  });

  it('is not lost for one odd part of its hello', () => {
    const hello = {
      t: 'hello', sessions: [session('s1')], claude: 'here', roots: 4, commands: [], folderCommands: { '/a': 'none', '/b': [{ name: 'b' }] }, models: [], quota: { fiveHour: 'full' }, preferences: null,
      workerStatus: { codex: 'ready', kimi: 'asleep' }, browserAvailable: 'yes', browsers: { 's1.first': {}, s1: { tabs: [], active: null, format: 'watch', size: null, pointer: null, typing: false } }, device: { scope: computerScope() },
    };
    const found = through(hello) as { sessions: unknown[]; hello: Record<string, unknown> };
    assert.equal(found.sessions.length, 1);
    const { preferences, ...rest } = found.hello;
    assert.ok(preferences);
    assert.deepEqual(rest, { claude: { found: false }, roots: [], commands: [], folderCommands: { '/b': [{ name: 'b' }] }, models: [], quota: null, workerStatus: { codex: 'ready' }, browserAvailable: false, browsers: {}, device: { scope: computerScope() } });
  });

  // the real server sends a linked computer the card of the keys it holds
  it('keeps a waiting key request of a session, without the machine’s keys card', () => {
    const prompt = { requestId: 'r', who: 'chef', tool: 'os-secret', detail: 'why', canAlways: false, secrets: ['A'] };
    const found = through({ t: 'session', session: session('s1', { state: 'perm', permissions: [{ ...prompt, keys: { stored: [] } }] }) })!.session as SessionInfo;
    assert.deepEqual(found.permissions, [prompt]);
  });

  it('keeps a long real log whole', () => {
    const diff = { path: 'a', created: false, added: 40, removed: 0, hunks: [{ oldStart: 1, newStart: 1, lines: Array.from({ length: 40 }, () => '+a') }] };
    const all = Array.from({ length: 5000 }, () => ({ k: 'diff', who: 'chef', id: 'a', diff }));
    assert.deepEqual(events(...all), all);
  });

  it('reads so much of a list and no more, whatever its kind', () => {
    const many = Array.from({ length: 30_000 }, (_, index) => `/a/${index}`);
    assert.equal((through({ t: 'directories', directories: many })!.directories as string[]).length, 10_000);
    assert.equal((through({ t: 'commands', commands: many.map((name) => ({ name })) })!.commands as unknown[]).length, 10_000);
    const byFolder = Object.fromEntries(many.map((folder) => [folder, []]));
    const hello = { t: 'hello', sessions: [], models: [], commands: [], folderCommands: byFolder, browsers: {}, device: { scope: computerScope() } };
    assert.equal(Object.keys((through(hello)!.hello as { folderCommands: object }).folderCommands).length, 10_000);
  });

  it('reads so much of all the lists of one message together, however they are nested', () => {
    const items = Array.from({ length: 10_000 }, () => ({ text: 't', status: 'pending' }));
    const read = events(...Array.from({ length: 100 }, () => ({ k: 'plan', items }))) as { items?: unknown[] }[];
    const total = read.reduce((sum, each) => sum + (each.items?.length ?? 0), 0);
    assert.ok(total <= 500_000, `${total} items read`);
    // the next message starts afresh
    assert.equal(events({ k: 'plan', items })[0]!.k, 'plan');
  });

  it('reads of a machine’s settings only what its user could have set by hand', () => {
    const roots = Array.from({ length: 100_000 }, (_, index) => `/a/${index}`);
    const savedTags = Array.from({ length: 100_000 }, (_, index) => ({ name: `t${index}`, hint: '' }));
    const started = Date.now();
    const found = through({ t: 'preferences', preferences: { model: 'opus', roots, savedTags }, roots: [], onboarded: true, claudeDefaults: { current: {}, outputStyles: [] } })!.preferences as { model: string };
    // the whole list takes the settings parser most of a minute
    assert.ok(Date.now() - started < 5000, `${Date.now() - started} ms`);
    assert.equal(found.model, 'opus');
  });

  it('keeps the answers about a folder, a file or a panel, saying which machine a folder is on', () => {
    const byFolder = [
      { t: 'directories', directories: ['/a'] }, { t: 'folderInfo', cwd: '/a', repo: null }, { t: 'folderInfo', cwd: '/a', repo: { root: '/a', sub: '', branch: 'main', branches: ['main'], dirty: 0, merged: 0 } },
      { t: 'trustNeeded', cwd: '/a', code: { hooks: ['h'], mcpServers: [], settings: [], instructions: true } }, { t: 'folderCommands', cwd: '/a', commands: [] }, { t: 'commands', commands: [{ name: 'a' }] },
      { t: 'conversations', cwd: '/a', query: 'q', conversations: [{ id: 'c', title: 't', preview: 'p', updatedAt: 1, name: 'n', tags: ['a'], archived: true, match: { text: 't', start: 0, length: 1 } }] },
      { t: 'branches', cwd: '/a', root: '/a', branches: [{ branch: 'b', folder: null, base: 'main', name: 'n', conversation: 'c', at: 1, head: 'h', ahead: 0, dirty: 0, merged: true, claude: false, inUse: true }], failed: ['x'] },
      { t: 'paths', id: 1, query: 'q', paths: [{ path: 'a', folder: false }] }, { t: 'models', models: [] }, { t: 'quota', quota: { fiveHour: null, resetsAt: null, windows: [] } },
      { t: 'workerStatus', workers: { codex: 'signedOut' }, catalogFound: ['x'] }, { t: 'toast', kind: 'info', text: 'x' }, { t: 'claude', claude: { found: false } },
    ];
    for (const message of byFolder) assert.deepEqual(through(message), { ...message, machine: M }, message.t);
    const bySession = [
      { t: 'aside', sessionId: 's1', aside: { question: 'q', answer: 'a', state: 'answered', earlier: [{ question: 'q', answer: 'a' }] } }, { t: 'aside', sessionId: 's1', aside: null }, { t: 'partial', sessionId: 's1', who: 'chef', text: 'x' },
      { t: 'changes', sessionId: 's1', changes: { files: [{ path: 'a', status: 'added', added: 1, removed: 0, patch: '', binary: true, truncated: true }], added: 1, removed: 0, touched: 1 } },
      { t: 'folder', sessionId: 's1', folder: '', entries: [{ name: 'a', folder: true }] }, { t: 'folder', sessionId: 's1', folder: 'x', entries: null },
      { t: 'file', sessionId: 's1', file: { path: 'a', text: null, unreadable: 'binary', version: 'v', size: 1 }, outcome: 'read' },
      { t: 'inspection', sessionId: 's1', inspection: { view: 'mcp', servers: [{ name: 'n', state: 'failed', source: 'user', transport: 'stdio', tools: 0, error: 'e' }] } },
      { t: 'inspection', sessionId: 's1', inspection: { view: 'context', usage: { model: 'm', used: 1, max: 2, categories: [{ name: 'n', tokens: 1, kind: 'used' }], memoryFiles: [{ path: 'p', kind: 'k', tokens: 1 }], autoCompactAt: null } } },
      { t: 'inspection', sessionId: 's1', inspection: { view: 'usage', report: { plan: 'max', limits: [{ kind: 'weeklyModel', model: 'm', percent: 1, resetsAt: null }], session: { costUsd: 1, durationMs: 1, apiMs: 1, linesAdded: 1, linesRemoved: 1 }, week: { requests: 1, sessions: 1, skills: [{ name: 's', percent: 1 }], agents: [], mcpServers: [] } } } },
    ];
    for (const message of bySession) assert.deepEqual(through(message), { ...message, sessionId: `${M}_s1` }, message.t);
  });

  it('keeps every event of the recorded runs as it was', () => {
    let seen = 0;
    for (const name of readdirSync(new URL('./fixtures/', import.meta.url)).filter((each) => each.endsWith('.jsonl') && !each.startsWith('acp-'))) {
      const recorded: OfficeEvent[] = [];
      const normalizer = new Normalizer({ emit: (event) => recorded.push(event), onInit: () => {}, onCommands: () => {}, onQuota: () => {}, onResult: () => {}, onRequest: () => {}, onCancel: () => {}, onPartial: () => {} });
      for (const line of readFileSync(new URL(`./fixtures/${name}`, import.meta.url), 'utf8').split('\n').filter(Boolean)) normalizer.handle(asJson(JSON.parse(line)));
      for (const event of recorded) assert.deepEqual(events(event), [JSON.parse(JSON.stringify(event))], `${name}: ${event.k}`);
      seen += recorded.length;
    }
    assert.ok(seen > 100);
  });

  it('keeps each other kind of event whole', () => {
    const all = [
      { k: 'start', text: 't', images: [HASH], files: [{ id: `${'a'.repeat(16)}/x`, name: 'x', size: 1 }], handoff: true, quiet: true }, { k: 'init', model: 'm' }, { k: 'think', who: 'chef' },
      { k: 'say', who: 'chef', text: 't', provider: 'codex', renamed: 'r', relay: { to: 'codex', failure: { by: 'codex', cause: 'limit', reason: 'r' } } }, { k: 'plan', items: [{ text: 't', status: 'pending' }] },
      { k: 'hire', id: 'a', type: 't', name: 'n', task: 'x', prompt: 'p', workflow: 'w', worker: 'codex' }, { k: 'report', who: 'a', text: 't', provider: 'codex' },
      { k: 'leave', who: 'a', ok: true, tokens: 1, tools: 1, ms: 1, failure: { by: 'codex', cause: 'error', reason: 'r' } }, { k: 'ask_done', requestId: 'r', allow: false, cancelled: true },
      { k: 'end', ok: true, text: 't', ms: 1, stopped: true }, { k: 'peer', from: 'f', text: 't', subagent: 'a' }, { k: 'shell', id: 'i', command: 'c' }, { k: 'shell_done', id: 'i', code: null, output: 'o', ms: 1, byUser: true },
      { k: 'files', who: 'chef', caption: 'c', files: [{ title: 't', stored: HASH, image: true, page: true, video: true, size: 1 }], generated: { by: 'codex', prompt: 'p', width: 1, height: 1, run: 'r' } },
      { k: 'compact', auto: true, before: 2, after: 1, idle: true }, { k: 'cleared' }, { k: 'note', text: 't' }, { k: 'branch', what: 'merged', branch: 'b', base: 'main', behind: 1 }, { k: 'state', state: 'work', reason: 'r' },
    ];
    assert.deepEqual(events(...all), all);
  });

  it('keeps a result card and what its checks wrote, and nothing it was not told of', () => {
    const output = { lines: ['a'], total: 90, end: ['z'], tests: { passed: 2, failed: 0 } };
    const card = { k: 'files', who: 'chef', caption: 'c', files: [], result: { title: 'c', labels: [], checks: [{ command: 'npm test', label: 'Tests', status: 'passed', output, fixed: true }, { command: 'x', status: 'unseen' }] } };
    const done = { k: 'act_done', who: 'chef', id: 'i', ok: true, output };
    assert.deepEqual(events(card, done), [card, done]);
    assert.deepEqual(events({ ...card, result: { title: 'c', labels: [], checks: [{ command: 'x', status: 'toString' }] } }), [{ k: 'files', who: 'chef', caption: 'c', files: [] }]);
  });
});

describe('what the laptop sends a machine', () => {
  const own = `${M}_s1`;

  it('takes the machine off every id', () => {
    assert.deepEqual(toMachine(M, { t: 'send', sessionId: own, text: 'hi' }), { t: 'send', sessionId: 's1', text: 'hi' });
    assert.deepEqual(toMachine(M, { t: 'terminalInput', terminalId: `${M}_t1`, data: 'x' }), { t: 'terminalInput', terminalId: 't1', data: 'x' });
    assert.deepEqual(toMachine(M, { t: 'limitAnswer', questionId: `${M}_q`, choice: 'wait', sessions: [own] }), { t: 'limitAnswer', questionId: 'q', choice: 'wait', sessions: ['s1'] });
    assert.deepEqual(toMachine(M, { t: 'create', options: { cwd: '/a' }, machine: M } as ClientMessage), { t: 'create', options: { cwd: '/a' } });
    assert.deepEqual(toMachine(M, { t: 'tune', sessionId: own, options: { effort: 'high' } }), { t: 'tune', sessionId: 's1', options: { effort: 'high' } });
    const asked = { cwd: '/a', provider: 'codex' as const, providerOptions: { effort: 'high' } };
    assert.deepEqual(toMachine(M, { t: 'create', options: asked, machine: M } as ClientMessage), { t: 'create', options: asked });
  });

  it('refuses an id of another machine, or of this computer', () => {
    for (const message of [
      { t: 'send', sessionId: 's1', text: 'x' }, { t: 'send', sessionId: 'other000_s1', text: 'x' }, { t: 'terminalClose', terminalId: 't1' },
      { t: 'limitAnswer', questionId: `${M}_q`, choice: 'wait', sessions: [own, 's2'] }, { t: 'limitAnswer', questionId: 'q', choice: 'wait' },
      { t: 'directories', machine: 'other000' },
    ]) assert.equal(toMachine(M, message as ClientMessage), null, JSON.stringify(message));
  });

  it('sends nothing a linked computer may not do, a saved key of this computer least of all', () => {
    for (const message of [
      { t: 'secrets', sessionId: own, entries: [], stored: ['TOKEN'] }, { t: 'secrets', sessionId: own, entries: [{ name: 'A', value: 'v', scope: 'project' }] },
      { t: 'preferences', preferences: {} }, { t: 'sessionAccount', sessionId: own, account: '' }, { t: 'create', options: { cwd: '/a', account: 'work' } },
    ]) assert.equal(toMachine(M, message as ClientMessage), null, message.t);
  });
});

describe('the refusal of a session asked for', () => {
  it('keeps the id the page gave its request, and none that is not one', () => {
    assert.equal(through({ t: 'toast', kind: 'error', text: 'x', ref: 'asked-1' })!.ref, 'asked-1');
    assert.equal(through({ t: 'toast', kind: 'error', text: 'x', ref: ['a'] })?.ref, undefined);
  });
});
