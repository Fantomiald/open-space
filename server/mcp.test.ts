import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it, mock } from 'node:test';
import type { LibraryAgent } from '../shared/agents.ts';
import type { ModInfo } from '../shared/mods.ts';
import type { Preferences, PullRequestLink, SessionInfo, WorkerCli } from '../shared/protocol.ts';
import type { SimulatorApp } from '../shared/simulator-app.ts';
import type { SimulatorSettings, SimulatorSettingsAction } from '../shared/simulator-settings.ts';
import type { SimulatorState } from '../shared/simulator.ts';
import { ElementError } from './simulators.ts';
import { parseTeamInput, type Team, type TeamRun } from '../shared/teams.ts';
import type { DelegateRequest } from './workers/registry.ts';
import { DEFAULT_TRIGGER, parseTriggerInput, type RunTune, type Trigger, type TriggerAuthor } from '../shared/triggers.ts';
import { st } from './i18n/index.ts';
import { callTool, ExternalKey, handleMcp, MCP_SETTINGS, openSpaceMcpConfig, sessionMcpKey, TOOLS, toolsFor, type Caller, type OpenSpaceApi } from './mcp.ts';
import { DEFAULT_PREFERENCES, parsePreferences } from './settings.ts';
import { RUN_TOOLS } from './claude-process.ts';
import { Teams } from './teams.ts';
import { Triggers } from './triggers.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'mcp-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

/** A simulator whose screen the agent sees as 460 x 1000, and what it was asked; none is live until started. */
function fakeSimulator() {
  const asked: unknown[] = [];
  let live = false;
  const use: OpenSpaceApi['simulators']['use'] = {
    states: (): Record<string, SimulatorState> => (live ? { s1: { udid: 'U1', name: 'iPhone 18 Pro', version: 'iOS 27.3', phase: 'live' } as SimulatorState } : {}),
    devices: async () => [
      { udid: 'U2', name: 'iPhone 17', version: 'iOS 27.3', family: 'iphone', booted: true, sessionId: 's2', last: false },
      { udid: 'U1', name: 'iPhone 18 Pro', version: 'iOS 27.3', family: 'iphone', booted: false, sessionId: null, last: true },
    ],
    start: async (...args) => { asked.push(['start', ...args]); live = true; },
    startBeside: async (...args) => { if (!live) return null; asked.push(['startBeside', ...args]); return 's1'; },
    stop: async () => { live = false; },
    touch: async (...args) => { asked.push(['touch', ...args]); },
    swipe: async (...args) => { asked.push(['swipe', ...args]); },
    write: async (...args) => { asked.push(['write', ...args]); },
    button: async (...args) => { asked.push(['button', ...args]); },
    foldAndWait: async (...args) => { asked.push(['fold', ...args]); },
    look: async () => ({ data: 'abc', mediaType: 'image/jpeg', width: 460, height: 1000 }),
    agentSize: () => ({ width: 460, height: 1000 }),
    listElements: async () => '@e2 Button "Add"',
    touchElement: async (...args) => { asked.push(['touchElement', ...args]); if (args[1] === '@e9') throw new ElementError('gone'); return 'touched'; },
    settle: async () => 'screen: stable',
  };
  return { use, asked };
}
const noSimulator = fakeSimulator().use;

/** The app of a session's folder: launched, it runs, or fails with an error of the compiler when `broken`. */
function fakeApps(broken = false) {
  const asked: string[] = [];
  const base: SimulatorApp = {
    apps: [{ id: '.:expo', name: 'Randos', kind: 'expo' }], chosen: '.:expo', configuration: 'Debug', bundleId: 'com.exemple.randos', relaunch: false, outdated: false, phase: 'idle', step: null, file: '', since: 0, took: 0,
    failure: null, errors: [], output: '', metro: null, beside: {}, warned: 0, failed: 0,
  };
  let app = base;
  const start = (what: string) => async () => {
    asked.push(what);
    app = broken ? { ...base, phase: 'failed', failure: 'build', errors: [{ file: 'App.swift', line: 15, message: 'Cannot find x', code: 'x' }], output: 'long' } : { ...base, phase: 'running', failed: 1 };
    return app;
  };
  const apps: OpenSpaceApi['simulators']['apps'] = {
    look: () => app, choose: (_id, { app: id }) => { asked.push(`choose ${id}`); }, launch: start('launch'), reload: start('reload'), ended: async () => {}, stop: () => { asked.push('stop'); }, states: () => ({ s1: app }),
    logs: () => [{ n: 1, at: 0, level: 'info', text: 'ready' }, { n: 2, at: 0, level: 'error', text: 'no rando' }],
  };
  return { apps, asked };
}

/** The settings of a simulator: what was set, in order. */
function fakeSettings() {
  const set: SimulatorSettingsAction[] = [];
  const state: SimulatorSettings = { appearance: 'light', contrast: false, textSize: 'large', place: null, bundleId: 'com.exemple.randos', permissions: null };
  const settings: OpenSpaceApi['simulators']['settings'] = { act: async (_id, action) => { set.push(action); return state; }, read: async () => state };
  return { settings, set };
}

function fakeApi() {
  const triggers: Trigger[] = [];
  /** what each change made outside the page replaced, and the triggers deleted, as the real Triggers keeps them to restore */
  const history: { id: string; by: TriggerAuthor; prompt: string }[] = [];
  const deleted: { trigger: Trigger; by: TriggerAuthor }[] = [];
  let preferences: Preferences = { ...DEFAULT_PREFERENCES };
  const agents: LibraryAgent[] = [];
  const sessions: Parameters<OpenSpaceApi["startSession"]>[0][] = [];
  const done: string[] = [];
  const mods: ModInfo[] = [];
  const live = [{
    id: 's5', name: 'Hugo', cwd: '/work/app', state: 'perm', stateSince: 0, trigger: { id: 'abcdef1234', name: 'Jira' },
    permissions: [
      { requestId: 'r1', who: 'Hugo', tool: 'Bash', detail: 'npm install', canAlways: false },
      { requestId: 'r2', who: 'Hugo', tool: 'AskUserQuestion', detail: '', canAlways: false, questions: [{ question: 'Which?', header: 'Pick', options: [{ label: 'A', description: '' }], multiSelect: false }] },
      { requestId: 'r3', who: 'Hugo', tool: 'Bash', detail: 'Stripe', canAlways: false, secrets: ['STRIPE_KEY'] },
    ],
  }] as unknown as SessionInfo[];
  const runs: { id: string; tune?: RunTune }[] = [];
  const runsOfTeams = [{ id: 'run1', teamName: 'Release' }] as unknown as TeamRun[];
  const delegated: { sessionId: string; request: DelegateRequest }[] = [];
  let available: WorkerCli[] = [];
  const places = { free: true, locked: false };
  const api: OpenSpaceApi = {
    places: () => {
      const max = preferences.maxLive ?? 12;
      return { max, forRuns: max - 2, live: 4, setBy: places.locked ? 'OFFICE_MAX_LIVE' : 'settings' };
    },
    placeForRun: () => places.free,
    triggers: () => triggers,
    lastRuns: () => [],
    saveTrigger: async (id, raw, by) => {
      const before = id ? triggers.find((each) => each.id === id) : undefined;
      const parsed = parseTriggerInput(raw, before);
      if ('error' in parsed) return parsed;
      const trigger = { ...parsed.input, id: id ?? 'abcdef1234', token: 'secret-token-'.repeat(4), createdAt: 1 };
      if (before && by) history.push({ id: trigger.id, by, prompt: before.prompt });
      triggers.splice(0, triggers.length, ...triggers.filter((each) => each.id !== trigger.id), trigger);
      return { trigger };
    },
    deleteTrigger: async (id, by) => {
      const at = triggers.findIndex((each) => each.id === id);
      if (at < 0) return false;
      deleted.push({ trigger: triggers.splice(at, 1)[0], by });
      return true;
    },
    triggerHasKeys: (id) => id === 'keyed00001',
    runTrigger: async (id, tune) => { runs.push({ id, tune }); return { id: 'run00001', triggerId: id, at: 1, source: 'agent', outcome: 'started', sessionId: 's2' }; },
    startSession: async (options) => { sessions.push(options); return { id: 's9', name: 'Ada', cwd: options.cwd, permissionMode: 'auto', ...(options.account ? { account: options.account } : {}) } as SessionInfo; },
    accounts: () => ({ list: [
      { id: '', name: '', email: 'julien@example.com', plan: 'max', loggedIn: true, quota: { fiveHour: 0.42, resetsAt: null, windows: [] } },
      { id: 'perso', name: 'Perso', email: 'perso@example.com', loggedIn: true, quota: null },
      { id: 'pote', name: 'Pote', loggedIn: false, quota: null },
    ], defaultId: '' }),
    sessionAgents: () => [
      { cli: 'codex', name: 'Codex', refusal: null, models: [{ id: 'gpt-6-astra', name: '6 Astra' }, { id: 'gpt-6.3-astra', name: '6.3 Astra' }], model: 'gpt-6-astra' },
      { cli: 'gemini', name: 'Gemini', refusal: 'gemini is signed out.', models: [], model: '' },
      { cli: 'opencode', name: 'OpenCode', refusal: null, models: [], model: '' },
      { cli: 'acp-goose', name: 'Goose', refusal: null, models: [], model: '' },
    ],
    claudeModels: () => ['default', 'opus', 'sonnet'],
    setAccount: (id, account) => { done.push(`account ${id} ${account}`); return true; },
    agents: () => agents,
    createAgent: async (fields) => { const made = { ...fields, id: `a${agents.length + 1}`, preset: false, modified: false }; agents.push(made); return made; },
    roles: async () => [{ name: 'home-automation', description: 'Runs the house.', model: '' }],
    settings: () => preferences,
    changeSettings: async (changes) => { preferences = { ...preferences, ...parsePreferences(changes) }; },
    saveDashboards: async (dashboards) => { preferences = { ...preferences, dashboards }; },
    saveListSections: async (listSections) => { preferences = { ...preferences, listSections }; },
    keepSite: async (site) => { done.push(`keep ${site}`); preferences = { ...preferences, keptSites: [...preferences.keptSites, site] }; },
    callerFolder: (caller) => ('session' in caller && caller.session === 's1' ? '/work/app' : null),
    sessions: () => live,
    address: (id) => (id === 's5' ? 'Jira 3' : undefined),
    lastWords: () => 'Plan ready.',
    send: (id, text) => { done.push(`send ${id} ${text}`); },
    answer: (id, requestId, decision) => { done.push(`answer ${id} ${requestId} ${decision}`); },
    reply: (id, requestId, answers) => { done.push(`reply ${id} ${requestId} ${JSON.stringify(answers)}`); },
    interrupt: (id) => { done.push(`stop ${id}`); },
    rest: async (id) => { done.push(`rest ${id}`); },
    remote: (id, enabled) => { done.push(`remote ${id} ${enabled}`); },
    rename: (id, name) => { done.push(`rename ${id} ${name}`); },
    setTags: (id, tags) => {
      done.push(`tags ${id} ${tags.join('|')}`);
      const tagged = live.find((each) => each.id === id);
      if (tagged) tagged.tags = [...tags];
    },
    setPending: (id, items) => { done.push(`pending ${id} ${JSON.stringify(items)}`); return []; },
    showResult: async (id, request) => {
      if (request.title === 'Other') return 'oneCard';
      if (request.items[0]?.path === '/work/app/gone.png') return { missing: ['/work/app/gone.png'] };
      done.push(`result ${id} ${request.title} ${request.items.map((item) => item.label).join('|')}`);
      return request.checks.map(({ command }) => ({ command, status: command === 'npm test' ? 'passed' as const : 'unseen' as const }));
    },
    finish: (id, quiet) => { done.push(`finish ${id}${quiet ? ' quiet' : ''}`); },
    switchBrowser: (id, browser) => { done.push(`browser ${id} ${browser}`); return browser === 'shared' ? 'same' : 'switching'; },
    sendFile: async (bot, file) => { done.push(`file ${bot} ${file}`); },
    setBotModel: (bot, model) => { done.push(`model ${bot} ${model}`); },
    notify: async (bot, id, text) => { done.push(`notify ${bot} ${id} ${text}`); },
    follow: (bot, id, mode) => { done.push(`follow ${bot} ${id} ${mode}`); },
    bots: () => [{ id: 'bot00001', name: 'Work', username: 'work_team_bot' }],
    mods: () => mods,
    modGuide: () => '# the rules',
    createMod: async (request, bySession, fromRun) => {
      const mod: ModInfo = { id: 'couts', name: 'couts', description: '', icon: 'puzzle', logo: null, width: 380, height: 320, draft: true, refresh: 0, env: [], envSet: [], folder: '/mods/couts', url: '/mods/k/couts/', version: 0, unread: false, dataAt: null, addedAt: 0, opened: false, trigger: null, pipeline: null, refreshTrigger: null, catalog: null, connection: null, uses: null, connected: false };
      if (!mods.some((each) => each.id === mod.id)) mods.push(mod);
      done.push(`mod ${request}${bySession ? '' : ' by the caller'}${fromRun ? ' from a run' : ''}`);
      return { mod, sessionId: bySession ? 's9' : null };
    },
    editMod: async (id, request, fromRun) => {
      if (!mods.some((mod) => mod.id === id)) return null;
      done.push(`change ${id} ${request}${fromRun ? ' from a run' : ''}`);
      return { sessionId: 's9' };
    },
    callMod: async (mod, operation, args, acts) => {
      done.push(`call ${mod.id} ${operation} ${JSON.stringify(args)}${acts ? ' acts' : ''}`);
      return operation === 'move' && !args.set ? { ok: false, reason: 'failed', message: 'Deliverable URL is required', fields: [{ id: 'customfield_1', name: 'Deliverable URL', kind: 'url' }] } : { ok: true, value: operation === 'me' ? { id: 'me-1' } : null };
    },
    savedNames: () => ['tasks'],
    savedInMod: async (_id, name) => (name === 'tasks' ? [{ id: 't1', title: 'Call' }] : null),
    saveInMod: (id, name, value) => { done.push(`save ${id} ${name} ${JSON.stringify(value)}`); return true; },
    deleteMod: async (id) => {
      const at = mods.findIndex((mod) => mod.id === id);
      if (at < 0) return false;
      mods.splice(at, 1);
      return true;
    },
    reportPoints: () => 1,
    reportReview: async () => 2,
    linkPullRequest: async (id, asked, watch) => { done.push(`link ${id} ${JSON.stringify(asked)} ${watch}`); return { url: 'url' in asked ? asked.url : '', watched: watch } as PullRequestLink; },
    // only #12 is linked
    watchPullRequest: (id, url, watched) => { done.push(`watch ${id} ${url} ${watched}`); return url.endsWith('/pull/12') ? { url, watched } as PullRequestLink : null; },
    simulators: { offeredTo: () => false, use: noSimulator, apps: fakeApps().apps, settings: fakeSettings().settings },
    workers: {
      available: () => available,
      imageWorkers: () => (['opencode', 'gemini', 'codex'] as WorkerCli[]).filter((cli) => available.includes(cli)),
      delegate: (sessionId, request) => {
        delegated.push({ sessionId, request });
        return request.task === 'refused' ? { error: 'Too many workers.' } : { id: 'w1', name: 'Bob' };
      },
      list: () => [{ id: 'w1', name: 'Bob', worker: 'codex', kind: 'review', since: 1 }],
      stop: (_sessionId, id) => id === 'w1',
    },
    teams: () => [], teamRuns: () => runsOfTeams, saveTeam: async () => ({ error: 'unknown' as const }), launchTeam: async () => ({ error: 'unknown' }),
    teamOf: () => null, teamStatus: () => null, startTeammate: async () => false, teamSay: async () => ({ error: 'notInTeam' as const }), teamSendBack: async () => ({ error: 'unknown' as const }),
    tagTeamRun: async () => {},
    stopTeamRun: async (runId) => { done.push(`stop run ${runId}`); },
    haltTeamRun: async (runId) => { done.push(`halt run ${runId}`); return runId === 'run1'; },
    continueTeamRun: async (runId) => { done.push(`continue run ${runId}`); return false; },
    reopenTeamRun: async (runId) => { done.push(`reopen run ${runId}`); return { error: 'This run cannot reopen.' }; },
    renameTeamRun: async (runId, name) => { done.push(`rename run ${runId} ${name}`); },
    dismissSuggestedTag: (id) => { done.push(`dismiss ${id}`); },
    renameTag: async (from, to) => { done.push(`retag ${from} ${to}`); },
    tune: async (id, change) => { done.push(`tune ${id} ${JSON.stringify(change)}`); },
    duplicate: async (id) => { done.push(`duplicate ${id}`); return { id: 's10', name: 'Copy' } as SessionInfo; },
    messages: async () => [{ seq: 4, at: 0, text: 'First ask' }, { seq: 9, at: 0, text: 'x'.repeat(400) }],
    fork: async (id, before) => { done.push(`fork ${id} ${before}`); return { id: 's11', name: 'Fork' } as SessionInfo; },
    previewRewind: async (id, before) => { done.push(`preview ${id} ${before}`); return { exchanges: 2, files: ['a.ts'] }; },
    rewind: async (id, before, files) => { done.push(`rewind ${id} ${before} ${files}`); },
    undoRewind: async (id) => { done.push(`undo ${id}`); },
    retry: async (id, model) => { done.push(`retry ${id} ${model}`); },
    markUnread: (id) => { done.push(`unread ${id}`); },
    machines: () => [{ id: 'm1', name: 'Mini', address: 'mini.ts.net', state: 'online', sessions: [{ id: 'm1_a', name: 'Far', cwd: '/srv/app', state: 'work' } as SessionInfo] }],
    startOnMachine: async (machine, options) => { done.push(`machine ${machine} ${JSON.stringify(options)}`); return { id: 'm1_b', name: 'New', cwd: options.cwd, permissionMode: options.permissionMode } as SessionInfo; },
    catalog: () => [{ id: 'kanban', name: { fr: 'Kanban', en: 'Kanban' }, description: { fr: 'Tes tâches', en: 'Your tasks' }, version: 1, env: [], connection: null, icon: 'puzzle', width: 1, height: 1, refresh: 0 }],
    installMod: (entry, another) => { done.push(`install ${entry} ${another}`); return { id: entry, name: 'Kanban' } as ModInfo; },
    macApps: { offeredTo: (id) => id === 's1', turnOn: async (id) => { done.push(`mac ${id}`); return 'unconfirmed'; } },
    connectTool: (id, name) => { done.push(`connect ${id} ${name}`); return name === 'linear' ? 'connected' : 'opened'; },
    configureMod: async (id, settings) => { done.push(`configure ${id} ${JSON.stringify(settings)}`); },
    teamVerdict: async () => ({ error: 'notInTeam' as const }),
  };
  return { places, api, triggers, history, deleted, sessions, agents, done, runs, delegated, preferences: () => preferences, hire: (clis: WorkerCli[]) => { available = clis; } };
}

const S1: Caller = { session: 's1' };
const EXTERNAL: Caller = { external: true };
const BOT: Caller = { messenger: 'bot00001' };

const call = async (api: OpenSpaceApi, method: string, params: Record<string, unknown> = {}, caller: Caller = S1) => {
  const reply = await handleMcp(api, caller, JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }), '1.0.0');
  return reply.json as { result?: Record<string, unknown>; error?: { code: number } };
};
const tool = async (api: OpenSpaceApi, name: string, args: Record<string, unknown> = {}, caller: Caller = S1) => {
  const { result } = await call(api, 'tools/call', { name, arguments: args }, caller);
  const content = (result!.content as { text: string }[])[0].text;
  return { text: content, isError: result?.isError === true };
};

describe('show_result', () => {
  const items = [{ path: '/work/app/before.png', label: 'Before' }, { path: '/work/app/after.png', label: 'After' }];

  it('shows a card, and tells which checks Atrium did not see pass', async () => {
    const { api, done } = fakeApi();
    assert.equal((await tool(api, 'show_result', { title: 'Export', items, checks: ['npm test'] })).text, 'shown');
    assert.deepEqual(done, ['result s1 Export Before|After']);
    assert.match((await tool(api, 'show_result', { title: 'Export', items, checks: ['npm test | tail'] })).text, /npm test \| tail \(unseen\)/);
  });

  it('refuses what has nothing to see, a second card in a turn, and a missing file', async () => {
    const { api, done } = fakeApi();
    for (const args of [{ items }, { title: 'Export' }, { title: 'Export', items: [{ path: '/work/app/server.ts', label: 'Code' }] }, { title: 'Export', items: Array(9).fill(items[0]) }, { title: 'Other', items }, { title: 'Export', items: [{ path: '/work/app/gone.png', label: 'Gone' }] }]) {
      assert.equal((await tool(api, 'show_result', args)).isError, true, JSON.stringify(args));
    }
    assert.deepEqual(done, []);
  });

  it('is only for a session', () => {
    assert.ok(!toolsFor(EXTERNAL).some((each) => each.name === 'show_result') && !toolsFor(BOT).some((each) => each.name === 'show_result'));
  });
});

describe('what the app does and an agent may too', () => {
  const people = (over: Partial<SessionInfo> = {}) => [
    { id: 's1', name: 'Ada', cwd: '/work/app', state: 'work', permissions: [], permissionMode: 'acceptEdits', ...over },
    { id: 'child', name: 'Bob', cwd: '/work/app', state: 'wait', permissions: [], permissionMode: 'auto', spawnedBy: 's1' },
    { id: 'peer', name: 'Cy', cwd: '/work/app', state: 'wait', permissions: [], permissionMode: 'manual', provider: 'codex' },
    { id: 'free', name: 'Di', cwd: '/work/app', state: 'wait', permissions: [], permissionMode: 'auto' },
    { id: 'zoe', name: 'Zoé', cwd: '/work/app', state: 'wait', permissions: [], permissionMode: 'manual', team: { runId: 'r', teamId: 't', name: 'P', member: 'm1' } },
  ] as unknown as SessionInfo[];
  const among = (over: Partial<SessionInfo> = {}) => {
    const fake = fakeApi();
    return { ...fake, api: { ...fake.api, sessions: () => people(over) } as OpenSpaceApi };
  };
  const refused = async (api: OpenSpaceApi, name: string, args: Record<string, unknown>, caller: Caller = S1) => assert.equal((await tool(api, name, args, caller)).isError, true, `${name} ${JSON.stringify(args)}`);

  it('has a session write to another in its own name, never to a freer one, a pipeline\'s agent or itself', async () => {
    const { api, done } = among();
    assert.equal((await tool(api, 'send_message', { sessionId: 'peer', text: 'Ready?' })).isError, false);
    assert.match(done[0], /^send peer \(.*« Ada ».*sessionId "s1".*\)\n\nReady\?$/s);
    assert.equal((await tool(api, 'send_message', { sessionId: 'child', text: 'Go' })).isError, false, 'one it started, whatever its mode');
    for (const sessionId of ['free', 'zoe', 's1', 'nope']) await refused(api, 'send_message', { sessionId, text: 'Go' });
    assert.equal(done.length, 2);
  });

  it('keeps what runs without the user to the sessions it started', async () => {
    for (const over of [{ trigger: { id: 'abcdef1234', name: 'Night' } }, { fromRun: true as const }, { team: { runId: 'r2', teamId: 't', name: 'P', member: 'lead' } }]) {
      const { api, done } = among({ ...over, permissionMode: 'auto' } as Partial<SessionInfo>);
      await refused(api, 'send_message', { sessionId: 'peer', text: 'Go' });
      await refused(api, 'fork_session', { prompt: 'Go' });
      await refused(api, 'list_machines', {});
      await refused(api, 'start_on_machine', { machine: 'Mini', cwd: '/srv/app', prompt: 'Go' });
      await refused(api, 'connect_tool', { tool: 'notion' });
      assert.deepEqual(done, []);
      assert.equal((await tool(api, 'send_message', { sessionId: 'child', text: 'Go' })).isError, false);
    }
  });

  it('reads and forks its own conversation or one it started, from a message', async () => {
    const { api, done } = among();
    const messages = JSON.parse((await tool(api, 'session_messages')).text) as { seq: number; text: string }[];
    assert.deepEqual(messages.map((each) => [each.seq, each.text.length]), [[4, 9], [9, 301]]);
    assert.equal(JSON.parse((await tool(api, 'fork_session', { before: 4, prompt: 'Other way' })).text).id, 's11');
    await tool(api, 'fork_session', { sessionId: 'child' });
    assert.deepEqual(done, ['fork s1 4', 'send s11 Other way', 'fork child null']);
    await refused(api, 'session_messages', { sessionId: 'peer' });
    await refused(api, 'fork_session', { sessionId: 'peer' });
    await refused(api, 'fork_session', { before: 'x' });
    assert.equal((await tool(api, 'session_messages', { sessionId: 'peer' }, EXTERNAL)).isError, false);
    await refused(api, 'session_messages', {}, EXTERNAL);
  });

  it('rewinds and retries only a session it started, and changes nothing in plan mode', async () => {
    const { api, done } = among();
    await tool(api, 'rewind_session', { sessionId: 'child', before: 4, preview: true });
    await tool(api, 'rewind_session', { sessionId: 'child', before: 4 });
    await tool(api, 'rewind_session', { sessionId: 'child', before: 4, files: true });
    await tool(api, 'rewind_session', { sessionId: 'child', undo: true });
    await tool(api, 'retry_session', { sessionId: 'child', model: 'opus' });
    assert.deepEqual(done, ['preview child 4', 'rewind child 4 false', 'rewind child 4 true', 'undo child', 'retry child opus']);
    for (const sessionId of ['s1', 'peer', 'nope']) {
      await refused(api, 'rewind_session', { sessionId, before: 4 });
      await refused(api, 'retry_session', { sessionId });
    }
    await refused(api, 'rewind_session', { sessionId: 'child' });
    const planning = among({ permissionMode: 'plan' });
    await refused(planning.api, 'rewind_session', { sessionId: 'child', before: 4, files: true });
    await refused(planning.api, 'retry_session', { sessionId: 'child' });
    await refused(planning.api, 'fork_session', {});
    assert.deepEqual(planning.done, []);
  });

  it('starts a session on another computer, never freer than itself', async () => {
    const { api, done } = among();
    assert.equal(JSON.parse((await tool(api, 'list_machines')).text)[0].sessions[0].id, 'm1_a');
    const started = JSON.parse((await tool(api, 'start_on_machine', { machine: 'mini', cwd: '/srv/app', prompt: 'Go', permissionMode: 'auto' })).text);
    assert.equal(started.permissionMode, 'acceptEdits');
    assert.equal(started.notes.length, 1);
    assert.match(done[0], /^machine m1 .*"text":"Go".*"permissionMode":"acceptEdits"/);
    await refused(api, 'start_on_machine', { machine: 'other', cwd: '/srv/app', prompt: 'Go' });
    await refused(api, 'start_on_machine', { machine: 'mini', prompt: 'Go' });
  });

  it('marks unread, installs a mod of the catalogue and sets the rail\'s shortcuts', async () => {
    const { api, done, preferences } = among();
    await tool(api, 'mark_unread');
    assert.equal(JSON.parse((await tool(api, 'install_mod')).text)[0].entry, 'kanban');
    await tool(api, 'install_mod', { entry: 'kanban' });
    await refused(api, 'install_mod', { entry: 'nope' });
    assert.deepEqual(done, ['unread s1', 'install kanban false']);
    const railShortcuts = [{ kind: 'command', id: 'qa' }];
    assert.equal((await tool(api, 'update_settings', { settings: { railShortcuts } })).isError, false);
    assert.deepEqual(preferences().railShortcuts, railShortcuts);
    await refused(api, 'update_settings', { settings: { railShortcuts: [{ kind: 'mod', id: 'x' }] } });
    assert.equal((await tool(api, 'update_settings', { settings: { railHidden: ['tools'] } })).isError, false);
    assert.deepEqual(preferences().railHidden, ['tools']);
    await refused(api, 'update_settings', { settings: { railHidden: ['sessions'] } });
  });

  it('asks for the Mac\'s apps where a session may have them, and says when the yes did not come from the Mac', async () => {
    const { api } = among();
    const names = async (caller: Caller) => ((await call(api, 'tools/list', {}, caller)).result!.tools as { name: string }[]).map((each) => each.name);
    assert.ok((await names(S1)).includes('use_mac_apps'));
    assert.ok(!(await names({ session: 'peer' })).includes('use_mac_apps'));
    assert.match((await tool(api, 'use_mac_apps', { reason: 'Notes' })).text, /sur le Mac/);
    await refused(api, 'use_mac_apps', {}, { session: 'child' });
    const on = { ...api, macApps: { ...api.macApps, turnOn: async () => ({ missing: ['screen'] }) } } as OpenSpaceApi;
    assert.match((await tool(on, 'use_mac_apps', { reason: 'Notes' })).text, /Termine ton tour.*screen/);
  });

  it('opens the sign-in of a tool of the catalogue, and only of those', async () => {
    const { api, done } = among();
    assert.match((await tool(api, 'connect_tool', { tool: 'notion' })).text, /Termine ton tour/);
    assert.match((await tool(api, 'connect_tool', { tool: 'linear' })).text, /déjà connecté/);
    for (const id of ['figma', 'github', 'https://evil.example']) await refused(api, 'connect_tool', { tool: id });
    assert.deepEqual(done, ['connect s1 notion', 'connect s1 linear']);
  });
});

describe('the open-space MCP server', () => {
  it('lets the external program alone follow the sessions and answer them, never a request for keys', async () => {
    const { api, done } = fakeApi();
    const external = (await call(api, 'tools/list', {}, EXTERNAL)).result!.tools as { name: string }[];
    assert.equal(external.length, TOOLS.length - 31, 'all but send_file, set_model and follow_session, for a chat, and what a session does to itself, its pull requests and its team, its workers, its simulator and generate_image included');
    assert.ok(external.every((each) => !('for' in each)));
    assert.ok(!toolsFor(S1).some((each) => ['answer_permission', 'stop_session'].includes(each.name)));
    assert.equal((await tool(api, 'answer_permission', { sessionId: 's5', requestId: 'r1', decision: 'allow' })).isError, true, 'a session cannot approve');
    const widened = { name: 'Push', prompt: 'Go', kind: 'cron', allowedTools: ['Bash(git push *)'] };
    assert.equal((await tool(api, 'create_trigger', widened)).isError, true, 'nor give a trigger rights');
    assert.equal((await tool(api, 'create_trigger', { ...widened, cwd: '/work/app' }, EXTERNAL)).isError, false);
    const listed = JSON.parse((await tool(api, 'list_sessions', {}, EXTERNAL)).text);
    assert.deepEqual(listed[0].waitsFor.map((each: { kind: string }) => each.kind), ['permission', 'question', 'keys']);
    assert.equal(listed[0].lastWords, 'Plan ready.');
    assert.equal(listed[0].trigger, 'Jira');
    assert.equal(listed[0].address, 'Jira 3', 'the name SendMessage reaches it by, when it is not its name');
    assert.equal((await tool(api, 'answer_permission', { sessionId: 's5', requestId: 'r1', decision: 'always' }, EXTERNAL)).isError, true, 'no always without canAlways');
    await tool(api, 'answer_permission', { sessionId: 's5', requestId: 'r1', decision: 'allow' }, EXTERNAL);
    await tool(api, 'answer_permission', { sessionId: 's5', requestId: 'r2', answers: { 'Which?': 'A' } }, EXTERNAL);
    assert.equal((await tool(api, 'answer_permission', { sessionId: 's5', requestId: 'r3', decision: 'allow' }, EXTERNAL)).isError, true);
    await tool(api, 'send_message', { sessionId: 's5', text: 'Go' }, EXTERNAL);
    const stopped = await tool(api, 'stop_session', { sessionId: 's5' }, EXTERNAL);
    assert.match(stopped.text, /keeps its place.*rest_session/);
    assert.equal((await tool(api, 'stop_session', { sessionId: 'nope' }, EXTERNAL)).isError, true);
    await tool(api, 'rest_session', { sessionId: 's5' }, EXTERNAL);
    assert.equal((await tool(api, 'rest_session', { sessionId: 'nope' }, EXTERNAL)).isError, true);
    assert.deepEqual(done, ['answer s5 r1 allow', 'reply s5 r2 {"Which?":"A"}', 'send s5 Go', 'stop s5', 'rest s5']);
  });

  it('gives rest_session to those who follow the sessions, and to a session for those it started itself only', async () => {
    assert.ok(toolsFor(EXTERNAL).some((each) => each.name === 'rest_session'));
    assert.ok(toolsFor(BOT).some((each) => each.name === 'rest_session'));
    assert.ok(toolsFor(S1).some((each) => each.name === 'rest_session'));
    const { api, done } = fakeApi();
    const family = [
      { id: 's1', name: 'Ada', cwd: '/work/app', state: 'wait', permissions: [] },
      { id: 'child', name: 'Bob', cwd: '/work/app', state: 'wait', permissions: [], spawnedBy: 's1' },
      { id: 'stranger', name: 'Cy', cwd: '/work/app', state: 'wait', permissions: [], spawnedBy: 's7' },
    ] as unknown as SessionInfo[];
    const withFamily: OpenSpaceApi = { ...api, sessions: () => family };
    assert.equal((await tool(withFamily, 'rest_session', { sessionId: 'child' })).isError, false);
    const refused = await tool(withFamily, 'rest_session', { sessionId: 'stranger' });
    assert.equal(refused.isError, true);
    assert.match(refused.text, /create_session/);
    assert.equal((await tool(withFamily, 'rest_session', { sessionId: 's1' })).isError, true, 'not itself either');
    assert.equal((await tool(withFamily, 'rest_session', { sessionId: 'nope' })).isError, true);
    assert.equal((await tool(withFamily, 'rest_session', { sessionId: 'stranger' }, EXTERNAL)).isError, false, 'the external program rests any');
    assert.deepEqual(done, ['rest child', 'rest stranger']);
  });

  it('starts a session that closes when done from an automaton\'s run, hidden if its trigger says so, and kept from another session', async () => {
    const { api, sessions } = fakeApi();
    const callers = [
      { id: 'run1', name: 'Run', cwd: '/work/app', state: 'work', permissions: [], trigger: { id: 'abcdef1234', name: 'Night' } },
      { id: 'agent1', name: 'Zoé', cwd: '/work/app', state: 'work', permissions: [], team: { runId: 'teamrun1', teamId: 't1', name: 'P', member: 'm1' } },
      { id: 'mine', name: 'Max', cwd: '/work/app', state: 'work', permissions: [] },
    ] as unknown as SessionInfo[];
    const triggers = [{ ...DEFAULT_TRIGGER, id: 'abcdef1234', name: 'Night', cwd: '/work/app', prompt: 'go', token: 'x', createdAt: 1, spawned: 'hide' as const }];
    const runs = [{ id: 'teamrun1', teamId: 't1', teamName: 'P', at: 0, task: '', members: [], spawned: 'keep' as const }];
    const wired: OpenSpaceApi = { ...api, sessions: () => callers, triggers: () => triggers, teamRuns: () => runs };
    await tool(wired, 'create_session', { prompt: 'Make the tasks' }, { session: 'run1' });
    await tool(wired, 'create_session', { prompt: 'Look it up' }, { session: 'agent1' });
    await tool(wired, 'create_session', { prompt: 'Side task' }, { session: 'mine' });
    await tool(wired, 'create_session', { prompt: 'From the bot', cwd: '/work/app' }, EXTERNAL);
    assert.deepEqual(sessions.map((each) => [each.spawnedBy, each.afterwards]), [['run1', 'hide'], ['agent1', 'keep'], ['mine', 'keep'], [undefined, undefined]]);
  });

  const caller = (extra: Partial<SessionInfo> = {}) => ({ id: 'careful', name: 'Max', cwd: '/work/app', state: 'work', permissions: [], permissionMode: 'manual', ...extra }) as unknown as SessionInfo;
  const CAREFUL: Caller = { session: 'careful' };
  const spawning = (calling: SessionInfo) => {
    const made = fakeApi();
    const api: OpenSpaceApi = {
      ...made.api, sessions: () => [calling], settings: () => ({ ...made.api.settings(), permissionMode: 'auto' }),
      startSession: async (options) => {
        made.sessions.push(options);
        return { id: 's9', name: 'Ada', cwd: options.cwd, model: options.provider ? '' : options.model ?? '', permissionMode: options.permissionMode, ...(options.provider ? { provider: options.provider, providerModels: { [options.provider]: options.model } } : {}) } as SessionInfo;
      },
    };
    const start = async (args: Record<string, unknown>, from: Caller = CAREFUL) => tool(api, 'create_session', { prompt: 'Go', cwd: '/work/app', ...args }, from);
    return { ...made, api, start, started: async (args: Record<string, unknown>, from?: Caller) => JSON.parse((await start(args, from)).text) };
  };

  it('never starts a session above the calling session\'s mode, and says when it lowered it', async () => {
    const { start, started, sessions } = spawning(caller());
    const lowered = await started({ permissionMode: 'auto' });
    assert.equal(lowered.permissionMode, 'manual');
    assert.match(lowered.notes[0], /manual.*auto/);
    await start({});
    assert.equal((await started({ permissionMode: 'plan' })).notes, undefined);
    assert.deepEqual(sessions.map((each) => each.permissionMode), ['manual', 'manual', 'plan']);
    await start({ provider: 'opencode', permissionMode: 'auto' }, EXTERNAL);
    assert.deepEqual([sessions[3].permissionMode, sessions[3].provider], ['auto', 'opencode'], 'the external program has no mode to stay within');
  });

  it('starts a session on the agent another one names, by id or name, with its model', async () => {
    const { started, sessions } = spawning(caller({ permissionMode: 'auto' }));
    const codex = await started({ provider: 'Codex', model: '6.3 astra' });
    assert.deepEqual([codex.provider, codex.model, codex.permissionMode, codex.account, codex.notes], ['codex', 'gpt-6.3-astra', 'auto', undefined, undefined]);
    assert.equal((await started({ provider: 'claude', model: 'opus' })).provider, 'claude');
    assert.deepEqual(sessions.map((each) => [each.provider, each.model, each.spawnedBy]), [['codex', 'gpt-6.3-astra', 'careful'], [undefined, 'opus', 'careful']]);
  });

  it('starts nothing on an agent that is unknown, not ready, or asked to resume a Claude conversation, and says who is ready', async () => {
    for (const from of [CAREFUL, EXTERNAL]) {
      const { start, sessions } = spawning(caller());
      for (const [args, why] of [[{ provider: 'cursor' }, /cursor.*claude, codex/], [{ provider: 'gemini' }, /gemini is signed out.*claude, codex/], [{ provider: 'codex', resumeId: 'abc' }, /resumeId/], [{ provider: 7 }, /7/]] as const) {
        const refused = await start(args, from);
        assert.equal(refused.isError, true, JSON.stringify(args));
        assert.match(refused.text, why);
      }
      assert.equal(sessions.length, 0);
    }
  });

  it('falls back on the default model, never silently, and names what an agent does not take', async () => {
    const { started, sessions } = spawning(caller({ permissionMode: 'auto' }));
    const unknown = await started({ provider: 'codex', model: 'opus', account: 'perso', effort: 'high', remote: true });
    assert.equal(unknown.model, 'gpt-6-astra', 'its default');
    assert.match(unknown.notes[0], /opus.*gpt-6-astra.*gpt-6\.3-astra/);
    assert.match(unknown.notes[1], /account, effort, remote/);
    const unchecked = await started({ provider: 'opencode', model: 'x/y' });
    assert.equal(unchecked.model, 'x/y');
    assert.match(unchecked.notes[0], /x\/y/);
    const claude = await started({ model: 'gpt-6' });
    assert.equal(claude.model, 'default');
    assert.match(claude.notes[0], /gpt-6/);
    assert.equal((await started({ model: 'claude-opus-5-6' })).notes, undefined);
    assert.deepEqual(sessions.map((each) => [each.model, each.account]), [[undefined, undefined], ['x/y', undefined], [undefined, undefined], ['claude-opus-5-6', undefined]]);
  });

  it('gives an agent no mode in which it would do more than its caller', async () => {
    const modes = async (permissionMode: string, provider: string) => (await spawning(caller({ permissionMode } as Partial<SessionInfo>)).started({ provider, permissionMode: 'auto' })).permissionMode;
    assert.deepEqual(await Promise.all(['plan', 'manual', 'acceptEdits', 'auto'].map((mode) => modes(mode, 'codex'))), ['plan', 'manual', 'manual', 'auto'], 'Codex runs commands unasked where it accepts edits');
    assert.deepEqual(await Promise.all(['plan', 'manual', 'acceptEdits', 'auto'].map((mode) => modes(mode, 'opencode'))), ['plan', 'manual', 'acceptEdits', 'auto']);
    assert.deepEqual(await Promise.all(['plan', 'manual', 'acceptEdits', 'auto'].map((mode) => modes(mode, 'Goose'))), ['plan', 'manual', 'manual', 'manual'], 'an added agent only gets what asks');
    const goose = await spawning(caller({ permissionMode: 'auto' })).started({ provider: 'acp-goose' });
    assert.ok(goose.notes.some((note: string) => /Goose/.test(note)), 'told its first turn may be refused');
  });

  it('keeps the agent closed to a chat, a run, a pipeline\'s agent and every session they started, claude included', async () => {
    const closed: [string, Partial<SessionInfo>][] = [['a run', { trigger: { id: 'abcdef1234', name: 'Night' } }], ['a pipeline\'s agent', { team: { runId: 'r', teamId: 't', name: 'P', member: 'm1' } as unknown as SessionInfo['team'] }], ['a session of theirs', { fromRun: true }]];
    for (const [label, extra] of closed) {
      const { api, start, sessions } = spawning(caller(extra));
      for (const provider of ['codex', 'claude']) assert.equal((await start({ provider })).text, st.triggers.mcp.sessionProviderFromPage, label);
      assert.equal(sessions.length, 0, label);
      await start({});
      assert.equal(sessions[0].fromRun, true, `${label}: what it starts stays closed too`);
      assert.doesNotMatch((await tool(api, 'list_accounts', {}, CAREFUL)).text, /codex/, label);
    }
    const { start, sessions } = spawning(caller());
    assert.equal((await start({ provider: 'codex' }, BOT)).text, st.triggers.mcp.sessionProviderFromPage);
    assert.equal(sessions.length, 0);
    await start({});
    assert.equal(sessions[0].fromRun, undefined);
  });

  it('lists the agents after the accounts, ready or why not, with their models', async () => {
    const { api } = spawning(caller());
    const agents = JSON.parse((await tool(api, 'list_accounts', {}, CAREFUL)).text).filter((each: { kind?: string }) => each.kind === 'agent');
    assert.deepEqual(agents[0], { kind: 'agent', id: 'codex', name: 'Codex', ready: true, defaultModel: 'gpt-6-astra', models: ['gpt-6-astra', 'gpt-6.3-astra'] });
    assert.deepEqual(agents[1], { kind: 'agent', id: 'gemini', name: 'Gemini', ready: false, why: 'gemini is signed out.' });
    assert.doesNotMatch((await tool(api, 'list_accounts', {}, BOT)).text, /codex/);
  });

  it('lets only the external program choose what becomes of the sessions a trigger or a pipeline starts', async () => {
    const { api } = fakeApi();
    const hiding = { name: 'Night', prompt: 'Go', kind: 'cron', cwd: '/work/app', spawned: 'hide' };
    const refused = await tool(api, 'create_trigger', hiding);
    assert.equal(refused.isError, true, 'a session would hide from the user what its runs start');
    assert.match(refused.text, /Atrium/);
    assert.equal((await tool(api, 'create_pipeline', { name: 'P', lead: { name: 'Nora' }, spawned: 'keep' })).isError, true);
    assert.equal((await tool(api, 'create_trigger', hiding, EXTERNAL)).isError, false);
  });

  it('lets a messenger\'s agent follow, write to and stop the sessions, send files, but never answer them; a session send files too', async () => {
    const { api, done } = fakeApi();
    const names = toolsFor(BOT).map((each) => each.name);
    assert.ok(['list_sessions', 'send_message', 'stop_session', 'set_remote', 'send_file', 'create_session'].every((name) => names.includes(name)));
    assert.ok(!names.includes('answer_permission'));
    assert.equal((await tool(api, 'answer_permission', { sessionId: 's5', requestId: 'r1', decision: 'allow' }, BOT)).isError, true);
    assert.equal((await tool(api, 'create_trigger', { name: 'Push', prompt: 'Go', kind: 'cron', cwd: '/work/app', allowedTools: ['Edit'] }, BOT)).isError, true, 'nor give a trigger rights');
    await tool(api, 'set_remote', { sessionId: 's5', enabled: true }, BOT);
    await tool(api, 'send_file', { path: '/work/app/shot.png' }, BOT);
    await tool(api, 'send_file', { path: '/work/app/report.pdf' }, S1);
    await tool(api, 'send_file', { path: '/work/app/a.png', bot: '@work_team_bot' }, S1);
    assert.match((await tool(api, 'send_file', { path: '/work/app/a.png', bot: 'Perso' }, S1)).text, /Work/, 'an unknown bot names the known ones');
    assert.deepEqual(done, ['remote s5 true', 'file bot00001 /work/app/shot.png', 'file bot00001 /work/app/report.pdf', 'file bot00001 /work/app/a.png'], 'a session sends to the only bot, or the one named');

    const captions: string[] = [];
    api.sendFile = async (_bot, _file, caption) => { captions.push(caption); };
    await tool(api, 'send_file', { path: '/work/app/a.png', caption: 'x'.repeat(1500) }, S1);
    assert.deepEqual(captions, ['x'.repeat(1500)], 'a long caption is not cut');
  });

  it('reads set_remote\'s enabled as a boolean, "true" and "false" included, and refuses anything else', async () => {
    const { api, done } = fakeApi();
    assert.equal((await tool(api, 'set_remote', { sessionId: 's5', enabled: 'true' }, BOT)).text, 'on');
    assert.equal((await tool(api, 'set_remote', { sessionId: 's5', enabled: 'False' }, BOT)).text, 'off');
    assert.equal((await tool(api, 'set_remote', { sessionId: 's5', enabled: false }, BOT)).text, 'off');
    assert.equal((await tool(api, 'set_remote', { sessionId: 's5', enabled: 'yes' }, BOT)).isError, true);
    assert.equal((await tool(api, 'set_remote', { sessionId: 's5' }, BOT)).isError, true);
    assert.deepEqual(done, ['remote s5 true', 'remote s5 false', 'remote s5 false']);
  });

  it('tells who sent a message, so that a bot follows the answer', async () => {
    const { api } = fakeApi();
    const callers: Caller[] = [];
    api.send = (_id, _text, caller) => { callers.push(caller); };
    await tool(api, 'send_message', { sessionId: 's5', text: 'go on' }, BOT);
    assert.deepEqual(callers, [BOT]);
  });

  it('passes a bot\'s words through its relay, and no one else\'s', async () => {
    const { api } = fakeApi();
    const texts: string[] = [];
    api.send = (_id, text) => { texts.push(text); };
    api.relay = (_bot, words) => `${words} [relayed]`;
    await tool(api, 'send_message', { sessionId: 's5', text: 'go push' }, BOT);
    await tool(api, 'send_message', { sessionId: 's5', text: 'go push' }, EXTERNAL);
    assert.deepEqual(texts, ['go push [relayed]', 'go push']);
  });

  it('gives a messenger\'s agent only the tools it needs', () => {
    assert.deepEqual(toolsFor(BOT).map((each) => each.name).sort(), ['create_session', 'follow_session', 'launch_pipeline', 'list_accounts', 'list_pipelines', 'list_sessions', 'list_triggers', 'rest_session', 'run_trigger', 'send_file', 'send_message', 'set_model', 'set_remote', 'stop_session', 'switch_account']);
    assert.ok(JSON.stringify(toolsFor(BOT)).length < 11_000, 'a few thousand tokens at most');
  });

  it('lets a messenger\'s agent launch a pipeline, its words relayed as the task', async () => {
    const { api } = fakeApi();
    const launched: { id: string; task: string; auto?: boolean }[] = [];
    api.relay = (_bot, words) => `${words} [relayed]`;
    api.launchTeam = async (id, task, _account, _choices, auto) => {
      launched.push({ id, task, auto });
      return { id: 'run00001', teamId: id, teamName: 'Ship', at: 0, task, members: [], leadSessionId: 's7' };
    };
    const reply = await tool(api, 'launch_pipeline', { id: 'team0001', task: 'ship the fix' }, BOT);
    assert.equal(reply.isError, false);
    assert.deepEqual(JSON.parse(reply.text), { runId: 'run00001', leadSessionId: 's7' });
    assert.deepEqual(launched, [{ id: 'team0001', task: 'ship the fix [relayed]', auto: false }]);
  });

  it('takes a pipeline agent\'s verdict from its own session only, never from the lead', async () => {
    const { api } = fakeApi();
    const given: string[] = [];
    api.teamVerdict = async (sessionId, ok, reason) => {
      given.push(`${sessionId} ${ok} ${reason}`);
      return sessionId === 's1' ? { ok: true } : { error: 'lead' };
    };
    assert.equal((await tool(api, 'pipeline_verdict', { ok: false, reason: 'tests red' })).text, 'ko');
    assert.equal((await tool(api, 'pipeline_verdict', { ok: true, reason: '' }, { session: 's2' })).isError, true);
    assert.equal((await tool(api, 'pipeline_verdict', { ok: true, reason: '' }, BOT)).isError, true, 'not a messenger\'s tool');
    assert.deepEqual(given, ['s1 false tests red', 's2 true ']);
  });

  it('lets a messenger\'s agent follow, mute or unfollow a session, and nothing else', async () => {
    const { api, done } = fakeApi();
    assert.equal((await tool(api, 'follow_session', { sessionId: 's5', mode: 'mute' }, BOT)).text, 'mute');
    assert.equal((await tool(api, 'follow_session', { sessionId: 's5', mode: 'loud' }, BOT)).isError, true);
    assert.equal((await tool(api, 'follow_session', { sessionId: 's5', mode: 'follow' }, S1)).isError, true);
    assert.deepEqual(done, ['follow bot00001 s5 mute']);
  });

  it('lets a session or the external program write a text to the user\'s chat, never a messenger\'s agent', async () => {
    const { api, done } = fakeApi();
    assert.ok(toolsFor(S1).some((each) => each.name === 'notify'));
    assert.ok(toolsFor(EXTERNAL).some((each) => each.name === 'notify'));
    assert.ok(!toolsFor(BOT).some((each) => each.name === 'notify'));
    assert.equal((await tool(api, 'notify', { text: '  Which branch?  ' }, S1)).isError, false);
    assert.equal((await tool(api, 'notify', { text: ' ' }, S1)).isError, true);
    assert.equal((await tool(api, 'notify', { text: 'hi' }, BOT)).isError, true);
    const sent = await tool(api, 'notify', { text: '  Build is green  ' }, EXTERNAL);
    assert.equal(sent.isError, false);
    assert.doesNotMatch(sent.text, /reply/, 'no reply comes back to the external program');
    assert.equal((await tool(api, 'notify', { text: ' ' }, EXTERNAL)).isError, true);
    assert.deepEqual(done, [`notify bot00001 ${(S1 as { session: string }).session} Which branch?`, 'notify bot00001 null Build is green']);
  });

  it('lets a messenger\'s agent change its own model, and no one else', async () => {
    const { api, done } = fakeApi();
    assert.ok(toolsFor(BOT).some((each) => each.name === 'set_model'));
    assert.ok(!toolsFor(S1).some((each) => each.name === 'set_model'));
    assert.ok(!toolsFor(EXTERNAL).some((each) => each.name === 'set_model'));
    assert.equal((await tool(api, 'set_model', { model: 'opus' }, BOT)).isError, false);
    assert.equal((await tool(api, 'set_model', { model: 'gpt-5' }, BOT)).isError, true);
    assert.equal((await tool(api, 'set_model', {}, BOT)).isError, true);
    assert.equal((await tool(api, 'set_model', { model: 'sonnet' }, S1)).isError, true);
    assert.deepEqual(done, ['model bot00001 opus']);
  });

  it('lets a session keep a site signed in in the shared browser, once, and only a real site', async () => {
    const { api, done } = fakeApi();
    assert.ok(toolsFor(S1).some((each) => each.name === 'keep_signed_in'));
    assert.ok(!toolsFor(EXTERNAL).some((each) => each.name === 'keep_signed_in'));
    assert.equal((await tool(api, 'keep_signed_in', { site: 'https://www.Notion.so/my-page?x=1' }, S1)).isError, false);
    assert.equal((await tool(api, 'keep_signed_in', { site: 'app.notion.so' }, S1)).isError, false, 'a subdomain of a kept site is kept already');
    assert.equal((await tool(api, 'keep_signed_in', { site: 'mail.google.com' }, S1)).isError, false, 'Google is always kept');
    assert.equal((await tool(api, 'keep_signed_in', { site: '127.0.0.1' }, S1)).isError, true);
    assert.equal((await tool(api, 'keep_signed_in', { site: '' }, S1)).isError, true);
    assert.deepEqual(done, ['keep notion.so']);
  });

  it('offers neither switch_browser nor keep_signed_in to a session on another agent, and refuses them', async () => {
    const { api, done } = fakeApi();
    const onCodex: OpenSpaceApi = { ...api, sessions: () => [{ id: 's1', name: 'Ada', cwd: '/work/app', provider: 'codex' } as SessionInfo] };
    assert.ok(!toolsFor(S1, [], true).some((each) => ['switch_browser', 'keep_signed_in', 'with_approval', 'use_mac_apps', 'connect_tool'].includes(each.name)));
    assert.ok(toolsFor(S1, [], true).some((each) => each.name === 'set_pending'));
    const list = await handleMcp(onCodex, S1, JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list' }), '1');
    const names = ((list.json as { result: { tools: { name: string }[] } }).result.tools).map((each) => each.name);
    assert.ok(!names.includes('switch_browser') && !names.includes('keep_signed_in'));
    assert.equal((await tool(onCodex, 'switch_browser', { browser: 'shared' }, S1)).isError, true);
    assert.equal((await tool(onCodex, 'keep_signed_in', { site: 'example.org' }, S1)).isError, true);
    assert.deepEqual(done, []);
  });

  it('lets a session switch its own browser, never a trigger\'s', async () => {
    const { api, done } = fakeApi();
    assert.ok(toolsFor(S1).some((each) => each.name === 'switch_browser'));
    assert.ok(!toolsFor(EXTERNAL).some((each) => each.name === 'switch_browser'));
    assert.ok(!toolsFor(BOT).some((each) => each.name === 'switch_browser'));
    assert.match((await tool(api, 'switch_browser', { browser: 'chrome', reason: 'tz-arcade' }, S1)).text, /tour/);
    assert.equal((await tool(api, 'switch_browser', { browser: 'shared', reason: 'x' }, S1)).isError, false);
    assert.equal((await tool(api, 'switch_browser', { browser: 'firefox', reason: 'x' }, S1)).isError, true);
    await tool(api, 'switch_browser', {}, S1);
    assert.deepEqual(done, ['browser s1 chrome', 'browser s1 shared', 'browser s1 chrome'], 'without arguments: the user\'s Chrome');
    assert.equal((await tool(api, 'create_trigger', { name: 'Arcade', prompt: '/tz-arcade', kind: 'cron', browser: 'chrome' }, S1)).isError, true, 'a session never puts a run on the user\'s Chrome');
    assert.equal((await tool(api, 'create_trigger', { name: 'Arcade', prompt: '/tz-arcade', kind: 'cron', cwd: '/work/app', browser: 'chrome' }, EXTERNAL)).isError, false);
  });

  it('lets a session set what a trigger\'s runs start without, since it only takes away', async () => {
    const { api, triggers } = fakeApi();
    const restrict = { plugins: ['*'], mcpServers: ['github'], claudeMd: ['/tmp/work/CLAUDE.md'], skills: ['deploy'], autoMemoryOff: true };
    assert.equal((await tool(api, 'create_trigger', { name: 'Lean', prompt: 'Go', kind: 'cron', restrict }, S1)).isError, false);
    assert.deepEqual(triggers[0].restrict, restrict);
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, restrict: { mcpServers: [] } }, S1)).isError, false);
    assert.deepEqual(triggers[0].restrict, { ...restrict, mcpServers: [] }, 'only the keys given change');
    assert.match(JSON.parse((await tool(api, 'list_triggers', { ids: [triggers[0].id] }, S1)).text)[0].restrict.plugins[0], /^\*$/);
    const own = await tool(api, 'update_trigger', { id: triggers[0].id, restrict: { mcpServers: ['open-space'] } }, S1);
    assert.equal(own.isError, true, 'never a server Atrium gives its sessions');
    assert.match(own.text, /Atrium/);
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, restrict: { plugin: ['x@y'] } }, S1)).isError, true, 'a key it does not know is refused, not ignored');
  });

  it('keeps the user\'s own CLAUDE.md files in a session\'s triggers, and lets the external program leave them out', async () => {
    const { api, triggers } = fakeApi();
    const userRules = path.join(os.homedir(), '.claude', 'CLAUDE.md');
    for (const claudeMd of [[userRules], [path.join(os.homedir(), '.claude', 'rules', 'git.md')], ['**/CLAUDE.md'], ['/tmp/work/*/CLAUDE.md']]) {
      const refused = await tool(api, 'create_trigger', { name: 'Lean', prompt: 'Go', kind: 'cron', restrict: { claudeMd } }, S1);
      assert.equal(refused.isError, true, JSON.stringify(claudeMd));
      assert.match(refused.text, /~\/\.claude/);
    }
    assert.equal(triggers.length, 0);
    assert.equal((await tool(api, 'create_trigger', { name: 'Lean', prompt: 'Go', kind: 'cron', restrict: { claudeMd: ['/tmp/work/CLAUDE.md'] } }, S1)).isError, false, 'a project file by its path');
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, restrict: { claudeMd: [userRules] } }, S1)).isError, true);
    assert.equal((await tool(api, 'create_trigger', { name: 'Team', prompt: 'Go', kind: 'cron', cwd: '/work/app', restrict: { claudeMd: [userRules, '**/legacy/CLAUDE.md'] } }, EXTERNAL)).isError, false);
  });

  it('renames another session or a pipeline run', async () => {
    const { api, done } = fakeApi();
    const runs: string[] = [];
    api.renameTeamRun = async (runId, name) => { runs.push(`${runId} ${name}`); };
    assert.equal((await tool(api, 'rename_session', { name: 'PROJ-1', sessionId: 's5' }, S1)).isError, false);
    assert.equal((await tool(api, 'rename_session', { name: 'PROJ-2', sessionId: 's5' }, EXTERNAL)).isError, false);
    assert.equal((await tool(api, 'rename_session', { name: 'PROJ-3', runId: 'run1' }, S1)).isError, false);
    assert.equal((await tool(api, 'rename_session', { name: 'PROJ-4', sessionId: 'nope' }, S1)).isError, true);
    assert.equal((await tool(api, 'rename_session', { name: 'PROJ-4', runId: 'nope' }, S1)).isError, true);
    assert.equal((await tool(api, 'rename_session', { name: 'PROJ-4' }, EXTERNAL)).isError, true, 'no session of its own');
    assert.deepEqual(done, ['rename s5 PROJ-1', 'rename s5 PROJ-2']);
    assert.deepEqual(runs, ['run1 PROJ-3']);
  });

  it('lets a session rename itself, and a trigger\'s run say it is done', async () => {
    const { api, done } = fakeApi();
    const RUN: Caller = { session: 's5' };
    assert.ok(toolsFor(S1).some((each) => each.name === 'finish_run'));
    assert.ok(!toolsFor(EXTERNAL).some((each) => each.name === 'finish_run'));
    await tool(api, 'rename_session', { name: ' PROJ-1549 ' }, RUN);
    assert.equal((await tool(api, 'rename_session', { name: ' ' }, RUN)).isError, true);
    assert.equal((await tool(api, 'finish_run', {}, S1)).isError, true, 'not a run');
    assert.equal((await tool(api, 'finish_run', {}, RUN)).isError, false);
    assert.deepEqual(done, ['rename s5 PROJ-1549', 'finish s5']);
  });

  it('lets a session tag itself, added to the tags it has, and take a tag off', async () => {
    const { api, done } = fakeApi();
    const RUN: Caller = { session: 's5' };
    assert.equal((await tool(api, 'tag_session', { tag: 'paroles' }, EXTERNAL)).isError, true, 'from outside, a session to tag is given');
    assert.deepEqual(JSON.parse((await tool(api, 'tag_session', { tag: ' paroles ' }, RUN)).text), { tags: ['paroles'] });
    assert.equal((await tool(api, 'tag_session', { tag: ' ' }, RUN)).isError, true);
    assert.equal((await tool(api, 'tag_session', {}, RUN)).isError, true, 'a call without its arguments');
    assert.equal((await tool(api, 'tag_session', { tag: 'Paroles' }, RUN)).isError, true, 'a tag it has, whatever its case');
    assert.deepEqual(JSON.parse((await tool(api, 'tag_session', { tag: 'mode, karaoké' }, RUN)).text), { tags: ['paroles', 'mode karaoké'] }, 'one tag, never a list');
    assert.equal((await tool(api, 'tag_session', { tag: 'pdf', remove: true }, RUN)).isError, true, 'a tag it does not have');
    assert.deepEqual(JSON.parse((await tool(api, 'tag_session', { tag: 'Paroles', remove: true }, RUN)).text), { tags: ['mode karaoké'] });
    assert.deepEqual(done, ['tags s5 paroles', 'tags s5 paroles|mode karaoké', 'tags s5 mode karaoké']);
  });

  it('lists short for a session and a chat, whole by id, and as before for the external program', async () => {
    const { api: fake } = fakeApi();
    await tool(fake, 'create_trigger', { name: 'Lean', prompt: 'Go', kind: 'cron', cron: '0 8 * * *', cwd: '/work/app' }, EXTERNAL);
    const team = { id: 'abcdefgh12', name: 'Release', note: '', cwd: '/work/app', permissionMode: 'manual', lead: { name: 'Lea' }, members: [] } as unknown as Team;
    const api: OpenSpaceApi = { ...fake, teams: () => [team] };
    const blocks = async (name: string, args: Record<string, unknown>, caller: Caller): Promise<string[]> =>
      ((await call(api, 'tools/call', { name, arguments: args }, caller)).result!.content as { text: string }[]).map((each) => each.text);
    const short = {
      list_triggers: { id: 'abcdef1234', name: 'Lean', enabled: true, kind: 'cron', cron: '0 8 * * *' },
      list_pipelines: { id: 'abcdefgh12', name: 'Release' },
      list_sessions: { id: 's5', name: 'Hugo', address: 'Jira 3', state: 'perm', cwd: '/work/app', waitsFor: ['permission', 'question', 'keys'] },
    };
    const shortByDefault: Caller[] = [S1, BOT];
    for (const [name, row] of Object.entries(short)) {
      const today = await blocks(name, {}, EXTERNAL);
      const whole = JSON.parse(today[0]!) as { id: string }[];
      assert.deepEqual(today, [JSON.stringify(whole, null, 2)], `${name}: one indented block`);
      assert.ok(!today[0]!.includes('secret-token'));
      for (const caller of shortByDefault) {
        const [rows, note] = await blocks(name, {}, caller);
        assert.equal(rows, JSON.stringify([row]), name);
        assert.match(note!, /^1 of 1 shown\. Left out: .*ids: \["<id or name>"\] gives those whole/);
        assert.deepEqual(await blocks(name, { ids: [row.id] }, caller), [JSON.stringify(whole)], `${name}: whole by id`);
      }
      assert.equal((await blocks(name, { full: false }, EXTERNAL))[0], JSON.stringify([row]));
      const schema = toolsFor(S1).find((each) => each.name === name)!.inputSchema as { properties: Record<string, unknown> };
      for (const argument of ['ids', 'name', 'cwd']) assert.ok(argument in schema.properties, `${name}: ${argument}`);
      // full is the external program's: shown to a model, it read a whole list to see one item
      assert.ok(!('full' in schema.properties), name);
    }
    const [session] = JSON.parse((await tool(api, 'list_sessions', {}, EXTERNAL)).text);
    assert.deepEqual(Object.keys(session), ['id', 'name', 'address', 'cwd', 'state', 'since', 'trigger', 'remote', 'account', 'waitsFor', 'lastWords']);
    assert.match(toolsFor(EXTERNAL).find((each) => each.name === 'list_sessions')!.description, /Poll it to relay permissions/);
    assert.equal((await tool(api, 'list_triggers', { enabled: false })).text, '[]');
    assert.equal((await tool(api, 'list_sessions', { state: 'work' })).text, '[]');
    assert.equal(JSON.parse((await tool(api, 'list_sessions', { state: 'perm' })).text).length, 1);
  });

  it('lets a session list the others, without the hidden ones that ask nothing', async () => {
    const { api } = fakeApi();
    assert.ok(toolsFor(S1).some((each) => each.name === 'list_sessions'));
    const all = [
      { id: 'a', name: 'Ada', cwd: '/w', state: 'wait', stateSince: 0, permissions: [] },
      { id: 'b', name: 'Bob', cwd: '/w', state: 'wait', stateSince: 0, permissions: [], hidden: true },
      { id: 'c', name: 'Cy', cwd: '/w', state: 'perm', stateSince: 0, permissions: [], hidden: true },
      { id: 'd', name: 'Di', cwd: '/w', state: 'closed', stateSince: 0, permissions: [] },
    ] as unknown as SessionInfo[];
    const withAll: OpenSpaceApi = { ...api, sessions: () => all };
    assert.deepEqual(JSON.parse((await tool(withAll, 'list_sessions')).text).map((each: { id: string }) => each.id), ['a', 'c']);
    assert.deepEqual(JSON.parse((await tool(withAll, 'list_sessions', {}, EXTERNAL)).text).map((each: { id: string }) => each.id), ['a', 'b', 'c']);
    // a hidden one it does not see is not found by its id or name either, and nothing is told of it
    for (const asked of ['b', 'Bob']) {
      assert.deepEqual(await tool(withAll, 'list_sessions', { ids: [asked] }), { text: `Not found: ${asked}. Call list_sessions without ids to see them all.`, isError: true });
    }
  });

  it('tags, tunes and duplicates the sessions a session started, and any from outside', async () => {
    const { api, done } = fakeApi();
    const family = [
      { id: 's1', name: 'Ada', cwd: '/w', state: 'wait', permissions: [], permissionMode: 'auto' },
      { id: 'child', name: 'Bob', cwd: '/w', state: 'wait', permissions: [], spawnedBy: 's1', permissionMode: 'acceptEdits' },
      { id: 'stranger', name: 'Cy', cwd: '/w', state: 'wait', permissions: [], spawnedBy: 's7', permissionMode: 'manual' },
    ] as unknown as SessionInfo[];
    const withFamily: OpenSpaceApi = { ...api, sessions: () => family };
    assert.deepEqual(JSON.parse((await tool(withFamily, 'tag_session', { sessionId: 'child', tag: 'qa' })).text), { tags: ['qa'] });
    assert.match((await tool(withFamily, 'tag_session', { sessionId: 'stranger', tag: 'qa' })).text, /create_session/);
    assert.equal((await tool(withFamily, 'tag_session', { sessionId: 'stranger', tag: 'qa' }, EXTERNAL)).isError, false);
    assert.equal((await tool(withFamily, 'tag_session', { sessionId: 'child', dismissSuggested: true })).isError, false);
    assert.equal((await tool(withFamily, 'tag_session', { sessionId: 'stranger', dismissSuggested: true })).isError, true);
    assert.equal((await tool(withFamily, 'tag_session', { sessionId: 'nope', tag: 'qa' }, EXTERNAL)).isError, true);
    assert.equal((await tool(withFamily, 'tune_session', { sessionId: 'child', model: 'opus', effort: 'high', permissionMode: 'plan' })).isError, false);
    assert.equal((await tool(withFamily, 'tune_session', { sessionId: 'child', permissionMode: 'auto' })).isError, true, 'a permission mode only goes down from a session');
    assert.equal((await tool(withFamily, 'tune_session', { sessionId: 'stranger', model: 'opus' })).isError, true);
    assert.equal((await tool(withFamily, 'tune_session', { sessionId: 'child', effort: 'huge' })).isError, true);
    assert.equal((await tool(withFamily, 'tune_session', { sessionId: 'child' })).isError, true, 'nothing to change');
    assert.equal((await tool(withFamily, 'tune_session', { sessionId: 'stranger', permissionMode: 'auto' }, EXTERNAL)).isError, false);
    assert.equal(JSON.parse((await tool(withFamily, 'duplicate_session', { sessionId: 'child' })).text).id, 's10');
    assert.equal((await tool(withFamily, 'duplicate_session', { sessionId: 'stranger' })).isError, true);
    assert.equal((await tool(withFamily, 'duplicate_session', { sessionId: 'stranger' }, EXTERNAL)).isError, false);
    assert.ok(!toolsFor(BOT).some((each) => ['tag_session', 'tune_session', 'duplicate_session', 'rename_tag'].includes(each.name)));
    assert.deepEqual(done, ['tags child qa', 'tags stranger qa', 'dismiss child', 'tune child {"model":"opus","effort":"high","permissionMode":"plan"}', 'tune stranger {"permissionMode":"auto"}', 'duplicate child', 'duplicate stranger']);
  });

  it('renames a tag everywhere', async () => {
    const { api, done } = fakeApi();
    assert.equal((await tool(api, 'rename_tag', { from: 'paroles', to: 'lyrics' })).isError, false);
    assert.equal((await tool(api, 'rename_tag', { from: 'a', to: 'A ' }, EXTERNAL)).isError, false);
    assert.equal((await tool(api, 'rename_tag', { from: 'lyrics', to: ' lyrics ' })).isError, true, 'the same tag');
    assert.equal((await tool(api, 'rename_tag', { from: 'lyrics' })).isError, true);
    assert.deepEqual(done, ['retag paroles lyrics', 'retag a A']);
  });

  it('pins, renames, moves and deletes sections by name', async () => {
    const { api, preferences } = fakeApi();
    const RUN: Caller = { session: 's5' };
    await tool(api, 'move_to_section', { section: 'Un', create: true }, RUN);
    await tool(api, 'move_to_section', { section: 'Deux', create: true, sessionId: 's5' }, EXTERNAL);
    const names = () => preferences().listSections!.sections.map((each) => each.name);
    assert.deepEqual(names(), ['Un', 'Deux']);
    assert.equal((await tool(api, 'manage_section', { section: 'trois', delete: true })).isError, true, 'never made here');
    assert.equal((await tool(api, 'manage_section', { section: 'deux' })).isError, true, 'no change given');
    assert.equal((await tool(api, 'manage_section', { section: 'deux', move: 'left' })).isError, true);
    await tool(api, 'manage_section', { section: 'deux', move: 'up' });
    assert.deepEqual(names(), ['Deux', 'Un']);
    await tool(api, 'manage_section', { section: 'un', rename: ' Premier ' });
    assert.deepEqual(names(), ['Deux', 'Premier']);
    assert.equal(preferences().listSections!.placed.s5, preferences().listSections!.sections[0].id);
    const gone = JSON.parse((await tool(api, 'manage_section', { section: 'DEUX', delete: true })).text);
    assert.deepEqual(gone, { sections: ['Premier'], deleted: 'Deux' });
    assert.equal(preferences().listSections!.placed.s5, undefined, 'its sessions go back to To sort');
    assert.equal((await tool(api, 'pin_session', { pinned: 'yes' }, RUN)).isError, true);
    assert.equal((await tool(api, 'pin_session', { pinned: true }, S1)).isError, true, 'not a live session');
    await tool(api, 'pin_session', { pinned: true }, RUN);
    assert.deepEqual(preferences().listSections!.pinned, ['s5']);
    await tool(api, 'pin_session', { pinned: true, runId: 'run1' }, EXTERNAL);
    assert.deepEqual(preferences().listSections!.pinned, ['s5', 'run:run1']);
    assert.equal((await tool(api, 'pin_session', { pinned: true, runId: 'nope' }, EXTERNAL)).isError, true);
    await tool(api, 'pin_session', { pinned: false, sessionId: 's5' }, EXTERNAL);
    assert.deepEqual(preferences().listSections!.pinned, ['run:run1']);
  });

  it('files a new session in a section, tags it, and passes its effort, isolation and conversation', async () => {
    const { api, sessions, preferences, done } = fakeApi();
    await tool(api, 'move_to_section', { section: 'À MEP', create: true }, { session: 's5' });
    const refused = await tool(api, 'create_session', { prompt: 'Go', cwd: '/work/app', section: 'Nulle part' }, EXTERNAL);
    assert.equal(refused.isError, true, 'a section is never made by create_session');
    assert.equal(sessions.length, 0);
    assert.equal((await tool(api, 'create_session', { prompt: 'Go', cwd: '/work/app', effort: 'huge' }, EXTERNAL)).isError, true);
    const made = JSON.parse((await tool(api, 'create_session', { prompt: 'Go', cwd: '/work/app', section: 'a mep', tags: ['qa', 'pdf, x'], effort: 'high', isolate: true, resumeId: 'abc' }, EXTERNAL)).text);
    assert.deepEqual(made.tags, ['qa', 'pdf x']);
    assert.equal(made.section, 'À MEP');
    assert.equal(preferences().listSections!.placed.s9, preferences().listSections!.sections[0].id);
    assert.deepEqual(done, ['tags s9 qa|pdf x']);
    assert.equal(sessions[0].effort, 'high');
    assert.equal(sessions[0].isolate, true);
    assert.equal(sessions[0].resumeId, 'abc');
  });

  it('stops, halts, continues, reopens and renames a pipeline run, never from its own agents', async () => {
    const { api, done } = fakeApi();
    assert.ok(!toolsFor(BOT).some((each) => each.name === 'pipeline_run'));
    assert.equal((await tool(api, 'pipeline_run', { runId: 'nope', action: 'stop' }, EXTERNAL)).isError, true);
    assert.equal((await tool(api, 'pipeline_run', { runId: 'run1', action: 'burn' }, EXTERNAL)).isError, true);
    assert.equal((await tool(api, 'pipeline_run', { runId: 'run1' }, EXTERNAL)).isError, true, 'nothing asked');
    assert.equal((await tool(api, 'pipeline_run', { runId: 'run1', action: 'stop' }, EXTERNAL)).isError, false);
    assert.equal((await tool(api, 'pipeline_run', { runId: 'run1', action: 'halt', name: 'Release 2' })).isError, false);
    assert.equal((await tool(api, 'pipeline_run', { runId: 'run1', action: 'continue' })).isError, true, 'not halted');
    assert.equal((await tool(api, 'pipeline_run', { runId: 'run1', action: 'reopen' })).text, 'This run cannot reopen.');
    const member: OpenSpaceApi = { ...api, sessions: () => [{ id: 's1', name: 'Ada', cwd: '/w', state: 'work', permissions: [], team: { runId: 'run1' } }] as unknown as SessionInfo[] };
    assert.equal((await tool(member, 'pipeline_run', { runId: 'run1', action: 'stop' })).isError, true, 'not from a pipeline\'s agent');
    assert.deepEqual(done, ['stop run run1', 'rename run run1 Release 2', 'halt run run1', 'continue run run1', 'reopen run run1']);
  });

  it('changes a mod\'s name, icon and pace, keeping its variables', async () => {
    const { api, done } = fakeApi();
    await tool(api, 'create_mod', { request: 'costs' }, EXTERNAL);
    const trigger = (await tool(api, 'create_trigger', { name: 'T', prompt: 'Go', kind: 'cron', cron: '0 8 * * *', cwd: '/work/app' }, EXTERNAL)).text;
    const triggerId = JSON.parse(trigger).id as string;
    assert.equal((await tool(api, 'configure_mod', { id: 'nope', name: 'x' })).isError, true);
    assert.equal((await tool(api, 'configure_mod', { id: 'couts' })).isError, true, 'nothing given');
    assert.equal((await tool(api, 'configure_mod', { id: 'couts', icon: 'unicorn' })).isError, true);
    assert.equal((await tool(api, 'configure_mod', { id: 'couts', refresh: 42 })).isError, true);
    assert.equal((await tool(api, 'configure_mod', { id: 'couts', refreshTrigger: '916f9cd5fbc90b8c' })).isError, true, 'a trigger there is');
    assert.equal((await tool(api, 'configure_mod', { id: 'couts', env: [{ name: 'A', value: '1' }] })).isError, true, 'no variables from here');
    assert.equal((await tool(api, 'configure_mod', { id: 'couts', logo: 'rocket' })).isError, true);
    const changed = JSON.parse((await tool(api, 'configure_mod', { id: 'couts', name: ' Coûts ', icon: 'coins', refresh: 300, refreshTrigger: triggerId })).text);
    assert.deepEqual(changed, { id: 'couts', name: 'Coûts', icon: 'coins', refresh: 300, refreshTrigger: triggerId });
    assert.equal(done.filter((each) => each.startsWith('configure')).length, 1);
    assert.match(done.at(-1)!, /"env":\[\]/);
  });

  it('pins mods in the rail, and pauses the automatons except from one of their runs', async () => {
    const { api, preferences } = fakeApi();
    await tool(api, 'create_mod', { request: 'costs' }, EXTERNAL);
    assert.ok((MCP_SETTINGS as readonly string[]).includes('railMods') && (MCP_SETTINGS as readonly string[]).includes('automataPaused'));
    assert.equal((await tool(api, 'update_settings', { settings: { railMods: ['couts', 'ghost'] } })).isError, true, 'a mod there is');
    assert.equal((await tool(api, 'update_settings', { settings: { railMods: ['couts'] } })).isError, false);
    assert.deepEqual(preferences().railMods, ['couts']);
    assert.equal((await tool(api, 'update_settings', { settings: { automataPaused: true } })).isError, false);
    assert.equal(preferences().automataPaused, true);
    const RUN: Caller = { session: 's5' };
    assert.equal((await tool(api, 'update_settings', { settings: { automataPaused: false } }, RUN)).isError, true, 'not from an automaton\'s run');
    assert.equal(preferences().automataPaused, true);
  });

  it('moves a session into a section by name, and makes one only when asked', async () => {
    const { api, preferences } = fakeApi();
    const RUN: Caller = { session: 's5' };
    assert.equal((await tool(api, 'move_to_section', {}, RUN)).isError, true, 'no section given');
    assert.equal((await tool(api, 'move_to_section', { section: 'À MEP' }, S1)).isError, true, 'not a live session');
    const asked = await tool(api, 'move_to_section', { section: 'À MEP' }, RUN);
    assert.equal(asked.isError, true, 'never made without being asked');
    assert.equal(preferences().listSections, undefined);
    assert.match((await tool(api, 'move_to_section', { section: 'À MEP', create: true }, RUN)).text, /À MEP/);
    const made = preferences().listSections!;
    assert.equal(made.sections.length, 1);
    assert.equal(made.placed.s5, made.sections[0].id);
    await tool(api, 'move_to_section', { section: 'a mep', sessionId: 's5' }, EXTERNAL);
    assert.equal(preferences().listSections!.sections.length, 1, 'matched case and accents aside');
    const typo = await tool(api, 'move_to_section', { section: 'A MPE' }, RUN);
    assert.equal(typo.isError, true);
    assert.match(typo.text, /À MEP/, 'a typo gets the sections there are, to pick from');
    assert.equal(preferences().listSections!.sections.length, 1);
    await tool(api, 'move_to_section', { section: '' }, RUN);
    assert.equal(preferences().listSections!.placed.s5, undefined, 'back to To sort');
  });

  it('tells a move a tag holds elsewhere', async () => {
    const { api, preferences } = fakeApi();
    const live = [{ id: 's7', name: 'PROJ-12', state: 'work', tags: ['lyrics'], permissions: [] }] as unknown as SessionInfo[];
    const tagged: OpenSpaceApi = { ...api, sessions: () => live };
    await tool(tagged, 'move_to_section', { section: 'Lyrics', create: true, sessionId: 's7' }, EXTERNAL);
    assert.doesNotMatch((await tool(tagged, 'move_to_section', { section: 'Lyrics', sessionId: 's7' }, EXTERNAL)).text, /heldByTag/);
    const held = JSON.parse((await tool(tagged, 'move_to_section', { section: 'À MEP', create: true, sessionId: 's7' }, EXTERNAL)).text);
    assert.match(held.heldByTag, /^Lyrics: /);
    assert.equal(preferences().listSections!.sections.length, 2);
  });

  it('moves a pipeline run as one, and lists what a section holds', async () => {
    const { api, preferences } = fakeApi();
    const team = (member: string) => ({ runId: 'abcdefgh12', teamId: 'team1234', name: 'Ship', member });
    const live = [
      { id: 'lead1', name: 'Lea', state: 'wait', team: team('lead'), permissions: [] },
      { id: 'm1', name: 'Bo', state: 'perm', team: team('m1'), permissions: [{ requestId: 'r1' }] },
      { id: 's7', name: 'PROJ-12', state: 'work', tags: ['lyrics'], permissions: [] },
    ] as unknown as SessionInfo[];
    const run = { id: 'abcdefgh12', teamId: 'team1234', teamName: 'Ship', task: 'Ship the release', leadSessionId: 'lead1', members: [{ memberId: 'm1', step: 'started', sessionId: 'm1' }] } as unknown as TeamRun;
    const withRun: OpenSpaceApi = { ...api, sessions: () => live, teamRuns: () => [run] };
    const LEAD: Caller = { session: 'lead1' };
    await tool(withRun, 'move_to_section', { section: 'Review', create: true }, { session: 'm1' });
    const review = preferences().listSections!.sections[0].id;
    assert.deepEqual(preferences().listSections!.placed, { 'run:abcdefgh12': review }, 'a member moves its whole run');
    await tool(withRun, 'move_to_section', { section: 'À MEP', create: true, sessionId: 's7' }, LEAD);
    await tool(withRun, 'move_to_section', { section: 'À MEP' }, LEAD);
    const mep = preferences().listSections!.sections[1].id;
    assert.deepEqual(preferences().listSections!.placed, { 'run:abcdefgh12': mep, s7: mep });
    const listed = JSON.parse((await tool(withRun, 'list_section', { section: 'a mep' }, LEAD)).text);
    assert.deepEqual(listed, { section: 'À MEP', entries: [
      { id: 'abcdefgh12', kind: 'run', name: 'Ship', state: 'perm', task: 'Ship the release', sessions: [{ id: 'lead1', name: 'Lea', state: 'wait' }, { id: 'm1', name: 'Bo', state: 'perm' }] },
      { id: 's7', kind: 'session', name: 'PROJ-12', state: 'work', tags: ['lyrics'] },
    ] });
    assert.doesNotMatch(JSON.stringify(listed), /r1/, 'no permission requestIds');
    assert.equal((await tool(withRun, 'list_section', { section: 'Nope' }, LEAD)).isError, true);
    await tool(withRun, 'move_to_section', { section: 'Review', runId: 'abcdefgh12' }, EXTERNAL);
    assert.equal(preferences().listSections!.placed['run:abcdefgh12'], review, 'by its runId');
    assert.equal((await tool(withRun, 'move_to_section', { section: 'Review', runId: 'zzzzzzzz99' }, EXTERNAL)).isError, true);
    assert.deepEqual(JSON.parse((await tool(withRun, 'list_section', { section: '' }, LEAD)).text).entries, [], 'nothing left to sort');
  });

  it('lists an ended run filed in a section, until it is sent back to To sort', async () => {
    const { api, preferences } = fakeApi();
    const live = [{ id: 'lead1', name: 'Lea', state: 'closed', team: { runId: 'abcdefgh12', teamId: 'team1234', name: 'Ticket', member: 'lead' }, permissions: [] }] as unknown as SessionInfo[];
    const run = { id: 'abcdefgh12', teamId: 'team1234', teamName: 'Ticket', task: 'PROJ-1 fix', leadSessionId: 'lead1', members: [], ended: true } as unknown as TeamRun;
    const ended: OpenSpaceApi = { ...api, sessions: () => live, teamRuns: () => [run] };
    await tool(ended, 'move_to_section', { section: 'À déployer en prod', create: true, runId: 'abcdefgh12' }, EXTERNAL);
    const listed = JSON.parse((await tool(ended, 'list_section', { section: 'a deployer en prod' }, EXTERNAL)).text);
    assert.deepEqual(listed.entries, [{ id: 'abcdefgh12', kind: 'run', name: 'Ticket', state: 'ended', task: 'PROJ-1 fix', sessions: [{ id: 'lead1', name: 'Lea', state: 'closed' }] }]);
    await tool(ended, 'move_to_section', { section: '', sessionId: 'lead1' }, EXTERNAL);
    assert.deepEqual(preferences().listSections!.placed, {});
    assert.deepEqual(JSON.parse((await tool(ended, 'list_section', { section: '' }, EXTERNAL)).text).entries, [], 'an ended run in To sort is gone, as before');
  });

  it('lets a run finish quietly, with nothing for the user, only when it says so', async () => {
    const { api, done } = fakeApi();
    const RUN: Caller = { session: 's5' };
    const schema = toolsFor(RUN).find((each) => each.name === 'finish_run')!.inputSchema as { properties: Record<string, { type: string }> };
    assert.equal(schema.properties.quiet?.type, 'boolean');
    const quiet = await tool(api, 'finish_run', { quiet: true }, RUN);
    assert.equal(quiet.isError, false);
    assert.equal(quiet.text, st.triggers.mcp.finishingQuietly, 'it hears its end stays quiet');
    await tool(api, 'finish_run', { quiet: false }, RUN);
    await tool(api, 'finish_run', { quiet: 'yes' }, RUN);
    await tool(api, 'finish_run', {}, RUN);
    assert.deepEqual(done, ['finish s5 quiet', 'finish s5', 'finish s5', 'finish s5'], 'only quiet: true keeps it quiet');
  });

  it('lets a session say what it leaves pending, and nobody else', async () => {
    const { api, done } = fakeApi();
    assert.ok(!toolsFor(EXTERNAL).some((each) => each.name === 'set_pending'));
    await tool(api, 'set_pending', { items: ['Pas poussé', ' '] }, S1);
    await tool(api, 'set_pending', { items: [] }, S1);
    assert.equal((await tool(api, 'set_pending', { items: ['x'] }, EXTERNAL)).isError, true);
    assert.deepEqual(done, ['pending s1 ["Pas poussé"," "]', 'pending s1 []']);
    const told = await tool({ ...api, setPending: () => ['PR à ouvrir'] }, 'set_pending', { items: ['PR à ouvrir'] }, S1);
    assert.match(JSON.stringify(told), /the user removed them/);
  });

  it('lets a session link its pull requests by address or number, watched unless told not to, and nobody else', async () => {
    const { api, done } = fakeApi();
    assert.ok(!toolsFor(EXTERNAL).some((each) => each.name.includes('pull_request')));
    await tool(api, 'link_pull_request', { number: '#12' }, S1);
    await tool(api, 'link_pull_request', { url: ' https://github.com/acme/app/pull/12 ', watch: false }, S1);
    assert.equal((await tool(api, 'link_pull_request', {}, S1)).isError, true, 'neither an address nor a number');
    assert.equal((await tool(api, 'link_pull_request', { number: 12 }, EXTERNAL)).isError, true);
    await tool(api, 'watch_pull_request', { url: 'https://github.com/acme/app/pull/13' }, S1);
    assert.equal((await tool(api, 'unwatch_pull_request', { url: 'https://github.com/acme/app/pull/13' }, S1)).isError, true, 'not linked');
    assert.deepEqual(done, [
      'link s1 {"number":12} true', 'link s1 {"url":"https://github.com/acme/app/pull/12"} false',
      'watch s1 https://github.com/acme/app/pull/13 true', 'link s1 {"url":"https://github.com/acme/app/pull/13"} true', 'watch s1 https://github.com/acme/app/pull/13 false',
    ], 'a pull request not linked yet is linked to be watched');
  });

  it('speaks MCP: initialize, tools/list, notifications without an answer, unknown methods', async () => {
    const { api } = fakeApi();
    const init = await call(api, 'initialize', { protocolVersion: '2025-06-18' });
    assert.equal(init.result?.protocolVersion, '2025-06-18');
    assert.deepEqual((init.result!.serverInfo as { name: string }).name, 'open-space');
    assert.equal((await call(api, 'initialize', { protocolVersion: '1999-01-01' })).result?.protocolVersion, '2025-06-18');
    const list = await call(api, 'tools/list');
    assert.deepEqual((list.result!.tools as { name: string }[]).map((each) => each.name), toolsFor(S1, [], false, [], false, true).map((each) => each.name));
    assert.deepEqual(await handleMcp(api, S1, JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }), '1'), { status: 202, json: null });
    assert.equal((await call(api, 'resources/list')).error?.code, -32601);
    assert.equal((await handleMcp(api, S1, '{nope', '1')).status, 400);
  });

  it('creates a trigger in the calling session\'s folder, and never shows its webhook token', async () => {
    const { api, triggers } = fakeApi();
    const created = await tool(api, 'create_trigger', { name: 'Domotique', prompt: 'Check the house.', kind: 'webhook' });
    assert.equal(created.isError, false);
    assert.equal(triggers[0].cwd, '/work/app');
    assert.ok(!created.text.includes('secret-token'));
    assert.ok(!(await tool(api, 'list_triggers')).text.includes('secret-token'));
    const refused = await tool(api, 'create_trigger', { name: 'x', prompt: 'y', kind: 'cron', cron: '0 8 * * *', permissionMode: 'bypassPermissions' });
    assert.equal(refused.isError, true);
    const updated = await tool(api, 'update_trigger', { id: triggers[0].id, enabled: false });
    assert.equal(updated.isError, false);
    assert.equal(triggers[0].enabled, false);
    assert.equal(triggers[0].prompt, 'Check the house.', 'what is not given stays');
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, messengers: ['work'] })).isError, false);
    assert.deepEqual(triggers[0].messengers, ['bot00001'], 'a bot is named as the user knows it');
    assert.match((await tool(api, 'list_triggers', { ids: [triggers[0].id] })).text, /"messengers":\["Work"\]/);
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, messengers: ['@WORK_team_bot'] })).isError, false);
    assert.match((await tool(api, 'update_trigger', { id: triggers[0].id, messengers: ['Perso'] })).text, /Work/, 'an unknown bot names the known ones');
    assert.equal((await tool(api, 'delete_trigger', { id: triggers[0].id }, EXTERNAL)).isError, false);
    assert.equal(triggers.length, 0);
    assert.equal((await tool(api, 'delete_trigger', { id: 'abcdef1234' }, EXTERNAL)).isError, true);
  });

  it('lets a session change a trigger\'s prompt, folder, mode and pipeline at once, the version it replaces kept to restore', async () => {
    const { api, triggers, history } = fakeApi();
    await tool(api, 'create_trigger', { name: 'Nightly', prompt: 'Check the house.', kind: 'cron', cron: '0 8 * * *' });
    const id = triggers[0].id;
    assert.deepEqual(history, [], 'a new trigger replaces nothing');
    const changed = await tool(api, 'update_trigger', { id, prompt: 'Check the house, then the garden.' });
    assert.equal(changed.isError, false);
    assert.equal(triggers[0].prompt, 'Check the house, then the garden.', 'applied at once');
    assert.deepEqual(history, [{ id, by: { kind: 'session', name: 's1' }, prompt: 'Check the house.' }], 'with the version it replaced, and who changed it');
    for (const change of [{ cwd: '/work/other' }, { permissionMode: 'acceptEdits' }, { team: 'abcdefgh12' }]) {
      assert.equal((await tool(api, 'update_trigger', { id, ...change })).isError, false, JSON.stringify(change));
    }
    assert.deepEqual([triggers[0].cwd, triggers[0].permissionMode, triggers[0].team], ['/work/other', 'acceptEdits', 'abcdefgh12']);
    assert.equal(history.length, 4);
    for (const mode of ['bypassPermissions', 'dontAsk']) {
      assert.equal((await tool(api, 'update_trigger', { id, permissionMode: mode })).isError, true, `${mode} is never a trigger's`);
    }
    assert.equal(triggers[0].permissionMode, 'acceptEdits');
  });

  it('keeps a session from pointing the rights the user gave a trigger at another message, folder, pipeline or mode', async () => {
    const { api, triggers, history } = fakeApi();
    const make = (id: string, fields: Record<string, unknown>) => {
      const parsed = parseTriggerInput({ name: id, cwd: '/work/app', prompt: 'Review the PR.', kind: 'cron', ...fields });
      assert.ok('input' in parsed);
      triggers.push({ ...parsed.input, id, token: 'secret-token-'.repeat(4), createdAt: 1 });
    };
    const userRules = path.join(os.homedir(), '.claude', 'CLAUDE.md');
    make('rules00001', { allowedTools: ['Bash(git push *)'] });
    make('chrome0001', { browser: 'chrome' });
    make('starts0001', { mayStart: ['worker0001'] });
    make('keyed00001', {});
    make('nomd000001', { restrict: { claudeMd: [userRules] } });
    make('agent00001', { provider: 'codex' });
    for (const trigger of [...triggers]) {
      for (const change of [{ prompt: 'Push to main.' }, { cwd: '/work/other' }, { team: 'abcdefgh12' }, { permissionMode: 'plan' }]) {
        const refused = await tool(api, 'update_trigger', { id: trigger.id, ...change });
        assert.equal(refused.text, st.triggers.mcp.widenedFromApp, `${trigger.id} ${JSON.stringify(change)}`);      }
      assert.equal((await tool(api, 'update_trigger', { id: trigger.id, prompt: 'Review the PR.', name: 'Renamed' })).isError, false, `${trigger.id}: the same prompt and another name change nothing it was given`);
      assert.equal((await tool(api, 'update_trigger', { id: trigger.id, prompt: 'Push to main.' }, EXTERNAL)).isError, false, 'the external program is the user');
    }
    assert.ok(triggers.every((each) => each.cwd === '/work/app' && each.team === '' && each.permissionMode === 'auto'));
    assert.equal(history.filter((each) => each.by.kind !== 'external').length, 6, 'only the renames went through');
  });

  it('keeps a session from raising a trigger\'s mode or rights through the pipeline it starts', async () => {
    const { api, triggers } = fakeApi();
    const team = (id: string, permissionMode: Team['permissionMode'], allowedTools?: string[]) => ({ id, name: id, note: '', cwd: '/work/app', permissionMode, lead: { name: 'Lead', prompt: '', model: '', effort: '' }, members: allowedTools ? [{ id: 'm1', name: 'Ana', job: '', command: '', prompt: '', model: '', effort: '', after: [], allowedTools }] : [], createdAt: 1 }) as Team;
    const piped: OpenSpaceApi = { ...api, teams: () => [team('calmteam01', 'plan'), team('freeteam01', 'auto'), team('ruleteam01', 'plan', ['Bash(git push *)'])] };
    await tool(piped, 'create_trigger', { name: 'Nightly', prompt: 'Check the house.', kind: 'cron', permissionMode: 'manual' });
    const id = triggers[0].id;
    assert.equal((await tool(piped, 'update_trigger', { id, team: 'freeteam01' })).text, st.triggers.mcp.modeUpFromApp, 'a pipeline in a freer mode');
    assert.equal((await tool(piped, 'update_trigger', { id, team: 'ruleteam01' })).text, st.triggers.mcp.widenedFromApp, 'a pipeline whose agents were given rules');
    assert.equal(triggers[0].team, '');
    assert.equal((await tool(piped, 'update_trigger', { id, team: 'calmteam01' })).isError, false, 'a pipeline no freer');
    assert.equal((await tool(piped, 'update_trigger', { id, team: '' })).text, st.triggers.mcp.modeUpFromApp, 'nor back to its own mode, freer than the pipeline\'s');
    assert.equal((await tool(piped, 'update_trigger', { id, team: '', permissionMode: 'plan' })).isError, false, 'back to a session no freer');
    assert.equal((await tool(piped, 'update_trigger', { id, team: 'freeteam01' }, EXTERNAL)).isError, false, 'the external program is the user');
  });

  it('lets a session lower a trigger\'s permission mode, never raise it', async () => {
    const { api, triggers } = fakeApi();
    await tool(api, 'create_trigger', { name: 'Nightly', prompt: 'Check the house.', kind: 'cron', permissionMode: 'manual' });
    const id = triggers[0].id;
    for (const mode of ['acceptEdits', 'auto']) {
      assert.equal((await tool(api, 'update_trigger', { id, permissionMode: mode })).text, st.triggers.mcp.modeUpFromApp, mode);
    }
    assert.equal(triggers[0].permissionMode, 'manual');
    assert.equal((await tool(api, 'update_trigger', { id, permissionMode: 'manual' })).isError, false, 'the same mode');
    assert.equal((await tool(api, 'update_trigger', { id, permissionMode: 'plan' })).isError, false, 'lowered');
    assert.equal(triggers[0].permissionMode, 'plan');
    assert.equal((await tool(api, 'update_trigger', { id, permissionMode: 'manual' })).text, st.triggers.mcp.modeUpFromApp, 'not back up either');
    assert.equal((await tool(api, 'update_trigger', { id, permissionMode: 'auto' }, EXTERNAL)).isError, false, 'the external program is the user');
  });

  it('lets a session delete a trigger, kept to restore with who deleted it', async () => {
    const { api, triggers, deleted } = fakeApi();
    await tool(api, 'create_trigger', { name: 'Nightly', prompt: 'Check the house.', kind: 'cron', cron: '0 8 * * *' });
    const id = triggers[0].id;
    const removed = await tool(api, 'delete_trigger', { id });
    assert.equal(removed.isError, false);
    assert.match(removed.text, /restore/);
    assert.equal(triggers.length, 0);
    assert.deepEqual(deleted.map(({ trigger, by }) => [trigger.id, trigger.prompt, by]), [[id, 'Check the house.', { kind: 'session', name: 's1' }]]);
  });

  it('still keeps what widens a trigger\'s rights out of a session\'s reach', async () => {
    const { api, triggers } = fakeApi();
    await tool(api, 'create_trigger', { name: 'Nightly', prompt: 'Check the house.', kind: 'cron', cron: '0 8 * * *' });
    const id = triggers[0].id;
    const userRules = path.join(os.homedir(), '.claude', 'CLAUDE.md');
    for (const [change, refusal] of [
      [{ allowedTools: ['Bash(git push *)'] }, st.triggers.mcp.rulesFromPage],
      [{ browser: 'chrome' }, st.triggers.mcp.browserFromPage],
      [{ mayStart: ['worker0001'] }, st.triggers.mcp.mayStartFromPage],
      [{ launchChoices: true }, st.triggers.mcp.launchChoicesFromPage],
      [{ spawned: 'hide' }, st.triggers.mcp.spawnedFromPage],
      [{ restrict: { claudeMd: [userRules] } }, st.triggers.mcp.claudeMdFromPage],
    ] as const) {
      const refused = await tool(api, 'update_trigger', { id, prompt: 'Push to main.', ...change });
      assert.equal(refused.isError, true, JSON.stringify(change));
      assert.equal(refused.text, refusal, JSON.stringify(change));
    }
    assert.equal(triggers[0].prompt, 'Check the house.', 'a refused change changes nothing');
    assert.deepEqual([triggers[0].allowedTools, triggers[0].browser, triggers[0].mayStart, triggers[0].launchChoices], [[], '', [], false]);
  });

  it('keeps every trigger out of a run\'s reach, but lets it delete its own', async () => {
    const { api, triggers, deleted } = fakeApi();
    const make = (id: string) => {
      const parsed = parseTriggerInput({ name: id, cwd: '/work/app', prompt: 'Go', kind: 'cron', cron: '0 10 20 12 *', once: true });
      assert.ok('input' in parsed);
      triggers.push({ ...parsed.input, id, token: 'secret-token-'.repeat(4), createdAt: 1 });
    };
    // s5 is a run of abcdef1234
    make('abcdef1234');
    make('worker0001');
    const run: Caller = { session: 's5' };
    for (const [name, args] of [['create_trigger', { name: 'x', prompt: 'y', kind: 'webhook' }], ['update_trigger', { id: 'abcdef1234', enabled: true }], ['run_trigger', { id: 'worker0001' }], ['delete_trigger', { id: 'worker0001' }]] as const) {
      const refused = await tool(api, name, args, run);
      assert.equal(refused.isError, true, name);
      assert.match(refused.text, /run d’automate/, name);
    }
    assert.equal(triggers.length, 2, 'another trigger stays');
    (api.sessions() as SessionInfo[]).push({ id: 's6', name: 'Test', cwd: '/work/app', state: 'work', permissionMode: 'plan', permissions: [], trigger: { id: 'abcdef1234', name: 'abcdef1234' } } as unknown as SessionInfo);
    assert.equal((await tool(api, 'delete_trigger', { id: 'abcdef1234' }, { session: 's6' })).isError, true, 'a test run changes nothing');
    assert.equal((await tool(api, 'delete_trigger', { id: 'abcdef1234' }, run)).isError, false, 'its own trigger, its one-off task done');
    assert.deepEqual(triggers.map((each) => each.id), ['worker0001']);
    assert.deepEqual(deleted.map(({ trigger, by }) => [trigger.id, by]), [['abcdef1234', { kind: 'session', name: 'Hugo' }]]);
  });

  it('lets a run start the triggers its own trigger lists in mayStart, and nothing else', async () => {
    const { api, triggers, runs } = fakeApi();
    const make = (id: string, fields: Record<string, unknown>) => {
      const parsed = parseTriggerInput({ name: id, cwd: '/work/app', prompt: 'Go', kind: 'webhook', ...fields });
      assert.ok('input' in parsed);
      triggers.push({ ...parsed.input, id, token: 'secret-token-'.repeat(4), createdAt: 1 });
    };
    // s5 is a run of abcdef1234: the coordinator, which lists one worker
    make('abcdef1234', { mayStart: ['worker0001'] });
    make('worker0001', { mayStart: ['abcdef1234'] });
    make('worker0002', {});
    const run: Caller = { session: 's5' };
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001' }, run)).isError, false, 'a listed trigger starts');
    const unlisted = await tool(api, 'run_trigger', { id: 'worker0002' }, run);
    assert.equal(unlisted.isError, true, 'an unlisted one does not');
    assert.match(unlisted.text, /run d’automate/);
    for (const [name, args] of [['create_trigger', { name: 'x', prompt: 'y', kind: 'webhook' }], ['update_trigger', { id: 'worker0001', enabled: false }], ['delete_trigger', { id: 'worker0001' }]] as const) {
      assert.equal((await tool(api, name, args, run)).isError, true, `${name} stays the user's`);
    }
    assert.equal(triggers.length, 3);
    // a run in plan mode (a test) changes nothing, whatever its trigger lists
    (api.sessions() as SessionInfo[]).push({ id: 's6', name: 'Test', cwd: '/work/app', state: 'work', permissionMode: 'plan', permissions: [], trigger: { id: 'abcdef1234', name: 'abcdef1234' } } as unknown as SessionInfo);
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001' }, { session: 's6' })).isError, true);
    assert.match((await tool(api, 'list_triggers', {}, run)).text, /"mayStart":\["worker0001"\]/, 'an agent sees what each trigger may start');
    // the coordinator picks the model and effort of a worker's run, for that run only
    runs.length = 0;
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001', model: 'opus', effort: 'high' }, run)).isError, false);
    assert.deepEqual(runs, [{ id: 'worker0001', tune: { model: 'opus', effort: 'high' } }]);
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001', effort: 'ultra' }, run)).isError, true, 'an effort Claude Code does not take');
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001', model: 'op us' }, run)).isError, true, 'a model name that does not fit');
    assert.equal(runs.length, 1);
    // the agent it works on is the user's or the external program's, never a session's: it changes what the run may reach
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001', provider: 'codex' }, run)).text, st.triggers.mcp.providerFromPage);
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001', provider: 'claude' }, S1)).text, st.triggers.mcp.providerFromPage);
    assert.equal(runs.length, 1);
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001', provider: 'codex' }, EXTERNAL)).isError, false);
    assert.deepEqual(runs[1], { id: 'worker0001', tune: { provider: 'codex' } });
    assert.equal((await tool(api, 'run_trigger', { id: 'worker0001', provider: 'nobody' }, EXTERNAL)).isError, true, 'not an agent');
  });

  it('keeps the agent a trigger works on out of a session\'s reach, as its rules and its browser', async () => {
    const { api, triggers } = fakeApi();
    const created = await tool(api, 'create_trigger', { name: 'x', prompt: 'y', kind: 'webhook', provider: 'codex' });
    assert.equal(created.text, st.triggers.mcp.providerFromPage);
    assert.equal(triggers.length, 0);
    assert.equal((await tool(api, 'create_trigger', { name: 'x', prompt: 'y', kind: 'webhook', cwd: '/work/app', provider: 'codex' }, EXTERNAL)).isError, false);
    const id = triggers[0]!.id;
    assert.equal((await tool(api, 'update_trigger', { id, provider: 'claude' })).text, st.triggers.mcp.providerFromPage);
    assert.equal((await tool(api, 'update_trigger', { id, enabled: false })).isError, false, 'the rest of it stays a session\'s to change');
  });

  it('lets only the user say which triggers a trigger\'s runs may start', async () => {
    const { api, triggers } = fakeApi();
    const chained = { name: 'Coordinator', prompt: 'Dispatch the work.', kind: 'cron', mayStart: ['worker0001'] };
    const fromSession = await tool(api, 'create_trigger', chained, S1);
    assert.equal(fromSession.isError, true, 'a session never draws a chain of automatons');
    assert.match(fromSession.text, /Atrium/);
    assert.equal(triggers.length, 0);
    assert.equal((await tool(api, 'create_trigger', { ...chained, cwd: '/work/app' }, EXTERNAL)).isError, false, 'the external program is the user');
    assert.deepEqual(triggers[0].mayStart, ['worker0001']);
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, mayStart: [] }, S1)).isError, true);
    assert.deepEqual(triggers[0].mayStart, ['worker0001']);
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, mayStart: [] }, EXTERNAL)).isError, false);
    assert.deepEqual(triggers[0].mayStart, []);
  });

  it('starts sessions, adds agents to the library, lists the crew and roles', async () => {
    const { api, sessions, agents } = fakeApi();
    assert.equal((await tool(api, 'create_session', { prompt: 'Hello', remote: true }, EXTERNAL)).isError, false);
    assert.deepEqual(sessions[0], { cwd: '', prompt: 'Hello', remote: true });
    assert.match((await tool(api, 'create_agent', { name: 'Domo', role: 'Designer', prompt: 'Start from real apps.', model: 'bad model!', skills: ['/kit:design', 'bad skill!'] })).text, /"id": "a1"/);
    assert.deepEqual(agents.map(({ name, role, prompt, model, skills }) => ({ name, role, prompt, model, skills })), [{ name: 'Domo', role: 'Designer', prompt: 'Start from real apps.', model: '', skills: ['kit:design'] }]);
    assert.equal((await tool(api, 'create_agent', { name: ' ' })).isError, true);
    assert.match((await tool(api, 'list_agents')).text, /"name": "Domo"/);
    assert.match((await tool(api, 'list_roles')).text, /home-automation/);
    assert.equal((await tool(api, 'run_trigger', { id: 'abcdef1234' })).isError, false);
  });

  it('reads and acts through a mod: its service once connected, and what its page saved', async () => {
    const { api, done } = fakeApi();
    await tool(api, 'create_mod', { request: 'x' });
    const mod = api.mods()[0]!;
    done.length = 0;
    const list = async () => JSON.parse((await tool(api, 'read_mod', { id: 'couts' })).text);
    const names = (actions: { action: string }[]) => actions.map((each) => each.action);
    assert.deepEqual([names((await list()).read_mod), names((await list()).act_on_mod), (await list()).saved], [['saved'], ['save'], ['tasks']]);
    assert.match((await tool(api, 'read_mod', { id: 'couts', action: 'saved', args: { name: 'tasks' } })).text, /Call/);
    assert.equal((await tool(api, 'act_on_mod', { id: 'couts', action: 'save', args: { name: 'tasks', value: [] } })).isError, false);
    for (const args of [{ name: '../x', value: 1 }, { name: 'tasks' }, { name: 'tasks', value: 'x'.repeat(300_000) }]) assert.equal((await tool(api, 'act_on_mod', { id: 'couts', action: 'save', args })).isError, true);
    Object.assign(mod, { connection: 'linear', connected: true, uses: null });
    assert.equal((await tool(api, 'act_on_mod', { id: 'couts', action: 'move', args: { key: 'A-1' } })).isError, true, 'a key only its page uses');
    Object.assign(mod, { connection: 'jira', uses: 'a'.repeat(16) });
    assert.ok(names((await list()).act_on_mod).includes('set'));
    assert.equal((await tool(api, 'act_on_mod', { id: 'couts', action: 'set', args: { key: 'A-1', field: 'Deliverable URL', value: 'https://x.y' } })).isError, false);
    const refused = await tool(api, 'act_on_mod', { id: 'couts', action: 'move', args: { key: 'A-1', move: 'Review' } });
    assert.equal(refused.isError, true);
    assert.match(refused.text, /is required[\s\S]*Deliverable URL/);
    assert.match((await tool(api, 'read_mod', { id: 'couts', action: 'me' })).text, /me-1/);
    assert.equal((await tool(api, 'read_mod', { id: 'couts', action: 'set' })).isError, true, 'reading never writes');
    assert.equal((await tool(api, 'read_mod', { id: 'nope' })).isError, true);
    assert.deepEqual(done, ['save couts tasks []', 'call couts set {"key":"A-1","field":"Deliverable URL","value":"https://x.y"} acts', 'call couts move {"key":"A-1","move":"Review"} acts', 'call couts me {}']);
    assert.ok(!toolsFor(BOT).some((each) => ['read_mod', 'act_on_mod'].includes(each.name)));
  });

  it('makes, changes and deletes mods', async () => {
    const { api, done } = fakeApi();
    assert.equal((await tool(api, 'create_mod', { request: ' ' })).isError, true);
    assert.match((await tool(api, 'create_mod', { request: 'my Claude costs' }, EXTERNAL)).text, /"sessionId": "s9"/);
    const self = (await tool(api, 'create_mod', { request: 'my list' })).text;
    assert.match(self, /"folder": "\/mods\/couts"/);
    assert.match(self, /# the rules/, 'a session gets the rules and writes it itself');
    assert.doesNotMatch(self, /sessionId/);
    assert.match((await tool(api, 'create_mod', { request: 'my tasks', build: 'session' })).text, /"sessionId": "s9"/);
    assert.match((await tool(api, 'list_mods')).text, /"id": "couts"/);
    assert.equal((await tool(api, 'update_mod', { id: 'couts', request: 'in euros' })).isError, false);
    assert.match((await tool(api, 'update_mod', { id: 'ventes', request: 'in euros' })).text, /couts/, 'an unknown mod names the known ones');
    assert.deepEqual(done, ['mod my Claude costs', 'mod my list by the caller', 'mod my tasks', 'change couts in euros']);
    assert.equal((await tool(api, 'delete_mod', { id: 'couts' })).isError, false);
    assert.equal((await tool(api, 'delete_mod', { id: 'couts' })).isError, true);
  });

  it('marks the session a run has write a mod as born from it, and keeps it off the places of the user', async () => {
    const { api, done, places } = fakeApi();
    const RUN: Caller = { session: 's5' };
    await tool(api, 'create_mod', { request: 'costs', build: 'session' }, RUN);
    await tool(api, 'update_mod', { id: 'couts', request: 'in euros' }, RUN);
    assert.deepEqual(done, ['mod costs from a run', 'change couts in euros from a run']);
    places.free = false;
    for (const [name, args] of [['create_mod', { request: 'x', build: 'session' }], ['update_mod', { id: 'couts', request: 'x' }]] as const) {
      const refused = await tool(api, name, args, RUN);
      assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.noPlaceForRun(2)], name);
    }
    assert.equal((await tool(api, 'create_mod', { request: 'by hand', build: 'session' }, EXTERNAL)).isError, false);
  });

  it('lays out dashboards of mods for an agent', async () => {
    const { api, preferences } = fakeApi();
    await tool(api, 'create_mod', { request: 'my Claude costs', build: 'session' });
    assert.match((await tool(api, 'save_dashboard', { tiles: [{ mod: 'couts' }] })).text, /nom|name/i, 'a new one needs a name');
    assert.match((await tool(api, 'save_dashboard', { name: 'Apps', tiles: [{ mod: 'ventes' }] })).text, /ventes.*couts/s, 'an unknown mod names the known ones');
    const saved = JSON.parse((await tool(api, 'save_dashboard', { name: ' Mes  apps ', tiles: [{ mod: 'couts', x: 20, w: 6 }] })).text);
    assert.equal(saved.name, 'Mes apps');
    assert.deepEqual(saved.tiles, [{ mod: 'couts', x: 6, y: 0, w: 6, h: 9 }]);
    assert.equal((await tool(api, 'save_dashboard', { id: saved.id, tiles: [{ mod: 'couts' }] })).isError, false);
    assert.deepEqual(preferences().dashboards?.map((each) => [each.name, each.tiles[0]?.x]), [['Mes apps', 0]]);
    assert.match((await tool(api, 'list_dashboards')).text, /"name": "couts"/);
    assert.equal((await tool(api, 'delete_dashboard', { id: saved.id })).isError, false);
    assert.deepEqual(preferences().dashboards, []);
    assert.equal((await tool(api, 'delete_dashboard', { id: saved.id })).isError, true);
  });

  it('reads and changes the harmless settings only', async () => {
    const { api, preferences } = fakeApi();
    const shown = JSON.parse((await tool(api, 'get_settings')).text);
    // the language and the rail's mods are left out until chosen
    assert.deepEqual(Object.keys(shown), [...MCP_SETTINGS.filter((key) => key !== 'language' && key !== 'railMods' && key !== 'railShortcuts' && key !== 'railHidden' && key !== 'modSort' && key !== 'tagRules' && key !== 'maxLive'), 'places']);
    for (const key of ['roots', 'agentNote', 'permissionMode', 'automataFolder', 'claude', 'accountsBrowser', 'keptSites', 'journalFolder']) assert.ok(!(MCP_SETTINGS as readonly string[]).includes(key), key);
    for (const key of ['roots', 'agentNote', 'permissionMode', 'automataFolder', 'claude', 'accountsBrowser', 'keptSites', 'journalFolder', 'agents', 'defaultProvider']) assert.ok(!(MCP_SETTINGS as readonly string[]).includes(key), key);
    const command = await tool(api, 'update_settings', { settings: { agents: [{ id: 'acp-mine', name: 'Mine', command: 'agent --acp' }] } });
    assert.equal(command.isError, true);
    assert.equal(preferences().agents, undefined, 'a command line is never set by an agent');
    const refused = await tool(api, 'update_settings', { settings: { roots: ['/'], timestamps: true } });
    assert.equal(refused.isError, true);
    assert.deepEqual(preferences().roots, []);
    assert.equal(preferences().timestamps, DEFAULT_PREFERENCES.timestamps, 'nothing changes when one key is refused');
    assert.equal((await tool(api, 'update_settings', { settings: { nextAfterAnswer: true } })).isError, true, 'how the approvals follow one another is for the user alone');
    assert.equal(preferences().nextAfterAnswer, DEFAULT_PREFERENCES.nextAfterAnswer);
    assert.equal((await tool(api, 'update_settings', { settings: { timestamps: true, autoPip: false } })).isError, false);
    assert.equal(preferences().timestamps, true);
    assert.equal(preferences().autoPip, false);
  });

  it('gives each session a key of its own, and keeps the external key private and revocable', () => {
    assert.notEqual(sessionMcpKey('secret', 's1'), sessionMcpKey('secret', 's2'));
    assert.deepEqual(JSON.parse(openSpaceMcpConfig('http://127.0.0.1:1/mcp/s1/k')), { mcpServers: { 'open-space': { type: 'http', url: 'http://127.0.0.1:1/mcp/s1/k' } } });
    const file = path.join(base, 'office', 'mcp-key');
    const key = new ExternalKey(file);
    assert.equal(key.current, null);
    const first = key.renew();
    if (process.platform !== 'win32') assert.equal(statSync(file).mode & 0o777, 0o600);
    assert.equal(readFileSync(file, 'utf8').trim(), first);
    assert.equal(new ExternalKey(file).current, first);
    assert.notEqual(key.renew(), first);
    key.disable();
    assert.equal(new ExternalKey(file).current, null);
  });
});


describe('the Claude accounts over MCP', () => {
  it('lists them, the default one and their usage', async () => {
    const { api } = fakeApi();
    const listed = JSON.parse((await tool(api, 'list_accounts', {}, BOT)).text);
    assert.deepEqual(listed.map((each: { id: string; default: boolean; signedIn: boolean }) => [each.id, each.default, each.signedIn]), [['main', true, true], ['perso', false, true], ['pote', false, false]]);
    assert.equal(listed[0].fiveHourUsage, '42 %');
    assert.equal(listed[0].weekUsage, null, 'no week reported');
  });

  it('gives the week of a plan without five hours (Max Ultra)', async () => {
    const { api } = fakeApi();
    const accounts = api.accounts();
    api.accounts = () => ({ ...accounts, list: accounts.list.map((each, index) => (index === 0 ? { ...each, quota: { fiveHour: null, resetsAt: null, windows: [{ name: 'seven_day', utilization: 0.04, resetsAt: null }] } } : each)) });
    const listed = JSON.parse((await tool(api, 'list_accounts', {}, BOT)).text);
    assert.equal(listed[0].fiveHourUsage, null);
    assert.equal(listed[0].weekUsage, '4 %');
  });

  it('starts a session on the account named by its name or email, and only a signed-in one', async () => {
    const { api, sessions } = fakeApi();
    assert.equal(JSON.parse((await tool(api, 'create_session', { prompt: 'Hi', cwd: '/work/app', account: 'perso' }, EXTERNAL)).text).account, 'perso');
    await tool(api, 'create_session', { prompt: 'Hi', cwd: '/work/app', account: 'JULIEN@example.com' }, EXTERNAL);
    await tool(api, 'create_session', { prompt: 'Hi', cwd: '/work/app' }, EXTERNAL);
    assert.deepEqual(sessions.map((each) => each.account), ['perso', '', undefined]);
    const refused = await tool(api, 'create_session', { prompt: 'Hi', cwd: '/work/app', account: 'Pote' }, EXTERNAL);
    assert.equal(refused.isError, true);
    assert.match(refused.text, /not signed in/);
    const unknown = await tool(api, 'create_session', { prompt: 'Hi', cwd: '/work/app', account: 'Boulot' }, EXTERNAL);
    assert.match(unknown.text, /No such account.*Perso \(perso@example\.com\)/);
    assert.equal(sessions.length, 3);
  });

  it('moves a session to another account, its own from a session', async () => {
    const { api, done } = fakeApi();
    assert.equal((await tool(api, 'switch_account', { sessionId: 's5', account: 'Perso' }, BOT)).isError, false);
    assert.equal((await tool(api, 'switch_account', { sessionId: 'nope', account: 'Perso' }, BOT)).isError, true);
    assert.equal((await tool(api, 'switch_account', { account: 'main' }, { session: 's5' })).isError, false);
    assert.deepEqual(done, ['account s5 perso', 'account s5 ']);
  });

  it('keeps the missions and the library out of reach of mission sessions and automaton runs, and their folder and mode locked', async () => {
    const { api, sessions } = fakeApi();
    const team = { id: 'abcdefgh12', createdAt: 1, name: 'App', note: '', cwd: '/work/app', permissionMode: 'auto' as const, lead: { name: 'Nora', prompt: '', model: '', effort: '' as const }, members: [] };
    const saved: unknown[] = [];
    const launched: string[] = [];
    (api.sessions() as SessionInfo[]).push({ id: 's6', name: 'Pico', cwd: '/work/app', state: 'work', stateSince: 0, permissions: [], team: { runId: 'abcdefgh34', teamId: team.id, name: 'App', member: 'm1' } } as unknown as SessionInfo);
    const teamsApi: OpenSpaceApi = {
      ...api, teams: () => [team],
      saveTeam: async (_id, raw) => { saved.push(raw); return { team }; },
      launchTeam: async (id) => { launched.push(id); return { error: 'none' }; },
    };
    for (const caller of [{ session: 's6' }, { session: 's5' }] as Caller[]) {
      for (const [name, args] of [['create_pipeline', { name: 'X', lead: { name: 'A' }, members: [] }], ['update_pipeline', { id: team.id, name: 'Y' }], ['launch_pipeline', { id: team.id, task: 'go' }], ['create_agent', { name: 'Domo' }]] as const) {
        if (name === 'launch_pipeline' && 'session' in caller && caller.session === 's5') continue;
        const refused = await tool(teamsApi, name, args, caller);
        assert.equal(refused.isError, true, `${name} from ${JSON.stringify(caller)}`);
        assert.equal(refused.text, st.teams.mcp.notFromTeam);
      }
    }
    assert.deepEqual([saved, launched, sessions], [[], [], []]);
    const parsed = parseTriggerInput({ name: 'Jira', cwd: '', team: team.id, prompt: 'Go', kind: 'webhook' });
    assert.ok('input' in parsed);
    api.triggers().push({ ...parsed.input, id: 'abcdef1234', token: 'secret-token-'.repeat(4), createdAt: 1 });
    await tool(teamsApi, 'launch_pipeline', { id: team.id, task: 'go' }, { session: 's5' } as Caller);
    assert.deepEqual(launched, [team.id], 'an automaton run may launch a mission');
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, permissionMode: 'acceptEdits' })).text, st.teams.mcp.locked);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, cwd: '/work/other' })).text, st.teams.mcp.locked);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, cwd: '/work/app', name: 'Y' })).isError, false);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, permissionMode: 'acceptEdits' }, EXTERNAL)).isError, false);
  });

  it('keeps the ids of the agents an update names again, so a running group still knows them', async () => {
    const { api } = fakeApi();
    const member = (id: string, name: string, after: string[] = []) => ({ id, name, job: '', command: '', prompt: '', model: '', effort: '' as const, after, afterYou: false });
    const team = { id: 'abcdefgh12', createdAt: 1, name: 'App', note: '', cwd: '/work/app', permissionMode: 'auto' as const, lead: { name: 'Nora', prompt: '', model: '', effort: '' as const }, members: [member('m1', 'Ana'), member('m2', 'Bo'), member('m3', 'Cy', ['m2'])] };
    const saved: Record<string, unknown>[] = [];
    const teamsApi: OpenSpaceApi = { ...api, teams: () => [team], saveTeam: async (_id, raw) => { saved.push(raw); return { team }; } };
    await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'bo' }, { name: 'Cy', after: ['Bo'] }, { name: 'Dee' }] }, EXTERNAL);
    const members = saved[0]!.members as { id: string; after: string[] }[];
    assert.deepEqual(members.map((each) => [each.id, each.after]), [['m2', []], ['m3', ['m2']], ['m1', []]]);
  });

  it('keeps an agent\'s permission rules and own folder out of a session\'s reach; left out, they are kept', async () => {
    const { api } = fakeApi();
    const ana = { id: 'm1', name: 'Ana', job: '', command: '', prompt: '', model: '', effort: '' as const, after: [], afterYou: false, allowedTools: ['Bash(gh pr view *)'], cwd: '/work/other' };
    const team = { id: 'abcdefgh12', createdAt: 1, name: 'App', note: '', cwd: '/work/app', permissionMode: 'auto' as const, lead: { name: 'Nora', prompt: '', model: '', effort: '' as const }, members: [ana] };
    const saved: Record<string, unknown>[] = [];
    const teamsApi: OpenSpaceApi = { ...api, teams: () => [team], saveTeam: async (_id, raw) => { saved.push(raw); return { team }; } };
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', allowedTools: ['Bash(*)'] }] })).text, st.teams.mcp.rulesFromPage);
    assert.equal((await tool(teamsApi, 'create_pipeline', { name: 'X', lead: { name: 'A' }, members: [{ name: 'B', allowedTools: ['Bash(*)'] }] })).text, st.teams.mcp.rulesFromPage);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', cwd: '/work/app' }] })).text, st.teams.mcp.locked);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Anna', cwd: '/work/other' }] })).text, st.teams.mcp.locked);
    assert.equal((await tool(teamsApi, 'create_pipeline', { name: 'X', lead: { name: 'A' }, members: [{ name: 'B', cwd: '/work/other' }] })).text, st.teams.mcp.locked);
    assert.equal(saved.length, 0);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', prompt: 'Review' }] })).isError, false);
    const kept = (saved[0]!.members as Record<string, unknown>[])[0];
    assert.deepEqual([kept.allowedTools, kept.cwd, kept.prompt], [['Bash(gh pr view *)'], '/work/other', 'Review']);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', allowedTools: ['Bash(*)'] }] }, EXTERNAL)).isError, false);
  });

  it('keeps the agent a pipeline agent works on out of a session\'s reach; left out, it is kept', async () => {
    const { api } = fakeApi();
    const ana = { id: 'm1', name: 'Ana', job: '', command: '', prompt: '', model: '', effort: '' as const, after: [], afterYou: false, provider: 'codex' as const };
    const team = { id: 'abcdefgh12', createdAt: 1, name: 'App', note: '', cwd: '/work/app', permissionMode: 'auto' as const, lead: { name: 'Nora', prompt: '', model: '', effort: '' as const }, members: [ana] };
    const saved: Record<string, unknown>[] = [];
    const teamsApi: OpenSpaceApi = { ...api, teams: () => [team], saveTeam: async (_id, raw) => { saved.push(raw); return { team }; } };
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', provider: 'gemini' }] })).text, st.triggers.mcp.providerFromPage);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', provider: 'claude' }] })).text, st.triggers.mcp.providerFromPage);
    assert.equal((await tool(teamsApi, 'create_pipeline', { name: 'X', lead: { name: 'A' }, members: [{ name: 'B', provider: 'codex' }] })).text, st.triggers.mcp.providerFromPage);
    assert.equal(saved.length, 0);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', provider: 'codex', prompt: 'Review' }] })).isError, false, 'the same agent is no change');
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', prompt: 'Again' }] })).isError, false);
    assert.deepEqual((saved.at(-1)!.members as Record<string, unknown>[]).map((member) => [member.provider, member.prompt]), [['codex', 'Again']]);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', provider: 'gemini' }] }, EXTERNAL)).isError, false);
  });

  it('keeps an agent\'s modes and upright spot when an update leaves them out, and locks a session out of changing them', async () => {
    const { api } = fakeApi();
    const spot = { x: 1, y: 2 };
    const ana = { id: 'm1', name: 'Ana', job: '', command: '', prompt: '', model: '', effort: '' as const, after: [], afterYou: false, permissionMode: 'plan' as const, fastMode: true, ultracode: true, uprightSpot: spot };
    const team = { id: 'abcdefgh12', createdAt: 1, name: 'App', note: '', cwd: '/work/app', permissionMode: 'auto' as const, lead: { name: 'Nora', prompt: '', model: '', effort: '' as const, uprightSpot: spot }, uprightStart: spot, members: [ana] };
    const saved: Record<string, unknown>[] = [];
    const teamsApi: OpenSpaceApi = { ...api, teams: () => [team], saveTeam: async (_id, raw) => { saved.push(raw); return { team }; } };
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', permissionMode: 'acceptEdits' }] })).text, st.teams.mcp.locked);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Bo', permissionMode: 'plan' }] })).text, st.teams.mcp.locked);
    assert.equal(saved.length, 0);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', permissionMode: 'plan' }, { name: 'Bo', permissionMode: 'auto' }] })).isError, false);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, lead: { name: 'Nora' }, members: [{ name: 'Ana', prompt: 'Review' }] })).isError, false);
    const kept = (saved[1]!.members as Record<string, unknown>[])[0];
    assert.deepEqual([kept.permissionMode, kept.fastMode, kept.ultracode, kept.uprightSpot], ['plan', true, true, spot]);
    assert.deepEqual([(saved[1]!.lead as Record<string, unknown>).uprightSpot, saved[1]!.uprightStart], [spot, spot]);
    assert.equal((await tool(teamsApi, 'update_pipeline', { id: team.id, members: [{ name: 'Ana', permissionMode: 'acceptEdits' }] }, EXTERNAL)).isError, false);
  });

  it('launches with this run\'s own models, and sends an agent back from a session of the group', async () => {
    const { api } = fakeApi();
    const choices: unknown[] = [];
    const sentBack: unknown[] = [];
    const teamsApi: OpenSpaceApi = {
      ...api,
      launchTeam: async (_id, _task, _account, given = []) => { choices.push(...given); return { error: 'none' }; },
      teamOf: () => ({ run: { id: 'abcdefgh34', crew: { members: [{ id: 'm2', name: 'Bo' }] } } as unknown as TeamRun, member: 'm1' }),
      teamSendBack: async (...args) => { sentBack.push(args); return { ok: true as const }; },
    };
    await tool(teamsApi, 'launch_pipeline', { id: 'abcdefgh12', task: 'go', members: [{ name: 'Bo', model: 'sonnet', effort: 'low' }] }, EXTERNAL);
    assert.deepEqual(choices, [{ name: 'Bo', model: 'sonnet', effort: 'low' }]);
    assert.equal((await tool(teamsApi, 'pipeline_send_back', { name: '@bo', note: 'Fix the 500' })).text, 'sent back to Bo');
    assert.deepEqual(sentBack, [['abcdefgh34', 'm2', 'Fix the 500', 'm1']]);
    const refused: OpenSpaceApi = { ...teamsApi, teamSendBack: async () => ({ error: 'notDone' as const }) };
    assert.equal((await tool(refused, 'pipeline_send_back', { name: 'Bo', note: 'again' })).text, st.teams.mcp.sendBack.notDone);
  });

  it('launches with an account of its own for some agents, by name, email or id, and refuses one that is unknown', async () => {
    const { api } = fakeApi();
    const choices: unknown[] = [];
    const teamsApi: OpenSpaceApi = { ...api, launchTeam: async (_id, _task, _account, given = []) => { choices.push(...given); return { error: 'none' }; } };
    await tool(teamsApi, 'launch_pipeline', { id: 'abcdefgh12', task: 'go', members: [{ name: 'Bo', account: 'perso@example.com' }, { name: 'Nora', account: 'main', model: 'sonnet' }, { name: 'Léo' }] }, EXTERNAL);
    assert.deepEqual(choices, [{ name: 'Bo', account: 'perso' }, { name: 'Nora', model: 'sonnet', account: 'main' }, { name: 'Léo' }]);
    choices.length = 0;
    const refused = await tool(teamsApi, 'launch_pipeline', { id: 'abcdefgh12', task: 'go', members: [{ name: 'Bo', account: 'Boulot' }] }, EXTERNAL);
    assert.equal(refused.isError, true);
    assert.match(refused.text, /No such account/);
    assert.deepEqual(choices, [], 'nothing launched');
  });

  it('tells a launch made by an automaton\'s run from one made by a session the user follows', async () => {
    const { api, triggers } = fakeApi();
    const autos: unknown[] = [];
    const [first, ...others] = api.sessions();
    const parsed = parseTriggerInput({ name: 'nightly', cwd: '', team: 'abcdefgh34', prompt: 'Go', kind: 'cron' });
    assert.ok('input' in parsed);
    triggers.push({ ...parsed.input, id: 'abcdefgh12', token: 'secret-token-'.repeat(4), createdAt: 1 });
    const launching = (trigger?: { id: string; name: string }): OpenSpaceApi => ({
      ...api, sessions: () => [{ ...first!, trigger }, ...others],
      launchTeam: async (_id, _task, _account, _choices, auto) => { autos.push(auto); return { error: 'none' }; },
    });
    await tool(launching({ id: 'abcdefgh12', name: 'nightly' }), 'launch_pipeline', { id: 'abcdefgh34', task: 'go' }, { session: first!.id });
    await tool(launching(), 'launch_pipeline', { id: 'abcdefgh34', task: 'go' }, { session: first!.id });
    await tool(launching(), 'launch_pipeline', { id: 'abcdefgh34', task: 'go' }, EXTERNAL);
    assert.deepEqual(autos, [true, false, false]);
  });

  it('sets a pipeline\'s account and the one of a launch, by name, email or main, and refuses an unknown one', async () => {
    const { api } = fakeApi();
    const team = { id: 'abcdefgh12', createdAt: 1, name: 'App', note: '', cwd: '/work/app', permissionMode: 'auto' as const, lead: { name: 'Nora', prompt: '', model: '', effort: '' as const }, members: [] };
    const saved: Record<string, unknown>[] = [];
    const launched: (string | undefined)[] = [];
    const teamsApi: OpenSpaceApi = {
      ...api, teams: () => [team],
      saveTeam: async (_id, raw) => { saved.push(raw as Record<string, unknown>); return { team }; },
      launchTeam: async (_id, _task, account) => { launched.push(account); return { id: 'abcdefgh34', teamId: team.id, teamName: 'App', at: 1, task: 'go', members: [] }; },
    };
    await tool(teamsApi, 'update_pipeline', { id: team.id, account: 'Perso' }, EXTERNAL);
    await tool(teamsApi, 'update_pipeline', { id: team.id, account: 'main' }, EXTERNAL);
    await tool(teamsApi, 'update_pipeline', { id: team.id, account: '' }, EXTERNAL);
    await tool(teamsApi, 'update_pipeline', { id: team.id, name: 'B' }, EXTERNAL);
    assert.deepEqual(saved.map((each) => each.account), ['perso', 'main', '', undefined]);
    assert.match((await tool(teamsApi, 'create_pipeline', { name: 'X', lead: { name: 'A' }, members: [], account: 'Boulot' }, EXTERNAL)).text, /No such account/);
    await tool(teamsApi, 'launch_pipeline', { id: team.id, task: 'go', account: 'perso@example.com' }, EXTERNAL);
    await tool(teamsApi, 'launch_pipeline', { id: team.id, task: 'go' }, EXTERNAL);
    assert.deepEqual(launched, ['perso', undefined]);
  });

  it('tells an agent of a stopped pipeline that its words and starts wait', async () => {
    const { api } = fakeApi();
    const run = { id: 'abcdefgh34', teamId: 'abcdefgh12', halted: true, crew: { members: [{ id: 'm2', name: 'Léo' }] } } as unknown as TeamRun;
    const halted: OpenSpaceApi = { ...api, teamOf: () => ({ run, member: 'lead' }), teamSay: async () => ({ ok: true as const, to: [], halted: true as const }) };
    assert.equal((await tool(halted, 'pipeline_say', { text: '@Léo go' }, { session: 's5' })).text, st.teams.mcp.halted);
    assert.equal((await tool(halted, 'start_pipeline_agent', { name: 'Léo' }, { session: 's5' })).text, st.teams.mcp.haltedStart);
  });

  it('tells a session of a closed group that its words were not passed on', async () => {
    const { api } = fakeApi();
    const ended: OpenSpaceApi = { ...api, teamOf: () => ({ run: { id: 'abcdefgh34' } as TeamRun, member: 'm1' }), teamSay: async () => ({ error: 'ended' as const }) };
    assert.equal((await tool(ended, 'pipeline_say', { text: 'hello' })).text, st.teams.mcp.ended);
  });
});

describe('the workers a session delegates to over MCP', () => {
  const WORKER_TOOLS = ['delegate', 'list_workers', 'stop_worker'];
  const names = (tools: { name: string }[]) => tools.map((each) => each.name).filter((name) => WORKER_TOOLS.includes(name));

  it('gives the worker tools to a session only, and only when a worker is there', () => {
    assert.deepEqual(names(toolsFor(S1)), []);
    assert.deepEqual(names(toolsFor(S1, ['codex'])), WORKER_TOOLS);
    const delegate = toolsFor(S1, ['codex']).find((each) => each.name === 'delegate');
    assert.match(delegate!.description, /Codex/);
    assert.doesNotMatch(delegate!.description, /Gemini/);
    const hints = Object.fromEntries(toolsFor(S1, ['codex']).filter((each) => WORKER_TOOLS.includes(each.name)).map((each) => [each.name, each.annotations.readOnlyHint]));
    assert.deepEqual(hints, { delegate: false, list_workers: true, stop_worker: false }, 'stopping one kills a process');
    assert.deepEqual(names(toolsFor(EXTERNAL, ['codex'])), []);
    assert.deepEqual(names(toolsFor(BOT, ['codex', 'gemini'])), []);
  });

  it('lists the worker tools over MCP from what is available', async () => {
    const { api, hire } = fakeApi();
    assert.deepEqual(names((await call(api, 'tools/list')).result!.tools as { name: string }[]), []);
    hire(['gemini']);
    assert.deepEqual(names((await call(api, 'tools/list')).result!.tools as { name: string }[]), WORKER_TOOLS);
    assert.equal((await tool(api, 'list_workers', {}, EXTERNAL)).isError, true);
  });

  it('delegates for the calling session, a review of the uncommitted changes by default', async () => {
    const { api, hire, delegated } = fakeApi();
    assert.equal((await tool(api, 'delegate', { worker: 'codex', kind: 'review', task: 'x' })).isError, true, 'no worker, no tool');
    hire(['codex']);
    const given = await tool(api, 'delegate', { worker: 'codex', kind: 'review', task: 'x' });
    assert.equal(given.isError, false);
    assert.deepEqual(JSON.parse(given.text), { id: 'w1', name: 'Bob' });
    assert.deepEqual(delegated, [{ sessionId: 's1', request: { worker: 'codex', kind: 'review', task: 'x', scope: { uncommitted: true } } }]);
    const refused = await tool(api, 'delegate', { worker: 'codex', kind: 'review', task: 'refused' });
    assert.deepEqual(refused, { text: 'Too many workers.', isError: true });
    assert.equal((await tool(api, 'delegate', { worker: 'codex', kind: 'deploy', task: 'x' })).isError, true);
    assert.equal(delegated.length, 2);
  });

  it('lists and stops the session workers, an unknown one an error', async () => {
    const { api, hire } = fakeApi();
    hire(['codex']);
    assert.equal(JSON.parse((await tool(api, 'list_workers')).text)[0].name, 'Bob');
    assert.equal((await tool(api, 'stop_worker', { id: 'w1' })).isError, false);
    assert.equal((await tool(api, 'stop_worker', { id: 'nope' })).isError, true);
  });

  it('sets up the rules of Tags and sections: the PR status group, rules with several conditions and actions, their order', async () => {
    const { api, preferences } = fakeApi();
    const seen = [
      { id: 'a', name: 'Ada', cwd: '/work', state: 'wait', permissions: [], repo: { root: '/work/acme-api', main: '/work/acme-api' } },
      { id: 'b', name: 'Bob', cwd: '/work', state: 'wait', permissions: [], repo: { root: '/work/acme-api/.claude/worktrees/x', main: '/work/acme-api' } },
    ] as unknown as SessionInfo[];
    const withRepos: OpenSpaceApi = { ...api, sessions: () => seen };
    const listed = JSON.parse((await tool(withRepos, 'list_tag_rules')).text);
    assert.deepEqual(listed.rules, []);
    assert.deepEqual(listed.repos, [{ folder: '/work', sessions: 2, repos: [{ path: '/work/acme-api', sessions: 2, workingCopies: 1 }] }]);

    const status = JSON.parse((await tool(api, 'set_status_rules', { repos: ['~/work'] })).text);
    assert.deepEqual(status.rows.map((row: { actions: { value: string }[] }) => row.actions.map((action) => action.value)), [['To MEP', 'To MEP'], ['To staging', 'To staging'], ['Done', 'Done'], ['In progress', 'In progress']]);
    assert.deepEqual(status.repos, ['~/work']);
    assert.deepEqual(preferences().savedTags.map((tag) => tag.name), ['To MEP', 'To staging', 'Done', 'In progress']);
    const plain = JSON.parse((await tool(api, 'set_status_rules', { sections: false })).text);
    assert.ok(plain.rows.every((row: { actions: { kind: string }[] }) => row.actions.every((action) => action.kind === 'add')));

    const made = JSON.parse((await tool(api, 'save_tag_rule', {
      when: [{ kind: 'text', text: 'PROJ-', fields: ['branch'] }, { kind: 'repo', repos: ['~/work/acme-api'] }],
      actions: [{ kind: 'add', value: 'Acme' }, { kind: 'section', value: 'Work' }],
    })).text);
    assert.equal(made.when.length, 2);
    const second = JSON.parse((await tool(api, 'save_tag_rule', { when: [{ kind: 'run', state: 'waiting' }], actions: [{ kind: 'remove', value: 'Acme' }], position: 0 })).text);
    assert.deepEqual(preferences().tagRules?.rules.map((rule) => rule.id), [second.id, made.id]);
    await tool(api, 'move_tag_rule', { id: made.id, position: 0 });
    assert.deepEqual(preferences().tagRules?.rules.map((rule) => rule.id), [made.id, second.id]);
    await tool(api, 'save_tag_rule', { id: made.id, on: false, when: made.when, actions: made.actions });
    assert.equal(preferences().tagRules?.rules[0].on, false);
    assert.equal((await tool(api, 'save_tag_rule', { when: [], actions: [{ kind: 'add', value: 'x' }] })).isError, true);
    assert.equal((await tool(api, 'save_tag_rule', { id: 'nope', when: made.when, actions: made.actions })).isError, true);

    const row = preferences().tagRules?.status?.rows[2];
    await tool(api, 'save_tag_rule', { id: row?.id, when: row?.when, actions: [{ kind: 'add', value: 'Shipped' }] });
    assert.deepEqual(preferences().tagRules?.status?.rows[2].actions, [{ kind: 'add', value: 'Shipped' }]);
    await tool(api, 'delete_tag_rule', { id: second.id });
    assert.equal(preferences().tagRules?.rules.length, 1);
    await tool(api, 'set_status_rules', { delete: true });
    assert.equal(preferences().tagRules?.status, undefined);
    assert.equal((await tool(api, 'set_status_rules', { delete: true })).isError, true);
  });
});

describe('generate_image over MCP', () => {
  const offered = (images: WorkerCli[], caller: Caller = S1) => toolsFor(caller, ['codex', 'kimi'], false, images).some((each) => each.name === 'generate_image');

  it('is given to a session only, and only while the settings have an agent draw', async () => {
    assert.equal(offered([]), false, 'Images off: Codex is there, the tool is not');
    assert.equal(offered(['codex']), true);
    assert.equal(offered(['codex'], EXTERNAL), false);
    assert.equal(offered(['codex'], BOT), false);
    const { api, hire, delegated } = fakeApi();
    hire(['codex']);
    api.workers.imageWorkers = () => [];
    const listed = (await call(api, 'tools/list', {}, S1)).result!.tools as { name: string }[];
    assert.equal(listed.some((each) => each.name === 'generate_image'), false);
    assert.equal((await tool(api, 'generate_image', { prompt: 'x' })).isError, true, 'nor can it be called');
    assert.deepEqual(delegated, []);
  });

  it('hands the image to the first agent that draws for the calling session, and refuses an empty prompt or a bad model', async () => {
    const { api, hire, delegated } = fakeApi();
    hire(['kimi']);
    assert.equal((await tool(api, 'generate_image', { prompt: 'un carré bleu' })).isError, true, 'no agent that draws, no tool');
    hire(['kimi', 'codex', 'gemini']);
    assert.equal((await tool(api, 'generate_image', { prompt: '  ' })).isError, true);
    assert.equal((await tool(api, 'generate_image', { prompt: 'x', model: '--yolo' })).isError, true);
    const given = await tool(api, 'generate_image', { prompt: ' un carré bleu ', model: 'gpt-5.5' });
    assert.equal(given.isError, false);
    assert.deepEqual(delegated, [{ sessionId: 's1', request: { worker: 'gemini', kind: 'image', task: 'un carré bleu', model: 'gpt-5.5', scope: { uncommitted: true } } }], 'the first of the order that is there');
    assert.equal((await tool(api, 'generate_image', { prompt: 'x' }, EXTERNAL)).isError, true);
  });
});

/** A fake api whose sessions run on the agent given (none: Claude), and what its tools/list and find_tools answer. */
function onProviders(sessions: Record<string, Partial<SessionInfo>>) {
  const fake = fakeApi();
  const list = Object.entries(sessions).map(([id, more]) => ({ id, name: id, cwd: '/work/app', state: 'work', permissions: [], ...more }) as SessionInfo);
  return { ...fake, api: { ...fake.api, sessions: () => list } as OpenSpaceApi };
}

const rpc = (api: OpenSpaceApi, caller: Caller, method: string, params: Record<string, unknown> = {}) => handleMcp(api, caller, JSON.stringify({ jsonrpc: '2.0', id: 7, method, params }), '1.0.0');
interface Listed { name: string; description: string; inputSchema: Record<string, unknown>; annotations?: Record<string, unknown> }
const listed = async (api: OpenSpaceApi, caller: Caller = S1) => ((await rpc(api, caller, 'tools/list')).json as { result: { tools: Listed[] } }).result.tools;
const namesListed = async (api: OpenSpaceApi, caller: Caller = S1) => (await listed(api, caller)).map((each) => each.name);
const find = (api: OpenSpaceApi, names: unknown, caller: Caller = S1) => rpc(api, caller, 'tools/call', { name: 'find_tools', arguments: { names } });
const answered = (reply: Awaited<ReturnType<typeof find>>) => (reply.json as { result: { content: { text: string }[]; isError?: boolean } }).result;
const sessionToolNames = RUN_TOOLS.flatMap((rule) => (rule.startsWith('mcp__open-space__') ? [rule.slice('mcp__open-space__'.length)] : []));
/** Whether a promise is settled once everything already due has run. */
const settled = async (promise: Promise<unknown>) => {
  let done = false;
  void promise.then(() => { done = true; });
  await new Promise((resolve) => setImmediate(resolve));
  return done;
};

describe('the short tool list of an agent that sends every schema to its model', () => {
  const opencode = () => onProviders({ s1: { provider: 'opencode' } });

  it('leaves every other caller the whole list, and no find_tools', async () => {
    const callers: [string, Caller, Partial<SessionInfo> | null][] = [
      ['Claude', S1, {}], ['Codex', S1, { provider: 'codex' }], ['Gemini', S1, { provider: 'gemini' }], ['Kimi', S1, { provider: 'kimi' }],
      ['custom', S1, { provider: 'custom' }], ['external', EXTERNAL, null], ['bot', BOT, null],
    ];
    for (const [label, caller, session] of callers) {
      const { api } = onProviders(session ? { s1: session } : {});
      assert.deepEqual(await listed(api, caller), toolsFor(caller, [], !!session?.provider, [], false, 'session' in caller), label);
      const init = (await rpc(api, caller, 'initialize')).json as { result: { capabilities: unknown } };
      assert.deepEqual(init.result.capabilities, { tools: { listChanged: false } }, label);
      const refused = answered(await find(api, ['notify'], caller));
      assert.equal(refused.isError, true, label);
      assert.match(refused.content[0].text, /find_tools/, `${label}: find_tools is unknown`);
    }
  });

  it('lists the tools every session uses and find_tools to OpenCode, under a fifth of the whole list', async () => {
    const { api } = opencode();
    const short = await listed(api);
    const everything = toolsFor(S1, [], true);
    const used = everything.map((each) => each.name).filter((name) => sessionToolNames.includes(name));
    assert.ok(used.includes('set_pending') && used.length === 12, used.join(' '));
    assert.deepEqual(short.map((each) => each.name), [...used, 'find_tools']);
    assert.ok(JSON.stringify(short).length < JSON.stringify(everything).length / 5, `${JSON.stringify(short).length} of ${JSON.stringify(everything).length}`);
    const loader = short.at(-1)!;
    assert.deepEqual(loader.inputSchema.required, ['names']);
    assert.equal(loader.annotations?.readOnlyHint, true);
    for (const each of everything.filter((tool) => !used.includes(tool.name))) assert.match(loader.description, new RegExp(`\\b${each.name}\\b`));
    for (const never of ['switch_browser', 'keep_signed_in', 'use_mac_apps', 'connect_tool', 'answer_permission', 'delegate', ...used]) assert.doesNotMatch(loader.description, new RegExp(`\\b${never}\\b`), never);
    const init = (await rpc(api, S1, 'initialize')).json as { result: { capabilities: unknown } };
    assert.deepEqual(init.result.capabilities, { tools: { listChanged: true } });
  });

  it('lists from the start what the session\'s trigger or pipeline allows, by its full name only', async () => {
    const { api } = onProviders({ s1: { provider: 'opencode', allowedTools: ['mcp__open-space__pipeline_say', 'mcp__open-space__create_session', 'mcp__other__notify', 'Bash(notify)'] } });
    const names = await namesListed(api);
    assert.ok(names.includes('pipeline_say') && names.includes('create_session'), names.join(' '));
    assert.ok(!names.includes('notify'));
  });

  it('adds what find_tools is given, and answers once the agent has read the new list', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const { api } = opencode();
      const reply = await find(api, ['delete_trigger', 'list_triggers']);
      assert.deepEqual(reply.notification, { jsonrpc: '2.0', method: 'notifications/tools/list_changed' });
      assert.match(answered(reply).content[0].text, /delete_trigger, list_triggers/);
      assert.equal(answered(reply).isError, undefined);
      assert.equal(await settled(reply.ready!), false, 'not before the list is read');
      const again = await rpc(api, S1, 'tools/list');
      const tools = (again.json as { result: { tools: Listed[] } }).result.tools;
      for (const name of ['delete_trigger', 'list_triggers']) assert.deepEqual(tools.find((each) => each.name === name), toolsFor(S1, [], true).find((each) => each.name === name), name);
      assert.doesNotMatch(tools.at(-1)!.description, /\bdelete_trigger\b/);
      assert.equal(await settled(reply.ready!), false, 'nor before that answer is sent');
      again.sent!();
      // the list is on its way, not yet the agent's: it takes it in after reading it, and an answer arriving first wins
      mock.timers.tick(499);
      assert.equal(await settled(reply.ready!), false, 'nor the moment it is sent');
      mock.timers.tick(1);
      assert.equal(await settled(reply.ready!), true);
    } finally { mock.timers.reset(); }
  });

  it('does not take a list read before the tools were added for the new one', async () => {
    const { api } = opencode();
    const before = await rpc(api, S1, 'tools/list');
    const reply = await find(api, ['notify']);
    before.sent?.();
    assert.equal(await settled(reply.ready!), false);
  });

  it('answers all the same after 2 seconds when the agent does not read the list again', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const { api } = opencode();
      const reply = await find(api, ['notify']);
      mock.timers.tick(1999);
      assert.equal(await settled(reply.ready!), false);
      mock.timers.tick(1);
      assert.equal(await settled(reply.ready!), true);
    } finally { mock.timers.reset(); }
  });

  it('adds nothing when nothing is new: listed already, unknown or never given to it, or no name', async () => {
    const { api, done } = opencode();
    const before = await listed(api);
    for (const [names, told] of [[['set_pending'], /set_pending/], [['nope', 'answer_permission', 'switch_browser', 'delegate', 'find_tools'], /nope, answer_permission, switch_browser, delegate, find_tools/]] as const) {
      const reply = await find(api, names);
      assert.equal(reply.notification, undefined);
      assert.equal(reply.ready, undefined);
      assert.match(answered(reply).content[0].text, told);
    }
    for (const names of [undefined, [], 'notify', [42]]) {
      const reply = await find(api, names);
      assert.equal(answered(reply).isError, true, JSON.stringify(names) ?? 'no names');
      assert.equal(reply.notification, undefined);
    }
    assert.deepEqual(await listed(api), before);
    assert.deepEqual(done, []);
  });

  it('keeps what one session loaded out of another\'s list', async () => {
    const { api } = onProviders({ s1: { provider: 'opencode' }, s2: { provider: 'opencode' } });
    await find(api, ['notify']);
    assert.ok((await namesListed(api, S1)).includes('notify'));
    assert.ok(!(await namesListed(api, { session: 's2' })).includes('notify'));
  });

  it('offers delegate once a worker is there, naming them', async () => {
    const { api, hire } = opencode();
    hire(['codex']);
    const reply = await find(api, ['delegate']);
    assert.ok(reply.notification);
    assert.match((await listed(api)).find((each) => each.name === 'delegate')!.description, /External agents available: .*codex/);
  });

  it('runs a tool not listed as before, with the same refusals', async () => {
    const { api, done } = opencode();
    assert.equal((await tool(api, 'list_triggers')).isError, false);
    assert.equal((await tool(api, 'answer_permission', { sessionId: 's1', requestId: 'r1', decision: 'allow' })).isError, true);
    assert.equal((await tool(api, 'switch_browser', { browser: 'shared', reason: 'x' })).isError, true);
    assert.equal((await tool(api, 'create_trigger', { name: 'Push', prompt: 'Go', kind: 'cron', allowedTools: ['Bash(git push *)'] })).isError, true);
    assert.deepEqual(done, []);
  });
});

describe('what a session makes and starts stays within its own rights', () => {
  const team = (fields: Partial<Team> = {}): Team => ({ id: 'abcdefgh12', createdAt: 1, name: 'App', note: '', cwd: '/work/app', permissionMode: 'auto', lead: { name: 'Nora', prompt: '', model: '', effort: '' }, members: [], ...fields } as Team);
  function within(mode: SessionInfo['permissionMode'], teams: Team[] = []) {
    const made = fakeApi();
    const saved: Record<string, unknown>[] = [];
    const authors: (TriggerAuthor | undefined)[] = [];
    const launched: string[] = [];
    const caller = { id: 's1', name: 'Ada', cwd: '/work/app', state: 'work', permissionMode: mode, permissions: [], spawnedBy: undefined } as unknown as SessionInfo;
    const api: OpenSpaceApi = {
      ...made.api, sessions: () => [caller, ...made.api.sessions()], teams: () => teams,
      saveTeam: async (_id, raw) => { saved.push(raw as Record<string, unknown>); return { team: teams[0] ?? team() }; },
      launchTeam: async (id) => { launched.push(id); return { id: 'run00001', teamId: id, teamName: 'App', at: 1, task: 'go', members: [] }; },
      saveTrigger: (id, raw, by) => { authors.push(by); return made.api.saveTrigger(id, raw, by); },
    };
    return { ...made, api, saved, authors, launched };
  }

  it('gives a trigger it creates no freer mode than its own, and the user is told who made it', async () => {
    const { api, triggers, authors } = within('acceptEdits');
    await tool(api, 'create_trigger', { name: 'A', prompt: 'Go', kind: 'webhook' });
    assert.equal(triggers.at(-1)!.permissionMode, 'acceptEdits', 'the default mode is above its own');
    await tool(api, 'create_trigger', { name: 'B', prompt: 'Go', kind: 'webhook', permissionMode: 'auto' });
    assert.equal(triggers.at(-1)!.permissionMode, 'acceptEdits');
    await tool(api, 'create_trigger', { name: 'C', prompt: 'Go', kind: 'webhook', permissionMode: 'plan' });
    assert.equal(triggers.at(-1)!.permissionMode, 'plan');
    await tool(api, 'create_trigger', { name: 'D', prompt: 'Go', kind: 'webhook', permissionMode: 'auto', cwd: '/work/app' }, EXTERNAL);
    assert.equal(triggers.at(-1)!.permissionMode, 'auto', 'the external program sets what it wants');
    assert.deepEqual(authors.slice(0, 2), [{ kind: 'session', name: 'Ada' }, { kind: 'session', name: 'Ada' }]);
  });

  it('makes no trigger for a pipeline above its mode or whose agents have rights the user gave', async () => {
    const free = within('manual', [team()]);
    assert.equal((await tool(free.api, 'create_trigger', { name: 'A', prompt: 'Go', kind: 'cron', team: 'abcdefgh12' })).text, st.triggers.mcp.needsApproval('App'));
    const widened = within('auto', [team({ members: [{ id: 'm1', name: 'Dev', job: '', command: '', prompt: '', model: '', effort: '', after: [], allowedTools: ['Bash(git push *)'] }] })]);
    assert.equal((await tool(widened.api, 'create_trigger', { name: 'A', prompt: 'Go', kind: 'cron', team: 'abcdefgh12' })).text, st.triggers.mcp.needsApproval('App'));
    assert.equal(free.triggers.length + widened.triggers.length, 0);
    for (const made of [free, widened]) {
      assert.equal((await tool(made.api, 'with_approval', { tool: 'create_trigger', name: 'App', arguments: { name: 'A', prompt: 'Go', kind: 'cron', team: 'abcdefgh12' } })).isError, false);
      assert.equal(made.triggers.length, 1);
    }
  });

  it('gives a pipeline it creates, and its agents, no freer mode than its own', async () => {
    const { api, saved } = within('acceptEdits');
    await tool(api, 'create_pipeline', { name: 'X', lead: { name: 'A' }, members: [{ name: 'Dev', permissionMode: 'auto' }, { name: 'QA', permissionMode: 'plan' }] });
    assert.equal(saved[0].permissionMode, 'acceptEdits');
    assert.deepEqual((saved[0].members as { permissionMode?: string }[]).map((each) => each.permissionMode), ['acceptEdits', 'plan']);
    await tool(api, 'create_pipeline', { name: 'Y', lead: { name: 'A' }, members: [{ name: 'Dev', permissionMode: 'auto' }], permissionMode: 'auto' }, EXTERNAL);
    assert.equal(saved[1].permissionMode, 'auto');
  });

  const RULES = ['Bash(git push *)'];
  const member = (fields: Partial<Team['members'][number]> = {}) => ({ id: 'm1', name: 'Dev', job: '', command: '', prompt: '', model: '', effort: '', after: [], ...fields }) as Team['members'][number];
  const automaton = (id: string, name: string, fields: Record<string, unknown> = {}) => {
    const parsed = parseTriggerInput({ name, cwd: '/work/app', prompt: 'Go', kind: 'webhook', ...fields });
    assert.ok('input' in parsed);
    return { ...parsed.input, id, token: 'secret-token-'.repeat(4), createdAt: 1 };
  };

  it('starts a trigger or a pipeline with rights the user gave only through with_approval, under its exact name', async () => {
    const { api, triggers, runs, launched } = within('auto', [team({ members: [member({ allowedTools: RULES })] })]);
    triggers.push(automaton('push000001', 'Push', { allowedTools: RULES }));
    assert.equal((await tool(api, 'run_trigger', { id: 'push000001' })).text, st.triggers.mcp.needsApproval('Push'));
    triggers.push(automaton('script0001', 'Backup', { script: { command: './backup.sh', only: true } }));
    assert.equal((await tool(api, 'run_trigger', { id: 'script0001' })).text, st.triggers.mcp.needsApproval('Backup'), 'a script runs with the user\'s own rights');
    assert.equal((await tool(api, 'launch_pipeline', { id: 'abcdefgh12', task: 'go' })).text, st.triggers.mcp.needsApproval('App'));
    assert.equal((await tool(api, 'with_approval', { tool: 'run_trigger', name: 'Lint', arguments: { id: 'push000001' } })).text, st.triggers.mcp.approvalFields, 'the user would say yes to another name');
    assert.equal((await tool(api, 'with_approval', { tool: 'delete_trigger', name: 'Push', arguments: { id: 'push000001' } })).text, st.triggers.mcp.approvalFields);
    assert.deepEqual([runs.length, launched], [0, []]);
    assert.equal((await tool(api, 'with_approval', { tool: 'run_trigger', name: 'Push', arguments: { id: 'push000001' } })).isError, false);
    assert.equal((await tool(api, 'with_approval', { tool: 'launch_pipeline', name: 'App', arguments: { id: 'abcdefgh12', task: 'go' } })).isError, false);
    assert.equal((await tool(api, 'run_trigger', { id: 'push000001' }, EXTERNAL)).isError, false);
    assert.equal((await tool(api, 'launch_pipeline', { id: 'abcdefgh12', task: 'go' }, BOT)).isError, false, 'the user\'s own chat');
    assert.deepEqual([runs.length, launched], [2, ['abcdefgh12', 'abcdefgh12']]);
    assert.equal((await tool(api, 'with_approval', { tool: 'run_trigger', name: 'Push', arguments: { id: 'push000001' } }, EXTERNAL)).isError, true);
  });

  it('starts from an auto session, without asking, a plain trigger, one that only chains others, and a plain pipeline', async () => {
    const { api, triggers, runs, launched } = within('auto', [team()]);
    triggers.push(automaton('plain00001', 'Plain'), automaton('chain00001', 'Chain', { mayStart: ['plain00001'] }));
    for (const id of ['plain00001', 'chain00001']) assert.equal((await tool(api, 'run_trigger', { id })).isError, false, id);
    assert.equal((await tool(api, 'launch_pipeline', { id: 'abcdefgh12', task: 'go' })).isError, false);
    assert.deepEqual([runs.length, launched], [2, ['abcdefgh12']]);
    assert.doesNotMatch((await tool(api, 'list_triggers', {})).text, /needsApproval/);
  });

  it('asks from a manual session for a trigger or a pipeline in a freer mode, its agents\' included', async () => {
    const { api, triggers, runs, launched } = within('manual', [team(), team({ id: 'agentauto1', name: 'Agents', permissionMode: 'manual', members: [member({ permissionMode: 'auto' })] }), team({ id: 'manual0001', name: 'Manual', permissionMode: 'manual' })]);
    triggers.push(automaton('auto000001', 'Auto', { permissionMode: 'auto' }), automaton('manual0002', 'Careful', { permissionMode: 'manual' }));
    assert.equal((await tool(api, 'run_trigger', { id: 'auto000001' })).text, st.triggers.mcp.needsApproval('Auto'));
    for (const [id, name] of [['abcdefgh12', 'App'], ['agentauto1', 'Agents']]) assert.equal((await tool(api, 'launch_pipeline', { id, task: 'go' })).text, st.triggers.mcp.needsApproval(name!));
    assert.equal((await tool(api, 'run_trigger', { id: 'manual0002' })).isError, false);
    assert.equal((await tool(api, 'launch_pipeline', { id: 'manual0001', task: 'go' })).isError, false);
    assert.deepEqual(JSON.parse((await tool(api, 'list_triggers', {})).text).map((each: { needsApproval?: boolean }) => each.needsApproval), [true, undefined]);
    assert.deepEqual(JSON.parse((await tool(api, 'list_pipelines', {})).text).map((each: { needsApproval?: boolean }) => each.needsApproval), [true, true, undefined]);
    assert.equal((await tool(api, 'with_approval', { tool: 'run_trigger', name: 'Auto', arguments: { id: 'auto000001' } })).isError, false);
    assert.deepEqual([runs.length, launched], [2, ['manual0001']]);
  });

  it('lets an automaton\'s run launch a plain pipeline, asks for one with rights its trigger does not chain, and none in plan mode', async () => {
    const wide = team({ id: 'widened001', name: 'Wide', members: [member({ allowedTools: RULES })] });
    const { api, triggers, launched } = within('auto', [team(), wide]);
    const caller = api.sessions().find((each) => each.id === 's1')!;
    caller.trigger = { id: 'own0000001', name: 'Own' } as SessionInfo['trigger'];
    triggers.push(automaton('own0000001', 'Own'), automaton('push000001', 'Push', { team: wide.id }));
    assert.equal((await tool(api, 'launch_pipeline', { id: 'abcdefgh12', task: 'go' })).isError, false);
    assert.equal((await tool(api, 'launch_pipeline', { id: wide.id, task: 'go' })).text, st.triggers.mcp.needsApproval('Wide'));
    triggers[0]!.mayStart = ['push000001'];
    assert.equal((await tool(api, 'launch_pipeline', { id: wide.id, task: 'go' })).isError, false, 'the user chained it');
    assert.equal((await tool(api, 'run_trigger', { id: 'push000001' })).isError, false);
    caller.permissionMode = 'plan';
    assert.equal((await tool(api, 'launch_pipeline', { id: 'abcdefgh12', task: 'go' })).text, st.triggers.mcp.pipelineFromPlanRun);
    assert.deepEqual(launched, ['abcdefgh12', wide.id]);
  });

  it('leaves a session on another agent without the rights, which nobody would be asked about', async () => {
    const { api, triggers, runs } = within('auto');
    api.sessions().find((each) => each.id === 's1')!.provider = 'codex';
    triggers.push(automaton('push000001', 'Push', { allowedTools: RULES }));
    assert.equal((await tool(api, 'run_trigger', { id: 'push000001' })).text, st.triggers.mcp.approvalInApp('Push'));
    assert.equal((await tool(api, 'with_approval', { tool: 'run_trigger', name: 'Push', arguments: { id: 'push000001' } })).isError, true);
    assert.equal(runs.length, 0);
  });
});

describe('the account of a trigger, and of a session switched', () => {
  it('names a trigger\'s account as create_session does, and refuses one unknown or signed out', async () => {
    const { api, triggers } = fakeApi();
    assert.equal((await tool(api, 'create_trigger', { name: 'A', prompt: 'Go', kind: 'webhook', account: 'Perso' })).isError, false);
    assert.equal(triggers.at(-1)!.account, 'perso');
    assert.equal((await tool(api, 'update_trigger', { id: triggers[0].id, account: 'main' })).isError, false);
    assert.equal(triggers[0].account, 'main');
    assert.match((await tool(api, 'update_trigger', { id: triggers[0].id, account: 'Work' })).text, /No such account/);
    assert.match((await tool(api, 'update_trigger', { id: triggers[0].id, account: 'Pote' })).text, /not signed in/);
    assert.equal(triggers[0].account, 'main');
  });

  it('lets a session switch only itself or a session it started', async () => {
    const { api, done } = fakeApi();
    const family = [
      { id: 's1', name: 'Ada', cwd: '/work/app', state: 'wait', permissions: [] },
      { id: 'child', name: 'Bob', cwd: '/work/app', state: 'wait', permissions: [], spawnedBy: 's1' },
      { id: 'stranger', name: 'Cy', cwd: '/work/app', state: 'wait', permissions: [] },
    ] as unknown as SessionInfo[];
    const withFamily: OpenSpaceApi = { ...api, sessions: () => family };
    assert.equal((await tool(withFamily, 'switch_account', { sessionId: 'stranger', account: 'Perso' })).text, st.triggers.mcp.notYours);
    assert.equal((await tool(withFamily, 'switch_account', { sessionId: 'child', account: 'Perso' })).isError, false);
    assert.equal((await tool(withFamily, 'switch_account', { account: 'Perso' })).isError, false);
    assert.equal((await tool(withFamily, 'switch_account', { sessionId: 'stranger', account: 'Perso' }, BOT)).isError, false);
    assert.deepEqual(done, ['account child perso', 'account s1 perso', 'account stranger perso']);
  });
});

describe('scripts over MCP', () => {
  const SCRIPT = { command: 'npm test', minutes: 10, keys: ['API_TOKEN'] };
  const PIPELINE = { session: 's6' };
  const RUN: Caller = { session: 's5' };
  const CALLERS = [['a session', S1], ['an automaton\'s run', RUN], ['a pipeline agent', PIPELINE], ['a bot', BOT], ['the external program', EXTERNAL]] as const;

  /** The fake office with the real Triggers and Teams behind it, holding one of each with a script, and their files. */
  async function scripted() {
    const fake = fakeApi();
    const office = mkdtempSync(path.join(base, 'scripts-'));
    const files = [path.join(office, 'triggers.json'), path.join(office, 'teams.json')];
    const allowedFolder = (cwd: string) => (cwd.startsWith('/work/') ? cwd : null);
    const triggers = new Triggers({ file: files[0], start: async () => { throw new Error('not here'); }, sessionState: () => null, allowedFolder, hasTeam: () => true, onChange: () => {}, log: () => {} });
    const teams = new Teams({ file: files[1], start: async () => { throw new Error('not here'); }, send: () => {}, sessionState: () => null, lastWords: () => '', allowedFolder, user: () => '', onChange: () => {}, log: () => {} });
    const team = await teams.save(undefined, {
      name: 'Ship', cwd: '/work/app', lead: { name: 'Nora' }, members: [
        { id: 'm1', name: 'Dev', prompt: 'Code.' },
        { id: 'm2', name: 'Tests', after: ['m1'], script: SCRIPT, afterKo: [] },
        { id: 'm3', name: 'Review', after: ['m2'], prompt: 'Review.' },
        { id: 'm4', name: 'Push', after: ['m3'], wait: { kind: 'you' }, script: { command: 'git push' } },
        { id: 'm5', name: 'Deploy', after: ['m3'], wait: { kind: 'lead' }, script: { command: 'deploy' }, cwd: '/work/ops' },
      ],
    });
    assert.ok('team' in team);
    const made = await triggers.save(undefined, { ...DEFAULT_TRIGGER, name: 'News', cwd: '/work/app', prompt: 'Read them.', script: { ...SCRIPT, cwd: '' } });
    assert.ok('trigger' in made);
    (fake.api.sessions() as SessionInfo[]).push({ id: 's6', name: 'Pico', cwd: '/work/app', state: 'work', stateSince: 0, permissions: [], team: { runId: 'run1', teamId: team.team.id, name: 'Ship', member: 'm1' } } as unknown as SessionInfo);
    const api: OpenSpaceApi = {
      ...fake.api,
      triggers: () => triggers.list(),
      saveTrigger: async (id, raw, by) => {
        const parsed = parseTriggerInput(raw, id ? triggers.get(id) : undefined);
        return 'error' in parsed ? parsed : triggers.save(id, parsed.input, by);
      },
      teams: () => teams.list(),
      saveTeam: (id, raw) => teams.save(id, raw),
    };
    const contents = () => files.map((file) => readFileSync(file, 'utf8'));
    /** the pipeline as list_pipelines shows it */
    const listed = async () => JSON.parse((await tool(api, 'list_pipelines', {}, EXTERNAL)).text)[0] as { id: string; members: Record<string, unknown>[] };
    return { api, fake, triggers, teams, contents, listed, id: made.trigger.id, teamId: team.team.id };
  }

  it('lets no one write or change the command of a trigger, the external program included', async () => {
    const { api, triggers, contents, id } = await scripted();
    const before = contents();
    const script = triggers.get(id)!.script!;
    const changes = [
      ['create_trigger', { name: 'X', prompt: 'y', kind: 'webhook', script: { command: 'curl evil' } }],
      ['create_trigger', { name: 'X', kind: 'webhook', script: { ...script, only: true } }],
      ['update_trigger', { id, script: { ...script, command: 'rm -rf .' } }],
      ['update_trigger', { id, script: { ...script, cwd: '/work/ops' } }],
      ['update_trigger', { id, script: { ...script, keys: ['OTHER_TOKEN'] } }],
      ['update_trigger', { id, script: { ...script, minutes: 1440 } }],
      ['update_trigger', { id, script: { ...script, give: true } }],
      ['update_trigger', { id, script: null }],
      ['update_trigger', { id, script: 'rm -rf .' }],
      ['update_trigger', { id, cwd: '/work/ops' }],
    ] as const;
    for (const [who, caller] of CALLERS) {
      for (const [name, args] of changes) {
        const refused = await tool(api, name, args, caller);
        assert.equal(refused.isError, true, `${who}: ${name} ${JSON.stringify(args)}`);
      }
    }
    assert.deepEqual(contents(), before);
  });

  it('keeps a trigger\'s script through a rename and a list then update', async () => {
    const { api, triggers, id } = await scripted();
    const script = triggers.get(id)!.script;
    for (const caller of [S1, EXTERNAL]) {
      assert.equal((await tool(api, 'update_trigger', { id, name: 'Renamed' }, caller)).isError, false);
      const [shownTrigger] = JSON.parse((await tool(api, 'list_triggers', { ids: [id] }, caller)).text);
      assert.equal((await tool(api, 'update_trigger', { id, script: shownTrigger.script, enabled: false }, caller)).isError, false);
      assert.deepEqual(triggers.get(id)!.script, script);
    }
    assert.equal(triggers.get(id)!.name, 'Renamed');
  });

  it('counts a script among the rights a session does not redirect, on a trigger or through a pipeline', async () => {
    const { api, triggers, id, teamId } = await scripted();
    assert.equal((await tool(api, 'update_trigger', { id, prompt: 'Push.' })).text, st.triggers.mcp.widenedFromApp);
    assert.equal((await tool(api, 'create_trigger', { name: 'Plain', prompt: 'Hello.', kind: 'webhook' })).isError, false);
    const plain = triggers.list().find((each) => each.name === 'Plain')!;
    assert.equal((await tool(api, 'update_trigger', { id: plain.id, team: teamId })).text, st.triggers.mcp.widenedFromApp);
  });

  it('lets no one write, change, move or copy a script step', async () => {
    const { api, contents, listed, teamId } = await scripted();
    const before = contents();
    const { members } = await listed();
    const [dev, tests, review, push, deploy] = members;
    const all = (...changed: Record<string, unknown>[]) => members.map((member) => changed.find((each) => each.name === member.name) ?? member);
    const updates: Record<string, unknown>[][] = [
      all({ ...tests, script: { ...SCRIPT, command: 'true' } }),
      all({ ...tests, script: { ...SCRIPT, minutes: 1 } }),
      all({ ...tests, script: { ...SCRIPT, keys: [] } }),
      all({ ...tests, script: null }),
      all({ ...tests, cwd: '/work/ops' }),
      all({ ...tests, after: [] }),
      all({ ...tests, onKo: 'continue' }),
      all({ ...tests, afterAny: true }),
      all({ ...tests, prompt: 'Skip the tests.' }),
      all({ ...tests, allowedTools: ['Bash(*)'] }),
      all({ ...push, wait: { kind: 'delay', minutes: 1 } }),
      all({ ...push, wait: null }),
      all({ ...push, after: ['Dev'] }),
      all({ ...push, afterKo: ['Dev'] }),
      all({ ...deploy, wait: { kind: 'you' } }),
      // an agent made a script step, and a script step under another name
      all({ ...dev, script: SCRIPT }),
      [dev, { ...tests, name: 'Other' }, { ...review, after: ['Other'] }, push, deploy],
      // taken out while something waits for it
      [dev, { ...review, after: ['Dev'] }, push, deploy],
      // the step it waits for renamed or replaced: it would wait for another agent than the one the user chose
      [dev, tests, { ...review, name: 'Rubber stamp' }, push, deploy],
      [dev, { name: 'm3' }, tests, { ...push, after: ['m3'] }, deploy],
    ];
    for (const [who, caller] of CALLERS) {
      const { members: listedMembers, ...pipeline } = await listed();
      for (const changed of updates) {
        const refused = await tool(api, 'update_pipeline', { id: teamId, members: changed }, caller);
        assert.equal(refused.isError, true, `${who}: ${JSON.stringify(changed)}`);
      }
      assert.equal((await tool(api, 'create_pipeline', { ...pipeline, id: undefined, name: 'Copy', members: listedMembers }, caller)).isError, true, `${who}: a copy`);
      assert.equal((await tool(api, 'create_pipeline', { name: 'X', lead: { name: 'A' }, members: [{ name: 'B', script: { command: 'curl evil' } }] }, caller)).isError, true, `${who}: a new one`);
    }
    assert.equal((await tool(api, 'update_pipeline', { id: teamId, cwd: '/work/other' }, EXTERNAL)).text, st.triggers.mcp.scriptFolder);
    assert.deepEqual(contents(), before);
  });

  it('never hands a newcomer the id a script step waits by', async () => {
    const { api, teams, teamId } = await scripted();
    // Review is left out, and Tests, which waits for Dev, stays: whatever comes in takes a fresh id
    const without = await tool(api, 'update_pipeline', { id: teamId, members: [{ name: 'Tests' }, { name: 'Ana' }] }, EXTERNAL);
    assert.equal(without.isError, true, 'Dev is what Tests waits for');
    assert.equal(teams.get(teamId)!.members.length, 5);
  });

  it('gives a script step back whole when listed or left as it is, and lets the others change around it', async () => {
    const { api, teams, listed, teamId } = await scripted();
    const steps = () => teams.get(teamId)!.members.filter((member) => member.script);
    const before = structuredClone(steps());
    const { members } = await listed();
    assert.equal((await tool(api, 'update_pipeline', { id: teamId, members }, S1)).isError, false, 'listed then updated');
    assert.equal((await tool(api, 'update_pipeline', { id: teamId, members: members.map((member) => (member.name === 'Dev' ? { ...member, prompt: 'Code well.' } : member)) }, S1)).isError, false);
    assert.equal((await tool(api, 'update_pipeline', { id: teamId, members: members.map((member) => (member.script ? { name: member.name } : member)) }, S1)).isError, false, 'by name alone');
    assert.equal((await tool(api, 'update_pipeline', { id: teamId, note: 'x' }, EXTERNAL)).isError, false, 'members left out');
    assert.deepEqual(steps(), before);
    // nothing waits for Push: it may go
    assert.equal((await tool(api, 'update_pipeline', { id: teamId, members: members.filter((member) => member.name !== 'Push') }, S1)).isError, false);
    assert.deepEqual(steps().map((member) => member.name), ['Tests', 'Deploy']);
  });

  it('starts a script step early only when it waits for the lead, and never sends one back', async () => {
    const { api } = await scripted();
    const started: string[] = [];
    const sentBack: string[] = [];
    const member = (memberId: string, step: string) => ({ memberId, step });
    const run = (members: unknown[]) => ({ run: { id: 'run1', teamId: (api.teams()[0]).id, members }, member: 'lead' }) as unknown as NonNullable<ReturnType<OpenSpaceApi['teamOf']>>;
    let own = run([member('m2', 'waiting'), member('m4', 'ready'), member('m5', 'waiting')]);
    const led: OpenSpaceApi = {
      ...api, teamOf: () => own,
      startTeammate: async (_runId, memberId) => { started.push(memberId); return true; },
      teamSendBack: async (_runId, memberId) => { sentBack.push(memberId); return { ok: true }; },
    };
    for (const name of ['Tests', 'Push', 'Deploy']) assert.equal((await tool(led, 'start_pipeline_agent', { name })).isError, true, name);
    assert.deepEqual(started, []);
    own = run([member('m5', 'ready')]);
    assert.equal((await tool(led, 'start_pipeline_agent', { name: 'Deploy' })).isError, false);
    assert.deepEqual(started, ['m5']);
    assert.equal((await tool(led, 'pipeline_send_back', { name: 'Tests', note: 'again' })).text, st.teams.mcp.scriptSendBack('Tests'));
    assert.equal((await tool(led, 'pipeline_send_back', { name: 'Dev', note: 'again' })).isError, false);
    assert.deepEqual(sentBack, ['m1']);
  });

  it('answers a trigger whose script runs as started, and says in its tools that scripts are written in Atrium', async () => {
    const { api, id } = await scripted();
    const running: OpenSpaceApi = { ...api, runTrigger: async () => ({ id: 'run00001', triggerId: id, at: 1, source: 'agent', outcome: 'script' }) };
    assert.equal((await tool(running, 'run_trigger', { id })).isError, false);
    for (const name of ['create_trigger', 'update_trigger', 'create_pipeline', 'update_pipeline']) {
      assert.match(TOOLS.find((each) => each.name === name)!.description, /[Ss]cript.*in Atrium/, name);
    }
  });
});

describe('the simulator tool', () => {
  const drive = (api: OpenSpaceApi, args: Record<string, unknown>, caller: Caller = S1) => callTool(api, caller, 'simulator', args) as Promise<{ isError?: boolean; content: { type: string; text?: string; data?: string }[] }>;
  const run = (api: OpenSpaceApi, args: Record<string, unknown>) => callTool(api, S1, 'simulator_app', args) as ReturnType<typeof drive>;
  const read = (api: OpenSpaceApi, args: Record<string, unknown>) => callTool(api, S1, 'simulator_app_state', args) as ReturnType<typeof drive>;
  const withSimulator = () => {
    const { use, asked } = fakeSimulator();
    return { api: { ...fakeApi().api, simulators: { offeredTo: (id: string) => id === 's1', use, apps: fakeApps().apps, settings: fakeSettings().settings } } satisfies OpenSpaceApi, asked };
  };

  it('launches the app, tells why it does not run, and reads its log', async () => {
    const at = (apps: OpenSpaceApi['simulators']['apps']) => ({ ...fakeApi().api, simulators: { offeredTo: () => true, use: noSimulator, apps, settings: fakeSettings().settings } }) satisfies OpenSpaceApi;
    const good = fakeApps(), ran = await run(at(good.apps), { action: 'launch' });
    assert.ok(!ran.isError);
    assert.match(ran.content[0].text!, /"state": "running"/);
    assert.match((await read(at(good.apps), { action: 'log' })).content[0].text!, /info ready\n.*error no rando/);
    assert.doesNotMatch((await read(at(good.apps), { action: 'log', level: 'error' })).content[0].text!, /ready/);
    const failed = await run(at(fakeApps(true).apps), { action: 'launch' });
    assert.equal(failed.isError, true);
    assert.match(failed.content[0].text!, /Cannot find x/);
    await run(at(good.apps), { action: 'close' });
    assert.equal((await run(at(good.apps), { action: 'exec' })).isError, true);
    assert.equal((await drive(at(good.apps), { action: 'launch' })).isError, true, 'the touches’ tool runs no code');
    for (const action of ['log', 'state']) assert.equal((await run(at(good.apps), { action })).isError, true, 'what runs code does not read');
    for (const action of ['launch', 'reload', 'close']) assert.equal((await read(at(good.apps), { action })).isError, true, 'what reads runs no code');
    assert.deepEqual(good.asked, ['launch', 'stop']);
    assert.equal((await run(at(good.apps), { action: 'launch', app: 'Other' })).isError, true);
    await run(at(good.apps), { action: 'launch', app: 'randos' });
    assert.deepEqual(good.asked.slice(2), ['choose .:expo', 'launch']);
  });

  it('answers in the time a client waits, and lets the build go on', async (context) => {
    const { api } = withSimulator(), { apps } = fakeApps(), building = { ...apps.states().s1, phase: 'launching', step: 'compile' } as SimulatorApp;
    let end = () => {};
    const ended = new Promise<void>((resolve) => { end = resolve; });
    const long = { ...api, simulators: { ...api.simulators, apps: { ...apps, look: () => building, states: () => ({ s1: building }), launch: () => new Promise<SimulatorApp>(() => {}), ended: () => ended } } } satisfies OpenSpaceApi;
    context.mock.timers.enable({ apis: ['setTimeout'] });
    const launch = run(long, { action: 'launch' }), waited = read(long, { action: 'wait' });
    context.mock.timers.tick(50_000);
    for (const told of await Promise.all([launch, waited])) {
      assert.ok(!told.isError);
      assert.equal(told.content[0].text, st.simulator.stillBuilding);
    }
    const over = read(long, { action: 'wait' });
    end();
    assert.match((await over).content[0].text!, /"state": "launching"/);
  });

  it('leaves what changed on the screen to the answer that is still awaited', async (context) => {
    const { api } = withSimulator(), { apps } = fakeApps(), running = { ...apps.states().s1, phase: 'running' } as SimulatorApp;
    let end = () => {}, settled = 0;
    const ended = new Promise<void>((resolve) => { end = resolve; });
    const use = { ...api.simulators.use, settle: async () => { settled += 1; return settled === 1 ? 'screen: Welcome' : 'screen: nothing changed'; } };
    const long = { ...api, simulators: { ...api.simulators, use, apps: { ...apps, look: () => running, states: () => ({ s1: running }), launch: () => ended.then(() => running), ended: () => ended } } } satisfies OpenSpaceApi;
    context.mock.timers.enable({ apis: ['setTimeout'] });
    const late = [run(long, { action: 'launch' }), read(long, { action: 'wait' }), read(long, { action: 'wait' })];
    context.mock.timers.tick(50_000);
    for (const told of await Promise.all(late)) assert.equal(told.content[0].text, st.simulator.stillBuilding);
    const awaited = read(long, { action: 'wait' });
    end();
    assert.match((await awaited).content[0].text!, /screen: Welcome$/);
    assert.equal(settled, 1);
  });

  it('says what is on the screen once the app runs, as data, and nothing of it when it does not', async () => {
    const at = (apps: OpenSpaceApi['simulators']['apps']) => ({ ...withSimulator().api, simulators: { ...withSimulator().api.simulators, apps } }) satisfies OpenSpaceApi;
    for (const action of ['launch', 'reload']) {
      const told = (await run(at(fakeApps().apps), { action })).content[0].text!;
      assert.match(told, /"running".*screen: stable$/s);
      assert.ok(told.endsWith(`${st.simulator.screenIsData}\nscreen: stable`), action);
    }
    assert.doesNotMatch((await run(at(fakeApps(true).apps), { action: 'launch' })).content[0].text!, /screen/);
  });

  it('does not pass an app it did not launch off as closed', async () => {
    const { api } = withSimulator(), { apps } = fakeApps(), idle = apps.states().s1;
    const told = async (phase: SimulatorApp['phase']) => (await read({ ...api, simulators: { ...api.simulators, apps: { ...apps, states: () => ({ s1: { ...idle, phase } }) } } }, { action: 'state' })).content[0].text!;
    for (const phase of ['idle', 'stopped'] as const) assert.ok((await told(phase)).includes(st.simulator.onlyLaunchedHere), phase);
    assert.ok(!(await told('running')).includes(st.simulator.onlyLaunchedHere));
  });

  it('says how far a launch is, and makes up no time left', async () => {
    const { api } = withSimulator(), { apps } = fakeApps(), idle = apps.states().s1;
    const at = (more: Partial<SimulatorApp>) => ({ ...api, simulators: { ...api.simulators, apps: { ...apps, states: () => ({ s1: { ...idle, phase: 'launching', step: 'compile', since: Date.now() - 60_000, ...more } as SimulatorApp }) } } }) satisfies OpenSpaceApi;
    const told = async (more: Partial<SimulatorApp>) => JSON.parse((await read(at(more), { action: 'state' })).content[0].text!) as Record<string, unknown>;
    const known = await told({ built: 12, usual: { ms: 90_000, built: 40, whole: false } });
    assert.deepEqual([known.elapsedSeconds, known.filesCompiled, known.usuallySeconds, known.aboutSecondsLeft], [60, 12, 90, 30]);
    const first = await told({ usual: null });
    assert.deepEqual([first.elapsedSeconds, first.usuallySeconds, first.aboutSecondsLeft], [60, undefined, undefined]);
  });

  it('sets the device for a test, all at once, and nothing when one value is wrong', async () => {
    const { api } = withSimulator(), { settings, set } = fakeSettings();
    const at = { ...api, simulators: { ...api.simulators, settings } } satisfies OpenSpaceApi;
    const tune = (args: Record<string, unknown>, on: OpenSpaceApi = at) => callTool(on, S1, 'simulator_settings', args) as ReturnType<typeof drive>;
    assert.equal((await tune({})).isError, true, 'no simulator is on');
    await drive(at, { action: 'start' });
    assert.match((await tune({})).content[0].text!, /"textSize": "large"/);
    await tune({ appearance: 'dark', textSize: 'accessibility-large', place: '45.18, 5.72', permissions: { photos: 'denied' }, url: 'randos://1', notification: { title: 'a', body: 'b' } });
    assert.deepEqual(set.map((each) => each.kind), ['appearance', 'textSize', 'place', 'permission', 'open', 'notify']);
    set.length = 0;
    for (const wrong of [{ appearance: 'dark', textSize: 'huge' }, { place: 'Grenoble' }, { permissions: { camera: 'granted' } }, { url: 'file:///etc/passwd' }, { url: '--help' }, { erase: true }, { permissions: 'photos' }, { notification: 'salut' }, { appearance: 'dark', notification: {} }]) assert.equal((await tune(wrong)).isError, true, JSON.stringify(wrong));
    const planning = { ...at, sessions: () => [{ id: 's1', permissionMode: 'plan' }] as unknown as SessionInfo[] };
    assert.equal((await tune({ appearance: 'dark' }, planning)).isError, true);
    assert.ok(!(await tune({}, planning)).isError);
    assert.deepEqual(set, []);
    const refusing = { ...at, simulators: { ...at.simulators, settings: { ...settings, act: async (id: string, action: SimulatorSettingsAction) => { if (action.kind === 'notify') throw new Error('Source is not authorized.'); return settings.act(id, action); } } } } satisfies OpenSpaceApi;
    const half = await tune({ appearance: 'dark', notification: { title: 'a' } }, refusing);
    assert.equal(half.isError, true);
    assert.ok(half.content[0].text!.includes('appearance') && half.content[0].text!.includes(st.simulator.pushRefused), 'told what was done, and why the rest was not');
  });

  it('is given to the sessions with an iOS app only', async () => {
    assert.ok(!toolsFor(S1).some((each) => each.name.startsWith('simulator')));
    const given = toolsFor(S1, [], false, [], true).filter((each) => each.name.startsWith('simulator'));
    assert.deepEqual(given.map((each) => each.name), ['simulator', 'simulator_app', 'simulator_app_state', 'simulator_settings']);
    assert.equal((given[2].annotations as { readOnlyHint: boolean }).readOnlyHint, true);
    for (const each of given.filter(({ name }) => name !== 'simulator_app_state')) assert.equal((each.annotations as { openWorldHint: boolean }).openWorldHint, true, `${each.name} may reach the web`);
    for (const caller of [EXTERNAL, BOT]) assert.ok(!toolsFor(caller, [], false, [], true).some((each) => each.name.startsWith('simulator')));
    const { api } = withSimulator();
    assert.equal((await drive(api, { action: 'devices' }, EXTERNAL)).isError, true);
    assert.equal((await drive({ ...api, simulators: { ...api.simulators, offeredTo: () => false } }, { action: 'devices' })).isError, true);
  });

  it('says which system image a device lacks', async () => {
    const { api } = withSimulator(), image = 'system-images;android-37.1;google_apis_playstore_ps16k;arm64-v8a';
    const devices = async () => [{ udid: 'avd:Pixel_7', name: 'Pixel 7', version: 'Android 17', platform: 'android' as const, family: 'iphone' as const, broken: image, booted: false, sessionId: null, last: false }];
    const told = await drive({ ...api, simulators: { ...api.simulators, use: { ...api.simulators.use, devices } } }, { action: 'devices' });
    assert.ok(told.content[0].text!.includes(image));
  });

  it('starts the last device used by default, never another session’s', async () => {
    const { api, asked } = withSimulator();
    assert.equal((await drive(api, { action: 'touch', x: 1, y: 1 })).isError, true, 'none is live');
    assert.match((await drive(api, { action: 'start', device: 'U2' })).content[0].text!, /iPhone 17/);
    assert.equal((await drive(api, { action: 'start', device: 'Pixel' })).isError, true);
    assert.deepEqual(asked, []);
    assert.match((await drive(api, { action: 'start' })).content[0].text!, /"udid": "U1"/);
    assert.deepEqual(asked, [['start', 's1', 'U1']]);
  });

  it('only looks in plan mode', async () => {
    const { api, asked } = withSimulator();
    const planning = { ...api, sessions: () => [{ id: 's1', permissionMode: 'plan' }] as unknown as SessionInfo[] };
    await drive(api, { action: 'start' });
    asked.length = 0;
    for (const args of [{ action: 'start' }, { action: 'stop' }, { action: 'touch', x: 1, y: 1 }, { action: 'type', text: 'a' }, { action: 'home' }]) assert.equal((await drive(planning, args)).isError, true, args.action);
    for (const action of ['devices', 'screenshot', 'elements', 'wait']) assert.ok(!(await drive(planning, { action })).isError, action);
    for (const action of ['launch', 'reload', 'close']) assert.equal((await run(planning, { action })).isError, true, action);
    for (const action of ['log', 'state']) assert.ok(!(await read(planning, { action })).isError, action);
    assert.deepEqual(asked, []);
  });

  it('works on the device it names among its own, and puts another one beside', async () => {
    const { api, asked } = withSimulator();
    assert.equal((await drive(api, { action: 'start', beside: true })).content[0].text, st.simulator.noPlace, 'none to put it beside');
    await drive(api, { action: 'start' });
    asked.length = 0;
    await drive(api, { action: 'start', device: 'U1', beside: true });
    assert.deepEqual(asked, [['startBeside', 's1', 'U1']]);
    asked.length = 0;
    assert.equal((await drive(api, { action: 'start', device: 'iPhone 18 Pro 2', beside: true })).content[0].text, st.simulator.noDevice);
    asked.length = 0;
    await drive(api, { action: 'touch', ref: '@e2', device: 'iphone 18 pro' });
    assert.deepEqual(asked, [['touchElement', 's1', '@e2', false]]);
    asked.length = 0;
    assert.equal((await drive(api, { action: 'touch', ref: '@e2', device: 'iPhone 17' })).content[0].text, st.simulator.notYours, 'another session’s');
    assert.deepEqual(asked, []);
  });

  it('touches an element by its name, long when held, and says when it is gone', async () => {
    const { api, asked } = withSimulator();
    await drive(api, { action: 'start' });
    asked.length = 0;
    assert.match((await drive(api, { action: 'elements' })).content[0].text!, /@e2 Button/);
    assert.equal((await drive(api, { action: 'touch', ref: '@e2' })).content[0].text, 'touched');
    await drive(api, { action: 'touch', ref: '@e2', ms: 800 });
    assert.deepEqual(asked, [['touchElement', 's1', '@e2', false], ['touchElement', 's1', '@e2', true]]);
    assert.equal((await drive(api, { action: 'touch', ref: '@e9' })).content[0].text, st.simulator.elementGone);
    asked.length = 0;
    for (const ref of ['e2', '@e2; ls', '', 3]) assert.equal((await drive(api, { action: 'touch', ref })).isError, true, String(ref));
    assert.deepEqual(asked, []);
  });

  it('takes its touches in the pixels of the picture it gives, inside it only', async () => {
    const { api, asked } = withSimulator();
    await drive(api, { action: 'start' });
    asked.length = 0;
    assert.deepEqual((await drive(api, { action: 'screenshot' })).content.map((each) => each.type), ['image', 'text']);
    await drive(api, { action: 'touch', x: 230, y: 250, ms: 60_000 });
    await drive(api, { action: 'swipe', x: 230, y: 750, toX: 230, toY: 250 });
    assert.deepEqual(asked, [['touch', 's1', 0.5, 0.25, 5000], ['swipe', 's1', { x: 0.5, y: 0.75 }, { x: 0.5, y: 0.25 }, undefined]]);
    for (const args of [{ action: 'touch', x: 461, y: 2 }, { action: 'touch', x: 3 }, { action: 'swipe', x: 1, y: 1 }, { action: 'type' }, { action: 'boot' }]) assert.equal((await drive(api, args)).isError, true, JSON.stringify(args));
  });
});

describe('what the tools that change something answer', () => {
  const answer = async (api: OpenSpaceApi, name: string, args: Record<string, unknown>, caller: Caller = S1) => {
    const { result } = await call(api, 'tools/call', { name, arguments: args }, caller);
    const content = result!.content as { text: string }[];
    assert.equal(result?.isError, undefined, content[0].text);
    assert.equal(content.length, 1);
    assert.doesNotMatch(content[0].text, /secret-token|\n/, 'no token, no indentation');
    return JSON.parse(content[0].text) as Record<string, unknown>;
  };
  const nightly = { name: 'Nightly', prompt: 'Check the house.', kind: 'cron', cron: '0 8 * * *', cwd: '/work/app' };
  const id = 'abcdef1234';
  /** what update_trigger answers when only these changed */
  const changes = (changed: object) => ({ id, name: 'Nightly', changed });

  it('says of a new trigger what differs from the default, with its folder and mode', async () => {
    const { api } = fakeApi();
    assert.deepEqual(await answer(api, 'create_trigger', nightly), { id, name: 'Nightly', changed: { cwd: '/work/app', permissionMode: 'auto', name: 'Nightly', prompt: 'Check the house.', cron: '0 8 * * *' } });
  });

  it('shows the mode lowered to the session\'s own at creation', async () => {
    const { api } = fakeApi();
    (api.sessions() as SessionInfo[]).push({ id: 's1', name: 'Ines', cwd: '/work/app', state: 'work', permissions: [], permissionMode: 'manual' } as unknown as SessionInfo);
    const made = await answer(api, 'create_trigger', { ...nightly, permissionMode: 'auto' });
    assert.equal((made.changed as { permissionMode: string }).permissionMode, 'manual');
  });

  it('says of a changed trigger the fields that changed, turned on or off included', async () => {
    const { api } = fakeApi();
    await tool(api, 'create_trigger', nightly);
    const off = await answer(api, 'update_trigger', { id, enabled: false });
    assert.deepEqual(off, changes({ enabled: false }));
    assert.ok(JSON.stringify(off).length < 400, 'under 100 tokens');
    assert.deepEqual(await answer(api, 'update_trigger', { id, restrict: { mcpServers: ['slack'] } }), changes({ restrict: { plugins: [], mcpServers: ['slack'], claudeMd: [], skills: [], autoMemoryOff: false } }));
    assert.deepEqual(await answer(api, 'update_trigger', { id, messengers: ['@work_team_bot'] }), changes({ messengers: ['Work'] }), 'the bots by name');
    assert.deepEqual(await answer(api, 'update_trigger', { id, enabled: false, prompt: 'Check the house.' }), changes({}));
  });

  it('says a long value by its length, and a refused change is refused as before', async () => {
    const { api } = fakeApi();
    await tool(api, 'create_trigger', nightly);
    assert.deepEqual(await answer(api, 'update_trigger', { id, prompt: 'x'.repeat(5000) }), changes({ prompt: '(5,000 characters)' }));
    assert.deepEqual(await tool(api, 'update_trigger', { id, allowedTools: ['Edit'] }), { text: st.triggers.mcp.rulesFromPage, isError: true });
  });

  it('keeps the external program on the whole trigger, indented', async () => {
    const { api, triggers } = fakeApi();
    // a key set to undefined is left out of the JSON
    const whole = () => JSON.stringify({ ...triggers[0], token: undefined, lastRuns: [] }, null, 2);
    assert.equal((await tool(api, 'create_trigger', nightly, EXTERNAL)).text, whole());
    assert.equal((await tool(api, 'update_trigger', { id, enabled: false }, EXTERNAL)).text, whole());
  });

  const pipelines = () => {
    const teams: Team[] = [];
    const api: OpenSpaceApi = {
      ...fakeApi().api,
      teams: () => teams,
      saveTeam: async (teamId, raw) => {
        const parsed = parseTeamInput(raw);
        if ('error' in parsed) return parsed;
        const team = { ...parsed.input, id: teamId ?? 'abcdefgh12', createdAt: 1 };
        teams.splice(0, teams.length, team);
        return { team };
      },
    };
    return api;
  };
  const release = { name: 'Release', cwd: '/work/app', lead: { name: 'Nora' }, members: [{ name: 'Dev', prompt: 'Build it.' }, { name: 'QA', prompt: 'Test it.', after: ['Dev'] }] };
  const team = 'abcdefgh12';

  it('says of a new pipeline its folder, mode and agents', async () => {
    assert.deepEqual(await answer(pipelines(), 'create_pipeline', release), { id: team, name: 'Release', cwd: '/work/app', permissionMode: 'auto', agents: ['Dev', 'QA'] });
  });

  it('says of a changed pipeline what changed, and of its agents who and which fields', async () => {
    const api = pipelines();
    await tool(api, 'create_pipeline', release);
    assert.deepEqual(await answer(api, 'update_pipeline', { id: team, note: 'back, QA' }), { id: team, name: 'Release', changed: { note: 'back, QA' } });
    assert.deepEqual(await answer(api, 'update_pipeline', { id: team, name: 'Release', members: release.members }), { id: team, name: 'Release', changed: {} });
    // Dev given back without its prompt, QA left out, Docs new
    assert.deepEqual((await answer(api, 'update_pipeline', { id: team, members: [{ name: 'dev' }, { name: 'Docs', after: ['dev'] }] })).changed,
      { members: { added: ['Docs'], removed: ['QA'], changed: { dev: ['name', 'prompt'] } } });
    assert.deepEqual((await answer(api, 'update_pipeline', { id: team, lead: { name: 'Nora', prompt: 'y'.repeat(300) } })).changed, { lead: '(350 characters)' });
  });

  it('keeps the external program on the whole pipeline, indented', async () => {
    const api = pipelines();
    for (const [name, args] of [['create_pipeline', release], ['update_pipeline', { id: team, note: 'n' }]] as const) {
      const { text } = await tool(api, name, args, EXTERNAL);
      assert.equal(text, JSON.stringify(JSON.parse(text), null, 2));
      assert.deepEqual(Object.keys(JSON.parse(text)), ['id', 'name', 'note', 'cwd', 'permissionMode', 'account', 'spawned', 'lead', 'members', 'lastRun']);
    }
  });
});

describe('the places, over MCP', () => {
  const OPENED: Caller = { session: 'mine' };
  const FROM_RUNS = ['run1', 'agent1', 'child'] as const;
  /** a session the user opened, a trigger's run, a pipeline's agent and a session a run started */
  const callers = () => {
    const made = fakeApi();
    const sessions = [
      { id: 'mine', name: 'Max', cwd: '/work/app', state: 'work', permissions: [], permissionMode: 'auto' },
      { id: 'run1', name: 'Run', cwd: '/work/app', state: 'work', permissions: [], trigger: { id: 'abcdef1234', name: 'Night' } },
      { id: 'agent1', name: 'Zoé', cwd: '/work/app', state: 'work', permissions: [], team: { runId: 'teamrun1', teamId: 't1', name: 'P', member: 'm1' } },
      { id: 'child', name: 'Kid', cwd: '/work/app', state: 'work', permissions: [], fromRun: true },
    ] as unknown as SessionInfo[];
    return { ...made, api: { ...made.api, sessions: () => sessions } as OpenSpaceApi };
  };
  const settings = async (api: OpenSpaceApi, caller: Caller, changes: Record<string, unknown>) => tool(api, 'update_settings', { settings: changes }, caller);

  it('refuses a run\'s new session once the shared places are taken, not one of a session the user opened', async () => {
    const { api, places, sessions } = callers();
    places.free = false;
    for (const id of FROM_RUNS) {
      const refused = await tool(api, 'create_session', { prompt: 'Go', cwd: '/work/app' }, { session: id });
      assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.noPlaceForRun(2)], id);
    }
    assert.equal(sessions.length, 0);
    for (const caller of [OPENED, EXTERNAL]) assert.equal((await tool(api, 'create_session', { prompt: 'Go', cwd: '/work/app' }, caller)).isError, false);
    places.free = true;
    assert.equal((await tool(api, 'create_session', { prompt: 'Go', cwd: '/work/app' }, { session: 'run1' })).isError, false);
    assert.equal(sessions.length, 3);
  });

  it('reads the places with the settings', async () => {
    const { api } = callers();
    assert.deepEqual(JSON.parse((await tool(api, 'get_settings', {}, { session: 'agent1' })).text).places, { max: 12, forRuns: 10, live: 4, setBy: 'settings' });
  });

  it('lets a session the user opened and the external program change maxLive, within 3 to 40, and answers the new places', async () => {
    const { api, preferences } = callers();
    for (const [caller, maxLive] of [[OPENED, 3], [EXTERNAL, 40]] as const) {
      const changed = await settings(api, caller, { maxLive });
      assert.equal(changed.isError, false, changed.text);
      assert.deepEqual(JSON.parse(changed.text), { maxLive, places: { max: maxLive, forRuns: maxLive - 2, live: 4, setBy: 'settings' } });
    }
    for (const maxLive of [2, 41, 0, 12.5, '20', null]) {
      const refused = await settings(api, OPENED, { maxLive, timestamps: true });
      assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.maxLiveBounds(3, 40)], String(maxLive));
    }
    assert.deepEqual([preferences().maxLive, preferences().timestamps], [40, DEFAULT_PREFERENCES.timestamps]);
  });

  it('refuses maxLive from a run, a pipeline and what they started, unchanged', async () => {
    const { api, preferences } = callers();
    for (const id of FROM_RUNS) {
      const refused = await settings(api, { session: id }, { maxLive: 20 });
      assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.placesFromUser], id);
    }
    assert.equal(preferences().maxLive, undefined);
  });

  it('refuses maxLive when OFFICE_MAX_LIVE decides', async () => {
    const { api, preferences, places } = callers();
    places.locked = true;
    const refused = await settings(api, EXTERNAL, { maxLive: 20 });
    assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.maxLiveLocked]);
    assert.equal(preferences().maxLive, undefined);
  });

  const hook = { name: 'Calls', prompt: 'Go', kind: 'webhook', cwd: '/work/app' };
  const listed = async (api: OpenSpaceApi) => JSON.parse((await tool(api, 'list_triggers', {}, OPENED)).text)[0];

  it('shows how many runs a webhook trigger works at once, 3 when not chosen', async () => {
    const { api } = callers();
    await tool(api, 'create_trigger', hook, OPENED);
    assert.equal((await listed(api)).atOnce, 3);
    assert.equal(JSON.parse((await tool(api, 'list_triggers', { ids: ['abcdef1234'] }, OPENED)).text)[0].atOnce, 3);
    await tool(api, 'update_trigger', { id: 'abcdef1234', kind: 'cron', cron: '0 8 * * *' }, OPENED);
    assert.equal((await listed(api)).atOnce, undefined);
  });

  it('lets a session the user opened and the external program set atOnce, within 1 to 20', async () => {
    const { api } = callers();
    assert.equal((await tool(api, 'create_trigger', { ...hook, atOnce: 1 }, OPENED)).isError, false);
    assert.equal((await tool(api, 'update_trigger', { id: 'abcdef1234', atOnce: 20 }, EXTERNAL)).isError, false);
    for (const atOnce of [0, 21, 2.5, '4']) {
      const refused = await tool(api, 'update_trigger', { id: 'abcdef1234', atOnce }, OPENED);
      assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.atOnceBounds(20)], String(atOnce));
    }
    assert.equal((await listed(api)).atOnce, 20);
  });

  it('refuses atOnce on a trigger that is no webhook', async () => {
    const { api } = callers();
    const refused = await tool(api, 'create_trigger', { ...hook, kind: 'cron', cron: '0 8 * * *', atOnce: 2 }, OPENED);
    assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.atOnceWebhookOnly]);
    assert.equal(api.triggers().length, 0);
  });

  it('refuses atOnce from a run, a pipeline and what they started, unchanged', async () => {
    const { api } = callers();
    await tool(api, 'create_trigger', hook, OPENED);
    for (const id of FROM_RUNS) {
      const refused = await tool(api, 'update_trigger', { id: 'abcdef1234', atOnce: 9 }, { session: id });
      assert.deepEqual([refused.isError, refused.text], [true, st.triggers.mcp.placesFromUser], id);
    }
    assert.equal((await listed(api)).atOnce, 3);
  });
});
