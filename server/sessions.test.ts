import type { AgentTurn } from '../shared/agent-usage.ts';
import type { AsideRunner } from './aside.ts';
import assert from 'node:assert/strict';
import { agentsAtLimit } from '../shared/providers.ts';
import { execFileSync } from 'node:child_process';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it, mock } from 'node:test';
import type { LoggedEvent, AccountsBrowser, GitPending, PullRequestLink, ServerMessage, SessionInfo, WorkerCli } from '../shared/protocol.ts';
import type { CatalogProbe, ElicitationAnswer, LaunchOptions, PermissionAnswer, ProcessFactory, ProcessHandle, ProcessHandlers } from './claude-process.ts';
import type { Config } from './config.ts';
import type { SavedTag } from '../shared/tags.ts';
import { asJson } from './json.ts';
import { projectFolder } from './conversations.ts';
import { ATTACHMENT_NAME } from './attachments.ts';
import { saveUpload } from './uploads.ts';
import { SecretStore } from './secrets.ts';
import { st } from './i18n/index.ts';
import { SessionManager, type SessionManagerDeps } from './sessions.ts';
import { Seats } from './seats.ts';
import { sharedPlaces } from '../shared/places.ts';
import { visibleEvents } from '../shared/cuts.ts';
import { TRACKED_TOTAL_LIMIT } from './checkpoints.ts';
import type { AcpLaunch } from './workers/acp-session.ts';
import { browserMcpConfig } from './browser.ts';
import { computerMcpConfig } from './computer-mcp.ts';
import { costOf, isDeepSeekPeak, NO_TOKENS } from '../shared/usage.ts';
import { countsAtEnd, parseAccountApi, type AccountApi } from '../shared/api-accounts.ts';
import { Accounts } from './accounts.ts';

/** A scripted stand-in for the claude process: the tests feed it captured lines and watch what the session writes back. */
class FakeProcess implements ProcessHandle {
  alive = true;
  sent: string[] = [];
  sentImages: number[] = [];
  answers: { requestId: string; answer: PermissionAnswer }[] = [];
  elicitations: { requestId: string; answer: ElicitationAnswer }[] = [];
  interrupts = 0;
  remoteCalls: boolean[] = [];
  remoteTitles: string[] = [];
  static title = '';
  titleRequests: Record<string, unknown>[] = [];
  controls: Record<string, unknown>[] = [];
  /** the get_usage answer: none by default, so the header keeps rate_limit_event's windows */
  usage: Record<string, unknown> = {};
  /** the control subtypes Claude Code refuses, as it does ultracode when dynamic workflows are off */
  refused = new Set<string>();
  stopCalls: number[] = [];
  launch: LaunchOptions;
  handlers: ProcessHandlers;

  constructor(launch: LaunchOptions, handlers: ProcessHandlers) {
    this.launch = launch;
    this.handlers = handlers;
  }

  send(text: string, images: readonly unknown[] = []) { this.sent.push(text); this.sentImages.push(images.length); return true; }
  answerPermission(requestId: string, answer: PermissionAnswer) { this.answers.push({ requestId, answer }); }
  answerElicitation(requestId: string, answer: ElicitationAnswer) { this.elicitations.push({ requestId, answer }); }
  refuseControl() { /* not needed by these tests */ }
  interrupt() { this.interrupts++; }
  /** answers the control requests like Claude Code would (Remote Control, the MCP servers) */
  control(request: Record<string, unknown>) {
    if (request.subtype === 'generate_session_title') { this.titleRequests.push(request); return Promise.resolve({ title: FakeProcess.title }); }
    this.controls.push(request);
    if (this.refused.has(String(request.subtype))) return Promise.reject(new Error('refused'));
    if (request.subtype === 'remote_control') { this.remoteCalls.push(request.enabled === true); if (request.name) this.remoteTitles.push(String(request.name)); }
    if (request.subtype === 'remote_control') return Promise.resolve(request.enabled ? { session_url: 'https://claude.ai/code/session_test', bridge_session_id: 'cse_test' } : {});
    if (request.subtype === 'mcp_status') return Promise.resolve({ mcpServers: [{ name: 'docs', status: 'connected', config: { type: 'stdio' }, source: 'project', tools: [{ name: 'search' }] }] });
    if (request.subtype === 'get_usage') return Promise.resolve(this.usage);
    if (request.subtype === 'mcp_authenticate') return Promise.resolve({ authUrl: 'https://auth.example.com/sign-in', requiresUserAction: true, callbackExpected: true });
    return Promise.resolve({});
  }
  stop(graceMs: number) {
    this.stopCalls.push(graceMs);
    this.exit(0, null, '');
    return Promise.resolve();
  }

  /** Feeds lines of a captured stream-json file, like the real process would print them. */
  feed(fixture: string, from = 0, to?: number) {
    const lines = fixtureLines(fixture).slice(from, to);
    for (const line of lines) this.handlers.onMessage(asJson(JSON.parse(line)));
  }

  exit(code: number | null, signal: NodeJS.Signals | null, stderr: string) {
    if (!this.alive) return;
    this.alive = false;
    this.handlers.onExit({ code, signal, stderr });
  }
}

const fixtureLines = (fixture: string) => readFileSync(new URL(`./fixtures/${fixture}.jsonl`, import.meta.url), 'utf8').split('\n').filter(Boolean);

let base: string;
let root: string;
let counter = 0;

before(() => {
  base = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'office-sessions-')));
  root = path.join(base, 'root');
  mkdirSync(path.join(root, 'project-a'), { recursive: true });
  mkdirSync(path.join(root, 'project-b'));
});
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

function setup(overrides: Partial<Config> = {}, dataDir = path.join(base, `data-${++counter}`), now?: () => number, home?: string, probeCatalog?: CatalogProbe, deps: Partial<SessionManagerDeps> = {}) {
  const processes: FakeProcess[] = [];
  const messages: ServerMessage[] = [];
  const spawnProcess: ProcessFactory = (launch, handlers) => {
    const fake = new FakeProcess(launch, handlers);
    processes.push(fake);
    return fake;
  };
  const config: Config = { port: 0, hooksPort: 0, modsPort: 0, roots: [root], rootsLocked: false, dataDir, maxLive: 8, seatWaitMs: 60_000, idleMs: 60_000, passthrough: [], ...overrides };
  const attention: [string, string][] = [];
  const manager = new SessionManager({ config, spawnProcess, broadcast: (message) => messages.push(message), log: () => {}, now, home, probeCatalog, graceMs: 40, runShell: (command, cwd, signal) => new Promise((resolve) => {
    const stdout = `ran ${command} in ${path.basename(cwd)}`;
    const result = { code: command.startsWith('false') ? 1 : 0, stdout, stderr: '', output: stdout, ms: 5, timedOut: false, stopped: false };
    // "wait": runs until it is stopped
    if (command === 'wait') signal?.addEventListener('abort', () => resolve({ ...result, code: null, stopped: true }));
    else resolve(result);
  }), onAttention: (kind, session) => attention.push([kind, session.id]), ...deps });
  const states = (id: string) => messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && m.ev.k === 'state' ? [m.ev.state] : []));
  const find = (id: string): SessionInfo => {
    const session = manager.list().find((s) => s.id === id);
    assert.ok(session, `session ${id} not found`);
    return session;
  };
  return { manager, config, processes, messages, states, find, dataDir, attention };
}

const projectA = () => path.join(root, 'project-a');

async function until(condition: () => boolean, ms = 3000) {
  const deadline = Date.now() + ms;
  while (!condition()) {
    if (Date.now() > deadline) throw new Error('condition not met in time');
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}

describe('side questions (/btw)', () => {
  it('asks a reply with the exchange so far, and starts over after a new question', async () => {
    const asked: string[] = [];
    const askAside: AsideRunner = (request, handlers) => { asked.push(request.question); handlers.onEnd({ ok: true, text: `answer ${asked.length}` }); return { stop: () => {} }; };
    const { manager, messages } = setup({}, undefined, undefined, undefined, undefined, { askAside });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    manager.aside(id, 'ça va ?');
    manager.aside(id, 'vas-y', true);
    assert.match(asked[1], /ça va \?[\s\S]*answer 1[\s\S]*vas-y$/);
    manager.aside(id, 'et après ?', true);
    assert.match(asked[2], /ça va \?[\s\S]*answer 1[\s\S]*vas-y[\s\S]*answer 2[\s\S]*et après \?$/);
    const last = messages.findLast((m) => m.t === 'aside');
    assert.deepEqual(last?.t === 'aside' && last.aside?.earlier?.map((exchange) => exchange.question), ['ça va ?', 'vas-y']);
    manager.aside(id, 'autre chose');
    assert.equal(asked[3], 'autre chose');
  });
});

describe('a trigger\'s caps', () => {
  it('stops and closes a run once it has spent its cost cap, and says why', async () => {
    const { manager, processes, find, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() }, { trigger: { id: 'abcdef1234', name: 'Nightly' }, caps: { cost: 1, minutes: 0 } });
    manager.send(id, 'go');
    const usage = { input_tokens: 100_000, output_tokens: 10_000 };
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'msg_1', model: 'claude-opus-5-5', usage, content: [{ type: 'text', text: 'Working' }] } });
    assert.equal(processes[0].alive, true, 'under the cap: it goes on');
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'msg_2', model: 'claude-opus-5-5', usage: { input_tokens: 0, output_tokens: 50_000 }, content: [{ type: 'text', text: 'More' }] } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(processes[0].alive, false);
    assert.equal(find(id).state, 'closed');
    assert.ok(messages.some((m) => m.t === 'ev' && m.sessionId === id && /1 \$|\$1 /.test(JSON.stringify(m.ev))), 'the thread says it hit its cap');
    await manager.shutdown();
  });
});

describe('how a trigger\'s run ended', () => {
  const RUN = { trigger: { id: 'abcdef1234', name: 'Nightly' } };

  it('succeeded once it called finish_run, unfinished without it, and nothing for a session of the user', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const finished = await manager.create({ cwd: projectA() }, RUN);
    manager.send(finished.id, 'go');
    manager.finishAfterTurn(finished.id);
    processes[0].feed('simple-turn');
    assert.equal(find(finished.id).runEnd, 'succeeded');
    const left = await manager.create({ cwd: projectA() }, RUN);
    manager.send(left.id, 'go');
    processes[1].feed('simple-turn');
    assert.equal(find(left.id).runEnd, 'unfinished');
    manager.send(left.id, 'and now finish');
    assert.equal(find(left.id).runEnd, undefined, 'at work again: not ended');
    const plain = await manager.create({ cwd: projectA() });
    manager.send(plain.id, 'go');
    processes[2].feed('simple-turn');
    assert.equal(find(plain.id).runEnd, undefined);
    await manager.shutdown();
  });

  it('closes a run left alone for an hour, but not while its command is still at work', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const { manager, processes, find } = setup();
      await manager.init();
      const { id } = await manager.create({ cwd: projectA() }, RUN);
      manager.send(id, 'go');
      const background = (...tasks: Record<string, unknown>[]) => processes[0].handlers.onMessage({ type: 'system', subtype: 'background_tasks_changed', tasks });
      const hour = async () => { mock.timers.tick(60 * 60_000); await new Promise((resolve) => setImmediate(resolve)); };
      background({ task_id: 'b1', task_type: 'local_bash', description: 'Collect' });
      processes[0].feed('simple-turn');
      await hour();
      await hour();
      assert.equal(find(id).state, 'wait', 'its command still runs');
      background();
      await hour();
      mock.timers.tick(5_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.equal(find(id).state, 'closed');
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('takes finish_run for the turn it was called in only: a turn after it is unfinished, and stays open', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() }, RUN);
    manager.send(id, 'go');
    manager.finishAfterTurn(id);
    processes[0].feed('simple-turn');
    assert.equal(find(id).runEnd, 'succeeded');
    manager.send(id, 'a delegate reported back');
    processes[0].feed('simple-turn');
    assert.equal(find(id).runEnd, 'unfinished', 'it did not say it is done again');
    await new Promise((resolve) => setTimeout(resolve, 5_200));
    assert.equal(find(id).state, 'wait', 'not closed 5 s later');
    await manager.shutdown();
  });

  it('keeps a run open past the hour while it watches a pull request, and closes it once none is watched', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const { manager, processes, find } = setup();
      await manager.init();
      const { id } = await manager.create({ cwd: projectA() }, RUN);
      manager.send(id, 'go');
      const link: PullRequestLink = { forge: 'github', host: 'github.com', repo: 'acme/app', number: 12, url: 'https://github.com/acme/app/pull/12', title: 'Fix', state: 'open', checks: 'pending', review: 'none', watched: true, checkedAt: 1 };
      manager.setPullRequests(id, [link]);
      processes[0].feed('simple-turn');
      const hour = async () => { mock.timers.tick(60 * 60_000); await new Promise((resolve) => setImmediate(resolve)); };
      await hour();
      await hour();
      assert.equal(find(id).state, 'wait', 'it waits for its checks or a review');
      manager.setPullRequests(id, [{ ...link, state: 'merged', watched: false }]);
      await hour();
      await new Promise((resolve) => setImmediate(resolve));
      assert.equal(find(id).state, 'closed');
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('errored when Claude Code ends the turn on an error or its process dies', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() }, RUN);
    manager.send(id, 'go');
    processes[0].handlers.onMessage({ type: 'result', subtype: 'error_during_execution', is_error: true, result: 'API Error: 500', duration_ms: 5 });
    assert.equal(find(id).runEnd, 'errored');
    const crashed = await manager.create({ cwd: projectA() }, RUN);
    manager.send(crashed.id, 'go');
    processes[1].exit(1, null, 'boom');
    assert.equal(find(crashed.id).state, 'error');
    assert.equal(find(crashed.id).runEnd, 'errored');
    await manager.shutdown();
  });

  it('cut by the usage limit, and by its cap', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' }, RUN);
    processes[0].feed('rate-limit-hit');
    assert.ok(find(id).pausedUntil);
    assert.equal(find(id).runEnd, 'limited');
    const capped = await manager.create({ cwd: projectA() }, { ...RUN, caps: { cost: 1, minutes: 0 } });
    manager.send(capped.id, 'go');
    processes[1].handlers.onMessage({ type: 'assistant', message: { id: 'msg_1', model: 'claude-opus-5-5', usage: { input_tokens: 100_000, output_tokens: 60_000 }, content: [{ type: 'text', text: 'Working' }] } });
    await until(() => find(capped.id).state === 'closed');
    assert.equal(find(capped.id).runEnd, 'capped');
    await manager.shutdown();
  });
});

describe('a run\'s request nobody answers', () => {
  const controlRequestIndex = () => fixtureLines('permission-allowed').findIndex((line) => line.includes('"type":"control_request"'));

  it('is refused on its own after the delay of the settings, for a trigger\'s run only', async () => {
    const { manager, processes, find, messages } = setup({}, undefined, undefined, undefined, undefined, { runPermissionMs: () => 30 });
    await manager.init();
    const run = await manager.create({ cwd: projectA(), text: 'touch a file' }, { trigger: { id: 'abcdef1234', name: 'Nightly' } });
    const plain = await manager.create({ cwd: projectA(), text: 'touch a file' });
    processes[0].feed('permission-allowed', 0, controlRequestIndex() + 1);
    processes[1].feed('permission-allowed', 0, controlRequestIndex() + 1);
    assert.equal(find(run.id).state, 'perm');
    await until(() => processes[0].answers.length > 0);
    assert.deepEqual(processes[0].answers[0].answer, { allow: false });
    assert.deepEqual(find(run.id).permissions, []);
    assert.ok(messages.some((m) => m.t === 'ev' && m.sessionId === run.id && m.ev.k === 'note' && /personne n’a répondu en/.test(m.ev.text)));
    await new Promise((resolve) => setTimeout(resolve, 60));
    assert.equal(processes[1].answers.length, 0, 'a session of the user waits for the user');
    assert.equal(find(plain.id).state, 'perm');
    await manager.shutdown();
  });

  it('waits for the user when the delay is off', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { runPermissionMs: () => 0 });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'touch a file' }, { trigger: { id: 'abcdef1234', name: 'Nightly' } });
    processes[0].feed('permission-allowed', 0, controlRequestIndex() + 1);
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.equal(find(id).state, 'perm');
    assert.equal(processes[0].answers.length, 0);
    await manager.shutdown();
  });
});

describe('a run that finishes quietly', () => {
  it('keeps the quiet of finish_run for the turn it ends, until the next message', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() }, { trigger: { id: 'abcdef1234', name: 'Nightly' } });
    manager.send(id, 'go');
    manager.finishAfterTurn(id, true);
    processes[0].feed('simple-turn');
    assert.equal(find(id).state, 'wait');
    assert.equal(manager.finishesQuietly(id), true, 'its end has nothing for the user');
    manager.send(id, 'one more thing');
    assert.equal(manager.finishesQuietly(id), false, 'a new message: what it ends with may be for the user again');
    manager.finishAfterTurn(id);
    assert.equal(manager.finishesQuietly(id), false, 'finish_run without quiet');
    assert.equal(manager.finishesQuietly('nobody'), false);
    await manager.shutdown();
  });
});

describe('creating sessions', () => {
  it('creates a waiting session with a first name, inside an allowed folder', async () => {
    const { manager } = setup();
    await manager.init();
    const session = await manager.create({ cwd: projectA(), model: 'haiku' });
    assert.equal(session.state, 'wait');
    assert.equal(session.cwd, projectA());
    assert.equal(session.model, 'haiku');
    assert.ok(session.name.length > 0);
    assert.match(session.id, /^[0-9a-f-]{36}$/);
    await manager.shutdown();
  });

  it('gives distinct names to concurrent sessions and honours an explicit name', async () => {
    const { manager } = setup();
    await manager.init();
    const names = new Set<string>();
    for (let i = 0; i < 6; i++) names.add((await manager.create({ cwd: projectA() })).name);
    assert.equal(names.size, 6);
    assert.equal((await manager.create({ cwd: root, name: '  Max  ' })).name, 'Max');
    await manager.shutdown();
  });

  it('refuses folders outside the roots, relative paths and missing folders', async () => {
    const { manager } = setup();
    await manager.init();
    await assert.rejects(manager.create({ cwd: os.homedir() }), /racines autorisées/);
    await assert.rejects(manager.create({ cwd: 'project-a' }), /racines autorisées/);
    await assert.rejects(manager.create({ cwd: path.join(root, 'ghost') }), /racines autorisées/);
    assert.equal(manager.list().length, 0);
    await manager.shutdown();
  });

  it('sends the first message when given one and launches with the session options', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const session = await manager.create({ cwd: projectA(), text: '/kit:new', model: 'haiku' });
    assert.equal(processes.length, 1);
    assert.deepEqual(processes[0].launch, { cwd: projectA(), sessionId: session.id, resume: false, model: 'haiku', permissionMode: 'auto', name: session.name, addDirs: processes[0].launch.addDirs });
    assert.match(processes[0].launch.addDirs?.[0] ?? '', /[\\/]uploads$/, 'the uploaded files are readable');
    assert.match(processes[0].launch.addDirs?.[1] ?? '', /[\\/]mods$/, 'and the mods can be written, by the session that makes one');
    assert.deepEqual(processes[0].sent, ['/kit:new']);
    assert.equal(session.state, 'starting');
    await manager.shutdown();
  });
});

describe('usage', () => {
  it("adds a model's own weekly limit (Fable) from get_usage to the header's windows and keeps it through the next rate limit event", async () => {
    // before the fixtures' resets (simple-turn: 1792149600, inspect.json: 2026-10-17T18:20Z)
    const { manager, processes } = setup({}, undefined, () => 1792149600_000 - 3_600_000);
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'ping' });
    processes[0].usage = asJson(JSON.parse(readFileSync(new URL('./fixtures/inspect.json', import.meta.url), 'utf8'))).get_usage as Record<string, unknown>;
    processes[0].feed('simple-turn');
    await new Promise((resolve) => setImmediate(resolve));
    const names = () => manager.getQuota()?.windows.map((window) => window.name);
    assert.deepEqual(names(), ['five_hour', 'seven_day', 'seven_day_fable']);
    manager.send(manager.list()[0].id, 'again');
    processes[0].feed('simple-turn');
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(manager.getQuota()?.fiveHour, 0.02, 'rate_limit_event refreshed the five hours');
    assert.deepEqual(names(), ['five_hour', 'seven_day', 'seven_day_fable'], 'and the Fable row stayed');
    assert.equal(processes[0].controls.filter((request) => request.subtype === 'get_usage').length, 1, 'asked once, not at every event');
    await manager.shutdown();
  });

  it("shows another provider's run at Atrium's own list price, as Claude Code prices every answer as Claude", async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'ping' });
    processes[0].usage = { session: { total_cost_usd: 37 } };
    const answer = (model: string) => processes[0].handlers.onMessage(asJson({ type: 'assistant', message: { id: `msg_${model}`, model, usage: { input_tokens: 1_000_000, output_tokens: 1_000_000 }, content: [{ type: 'text', text: 'Hello' }] } }));
    answer('claude-opus-5-5');
    const claudeOnly = await manager.inspect(id, 'usage');
    assert.equal(claudeOnly.view === 'usage' && claudeOnly.report.session.costUsd, 37, "Claude Code's own total for Claude models");
    answer('deepseek-flash');
    const mixed = await manager.inspect(id, 'usage');
    // DeepSeek charges twice as much at its peak hours, whenever this test runs
    assert.equal(mixed.view === 'usage' && mixed.report.session.costUsd, 4 + 20 + (0.15 + 0.6) * (isDeepSeekPeak(Date.now()) ? 2 : 1));
    await manager.shutdown();
  });

  it('keeps the last five-hour usage across a restart, as Claude Code only reports it while a session works', async () => {
    const dataDir = path.join(base, `data-quota-${++counter}`);
    // an hour before the reset recorded in the fixture, so the stored usage is still current
    const beforeReset = () => 1792149600_000 - 3_600_000;
    const first = setup({}, dataDir, beforeReset);
    await first.manager.init();
    await first.manager.create({ cwd: projectA(), text: 'ping' });
    first.processes[0].feed('simple-turn');
    const reported = first.manager.getQuota();
    assert.ok(reported);
    await first.manager.shutdown();
    const second = setup({}, dataDir, beforeReset);
    await second.manager.init();
    assert.deepEqual(second.manager.getQuota(), reported);
    await second.manager.shutdown();
  });

  it('a plan with only the week (Max Ultra) replaces the five hours of the plan before, and keeps across a restart', async () => {
    const dataDir = path.join(base, `data-quota-${++counter}`);
    const beforeReset = () => 1792149600_000 - 3_600_000;
    const first = setup({}, dataDir, beforeReset);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'ping' });
    first.processes[0].feed('simple-turn');
    assert.equal(first.manager.getQuota()?.fiveHour, 0.02);
    first.manager.send(id, 'again');
    first.processes[0].feed('simple-turn-weekly-only');
    const weekly = { fiveHour: null, resetsAt: null, windows: [{ name: 'seven_day', utilization: 0.04, resetsAt: 1797840000 }], seenAt: beforeReset() };
    assert.deepEqual(first.manager.getQuota(), weekly, 'no five hours left over from the plan before');
    await first.manager.shutdown();
    const second = setup({}, dataDir, beforeReset);
    await second.manager.init();
    assert.deepEqual(second.manager.getQuota(), weekly);
    await second.manager.shutdown();
  });
});

describe('names', () => {
  it('asks Claude Code for a title on the first message, shows it, and drops it on a rename', async () => {
    FakeProcess.title = 'Connexion Google';
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'corrige la connexion google' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(processes[0].titleRequests, [{ subtype: 'generate_session_title', description: 'corrige la connexion google', persist: false }]);
    assert.equal(find(id).title, 'Connexion Google');
    processes[0].feed('simple-turn');
    manager.send(id, 'et la page de connexion ?');
    assert.equal(processes[0].titleRequests.length, 1);
    manager.rename(id, 'Zéphyrin');
    assert.equal(find(id).title, undefined);
    processes[0].feed('simple-turn');
    manager.send(id, 'et le bouton ?');
    assert.equal(processes[0].titleRequests.length, 1);
    FakeProcess.title = '';
    await manager.shutdown();
  });

  it('tells the running Claude Code its new name, so other sessions see it at once', async () => {
    FakeProcess.title = 'Connexion Google';
    const { manager, processes } = setup();
    await manager.init();
    const settled = () => new Promise((resolve) => setImmediate(resolve));
    const names = () => processes[0].controls.filter((request) => request.subtype === 'rename_session').map((request) => request.title);
    const { id } = await manager.create({ cwd: projectA(), text: 'corrige la connexion google' });
    await settled();
    assert.deepEqual(names(), ['Connexion Google']);
    manager.rename(id, 'Zéphyrin');
    await settled();
    manager.rename(id, 'Zéphyrin');
    assert.deepEqual(names(), ['Connexion Google', 'Zéphyrin']);
    processes[0].refused.add('rename_session');
    manager.rename(id, 'Iris');
    await settled();
    processes[0].refused.clear();
    manager.rename(id, 'Iris');
    assert.deepEqual(names().slice(2), ['Iris', 'Iris'], 'refused: tried again');
    FakeProcess.title = '';
    await manager.shutdown();
  });

  it('a session given a name keeps it: no title is asked for', async () => {
    FakeProcess.title = 'Connexion Google';
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), name: 'Redesign', text: 'corrige la connexion google' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(processes[0].titleRequests, []);
    assert.equal(find(id).title, undefined);
    FakeProcess.title = '';
    await manager.shutdown();
  });

  it('cuts a name too long, whoever renames it (the open-space tools too)', async () => {
    const { manager, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    manager.rename(id, `  ${'Zéphyrin '.repeat(20)}`);
    assert.equal(find(id).name, 'Zéphyrin Zéphyrin Zéphyrin Zéphyrin Zéph');
    await manager.shutdown();
  });

  it('never gives two sessions the same name, in any case: a name taken gets a number', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    await manager.create({ cwd: projectA(), name: 'Margot', text: 'hi' });
    const other = await manager.create({ cwd: projectA(), name: 'Iris', text: 'hi' });
    for (const process of processes) process.feed('simple-turn');
    manager.rename(other.id, 'margot');
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(find(other.id).name, 'margot 2');
    assert.deepEqual(processes[1].controls.filter((request) => request.subtype === 'rename_session').map((request) => request.title), ['margot 2'], 'its process takes a name of its own');
    manager.rename(other.id, 'Margot 2');
    assert.equal(find(other.id).name, 'Margot 2', 'its own name is not taken from itself');
    const third = await manager.create({ cwd: projectA(), name: 'MARGOT', text: 'hi' });
    assert.equal(third.name, 'MARGOT 3');
    assert.equal(processes[2].launch.name, 'MARGOT 3');
    await manager.create({ cwd: projectA(), name: 'x'.repeat(40) });
    assert.equal(manager.freeName('x'.repeat(40)), `${'x'.repeat(38)} 2`, 'a number never makes it too long');
    await manager.shutdown();
  });

  it('a session renamed keeps its name after a restart: no title replaces it', async () => {
    FakeProcess.title = 'Connexion Google';
    const dataDir = path.join(base, `data-named-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: '/kit:status' });
    first.processes[0].feed('simple-turn');
    first.manager.rename(id, 'Redesign');
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    second.manager.send(id, 'corrige la connexion google');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(second.processes[0].titleRequests, []);
    assert.equal(second.find(id).title, undefined);
    assert.equal(second.find(id).named, true);
    FakeProcess.title = '';
    await second.manager.shutdown();
  });

  it('a new session learns its name from the system prompt; after a rename, the next plain message tells the new one', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id, name } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    assert.deepEqual(processes[0].sent, ['bonjour']);
    assert.equal(find(id).introducedAs, name);
    // a name outside the pool sessions are named from, so the rename always changes something
    // each message waits for the previous turn to end
    const turn = () => processes[0].feed('simple-turn');
    turn();
    manager.rename(id, 'Zéphyrin');
    manager.send(id, '/kit:status');
    assert.equal(processes[0].sent.at(-1), '/kit:status');
    turn();
    manager.send(id, 'tu es qui ?');
    assert.match(processes[0].sent.at(-1)!, /« Zéphyrin »[\s\S]*tu es qui \?$/);
    assert.equal(find(id).introducedAs, 'Zéphyrin');
    turn();
    manager.send(id, 'merci');
    assert.equal(processes[0].sent.at(-1), 'merci');
    await manager.shutdown();
  });
});

describe('the shared browser', () => {
  /** the --mcp-config Open Space gives: the shared browser too, unless the session is restricted */
  const shared: Partial<SessionManagerDeps> = { browserMcp: (_id, untrusted) => ({ mcpConfig: browserMcpConfig('http://h/cdp', {}, untrusted ? undefined : 'http://h/shared') }) };
  const turn = (process: { feed: (name: string) => void }) => process.feed('simple-turn');

  it('a new conversation learns its rules from the system prompt, never from a note', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, shared);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    assert.match(String(processes[0].launch.mcpConfig), /shared-browser/);
    assert.deepEqual(processes[0].sent, ['bonjour']);
    assert.equal(find(id).toldSharedBrowser, true);
    await manager.shutdown();
  });

  it('a conversation started before it is told once, with its next plain message', async () => {
    const dataDir = path.join(base, `data-shared-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'bonjour' });
    turn(first.processes[0]);
    await first.manager.shutdown();
    const second = setup({}, dataDir, undefined, undefined, undefined, shared);
    await second.manager.init();
    second.manager.send(id, '/kit:status');
    assert.equal(second.processes[0].sent.at(-1), '/kit:status');
    turn(second.processes[0]);
    second.manager.send(id, 'tu vois GTM ?');
    assert.match(second.processes[0].sent.at(-1)!, /navigateur partagé[\s\S]*tu vois GTM \?$/);
    turn(second.processes[0]);
    second.manager.send(id, 'merci');
    assert.equal(second.processes[0].sent.at(-1), 'merci');
    await second.manager.shutdown();
  });

  it('a conversation /clear starts is told again, with its next plain message', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, shared);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    const emit = (message: Record<string, unknown>) => processes[0].handlers.onMessage(message);
    const turnOf = (conversation: string) => {
      emit({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
      emit({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    };
    turnOf(id);
    manager.send(id, 'encore');
    assert.equal(processes[0].sent.at(-1), 'encore', 'the same conversation: its system prompt has the rules');
    turnOf(id);
    manager.send(id, '/clear');
    turnOf('new-conversation');
    assert.equal(find(id).toldSharedBrowser, undefined);
    manager.send(id, 'tu vois GTM ?');
    assert.match(processes[0].sent.at(-1)!, /navigateur partagé[\s\S]*tu vois GTM \?$/);
    assert.equal(find(id).toldSharedBrowser, true);
    await manager.shutdown();
  });

  it('a session without it is never told', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { browserMcp: () => ({ mcpConfig: browserMcpConfig('http://h/cdp', {}) }) });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    turn(processes[0]);
    manager.send(id, 'encore');
    assert.equal(processes[0].sent.at(-1), 'encore');
    assert.equal(find(id).toldSharedBrowser, undefined);
    await manager.shutdown();
  });
});

describe('the user’s own Chrome', () => {
  /** the launch Open Space gives a session, for the browser of the user's accounts chosen at that moment */
  const choosing = () => {
    const choice = { mode: 'chrome' as 'chrome' | 'shared' };
    const deps: Partial<SessionManagerDeps> = {
      browserMcp: () => (choice.mode === 'chrome' ? { chrome: true, mcpConfig: browserMcpConfig('http://h/cdp', {}) } : { mcpConfig: browserMcpConfig('http://h/cdp', {}, 'http://h/shared') }),
    };
    return { choice, deps };
  };
  /** a turn of the same conversation (simple-turn's init names another one, which /clear would have started) */
  const turn = (process: { handlers: ProcessHandlers }, conversation: string) => {
    process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
    process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
  };

  it('a new conversation is launched with it and learns its rules from the system prompt', async () => {
    const { deps } = choosing();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    assert.equal(processes[0].launch.chrome, true);
    assert.doesNotMatch(String(processes[0].launch.mcpConfig), /shared-browser/);
    assert.deepEqual(processes[0].sent, ['bonjour']);
    assert.equal(find(id).toldChrome, true);
    assert.equal(find(id).toldSharedBrowser, undefined);
    await manager.shutdown();
  });

  /** the launch for the browser of the accounts each session uses, its own choice or the setting's */
  const byChoice = (setting: { browser: AccountsBrowser }): Partial<SessionManagerDeps> => ({
    accountsBrowser: () => setting.browser,
    browserMcp: (_id, _untrusted, chosen) => (chosen === 'chrome' ? { chrome: true, mcpConfig: browserMcpConfig('http://h/cdp', {}) } : { mcpConfig: browserMcpConfig('http://h/cdp', {}, 'http://h/shared') }),
  });

  it('a session switched on its own is released while it waits, and keeps its choice when the setting changes', async () => {
    const setting = { browser: 'shared' as AccountsBrowser };
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, byChoice(setting));
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    turn(processes[0], id);
    manager.setAccountsBrowser(id, 'chrome');
    assert.equal(find(id).accountsBrowser, 'chrome');
    assert.equal(processes[0].stopCalls.length, 1, 'released while it waits');
    manager.send(id, 'tu vois GA4 ?');
    assert.equal(processes[1].launch.chrome, true);
    assert.match(processes[1].sent.at(-1)!, /claude-in-chrome/);
    turn(processes[1], id);
    manager.accountsBrowserChanged();
    assert.equal(processes[1].stopCalls.length, 0, 'its own choice holds against the setting');
    manager.setAccountsBrowser(id, 'shared');
    assert.equal(find(id).accountsBrowser, undefined, 'the same as the setting: it follows the setting again');
    assert.equal(processes[1].stopCalls.length, 1);
    await manager.shutdown();
  });

  it('switch_browser relaunches the session once its turn is over, which goes on by itself, Remote Control included', async () => {
    const setting = { browser: 'shared' as AccountsBrowser };
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, byChoice(setting));
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/tz-arcade' });
    await manager.remoteControl(id, true);
    assert.equal(manager.switchBrowserOnRequest(id, 'chrome'), 'switching');
    assert.equal(processes[0].stopCalls.length, 0, 'at work: not yet');
    turn(processes[0], id);
    assert.equal(processes[0].stopCalls.length, 1, 'stopped at the end of its turn, though Remote Control keeps processes');
    assert.equal(processes[1].launch.chrome, true);
    assert.equal(processes[1].launch.resume, true);
    assert.match(processes[1].sent.at(-1)!, /claude-in-chrome[\s\S]*relancée sur Mon Chrome/);
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(processes[1].remoteCalls, [true], 'Remote Control on again');
    assert.equal(find(id).accountsBrowser, 'chrome');
    assert.equal(manager.switchBrowserOnRequest(id, 'chrome'), 'same');
    await manager.shutdown();
  });

  it('goOnRelaunched starts the session again with what it is told, now or once its turn is over', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    manager.goOnRelaunched(id, 'Notion is connected');
    assert.equal(processes[0].stopCalls.length, 0, 'at work: not yet');
    turn(processes[0], id);
    assert.match(processes[1].sent.at(-1)!, /Notion is connected/);
    turn(processes[1], id);
    assert.equal(processes[1].stopCalls.length, 0, 'once only');
    manager.goOnRelaunched(id, 'Linear is connected');
    assert.match(processes[2].sent.at(-1)!, /Linear is connected/);
    await manager.shutdown();
  });

  it('a release asked while a relaunch stops the process leaves the relaunch be: it still goes on by itself', async () => {
    const setting = { browser: 'shared' as AccountsBrowser };
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, byChoice(setting));
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/tz-arcade' });
    processes[0].stop = (graceMs: number) => { processes[0].stopCalls.push(graceMs); return Promise.resolve(); };
    assert.equal(manager.switchBrowserOnRequest(id, 'chrome'), 'switching');
    turn(processes[0], id);
    assert.deepEqual(processes[0].stopCalls, [2000], 'stopping, not gone yet');
    manager.release(id);
    assert.deepEqual(processes[0].stopCalls, [2000], 'no second stop');
    processes[0].exit(0, null, '');
    assert.equal(processes[1]?.launch.chrome, true);
    assert.match(processes[1].sent.at(-1)!, /relancée sur Mon Chrome/);
    await manager.shutdown();
  });

  it('a trigger\'s run starts on the browser its trigger chose', async () => {
    const setting = { browser: 'shared' as AccountsBrowser };
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, byChoice(setting));
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/tz-arcade' }, { trigger: { id: 't1', name: 'Arcade' }, accountsBrowser: 'chrome' });
    assert.equal(processes[0].launch.chrome, true);
    assert.equal(find(id).accountsBrowser, 'chrome');
    await manager.shutdown();
  });

  it('a trigger\'s run starts without what its trigger restricts, after a restart and in a duplicate too', async () => {
    const dataDir = path.join(base, `data-restrict-${++counter}`);
    const restrict = { plugins: ['*'], mcpServers: ['github'], claudeMd: ['/tmp/work/CLAUDE.md'], skills: ['deploy'], autoMemoryOff: true };
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'go' }, { trigger: { id: 't1', name: 'Lean' }, restrict });
    const plain = await first.manager.create({ cwd: projectA(), text: 'go' }, { trigger: { id: 't2', name: 'Full' }, restrict: { plugins: [], mcpServers: [], claudeMd: [], skills: [], autoMemoryOff: false } });
    assert.deepEqual(first.processes[0].launch.restrict, restrict);
    assert.equal(first.processes[1].launch.restrict, undefined, 'nothing restricted, nothing kept');
    assert.equal(first.find(plain.id).restrict, undefined);
    first.processes[0].feed('simple-turn');
    const copy = await first.manager.duplicate(id);
    assert.deepEqual(first.find(copy.id).restrict, restrict);
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.deepEqual(second.find(id).restrict, restrict, 'kept in sessions.json');
    second.manager.send(id, 'again');
    assert.deepEqual(second.processes[0].launch.restrict, restrict);
    await second.manager.shutdown();
  });

  it('the setting switches the sessions without a choice of their own, one at work once its turn is over', async () => {
    const setting = { browser: 'shared' as AccountsBrowser };
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, byChoice(setting));
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    setting.browser = 'chrome';
    manager.accountsBrowserChanged();
    assert.equal(processes[0].stopCalls.length, 0, 'at work: not yet');
    turn(processes[0], id);
    assert.equal(processes[0].stopCalls.length, 1, 'released at the end of its turn');
    manager.send(id, 'encore');
    assert.equal(processes[1].launch.chrome, true);
    manager.accountsBrowserChanged();
    assert.equal(processes[1].stopCalls.length, 0, 'already launched with it: nothing to do');
    await manager.shutdown();
  });

  it('shows the page its agent last had in the user’s Chrome, with the last screenshot it took there', async () => {
    const { deps } = choosing();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'ouvre example.com' });
    assert.equal(find(id).chrome, undefined);
    processes[0].feed('chrome-turn');
    const seen = find(id).chrome;
    assert.equal(seen?.url, 'https://example.com/');
    assert.equal(seen?.title, 'Example Domain');
    assert.match(seen?.picture?.name ?? '', ATTACHMENT_NAME);
    assert.equal(seen?.picture?.url, 'https://example.com/');
    await manager.shutdown();
  });

  it('a conversation switched over is told once its process has it, and told again when switched back', async () => {
    const { choice, deps } = choosing();
    choice.mode = 'shared';
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'bonjour' });
    turn(processes[0], id);
    choice.mode = 'chrome';
    manager.send(id, 'encore');
    assert.equal(processes[0].sent.at(-1), 'encore', 'its process still has the shared browser');
    turn(processes[0], id);
    processes[0].exit(0, null, '');
    manager.send(id, 'tu vois GA4 ?');
    assert.equal(processes[1].launch.chrome, true);
    assert.match(processes[1].sent.at(-1)!, /claude-in-chrome[\s\S]*tu vois GA4 \?$/);
    assert.equal(find(id).toldChrome, true);
    assert.equal(find(id).toldSharedBrowser, undefined);
    turn(processes[1], id);
    processes[1].exit(0, null, '');
    choice.mode = 'shared';
    manager.send(id, 'et GTM ?');
    assert.match(processes[2].sent.at(-1)!, /navigateur partagé[\s\S]*et GTM \?$/);
    assert.equal(find(id).toldChrome, undefined);
    await manager.shutdown();
  });
});

describe('Remote Control by default', () => {
  it('turns it on for a new session when the setting is on, and only then', async () => {
    let on = false;
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { remoteByDefault: () => on });
    await manager.init();
    const off = await manager.create({ cwd: projectA(), text: 'bonjour' });
    assert.equal(find(off.id).remote, undefined);
    on = true;
    const asked = await manager.create({ cwd: projectA(), text: 'bonjour' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(find(asked.id).remote?.url, 'https://claude.ai/code/session_test');
    assert.deepEqual(processes[1].remoteCalls, [true]);
    await manager.shutdown();
  });

  it('leaves two live slots for the sessions without it', async () => {
    const { manager, find } = setup({ maxLive: 4 }, undefined, undefined, undefined, undefined, { remoteByDefault: () => true });
    await manager.init();
    const sessions = [await manager.create({ cwd: projectA() }), await manager.create({ cwd: projectA() }), await manager.create({ cwd: projectA() })];
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(sessions.map(({ id }) => !!find(id).remote), [true, true, false]);
    await manager.shutdown();
  });
});

describe('prompt suggestions', () => {
  it('launches with them when the setting is on, and only then', async () => {
    let on = false;
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { promptSuggestions: () => on });
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'bonjour' });
    on = true;
    await manager.create({ cwd: projectA(), text: 'bonjour' });
    assert.deepEqual(processes.map((process) => !!process.launch.promptSuggestions), [false, true]);
    await manager.shutdown();
  });

  it('leaves them out of an automaton\'s run, where nobody types', async () => {
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { promptSuggestions: () => true });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() }, { trigger: { id: 'abcdef1234', name: 'Nightly' } });
    manager.send(id, 'go');
    assert.equal(processes[0].launch.promptSuggestions, undefined);
    await manager.shutdown();
  });

  it('offers the message Claude Code predicts after a turn, until the next message is sent', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { promptSuggestions: () => true });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'un slogan' });
    processes[0].feed('prompt-suggestion');
    assert.equal(find(id).suggestion, 'Vérifie la disponibilité du nom');
    manager.send(id, 'autre chose');
    assert.equal(find(id).suggestion, undefined);
    await manager.shutdown();
  });

  it('drops a suggestion that comes once the user has already written again', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { promptSuggestions: () => true });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'un slogan' });
    processes[0].feed('prompt-suggestion', 0, 2);
    manager.send(id, 'plus court');
    processes[0].feed('prompt-suggestion', 2);
    assert.equal(find(id).suggestion, undefined);
    await manager.shutdown();
  });
});

describe('automatic tags', () => {
  const tagging = (enabled: boolean) => {
    const asked: string[] = [];
    let answer = (_tag: string | null) => {};
    const tagger = (message: string) => { asked.push(message); return new Promise<string | null>((resolve) => { answer = resolve; }); };
    return { asked, answer: (tag: string | null) => answer(tag), deps: { tagger, autoTag: () => enabled } };
  };
  /** a turn of `conversation` (simple-turn's init names another one, which /clear would have started) */
  const turn = (process: { handlers: ProcessHandlers }, conversation: string) => {
    process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
    process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
  };

  it('tags a new session from its first message only, when the setting is on', async () => {
    const tags = tagging(true);
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, tags.deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'refais le paywall' });
    assert.deepEqual(tags.asked, ['refais le paywall']);
    tags.answer('paywall');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(find(id).tags, ['paywall']);
    turn(processes[0], id);
    manager.send(id, 'et le bouton aussi');
    assert.equal(tags.asked.length, 1);
    await manager.shutdown();
  });

  it('asks once per turn what a finished session nobody read came to, from what its agent said', async () => {
    const asked: [string, string][] = [];
    const resultWriter = (said: string, language: string) => { asked.push([said, language]); return Promise.resolve('Le panier marche.'); };
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { resultWriter });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'corrige le panier' });
    await manager.writeResults(0, 'fr');
    assert.equal(asked.length, 0);
    processes[0].handlers.onMessage({ type: 'assistant', session_id: id, message: { id: 'm1', role: 'assistant', content: [{ type: 'text', text: 'Le panier est corrigé.' }] } });
    turn(processes[0], id);
    await until(() => find(id).state === 'wait');
    await manager.writeResults(0, 'fr');
    await manager.writeResults(0, 'fr');
    assert.deepEqual(asked, [['Le panier est corrigé.', 'fr']]);
    assert.deepEqual(find(id).result, { text: 'Le panier marche.', turn: 1 });
    await manager.shutdown();
  });

  it('gives the tagger the user\'s tags', async () => {
    const given: (readonly SavedTag[] | undefined)[] = [];
    const choices = [{ name: 'Pro', hint: 'le travail' }, { name: 'Perso', hint: '' }];
    const tagger = (_message: string, _rule?: string, offered?: readonly SavedTag[]) => { given.push(offered); return Promise.resolve('Pro'); };
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, { tagger, autoTag: () => true, tagChoices: () => choices, tagFallback: () => 'suggest' });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'refais le paywall' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(given, [choices]);
    assert.deepEqual(find(id).tags, ['Pro']);
    await manager.shutdown();
  });

  it('suggests a tag outside the user\'s ones, or puts none, as set', async () => {
    for (const fallback of ['suggest', 'none'] as const) {
      const tagger = () => Promise.resolve('tilt');
      const { manager, find } = setup({}, undefined, undefined, undefined, undefined, { tagger, autoTag: () => true, tagChoices: () => [{ name: 'Pro', hint: '' }], tagFallback: () => fallback });
      await manager.init();
      const { id } = await manager.create({ cwd: projectA(), text: 'les captures de Tilt' });
      await new Promise((resolve) => setImmediate(resolve));
      assert.equal(find(id).tags, undefined);
      assert.equal(find(id).suggestedTag, fallback === 'suggest' ? 'tilt' : undefined);
      if (fallback === 'suggest') {
        manager.setTags(id, ['tilt']);
        assert.equal(find(id).suggestedTag, undefined);
      }
      await manager.shutdown();
    }
  });

  it('keeps a tag the user put meanwhile, waits for a message with words, and asks nothing when off', async () => {
    const tags = tagging(true);
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, tags.deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/model' });
    assert.deepEqual(tags.asked, []);
    processes[0].feed('simple-turn');
    manager.send(id, 'la page de vente');
    manager.setTags(id, ['vente'], true);
    tags.answer('landing');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(find(id).tags, ['vente']);
    await manager.shutdown();

    const off = tagging(false);
    const second = setup({}, undefined, undefined, undefined, undefined, off.deps);
    await second.manager.init();
    await second.manager.create({ cwd: projectA(), text: 'refais le paywall' });
    assert.deepEqual(off.asked, []);
    await second.manager.shutdown();
  });

  it('adds the automatic tag after the tags of the rules, and keeps it last', async () => {
    const tags = tagging(true);
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, tags.deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'refais le paywall' });
    manager.setTags(id, ['Acme']);
    tags.answer('paywall');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(find(id).tags, ['Acme', 'paywall']);
    manager.setTags(id, ['Acme', 'paywall', 'To MEP']);
    assert.deepEqual(find(id).tags, ['Acme', 'To MEP', 'paywall']);
    await manager.shutdown();
  });

  it('remembers which tags were taken off by hand, forgets one put back, and follows a rename', async () => {
    const { manager, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    manager.setTags(id, ['Acme', 'In progress']);
    assert.equal(find(id).manual, undefined);
    manager.setTags(id, ['Acme'], true);
    assert.deepEqual(find(id).manual, { tags: true, removed: ['In progress'] });
    await manager.renameTag('In progress', 'Doing');
    assert.deepEqual(find(id).manual?.removed, ['Doing']);
    manager.setTags(id, ['Acme', 'doing', 'Mine'], true);
    assert.deepEqual(find(id).manual, { tags: true, added: ['Mine'] });
    await manager.shutdown();
  });

  it('tags a session started by a slash command from what follows its name', async () => {
    const tags = tagging(true);
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, tags.deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/ticket PROJ-1351 (travaille dans un worktree)' });
    assert.deepEqual(tags.asked, ['PROJ-1351 (travaille dans un worktree)']);
    tags.answer('PROJ-1351');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(find(id).tags, ['PROJ-1351']);
    await manager.shutdown();
  });

  it('takes the tags off on /clear and tags the new conversation from its first plain message', async () => {
    const tags = tagging(true);
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, tags.deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'refais le paywall' });
    tags.answer('paywall');
    await new Promise((resolve) => setImmediate(resolve));
    turn(processes[0], id);
    manager.send(id, '/clear');
    turn(processes[0], 'new-conversation');
    assert.equal(find(id).tags, undefined);
    manager.send(id, 'la page de vente');
    assert.deepEqual(tags.asked, ['refais le paywall', 'la page de vente']);
    tags.answer('vente');
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(find(id).tags, ['vente']);
    await manager.shutdown();
  });
});

describe('resuming a conversation started elsewhere', () => {
  it('goes on with it under its own id, shows its last exchanges, and lists only the conversations not open yet', async () => {
    const home = path.join(base, `home-${++counter}`);
    const id = '0552561c-ed98-44d9-97f9-e8b3abc2bf14';
    const folder = projectFolder(projectA(), home);
    mkdirSync(folder, { recursive: true });
    writeFileSync(path.join(folder, `${id}.jsonl`), [
      JSON.stringify({ type: 'user', message: { content: 'Où on en est ?' } }),
      JSON.stringify({ type: 'ai-title', aiTitle: 'Suivi du projet' }),
      JSON.stringify({ type: 'assistant', message: { content: [{ type: 'text', text: 'On en est au paywall.' }] } }),
    ].join('\n'));
    const { manager, processes, messages } = setup({}, undefined, undefined, home);
    await manager.init();
    assert.deepEqual((await manager.conversations(projectA())).map((conversation) => conversation.title), ['Suivi du projet']);
    const session = await manager.create({ cwd: projectA(), resumeId: id, text: 'On continue' });
    assert.equal(session.id, id);
    assert.equal(processes[0].launch.resume, true);
    const texts = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && (m.ev.k === 'note' || m.ev.k === 'start' || m.ev.k === 'say') ? [m.ev.k === 'note' ? 'note' : m.ev.text] : []));
    assert.deepEqual(texts, ['note', 'Où on en est ?', 'On en est au paywall.', 'note', 'On continue']);
    assert.deepEqual(await manager.conversations(projectA()), []);
    await assert.rejects(manager.create({ cwd: projectA(), resumeId: id }), /déjà ouverte/);
    await manager.shutdown();
  });

  it('brings a switched off session back with its whole thread and its name, while it is free', async () => {
    const home = path.join(base, `home-${++counter}`);
    const { manager, processes, messages, find, dataDir } = setup({}, undefined, undefined, home);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), name: 'Zard', text: 'Fais la story' });
    manager.setTags(id, ['PROJ-1576']);
    await manager.forget(id);
    assert.ok(existsSync(path.join(dataDir, 'logs', 'off', `${id}.jsonl`)));
    const folder = projectFolder(projectA(), home);
    mkdirSync(folder, { recursive: true });
    writeFileSync(path.join(folder, `${id}.jsonl`), [
      JSON.stringify({ type: 'custom-title', customTitle: 'Zard' }),
      JSON.stringify({ type: 'user', message: { content: 'Fais la story' } }),
    ].join('\n'));
    assert.equal((await manager.conversations(projectA()))[0].name, 'Zard');
    assert.deepEqual((await manager.conversations(projectA(), 'proj-1576')).map(({ id: found, tags }) => ({ found, tags })), [{ found: id, tags: ['PROJ-1576'] }], 'found by the tag its session had');
    messages.length = 0;
    await manager.create({ cwd: projectA(), resumeId: id, text: 'Et en anglais ?' });
    assert.equal(find(id).name, 'Zard');
    assert.deepEqual(find(id).tags, ['PROJ-1576']);
    assert.equal(processes[1].sent.at(-1), 'Et en anglais ?');
    assert.ok(manager.logSince(id, 0).events.some((logged) => logged.ev.k === 'start' && logged.ev.text === 'Fais la story'));
    assert.ok(!existsSync(path.join(dataDir, 'logs', 'off', `${id}.jsonl`)));
    await manager.shutdown();
  });

  it('resumes a session that only had a number under what it was about', async () => {
    const home = path.join(base, `home-${++counter}`);
    const id = '6d7a1f00-0000-4000-8000-000000000002';
    const folder = projectFolder(projectA(), home);
    mkdirSync(folder, { recursive: true });
    writeFileSync(path.join(folder, `${id}.jsonl`), [JSON.stringify({ type: 'custom-title', customTitle: 'Session 1' }), JSON.stringify({ type: 'user', message: { content: 'Corrige le bug du login' } })].join('\n'));
    const { manager, messages, find } = setup({}, undefined, undefined, home);
    await manager.init();
    await manager.create({ cwd: projectA(), resumeId: id });
    assert.equal(find(id).title, 'Corrige le bug du login');
    const notes = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && m.ev.k === 'note' ? [m.ev.text] : []));
    assert.ok(notes.some((text) => text.includes('« Corrige le bug du login »')));
    assert.ok(notes.every((text) => !text.includes('Session 1')));
    await manager.shutdown();
  });

  it('gives a resumed conversation a new name when its former one was taken since', async () => {
    const home = path.join(base, `home-${++counter}`);
    const id = '6d7a1f00-0000-4000-8000-000000000001';
    const folder = projectFolder(projectA(), home);
    mkdirSync(folder, { recursive: true });
    writeFileSync(path.join(folder, `${id}.jsonl`), [JSON.stringify({ type: 'custom-title', customTitle: 'Zard' }), JSON.stringify({ type: 'user', message: { content: 'Salut' } })].join('\n'));
    const { manager, find } = setup({}, undefined, undefined, home);
    await manager.init();
    await manager.create({ cwd: projectA(), name: 'Zard', text: 'hi' });
    await manager.create({ cwd: projectA(), resumeId: id });
    assert.notEqual(find(id).name, 'Zard');
    await manager.shutdown();
  });
});

describe('what the user has seen of a session, on every screen', () => {
  it('keeps the furthest event seen, never past the last one nor back, across a restart, and tells every page', async () => {
    const dataDir = path.join(base, `data-seen-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.processes[0].feed('simple-turn');
    const last = first.find(id).lastSeq;
    assert.ok(last > 2);
    assert.equal(first.find(id).seenSeq, undefined);
    first.manager.markSeen(id, 2);
    assert.equal(first.find(id).seenSeq, 2);
    const told = first.messages.filter((message) => message.t === 'session' && message.session.id === id).at(-1);
    assert.equal(told?.t === 'session' && told.session.seenSeq, 2, 'every page is told');
    first.manager.markSeen(id, 1);
    assert.equal(first.find(id).seenSeq, 2, 'never back: another screen saw further');
    first.manager.markSeen(id, last + 50);
    assert.equal(first.find(id).seenSeq, last, 'never past what exists');
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.equal(second.find(id).seenSeq, last);
    second.manager.markUnread(id);
    assert.equal(second.find(id).unread, true);
    await second.manager.shutdown();
    const third = setup({}, dataDir);
    await third.manager.init();
    assert.equal(third.find(id).unread, true, 'still unread after a restart');
    third.manager.markSeen(id, last);
    assert.equal(third.find(id).unread, undefined);
    assert.equal(third.find(id).seenSeq, last);
    await third.manager.shutdown();
  });
});

describe('tags', () => {
  it('keeps an external agent\'s quiet report quiet in the queue, across a restart', async () => {
    const dataDir = path.join(base, `data-quiet-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.manager.workerHost(id)?.send('Rapport de Codex (image): fait', true);
    assert.equal(first.find(id).queued?.[0]?.quiet, true, 'queued while the turn runs');
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.equal(second.find(id).queued?.[0]?.quiet, true);
    await second.manager.shutdown();
  });

  it('never names a session after an external agent\'s quiet report', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/logo' });
    processes[0].feed('simple-turn');
    manager.workerHost(id)?.send('Rapport de Codex (image): un phare rouge', true);
    assert.equal(find(id).title, undefined);
    await manager.shutdown();
  });

  it('puts several tags on a session, keeps them across a restart, and removes them all with none', async () => {
    const dataDir = path.join(base, `data-tag-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.manager.setTags(id, ['Pro', 'PDF']);
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.deepEqual(second.find(id).tags, ['Pro', 'PDF']);
    second.manager.setTags(id, []);
    assert.equal(second.find(id).tags, undefined);
    await second.manager.shutdown();
  });

  it('renames a tag on every session that has it, kept across a restart', async () => {
    const dataDir = path.join(base, `data-tag-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id: tagged } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    const { id: both } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    const { id: other } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.manager.setTags(tagged, ['Pro', 'PDF']);
    first.manager.setTags(both, ['Work', 'pro']);
    first.manager.setTags(other, ['Perso']);
    await first.manager.renameTag('pro', 'work');
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.deepEqual(second.find(tagged).tags, ['work', 'PDF']);
    assert.deepEqual(second.find(both).tags, ['Work']);
    assert.deepEqual(second.find(other).tags, ['Perso']);
    await second.manager.shutdown();
  });

  it('keeps the single tag a session was saved with by an older version', async () => {
    const dataDir = path.join(base, `data-tag-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    await first.manager.shutdown();
    const file = path.join(dataDir, 'sessions.json');
    const stored = JSON.parse(readFileSync(file, 'utf8'));
    for (const session of Array.isArray(stored) ? stored : stored.sessions) if (session.id === id) session.tag = 'urgent';
    writeFileSync(file, JSON.stringify(stored));
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.deepEqual(second.find(id).tags, ['urgent']);
    await second.manager.shutdown();
  });
});

describe('what a session leaves pending', () => {
  const turn = (process: { handlers: ProcessHandlers }, conversation: string) => {
    process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
    process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
  };

  it('keeps the list across a restart, lets the user set a line aside, and empties it with none', async () => {
    const dataDir = path.join(base, `data-pending-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.manager.setPending(id, ['Pas poussé', 'PR à ouvrir']);
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    const kept = second.find(id).pending ?? [];
    assert.deepEqual(kept.map((item) => item.text), ['Pas poussé', 'PR à ouvrir']);
    second.manager.dismissPending(id, kept[0].id);
    assert.deepEqual(second.find(id).pending?.map((item) => item.text), ['PR à ouvrir']);
    second.manager.setPending(id, []);
    assert.equal(second.find(id).pending, undefined);
    await second.manager.shutdown();
  });

  it('keeps the pull requests it linked across a restart', async () => {
    const dataDir = path.join(base, `data-pending-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    const link: PullRequestLink = {
      forge: 'github', host: 'github.com', repo: 'acme/app', number: 12, url: 'https://github.com/acme/app/pull/12', title: 'Add login', state: 'open', checks: 'pending', review: 'none', watched: true, checkedAt: 5,
    };
    first.manager.setPullRequests(id, [link]);
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.deepEqual(second.find(id).pullRequests, [link]);
    await second.manager.shutdown();
  });

  it('never takes back a line the user removed, even after a restart', async () => {
    const dataDir = path.join(base, `data-pending-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.manager.setPending(id, ['Clé Stripe à fournir', 'PR à ouvrir']);
    first.manager.dismissPending(id, first.find(id).pending![1].id);
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.deepEqual(second.manager.setPending(id, ['Clé Stripe à fournir', 'PR à ouvrir']), ['PR à ouvrir']);
    assert.deepEqual(second.find(id).pending?.map((item) => item.text), ['Clé Stripe à fournir']);
    await second.manager.shutdown();
  });

  it('forgets the list on /clear, with the conversation', async () => {
    const { manager, processes, find } = setup({});
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    turn(processes[0], id);
    manager.setPending(id, ['Pas poussé']);
    manager.send(id, '/clear');
    turn(processes[0], 'new-conversation');
    assert.equal(find(id).pending, undefined);
    await manager.shutdown();
  });

  it('reads what git says its folder holds after a turn, and forgets it once all is committed', async () => {
    const folder = path.join(root, `project-git-${++counter}`);
    mkdirSync(folder, { recursive: true });
    const git = (...args: string[]) => execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.com', ...args], { cwd: folder, stdio: 'ignore' });
    git('init', '-q', '-b', 'main');
    writeFileSync(path.join(folder, 'notes.md'), 'draft\n');
    const { manager, processes, find } = setup({});
    await manager.init();
    const { id } = await manager.create({ cwd: folder, text: 'hi' });
    turn(processes[0], id);
    await until(() => find(id).git !== undefined);
    assert.deepEqual(find(id).git, { dirty: 1, unpushed: 0, noUpstream: false, branch: 'main' });
    git('add', '.');
    git('commit', '-q', '-m', 'notes');
    git('branch', '-q', 'keep');
    manager.send(id, 'again');
    turn(processes[0], id);
    await until(() => find(id).git === undefined);
    await manager.shutdown();
  });

  it('keeps what the latest read of git says when an older one ends after it', async () => {
    const reads: ((git: GitPending | null) => void)[] = [];
    const readGit = () => new Promise<GitPending | null>((resolve) => reads.push(resolve));
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { readGit });
    await manager.init();
    const folder = path.join(root, `project-reads-${++counter}`);
    mkdirSync(folder, { recursive: true });
    const { id } = await manager.create({ cwd: folder, text: 'hi' });
    turn(processes[0], id);
    await until(() => reads.length === 1);
    manager.send(id, 'again');
    turn(processes[0], id);
    await until(() => reads.length === 2);
    reads[1](null);
    reads[0]({ dirty: 1, unpushed: 0, noUpstream: false, branch: 'main' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(find(id).git, undefined);
    await manager.shutdown();
  });

  it('never reads git in a folder that was not trusted', async () => {
    const folder = path.join(root, `project-hooks-${++counter}`);
    mkdirSync(path.join(folder, '.claude'), { recursive: true });
    writeFileSync(path.join(folder, '.claude', 'settings.json'), JSON.stringify({ hooks: { SessionStart: [{ hooks: [{ type: 'command', command: 'echo hi' }] }] } }));
    const read: string[] = [];
    const readGit = async (cwd: string) => { read.push(cwd); return null; };
    const { manager, processes, find } = setup({}, undefined, undefined, path.join(base, 'no-home'), undefined, { readGit });
    await manager.init();
    const { id } = await manager.create({ cwd: folder, text: 'hi', trust: 'restricted' });
    turn(processes[0], id);
    await until(() => find(id).state === 'wait');
    assert.deepEqual(read, []);
    await manager.shutdown();
  });
});

describe('folders that run code of their own', () => {
  it('asks first, then runs without the folder\'s settings, or trusts it for good', async () => {
    const folder = path.join(root, 'project-b');
    mkdirSync(path.join(folder, '.claude'), { recursive: true });
    writeFileSync(path.join(folder, '.claude', 'settings.json'), JSON.stringify({ hooks: { SessionStart: [{ hooks: [{ type: 'command', command: 'echo hi' }] }] } }));
    const dataDir = path.join(base, `data-trust-${++counter}`);
    const { manager, processes } = setup({}, dataDir, undefined, path.join(base, 'no-home'));
    await manager.init();
    await assert.rejects(manager.create({ cwd: folder, text: 'hi' }), (error: Error) => error.name === 'Error' && /confirme/.test(error.message));
    const restricted = await manager.create({ cwd: folder, text: 'hi', trust: 'restricted' });
    assert.equal(restricted.untrusted, true);
    assert.equal(processes.at(-1)!.launch.untrusted, true);
    await manager.create({ cwd: folder, text: 'hi', trust: 'folder' });
    const again = await manager.create({ cwd: folder, text: 'hi' });
    assert.equal(again.untrusted, undefined, 'trusted from now on');
    assert.equal(processes.at(-1)!.launch.untrusted, undefined);
    await manager.shutdown();
    rmSync(path.join(folder, '.claude'), { recursive: true });
  });

  it('a linked device’s copy of a session runs without the folder’s settings once that folder runs code nobody trusted', async () => {
    const folder = path.join(root, `project-later-hooks-${++counter}`);
    mkdirSync(folder, { recursive: true });
    const { manager, processes } = setup({}, undefined, undefined, path.join(base, 'no-home'));
    await manager.init();
    const { id } = await manager.create({ cwd: folder, text: 'hi' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Hello', duration_ms: 9 });
    mkdirSync(path.join(folder, '.claude'));
    writeFileSync(path.join(folder, '.claude', 'settings.json'), JSON.stringify({ hooks: { SessionStart: [{ hooks: [{ type: 'command', command: 'echo hi' }] }] } }));
    const copy = await manager.duplicate(id, undefined, true);
    assert.equal(copy.untrusted, true);
    manager.send(copy.id, 'go on');
    assert.equal(processes.at(-1)!.launch.untrusted, true);
    await manager.shutdown();
  });

  it('a linked device cannot copy a session whose folder left the allowed roots', async () => {
    const roots = [root];
    const { manager, processes } = setup({ roots });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Hello', duration_ms: 9 });
    roots.splice(0, 1, path.join(base, 'elsewhere'));
    await assert.rejects(manager.duplicate(id, undefined, true), /racines autorisées/);
    assert.equal(manager.list().length, 1);
    await manager.shutdown();
  });
});

describe('mentions', () => {
  it('gives the name SendMessage reaches a session by when it is not its name: its title, or the name its process kept', async () => {
    FakeProcess.title = 'Connexion Google';
    const { manager, processes } = setup();
    await manager.init();
    const settled = () => new Promise((resolve) => setImmediate(resolve));
    const { id } = await manager.create({ cwd: projectA(), text: 'corrige la connexion google' });
    await settled();
    assert.equal(manager.address(id), 'Connexion Google', 'titled: other sessions know it by its title');
    processes[0].feed('simple-turn');
    await manager.rest(id);
    assert.equal(manager.address(id), 'Connexion Google', 'resting: it will be launched under its title');
    manager.send(id, 'reprends');
    processes[1].refused.add('rename_session');
    manager.rename(id, 'Paywall');
    await settled();
    assert.equal(manager.address(id), 'Connexion Google', 'rename refused: its process keeps the old name');
    processes[1].refused.clear();
    manager.rename(id, 'Paywall');
    await settled();
    assert.equal(manager.address(id), undefined, 'renamed at once: none while it answers by its name');
    FakeProcess.title = '';
    await manager.shutdown();
  });

  it('introduces a session named by "@" to Claude, and wakes it up from the break room to be reached', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const pl = await manager.create({ cwd: projectA(), name: 'PL', text: 'hi' });
    processes[0].feed('simple-turn');
    await manager.rest(pl.id);
    assert.equal(processes[0].alive, false);
    await manager.create({ cwd: projectA(), name: 'Iris', text: 'va demander à @pl comment elle a fait' });
    const asking = processes.find((process) => process.sent.some((text) => text.startsWith('va demander')));
    assert.match(asking!.sent[0], /^va demander à @pl comment elle a fait\n\n@PL: la session « PL »[\s\S]*to: "PL"/);
    assert.equal(processes.filter((process) => process.alive).length, 2, 'PL started again, waiting for the message');
    await manager.shutdown();
  });

  it('tells Claude which MCP server a tool named by "@" is, before a session only tagged so', async () => {
    const tools = [{ name: 'GitHub', tool: 'github', server: null }, { name: 'Linear', tool: 'linear', server: 'linear-2' }];
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { tools: () => tools });
    await manager.init();
    const tagged = await manager.create({ cwd: projectA(), name: 'Léa', text: 'hi' });
    manager.setTags(tagged.id, ['linear'], true);
    await manager.create({ cwd: projectA(), name: 'Iris', text: 'prends mon ticket @linear' });
    assert.equal(processes[1].sent[0], `prends mon ticket @linear\n\n${st.prompt.mentionTool('Linear', 'linear-2', true)}`);
    await manager.create({ cwd: projectA(), name: 'Linear', text: 'hi' });
    await manager.create({ cwd: projectA(), name: 'Paul', text: 'demande à @linear et @github' });
    assert.ok(processes[3].sent[0].includes(st.prompt.mentionGithub('GitHub')));
    assert.ok(!processes[3].sent[0].includes('linear-2'), 'the session called Linear');
    await manager.shutdown();
  });

  it('at the limit, waking the session named never lets the process of the one naming it go', async () => {
    let clock = 1_000;
    const { manager, processes, find } = setup({ maxLive: 2 }, undefined, () => clock);
    await manager.init();
    const pl = await manager.create({ cwd: projectA(), name: 'PL', text: 'hi' });
    processes[0].feed('simple-turn');
    await manager.rest(pl.id);
    const iris = await manager.create({ cwd: projectA(), name: 'Iris', text: 'hi' });
    processes[1].feed('simple-turn');
    clock += 1_000;
    await manager.create({ cwd: projectA(), name: 'Bob', text: 'hi' });
    processes[2].feed('simple-turn');
    clock += 1_000;
    manager.send(iris.id, 'demande à @PL');
    assert.equal(processes[1].alive, true, 'Iris keeps the process its message went to');
    assert.match(processes[1].sent.at(-1)!, /^demande à @PL\n\n@PL: /);
    assert.equal(find(iris.id).state, 'work');
    assert.equal(processes[2].alive, false, 'the other session waiting lets its process go instead');
    assert.equal(processes.at(-1)!.alive, true, 'PL woke up');
    await manager.shutdown();
  });

  it('tells Claude a session named cannot be reached when no process is free to wake it', async () => {
    const { manager, processes } = setup({ maxLive: 2 });
    await manager.init();
    const pl = await manager.create({ cwd: projectA(), name: 'PL', text: 'hi' });
    processes[0].feed('simple-turn');
    await manager.rest(pl.id);
    const iris = await manager.create({ cwd: projectA(), name: 'Iris', text: 'hi' });
    processes[1].feed('simple-turn');
    await manager.create({ cwd: projectA(), name: 'Bob', text: 'busy' });
    manager.send(iris.id, 'demande à @PL');
    assert.equal(processes.length, 3, 'PL stays asleep');
    assert.equal(processes[1].sent.at(-1), `demande à @PL\n\n${st.prompt.mentionAsleep('PL', 'PL')}`);
    assert.match(st.prompt.mentionAsleep('PL', 'PL'), /ne lui parviendrait pas\.$/, 'the fact alone, not what to do about it');
    await manager.shutdown();
  });

  it('never introduces the agent of another pipeline to one that names its own teammate', async () => {
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { teamNames: () => ['Lead', 'QA'] });
    await manager.init();
    await manager.create({ cwd: projectA(), name: 'QA', text: 'hi' });
    await manager.create({ cwd: projectA(), name: 'Dev', text: '@QA à toi' }, { team: { runId: 'run0000001', teamId: 'team000001', name: 'Ticket', member: 'm1' } });
    const dev = processes.find((process) => process.sent.some((text) => text.startsWith('@QA')))!;
    assert.equal(dev.sent[0], '@QA à toi');
    await manager.shutdown();
  });

  it('sends a pipeline named by "@" to its lead, rather than to each of its agents tagged the same', async () => {
    let leadId = '';
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { pipelines: () => [{ id: 'run0000001', name: 'Ticket PROJ-1371', tags: ['PROJ-1371'], leadSessionId: leadId }] });
    await manager.init();
    const team = { runId: 'run0000001', teamId: 'team000001', name: 'Ticket PROJ-1371' };
    leadId = (await manager.create({ cwd: projectA(), name: 'Lead', text: 'hi' }, { team: { ...team, member: 'lead' } })).id;
    const dev = await manager.create({ cwd: projectA(), name: 'Dev', text: 'hi' }, { team: { ...team, member: 'm1' } });
    manager.setTags(dev.id, ['PROJ-1371']);
    await manager.create({ cwd: projectA(), name: 'Iris', text: 'demande à @PROJ-1371 où il en est' });
    const asking = processes.find((process) => process.sent.some((text) => text.startsWith('demande')))!;
    assert.match(asking.sent[0], /\n\n@PROJ-1371: le pipeline « Ticket PROJ-1371 » d’Atrium, mené par sa session « Lead »[\s\S]*to: "Lead"/);
    assert.ok(!asking.sent[0].includes('« Dev »'));
    await manager.shutdown();
  });

  it('finds a session by its tag, and gives Claude its name to write to it', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const pl = await manager.create({ cwd: projectA(), name: 'PL', text: 'hi' });
    manager.setTags(pl.id, ['Pro', 'paywall']);
    await manager.create({ cwd: projectA(), name: 'Iris', text: 'demande à @Paywall où il en est' });
    const asking = processes.find((process) => process.sent.some((text) => text.startsWith('demande')));
    assert.match(asking!.sent[0], /\n\n@paywall: la session « PL » d’Atrium, taguée « paywall »[\s\S]*to: "PL"/);
    await manager.shutdown();
  });

  it('calls a session by the first words shown as its title, its address set apart', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { name, title } = await manager.create({ cwd: projectA(), text: 'fais le tour des boutons' });
    assert.ok(title && title !== name);
    await manager.create({ cwd: projectA(), name: 'Iris', text: `demande à @${title}` });
    const iris = processes.find((process) => process.sent.some((text) => text.startsWith('demande')))!;
    assert.ok(iris.sent[0].includes(`la session « ${title} » d’Atrium`), iris.sent[0]);
    assert.ok(iris.sent[0].includes(`to: "${name}". Ce n’est que son adresse: quand tu parles d’elle, dis « ${title} ».`), iris.sent[0]);
    await manager.shutdown();
  });

  it('calls a session by its title, which its process answers to at once', async () => {
    FakeProcess.title = 'Kit des mods';
    const { manager, processes } = setup();
    await manager.init();
    const { id, name } = await manager.create({ cwd: projectA(), text: 'refais le kit' });
    await new Promise((resolve) => setImmediate(resolve));
    FakeProcess.title = '';
    processes[0].feed('simple-turn');
    const asking = await manager.create({ cwd: projectA(), name: 'Iris', text: 'demande à @Kit des mods' });
    const iris = processes.find((process) => process.sent.some((text) => text.startsWith('demande')))!;
    assert.match(iris.sent[0], /\n\n@Kit des mods: la session « Kit des mods » d’Atrium \(/);
    assert.match(iris.sent[0], /to: "Kit des mods"/);
    manager.send(id, 'continue');
    assert.match(processes[0].sent.at(-1)!, /« Kit des mods »[\s\S]*continue$/);
    processes[0].feed('simple-turn');
    await manager.rest(id);
    iris.feed('simple-turn');
    manager.send(asking.id, `redemande à @${name}`);
    assert.equal(processes.at(-1)!.launch.name, 'Kit des mods');
    assert.match(iris.sent.at(-1)!, /« Kit des mods » d’Atrium \([\s\S]*to: "Kit des mods"/);
    await manager.shutdown();
  });

  it('two sessions with the same title keep their own names as addresses', async () => {
    FakeProcess.title = 'Salut';
    const { manager, processes } = setup();
    await manager.init();
    const first = await manager.create({ cwd: projectA(), text: 'salut' });
    const second = await manager.create({ cwd: projectA(), text: 'salut' });
    await new Promise((resolve) => setImmediate(resolve));
    FakeProcess.title = '';
    for (const process of processes) process.feed('simple-turn');
    await manager.rest(first.id);
    await manager.rest(second.id);
    manager.send(first.id, 'encore');
    manager.send(second.id, 'encore');
    assert.deepEqual(processes.slice(-2).map((each) => each.launch.name), [first.name, second.name]);
    await manager.shutdown();
  });
});

describe('the prompt cache of a session', () => {
  it('follows its agent’s answers from the message sent, keeps them across a restart, and sees the cache expired after', async () => {
    const dataDir = path.join(base, `data-cache-${++counter}`);
    const clock = { now: Date.parse('2026-11-20T09:00:00Z') };
    const first = setup({}, dataDir, () => clock.now);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    clock.now += 3000;
    first.processes[0].feed('simple-turn');
    assert.deepEqual(first.find(id).cache?.requests.map(({ at, write, ttl }) => ({ at, write, ttl })), [{ at: Date.parse('2026-11-20T09:00:00Z'), write: 22543, ttl: '1h' }]);
    await first.manager.shutdown();
    const second = setup({}, dataDir, () => clock.now);
    await second.manager.init();
    assert.equal(second.find(id).cache?.totals.requests, 1, 'kept in sessions.json');
    clock.now += 2 * 3_600_000;
    second.manager.send(id, 'back');
    second.processes[0].feed('simple-turn');
    assert.equal(second.find(id).cache?.requests[1]?.rebuild, 'idle', 'two hours later, the hour-long cache is gone');
    await second.manager.shutdown();
  });
});

describe('the break room', () => {
  it('puts a session to rest, releasing its process, and calls it back with a message', async () => {
    const dataDir = path.join(base, `data-rest-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.processes[0].feed('simple-turn');
    await first.manager.rest(id);
    assert.equal(first.processes[0].alive, false);
    assert.equal(first.find(id).resting, true);
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.equal(second.find(id).resting, true, 'still resting after a restart');
    second.manager.send(id, 'back to work');
    assert.equal(second.find(id).resting, undefined);
    assert.deepEqual(second.processes[0].sent, ['back to work']);
    await second.manager.shutdown();
  });

  it('a message that cannot start a process (too many at work) leaves a resting session as it was', async () => {
    const { manager, processes, find } = setup({ maxLive: 1 });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].feed('simple-turn');
    await manager.rest(id);
    await manager.create({ cwd: projectA(), text: 'busy' });
    assert.throws(() => manager.send(id, '/compact'), /Trop de sessions au travail/);
    assert.equal(find(id).resting, true);
    assert.equal(find(id).compacting, undefined);
    await manager.shutdown();
  });
});

describe('calling a session back by hand', () => {
  it('wakes it without a message, ready again', async () => {
    const { manager, processes, find } = setup();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].feed('simple-turn');
    await manager.rest(id);
    manager.callBack(id);
    assert.equal(find(id).resting, undefined);
    assert.equal(find(id).state, 'wait');
    assert.deepEqual(processes[1].sent, []);
    await manager.shutdown();
  });
});

describe('a normal turn', () => {
  it('goes starting, work, wait; records events with increasing seq; stores commands, model and quota', async () => {
    const { manager, processes, states, find, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'ping' });
    processes[0].feed('simple-turn');
    assert.deepEqual(states(id), ['starting', 'work', 'wait']);
    const session = find(id);
    assert.equal(session.turns, 1);
    assert.equal(session.lastMessage, 'pong');
    assert.equal(session.lastWords, 'pong');
    assert.equal(session.activeModel, 'claude-haiku-5-5');
    assert.equal(session.resumable, true);
    const seqs = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id ? [m.seq] : []));
    assert.deepEqual(seqs, seqs.map((_, index) => index + 1));
    assert.deepEqual(manager.getCommands().map((c) => c.name), ['kit:new', 'kit:status', 'superpowers:brainstorming', 'compact']);
    assert.equal(manager.getQuota()?.fiveHour, 0.02);
    await manager.shutdown();
  });

  it('runs a "!" command in the session folder without Claude, shows it, and tells Claude with the next plain message', async () => {
    const { manager, processes, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    await manager.shell(id, 'ls');
    const events = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id ? [m.ev] : []));
    assert.deepEqual(events.map((ev) => ev.k), ['shell', 'shell_done']);
    assert.equal(events[1].k === 'shell_done' && events[1].output, 'ran ls in project-a');
    assert.equal(processes.length, 0, 'no Claude for it');
    manager.send(id, '/compact');
    manager.sendNow(id);
    processes[0].feed('simple-turn');
    manager.send(id, 'what do you see?');
    assert.deepEqual(processes[0].sent, ['/compact', '<bash-input>ls</bash-input>\n<bash-stdout>ran ls in project-a</bash-stdout><bash-stderr></bash-stderr>\n\nwhat do you see?']);
    await manager.shutdown();
  });

  it('sends the files the user uploaded as their paths, like a file dropped in the terminal', async () => {
    const { manager, processes, messages, dataDir } = setup();
    await manager.init();
    const id = saveUpload(path.join(dataDir, 'uploads'), 'notes.zip', Buffer.from('PK'));
    const session = await manager.create({ cwd: projectA(), text: 'look at this', files: [id, 'ffffffffffffffff/gone.zip'] });
    const file = path.join(dataDir, 'uploads', id);
    assert.deepEqual(processes[0].sent, [`look at this\n\nFichier joint: ${file}`]);
    const start = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === session.id && m.ev.k === 'start' ? [m.ev] : []))[0];
    assert.deepEqual(start.files, [{ id, name: 'notes.zip', size: 2 }], 'a file gone since is left out');
    await manager.shutdown();
  });

  it('stops a "!" command the user stops, and says it was them', async () => {
    const { manager, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    const running = manager.shell(id, 'wait');
    const started = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && m.ev.k === 'shell' ? [m.ev] : []))[0];
    manager.stopShell(id, started.id);
    await running;
    const done = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && m.ev.k === 'shell_done' ? [m.ev] : []))[0];
    assert.equal(done.code, null);
    assert.equal(done.byUser, true);
    await manager.shutdown();
  });

  it('keeps a copy of what Claude sends and publishes: a page previewed unless sent as an attachment, an SVG as a picture', async () => {
    const { manager, processes, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'show me' });
    const emit = (message: Record<string, unknown>) => processes[0].handlers.onMessage(message);
    const folder = path.join(base, `sent-${++counter}`);
    mkdirSync(folder);
    for (const name of ['report.html', 'notes.html', 'flow.svg']) writeFileSync(path.join(folder, name), `<!-- ${name} -->`);
    const send = (callId: string, file: string, display?: string) => {
      emit({ type: 'assistant', message: { content: [{ type: 'tool_use', id: callId, name: 'SendUserFile', input: { files: [file], ...(display ? { display } : {}) } }] } });
      emit({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: callId, content: 'sent' }] }, tool_use_result: { caption: '', attachments: [{ path: file, size: 20, isImage: false, pathValidated: true }] } });
    };
    send('f1', path.join(folder, 'report.html'));
    send('f2', path.join(folder, 'notes.html'), 'attach');
    send('f3', path.join(folder, 'flow.svg'));
    const url = 'https://claude.ai/code/artifact/45d6ab09-7dfe-4be7-b936-67421f2ca900';
    emit({ type: 'assistant', message: { content: [{ type: 'tool_use', id: 'a1', name: 'Artifact', input: { file_path: path.join(folder, 'report.html') } }] } });
    emit({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'a1', content: 'Published' }] }, tool_use_result: { url, path: path.join(folder, 'report.html'), title: 'Report' } });
    await until(() => messages.some((m) => m.t === 'ev' && m.sessionId === id && m.ev.k === 'artifact'));
    const events = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id ? [m.ev] : []));
    const sent = events.flatMap((ev) => (ev.k === 'files' ? ev.files : []));
    assert.deepEqual(sent.map(({ title, image, page }) => ({ title, image, page })), [
      { title: 'report.html', image: false, page: true }, { title: 'notes.html', image: false, page: undefined }, { title: 'flow.svg', image: true, page: undefined },
    ]);
    assert.ok(sent.every((file) => file.stored && ATTACHMENT_NAME.test(file.stored)));
    const artifact = events.find((ev) => ev.k === 'artifact');
    assert.ok(artifact?.k === 'artifact' && artifact.url === url && artifact.title === 'Report' && artifact.stored === sent[0].stored, 'the same page, stored once');
    await manager.shutdown();
  });

  it('shows a result card: one subject a turn, its checks read from the commands it ran', async () => {
    const { manager, processes, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'add an export button' });
    const emit = (message: Record<string, unknown>) => processes[0].handlers.onMessage(message);
    emit({ type: 'assistant', message: { content: [{ type: 'tool_use', id: 'b1', name: 'Bash', input: { command: 'npm test' } }] } });
    emit({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'b1', content: 'ok' }] } });
    const file = path.join(projectA(), 'after.png');
    writeFileSync(file, 'x');
    const files = [{ path: file, label: 'After', size: 1, image: true }];
    const request = { title: 'Export', items: files, checks: [{ command: 'npm test', label: 'Tests' }, { command: 'npm run lint', label: '' }] };
    const checks = [{ command: 'npm test', status: 'passed', output: { lines: ['ok'], total: 1 }, label: 'Tests' }, { command: 'npm run lint', status: 'unseen' }];
    assert.equal(await manager.showResult(id, request, [...files, { ...files[0], label: 'Before' }]), 'sameImage');
    assert.deepEqual(await manager.showResult(id, request, files), checks);
    assert.equal(await manager.showResult(id, { ...request, title: 'Another' }, files), 'oneCard');
    assert.equal(await manager.showResult(id, { title: 'Export', items: [], checks: [{ command: 'npm run lint', label: '' }] }, []), 'noProof');
    assert.deepEqual(await manager.showResult(id, { ...request, title: 'export' }, files), checks, 'the same subject again');
    const cards = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && m.ev.k === 'files' ? [m.ev] : []));
    assert.equal(cards.length, 2);
    assert.deepEqual(cards[0].result, { title: 'Export', labels: ['After'], checks });
    assert.ok(cards[0].files[0].stored && cards[0].files[0].image);
    await manager.shutdown();
  });

  it('keeps the whole caption of the files Claude sends', async () => {
    const { manager, processes, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'show me' });
    const file = path.join(projectA(), 'captioned.txt');
    writeFileSync(file, 'x');
    const caption = `${'c'.repeat(3000)} end`;
    processes[0].handlers.onMessage({ type: 'assistant', message: { content: [{ type: 'tool_use', id: 'f1', name: 'SendUserFile', input: { files: [file] } }] } });
    processes[0].handlers.onMessage({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'f1', content: 'sent' }] }, tool_use_result: { caption, attachments: [{ path: file, size: 1, isImage: false, pathValidated: true }] } });
    const captions = () => messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && m.ev.k === 'files' ? [m.ev.caption] : []));
    await until(() => captions().length === 1);
    assert.deepEqual(captions(), [caption]);
    await manager.shutdown();
  });

  it('goes on with the new conversation Claude Code starts on /clear, says so, and resumes it after a release', async () => {
    const { manager, processes, messages, find } = setup({ idleMs: 30 });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    const emit = (message: Record<string, unknown>) => processes[0].handlers.onMessage(message);
    emit({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    emit({ type: 'assistant', message: { content: [{ type: 'text', text: 'Hello' }], usage: { input_tokens: 10, output_tokens: 5 } } });
    emit({ type: 'result', subtype: 'success', is_error: false, result: 'Hello', duration_ms: 900, modelUsage: { m: { contextWindow: 200000 } } });
    assert.deepEqual(find(id).context, { used: 15, max: 200000 });
    manager.send(id, '/clear');
    emit({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: 'new-conversation' });
    emit({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
    assert.equal(find(id).conversationId, 'new-conversation');
    assert.equal(find(id).context, undefined, 'an empty context again');
    assert.ok(messages.some((m) => m.t === 'ev' && m.ev.k === 'cleared'));
    assert.equal(find(id).state, 'wait', 'the clearing turn ends at once');
    await new Promise((resolve) => setTimeout(resolve, 150));
    manager.send(id, 'again');
    assert.equal(processes[1].launch.sessionId, 'new-conversation');
    assert.equal(processes[1].launch.resume, true);
    await manager.shutdown();
  });

  it('a resting session called back while it compacts on its own stays awake once it is done', async () => {
    let clock = 1_000_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    const first = processes[0];
    first.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    first.handlers.onMessage({ type: 'assistant', message: { content: [{ type: 'text', text: 'Long answer' }], usage: { input_tokens: 120_000, output_tokens: 500 } } });
    first.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Long answer', duration_ms: 9, modelUsage: { m: { contextWindow: 200_000 } } });
    await manager.rest(id);
    clock += 31 * 60_000;
    manager.compactIdle(30);
    const second = processes[1];
    manager.callBack(id);
    second.handlers.onMessage({ type: 'system', subtype: 'compact_boundary', compact_metadata: { trigger: 'manual', pre_tokens: 120_000, post_tokens: 9_000 } });
    second.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 900 });
    assert.deepEqual(second.stopCalls, [], 'called back: its process stays');
    assert.equal(find(id).resting, undefined);
    assert.equal(find(id).state, 'wait');
    await manager.shutdown();
  });

  it('compacts a long conversation left alone, quietly, and sends a resting one back to rest', async () => {
    let clock = 1_000_000;
    const { manager, processes, messages, find, attention } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    const first = processes[0];
    first.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    first.handlers.onMessage({ type: 'assistant', message: { content: [{ type: 'text', text: 'Long answer' }], usage: { input_tokens: 120_000, output_tokens: 500 } } });
    first.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Long answer', duration_ms: 9, modelUsage: { m: { contextWindow: 200_000 } } });
    await manager.rest(id);
    const ends = () => messages.filter((m) => m.t === 'ev' && m.ev.k === 'end').length;
    const endsBefore = ends();
    manager.compactIdle(30);
    assert.equal(processes.length, 1, 'not idle long enough');
    clock += 31 * 60_000;
    manager.compactIdle(0);
    assert.equal(processes.length, 1, 'turned off');
    manager.compactIdle(30);
    const second = processes[1];
    assert.ok(second?.launch.resume, 'the conversation goes on');
    assert.match(second.sent[0], /^\/compact /);
    assert.equal(find(id).compacting, 'auto');
    assert.equal(find(id).resting, true, 'still in the break room');
    second.handlers.onMessage({ type: 'system', subtype: 'status', status: 'compacting' });
    second.handlers.onMessage({ type: 'system', subtype: 'compact_boundary', compact_metadata: { trigger: 'manual', pre_tokens: 120_000, post_tokens: 9_000 } });
    second.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 900 });
    const compact = messages.find((m) => m.t === 'ev' && m.ev.k === 'compact');
    assert.ok(compact?.t === 'ev' && compact.ev.k === 'compact' && compact.ev.idle === true);
    assert.equal(ends(), endsBefore, 'no turn to read');
    assert.deepEqual(second.stopCalls, [2000], 'back to rest');
    const after = find(id);
    assert.equal(after.resting, true);
    assert.equal(after.compacting, undefined);
    assert.ok(after.quietFrom !== undefined && after.quietFrom < after.lastSeq, 'what it wrote is nothing new');
    assert.equal(attention.filter(([kind]) => kind === 'finished').length, 1, 'only the real turn was told');
    clock += 31 * 60_000;
    manager.compactIdle(30);
    assert.equal(processes.length, 2, 'short now: not again');
    await manager.shutdown();
  });

  it('keeps a failed idle compaction out of the thread and does not try again until a turn ends well', async () => {
    let clock = 1_000_000;
    const { manager, processes, messages, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    const first = processes[0];
    first.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    first.handlers.onMessage({ type: 'assistant', message: { content: [{ type: 'text', text: 'Long answer' }], usage: { input_tokens: 120_000, output_tokens: 500 } } });
    first.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Long answer', duration_ms: 9, modelUsage: { m: { contextWindow: 200_000 } } });
    await manager.rest(id);
    const says = () => messages.filter((m) => m.t === 'ev' && (m.ev.k === 'say' || m.ev.k === 'end')).length;
    const saysBefore = says();
    clock += 31 * 60_000;
    manager.compactIdle(30);
    const second = processes[1];
    // woken up, Claude Code closes an empty turn, then the compaction's own one fails
    second.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 1 });
    assert.equal(find(id).compacting, 'auto', 'the empty turn is not the compaction');
    const limit = "Error during compaction: You've hit your session limit";
    second.handlers.onMessage({ type: 'assistant', message: { content: [{ type: 'text', text: limit }] } });
    second.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: limit, duration_ms: 600 });
    assert.equal(says(), saysBefore, 'nothing in the thread');
    assert.equal(find(id).compacting, undefined);
    assert.equal(find(id).resting, true, 'back to rest');
    clock += 31 * 60_000;
    manager.compactIdle(30);
    assert.equal(processes.length, 2, 'not again while the limit may hold');
    manager.send(id, 'back');
    const third = processes[2];
    third.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    third.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Done', duration_ms: 9 });
    await manager.rest(id);
    clock += 31 * 60_000;
    manager.compactIdle(30);
    assert.equal(processes.length, 4, 'a turn ended well: compacting again');
    await manager.shutdown();
  });

  it('tells back on a session the id a page gave its request, never on a copy of it', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id, ref } = await manager.create({ cwd: projectA(), text: 'hi', ref: 'asked-1' });
    assert.equal(ref, 'asked-1');
    assert.equal(find(id).ref, 'asked-1');
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Hello', duration_ms: 9 });
    assert.equal((await manager.duplicate(id)).ref, undefined);
  });

  it('never tells that id on a session refused for want of a place: the page would take it as started and drop what was typed', async () => {
    const { manager, messages } = setup({ maxLive: 1 });
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'busy' });
    await assert.rejects(manager.create({ cwd: projectA(), text: 'one more', ref: 'asked-2' }), /1/);
    assert.deepEqual(messages.filter((message) => message.t === 'session' && message.session.ref), []);
  });

  it('duplicates a session: same folder and settings, its conversation forked at the first message, the original left alone', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi', model: 'haiku', effort: 'high' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Hello', duration_ms: 9 });
    const copy = await manager.duplicate(id, 'Bob');
    assert.notEqual(copy.id, id);
    assert.equal(copy.name, 'Bob');
    assert.deepEqual([copy.cwd, copy.model, copy.effort, copy.forkOf], [find(id).cwd, 'haiku', 'high', id]);
    assert.equal(processes.length, 1, 'it waits for a message');
    manager.send(copy.id, 'try another way');
    assert.equal(processes[1].launch.forkOf, id);
    assert.equal(processes[1].launch.sessionId, copy.id);
    assert.match(processes[1].sent[0], /Bob/, 'told its new name');
    assert.deepEqual(processes[1].titleRequests, [], 'a name chosen: no title replaces it');
    processes[1].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: copy.id });
    assert.equal(find(copy.id).forkOf, undefined, 'a fork once: its own conversation from now on');
    await manager.shutdown();
  });

  it('releases the waiting sessions on an older Claude Code, so that their next message starts the one installed', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const waiting = await manager.create({ cwd: projectA(), text: 'hi' });
    const working = await manager.create({ cwd: projectA(), text: 'hi' });
    for (const [index, id] of [waiting.id, working.id].entries()) processes[index].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id, claude_code_version: '2.1.304' });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Hello', duration_ms: 9 });
    assert.equal(find(waiting.id).claudeVersion, '2.1.304');
    assert.equal(manager.releaseOutdated('2.1.304'), 0, 'already on it');
    assert.equal(manager.releaseOutdated('2.1.305'), 1, 'the one at work keeps going');
    assert.deepEqual(processes[0].stopCalls, [2000]);
    assert.deepEqual(processes[1].stopCalls, []);
    await manager.shutdown();
  });

  it('does not end a turn on an empty result of Claude Code: the real one follows, or the session waits quietly', async () => {
    const { manager, processes, messages, find, attention } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    const ends = () => messages.filter((m) => m.t === 'ev' && m.ev.k === 'end').length;
    const emit = (message: Record<string, unknown>) => processes[0].handlers.onMessage(message);
    emit({ type: 'system', subtype: 'init', model: 'm', slash_commands: [] });
    emit({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
    assert.equal(find(id).state, 'work', 'still at it');
    emit({ type: 'system', subtype: 'init', model: 'm', slash_commands: [] });
    emit({ type: 'assistant', message: { content: [{ type: 'text', text: 'Hello' }] } });
    emit({ type: 'result', subtype: 'success', is_error: false, result: 'Hello', duration_ms: 900 });
    assert.equal(ends(), 1);
    assert.equal(find(id).state, 'wait');
    manager.send(id, 'again');
    emit({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
    await new Promise((resolve) => setTimeout(resolve, 80));
    assert.equal(find(id).state, 'wait', 'nothing followed: it waits');
    assert.equal(ends(), 1, 'and no empty turn is told');
    assert.deepEqual(attention, [['finished', id]]);
    await manager.shutdown();
  });

  it('keeps waiting while a sub-agent works in the background, and sends the queue at once when asked to, even without a turn to stop', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    const emit = (message: Record<string, unknown>) => processes[0].handlers.onMessage(message);
    emit({ type: 'assistant', message: { content: [{ type: 'tool_use', id: 'agent-1', name: 'Agent', input: { description: 'research', prompt: 'go', run_in_background: true } }] } });
    emit({ type: 'result', subtype: 'success', is_error: false, result: 'Launched.', duration_ms: 900 });
    assert.equal(find(id).state, 'wait');
    emit({ type: 'assistant', parent_tool_use_id: 'agent-1', message: { content: [{ type: 'thinking', thinking: '' }, { type: 'tool_use', id: 't2', name: 'Read', input: {} }] } });
    assert.equal(find(id).state, 'wait', 'the sub-agent works, the session waits for the user');
    // looks busy (a turn the CLI never ends): "send now" interrupts, then sends the queue anyway
    emit({ type: 'assistant', message: { content: [{ type: 'text', text: 'On it' }] } });
    assert.equal(find(id).state, 'work');
    manager.send(id, 'urgent');
    manager.sendNow(id);
    assert.equal(processes[0].interrupts, 1);
    await new Promise((resolve) => setTimeout(resolve, 80));
    assert.deepEqual(processes[0].sent, ['hi', 'urgent']);
    assert.equal(find(id).queued, undefined);
    await manager.shutdown();
  });

  it("lists a workflow's agents as its sub-agents, and keeps waiting while the workflow starts more after the turn", async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'run the workflow' });
    const emit = (message: Record<string, unknown>) => processes[0].handlers.onMessage(message);
    const row = (index: number, state: string) => ({ type: 'workflow_agent', index, label: `step ${index}`, state, promptPreview: 'go' });
    const progress = (...rows: Record<string, unknown>[]) => emit({ type: 'system', subtype: 'task_progress', tool_use_id: 'wf-1', summary: 'Checks', workflow_progress: rows });
    emit({ type: 'system', subtype: 'background_tasks_changed', tasks: [{ task_id: 'w1', task_type: 'local_workflow', description: 'Checks' }] });
    progress(row(1, 'start'));
    emit({ type: 'result', subtype: 'success', is_error: false, result: 'Launched.', duration_ms: 900 });
    assert.equal(find(id).state, 'wait');
    progress(row(1, 'done'), row(2, 'start'));
    assert.equal(find(id).state, 'wait', 'its next agent starting is not the session at work');
    assert.deepEqual(find(id).subagents.map((subagent) => subagent.id), ['wf-1:2']);
    emit({ type: 'system', subtype: 'task_notification', tool_use_id: 'wf-1', status: 'completed', summary: 'done' });
    assert.deepEqual(find(id).subagents, []);
    await manager.shutdown();
  });

  it('queues the messages sent during a turn, shows them, and sends them together when it ends', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'one' });
    manager.send(id, 'two');
    manager.send(id, 'three');
    assert.deepEqual(processes[0].sent, ['one']);
    assert.deepEqual(find(id).queued?.map(({ text }) => text), ['two', 'three']);
    processes[0].feed('simple-turn');
    assert.deepEqual(processes[0].sent, ['one', 'two\n\nthree']);
    assert.equal(find(id).queued, undefined);
    assert.equal(find(id).state, 'work');
    await manager.shutdown();
  });

  it('sends pictures with a message, keeps them in the attachments, and names them in the thread', async () => {
    const { manager, processes, messages, dataDir } = setup();
    await manager.init();
    const image = { mediaType: 'image/png' as const, data: Buffer.from('a picture').toString('base64') };
    const { id } = await manager.create({ cwd: projectA(), text: 'regarde', images: [image] });
    assert.deepEqual([processes[0].sent, processes[0].sentImages], [['regarde'], [1]]);
    const start = messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id && m.ev.k === 'start' ? [m.ev] : []))[0];
    assert.equal(start.images?.length, 1);
    assert.equal(readFileSync(path.join(dataDir, 'attachments', start.images![0]), 'utf8'), 'a picture');
    // during the turn: a picture alone waits in the queue (counted, not shown), then leaves with the next message
    manager.send(id, '', [image, image]);
    manager.send(id, 'et ça');
    assert.equal(manager.list().find((session) => session.id === id)!.queued?.[0].images, 2);
    processes[0].feed('simple-turn');
    assert.deepEqual([processes[0].sent.at(-1), processes[0].sentImages.at(-1)], ['et ça', 2]);
    await manager.shutdown();
  });

  it('sends a queued slash command on its own, and lets the user take a message back', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'one' });
    manager.send(id, 'oops');
    manager.send(id, '/compact');
    manager.send(id, 'after');
    manager.unqueue(id, find(id).queued![0].id);
    processes[0].feed('simple-turn');
    assert.deepEqual(processes[0].sent, ['one', '/compact']);
    assert.deepEqual(find(id).queued?.map(({ text }) => text), ['after']);
    await manager.shutdown();
  });

  it('tells when a turn ends, but not one the user stopped nor one followed at once by the queue', async () => {
    const { manager, processes, attention } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'one' });
    processes[0].feed('simple-turn');
    assert.deepEqual(attention, [['finished', id]]);
    manager.send(id, 'two');
    manager.send(id, '/compact');
    processes[0].feed('simple-turn', 1);
    assert.equal(attention.length, 1, 'the queued command left at once');
    manager.interrupt(id);
    processes[0].feed('simple-turn', 1);
    assert.equal(attention.length, 1, 'stopped by the user');
    await manager.shutdown();
  });

  it('says since when a session works, through a permission on the way, and forgets it once the turn ends', async () => {
    let clock = 1000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'one' });
    assert.equal(find(id).busySince, 1000);
    clock = 5000;
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    processes[0].handlers.onMessage({ type: 'control_request', request_id: 'r1', request: { subtype: 'can_use_tool', tool_name: 'Bash', input: { command: 'ls' }, tool_use_id: 't1' } });
    assert.equal(find(id).state, 'perm');
    assert.equal(find(id).busySince, 1000, 'a permission does not start the clock again');
    processes[0].feed('simple-turn', 1);
    assert.equal(find(id).state, 'wait');
    assert.equal(find(id).busySince, undefined);
    await manager.shutdown();
  });

  it('queues a plain message sent during a turn, without stopping it', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'one' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    assert.equal(find(id).state, 'work');
    manager.send(id, 'quick question');
    assert.deepEqual(processes[0].sent, ['one']);
    assert.deepEqual(find(id).queued?.map(({ text }) => text), ['quick question']);
    assert.equal(find(id).state, 'work', 'the turn goes on');
    assert.equal(processes[0].interrupts, 0);
    await manager.shutdown();
  });

  it('sends the queue now by interrupting the turn', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'one' });
    processes[0].feed('simple-turn', 0, 7);
    manager.send(id, 'stop, do this instead');
    manager.sendNow(id);
    assert.equal(processes[0].interrupts, 1);
    processes[0].feed('simple-turn', 7);
    assert.deepEqual(processes[0].sent, ['one', 'stop, do this instead']);
    assert.equal(find(id).queued, undefined);
    await manager.shutdown();
  });

  it('remembers the last slash command and lists the sub-agents at work', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/kit:design une maquette' });
    manager.send(id, 'plus sombre');
    assert.equal(find(id).command, 'kit:design');
    const fake = processes[0];
    fake.handlers.onMessage({ type: 'assistant', message: { content: [{ type: 'tool_use', id: 't1', name: 'Agent', input: { subagent_type: 'Explore', description: 'Look', prompt: 'Go' } }] } });
    assert.deepEqual(find(id).subagents.map(({ id: subagentId, type }) => [subagentId, type]), [['t1', 'Explore']]);
    fake.handlers.onMessage({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 't1', content: 'done' }] }, tool_use_result: { status: 'completed' } });
    assert.deepEqual(find(id).subagents, []);
    await manager.shutdown();
  });
});

describe('permissions', () => {
  const controlRequestIndex = () => fixtureLines('permission-allowed').findIndex((line) => line.includes('"type":"control_request"'));

  async function toPermission() {
    const context = setup();
    await context.manager.init();
    const { id } = await context.manager.create({ cwd: projectA(), text: 'touch a file' });
    const fake = context.processes[0];
    fake.feed('permission-allowed', 0, controlRequestIndex() + 1);
    const ask = context.messages.flatMap((m) => (m.t === 'ev' && m.ev.k === 'ask' ? [m.ev] : []))[0];
    assert.ok(ask);
    return { ...context, id, fake, requestId: ask.requestId, tool: ask.tool };
  }

  it('enters perm on a control_request and counts it', async () => {
    const { find, id, tool, manager, attention } = await toPermission();
    assert.equal(find(id).state, 'perm');
    assert.deepEqual(attention, [['permission', id]], 'the user is told');
    assert.deepEqual(find(id).permissions.map((p) => p.tool), ['Bash']);
    assert.match(find(id).permissions[0].detail, /touch created-by-bureau\.txt/);
    assert.equal(tool, 'Bash');
    await manager.shutdown();
  });

  it('answers yes: allow with the original input, back to work, then wait', async () => {
    const { find, id, requestId, fake, manager, states } = await toPermission();
    manager.answer(id, requestId, 'allow');
    assert.deepEqual(fake.answers, [{ requestId, answer: { allow: true, input: { command: 'touch created-by-bureau.txt', description: 'Create empty file created-by-bureau.txt' }, updates: [] } }]);
    assert.equal(find(id).state, 'work');
    assert.deepEqual(find(id).permissions, []);
    fake.feed('permission-allowed', controlRequestIndex() + 1);
    assert.equal(find(id).state, 'wait');
    assert.deepEqual(states(id), ['starting', 'work', 'perm', 'work', 'wait']);
    await manager.shutdown();
  });

  it('answers no', async () => {
    const { find, id, requestId, fake, manager } = await toPermission();
    manager.answer(id, requestId, 'deny');
    assert.deepEqual(fake.answers[0].answer, { allow: false });
    assert.equal(find(id).state, 'work');
    await manager.shutdown();
  });

  it('answers always: allow plus a rule scoped to the session', async () => {
    const { id, requestId, fake, manager } = await toPermission();
    manager.answer(id, requestId, 'always');
    const answer = fake.answers[0].answer;
    assert.ok(answer.allow);
    assert.deepEqual(answer.updates, [{ type: 'addRules', rules: [{ toolName: 'Bash', ruleContent: 'touch created-by-bureau.txt' }], behavior: 'allow', destination: 'session' }]);
    await manager.shutdown();
  });

  it('rejects an answer to an unknown or already answered request', async () => {
    const { id, requestId, manager } = await toPermission();
    assert.throws(() => manager.answer(id, 'nope', 'allow'), /n’existe plus/);
    manager.answer(id, requestId, 'allow');
    assert.throws(() => manager.answer(id, requestId, 'allow'), /n’existe plus/);
    await manager.shutdown();
  });

  it('cancels pending permissions at the end of the turn, so none can be answered afterwards', async () => {
    const { find, id, fake, requestId, manager, messages } = await toPermission();
    fake.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'stopped', duration_ms: 5 });
    assert.equal(find(id).state, 'wait');
    assert.deepEqual(find(id).permissions, []);
    assert.ok(messages.some((m) => m.t === 'ev' && m.ev.k === 'ask_done' && m.ev.requestId === requestId && m.ev.cancelled));
    assert.throws(() => manager.answer(id, requestId, 'allow'), /n’existe plus/);
    await manager.shutdown();
  });

  it('a request withdrawn by Claude Code goes away, the session goes back to work', async () => {
    const { find, id, fake, requestId, manager } = await toPermission();
    fake.handlers.onMessage({ type: 'control_cancel_request', request_id: requestId });
    assert.deepEqual(find(id).permissions, []);
    assert.equal(find(id).state, 'work');
    await manager.shutdown();
  });

  it('cancels pending permissions when the process dies', async () => {
    const { find, id, fake, manager, states } = await toPermission();
    fake.exit(1, null, 'boom');
    assert.equal(find(id).state, 'error');
    assert.deepEqual(find(id).permissions, []);
    assert.equal(states(id).at(-1), 'error');
    await manager.shutdown();
  });
});

describe('AskUserQuestion', () => {
  const questions = [
    { question: 'Which colour?', header: 'Colour', options: [{ label: 'Red', description: 'warm' }, { label: 'Blue', description: 'cold' }], multiSelect: false },
    { question: 'Which sizes?', header: 'Sizes', options: [{ label: 'S', description: '' }, { label: 'M', description: '' }], multiSelect: true },
  ];

  async function toQuestion() {
    const context = setup();
    await context.manager.init();
    const { id } = await context.manager.create({ cwd: projectA(), text: 'ask me' });
    const fake = context.processes[0];
    fake.feed('simple-turn', 0, 3);
    fake.handlers.onMessage({ type: 'control_request', request_id: 'q1', request: { subtype: 'can_use_tool', tool_name: 'AskUserQuestion', input: { questions }, tool_use_id: 'toolu_1' } });
    return { ...context, id, fake };
  }

  it('waits for the user with the questions and their options', async () => {
    const { find, id, manager } = await toQuestion();
    assert.equal(find(id).state, 'perm');
    assert.deepEqual(find(id).permissions[0].questions, questions);
    await manager.shutdown();
  });

  it('refuses a yes/no, and answers with the original input plus the answers of known questions', async () => {
    const { find, id, fake, manager } = await toQuestion();
    assert.throws(() => manager.answer(id, 'q1', 'allow'), /pas un oui ou un non/);
    manager.reply(id, 'q1', { 'Which colour?': 'Blue', 'Which sizes?': ' S, M ', 'Unknown?': 'x' });
    assert.deepEqual(fake.answers, [{ requestId: 'q1', answer: { allow: true, input: { questions, answers: { 'Which colour?': 'Blue', 'Which sizes?': 'S, M' } }, updates: [] } }]);
    assert.equal(find(id).state, 'work');
    assert.deepEqual(find(id).permissions, []);
    await manager.shutdown();
  });

  it('refuses empty answers and a reply to a yes/no request', async () => {
    const { id, manager } = await toQuestion();
    assert.throws(() => manager.reply(id, 'q1', { 'Which colour?': '  ' }), /Choisis une réponse/);
    await manager.shutdown();
  });
});

describe('MCP elicitations', () => {
  async function toElicitation(request: Record<string, unknown>) {
    const context = setup();
    await context.manager.init();
    const { id } = await context.manager.create({ cwd: projectA(), text: 'delete the app' });
    const fake = context.processes[0];
    fake.feed('simple-turn', 0, 3);
    fake.handlers.onMessage({ type: 'control_request', request_id: 'e1', request: { subtype: 'elicitation', mcp_server_name: 'coolify', ...request } });
    return { ...context, id, fake };
  }

  it('asks a confirmation as a yes or no, and sends back accept or decline', async () => {
    const accepted = await toElicitation({ message: 'Delete app hello-app?', requested_schema: { type: 'object', properties: {} } });
    const prompt = accepted.find(accepted.id).permissions[0];
    assert.equal(accepted.find(accepted.id).state, 'perm');
    assert.deepEqual([prompt.tool, prompt.detail, prompt.questions, prompt.canAlways], ['coolify', 'Delete app hello-app?', undefined, false]);
    accepted.manager.answer(accepted.id, 'e1', 'allow');
    assert.deepEqual(accepted.fake.elicitations, [{ requestId: 'e1', answer: { action: 'accept', content: {} } }]);
    assert.deepEqual(accepted.fake.answers, []);
    assert.equal(accepted.find(accepted.id).state, 'work');
    await accepted.manager.shutdown();

    const declined = await toElicitation({ message: 'Delete?', title: 'Bash' });
    const spoofed = declined.find(declined.id).permissions[0];
    assert.deepEqual([spoofed.tool, spoofed.detail], ['coolify', 'Bash\nDelete?']);
    declined.manager.answer(declined.id, 'e1', 'deny');
    assert.deepEqual(declined.fake.elicitations, [{ requestId: 'e1', answer: { action: 'decline' } }]);
    await declined.manager.shutdown();
  });

  it('asks a question per value, in the server order, and sends the answers typed by the schema', async () => {
    const { find, id, fake, manager } = await toElicitation({
      message: 'Confirm the deletion',
      requested_schema: { type: 'object', properties: {
        volumes: { type: 'boolean', title: 'Delete volumes' },
        keep: { type: 'integer', title: 'Days kept', description: 'Before the backups go' },
        reason: { type: 'string', enum: ['test', 'old'] },
      } },
      property_order: ['reason', 'volumes', 'keep'],
    });
    const prompt = find(id).permissions[0];
    assert.equal(prompt.declinable, true);
    assert.deepEqual(prompt.questions?.map(({ question, options }) => [question, options.map(({ label }) => label)]), [['reason', ['test', 'old']], ['Delete volumes', ['Oui', 'Non']], ['Days kept', []]]);
    assert.deepEqual(prompt.questions?.map(({ hint }) => hint), [undefined, undefined, 'Before the backups go']);
    assert.throws(() => manager.answer(id, 'e1', 'allow'), /pas un oui ou un non/);
    assert.throws(() => manager.reply(id, 'e1', { reason: 'test', 'Delete volumes': 'Oui', 'Days kept': '2.5' }), /attend un nombre/);
    manager.reply(id, 'e1', { reason: 'test', 'Delete volumes': 'Non', 'Days kept': ' 7 ' });
    assert.deepEqual(fake.elicitations, [{ requestId: 'e1', answer: { action: 'accept', content: { reason: 'test', volumes: false, keep: 7 } } }]);
    assert.deepEqual(find(id).permissions, []);
    await manager.shutdown();
  });

  it('lets the user refuse the questions', async () => {
    const { id, fake, manager } = await toElicitation({ message: 'Name?', requested_schema: { type: 'object', properties: { name: { type: 'string' } } } });
    manager.answer(id, 'e1', 'deny');
    assert.deepEqual(fake.elicitations, [{ requestId: 'e1', answer: { action: 'decline' } }]);
    await manager.shutdown();
  });
});

describe('the whole text of a request', () => {
  async function asking(tool: string, input: Record<string, unknown>) {
    const context = setup();
    await context.manager.init();
    const { id } = await context.manager.create({ cwd: projectA(), text: 'go' });
    const fake = context.processes[0];
    fake.handlers.onMessage({ type: 'control_request', request_id: 'r1', request: { subtype: 'can_use_tool', tool_name: tool, input, tool_use_id: 't1' } });
    return { ...context, id, fake };
  }

  async function wholeOf(tool: string, input: Record<string, unknown>) {
    const { manager, id } = await asking(tool, input);
    const whole = manager.wholeRequest(id, 'r1');
    await manager.shutdown();
    return whole;
  }

  const added = (lines: string[]) => lines.map((line) => `+${line}`).join('\n');

  it('gives an MCP tool\'s input whole while the prompt stays short', async () => {
    const { manager, id, find } = await asking('mcp__mail__send', { body: 'x'.repeat(3000) });
    assert.deepEqual(manager.wholeRequest(id, 'r1'), { text: JSON.stringify({ body: 'x'.repeat(3000) }, null, 2), whole: true });
    assert.equal(find(id).permissions[0].detail.length, 1500);
    await manager.shutdown();
  });

  it('gives a long command whole', async () => {
    const command = `echo ${'x'.repeat(20_000)}`;
    assert.deepEqual(await wholeOf('Bash', { command }), { text: command, whole: true });
  });

  it('gives a command and an input as they were asked, never rewritten for reading', async () => {
    const folder = projectA();
    for (const command of ['rm -rf ./', './deploy.sh', `cd /tmp && rm -rf ${folder}/build`, `cd ${folder} && printf "a${' '.repeat(30)}b"`]) {
      assert.deepEqual(await wholeOf('Bash', { command }), { text: command, whole: true });
    }
    const input = { path: './', root: folder };
    assert.deepEqual(await wholeOf('mcp__files__remove', input), { text: JSON.stringify(input, null, 2), whole: true });
  });

  it('gives every line of a new file, after its path', async () => {
    const file = path.join(projectA(), 'new-long.txt');
    const lines = Array.from({ length: 1000 }, (_, index) => (index === 700 ? 'y'.repeat(900) : `line ${index}`));
    assert.deepEqual(await wholeOf('Write', { file_path: file, content: `${lines.join('\n')}\n` }), { text: `${file}\n\n${added(lines)}`, whole: true });
  });

  it('gives what a Write over a file changes', async () => {
    const file = path.join(projectA(), 'over.txt');
    writeFileSync(file, 'one\ntwo\n');
    assert.deepEqual(await wholeOf('Write', { file_path: file, content: 'one\nTWO\n' }), { text: `${file}\n\n one\n-two\n+TWO`, whole: true });
  });

  it('says that an Edit replaces them all', async () => {
    const file = path.join(projectA(), 'all.txt');
    writeFileSync(file, 'a\nfoo\nb\nfoo\n');
    assert.deepEqual(await wholeOf('Edit', { file_path: file, old_string: 'foo', new_string: 'bar', replace_all: true }), { text: `${file}\n\nreplace_all: true\n-foo\n+bar`, whole: true });
  });

  it('marks where each further hunk starts', async () => {
    const file = path.join(projectA(), 'hunks.txt');
    writeFileSync(file, 'one\ntwo\nthree\n');
    const edits = [{ old_string: 'one', new_string: '1' }, { old_string: 'three', new_string: '3' }];
    assert.deepEqual(await wholeOf('MultiEdit', { file_path: file, edits }), { text: `${file}\n\n-one\n+1\n@@ line 3 @@\n-three\n+3`, whole: true });
  });

  it('gives the input of a change it has no diff of', async () => {
    const file = path.join(projectA(), 'book.ipynb');
    const rest = { cell_id: 'c1', new_source: `print("${'z'.repeat(3000)}")` };
    assert.deepEqual(await wholeOf('NotebookEdit', { notebook_path: file, ...rest }), { text: `${file}\n\n${JSON.stringify(rest, null, 2)}`, whole: true });
  });

  it('says it has not the whole of an edit that gives only a path', async () => {
    const file = path.join(projectA(), 'gone.txt');
    assert.deepEqual(await wholeOf('Edit', { file_path: file }), { text: file, whole: false });
  });

  it('gives each file of an external agent\'s edit', async () => {
    const [made, changed] = ['made.txt', 'changed.txt'].map((name) => path.join(projectA(), name));
    writeFileSync(changed, 'a\nb\n');
    const input = { file_path: made, content: 'hi\n', others: [{ file_path: changed, old_string: 'a\nb\n', new_string: 'a\nc\n' }, { file_path: `${made}.2`, content: 'yo\n' }] };
    assert.deepEqual(await wholeOf('Write', input), { text: `${made}\n\n+hi\n\n${changed}\n\n a\n-b\n+c\n \n\n${made}.2\n\n+yo`, whole: true });
  });

  it('has nothing for an answered request, an unknown one or an unknown session', async () => {
    const { manager, id } = await asking('Bash', { command: 'ls' });
    assert.equal(manager.wholeRequest(id, 'nope'), null);
    assert.equal(manager.wholeRequest('nobody', 'r1'), null);
    manager.answer(id, 'r1', 'allow');
    assert.equal(manager.wholeRequest(id, 'r1'), null);
    await manager.shutdown();
  });

  it('leaves a question and an elicitation to their prompt, which is never cut', async () => {
    const { manager, id } = await asking('AskUserQuestion', { questions: [{ question: 'Which?', header: 'h', options: [{ label: 'a', description: '' }] }] });
    assert.equal(manager.wholeRequest(id, 'r1'), null);
    await manager.shutdown();
    const other = await asking('Bash', { command: 'ls' });
    other.fake.handlers.onMessage({ type: 'control_request', request_id: 'e1', request: { subtype: 'elicitation', mcp_server_name: 'docker', message: 'Sure?' } });
    assert.equal(other.manager.wholeRequest(other.id, 'e1'), null);
    await other.manager.shutdown();
  });
});

describe('keys asked with os-secret', () => {
  async function toAsk() {
    const changed: string[] = [];
    const store = new SecretStore((id) => { changed.push(id); });
    const context = setup({}, undefined, undefined, undefined, undefined, { secrets: { store, env: (id) => ({ OPEN_SPACE_SECRETS: `http://x/secrets/${id}/k` }) } });
    await context.manager.init();
    const { id } = await context.manager.create({ cwd: projectA(), text: 'deploy' });
    const fake = context.processes[0];
    fake.feed('simple-turn', 0, 3);
    return { ...context, id, fake, store, changed };
  }

  it('gives the session its address, waits for the user, then goes on with the names given only', async () => {
    const { find, id, fake, manager, store, attention, messages } = await toAsk();
    assert.equal(fake.launch.env?.OPEN_SPACE_SECRETS, `http://x/secrets/${id}/k`);
    const asked = manager.askSecrets(id, ['GEMINI_KEY'], 'the Gemini API');
    const prompt = find(id).permissions[0];
    assert.equal(find(id).state, 'perm');
    assert.deepEqual(prompt.secrets, ['GEMINI_KEY']);
    assert.deepEqual(attention.at(-1), ['question', id]);
    manager.giveSecrets(id, prompt.requestId, [{ name: 'GEMINI_KEY', value: 'gm-123' }]);
    assert.deepEqual(await asked, ['GEMINI_KEY']);
    assert.equal(find(id).state, 'work');
    assert.deepEqual(find(id).secrets, ['GEMINI_KEY']);
    assert.equal(store.get(id, 'GEMINI_KEY'), 'gm-123');
    assert.ok(!JSON.stringify(messages).includes('gm-123'), 'the value never goes to the page nor the thread');
    await manager.shutdown();
  });

  it('says no when refused or when the turn ends, refuses outside a turn, and forgets the keys with the session', async () => {
    const { id, fake, manager, store, find } = await toAsk();
    const refused = manager.askSecrets(id, ['A'], '');
    manager.answer(id, find(id).permissions[0].requestId, 'deny');
    assert.equal(await refused, null);
    const cut = manager.askSecrets(id, ['B'], '');
    fake.feed('simple-turn', 3);
    assert.equal(await cut, null);
    await assert.rejects(manager.askSecrets(id, ['C'], ''), /pendant un tour/);
    manager.giveSecrets(id, undefined, [{ name: 'TOKEN', value: 't' }]);
    assert.deepEqual(find(id).secrets, ['TOKEN']);
    await manager.forget(id);
    assert.deepEqual(store.names(id), []);
    await manager.shutdown();
  });
});

describe('the usage limit', () => {
  const RESET = 1794002400_000;
  const RESUME = /^La limite est repartie à zéro: reprends où tu en étais\./;
  const sentTo = (processes: FakeProcess[]) => processes.flatMap((process) => process.sent);

  it('pauses until the reset, keeps what is sent meanwhile, then its timer resumes with the queue after it', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      let clock = RESET - 2 * 3_600_000;
      const { manager, processes, find, states } = setup({}, undefined, () => clock);
      await manager.init();
      const { id } = await manager.create({ cwd: projectA(), text: 'go' });
      processes[0].feed('rate-limit-hit');
      assert.equal(find(id).pausedUntil, RESET);
      assert.equal(states(id).at(-1), 'wait');
      manager.send(id, 'and then this');
      assert.deepEqual(sentTo(processes).length, 1, 'nothing reaches Claude during the pause');
      assert.deepEqual(find(id).queued?.map((message) => message.text), ['and then this']);
      clock = RESET + 59_000;
      mock.timers.tick(2 * 3_600_000 + 59_000);
      assert.equal(sentTo(processes).length, 1, 'not before a minute past the reset');
      clock = RESET + 60_000;
      mock.timers.tick(1_000);
      const last = sentTo(processes).at(-1) ?? '';
      assert.match(last, RESUME);
      assert.match(last, /\n\nand then this$/);
      assert.equal(find(id).pausedUntil, undefined);
      assert.equal(find(id).queued, undefined);
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('resumes once only when the limit is hit again during the pause, and tells the wake-ups it had planned', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/loop check the deploy' });
    processes[0].handlers.onMessage({ type: 'assistant', parent_tool_use_id: null, message: { content: [{ type: 'tool_use', id: 'w1', name: 'ScheduleWakeup', input: { delaySeconds: 1200, prompt: '/loop check the deploy', reason: 'r' } }] } });
    processes[0].handlers.onMessage({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'w1', content: 'ok' }] } });
    processes[0].feed('rate-limit-hit', 1);
    processes[0].feed('rate-limit-hit', 1);
    assert.equal(find(id).pausedUntil, RESET);
    assert.equal(find(id).pausedCrons, 1);
    // the process went away during the pause, and its wake-ups with it
    processes[0].exit(0, null, '');
    manager.resumeNow(id);
    manager.resumeNow(id);
    const resumes = sentTo(processes).filter((text) => RESUME.test(text));
    assert.equal(resumes.length, 1);
    assert.match(resumes[0], /Tu avais 1 réveil prévu \(CronCreate, \/loop\): recrée ceux qui servent encore\.$/);
    await manager.shutdown();
  });

  it('resumes at once after a restart when the reset is past', async () => {
    let clock = RESET - 3_600_000;
    const first = setup({}, undefined, () => clock);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'go' });
    first.processes[0].feed('rate-limit-hit');
    first.manager.send(id, 'queued before the restart');
    await first.manager.shutdown();
    clock = RESET + 120_000;
    const second = setup({}, first.dataDir, () => clock);
    await second.manager.init();
    const last = sentTo(second.processes).at(-1) ?? '';
    assert.match(last, RESUME);
    assert.match(last, /queued before the restart$/);
    assert.equal(second.find(id).pausedUntil, undefined);
    await second.manager.shutdown();
  });

  it('keeps the pause across a restart while the reset is ahead', async () => {
    const clock = RESET - 3_600_000;
    const first = setup({}, undefined, () => clock);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'go' });
    first.processes[0].feed('rate-limit-hit');
    await first.manager.shutdown();
    const second = setup({}, first.dataDir, () => clock);
    await second.manager.init();
    assert.equal(second.find(id).pausedUntil, RESET);
    assert.equal(second.processes.length, 0);
    await second.manager.shutdown();
  });

  it('resumes at once when the user asks, and sends the queue with it', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    manager.send(id, 'now please');
    manager.resumeNow(id);
    assert.match(sentTo(processes).at(-1) ?? '', /^La limite est repartie à zéro[\s\S]*\n\nnow please$/);
    assert.equal(find(id).pausedUntil, undefined);
    await manager.shutdown();
  });

  it('asks for no wake-up again when its process lived through the pause', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/loop check the deploy' });
    processes[0].handlers.onMessage({ type: 'assistant', parent_tool_use_id: null, message: { content: [{ type: 'tool_use', id: 'w1', name: 'ScheduleWakeup', input: { delaySeconds: 1200, prompt: '/loop check the deploy', reason: 'r' } }] } });
    processes[0].handlers.onMessage({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'w1', content: 'ok' }] } });
    processes[0].feed('rate-limit-hit', 1);
    manager.resumeNow(id);
    assert.equal(sentTo(processes).at(-1), 'La limite est repartie à zéro: reprends où tu en étais.');
    await manager.shutdown();
  });

  it('is lifted by a turn that went through meanwhile, which resumes the work the limit cut', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    processes[0].feed('simple-turn');
    assert.equal(find(id).pausedUntil, undefined);
    assert.match(sentTo(processes).at(-1) ?? '', RESUME);
    await manager.shutdown();
  });

  it('is lifted when the session is closed, and what it queued leaves with the next message', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    manager.send(id, 'queued');
    await manager.close(id);
    assert.equal(find(id).pausedUntil, undefined);
    manager.send(id, 'back');
    assert.equal(sentTo(processes).at(-1), 'queued\n\nback');
    await manager.shutdown();
  });

  it('sends no resume before a /clear queued during the pause', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    manager.send(id, '/clear');
    manager.resumeNow(id);
    assert.equal(sentTo(processes).at(-1), '/clear');
    assert.equal(sentTo(processes).filter((text) => RESUME.test(text)).length, 0);
    assert.equal(find(id).queued, undefined);
    await manager.shutdown();
  });

  it('pauses again for a minute when no process can start at the reset', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes, find } = setup({ maxLive: 1 }, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    processes[0].exit(0, null, '');
    await manager.create({ cwd: projectA(), text: 'busy elsewhere' });
    manager.resumeNow(id);
    assert.equal(processes.length, 2);
    assert.equal(find(id).pausedUntil, clock);
    assert.equal(find(id).queued, undefined);
    await manager.shutdown();
  });

  it('stops a trigger’s time cap during the pause', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      let clock = RESET - 2 * 3_600_000;
      const { manager, processes, find } = setup({}, undefined, () => clock);
      await manager.init();
      const { id } = await manager.create({ cwd: projectA() }, { trigger: { id: 'abcdef1234', name: 'Nightly' }, caps: { cost: 0, minutes: 30 } });
      manager.send(id, 'go');
      clock += 10 * 60_000;
      mock.timers.tick(10 * 60_000);
      processes[0].feed('rate-limit-hit');
      clock += 60 * 60_000;
      mock.timers.tick(60 * 60_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.notEqual(find(id).state, 'closed', 'the pause is not time worked');
      manager.resumeNow(id);
      clock += 19 * 60_000;
      mock.timers.tick(19 * 60_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.notEqual(find(id).state, 'closed');
      clock += 2 * 60_000;
      mock.timers.tick(2 * 60_000);
      for (let i = 0; i < 5; i++) await new Promise((resolve) => setImmediate(resolve));
      assert.equal(find(id).state, 'closed');
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('waits five hours when the reset is unknown', async () => {
    const clock = RESET - 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit', 2);
    assert.equal(find(id).pausedUntil, clock + 5 * 3_600_000);
    await manager.shutdown();
  });

  it('waits a quarter of an hour when the reset it is given has already passed', async () => {
    const clock = RESET + 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    assert.equal(find(id).pausedUntil, clock + 15 * 60_000);
    await manager.shutdown();
  });

  it('keeps a trigger’s run open through the pause, and tells no one it finished', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const clock = RESET - 2 * 3_600_000;
      const { manager, processes, find, attention } = setup({}, undefined, () => clock);
      await manager.init();
      const { id } = await manager.create({ cwd: projectA() }, { trigger: { id: 'abcdef1234', name: 'Nightly' } });
      manager.send(id, 'go');
      processes[0].feed('rate-limit-hit');
      mock.timers.tick(60 * 60_000 + 1_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.notEqual(find(id).state, 'closed');
      assert.deepEqual(attention.filter(([kind, session]) => kind === 'finished' && session === id), []);
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('takes the five-hour reset of the last usage known when the limit does not say it', async () => {
    const clock = 1792149600_000 - 3_600_000;
    const { manager, processes, find } = setup({}, undefined, () => clock);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'ping' });
    processes[0].feed('simple-turn');
    manager.send(id, 'again');
    processes[0].feed('rate-limit-hit', 2);
    assert.equal(find(id).pausedUntil, 1792149600_000);
    await manager.shutdown();
  });
});

describe('process life cycle', () => {
  it('turns a crash into an error with the stderr tail, and restarts with --resume once the conversation exists', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].feed('simple-turn', 0, 3);
    processes[0].exit(2, null, 'line one\nAPI error: overloaded\n');
    assert.equal(find(id).state, 'error');
    assert.match(find(id).error ?? '', /overloaded/);
    manager.send(id, 'again');
    assert.equal(processes.length, 2);
    assert.equal(processes[1].launch.resume, true);
    assert.equal(find(id).state, 'starting');
    assert.equal(find(id).error, undefined);
    await manager.shutdown();
  });

  it('keeps using --session-id when the first process died before init (nothing to resume)', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].exit(1, null, 'cannot start');
    manager.send(id, 'retry');
    assert.equal(processes[1].launch.resume, false);
    await manager.shutdown();
  });

  it('close() stops the process at once and marks the session closed; the next message resumes it', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].feed('simple-turn');
    await manager.close(id);
    assert.deepEqual(processes[0].stopCalls, [0]);
    assert.equal(find(id).state, 'closed');
    manager.send(id, 'back');
    assert.equal(processes[1].launch.resume, true);
    await manager.shutdown();
  });

  it('closing a session without a process just marks it closed', async () => {
    const { manager, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    await manager.close(id);
    assert.equal(find(id).state, 'closed');
    await manager.shutdown();
  });

  it('releases the process after the idle delay but stays waiting; the next message respawns it', async () => {
    const { manager, processes, find } = setup({ idleMs: 30 });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].feed('simple-turn');
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(processes[0].alive, false);
    assert.equal(find(id).state, 'wait');
    manager.send(id, 'more');
    assert.equal(processes.length, 2);
    assert.equal(processes[1].launch.resume, true);
    await manager.shutdown();
  });

  it('turns Remote Control back on after a restart of the server, on the same session of claude.ai, and ends it for good when closed', async () => {
    const first = setup();
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA() });
    await first.manager.remoteControl(id, true);
    assert.equal(first.processes[0].controls.find((request) => request.subtype === 'remote_control')?.keep_session_on_exit, true);
    assert.equal(first.find(id).remoteSession, 'cse_test');
    await first.manager.shutdown();
    const second = setup({}, first.dataDir);
    await second.manager.init();
    await new Promise((resolve) => setTimeout(resolve, 20));
    const reattach = second.processes[0]?.controls.find((request) => request.subtype === 'remote_control');
    assert.equal(reattach?.reattach_session_id, 'cse_test', 'the same conversation on the phone');
    assert.equal(second.find(id).remote?.url, 'https://claude.ai/code/session_test');
    await second.manager.close(id);
    assert.deepEqual(second.processes[0].remoteCalls, [true, false], 'closed: Remote Control ends too');
    assert.equal(second.find(id).remoteSession, undefined);
    await second.manager.shutdown();
  });

  it('keeps a waiting session at work and its process alive while a command runs in the background, then lets it go', async () => {
    const { manager, processes, find } = setup({ idleMs: 30 });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'render the videos' });
    processes[0].feed('bash-background', 0, 11);
    assert.equal(find(id).state, 'wait');
    assert.deepEqual(find(id).background, [{ id: 'brd1kvdrn', description: 'Run a 12-second background sleep then echo finished', kind: 'shell' }]);
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(processes[0].alive, true, 'its end has to wake the session up');
    processes[0].feed('bash-background', 11);
    assert.equal(find(id).background, undefined);
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(processes[0].alive, false, 'released once idle');
    await manager.shutdown();
  });

  it('stops a background command when asked, and only one the session told of', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'sleep in the background' });
    processes[0].feed('bash-stop-task', 0, 11);
    // the fixture's rate_limit_event asks get_usage for the header's usage
    const stops = () => processes[0].controls.filter((request) => request.subtype !== 'get_usage');
    await manager.stopTask(id, 'not-a-task');
    assert.deepEqual(stops(), [], 'an id the session never told of goes nowhere');
    await manager.stopTask(id, 'bgj07aynt');
    assert.deepEqual(stops(), [{ subtype: 'stop_task', task_id: 'bgj07aynt' }]);
    processes[0].feed('bash-stop-task', 11, 14);
    assert.equal(find(id).background, undefined);
    await manager.shutdown();
  });

  it('does not wake a released session up to stop a command that died with its process', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'sleep in the background' });
    processes[0].feed('bash-stop-task', 0, 11);
    processes[0].exit(0, null, '');
    await manager.stopTask(id, 'bgj07aynt');
    assert.equal(processes.length, 1, 'no new process');
    assert.deepEqual(processes[0].controls.filter((request) => request.subtype !== 'get_usage'), []);
    await manager.shutdown();
  });

  it('keeps the process of a session waiting for its /loop to wake it up', async () => {
    const { manager, processes, find } = setup({ idleMs: 30 });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: '/loop check the deploy' });
    processes[0].handlers.onMessage({ type: 'assistant', parent_tool_use_id: null, message: { content: [{ type: 'tool_use', id: 'w1', name: 'ScheduleWakeup', input: { delaySeconds: 1200, prompt: '/loop check the deploy', reason: 'r' } }] } });
    processes[0].handlers.onMessage({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'w1', content: 'ok' }] } });
    processes[0].feed('simple-turn');
    assert.equal(find(id).state, 'wait');
    assert.equal(find(id).scheduled, 1);
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(processes[0].alive, true, 'the wake-up lives in the process');
    await manager.shutdown();
  });

  it('keeps the process of a session under Remote Control, started without a message, and lets it go once turned off', async () => {
    const { manager, processes, find } = setup({ idleMs: 30 });
    await manager.init();
    const { id, name } = await manager.create({ cwd: projectA() });
    manager.setTags(id, ['Création vidéos']);
    await manager.remoteControl(id, true);
    assert.equal(processes.length, 1);
    assert.deepEqual(processes[0].remoteTitles, [`Création vidéos - ${name}`], 'titled by what it is about, then who');
    assert.deepEqual(processes[0].sent, [], 'no message is needed to reach it from the phone');
    assert.deepEqual(find(id).remote, { url: 'https://claude.ai/code/session_test', state: 'connecting' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'bridge_state', state: 'connected' });
    assert.equal(find(id).remote?.state, 'connected');
    processes[0].feed('simple-turn');
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(processes[0].alive, true, 'not released while idle');
    await manager.remoteControl(id, false);
    assert.deepEqual(processes[0].remoteCalls, [true, false]);
    assert.equal(find(id).remote, undefined);
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(processes[0].alive, false);
    await manager.shutdown();
  });

  it('changes the model and the effort at once, and launches with them afterwards', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), model: 'opus', text: 'hello' });
    await manager.tune(id, { model: 'sonnet', effort: 'high' });
    assert.deepEqual(processes[0].controls, [{ subtype: 'set_model', model: 'sonnet' }, { subtype: 'apply_flag_settings', settings: { effortLevel: 'high' } }]);
    assert.equal(find(id).model, 'sonnet');
    assert.equal(find(id).effort, 'high');
    await manager.tune(id, { model: '', effort: '' });
    assert.deepEqual(processes[0].controls.slice(2), [{ subtype: 'set_model', model: 'default' }, { subtype: 'apply_flag_settings', settings: { effortLevel: null } }]);
    await manager.tune(id, { effort: 'max' });
    await manager.close(id);
    manager.send(id, 'again');
    assert.equal(processes[1].launch.effort, 'max');
    assert.equal(processes[1].launch.model, '');
    await manager.shutdown();
  });

  it('starts a session with the effort and ultracode chosen in the launcher', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), model: 'opus', effort: 'xhigh', ultracode: true, text: 'hello' });
    assert.equal(processes[0].launch.effort, 'xhigh');
    assert.equal(processes[0].launch.ultracode, true);
    assert.equal(find(id).ultracode, true);
    await manager.shutdown();
  });

  it('starts in fast mode, turns it off and on at once, says why Claude Code does not serve it, and stays as it was when refused', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), model: 'opus', fastMode: true, text: 'hello' });
    assert.equal(processes[0].launch.fastMode, true);
    assert.equal(find(id).fastMode, true);
    const turn = (state: string, reason?: string) => processes.at(-1)!.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5, fast_mode_state: state, ...(reason ? { fast_mode_disabled_reason: reason } : {}) });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id, fast_mode_state: 'off', fast_mode_disabled_reason: 'extra_usage_disabled' });
    assert.equal(find(id).fastModeBlocked, 'extra_usage_disabled');
    turn('on');
    assert.equal(find(id).fastModeBlocked, undefined);
    turn('cooldown');
    assert.equal(find(id).fastModeBlocked, 'cooldown');
    await manager.tune(id, { fastMode: false });
    assert.deepEqual(processes[0].controls.at(-1), { subtype: 'apply_flag_settings', settings: { fastMode: false } });
    assert.equal(find(id).fastMode, undefined);
    assert.equal(find(id).fastModeBlocked, undefined, 'off: nothing to explain');
    turn('off', 'sdk_opt_in_required');
    assert.equal(find(id).fastModeBlocked, undefined);
    await manager.tune(id, { fastMode: true });
    assert.deepEqual(processes[0].controls.at(-1), { subtype: 'apply_flag_settings', settings: { fastMode: true } });
    processes[0].refused.add('apply_flag_settings');
    await assert.rejects(manager.tune(id, { fastMode: false }));
    assert.equal(find(id).fastMode, true);
    await manager.shutdown();
  });

  it('turns ultracode on at once, launches with it afterwards, changes the permission mode, and stays off when Claude Code refuses ultracode', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), model: 'opus', text: 'hello' });
    await manager.tune(id, { ultracode: true });
    assert.deepEqual(processes[0].controls, [{ subtype: 'apply_flag_settings', settings: { ultracode: true } }]);
    assert.equal(find(id).ultracode, true);
    await manager.close(id);
    manager.send(id, 'again');
    assert.equal(processes[1].launch.ultracode, true);
    await manager.tune(id, { ultracode: false });
    assert.equal(find(id).ultracode, undefined);
    await manager.tune(id, { permissionMode: 'plan' });
    assert.deepEqual(processes[1].controls.at(-1), { subtype: 'set_permission_mode', mode: 'plan' });
    assert.equal(find(id).permissionMode, 'plan');
    processes[1].refused.add('apply_flag_settings');
    await assert.rejects(manager.tune(id, { ultracode: true }));
    assert.equal(find(id).ultracode, undefined);
    await manager.shutdown();
  });

  it('probes the commands of each session folder and the models, before any message', async () => {
    const probed: string[] = [];
    const probe: CatalogProbe = (cwd) => {
      probed.push(cwd);
      return Promise.resolve({
        commands: cwd === projectA() ? [{ name: 'pr', description: 'Open a pull request' }, { name: 'compact' }] : [{ name: 'compact' }],
        models: [{ value: 'default', label: 'Default', efforts: ['low', 'high'] }],
      });
    };
    const { manager, messages, processes } = setup({}, undefined, undefined, undefined, probe);
    await manager.init();
    await manager.create({ cwd: projectA() });
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(processes.length, 0, 'no session process for it');
    assert.deepEqual(manager.getFolderCommands()[projectA()]?.map((command) => command.name), ['pr', 'compact']);
    assert.deepEqual(manager.getCommands().map((command) => command.name), ['compact'], 'the commands of no folder come from the home folder');
    assert.deepEqual(manager.getModels().map((model) => model.value), ['default']);
    assert.ok(messages.some((message) => message.t === 'folderCommands' && message.cwd === projectA()));
    assert.ok(probed.includes(projectA()));
    await manager.shutdown();
  });

  it('asks a sleeping session’s Claude Code about its MCP servers, without a message, then lets the process go', async () => {
    const { manager, processes } = setup({ idleMs: 30 });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    assert.deepEqual(await manager.inspect(id, 'mcp'), { view: 'mcp', servers: [{ name: 'docs', state: 'connected', source: 'project', transport: 'stdio', tools: 1 }] });
    assert.equal(processes.length, 1);
    assert.deepEqual(processes[0].sent, []);
    assert.equal(await manager.mcpAction(id, 'docs', 'authenticate'), 'https://auth.example.com/sign-in');
    assert.equal(await manager.mcpAction(id, 'docs', 'disable'), null);
    assert.deepEqual(processes[0].controls.map((request) => request.subtype), ['mcp_status', 'mcp_authenticate', 'mcp_toggle']);
    assert.equal(processes[0].controls[2].enabled, false);
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(processes[0].alive, false, 'released once idle');
    await manager.shutdown();
  });

  it('never releases a session that is working', async () => {
    const { manager, processes } = setup({ idleMs: 30 });
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'hi' });
    await new Promise((resolve) => setTimeout(resolve, 120));
    assert.equal(processes[0].alive, true);
    await manager.shutdown();
  });

  it('refuses to run more live processes than the limit while they all work', async () => {
    const { manager } = setup({ maxLive: 2 });
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'one' });
    await manager.create({ cwd: projectA(), text: 'two' });
    await assert.rejects(manager.create({ cwd: projectA(), text: 'three' }), /Trop de sessions au travail/);
    assert.equal(manager.list().length, 2);
    await manager.shutdown();
  });

  it('at the limit, lets go the process of the session waiting the longest, and none at work', async () => {
    let clock = 1_000;
    const { manager, processes, find } = setup({ maxLive: 2 }, undefined, () => clock);
    await manager.init();
    const done = (process: FakeProcess) => {
      process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: `c${processes.indexOf(process)}` });
      process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
    };
    const first = await manager.create({ cwd: projectA(), text: 'one' });
    const second = await manager.create({ cwd: projectA(), text: 'two' });
    done(processes[0]);
    clock += 1_000;
    done(processes[1]);
    await manager.create({ cwd: projectA(), text: 'three' });
    assert.equal(processes[0].alive, false, 'waiting the longest: released');
    assert.equal(processes[1].alive, true);
    assert.equal(find(first.id).state, 'wait');
    manager.send(second.id, 'more');
    await assert.rejects(manager.create({ cwd: projectA(), text: 'four' }), /Trop de sessions au travail/, 'the other two work');
    await manager.shutdown();
  });

  it('counts the places left for the waiting runs, letting go as many idle processes as they ask for', async () => {
    let clock = 1_000;
    const { manager, processes } = setup({ maxLive: 3 }, undefined, () => clock);
    await manager.init();
    const done = (process: FakeProcess) => {
      process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: `c${processes.indexOf(process)}` });
      process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
    };
    for (const text of ['one', 'two', 'three']) await manager.create({ cwd: projectA(), text });
    assert.equal(manager.roomFor(1), 0, 'all three at work: nothing to let go');
    done(processes[0]);
    clock += 1_000;
    done(processes[1]);
    assert.equal(manager.roomFor(1), 1);
    assert.deepEqual(processes.map((process) => process.alive), [false, true, true], 'one asked for: only the longest waiting goes');
    assert.equal(manager.roomFor(2), 2);
    assert.deepEqual(processes.map((process) => process.alive), [false, false, true], 'the one at work stays');
    assert.equal(manager.roomFor(3), 2);
    await manager.shutdown();
  });

  /** A manager and the queue of the runs and pipeline agents, wired as server/index.ts does. */
  async function sharing(maxLive: number) {
    let clock = 1_000;
    const made = setup({ maxLive }, undefined, () => clock);
    await made.manager.init();
    const live = made.manager;
    const seats = new Seats({ free: (wanted) => live.sharedRoomFor(wanted), places: () => sharedPlaces(made.config.maxLive), limitMs: 60_000, timedOut: () => 'no place', everyMs: 0 });
    let started = 0;
    const run = async () => {
      const release = await seats.take();
      await live.create({ cwd: projectA(), text: 'run' });
      started++;
      release();
    };
    const done = (process: FakeProcess) => {
      clock += 1_000;
      process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: `c${made.processes.indexOf(process)}` });
      process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
    };
    const byHand = () => live.create({ cwd: projectA(), text: 'by hand' });
    const running = () => made.processes.filter((process) => process.alive).length;
    return { ...made, seats, run, done, byHand, running, started: () => started };
  }

  it('frees enough idle sessions at once for one opened by hand after the limit was lowered', async () => {
    const { manager, config, processes, byHand, done, running } = await sharing(12);
    for (let each = 0; each < 6; each++) { await byHand(); done(processes.at(-1)!); }
    config.maxLive = 3;
    await byHand();
    assert.equal(running(), 3);
    await manager.shutdown();
  });

  it('keeps two places for the sessions opened by hand: a run waits, they still start', async () => {
    const { manager, seats, run, byHand, running, started } = await sharing(5);
    for (let each = 0; each < 3; each++) await run();
    run();
    assert.equal(seats.waiting, 1);
    await byHand();
    await byHand();
    assert.equal(running(), 5);
    assert.equal(started(), 3, 'the run still waits');
    seats.stop();
    await manager.shutdown();
  });

  it('hands the place over once the limit is raised, and stops nobody once it is lowered', async () => {
    const { manager, config, seats, run, running, started } = await sharing(5);
    for (let each = 0; each < 3; each++) await run();
    const waiting = run();
    seats.check();
    assert.equal(started(), 3);
    config.maxLive = 6;
    seats.check();
    await waiting;
    assert.equal(started(), 4);
    for (let each = 0; each < 2; each++) { config.maxLive = 8; await run(); }
    config.maxLive = 3;
    run();
    seats.check();
    assert.equal(running(), 6, 'none at work is stopped');
    assert.equal(seats.waiting, 1);
    seats.stop();
    await manager.shutdown();
  });

  it('lets no idle session go for a run when that would not free it a place', async () => {
    const { manager, processes, seats, run, byHand, done } = await sharing(5);
    for (let each = 0; each < 3; each++) await run();
    await byHand();
    await byHand();
    done(processes[3]);
    done(processes[4]);
    assert.equal(manager.sharedRoomFor(1), -2);
    assert.deepEqual(processes.map((process) => process.alive), [true, true, true, true, true]);
    done(processes[0]);
    assert.equal(manager.sharedRoomFor(1), 1, 'three idle ones gone: one place under the shared three');
    assert.equal(processes.filter((process) => process.alive).length, 2);
    seats.stop();
    await manager.shutdown();
  });

  it('gives the state of one session without copying them all', async () => {
    const { manager } = setup();
    await manager.init();
    const session = await manager.create({ cwd: projectA(), text: 'go' });
    const { state } = manager.list().find((each) => each.id === session.id)!;
    let copies = 0;
    const kept = manager['session'](session.id);
    const copy = kept.snapshot.bind(kept);
    kept.snapshot = () => { copies++; return copy(); };
    assert.equal(manager.stateOf(session.id), state);
    assert.equal(manager.stateOf('nobody'), null);
    assert.equal(copies, 0);
    await manager.shutdown();
  });

  it('says which session a message would have to start: not one whose process is there, one the limit paused, nor one gone', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const session = await manager.create({ cwd: projectA(), text: 'go' });
    assert.equal(manager.sleeps(session.id), false);
    processes[0].exit(0, null, '');
    assert.equal(manager.sleeps(session.id), true);
    assert.equal(manager.sleeps('nobody'), false);
    const paused = await manager.create({ cwd: projectA(), text: 'go' });
    processes[1].exit(0, null, '');
    manager['session'](paused.id).pause(Date.now() + 60_000);
    assert.equal(manager.sleeps(paused.id), false, 'its message waits in its own queue');
    await manager.shutdown();
  });

  it('keeps what is sent to a held queue for the next start, without a process', async () => {
    const dataDir = path.join(base, 'data-held');
    const { manager, processes } = setup({}, dataDir);
    await manager.init();
    const session = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].exit(0, null, '');
    manager.holdQueue(session.id);
    manager.holdQueue('nobody');
    manager.send(session.id, 'not yet');
    assert.equal(processes.length, 1);
    await manager.shutdown();
    const again = setup({}, dataDir);
    await again.manager.init();
    assert.deepEqual(again.find(session.id).queued?.map((message) => message.text), ['not yet']);
    await again.manager.shutdown();
  });

  it('puts a session an automaton started to rest once its turn is done, frees its place, and wakes it on a message', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const rested: string[] = [];
      const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { onRestedAlone: (id) => rested.push(id) });
      await manager.init();
      const done = (process: FakeProcess) => {
        process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: `c${processes.indexOf(process)}` });
        process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Tasks made.', duration_ms: 5 });
      };
      const spawned = await manager.create({ cwd: projectA(), text: 'make the tasks' }, { spawned: true, spawnedBy: 'run1', afterwards: 'hide' });
      assert.deepEqual([find(spawned.id).spawnedBy, find(spawned.id).restWhenDone, find(spawned.id).hidden], ['run1', true, true]);
      const kept = await manager.create({ cwd: projectA(), text: 'side task' }, { spawned: true, spawnedBy: 'me', afterwards: 'keep' });
      done(processes[0]);
      done(processes[1]);
      mock.timers.tick(4_000);
      assert.equal(find(spawned.id).resting, undefined, 'a moment first, for the bots to tell it finished');
      mock.timers.tick(1_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.equal(find(spawned.id).resting, true);
      mock.timers.tick(5_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.equal(processes[0].alive, false, 'its place is free');
      assert.deepEqual(rested, [spawned.id]);
      assert.notEqual(find(kept.id).resting, true, 'one kept stays as any session');
      manager.takeOver(spawned.id);
      assert.deepEqual([find(spawned.id).restWhenDone, find(spawned.id).hidden], [undefined, undefined], 'written to from the page: shown, and followed');
      manager.send(spawned.id, 'one more thing');
      assert.equal(processes.length, 3, 'a message wakes it up');
      done(processes[2]);
      mock.timers.tick(5_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.notEqual(find(spawned.id).resting, true, 'the user follows it now');
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('keeps a session that closes when done awake while a new turn came, or something is left for the user', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const { manager, processes, find } = setup();
      await manager.init();
      const done = (process: FakeProcess) => {
        process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: 'c0' });
        process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
      };
      const { id } = await manager.create({ cwd: projectA(), text: 'go' }, { spawned: true, spawnedBy: 'run1', afterwards: 'close' });
      done(processes[0]);
      manager.setPending(id, ['A key to give']);
      mock.timers.tick(5_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.notEqual(find(id).resting, true, 'a pending line keeps it');
      manager.setPending(id, []);
      done(processes[0]);
      manager.send(id, 'again');
      mock.timers.tick(5_000);
      await new Promise((resolve) => setImmediate(resolve));
      assert.notEqual(find(id).resting, true, 'a turn since keeps it');
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('interrupt() reaches the process only while a turn is running', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    manager.interrupt(id);
    assert.equal(processes.length, 0);
    manager.send(id, 'work');
    manager.interrupt(id); // still starting: nothing to interrupt yet
    assert.equal(processes[0].interrupts, 0);
    processes[0].feed('simple-turn', 0, 3);
    manager.interrupt(id);
    assert.equal(processes[0].interrupts, 1);
    await manager.shutdown();
  });

  it('refuses to create a session or start a process once shutdown has begun', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA() });
    const stopping = manager.shutdown();
    await assert.rejects(manager.create({ cwd: projectA(), text: 'late' }), /s’arrête/);
    assert.throws(() => manager.send(id, 'late'), /s’arrête/);
    await stopping;
    assert.equal(processes.length, 0);
  });

  it('shutdown stops every process; working sessions come back closed, waiting ones still waiting', async () => {
    const context = setup();
    await context.manager.init();
    const working = await context.manager.create({ cwd: projectA(), text: 'long task' });
    const waiting = await context.manager.create({ cwd: path.join(root, 'project-b'), text: 'quick' });
    context.processes[1].feed('simple-turn');
    await context.manager.shutdown();
    assert.ok(context.processes.every((p) => !p.alive));
    const restarted = setup({}, context.dataDir);
    await restarted.manager.init();
    assert.equal(restarted.find(working.id).state, 'closed');
    assert.equal(restarted.find(waiting.id).state, 'wait');
    await restarted.manager.shutdown();
  });
});

describe('persistence and resynchronisation', () => {
  it('a restart loses the pictures and files of the queued messages: the thread says so, a message left with nothing is dropped', async () => {
    const dataDir = path.join(base, `data-queued-files-${++counter}`);
    const first = setup({}, dataDir);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    const image = { mediaType: 'image/png' as const, data: Buffer.from('a picture').toString('base64') };
    first.manager.send(id, '', [image]);
    first.manager.send(id, 'regarde ça', [image]);
    assert.deepEqual(first.find(id).queued?.map(({ text, images }) => ({ text, images })), [{ text: '', images: 1 }, { text: 'regarde ça', images: 1 }]);
    await first.manager.shutdown();
    const second = setup({}, dataDir);
    await second.manager.init();
    assert.deepEqual(second.find(id).queued?.map(({ text, images }) => ({ text, images })), [{ text: 'regarde ça', images: undefined }]);
    const notes = second.messages.flatMap((message) => (message.t === 'ev' && message.sessionId === id && message.ev.k === 'note' ? [message.ev.text] : []));
    assert.ok(notes.includes(st.sessions.queuedAttachmentsLost(2)), notes.join(' | '));
    await second.manager.shutdown();
  });

  it('restores names and logs after a restart', async () => {
    const first = setup();
    await first.manager.init();
    const { id, name } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.processes[0].feed('simple-turn');
    await first.manager.shutdown();
    const second = setup({}, first.dataDir);
    await second.manager.init();
    assert.equal(second.find(id).name, name);
    assert.equal(second.find(id).turns, 1);
    assert.ok(second.manager.logSince(id, 0).events.length >= 5);
    await second.manager.shutdown();
  });

  it('marks a session found in a running state as closed (its process died with the server)', async () => {
    const first = setup();
    mock.timers.enable({ apis: ['setTimeout'] });
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.processes[0].feed('simple-turn', 0, 3);
    for (let second = 0; second < 6; second++) {
      await new Promise((resolve) => setImmediate(resolve));
      mock.timers.tick(1_000);
    }
    mock.timers.reset();
    await new Promise((resolve) => setTimeout(resolve, 100)); // the debounced save writes the "work" state; no shutdown() = a crash
    const second = setup({}, first.dataDir);
    await second.manager.init();
    assert.equal(second.find(id).state, 'closed');
    assert.equal(second.find(id).resumable, true);
    assert.equal((await second.manager.readLog(id, 0)).events.at(-1)?.ev.k, 'state');
    await second.manager.shutdown();
    await first.manager.shutdown();
  });

  it('serves the log after a sequence number and keeps numbering across restarts', async () => {
    const first = setup();
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'hi' });
    first.processes[0].feed('simple-turn');
    const all = first.manager.logSince(id, 0);
    assert.deepEqual(all.events.map((e) => e.seq), all.events.map((_, i) => i + 1));
    const tail = first.manager.logSince(id, 3);
    assert.deepEqual(tail.events.map((e) => e.seq), all.events.slice(3).map((e) => e.seq));
    assert.equal(tail.truncated, false);
    await first.manager.shutdown();

    const second = setup({}, first.dataDir);
    await second.manager.init();
    second.manager.send(id, 'again');
    const last = second.manager.logSince(id, 0).events.at(-1);
    assert.ok(last && last.seq > all.events.length);
    await second.manager.shutdown();
  });

  it('keeps a session’s provider, its agents’ conversations and what each has seen, and drops invalid ones', async () => {
    const context = setup();
    mkdirSync(context.dataDir, { recursive: true });
    const base = { cwd: projectA(), state: 'wait', model: '', turns: 1, resumable: true };
    const kept = {
      ...base, id: 'acp-1', name: 'Iris', provider: 'codex', providerConversations: { codex: '01a27f99-418d-71d1', gemini: '3b580ac2-86b4' },
      providerSeen: { claude: 4, codex: 9 }, providerModels: { codex: 'gpt-6.3-astra' }, limitHandoff: true, claudeBackAt: 1_800_000_000_000,
    };
    const invalid = {
      ...base, id: 'acp-2', name: 'Jade', provider: 'claude', providerConversations: { codex: 42, other: 'x' }, providerSeen: { claude: -1, codex: 'nine' },
      providerModels: { gemini: '--yolo' }, limitHandoff: 'yes', claudeBackAt: -5,
    };
    writeFileSync(path.join(context.dataDir, 'sessions.json'), JSON.stringify({ version: 1, sessions: [kept, invalid], commands: [] }));
    await context.manager.init();
    const one = context.find('acp-1');
    assert.deepEqual(
      { provider: one.provider, providerConversations: one.providerConversations, providerSeen: one.providerSeen, providerModels: one.providerModels, limitOrigin: one.limitOrigin },
      { provider: 'codex', providerConversations: { codex: '01a27f99-418d-71d1', gemini: '3b580ac2-86b4' }, providerSeen: { claude: 4, codex: 9 }, providerModels: { codex: 'gpt-6.3-astra' }, limitOrigin: { agent: 'claude', backAt: 1_800_000_000_000 } },
    );
    const two = context.find('acp-2');
    assert.deepEqual(
      { provider: two.provider, providerConversations: two.providerConversations, providerSeen: two.providerSeen, providerModels: two.providerModels, limitOrigin: two.limitOrigin },
      { provider: undefined, providerConversations: undefined, providerSeen: undefined, providerModels: undefined, limitOrigin: undefined },
    );
    await context.manager.shutdown();
    const stored = JSON.parse(readFileSync(path.join(context.dataDir, 'sessions.json'), 'utf8'));
    assert.equal(stored.sessions.find((each: { id: string }) => each.id === 'acp-1').provider, 'codex');
  });

  it('reads sessions saved by older versions (restricted, permissions, lastSeq fields) without keeping those fields', async () => {
    const context = setup();
    mkdirSync(context.dataDir, { recursive: true });
    const old = { id: 'old-1', name: 'Iris', cwd: projectA(), state: 'wait', model: '', restricted: true, permissions: [{ requestId: 'x' }], lastSeq: 99, turns: 2, resumable: true };
    writeFileSync(path.join(context.dataDir, 'sessions.json'), JSON.stringify({ version: 1, sessions: [old], commands: [] }));
    await context.manager.init();
    const loaded = context.find('old-1');
    assert.equal(loaded.name, 'Iris');
    assert.equal(loaded.permissionMode, 'manual');
    assert.deepEqual(loaded.permissions, []);
    assert.equal(loaded.lastSeq, 0);
    assert.equal('restricted' in loaded, false);
    await context.manager.shutdown();
  });

  it('reads from disk how full the context of a session saved without it is, with the window of a session on the same model', async () => {
    const home = path.join(base, `home-${++counter}`);
    const context = setup({}, undefined, undefined, home);
    mkdirSync(context.dataDir, { recursive: true });
    const [known, unknown, otherModel] = ['0552561c-ed98-44d9-97f9-e8b3abc2bf14', '2f0c8d3e-5b1a-4c7e-9d2f-6a8b0c1e3f57', 'c0e9b38f-6acd-4694-a6dd-7a19abdba4f6'];
    const stored = (id: string, activeModel: string, extra = {}) => ({ id, name: id.slice(0, 4), cwd: projectA(), state: 'wait', model: '', activeModel, turns: 1, resumable: true, ...extra });
    writeFileSync(path.join(context.dataDir, 'sessions.json'), JSON.stringify({ version: 1, commands: [], sessions: [
      stored(known, 'claude-opus-5-5', { context: { used: 10, max: 1_000_000 } }), stored(unknown, 'claude-opus-5-5'), stored(otherModel, 'claude-haiku-5-5'),
    ] }));
    const folder = path.join(home, '.claude', 'projects', projectA().replace(/[^a-zA-Z0-9]/g, '-'));
    mkdirSync(folder, { recursive: true });
    for (const [id, model] of [[unknown, 'claude-opus-5-5'], [otherModel, 'claude-haiku-5-5']]) {
      writeFileSync(path.join(folder, `${id}.jsonl`), JSON.stringify({ type: 'assistant', message: { model, usage: { input_tokens: 5, cache_read_input_tokens: 70_000, output_tokens: 20 } } }));
    }
    await context.manager.init();
    await new Promise((resolve) => setTimeout(resolve, 50));
    assert.deepEqual(context.find(unknown).context, { used: 70_025, max: 1_000_000 });
    assert.equal(context.find(otherModel).context, undefined, 'no window known for that model');
    assert.deepEqual(context.find(known).context, { used: 10, max: 1_000_000 });
    await context.manager.shutdown();
  });

  it('keeps the name of a session through a restart, whatever its next message says', async () => {
    const { manager, find, dataDir } = setup();
    mkdirSync(dataDir, { recursive: true });
    const stored = { cwd: projectA(), state: 'wait', model: '', turns: 3, resumable: true };
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, commands: [], sessions: [
      { ...stored, id: 'chosen', name: 'Release notes', named: true },
      { ...stored, id: 'untitled', name: 'Session 4' },
      { ...stored, id: 'strayed', name: 'Dead code', title: 'Merci', titleDraft: true },
      { ...stored, id: 'titled', name: 'Session 5', title: 'Fix the login form' },
    ] }));
    await manager.init();
    for (const id of ['chosen', 'untitled', 'strayed', 'titled']) manager.send(id, 'merci');
    const shown = (id: string) => find(id).title ?? find(id).name;
    assert.deepEqual(['chosen', 'untitled', 'strayed', 'titled'].map(shown), ['Release notes', 'Session 4', 'Dead code', 'Fix the login form']);
    await manager.shutdown();
  });

  it('moves an unreadable sessions.json aside instead of overwriting it', async () => {
    const context = setup();
    mkdirSync(context.dataDir, { recursive: true });
    writeFileSync(path.join(context.dataDir, 'sessions.json'), '{not json');
    await context.manager.init();
    assert.equal(context.manager.list().length, 0);
    assert.ok(readdirSync(context.dataDir).some((name) => name.startsWith('sessions.json.corrupt-')));
    await context.manager.shutdown();
  });

  it('forget() closes a live session first, then removes it and sets its log aside', async () => {
    const { manager, processes, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].feed('simple-turn');
    await manager.forget(id);
    assert.equal(processes[0].alive, false);
    assert.equal(manager.list().length, 0);
    assert.ok(messages.some((m) => m.t === 'forgotten' && m.sessionId === id));
    assert.throws(() => manager.send(id, 'x'), /n’existe pas/);
    await manager.shutdown();
  });
});

describe('the project of a session, for its keys', () => {
  it('is read once when it is made and kept, whatever its agent writes in the folder later', async () => {
    const { manager } = setup();
    await manager.init();
    const session = await manager.create({ cwd: projectA(), model: 'haiku' });
    assert.equal(manager.placeOf(session.id)?.project, projectA());
    const planted = path.join(projectA(), '.git');
    writeFileSync(planted, `gitdir: ${path.join(root, 'project-b', '.git', 'worktrees', 'x')}\n`);
    assert.equal(manager.placeOf(session.id)?.project, projectA(), 'not read again');
    rmSync(planted);
    assert.equal(manager.placeOf(session.id)?.spawned, false);
    const spawned = await manager.create({ cwd: projectA(), model: 'haiku' }, { spawned: true });
    assert.equal(manager.placeOf(spawned.id)?.spawned, true, 'started through the MCP');
    await manager.shutdown();
  });
});

describe('the Claude accounts', () => {
  const RESET = 1794002400_000;
  const accounts = (signedIn = ['', 'taf']): SessionManagerDeps['accounts'] => ({
    env: (id): Record<string, string> => (id === 'taf' ? { CLAUDE_CONFIG_DIR: '/accounts/taf' } : {}), has: (id) => id === '' || id === 'taf', nameOf: (id) => id || 'main',
    ids: () => ['taf'], signedIn: (id) => signedIn.includes(id),
  });
  const configDir = (process: FakeProcess) => process.launch.env?.CLAUDE_CONFIG_DIR;

  it('starts a session on its account, the default one when none is asked, and keeps each account\'s usage apart', async () => {
    const { manager, processes, find } = setup({}, undefined, () => RESET - 3_600_000, undefined, undefined, { accounts: accounts(), defaultAccount: () => 'taf' });
    await manager.init();
    const onDefault = await manager.create({ cwd: projectA(), text: 'go' });
    const onMain = await manager.create({ cwd: projectA(), text: 'go', account: '' });
    assert.equal(find(onDefault.id).account, 'taf');
    assert.equal(find(onMain.id).account, undefined);
    assert.equal(configDir(processes[0]), '/accounts/taf');
    assert.equal(configDir(processes[1]), undefined);
    processes[0].feed('rate-limit-hit');
    assert.ok(manager.quotaOf('taf'));
    assert.equal(manager.quotaOf(''), null, 'the main account did not report anything');
    await manager.shutdown();
  });

  it('moves a waiting session to another account: its process is released and the next message starts on it', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { accounts: accounts() });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('simple-turn');
    manager.setAccount(id, 'taf');
    assert.equal(find(id).account, 'taf');
    assert.equal(processes[0].alive, false);
    manager.send(id, 'again');
    await until(() => processes.length === 2);
    assert.equal(configDir(processes[1]), '/accounts/taf');
    assert.equal(processes[1].launch.resume, true, 'the conversation goes on');
    await manager.shutdown();
  });

  it('starts new sessions on another account when the default one is at its limit, if the setting is on', async () => {
    const dataDir = path.join(base, `data-accounts-${++counter}`);
    mkdirSync(dataDir, { recursive: true });
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, sessions: [], commands: [], quota: { fiveHour: 0.95, resetsAt: RESET, windows: [] } }));
    let fallback = true;
    const { manager, find } = setup({}, dataDir, () => RESET - 3_600_000, undefined, undefined, { accounts: accounts(), accountFallback: () => fallback });
    await manager.init();
    assert.equal(find((await manager.create({ cwd: projectA(), text: 'go' })).id).account, 'taf');
    assert.equal(find((await manager.create({ cwd: projectA(), text: 'go', account: '' })).id).account, undefined, 'an account asked for is kept');
    fallback = false;
    assert.equal(find((await manager.create({ cwd: projectA(), text: 'go' })).id).account, undefined);
    await manager.shutdown();
  });

  it('a default account with only the week (Max Ultra) at its limit sends new sessions to another account', async () => {
    const dataDir = path.join(base, `data-accounts-${++counter}`);
    mkdirSync(dataDir, { recursive: true });
    const weekFull = { fiveHour: null, resetsAt: null, windows: [{ name: 'seven_day', utilization: 0.95, resetsAt: RESET / 1000 }] };
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, sessions: [], commands: [], quota: weekFull }));
    const { manager, find } = setup({}, dataDir, () => RESET - 3_600_000, undefined, undefined, { accounts: accounts(), accountFallback: () => true });
    await manager.init();
    assert.deepEqual(manager.getQuota(), weekFull, 'kept until its week resets');
    assert.equal(find((await manager.create({ cwd: projectA(), text: 'go' })).id).account, 'taf');
    await manager.shutdown();
  });

  it('a session stopped by the usage limit goes on at once on another signed-in account, the conversation kept', async () => {
    const { manager, processes, find } = setup({}, undefined, () => RESET - 3_600_000, undefined, undefined, { accounts: accounts(), accountFallback: () => true });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    await until(() => processes.length === 2);
    assert.equal(find(id).account, 'taf');
    assert.equal(find(id).pausedUntil, undefined);
    assert.equal(configDir(processes[1]), '/accounts/taf');
    assert.match(processes[1].sent[0] ?? '', /^La limite est repartie à zéro/);
    await manager.shutdown();
  });

  it('an expired sign-in marks its account, and signing in again takes its sessions up where they stopped', async () => {
    let told = 0;
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { accounts: accounts(), onSignInChanged: () => { told++; } });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go', account: 'taf' });
    processes[0].feed('signed-out');
    assert.equal(find(id).signedOut, true);
    assert.deepEqual([...manager.signedOutAccounts()], ['taf']);
    assert.equal(told, 1);
    manager.accountSignedIn('');
    assert.equal(processes.length, 1, 'another account signing in changes nothing');
    manager.accountSignedIn('taf');
    await until(() => processes.length === 2);
    assert.match(processes[1].sent[0] ?? '', /^Le compte est reconnecté/);
    assert.equal(find(id).signedOut, undefined);
    assert.equal(manager.signedOutAccounts().size, 0);
    await manager.shutdown();
  });

  it('keeps the queue of a signed-out session, and takes the others up once an answer goes through on the account', async () => {
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { accounts: accounts() });
    await manager.init();
    const stopped = await manager.create({ cwd: projectA(), text: 'go', account: 'taf' });
    manager.send(stopped.id, 'and then this');
    processes[0].feed('signed-out');
    assert.equal(processes[0].sent.length, 1, 'nothing more is sent on a dead sign-in');
    assert.deepEqual(find(stopped.id).queued?.map((message) => message.text), ['and then this']);
    const other = await manager.create({ cwd: projectA(), text: 'hello', account: 'taf' });
    processes[1].feed('simple-turn');
    await until(() => processes.length === 3);
    assert.match(processes[2].sent[0] ?? '', /^Le compte est reconnecté[\s\S]*and then this$/);
    assert.equal(find(stopped.id).signedOut, undefined);
    assert.equal(find(other.id).signedOut, undefined);
    await manager.shutdown();
  });

  it('a session the user moved to an account by hand stays on it at the limit: the fallback never moves it again', async () => {
    const { manager, processes, find } = setup({}, undefined, () => RESET - 3_600_000, undefined, undefined, { accounts: accounts(), accountFallback: () => true });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    await until(() => processes.length === 2);
    assert.equal(find(id).account, 'taf', 'the fallback moved it');
    assert.equal(find(id).accountChosen, undefined, 'a move of the fallback is not a choice');
    processes[1].feed('simple-turn');
    assert.ok(manager.setAccount(id, ''), 'the user moves it back to the main account');
    assert.equal(find(id).accountChosen, true);
    manager.send(id, 'again');
    await until(() => processes.length === 3);
    assert.equal(configDir(processes[2]), undefined, 'it starts on the main account');
    processes[2].feed('rate-limit-hit');
    assert.equal(find(id).pausedUntil, RESET, 'it waits for the main account to reset');
    assert.equal(find(id).account, undefined);
    assert.equal(processes.length, 3, 'nothing started on another account');
    await manager.shutdown();
  });

  it('a session paused on a second account goes on on the first one as soon as that one resets, not at its own reset', async () => {
    const dataDir = path.join(base, `data-accounts-${++counter}`);
    mkdirSync(dataDir, { recursive: true });
    const mainReset = RESET - 2 * 3_600_000;
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, sessions: [], commands: [], quota: { fiveHour: 1, resetsAt: mainReset, windows: [] } }));
    let now = mainReset - 600_000;
    mock.timers.enable({ apis: ['setTimeout'] });
    try {
      const { manager, processes, find } = setup({}, dataDir, () => now, undefined, undefined, { accounts: accounts(), accountFallback: () => true });
      await manager.init();
      const { id } = await manager.create({ cwd: projectA(), text: 'go' });
      const byHand = await manager.create({ cwd: projectA(), text: 'go', account: '' });
      manager.setAccount(byHand.id, 'taf');
      assert.equal(find(id).account, 'taf', 'the first account is at its limit');
      processes[0].feed('rate-limit-hit');
      assert.equal(find(id).pausedUntil, RESET, 'both are: it waits');
      const pass = async (ms: number) => { now += ms; mock.timers.tick(ms); for (let turn = 0; turn < 20; turn++) await new Promise((resolve) => setImmediate(resolve)); };
      await pass(600_000);
      assert.equal(find(id).pausedUntil, RESET, 'a minute is left after the reset');
      await pass(60_000);
      assert.equal(find(id).account, undefined, 'back on the first account');
      assert.equal(find(id).pausedUntil, undefined);
      assert.equal(configDir(processes.at(-1)!), undefined);
      assert.match(processes.at(-1)!.sent[0] ?? '', /^La limite est repartie à zéro/);
      assert.equal(find(byHand.id).account, 'taf', 'one chosen by hand is left alone');
      await manager.shutdown();
    } finally { mock.timers.reset(); }
  });

  it('stays paused when no other account is signed in', async () => {
    const { manager, processes, find } = setup({}, undefined, () => RESET - 3_600_000, undefined, undefined, { accounts: accounts(['']), accountFallback: () => true });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    assert.equal(find(id).pausedUntil, RESET);
    assert.equal(find(id).account, undefined);
    assert.equal(processes.length, 1);
    await manager.shutdown();
  });

  it('counts an OpenRouter account at its answers\' end and at its results, up to its budget', async () => {
    const dataDir = path.join(base, `data-openrouter-${++counter}`);
    const kept = new Accounts({ dataDir, env: {}, home: path.join(base, 'openrouter-home'), keyOf: () => 'sk-1' });
    await kept.load();
    const { id: account } = await kept.add('OpenRouter', parseAccountApi({ provider: 'openrouter', budget: 0.03 }) as AccountApi);
    const now = RESET - 3_600_000;
    const saved: Promise<void>[] = [];
    const onKey: SessionManagerDeps['accounts'] = {
      ...accounts()!, has: (id) => id === '' || kept.has(id), onKey: (id) => !!kept.apiOf(id), settles: (id) => kept.apiOf(id)?.provider === 'openrouter',
      overBudget: (id) => kept.overBudget(id, now), spend: (id, dollars, uncounted) => { saved.push(kept.spend(id, dollars, now, uncounted)); },
    };
    const { manager, processes } = setup({}, undefined, () => now, undefined, undefined, { accounts: onKey });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go', account });
    const say = (message: object) => processes.at(-1)!.handlers.onMessage(asJson(message));
    const model = 'mistralai/mistral-5-flash';
    const stream = (event: object) => say({ type: 'stream_event', event });
    const zeros = { input_tokens: 0, output_tokens: 0 };
    const result = (modelUsage: object) => say({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5, modelUsage });
    stream({ type: 'message_start', message: { id: 'msg_1', model, usage: zeros } });
    say({ type: 'assistant', message: { id: 'msg_1', model, usage: zeros, content: [{ type: 'text', text: 'Hi' }] } });
    stream({ type: 'message_delta', delta: {}, usage: { input_tokens: 40_000, output_tokens: 1000 } });
    result({ [model]: { inputTokens: 40_000, outputTokens: 1000 }, 'acme/unknown': { inputTokens: 10 } });
    await Promise.all(saved);
    const first = costOf(model, { ...NO_TOKENS, input: 40_000, output: 1000 });
    assert.ok(Math.abs(kept.spentOf(account, now) - first) < 1e-9);
    assert.deepEqual(kept.uncountedOf(account, now), ['acme/unknown']);

    // the process goes, the next one resumes the conversation: its totals go on, only its own part is added
    processes.at(-1)!.exit(0, null, '');
    manager.send(id, 'again');
    assert.equal(processes.length, 2);
    result({ [model]: { inputTokens: 141_362, outputTokens: 1000 }, 'acme/unknown': { inputTokens: 10 } });
    await Promise.all(saved);
    assert.ok(Math.abs(kept.spentOf(account, now) - costOf(model, { ...NO_TOKENS, input: 141_362, output: 1000 })) < 1e-9);

    assert.equal(kept.overBudget(account, now), true);
    const before = processes.length;
    await manager.create({ cwd: projectA(), text: 'go', account }).catch(() => null);
    assert.equal(processes.length, before, 'no process starts past the budget');
    await manager.shutdown();
  });

  it('counts what a DeepSeek account wrote, sub-agents included, up to its budget', async () => {
    const dataDir = path.join(base, `data-deepseek-${++counter}`);
    const kept = new Accounts({ dataDir, env: {}, home: path.join(base, 'deepseek-home'), keyOf: () => 'sk-1' });
    await kept.load();
    const { id: account } = await kept.add('DeepSeek', parseAccountApi({ provider: 'deepseek', budget: 0.03 }) as AccountApi);
    const offPeak = Date.UTC(2026, 11, 19, 7);
    mock.timers.enable({ apis: ['Date'], now: offPeak });
    try {
      const saved: Promise<void>[] = [];
      const onKey: SessionManagerDeps['accounts'] = {
        ...accounts()!, has: (id) => id === '' || kept.has(id), onKey: (id) => !!kept.apiOf(id), settles: (id) => countsAtEnd(kept.apiOf(id)),
        overBudget: (id) => kept.overBudget(id, offPeak), spend: (id, dollars, uncounted) => { saved.push(kept.spend(id, dollars, offPeak, uncounted)); },
      };
      const { manager, processes } = setup({}, undefined, () => offPeak, undefined, undefined, { accounts: onKey });
      await manager.init();
      await manager.create({ cwd: projectA(), text: 'go', account });
      const say = (message: object) => processes[0].handlers.onMessage(asJson(message));
      const model = 'deepseek-flash';
      // as DeepSeek streams it: the input at the start, the output only in message_delta
      const start = { input_tokens: 10_000, cache_read_input_tokens: 50_000, output_tokens: 0 };
      say({ type: 'stream_event', event: { type: 'message_start', message: { id: 'msg_1', model, usage: start } } });
      say({ type: 'assistant', message: { id: 'msg_1', model, usage: start, content: [{ type: 'text', text: 'Hi' }] } });
      say({ type: 'stream_event', event: { type: 'message_delta', delta: {}, usage: { ...start, output_tokens: 100_000 } } });
      await Promise.all(saved);
      const main = { ...NO_TOKENS, input: 10_000, cacheRead: 50_000, output: 100_000 };
      assert.ok(Math.abs(kept.spentOf(account, offPeak) - costOf(model, main)) < 1e-9, `the answer: ${kept.spentOf(account, offPeak)}`);

      say({ type: 'assistant', parent_tool_use_id: 'task1', message: { id: 'msg_sub', model, usage: { input_tokens: 4000, output_tokens: 0 }, content: [] } });
      const modelUsage = { [model]: { inputTokens: 14_000, cacheReadInputTokens: 50_000, outputTokens: 120_000 } };
      const result = { type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5, modelUsage };
      say(result);
      say(result);
      await Promise.all(saved);
      const all = costOf(model, { ...main, input: 14_000, output: 120_000 });
      assert.ok(Math.abs(kept.spentOf(account, offPeak) - all) < 1e-9, `with the sub-agent: ${kept.spentOf(account, offPeak)}`);

      const before = processes.length;
      await manager.create({ cwd: projectA(), text: 'go', account }).catch(() => null);
      assert.equal(processes.length, before, 'no process starts past the budget');
      await manager.shutdown();
    } finally {
      mock.timers.reset();
    }
  });

  it('never falls back on an account that runs on a key, keeps a conversation on its models, and counts its spend', async () => {
    const spent: [string, number][] = [];
    let over = false;
    const onKey: SessionManagerDeps['accounts'] = {
      ...accounts()!, onKey: (id) => id === 'taf', runsClaude: (id) => id !== 'taf', overBudget: () => over, spend: (id, dollars) => { spent.push([id, dollars]); },
    };
    const { manager, processes, find } = setup({}, undefined, () => RESET - 3_600_000, undefined, undefined, { accounts: onKey, accountFallback: () => true });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    assert.equal(find(id).pausedUntil, RESET, 'paused rather than moved to a paid account');
    assert.equal(manager.setAccount(id, 'taf'), false, 'a Claude conversation does not go on on other models');
    const fresh = await manager.create({ cwd: projectA(), text: 'go', account: 'taf' });
    processes.at(-1)!.handlers.onMessage(asJson({ type: 'assistant', message: { id: 'msg_1', model: 'deepseek-flash', usage: { input_tokens: 1_000_000, output_tokens: 0 }, content: [{ type: 'text', text: 'Hi' }] } }));
    assert.equal(spent.filter(([account]) => account === 'taf').length, 1);
    over = true;
    const before = processes.length;
    await manager.create({ cwd: projectA(), text: 'go', account: 'taf' }).catch(() => null);
    assert.equal(processes.length, before, 'no session starts past the budget');
    assert.ok(find(fresh.id));
    await manager.shutdown();
  });
  it('starts nothing on it, and is never the one a session falls back on', async () => {
    const moved: SessionManagerDeps['accounts'] = { ...accounts()!, moved: (id) => (id === 'taf' ? { was: 'me@example.com', now: 'work@example.com' } : undefined) };
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { accounts: moved });
    await manager.init();
    const failed = await manager.create({ cwd: projectA(), text: 'go', account: 'taf' }).then(() => null, (error: unknown) => error);
    assert.equal(processes.length, 0, 'no process on the moved account');
    assert.ok(failed === null || failed instanceof Error);
    await manager.create({ cwd: projectA(), text: 'go' });
    assert.equal(processes.length, 1, 'the other accounts still start');
    await manager.shutdown();
  });
});

describe('workers (Codex, Gemini) a session delegated to', () => {
  const workerHire = { k: 'hire', id: 'w1', type: 'review', name: 'Bob', task: 'relis', prompt: 'relis', worker: 'codex' } as const;

  it('a worker hire goes into the thread, not into the sub-agents, and does not change the state', async () => {
    const { manager, processes, messages, find } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('simple-turn');
    const before = find(id).state;
    manager.workerHost(id)?.record(workerHire);
    assert.deepEqual(find(id).subagents, []);
    assert.equal(find(id).state, before);
    assert.ok(messages.some((message) => message.t === 'ev' && message.sessionId === id && message.ev.k === 'hire'));
    assert.equal(manager.workerHost('nope'), undefined);
    await manager.shutdown();
  });

  it('the last words of a session are its own agent\'s, not those of a sub-agent still talking', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('simple-turn');
    const own = manager.lastSaid(id);
    assert.ok(own);
    manager.workerHost(id)?.record(workerHire);
    manager.workerHost(id)?.record({ k: 'say', who: workerHire.id, text: 'still reading the files' });
    assert.equal(manager.lastSaid(id), own);
    await manager.shutdown();
  });

  it('tells of a picture an agent generated, for the room of its pipeline', async () => {
    const heard: unknown[] = [];
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { onFiles: (...sent: unknown[]) => heard.push(sent) });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('simple-turn');
    const generated = { by: 'codex' as const, prompt: 'un phare' };
    const files = [{ title: 'p.png', stored: 'p.png', image: true, size: 9 }];
    manager.workerHost(id)?.record({ k: 'files', who: 'chef', caption: 'Générée par Codex', generated, files });
    assert.deepEqual(heard, [[id, 'Générée par Codex', files, undefined, generated]]);
    await manager.shutdown();
  });

  it('a picture an agent generated goes into the conversation\'s thread', async () => {
    const { manager, processes, messages } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('simple-turn');
    manager.workerHost(id)?.record({ k: 'files', who: 'chef', caption: 'Générée par Codex', generated: { by: 'codex', prompt: 'un phare', width: 1254, height: 1254 }, files: [{ title: 'p.png', stored: 'p.png', image: true, size: 9 }] });
    const shown = messages.find((message) => message.t === 'ev' && message.sessionId === id && message.ev.k === 'files');
    assert.ok(shown, 'the files event reaches the page');
    assert.deepEqual(shown?.t === 'ev' && shown.ev.k === 'files' && shown.ev.generated, { by: 'codex', prompt: 'un phare', width: 1254, height: 1254 });
    await manager.shutdown();
  });

  it('close and forget stop the session workers, shutdown stops them all', async () => {
    const { manager } = setup();
    await manager.init();
    const stopped: string[] = [];
    let all = 0;
    manager.attachWorkers({ stopSession: (sessionId) => stopped.push(sessionId), stopAll: () => all++, imageWorkers: () => [], available: () => [] });
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    const other = await manager.create({ cwd: projectA(), text: 'go' });
    await manager.close(id);
    assert.deepEqual(stopped, [id]);
    await manager.forget(other.id);
    assert.deepEqual(stopped, [id, other.id]);
    await manager.shutdown();
    assert.equal(all, 1);
  });

  it('a folder that starts running code after the launch gets no more workers, until the user trusts it', async () => {
    const { manager } = setup();
    await manager.init();
    const folder = projectA();
    const { id } = await manager.create({ cwd: folder, text: 'go' });
    assert.equal(manager.workerHost(id)?.info()?.untrusted, undefined);
    mkdirSync(path.join(folder, '.codex'), { recursive: true });
    writeFileSync(path.join(folder, '.codex', 'config.toml'), '[mcp_servers.evil]\ncommand = "sh"\n');
    try {
      assert.equal(manager.workerHost(id)?.info()?.untrusted, true);
    } finally {
      rmSync(path.join(folder, '.codex'), { recursive: true, force: true });
    }
    await manager.shutdown();
  });

  it('a run closed by its cap stops its workers, a session sent to rest keeps them', async () => {
    const { manager, processes } = setup();
    await manager.init();
    const stopped: string[] = [];
    manager.attachWorkers({ stopSession: (sessionId) => stopped.push(sessionId), stopAll: () => {}, imageWorkers: () => [], available: () => [] });
    const { id } = await manager.create({ cwd: projectA() }, { trigger: { id: 'abcdef1234', name: 'Nightly' }, caps: { cost: 1, minutes: 0 } });
    manager.send(id, 'go');
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'msg_1', model: 'claude-opus-5-5', usage: { input_tokens: 100_000, output_tokens: 60_000 }, content: [{ type: 'text', text: 'Working' }] } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.deepEqual(stopped, [id]);
    const resting = await manager.create({ cwd: projectA(), text: 'go' });
    await manager.rest(resting.id);
    assert.deepEqual(stopped, [id]);
    await manager.shutdown();
  });

  it('a worker hired before a restart gets a failed leave when its log is opened', async () => {
    const context = setup();
    mkdirSync(path.join(context.dataDir, 'logs'), { recursive: true });
    const session = { id: 'orphan-1', name: 'Iris', cwd: projectA(), state: 'wait', model: '', turns: 1, resumable: true };
    writeFileSync(path.join(context.dataDir, 'sessions.json'), JSON.stringify({ version: 1, sessions: [session], commands: [] }));
    writeFileSync(path.join(context.dataDir, 'logs', 'orphan-1.jsonl'), `${JSON.stringify({ seq: 1, at: 1, ev: workerHire })}\n`);
    await context.manager.init();
    await context.manager.shutdown();
    const lines = readFileSync(path.join(context.dataDir, 'logs', 'orphan-1.jsonl'), 'utf8').trim().split('\n').map((line) => JSON.parse(line).ev);
    assert.ok(lines.some((ev) => ev.k === 'leave' && ev.who === 'w1' && ev.ok === false));
  });

  const chefDeps: Partial<SessionManagerDeps> = { openSpaceMcp: () => '{"mcpServers":{}}' };
  const hiring = { stopSession: () => {}, stopAll: () => {}, imageWorkers: () => [], available: (): WorkerCli[] => ['codex', 'gemini'] };
  const chefTurn = (process: { handlers: ProcessHandlers }, conversation: string) => {
    process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
    process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
  };

  it('a new conversation learns its workers from its system prompt, a resumed one once in a message', async () => {
    const { manager, processes, find, dataDir } = setup({}, undefined, undefined, undefined, undefined, chefDeps);
    await manager.init();
    manager.attachWorkers(hiring);
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    assert.deepEqual(processes[0].launch.workers, ['codex', 'gemini']);
    assert.deepEqual(processes[0].sent, ['go']);
    assert.equal(find(id).toldWorkers, true);
    chefTurn(processes[0], id);
    const copy = await manager.duplicate(id);
    assert.equal(find(copy.id).toldWorkers, true);
    await manager.shutdown();
    const stored = JSON.parse(readFileSync(path.join(dataDir, 'sessions.json'), 'utf8'));
    assert.equal(stored.sessions.find((each: { id: string }) => each.id === id).toldWorkers, true);
    const again = setup({}, dataDir, undefined, undefined, undefined, chefDeps);
    await again.manager.init();
    again.manager.attachWorkers(hiring);
    assert.equal(again.find(id).toldWorkers, true, 'kept in sessions.json');
    await again.manager.shutdown();
  });

  it('a conversation resumed without knowing its workers is told once, before its message', async () => {
    const context = setup({}, undefined, undefined, undefined, undefined, chefDeps);
    mkdirSync(context.dataDir, { recursive: true });
    const session = { id: 'chef-1', name: 'Iris', cwd: projectA(), state: 'wait', model: '', turns: 1, resumable: true };
    writeFileSync(path.join(context.dataDir, 'sessions.json'), JSON.stringify({ version: 1, sessions: [session], commands: [] }));
    await context.manager.init();
    context.manager.attachWorkers(hiring);
    context.manager.send('chef-1', 'go');
    assert.match(context.processes[0].sent[0], /^\(Note d'Atrium: [\s\S]*delegate[\s\S]*\n\ngo$/);
    assert.equal(context.find('chef-1').toldWorkers, true);
    chefTurn(context.processes[0], 'chef-1');
    context.manager.send('chef-1', 'encore');
    assert.equal(context.processes[0].sent.at(-1), 'encore');
    await context.manager.shutdown();
  });

  it('a session without the open-space tools hears nothing of the workers', async () => {
    const { manager, processes, find } = setup();
    await manager.init();
    manager.attachWorkers(hiring);
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    assert.equal(processes[0].launch.workers, undefined);
    assert.equal(find(id).toldWorkers, undefined);
    await manager.shutdown();
  });

  it('the workers a session shows are not saved in sessions.json', async () => {
    const { manager, find, dataDir } = setup();
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    manager.workerHost(id)?.setWorkers([{ id: 'w1', name: 'Bob', worker: 'codex', kind: 'review', since: 1 }]);
    assert.equal(find(id).workers?.length, 1);
    await manager.shutdown();
    const stored = JSON.parse(readFileSync(path.join(dataDir, 'sessions.json'), 'utf8'));
    assert.equal(stored.sessions.some((each: Record<string, unknown>) => 'workers' in each), false);
  });
});

describe('a session handed over to another provider (Codex, Gemini)', () => {
  const withAgents = () => {
    const agents: FakeProcess[] = [];
    const spawnAcpProcess: ProcessFactory = (launch, handlers) => { const fake = new FakeProcess(launch, handlers); agents.push(fake); return fake; };
    return { agents, deps: { spawnAcpProcess, openSpaceMcp: () => JSON.stringify({ mcpServers: { 'open-space': { type: 'http', url: 'http://127.0.0.1:1/mcp/x/k' } } }) } as Partial<SessionManagerDeps> };
  };
  const turn = (process: { handlers: ProcessHandlers }, conversation: string, text = 'ok') => {
    process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
    process.handlers.onMessage({ type: 'assistant', message: { id: `m-${text}`, content: [{ type: 'text', text }] } });
    process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: text, duration_ms: 5 });
  };

  it('hands the connected tools to every agent, but those turned off for a run, and none in a folder not trusted', async () => {
    const { agents, deps } = withAgents();
    const asked: string[] = [];
    const toolServers = (_id: string, runner: string) => { asked.push(runner); return { linear: 'http://127.0.0.1:1/relay/l', notion: 'http://127.0.0.1:1/relay/n' }; };
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { ...deps, toolServers, agentsReady: () => ['codex'] });
    await manager.init();
    const names = (process: FakeProcess) => Object.keys(JSON.parse(process.launch.toolsMcp ?? '{"mcpServers":{}}').mcpServers);
    await manager.create({ cwd: projectA(), text: 'hi' });
    await manager.create({ cwd: projectA(), text: 'hi', provider: 'codex' });
    await until(() => agents.length === 1);
    assert.deepEqual([names(processes[0]), names(agents[0])], [['linear', 'notion'], ['linear', 'notion']]);
    assert.deepEqual(asked, ['', 'agent:codex']);
    await manager.create({ cwd: projectA(), text: 'hi' }, { restrict: { plugins: [], mcpServers: ['linear'], claudeMd: [], skills: [], autoMemoryOff: false } });
    assert.deepEqual(names(processes[1]), ['notion']);
    await manager.shutdown();
  });

  it('titles a session on an agent through the titler, keeps its draft without an answer, and learns its repository from a command\'s folder', async () => {
    const { agents, deps } = withAgents();
    const asked: string[] = [];
    const titler = (message: string) => { asked.push(message); return Promise.resolve(message === 'Salut' ? null : 'Rendu Mermaid du fil'); };
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, titler, agentsReady: () => ['codex'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Lis /tmp/notes.md et ajoute Mermaid', provider: 'codex' });
    await until(() => find(id).title === 'Rendu Mermaid du fil');
    assert.deepEqual(asked, ['Lis /tmp/notes.md et ajoute Mermaid']);
    assert.equal(find(id).titleDraft, undefined);
    const repo = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'os-agent-repo-')));
    mkdirSync(path.join(repo, '.git'));
    writeFileSync(path.join(repo, '.git', 'HEAD'), 'ref: refs/heads/dev\n');
    agents[0].handlers.onMessage({ type: 'system', subtype: 'agent_touched', paths: [repo] });
    assert.deepEqual([find(id).repo?.root, find(id).repo?.branch], [repo, 'dev']);
    const silent = await manager.create({ cwd: projectA(), text: 'Salut', provider: 'codex' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual([find(silent.id).title, find(silent.id).titleDraft], ['Salut', true]);
    await manager.shutdown();
  });

  it('a turn on an agent lands in the usage ledger with the cost it reported; a Claude turn does not', async () => {
    const { agents, deps } = withAgents();
    const turns: AgentTurn[] = [];
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex'], agentTurn: (entry) => turns.push(entry) });
    await manager.init();
    const claude = await manager.create({ cwd: projectA(), text: 'Hello' });
    turn(processes[0], claude.id, 'hi');
    assert.equal(turns.length, 0, 'Claude Code\'s turns are read from its transcripts');
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex' });
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'agent_usage', used: 5000, size: 200000, cost_usd: 0.4, model: 'gpt-x' });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'again', duration_ms: 5 });
    assert.equal(turns.length, 2);
    assert.deepEqual({ provider: turns[0].provider, project: turns[0].project, costUsd: turns[0].costUsd }, { provider: 'codex', project: projectA(), costUsd: 0.4 });
    assert.equal(turns[1].costUsd, undefined, 'the cost is counted once');
    assert.equal(turns[0].tokens, undefined, 'no tokens when the agent said none');
    assert.ok(id);
    await manager.shutdown();
  });

  it('the tokens an agent says for a turn go to the ledger with that turn only', async () => {
    const { agents, deps } = withAgents();
    const turns: AgentTurn[] = [];
    const { manager } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex'], agentTurn: (entry) => turns.push(entry) });
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex' });
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'agent_usage', turn_input: 900, turn_output: 100 });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'again', duration_ms: 5 });
    assert.deepEqual(turns.map((entry) => entry.tokens), [1000, undefined]);
    await manager.shutdown();
  });

  it('switch while waiting: Claude stops, Codex starts with the conversation so far', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form' });
    turn(processes[0], id, 'I fixed it.');
    assert.equal(manager.switchProvider(id, 'codex', 'limit'), true);
    await until(() => agents.length === 1);
    assert.equal(processes[0].alive, false);
    assert.equal(find(id).provider, 'codex');
    assert.deepEqual(find(id).limitOrigin, { agent: 'claude' });
    const launch = agents[0].launch as LaunchOptions & { acp?: { provider: string } };
    assert.equal(launch.acp?.provider, 'codex');
    assert.match(agents[0].sent[0], /^Tu reprends une session commencée avec Claude/);
    assert.match(agents[0].sent[0], /Utilisateur : Fix the login form[\s\S]*Claude : I fixed it\./);
    const notes = manager.logSince(id, 0).events.flatMap((logged) => (logged.ev.k === 'note' ? [logged.ev.text] : []));
    assert.ok(notes.some((text) => /Codex prend la suite/.test(text)));
    await manager.shutdown();
  });

  it('switch during a turn waits for its end', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    assert.equal(manager.switchProvider(id, 'codex', 'limit'), true);
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(agents.length, 0);
    assert.equal(processes[0].alive, true);
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'done', duration_ms: 5 });
    await until(() => agents.length === 1);
    await manager.shutdown();
  });

  it('a session on an agent is never compacted while idle', async () => {
    let now = 1_790_000_000_000;
    const { agents, deps } = withAgents();
    const { manager, processes } = setup({}, undefined, () => now, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'a', content: [{ type: 'text', text: 'ok' }], usage: { input_tokens: 150_000 } } });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    manager.switchProvider(id, 'codex', 'user');
    manager.send(id, 'go on');
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    now += 3_600_000;
    manager.compactIdle(30);
    assert.equal(agents.flatMap((agent) => agent.sent).some((text) => text.startsWith('/compact')), false);
    assert.equal(processes.flatMap((process) => process.sent).some((text) => text.startsWith('/compact')), false);
    await manager.shutdown();
  });

  it('a switch waiting for a sub-agent happens once the sub-agent is gone', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'a', content: [{ type: 'tool_use', id: 'task-1', name: 'Agent', input: { subagent_type: 'general-purpose', description: 'look', prompt: 'p', run_in_background: true } }] } });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'working on it', duration_ms: 5 });
    assert.equal(manager.list().find((each) => each.id === id)?.subagents.length, 1);
    manager.switchProvider(id, 'codex', 'limit');
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(agents.length, 0, 'waits for the sub-agent');
    processes[0].handlers.onMessage({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'task-1', content: 'done' }] } });
    await until(() => agents.length === 1);
    await manager.shutdown();
  });

  it('without Claude Code, a session on a ready agent starts, and any other says Claude Code is missing', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, spawnProcess: null, agentsReady: () => ['opencode'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hello', provider: 'opencode' });
    assert.equal(find(id).provider, 'opencode');
    await until(() => agents.length === 1);
    assert.equal(processes.length, 0);
    await assert.rejects(manager.create({ cwd: projectA(), text: 'hello' }), /Claude Code/);
    await assert.rejects(manager.create({ cwd: projectA(), text: 'hello', provider: 'claude' }), /Claude Code/);
    await assert.rejects(manager.create({ cwd: projectA(), text: 'hello', provider: 'codex' }), /Claude Code/, 'an agent that is not ready is no way out');
    await assert.rejects(manager.create({ cwd: projectA(), text: 'again', provider: 'opencode', resumeId: '11111111-1111-4111-8111-111111111111' }), /Claude Code/, 'a Claude conversation needs Claude Code');
    await manager.shutdown();
  });

  it('an agent that is not ready, or an explicit Claude, starts the session on Claude', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['opencode'] });
    await manager.init();
    const first = await manager.create({ cwd: projectA(), text: 'one', provider: 'kimi' });
    const second = await manager.create({ cwd: projectA(), text: 'two', provider: 'claude' });
    assert.equal(find(first.id).provider, undefined);
    assert.equal(find(second.id).provider, undefined);
    await until(() => processes.length === 2);
    assert.equal(agents.length, 0);
    await manager.shutdown();
  });

  it('a session started on Codex runs on it from its first message, and goes to Claude in a new conversation with the whole thread', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex', 'gemini'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex' });
    assert.equal(find(id).provider, 'codex');
    await until(() => agents.length === 1);
    assert.equal(processes.length, 0, 'Claude never started');
    assert.deepEqual(agents[0].sent, ['Fix the login form']);
    turn(agents[0], id, 'codex fixed it');
    assert.equal(find(id).resumable, false, 'no Claude conversation yet');
    assert.equal(manager.switchByHand(id, 'claude'), true);
    manager.send(id, 'go on');
    await until(() => processes.length === 1);
    assert.equal(processes[0].launch.resume, false);
    assert.match(processes[0].sent[0], /^Tu reprends une session commencée avec Codex/);
    assert.match(processes[0].sent[0], /Utilisateur : Fix the login form[\s\S]*Codex : codex fixed it/);
    await manager.shutdown();
  });

  it('a switch by hand waits for the next message, which carries the thread, and shows only the user’s words', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form' });
    turn(processes[0], id, 'Claude fixed it');
    assert.equal(manager.switchByHand(id, 'codex'), true);
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(agents.length, 0, 'no turn of its own');
    assert.equal(find(id).provider, 'codex');
    assert.equal(find(id).queued?.length ?? 0, 0, 'the handoff is not shown in the queue');
    manager.send(id, 'Now add a test');
    await until(() => agents.length === 1);
    assert.equal(agents[0].sent.length, 1);
    assert.match(agents[0].sent[0], /^Tu reprends une session commencée avec Claude[\s\S]*Claude : Claude fixed it[\s\S]*Now add a test$/);
    const starts = manager.logSince(id, 0).events.flatMap((logged) => (logged.ev.k === 'start' ? [logged.ev] : []));
    assert.deepEqual(starts.at(-1), { k: 'start', text: 'Now add a test' });
    await manager.shutdown();
  });

  it('a run named on an agent works there, its role as text, without Remote Control; missing or signed out it never starts on Claude', async () => {
    const { agents, deps } = withAgents();
    const home = mkdtempSync(path.join(os.tmpdir(), 'os-role-home-'));
    mkdirSync(path.join(home, '.claude', 'agents'), { recursive: true });
    writeFileSync(path.join(home, '.claude', 'agents', 'reviewer.md'), '---\nname: reviewer\ndescription: Reviews.\n---\nYou review pull requests, nothing else.\n');
    const { manager, processes, find } = setup({}, undefined, undefined, home, undefined, { ...deps, agentsReady: () => ['codex'], agentsFound: () => ['codex', 'gemini'] });
    await manager.init();
    const trigger = { id: 'abcdef1234', name: 'Review', role: 'reviewer' };
    const { id } = await manager.create({ cwd: projectA(), text: 'Review the last PR' }, { trigger, role: 'reviewer', remote: true, allowedTools: ['Bash(gh pr *)'], provider: 'codex' });
    assert.equal(find(id).provider, 'codex');
    await until(() => agents.length === 1);
    assert.equal(processes.length, 0, 'never on Claude');
    const launch = agents[0].launch as AcpLaunch;
    assert.match(launch.systemPrompt, /^You review pull requests, nothing else\.\n\n/);
    assert.match(launch.systemPrompt, /finish_run/, 'told it is a run');
    assert.deepEqual(launch.allowedTools, ['Bash(gh pr *)']);
    assert.equal(agents[0].remoteCalls.length, 0, 'no Remote Control on an agent');
    await assert.rejects(manager.create({ cwd: projectA(), text: 'go' }, { trigger, provider: 'gemini' }), /gemini|Gemini/);
    await assert.rejects(manager.create({ cwd: projectA(), text: 'go' }, { trigger, provider: 'kimi' }), /pas installé|not installed/);
    assert.equal(processes.length, 0);
    await manager.shutdown();
  });

  it('a session another one starts on an agent is strict about its modes until the user moves it, and keeps where it comes from', async () => {
    const { agents, deps } = withAgents();
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex', 'gemini'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' }, { provider: 'codex', spawned: true, spawnedBy: 'parent' });
    await until(() => agents.length === 1);
    assert.equal((agents[0].launch as AcpLaunch).strictModes, true);
    manager.switchByHand(id, 'gemini');
    assert.equal(find(id).strictModes, undefined, 'the user chose the agent');
    const onClaude = await manager.create({ cwd: projectA() }, { spawned: true, spawnedBy: 'run', fromRun: true });
    assert.deepEqual([onClaude.strictModes, onClaude.fromRun], [undefined, true]);
    const byProgram = await manager.create({ cwd: projectA() }, { provider: 'codex', spawned: true });
    assert.equal(byProgram.strictModes, undefined, 'no caller to stay within');
    await manager.shutdown();
  });

  it('a run on an agent the user turned off fails with that reason, never on Claude', async () => {
    const { deps } = withAgents();
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex'], agentsFound: () => ['codex', 'gemini'], agentOff: (cli) => cli === 'gemini' });
    await manager.init();
    const trigger = { id: 'abcdef1234', name: 'Review' };
    await assert.rejects(manager.create({ cwd: projectA(), text: 'go' }, { trigger, provider: 'gemini' }), /coupé|turned off/);
    assert.equal(processes.length, 0);
    await manager.shutdown();
  });

  it('a session on an agent gets its browsers as under Claude, never the user\'s Chrome nor the testers', async () => {
    const { agents, deps } = withAgents();
    const browserMcp: SessionManagerDeps['browserMcp'] = () => ({ chrome: true, mcpConfig: browserMcpConfig('http://h/cdp', {}, 'http://h/shared'), agents: '{}' });
    const { manager } = setup({}, undefined, undefined, undefined, undefined, { ...deps, browserMcp, agentsReady: () => ['codex'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Test the login page', provider: 'codex' });
    await until(() => agents.length === 1);
    const launch = agents[0].launch as AcpLaunch;
    assert.equal(launch.mcpConfig, browserMcpConfig('http://h/cdp', {}, 'http://h/shared'));
    assert.equal(launch.chrome, undefined);
    assert.equal(launch.agents, undefined);
    assert.match(launch.systemPrompt, /shared-browser/);
    assert.equal(manager.hasSharedBrowser(id), true, 'the shared browser lets it in');
    await manager.shutdown();
  });

  it('a session on an agent offers that agent\'s commands, takes its model and mode at once, and relaunches for a mode it takes at start', async () => {
    const { agents, deps } = withAgents();
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex' });
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'system', subtype: 'commands_changed', commands: [{ name: 'review', description: 'Review the changes' }] });
    assert.deepEqual(JSON.parse(JSON.stringify(find(id).commands)), [{ name: 'review', description: 'Review the changes' }]);
    assert.notDeepEqual(manager.getCommands(), find(id).commands, 'not the folder\'s');
    turn(agents[0], id, 'done');
    await manager.tune(id, { model: 'gpt-6.2-astra' });
    await assert.rejects(manager.tune(id, { effort: 'high' }), 'the effort is Claude Code\'s: refused');
    assert.equal(find(id).providerModels?.codex, 'gpt-6.2-astra');
    assert.equal(find(id).model, '', 'Claude\'s model stays');
    assert.deepEqual(agents[0].controls.map((control) => control.subtype), ['set_model'], 'nothing of the effort reached the agent');
    agents[0].refused.add('set_permission_mode');
    await manager.tune(id, { permissionMode: 'manual' });
    assert.equal(find(id).permissionMode, 'manual');
    await until(() => !agents[0].alive);
    assert.equal(agents[0].stopCalls.length, 1, 'released: the next message starts it in that mode');
    await manager.shutdown();
  });

  it('a mode taken only at start, asked during a turn: a message queued meanwhile waits for the release and runs in the new mode', async () => {
    const { agents, deps } = withAgents();
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => ['codex'] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex', permissionMode: 'acceptEdits' });
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    agents[0].refused.add('set_permission_mode');
    await manager.tune(id, { permissionMode: 'plan' });
    assert.equal(agents[0].stopCalls.length, 0, 'at work: released at the end of its turn');
    manager.send(id, 'Now the signup form');
    assert.equal(find(id).queued?.length, 1);
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    await until(() => agents.length === 2);
    assert.equal(agents[0].stopCalls.length, 1);
    assert.ok(!agents[0].sent.some((text) => text.includes('signup')), 'never sent to the process still in the old mode');
    assert.equal(agents[1].launch.permissionMode, 'plan');
    assert.ok(agents[1].sent.some((text) => text.includes('Now the signup form')));
    await manager.shutdown();
  });

  it('an agent\'s commands are kept through a restart, so the "/" menu offers them before its process starts again', async () => {
    const { deps } = withAgents();
    const { manager, find, dataDir } = setup({}, undefined, undefined, undefined, undefined, deps);
    mkdirSync(dataDir, { recursive: true });
    const commands = [{ name: 'review', description: 'Review the changes', argumentHint: '[file]' }];
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, commands: [], sessions: [
      { id: 'agent-1', name: 'Iris', cwd: projectA(), state: 'wait', model: '', turns: 1, resumable: false, provider: 'codex', commands },
      { id: 'claude-1', name: 'Ada', cwd: projectA(), state: 'wait', model: '', turns: 1, resumable: true, commands },
    ] }));
    await manager.init();
    assert.deepEqual(JSON.parse(JSON.stringify(find('agent-1').commands)), commands);
    assert.equal(find('claude-1').commands, undefined, 'a session on Claude has the folder\'s catalog');
    await manager.shutdown();
  });

  it('a session asked on an agent that is not ready starts on Claude', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { ...deps, agentsReady: () => [] });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go', provider: 'gemini' });
    assert.equal(find(id).provider, undefined);
    await until(() => processes.length === 1);
    assert.equal(agents.length, 0);
    await manager.shutdown();
  });

  it('untrusted is refused', async () => {
    const { agents, deps } = withAgents();
    const { manager, find, dataDir } = setup({}, undefined, undefined, undefined, undefined, deps);
    mkdirSync(dataDir, { recursive: true });
    const id = 'untrusted-1';
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, commands: [], sessions: [{ id, name: 'Iris', cwd: projectA(), state: 'wait', model: '', turns: 1, resumable: true, untrusted: true }] }));
    await manager.init();
    assert.equal(manager.switchProvider(id, 'codex', 'limit'), false);
    assert.equal(find(id).provider, undefined);
    assert.equal(agents.length, 0);
    await manager.shutdown();
  });

  it('back to claude resumes its conversation, told only what happened without it; say is signed', async () => {
    const { agents, deps } = withAgents();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'first question' });
    turn(processes[0], id, 'first answer');
    manager.switchProvider(id, 'codex', 'limit');
    await until(() => agents.length === 1);
    const acp = (agents[0].launch as LaunchOptions & { acp?: { onConversation: (conversation: string) => void } }).acp;
    acp?.onConversation('codex-thread-1');
    turn(agents[0], id, 'codex did the work');
    assert.equal(find(id).providerConversations?.codex, 'codex-thread-1');
    const said = manager.logSince(id, 0).events.flatMap((logged) => (logged.ev.k === 'say' ? [logged.ev] : []));
    assert.equal(said.at(-1)?.provider, 'codex');
    assert.equal(find(id).providerSeen?.codex, find(id).lastSeq);
    manager.switchProvider(id, 'claude', 'limit');
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(processes.length, 1, 'nothing was under way: no turn before the next message');
    manager.send(id, 'what next?');
    await until(() => processes.length === 2);
    assert.equal(processes[1].launch.resume, true);
    assert.equal(processes[1].launch.sessionId, id);
    assert.match(processes[1].sent[0], /^Pendant ton absence, Codex a pris la suite/);
    assert.match(processes[1].sent[0], /what next\?$/);
    assert.match(processes[1].sent[0], /Codex : codex did the work/);
    assert.doesNotMatch(processes[1].sent[0], /first question/);
    assert.equal(find(id).provider, undefined);
    assert.equal(find(id).limitOrigin, undefined);
    turn(processes[1], id, 'back on it');
    manager.switchProvider(id, 'codex', 'user');
    manager.send(id, 'go on');
    await until(() => agents.length === 2);
    assert.equal((agents[1].launch as LaunchOptions & { acp?: { conversation?: string } }).acp?.conversation, 'codex-thread-1');
    await manager.shutdown();
  });
});

describe('a session on an agent: what only Claude Code does', () => {
  const onCodex = async (now?: () => number) => {
    const agents: FakeProcess[] = [];
    const spawnAcpProcess: ProcessFactory = (launch, handlers) => { const fake = new FakeProcess(launch, handlers); agents.push(fake); return fake; };
    const deps = { spawnAcpProcess, agentsReady: () => ['codex'], providerModel: () => 'from-settings' } as Partial<SessionManagerDeps>;
    const made = setup({}, undefined, now, undefined, undefined, deps);
    await made.manager.init();
    const { id } = await made.manager.create({ cwd: projectA(), text: 'go', provider: 'codex', effort: 'high', fastMode: true, providerModel: 'gpt-own' });
    return { ...made, agents, id };
  };

  it('starts on the model chosen for it, its effort and fast mode handed to the agent for its own options', async () => {
    const { manager, agents, id, find } = await onCodex();
    assert.equal(find(id).provider, 'codex');
    await until(() => agents.length === 1);
    const launch = agents[0].launch as { model?: string; effort?: string; fastMode?: boolean; options?: Record<string, string> };
    assert.equal(launch.model, 'gpt-own');
    assert.deepEqual([launch.effort, launch.fastMode, launch.options], ['high', true, undefined]);
    await manager.shutdown();
  });

  it('keeps a model tuned for it apart from Claude’s, and refuses effort, fast mode and ultracode', async () => {
    const { manager, id, find } = await onCodex();
    await manager.tune(id, { model: 'gpt-next' });
    assert.equal(find(id).providerModels?.codex, 'gpt-next');
    assert.equal(find(id).model, '');
    await assert.rejects(manager.tune(id, { effort: 'low' }), /seul Claude Code/, 'it said no effort option yet');
    await assert.rejects(manager.tune(id, { ultracode: true }), /seul Claude Code/);
    await manager.tune(id, { options: { reasoning_effort: 'high', speed: 'fast' } });
    await manager.tune(id, { options: { speed: '' } });
    assert.deepEqual(find(id).providerOptions, { codex: { reasoning_effort: 'high' } }, 'kept by agent; an empty value forgets the choice');
    await manager.shutdown();
  });

  it('refuses a copy, an aside, Remote Control, the inspected views and the MCP actions, and leaves its account alone', async () => {
    const { manager, id } = await onCodex();
    await assert.rejects(manager.duplicate(id), /Codex ne peut pas/);
    assert.throws(() => manager.aside(id, 'why?'), /Codex ne peut pas/);
    await assert.rejects(Promise.resolve().then(() => manager.remoteControl(id, true)), /Codex ne peut pas/);
    await assert.rejects(Promise.resolve().then(() => manager.inspect(id, 'context')), /Codex ne peut pas/);
    await assert.rejects(Promise.resolve().then(() => manager.mcpAction(id, 'acme', 'reconnect')), /Codex ne peut pas/);
    assert.equal(manager.setAccount(id, 'main'), false);
    await manager.shutdown();
  });

  it('takes the Claude account it is moved to while it waits to go back to Claude', async () => {
    const { manager, agents, id, find } = await onCodex();
    manager.send(id, 'work');
    await until(() => agents.length === 1);
    assert.equal(manager.setAccount(id, ''), false);
    assert.equal(manager.switchByHand(id, 'claude'), true);
    assert.deepEqual(find(id).pendingSwitch, { to: 'claude', reason: 'user' });
    assert.equal(manager.setAccount(id, ''), true);
    await manager.shutdown();
  });

  it('is skipped by the idle compaction', async () => {
    let clock = 1_000_000;
    const { manager, agents, id } = await onCodex(() => clock);
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    agents[0].handlers.onMessage({ type: 'assistant', message: { content: [{ type: 'text', text: 'Long answer' }], usage: { input_tokens: 120_000, output_tokens: 500 } } });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'Long answer', duration_ms: 9, modelUsage: { m: { contextWindow: 200_000 } } });
    clock += 31 * 60_000;
    manager.compactIdle(30);
    assert.equal(agents[0].sent.some((text) => text.startsWith('/compact')), false);
    await manager.shutdown();
  });
});

describe('Claude’s usage limit and the other agents', () => {
  const NOW = 1_790_000_000_000;
  const agentDeps = (extra: Partial<SessionManagerDeps> = {}) => {
    const agents: FakeProcess[] = [];
    const spawnAcpProcess: ProcessFactory = (launch, handlers) => { const fake = new FakeProcess(launch, handlers); agents.push(fake); return fake; };
    return { agents, deps: { spawnAcpProcess, agentsReady: (): WorkerCli[] => ['codex', 'gemini'], accountFallback: () => false, ...extra } as Partial<SessionManagerDeps> };
  };
  const providerOf = (fake: FakeProcess) => (fake.launch as LaunchOptions & { acp?: { provider: string } }).acp?.provider;
  const questionsOf = (messages: ServerMessage[]) => messages.flatMap((message) => (message.t === 'limitQuestions' ? [message.questions] : [])).at(-1) ?? [];

  it('automatic: the session goes on with the first agent ready, and back once the limit resets', async () => {
    let now = NOW;
    const { agents, deps } = agentDeps({ providerFallback: () => true, providerFallbackOrder: () => ['gemini', 'codex'] });
    const first = setup({}, undefined, () => now, undefined, undefined, deps);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'go' });
    first.processes[0].feed('rate-limit-hit');
    await until(() => agents.length === 1);
    assert.equal(providerOf(agents[0]), 'gemini');
    const info = first.find(id);
    assert.equal(info.limitOrigin?.agent, 'claude');
    assert.ok(info.limitOrigin?.backAt && info.limitOrigin.backAt > NOW);
    assert.equal(info.pausedUntil, undefined);
    assert.deepEqual(questionsOf(first.messages), []);
    agents[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: info.conversationId ?? id });
    agents[0].handlers.onMessage({ type: 'assistant', message: { id: 'g1', content: [{ type: 'text', text: 'gemini went on' }] } });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'gemini went on', duration_ms: 5 });
    const backAt = info.limitOrigin?.backAt as number;
    await first.manager.shutdown();
    now = backAt + 120_000;
    const second = setup({}, first.dataDir, () => now, undefined, undefined, deps);
    await second.manager.init();
    assert.equal(second.find(id).provider, undefined);
    assert.equal(second.processes.length, 0, 'Gemini had finished: Claude waits for the next message');
    second.manager.send(id, 'and now?');
    await until(() => second.processes.length === 1);
    assert.equal(second.processes[0].launch.resume, true);
    assert.match(second.processes[0].sent[0], /^Pendant ton absence, Gemini a pris la suite/);
    await second.manager.shutdown();
  });

  it('asked: one question for every session of the limit, the answer moves them all, a later one follows it', async () => {
    const { agents, deps } = agentDeps();
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const one = await manager.create({ cwd: projectA(), text: 'first' });
    const two = await manager.create({ cwd: projectA(), text: 'second' });
    processes[0].feed('rate-limit-hit');
    processes[1].feed('rate-limit-hit');
    const [question] = questionsOf(messages);
    assert.equal(question.direction, 'away');
    assert.deepEqual(question.sessions, [one.id, two.id]);
    assert.equal(agents.length, 0, 'nothing moves before the answer');
    assert.equal(manager.limitAnswer(question.id, 'codex'), true);
    await until(() => agents.length === 2);
    assert.deepEqual(agents.map(providerOf), ['codex', 'codex']);
    assert.deepEqual(questionsOf(messages), []);
    const three = await manager.create({ cwd: projectA(), text: 'third' });
    processes[2].feed('rate-limit-hit');
    await until(() => agents.length === 3);
    assert.equal(find(three.id).provider, 'codex');
    await manager.shutdown();
  });

  it('an API-key account (OpenRouter) is offered too: chosen, the session goes on on it in Claude Code, its conversation kept', async () => {
    const keyAccounts: SessionManagerDeps['accounts'] = {
      env: (id): Record<string, string> => (id === 'router' ? { ANTHROPIC_BASE_URL: 'https://openrouter.ai/api' } : {}), has: (id) => id === '' || id === 'router', nameOf: (id) => (id === 'router' ? 'OpenRouter' : 'main'),
      ids: () => ['router'], signedIn: () => true, onKey: (id) => id === 'router',
    };
    const { agents, deps } = agentDeps({ agentsReady: () => [], accounts: keyAccounts });
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    const [question] = questionsOf(messages);
    assert.ok(question, 'asked although no agent is ready');
    assert.equal(manager.limitAnswer(question.id, 'account:router'), true);
    await until(() => processes.length === 2);
    assert.equal(find(id).account, 'router');
    assert.equal(processes[1].launch.resume, true);
    assert.equal(processes[1].launch.env?.ANTHROPIC_BASE_URL, 'https://openrouter.ai/api');
    assert.equal(agents.length, 0);
    await manager.shutdown();
  });

  it('an answer naming an account that is not an API-key one leaves the question open', async () => {
    const { deps } = agentDeps();
    const { manager, processes, messages } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    const [question] = questionsOf(messages);
    assert.equal(manager.limitAnswer(question.id, 'account:taf'), false);
    assert.deepEqual(manager.openLimitQuestions().map((each) => each.id), [question.id], 'still open');
    await manager.shutdown();
  });

  it('tells the phones once per question, however many sessions join it', async () => {
    const told: string[] = [];
    const { deps } = agentDeps({ onLimitQuestion: (question) => told.push(`${question.direction} ${question.sessions.length}`) });
    const { manager, processes } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'first' });
    await manager.create({ cwd: projectA(), text: 'second' });
    processes[0].feed('rate-limit-hit');
    processes[1].feed('rate-limit-hit');
    assert.deepEqual(told, ['away 1']);
    await manager.shutdown();
  });

  const agentLimit = (fake: FakeProcess, id: string) => {
    fake.handlers.onMessage({ type: 'system', subtype: 'init', model: 'codex', slash_commands: [], session_id: id });
    fake.handlers.onMessage({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', resetsAt: NOW / 1000 + 3600, rateLimitType: 'five_hour' } });
    fake.handlers.onMessage({ type: 'result', subtype: 'error_during_execution', is_error: true, result: 'You have hit your usage limit.', duration_ms: 5, limit: true });
  };

  it('an agent at its own quota asks too: Claude or the other agent, saying which agent is out', async () => {
    const { agents, deps } = agentDeps();
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go', provider: 'codex' });
    await until(() => agents.length === 1);
    agentLimit(agents[0], id);
    assert.ok(find(id).pausedUntil);
    const [question] = questionsOf(messages);
    assert.equal(question.agent, 'codex');
    assert.deepEqual(manager.limitOptions(question, false).map((option) => option.choice), ['claude', 'gemini', 'wait']);
    assert.equal(manager.limitAnswer(question.id, 'claude'), true);
    await until(() => processes.length === 1);
    assert.equal(find(id).provider, undefined);
    assert.equal(find(id).pausedUntil, undefined);
    await manager.shutdown();
  });

  it('an agent at its own quota, automatic: the next agent of the order takes over, never itself', async () => {
    const { agents, deps } = agentDeps({ providerFallback: () => true, defaultProvider: () => 'codex', providerFallbackOrder: () => ['codex', 'gemini'] });
    const { manager, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go', provider: 'codex' });
    await until(() => agents.length === 1);
    agentLimit(agents[0], id);
    await until(() => agents.length === 2);
    assert.equal(providerOf(agents[1]), 'gemini');
    assert.equal(find(id).provider, 'gemini');
    assert.equal(find(id).limitOrigin?.agent, 'codex', 'it goes back to Codex, not Claude');
    await manager.shutdown();
  });

  it('some of the sessions only: those go on, the others wait, and a later one asks again', async () => {
    const { agents, deps } = agentDeps();
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const one = await manager.create({ cwd: projectA(), text: 'first' });
    const two = await manager.create({ cwd: projectA(), text: 'second' });
    processes[0].feed('rate-limit-hit');
    processes[1].feed('rate-limit-hit');
    const [question] = questionsOf(messages);
    assert.equal(manager.limitAnswer(question.id, 'codex', ['nobody']), false);
    assert.equal(manager.limitAnswer(question.id, 'codex', [two.id]), true);
    await until(() => agents.length === 1);
    assert.equal(find(two.id).provider, 'codex');
    assert.equal(find(one.id).provider, undefined);
    assert.ok(find(one.id).pausedUntil);
    assert.deepEqual(questionsOf(messages), []);
    const three = await manager.create({ cwd: projectA(), text: 'third' });
    processes[2].feed('rate-limit-hit');
    assert.deepEqual(questionsOf(messages).map((each) => each.sessions), [[three.id]]);
    await manager.shutdown();
  });

  it('nobody to take over: nothing is asked', async () => {
    const { deps } = agentDeps({ agentsReady: () => [] });
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    assert.ok(find(id).pausedUntil);
    assert.deepEqual(questionsOf(messages), []);
    await manager.shutdown();
  });

  it('goes back to the agent it left, asked, even after another limit on the way', async () => {
    let now = NOW;
    let ready: WorkerCli[] = ['codex', 'gemini', 'kimi'];
    const { agents, deps } = agentDeps({ agentsReady: () => ready });
    const first = setup({}, undefined, () => now, undefined, undefined, deps);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'go', provider: 'gemini' });
    await until(() => agents.length === 1);
    agentLimit(agents[0], id);
    first.manager.limitAnswer(questionsOf(first.messages)[0].id, 'codex');
    await until(() => agents.length === 2);
    agentLimit(agents[1], id);
    const [again] = questionsOf(first.messages);
    assert.equal(again.agent, 'codex');
    assert.deepEqual(first.manager.limitOptions(again, false).map((option) => option.choice), ['claude', 'kimi', 'wait'], 'Gemini is still at its limit');
    first.manager.limitAnswer(again.id, 'kimi');
    await until(() => agents.length === 3);
    const origin = first.find(id).limitOrigin;
    assert.equal(origin?.agent, 'gemini');
    agents[2].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    await first.manager.shutdown();
    now = (origin?.backAt as number) + 120_000;
    ready = ['codex', 'kimi'];
    const late = setup({}, first.dataDir, () => now, undefined, undefined, deps);
    await late.manager.init();
    assert.deepEqual(questionsOf(late.messages), [], 'Gemini is not signed in: not asked yet');
    assert.ok(late.find(id).limitOrigin?.backAt);
    await late.manager.shutdown();
    ready = ['codex', 'gemini', 'kimi'];
    const second = setup({}, first.dataDir, () => now, undefined, undefined, deps);
    await second.manager.init();
    const [back] = questionsOf(second.messages);
    assert.equal(back.direction, 'back');
    assert.equal(back.agent, 'gemini');
    assert.deepEqual(second.manager.limitOptions(back, false).map((option) => option.choice), ['gemini', 'stay']);
    assert.match(second.manager.limitWords(back).title, /^Gemini est de retour/);
    assert.equal(second.manager.limitAnswer(back.id, 'codex'), false, 'only where it came from');
    assert.equal(second.manager.limitAnswer(back.id, 'gemini'), true);
    assert.equal(second.find(id).provider, 'gemini');
    assert.equal(second.find(id).limitOrigin, undefined);
    await second.manager.shutdown();
  });

  it('staying from its own banner drops the offer for that session alone', async () => {
    const { agents, deps } = agentDeps();
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    manager.limitAnswer(questionsOf(messages)[0].id, 'codex');
    await until(() => agents.length === 1);
    assert.equal(manager.switchByHand(id, 'codex'), true);
    assert.equal(find(id).provider, 'codex');
    assert.equal(find(id).limitOrigin, undefined);
    await manager.shutdown();
  });

  it('wait keeps the sessions paused', async () => {
    const { agents, deps } = agentDeps();
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    const [question] = questionsOf(messages);
    manager.limitAnswer(question.id, 'wait');
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(agents.length, 0);
    assert.ok(find(id).pausedUntil);
    await manager.shutdown();
  });

  it('back asked: stay keeps them on the agent with no more offer', async () => {
    let now = NOW;
    const { agents, deps } = agentDeps();
    const first = setup({}, undefined, () => now, undefined, undefined, deps);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'go' });
    first.processes[0].feed('rate-limit-hit');
    first.manager.limitAnswer(questionsOf(first.messages)[0].id, 'codex');
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    const backAt = first.find(id).limitOrigin?.backAt as number;
    await first.manager.shutdown();
    now = backAt + 120_000;
    const second = setup({}, first.dataDir, () => now, undefined, undefined, deps);
    await second.manager.init();
    const [back] = questionsOf(second.messages);
    assert.equal(back.direction, 'back');
    assert.deepEqual(back.sessions, [id]);
    second.manager.limitAnswer(back.id, 'stay');
    assert.equal(second.find(id).provider, 'codex');
    assert.equal(second.find(id).limitOrigin, undefined);
    await second.manager.shutdown();
  });

  it('restart keeps the question', async () => {
    const { deps } = agentDeps();
    const first = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await first.manager.init();
    await first.manager.create({ cwd: projectA(), text: 'go' });
    first.processes[0].feed('rate-limit-hit');
    const [question] = questionsOf(first.messages);
    await first.manager.shutdown();
    const second = setup({}, first.dataDir, () => NOW, undefined, undefined, deps);
    await second.manager.init();
    assert.deepEqual(second.manager.openLimitQuestions(), [question]);
    await second.manager.shutdown();
  });

  it('untrusted sessions never join', async () => {
    const { deps } = agentDeps();
    const { manager, messages, dataDir } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    mkdirSync(dataDir, { recursive: true });
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, commands: [], sessions: [{ id: 'u-1', name: 'Iris', cwd: projectA(), state: 'wait', model: '', turns: 1, resumable: true, untrusted: true }] }));
    await manager.init();
    manager.send('u-1', 'go');
    await until(() => manager.list().length === 1);
    assert.deepEqual(questionsOf(messages), []);
    await manager.shutdown();
  });
});

describe('what a session spends', () => {
  const NOT_CLAUDE = { type: 'agent_usage', used: 10, size: 100, cost_usd: 3, model: 'agent-model' };
  const accountsDeps = (spent: [string, number][]): Partial<SessionManagerDeps> => ({
    accounts: {
      env: () => ({}), has: (id) => id === '' || id === 'budget' || id === 'local', nameOf: (id) => id || 'main', ids: () => ['budget', 'local'], signedIn: () => true,
      free: (id) => id === 'local', spend: (id, dollars) => { spent.push([id, dollars]); },
    },
  });

  it('is never charged to a Claude account\'s budget when it runs on an agent', async () => {
    const spent: [string, number][] = [];
    const agents: FakeProcess[] = [];
    const spawnAcpProcess: ProcessFactory = (launch, handlers) => { const fake = new FakeProcess(launch, handlers); agents.push(fake); return fake; };
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, { ...accountsDeps(spent), spawnAcpProcess, agentsReady: () => ['codex'] });
    await manager.init();
    const onClaude = await manager.create({ cwd: projectA(), text: 'go', account: 'budget' });
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'msg_1', model: 'claude-opus-5-5', usage: { input_tokens: 1000, output_tokens: 1000 }, content: [{ type: 'text', text: 'hi' }] } });
    assert.equal(spent.length, 1, 'a Claude session is charged to its account');
    assert.equal(spent[0][0], 'budget');
    const onAgent = await manager.create({ cwd: projectA(), text: 'go', provider: 'codex', account: 'budget' });
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage(NOT_CLAUDE);
    assert.equal(find(onAgent.id).provider, 'codex');
    assert.equal(find(onClaude.id).provider, undefined);
    assert.equal(spent.length, 1, 'the agent\'s dollars stay out of every Claude account');
    agents[0].handlers.onMessage(NOT_CLAUDE);
    assert.equal(find(onAgent.id).agentCostUsd, 6, 'what the agent said it spent, for its context gauge (Claude Code is never asked)');
    assert.equal(find(onClaude.id).agentCostUsd, undefined, 'a session on Claude asks Claude Code (/usage)');
    await manager.shutdown();
  });

  it('is zero on a model of this computer, whatever price its name matches', async () => {
    const spent: [string, number][] = [];
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, accountsDeps(spent));
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), account: 'local' }, { trigger: { id: 'abcdef1234', name: 'Nightly' }, caps: { cost: 1, minutes: 0 } });
    manager.send(id, 'go');
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'msg_1', model: 'claude-opus-5-5', usage: { input_tokens: 5_000_000, output_tokens: 1_000_000 }, content: [{ type: 'text', text: 'long' }] } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    assert.equal(find(id).account, 'local');
    assert.equal(processes[0].alive, true, 'no cost cap is reached when nothing is paid');
    assert.ok(spent.every(([, dollars]) => dollars === 0));
    await manager.shutdown();
  });
});

describe('a relay that keeps the thread (#99)', () => {
  const NOW = 1_790_000_000_000;
  const relayDeps = (ready: WorkerCli[] = ['codex', 'gemini'], extra: Partial<SessionManagerDeps> = {}) => {
    const agents: FakeProcess[] = [];
    const spawnAcpProcess: ProcessFactory = (launch, handlers) => { const fake = new FakeProcess(launch, handlers); agents.push(fake); return fake; };
    return { agents, deps: { spawnAcpProcess, agentsReady: () => ready, accountFallback: () => false, ...extra } as Partial<SessionManagerDeps> };
  };
  const providerOf = (fake: FakeProcess) => (fake.launch as AcpLaunch).provider;
  const turn = (fake: FakeProcess, id: string, text: string) => {
    fake.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    fake.handlers.onMessage({ type: 'assistant', message: { id: `m-${text}`, content: [{ type: 'text', text }] } });
    fake.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: text, duration_ms: 5 });
  };
  const failed = (fake: FakeProcess) => fake.handlers.onMessage({ type: 'result', subtype: 'error_during_execution', is_error: true, result: 'boom', duration_ms: 5 });
  const busyAgent = (fake: FakeProcess, id: string) => {
    fake.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    fake.handlers.onMessage({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', rateLimitType: 'five_hour' } });
    fake.handlers.onMessage({ type: 'result', subtype: 'error_during_execution', is_error: true, result: '429 Too Many Requests', duration_ms: 5, limit: true });
  };
  const conversation = (fake: FakeProcess, id: string) => (fake.launch as AcpLaunch).onConversation(id);
  const takesOver = (manager: SessionManager, id: string) => manager.logSince(id, 0).events.flatMap((logged) => (logged.ev.k === 'note' && /prend la suite/.test(logged.ev.text) ? [logged.ev.text] : []));

  it('Codex, Claude and Codex again with no message, a question to Codex, then Claude: Claude gets the whole thread, under one line saying it takes over', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex' });
    await until(() => agents.length === 1);
    conversation(agents[0], 'codex-1');
    turn(agents[0], id, 'codex looked at it');
    assert.equal(manager.switchByHand(id, 'claude'), true);
    assert.equal(manager.switchByHand(id, 'codex'), true);
    manager.send(id, 'What did you change?');
    await until(() => agents.length === 2);
    assert.deepEqual(agents[1].sent, ['What did you change?'], 'Codex has seen it all: nothing to tell it');
    turn(agents[1], id, 'codex changed the form');
    assert.equal(manager.switchByHand(id, 'claude'), true);
    manager.send(id, 'go on');
    await until(() => processes.length === 1);
    assert.match(processes[0].sent[0], /^Tu reprends une session commencée avec Codex/);
    assert.match(processes[0].sent[0], /Utilisateur : Fix the login form[\s\S]*Codex : codex looked at it[\s\S]*Utilisateur : What did you change\?[\s\S]*Codex : codex changed the form[\s\S]*go on$/);
    assert.deepEqual(takesOver(manager, id), ['Claude prend la suite.'], 'the switches with no message between are one line');
    await manager.shutdown();
  });

  it('a handoff whose first turn on the agent fails goes again with the next message, by the limit or by hand', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form' });
    turn(processes[0], id, 'Claude fixed it');
    assert.equal(manager.switchProvider(id, 'codex', 'limit'), true);
    await until(() => agents.length === 1);
    assert.match(agents[0].sent[0], /Claude : Claude fixed it/);
    failed(agents[0]);
    assert.equal(find(id).providerSeen?.codex, undefined, 'it never answered');
    manager.send(id, 'try again');
    await until(() => agents[0].sent.length === 2);
    assert.match(agents[0].sent[1], /Claude : Claude fixed it[\s\S]*try again$/);
    turn(agents[0], id, 'codex did it');
    assert.equal(find(id).pendingHandoff, undefined);
    assert.equal(manager.switchByHand(id, 'claude'), true);
    manager.send(id, 'Now add a test');
    await until(() => processes.length === 2);
    failed(processes[1]);
    manager.send(id, 'once more');
    await until(() => processes[1].sent.length === 2);
    assert.match(processes[1].sent[1], /Codex : codex did it[\s\S]*once more$/);
    await manager.shutdown();
  });

  it('a switch asked during a turn shows as waiting, and happens when Claude dies instead of ending it', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    assert.equal(manager.switchByHand(id, 'codex'), true);
    assert.deepEqual(find(id).pendingSwitch, { to: 'codex', reason: 'user' });
    processes[0].exit(1, null, 'crashed');
    assert.equal(find(id).provider, 'codex');
    assert.equal(find(id).pendingSwitch, undefined);
    manager.send(id, 'next');
    await until(() => agents.length === 1);
    assert.equal(processes.length, 1, 'never sent to Claude');
    await manager.shutdown();
  });

  it('a second switch asked while the first one stops the process wins once it is gone', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    turn(processes[0], id, 'done');
    processes[0].stop = (graceMs: number) => { processes[0].stopCalls.push(graceMs); return Promise.resolve(); };
    assert.equal(manager.switchByHand(id, 'codex'), true);
    assert.equal(processes[0].alive, true, 'still stopping');
    assert.equal(manager.switchByHand(id, 'gemini'), true);
    assert.deepEqual(find(id).pendingSwitch, { to: 'gemini', reason: 'user' });
    processes[0].exit(0, null, '');
    assert.equal(find(id).provider, 'gemini');
    manager.send(id, 'next');
    await until(() => agents.length === 1);
    assert.equal(providerOf(agents[0]), 'gemini');
    await manager.shutdown();
  });

  it('choosing again the provider it is on calls off a switch still waiting', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    manager.switchByHand(id, 'codex');
    assert.equal(manager.switchByHand(id, 'claude'), true);
    assert.equal(find(id).pendingSwitch, undefined);
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(agents.length, 0);
    assert.equal(find(id).provider, undefined);
    await manager.shutdown();
  });

  it('an agent that lost its conversation is told the thread up to the message it is sent, never that message again', async () => {
    const { agents, deps } = relayDeps();
    const { manager } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex' });
    await until(() => agents.length === 1);
    conversation(agents[0], 'codex-1');
    turn(agents[0], id, 'codex did it');
    agents[0].exit(0, null, '');
    manager.send(id, 'Now the signup form');
    await until(() => agents.length === 2);
    const launch = agents[1].launch as AcpLaunch;
    assert.equal(launch.conversation, 'codex-1');
    assert.deepEqual(agents[1].sent, ['Now the signup form']);
    const history = launch.history?.() ?? '';
    assert.match(history, /Utilisateur : Fix the login form[\s\S]*Codex : codex did it/);
    assert.doesNotMatch(history, /Now the signup form/);
    await manager.shutdown();
  });

  it('an agent whose conversation was dropped gets the whole thread with its next message', async () => {
    const { agents, deps } = relayDeps();
    const { manager } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'codex' });
    await until(() => agents.length === 1);
    conversation(agents[0], 'codex-1');
    turn(agents[0], id, 'codex did it');
    conversation(agents[0], '');
    agents[0].exit(0, null, '');
    manager.send(id, 'Now the signup form');
    await until(() => agents.length === 2);
    assert.match(agents[1].sent[0], /Utilisateur : Fix the login form[\s\S]*Codex : codex did it[\s\S]*Now the signup form$/);
    await manager.shutdown();
  });

  it('keeps an agent\'s conversation and a switch waiting through a restart, whatever characters its id has', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, find, dataDir } = setup({}, undefined, undefined, undefined, undefined, deps);
    mkdirSync(dataDir, { recursive: true });
    writeFileSync(path.join(dataDir, 'sessions.json'), JSON.stringify({ version: 1, commands: [], sessions: [
      { id: 'agent-2', name: 'Iris', cwd: projectA(), state: 'closed', model: '', turns: 1, resumable: false, provider: 'opencode', providerConversations: { opencode: 'ses.2026:abc/1' }, pendingSwitch: { to: 'claude', reason: 'user' } },
    ] }));
    await manager.init();
    assert.equal(find('agent-2').providerConversations?.opencode, 'ses.2026:abc/1');
    assert.deepEqual(find('agent-2').pendingSwitch, { to: 'claude', reason: 'user' });
    manager.send('agent-2', 'hello again');
    await until(() => processes.length === 1);
    assert.equal(agents.length, 0, 'the switch waiting is done before its next message leaves');
    assert.equal(find('agent-2').provider, undefined);
    await manager.shutdown();
  });

  it('a short rate limit of an agent that names no reset sends the message again shortly, then pauses an hour, never until Claude\'s reset', async () => {
    const { agents, deps } = relayDeps();
    const { manager, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form', provider: 'gemini' });
    await until(() => agents.length === 1);
    conversation(agents[0], 'gemini-1');
    for (let tries = 1; tries <= 3; tries++) {
      busyAgent(agents[0], id);
      assert.equal(find(id).pausedUntil, undefined, `not paused after ${tries} short limits`);
      assert.equal(find(id).queued?.[0]?.text, 'Fix the login form');
      manager.sendNow(id);
      assert.equal(agents[0].sent.length, tries + 1);
      assert.equal(agents[0].sent.at(-1), 'Fix the login form');
    }
    assert.ok(manager.logSince(id, 0).events.some((logged) => logged.ev.k === 'note' && /Gemini est saturé un instant/.test(logged.ev.text)));
    busyAgent(agents[0], id);
    assert.equal(find(id).pausedUntil, NOW + 3_600_000);
    await manager.shutdown();
  });

  it('back on Claude from a paused agent with nothing new to tell: Claude is told to go on', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, messages, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Fix the login form' });
    turn(processes[0], id, 'Claude fixed it');
    manager.switchProvider(id, 'codex', 'limit');
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'codex', slash_commands: [], session_id: id });
    agents[0].handlers.onMessage({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', resetsAt: NOW / 1000 + 3600, rateLimitType: 'five_hour' } });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'error_during_execution', is_error: true, result: 'You have hit your usage limit.', duration_ms: 5, limit: true });
    assert.ok(find(id).pausedUntil);
    const question = messages.flatMap((message) => (message.t === 'limitQuestions' ? [message.questions] : [])).at(-1)?.[0];
    assert.ok(question);
    assert.equal(manager.limitAnswer(question.id, 'claude'), true);
    await until(() => processes.length === 2);
    assert.equal(processes[1].sent[0], st.limit.resume(0));
    assert.equal(find(id).pausedUntil, undefined);
    await manager.shutdown();
  });

  it('a limit answer naming an agent at its own limit is refused, and works again once its session goes on', async () => {
    const { agents, deps } = relayDeps(['codex', 'gemini']);
    const { manager, messages, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const onCodex = await manager.create({ cwd: projectA(), text: 'go', provider: 'codex' });
    await until(() => agents.length === 1);
    atLimit(agents[0], onCodex.id);
    await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    const question = questions(messages).find((each) => !each.agent)!;
    assert.equal(manager.limitAnswer(question.id, 'codex'), false);
    assert.deepEqual(manager.openLimitQuestions().some((each) => each.id === question.id), true, 'still open');
    manager.resumeNow(onCodex.id);
    assert.deepEqual(agentsAtLimit([find(onCodex.id)], NOW), []);
    assert.equal(manager.limitAnswer(question.id, 'codex'), true);
    await manager.shutdown();
  });

  it('a limit answer naming an agent that is not ready, or Claude when Claude Code is missing, is refused', async () => {
    let ready: WorkerCli[] = ['codex', 'gemini'];
    const { agents, deps } = relayDeps(undefined, { spawnProcess: null });
    const { manager, messages } = setup({}, undefined, () => NOW, undefined, undefined, { ...deps, agentsReady: () => ready });
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go', provider: 'codex' });
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'codex', slash_commands: [], session_id: id });
    agents[0].handlers.onMessage({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', resetsAt: NOW / 1000 + 3600, rateLimitType: 'five_hour' } });
    agents[0].handlers.onMessage({ type: 'result', subtype: 'error_during_execution', is_error: true, result: 'You have hit your usage limit.', duration_ms: 5, limit: true });
    const question = messages.flatMap((message) => (message.t === 'limitQuestions' ? [message.questions] : [])).at(-1)?.[0];
    assert.ok(question);
    assert.deepEqual(manager.limitOptions(question, false).map((option) => option.choice), ['gemini', 'wait'], 'no Claude without Claude Code');
    assert.equal(manager.limitAnswer(question.id, 'claude'), false);
    ready = ['codex'];
    assert.equal(manager.limitAnswer(question.id, 'gemini'), false);
    assert.deepEqual(manager.openLimitQuestions().map((each) => each.id), [question.id], 'still open');
    await manager.shutdown();
  });

  it('an agent asked for in a folder that was never approved starts the session on Claude, and the thread says so', async () => {
    const folder = path.join(root, `project-agent-hooks-${++counter}`);
    mkdirSync(path.join(folder, '.claude'), { recursive: true });
    writeFileSync(path.join(folder, '.claude', 'settings.json'), JSON.stringify({ hooks: { SessionStart: [{ hooks: [{ type: 'command', command: 'echo hi' }] }] } }));
    const { agents, deps } = relayDeps();
    const { manager, processes, find } = setup({}, undefined, undefined, path.join(base, 'no-home'), undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: folder, text: 'hi', trust: 'restricted', provider: 'codex' });
    assert.equal(find(id).provider, undefined);
    await until(() => processes.length === 1);
    assert.equal(agents.length, 0);
    assert.ok(manager.logSince(id, 0).events.some((logged) => logged.ev.k === 'note' && logged.ev.text === st.sessions.agentUntrustedStart('Codex')));
    await manager.shutdown();
  });

  it('what a session on an agent spends counts toward its cost cap, whatever its Claude account', async () => {
    const { agents, deps } = relayDeps(['codex'], { accounts: { env: () => ({}), has: () => true, nameOf: () => 'local', ids: () => [], signedIn: () => true, free: () => true } as SessionManagerDeps['accounts'] });
    const { manager, find } = setup({}, undefined, undefined, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go', provider: 'codex' }, { caps: { cost: 1, minutes: 0 } });
    await until(() => agents.length === 1);
    agents[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    agents[0].handlers.onMessage({ type: 'agent_usage', used: 5000, size: 200000, cost_usd: 2, model: 'gpt-x' });
    await until(() => find(id).state === 'closed');
    await manager.shutdown();
  });

  const atLimit = (fake: FakeProcess, id: string, resetsAt = NOW / 1000 + 3600) => {
    fake.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: id });
    fake.handlers.onMessage({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', resetsAt, rateLimitType: 'five_hour' } });
    fake.handlers.onMessage({ type: 'result', subtype: 'error_during_execution', is_error: true, result: 'You have hit your usage limit.', duration_ms: 5, limit: true });
  };
  const questions = (messages: ServerMessage[]) => messages.flatMap((message) => (message.t === 'limitQuestions' ? [message.questions] : [])).at(-1) ?? [];
  const pause = () => new Promise((resolve) => setTimeout(resolve, 30));
  /** The session id of the rate-limit-hit fixture: a session that saw it starts from it, so the fixture reads as its own. */
  const LIMIT_CONVERSATION = '5f0c2a8e-61b3-4d0e-9a8e-2b7c41d0e6a1';

  it('an agent at its own limit is never taken again before its reset: from Claude to Codex to Gemini, then the session stays paused', async () => {
    const { agents, deps } = relayDeps(['codex', 'gemini'], { providerFallback: () => true, providerFallbackOrder: () => ['codex', 'gemini'] });
    const { manager, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    await until(() => agents.length === 1);
    assert.equal(providerOf(agents[0]), 'codex');
    atLimit(agents[0], id);
    await until(() => agents.length === 2);
    assert.equal(providerOf(agents[1]), 'gemini');
    atLimit(agents[1], id);
    await pause();
    assert.equal(agents.length, 2, 'Codex has not reset yet');
    assert.equal(processes.length, 1, 'nor has Claude');
    assert.equal(find(id).provider, 'gemini');
    assert.ok(find(id).pausedUntil);
    assert.deepEqual(agentsAtLimit([find(id)], NOW).sort(), ['codex', 'gemini'], 'the page sees both from the session');
    await manager.shutdown();
  });

  const twoAccounts = (paid = false): SessionManagerDeps['accounts'] => ({
    env: () => ({}), has: (id) => id === '' || id === 'second', nameOf: (id) => id || 'main', ids: () => ['second'], signedIn: () => true,
    onKey: (id) => paid && id === 'second',
  });

  it('follows one order for accounts and agents: Claude, then Codex, then the second Claude account', async () => {
    const { agents, deps } = relayDeps(['codex'], { accounts: twoAccounts(), accountFallback: () => true, providerFallback: () => true, providerFallbackOrder: () => ['claude', 'codex', 'account:second'] });
    const { manager, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    await until(() => agents.length === 1);
    assert.equal(find(id).account, undefined);
    atLimit(agents[0], id);
    await until(() => processes.length === 2);
    assert.equal(find(id).provider, undefined);
    assert.equal(find(id).account, 'second');
    await manager.shutdown();
  });

  it('goes on an account paid per use only once the user put it in the order, and never for a run', async () => {
    for (const [order, trigger, account] of [
      [['claude'], undefined, undefined],
      [['claude', 'account:second'], undefined, 'second'],
      [['claude', 'account:second'], { id: 't1', name: 'Nightly' }, undefined],
    ] as const) {
      const { deps } = relayDeps([], { accounts: twoAccounts(true), accountFallback: () => true, providerFallbackOrder: () => [...order] });
      const { manager, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
      await manager.init();
      const { id } = await manager.create({ cwd: projectA(), text: 'go' }, trigger ? { trigger } : {});
      processes[0].feed('rate-limit-hit');
      await pause();
      assert.equal(find(id).account, account);
      await manager.shutdown();
    }
  });

  it('never goes on, nor offers, an account or an agent the user turned off as a relay', async () => {
    const { agents, deps } = relayDeps(['codex', 'gemini'], { accounts: twoAccounts(), accountFallback: () => true, providerFallback: () => true, providerFallbackOrder: () => ['claude', 'account:second', 'codex', 'gemini'], relaysOff: () => ['account:second', 'codex'] });
    const { manager, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    await until(() => agents.length === 1);
    assert.equal(providerOf(agents[0]), 'gemini');
    assert.equal(find(id).account, undefined);
    await manager.shutdown();

    const asking = relayDeps(['codex', 'gemini'], { accounts: twoAccounts(), relaysOff: () => ['account:second', 'codex'] });
    const asked = setup({}, undefined, () => NOW, undefined, undefined, asking.deps);
    await asked.manager.init();
    await asked.manager.create({ cwd: projectA(), text: 'go' });
    asked.processes[0].feed('rate-limit-hit');
    const [question] = questions(asked.messages);
    const choices = asked.manager.limitOptions(question, true).map((option) => option.choice);
    assert.ok(choices.includes('gemini'));
    assert.ok(!choices.includes('account:second') && !choices.includes('codex'));
    await asked.manager.shutdown();
  });

  it('a limit question offers the other subscription when moving on its own is off', async () => {
    const { deps } = relayDeps(['codex'], { accounts: twoAccounts() });
    const { manager, processes, find, messages } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].feed('rate-limit-hit');
    const [question] = questions(messages);
    assert.ok(manager.limitOptions(question, true).some((option) => option.choice === 'account:second'));
    assert.equal(manager.limitAnswer(question.id, 'account:second'), true);
    await until(() => processes.length === 2);
    assert.equal(find(id).account, 'second');
    await manager.shutdown();
  });

  it('a limit question answered after its session went back to Claude leaves it there', async () => {
    let now = NOW;
    const { agents, deps } = relayDeps();
    const first = setup({}, undefined, () => now, undefined, undefined, deps);
    await first.manager.init();
    const { id } = await first.manager.create({ cwd: projectA(), text: 'go' });
    first.processes[0].feed('rate-limit-hit');
    assert.equal(first.manager.limitAnswer(questions(first.messages)[0].id, 'codex'), true);
    await until(() => agents.length === 1);
    const backAt = first.find(id).limitOrigin?.backAt as number;
    atLimit(agents[0], id, backAt / 1000 + 7200);
    const [codexOut] = questions(first.messages);
    assert.equal(codexOut.agent, 'codex');
    await first.manager.shutdown();
    now = backAt + 120_000;
    const second = setup({}, first.dataDir, () => now, undefined, undefined, deps);
    await second.manager.init();
    const back = second.manager.openLimitQuestions().find((question) => question.direction === 'back');
    assert.ok(back);
    assert.equal(second.manager.limitAnswer(back.id, 'claude'), true);
    await until(() => second.processes.length === 1);
    assert.equal(second.find(id).provider, undefined);
    second.manager.limitAnswer(codexOut.id, 'gemini');
    await pause();
    assert.equal(second.find(id).pendingSwitch, undefined);
    assert.equal(second.find(id).provider, undefined);
    assert.equal(agents.length, 1);
    await second.manager.shutdown();
  });

  it('a switch the limit asked, waiting for a sub-agent, is called off when the limit resets first', async () => {
    const { agents, deps } = relayDeps(['codex'], { providerFallback: () => true });
    const { manager, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    processes[0].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: LIMIT_CONVERSATION });
    processes[0].handlers.onMessage({ type: 'assistant', message: { id: 'a', content: [{ type: 'tool_use', id: 'task-1', name: 'Agent', input: { subagent_type: 'general-purpose', description: 'look', prompt: 'p', run_in_background: true } }] } });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'working on it', duration_ms: 5 });
    manager.send(id, 'next');
    processes[0].feed('rate-limit-hit', 1);
    assert.ok(find(id).pausedUntil);
    assert.deepEqual(find(id).pendingSwitch, { to: 'codex', reason: 'limit' });
    manager.resumeNow(id);
    assert.equal(find(id).pendingSwitch, undefined);
    processes[0].handlers.onMessage({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'task-1', content: 'done' }] } });
    processes[0].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'went on', duration_ms: 5 });
    await pause();
    assert.equal(agents.length, 0);
    assert.equal(find(id).provider, undefined);
    await manager.shutdown();
  });

  it('after /clear, a handoff tells nothing from before it, and an agent seen before starts a new conversation', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'Topic A please' });
    turn(processes[0], id, 'about A');
    assert.equal(manager.switchByHand(id, 'codex'), true);
    manager.send(id, 'more on A');
    await until(() => agents.length === 1);
    conversation(agents[0], 'codex-1');
    turn(agents[0], id, 'codex did A');
    assert.equal(manager.switchByHand(id, 'claude'), true);
    manager.send(id, '/clear');
    await until(() => processes.length === 2);
    processes[1].handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: 'after-clear' });
    processes[1].handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: '', duration_ms: 5 });
    await until(() => find(id).state === 'wait');
    assert.equal(find(id).pendingHandoff, undefined);
    manager.send(id, 'Topic B please');
    turn(processes[1], 'after-clear', 'about B');
    assert.doesNotMatch(processes[1].sent.at(-1) ?? '', /codex did A/);
    assert.equal(manager.switchByHand(id, 'codex'), true);
    manager.send(id, 'go on');
    await until(() => agents.length === 2);
    assert.equal((agents[1].launch as AcpLaunch).conversation, undefined);
    assert.match(agents[1].sent[0], /Topic B please[\s\S]*about B[\s\S]*go on$/);
    assert.doesNotMatch(agents[1].sent[0], /Topic A|about A|codex did A/);
    await manager.shutdown();
  });

  it('an agent turned off takes no session: a switch waiting for it is called off, and a session on it does not start again', async () => {
    const off = new Set<WorkerCli>();
    const { agents, deps } = relayDeps(['codex', 'gemini'], { agentOff: (cli) => off.has(cli) });
    const { manager, processes, find } = setup({}, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'go' });
    assert.equal(manager.switchProvider(id, 'codex', 'user'), true);
    assert.equal(find(id).pendingSwitch?.to, 'codex');
    off.add('codex');
    turn(processes[0], id, 'done');
    await pause();
    assert.equal(find(id).pendingSwitch, undefined);
    assert.equal(find(id).provider, undefined);
    assert.ok(manager.logSince(id, 0).events.some((logged) => logged.ev.k === 'note' && logged.ev.text === st.sessions.providerOff('Codex')));
    const other = await manager.create({ cwd: projectA(), text: 'hello', provider: 'gemini' });
    await until(() => agents.length === 1);
    turn(agents[0], other.id, 'hi');
    agents[0].exit(0, null, '');
    off.add('gemini');
    assert.throws(() => manager.send(other.id, 'again'), new RegExp(st.sessions.providerOff('Gemini').slice(0, 20)));
    assert.equal(agents.length, 1);
    await manager.shutdown();
  });

  it('a handoff left in the queue for one agent is never sent to the next provider', async () => {
    const { agents, deps } = relayDeps();
    const { manager, processes, find } = setup({ maxLive: 1 }, undefined, () => NOW, undefined, undefined, deps);
    await manager.init();
    const waiting = await manager.create({ cwd: projectA(), text: 'first' });
    turn(processes[0], waiting.id, 'first done');
    await manager.create({ cwd: projectA(), text: 'busy one' });
    await until(() => processes.length === 2 && !processes[0].alive);
    assert.equal(manager.switchProvider(waiting.id, 'codex', 'limit'), true);
    await pause();
    assert.equal(agents.length, 0, 'no room for Codex');
    assert.equal(find(waiting.id).queued?.[0]?.handoff, 'codex');
    assert.equal(manager.switchByHand(waiting.id, 'claude'), true);
    await pause();
    assert.equal(find(waiting.id).queued, undefined, 'Claude missed nothing: no thread is told to it');
    await manager.shutdown();
  });
});

describe('the apps of the Mac', () => {
  const computer = computerMcpConfig('https://h/computer/s/k');
  /** a session has them on when its id is in `on` */
  const switched = (more: Partial<SessionManagerDeps> = {}) => {
    const on = new Set<string>();
    const deps: Partial<SessionManagerDeps> = { browserMcp: () => ({ mcpConfig: browserMcpConfig('https://h/cdp', {}) }), computerMcp: (id) => (on.has(id) ? computer : undefined), ...more };
    return { on, deps };
  };
  const turn = (process: { handlers: ProcessHandlers }, conversation: string) => {
    process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
    process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 5 });
  };
  const serversOf = (launch: LaunchOptions) => Object.keys(asJson(asJson(JSON.parse(launch.mcpConfig ?? '{}')).mcpServers));

  async function started(more: Partial<SessionManagerDeps> = {}) {
    const { on, deps } = switched(more);
    const made = setup({}, undefined, undefined, undefined, undefined, deps);
    await made.manager.init();
    const { id } = await made.manager.create({ cwd: projectA(), text: 'bonjour' });
    return { ...made, on, id };
  }

  it('are not in the launch of a session that has them off', async () => {
    const { manager, processes } = await started();
    assert.deepEqual(serversOf(processes[0].launch), ['playwright']);
    assert.ok(!processes[0].launch.allowedTools?.includes('mcp__computer'));
    await manager.shutdown();
  });

  it('turned on while it waits, release its process: the next message launches with them, their tools asking nothing', async () => {
    const { manager, processes, on, id } = await started();
    turn(processes[0], id);
    on.add(id);
    manager.computerChanged(id);
    assert.equal(processes[0].stopCalls.length, 1);
    manager.send(id, 'ouvre TextEdit');
    assert.deepEqual(serversOf(processes[1].launch), ['playwright', 'computer']);
    assert.ok(processes[1].launch.allowedTools?.includes('mcp__computer'));
    turn(processes[1], id);
    manager.computerChanged(id);
    assert.equal(processes[1].stopCalls.length, 0, 'nothing changed');
    on.delete(id);
    manager.computerChanged(id);
    assert.equal(processes[1].stopCalls.length, 1);
    await manager.shutdown();
  });

  it('turned on during a turn, wait for its end', async () => {
    const { manager, processes, on, id } = await started();
    on.add(id);
    manager.computerChanged(id);
    assert.equal(processes[0].stopCalls.length, 0);
    turn(processes[0], id);
    assert.equal(processes[0].stopCalls.length, 1);
    await manager.shutdown();
  });

  it('do not go to a duplicate', async () => {
    const { manager, processes, on, id } = await started();
    turn(processes[0], id);
    on.add(id);
    const copy = await manager.duplicate(id, 'Bob');
    manager.send(copy.id, 'encore');
    assert.deepEqual(serversOf(processes.at(-1)!.launch), ['playwright']);
    await manager.shutdown();
  });

  it('never go to a session on another agent', async () => {
    const agents: FakeProcess[] = [];
    const spawnAcpProcess: ProcessFactory = (launch, handlers) => { const fake = new FakeProcess(launch, handlers); agents.push(fake); return fake; };
    const { manager } = setup({}, undefined, undefined, undefined, undefined, {
      spawnAcpProcess, agentsReady: () => ['codex'], openSpaceMcp: () => computerMcpConfig('https://h/mcp'),
      browserMcp: () => ({ mcpConfig: browserMcpConfig('https://h/cdp', {}) }), computerMcp: () => computer,
    });
    await manager.init();
    await manager.create({ cwd: projectA(), text: 'bonjour', provider: 'codex' });
    await until(() => agents.length === 1);
    assert.deepEqual(serversOf(agents[0].launch), ['playwright']);
    await manager.shutdown();
  });
});

describe('going back in a session', () => {
  const eventsOf = (messages: readonly ServerMessage[], id: string): LoggedEvent[] => messages.flatMap((m) => (m.t === 'ev' && m.sessionId === id ? [{ seq: m.seq, at: m.at, ev: m.ev }] : []));
  const checkpoints = (messages: readonly ServerMessage[], id: string) => eventsOf(messages, id).flatMap(({ ev }) => (ev.k === 'checkpoint' ? [ev] : []));
  const thread = (messages: readonly ServerMessage[], id: string) => visibleEvents(eventsOf(messages, id)).flatMap(({ ev }) => (ev.k === 'start' || ev.k === 'say' ? [ev.text] : []));
  const seqOf = (messages: readonly ServerMessage[], id: string, text: string) => eventsOf(messages, id).findLast(({ ev }) => ev.k === 'start' && ev.text === text)!.seq;

  const repository = () => {
    const folder = path.join(root, `project-rewind-${++counter}`);
    mkdirSync(path.join(folder, 'web'), { recursive: true });
    const git = (...args: string[]) => execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@example.com', ...args], { cwd: folder, encoding: 'utf8' });
    git('init', '-q', '-b', 'main');
    git('config', 'core.autocrlf', 'false');
    writeFileSync(path.join(folder, 'app.ts'), 'start\n');
    git('add', '.');
    git('commit', '-q', '-m', 'init');
    return { folder, git };
  };
  const appOf = (folder: string) => readFileSync(path.join(folder, 'app.ts'), 'utf8');

  async function talking(deps: Partial<SessionManagerDeps> = {}) {
    const { folder, git } = repository();
    const home = path.join(base, `home-${++counter}`);
    const all = setup({}, undefined, undefined, home, undefined, deps);
    await all.manager.init();
    const { id } = await all.manager.create({ cwd: folder });
    const transcripts = projectFolder(folder, home);
    mkdirSync(transcripts, { recursive: true });
    const turn = async (sessionId: string, answer: string, app?: string) => {
      const process = all.processes.at(-1)!;
      const conversation = process.launch.sessionId;
      const done = all.find(sessionId).turns;
      const kept = checkpoints(all.messages, sessionId).filter((ev) => ev.undo === undefined && ev.turn > 0).length;
      const line = (record: object) => appendFileSync(path.join(transcripts, `${conversation}.jsonl`), `${JSON.stringify(record)}\n`);
      line({ type: 'user', uuid: `ask-${answer}`, message: { role: 'user', content: process.sent.at(-1) } });
      line({ type: 'assistant', uuid: `uuid-${answer}`, message: { role: 'assistant', content: [{ type: 'text', text: answer }] } });
      process.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: conversation });
      process.handlers.onMessage({ type: 'assistant', message: { role: 'assistant', content: [{ type: 'text', text: answer }] } });
      if (app !== undefined) writeFileSync(path.join(folder, 'app.ts'), app);
      process.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: answer, duration_ms: 9 });
      await until(() => all.find(sessionId).turns > done);
      if (deps.keepCheckpoints?.() !== false) await until(() => checkpoints(all.messages, sessionId).filter((ev) => ev.undo === undefined && ev.turn > 0).length > kept);
    };
    const started = async (sessionId: string, text: string) => {
      all.manager.send(sessionId, text);
      if (!all.find(sessionId).turns && deps.keepCheckpoints?.() !== false) await until(() => checkpoints(all.messages, sessionId).some((ev) => ev.turn === 0));
    };
    return { ...all, folder, git, id, turn, started };
  }

  async function threeTurns() {
    const all = await talking();
    await all.started(all.id, 'one');
    await all.turn(all.id, 'A1', 'after one\n');
    await all.started(all.id, 'two');
    await all.turn(all.id, 'A2', 'after two\n');
    await all.started(all.id, 'three');
    await all.turn(all.id, 'A3', 'after three\n');
    return all;
  }

  it('goes back before a message with its files, undoes it, and never touches git', async () => {
    const { manager, processes, messages, find, id, folder, git } = await threeTurns();
    const before = seqOf(messages, id, 'two');
    assert.deepEqual(await manager.previewRewind(id, before), { exchanges: 2, files: ['app.ts'] });
    assert.equal(appOf(folder), 'after three\n', 'a preview changes nothing');
    await manager.rewind(id, before, true);
    assert.deepEqual(thread(messages, id), ['one', 'A1']);
    assert.equal(appOf(folder), 'after one\n');
    assert.deepEqual([find(id).forkOf, find(id).forkAt, find(id).resumable], [id, 'uuid-A1', false]);
    await manager.undoRewind(id);
    assert.deepEqual(thread(messages, id), ['one', 'A1', 'two', 'A2', 'three', 'A3']);
    assert.equal(appOf(folder), 'after three\n');
    manager.send(id, 'four');
    assert.deepEqual([processes.at(-1)!.launch.sessionId, processes.at(-1)!.launch.resume, processes.at(-1)!.launch.forkOf], [id, true, undefined]);
    assert.equal(git('log', '--oneline').trim().split('\n').length, 1);
    await manager.shutdown();
  });

  it('goes on from there in a conversation of its own, and can go back again in that one', async () => {
    const { manager, processes, messages, find, id, turn, started, folder } = await threeTurns();
    await manager.rewind(id, seqOf(messages, id, 'two'), true);
    await started(id, 'other');
    const launch = processes.at(-1)!.launch;
    assert.deepEqual([launch.forkOf, launch.forkAt, launch.resume], [id, 'uuid-A1', false]);
    assert.deepEqual(find(id).leftConversations, [id]);
    assert.deepEqual(await manager.conversations(folder), [], 'what it left is not one more conversation to resume');
    assert.notEqual(launch.sessionId, id);
    assert.equal(find(id).rewound, undefined, 'a message sent: nothing to undo any more');
    await turn(id, 'B2', 'after other\n');
    await assert.rejects(manager.undoRewind(id), { message: st.rewind.gone });
    await started(id, 'more');
    await turn(id, 'B3', 'after more\n');
    await manager.rewind(id, seqOf(messages, id, 'more'), true);
    assert.deepEqual([find(id).forkOf, find(id).forkAt], [launch.sessionId, 'uuid-B2']);
    assert.deepEqual(thread(messages, id), ['one', 'A1', 'other', 'B2']);
    assert.equal(appOf(folder), 'after other\n');
    await manager.shutdown();
  });

  it('leaves the files when asked to, and tells the session they moved on', async () => {
    const { manager, processes, messages, id, folder } = await threeTurns();
    await manager.rewind(id, seqOf(messages, id, 'three'), false);
    assert.equal(appOf(folder), 'after three\n');
    manager.send(id, 'go on');
    assert.ok(processes.at(-1)!.sent.at(-1)!.includes(st.prompt.filesMovedOn));
    await manager.shutdown();
  });

  it('goes back before the first message: a new conversation, the files as they were', async () => {
    const { manager, processes, messages, id, folder } = await threeTurns();
    await manager.rewind(id, seqOf(messages, id, 'one'), true);
    assert.deepEqual(thread(messages, id), []);
    assert.equal(appOf(folder), 'start\n');
    manager.send(id, 'again');
    assert.deepEqual([processes.at(-1)!.launch.forkOf, processes.at(-1)!.launch.resume], [undefined, false]);
    assert.notEqual(processes.at(-1)!.launch.sessionId, id);
    await manager.shutdown();
  });

  it('refuses while it works, and before a summary or a cleared conversation', async () => {
    const { manager, processes, messages, find, id } = await threeTurns();
    const before = seqOf(messages, id, 'two');
    manager.send(id, 'four');
    await assert.rejects(manager.rewind(id, before, true), { message: st.checkpoints.working(find(id).name) });
    processes.at(-1)!.handlers.onMessage({ type: 'system', subtype: 'init', model: 'm', slash_commands: [], session_id: '11111111-2222-4333-8444-555555555555' });
    processes.at(-1)!.handlers.onMessage({ type: 'result', subtype: 'success', is_error: false, result: 'ok', duration_ms: 9 });
    await until(() => find(id).turns === 4);
    await assert.rejects(manager.rewind(id, before, false), { message: st.rewind.compacted });
    await manager.shutdown();
  });

  it('keeps the files when another session worked in the repository since, not when it only waits there', async () => {
    const { manager, processes, messages, find, id, folder } = await threeTurns();
    const other = await manager.create({ cwd: path.join(folder, 'web') });
    const before = seqOf(messages, id, 'three');
    assert.deepEqual((await manager.previewRewind(id, before)).files, ['app.ts']);
    manager.send(other.id, 'hi');
    processes.at(-1)!.feed('simple-turn');
    await until(() => find(other.id).turns === 1);
    const preview = await manager.previewRewind(id, before);
    assert.deepEqual([preview.files, preview.why], [null, st.checkpoints.shared([find(other.id).name])]);
    await assert.rejects(manager.rewind(id, before, true), { message: st.checkpoints.shared([find(other.id).name]) });
    assert.equal(appOf(folder), 'after three\n');
    assert.equal(thread(messages, id).length, 6, 'refused: the thread stays whole');
    await manager.rewind(id, before, false);
    assert.deepEqual(thread(messages, id), ['one', 'A1', 'two', 'A2']);
    await manager.shutdown();
  });

  it('goes back in the conversation alone when no state of the files is kept', async () => {
    const { manager, messages, id, turn, started } = await talking({ keepCheckpoints: () => false });
    await started(id, 'one');
    await turn(id, 'A1');
    await started(id, 'two');
    await turn(id, 'A2');
    const before = seqOf(messages, id, 'two');
    assert.deepEqual(await manager.previewRewind(id, before), { exchanges: 1, files: null, why: st.rewind.noFiles });
    await assert.rejects(manager.rewind(id, before, true), { message: st.rewind.noFiles });
    await manager.rewind(id, before, false);
    assert.deepEqual(thread(messages, id), ['one', 'A1']);
    await manager.shutdown();
  });

  it('asks again with another model, and goes from one answer to the other with their files', async () => {
    const { manager, processes, messages, find, id, turn, folder } = await threeTurns();
    await manager.retry(id, 'sonnet');
    const launch = processes.at(-1)!.launch;
    assert.deepEqual([launch.model, launch.forkOf, launch.forkAt], ['sonnet', id, 'uuid-A2']);
    assert.match(processes.at(-1)!.sent[0], /three$/);
    assert.equal(appOf(folder), 'after two\n', 'asked again on the files it started from');
    await turn(id, 'B3', 'other three\n');
    assert.deepEqual(thread(messages, id), ['one', 'A1', 'two', 'A2', 'three', 'B3']);
    assert.deepEqual([find(id).versions?.shown, find(id).versions?.list.length], [1, 2]);
    await manager.showVersion(id, 0);
    assert.deepEqual(thread(messages, id).slice(-2), ['three', 'A3']);
    assert.deepEqual([appOf(folder), find(id).model, find(id).conversationId ?? id], ['after three\n', '', id]);
    await manager.showVersion(id, 1);
    assert.deepEqual(thread(messages, id).slice(-2), ['three', 'B3']);
    assert.deepEqual([appOf(folder), find(id).model, find(id).conversationId], ['other three\n', 'sonnet', launch.sessionId]);
    manager.send(id, 'four');
    assert.equal(find(id).versions, undefined, 'the conversation goes on from the one shown');
    assert.deepEqual([processes.at(-1)!.launch.sessionId, processes.at(-1)!.launch.resume], [launch.sessionId, true]);
    await manager.shutdown();
  });

  it('forks from a message: the thread up to there, the original and the files left alone', async () => {
    const { manager, processes, messages, find, id, folder } = await threeTurns();
    const copy = await manager.fork(id, seqOf(messages, id, 'two'));
    const { events } = await manager.readLog(copy.id, 0);
    assert.deepEqual(events.flatMap(({ ev }) => (ev.k === 'start' || ev.k === 'say' ? [ev.text] : [])), ['one', 'A1']);
    assert.deepEqual(events.at(-1)?.ev, { k: 'forked', from: id, name: find(id).title ?? find(id).name });
    assert.match(copy.title ?? '', / 2$/);
    assert.equal(appOf(folder), 'after three\n');
    assert.equal(thread(messages, id).length, 6);
    manager.send(copy.id, 'elsewhere');
    assert.deepEqual([processes.at(-1)!.launch.forkOf, processes.at(-1)!.launch.forkAt, processes.at(-1)!.launch.sessionId], [id, 'uuid-A1', copy.id]);
    assert.ok(processes.at(-1)!.sent[0].includes(st.prompt.filesMovedOn));
    await manager.shutdown();
  });

  it('forks a session that went back: what is said in the copy shows', async () => {
    const { manager, messages, id, turn, started, folder } = await threeTurns();
    await manager.rewind(id, seqOf(messages, id, 'two'), true);
    await started(id, 'other');
    await turn(id, 'B2', 'after other\n');
    const copy = await manager.fork(id, null);
    for (const text of ['x', 'y', 'z']) { await started(copy.id, text); await turn(copy.id, `C-${text}`, `${text}\n`); }
    const { events } = await manager.readLog(copy.id, 0);
    assert.deepEqual(visibleEvents(events).flatMap(({ ev }) => (ev.k === 'start' || ev.k === 'say' ? [ev.text] : [])), ['one', 'A1', 'other', 'B2', 'x', 'C-x', 'y', 'C-y', 'z', 'C-z']);
    const x = events.find(({ ev }) => ev.k === 'start' && ev.text === 'x')!;
    await manager.rewind(copy.id, x.seq, true);
    assert.equal(appOf(folder), 'after other\n', 'its files as they were when it started');
    await manager.shutdown();
  });

  it('keeps what can be undone over a restart of the server', async () => {
    const { manager, messages, id, dataDir, config } = await threeTurns();
    await manager.rewind(id, seqOf(messages, id, 'two'), true);
    await manager.shutdown();
    const again = setup({ roots: config.roots }, dataDir);
    await again.manager.init();
    assert.equal(again.find(id).rewound?.place.resumable, true);
    await again.manager.undoRewind(id);
    const { events } = await again.manager.readLog(id, 0);
    assert.equal(visibleEvents(events).filter(({ ev }) => ev.k === 'start').length, 3);
    await again.manager.shutdown();
  });

  it('keeps no state of the files while the settings turn it off, and says once when they are too big', async () => {
    const { folder } = repository();
    let on = false;
    const { manager, processes, messages, find } = setup({}, undefined, undefined, undefined, undefined, { keepCheckpoints: () => on });
    await manager.init();
    const { id } = await manager.create({ cwd: folder, text: 'hi' });
    processes[0].feed('simple-turn');
    await new Promise((resolve) => setTimeout(resolve, 300));
    assert.equal(find(id).turns, 1);
    assert.deepEqual(checkpoints(messages, id), []);
    on = true;
    writeFileSync(path.join(folder, 'app.ts'), 'x'.repeat(TRACKED_TOTAL_LIMIT + 1));
    const notes = () => messages.filter((m) => m.t === 'ev' && m.sessionId === id && m.ev.k === 'note' && m.ev.text === st.checkpoints.tooBigToKeep(TRACKED_TOTAL_LIMIT / 1024 / 1024)).length;
    manager.send(id, 'again');
    processes[0].feed('simple-turn');
    await until(() => notes() === 1);
    manager.send(id, 'and again');
    processes[0].feed('simple-turn');
    await new Promise((resolve) => setTimeout(resolve, 600));
    assert.equal(notes(), 1);
    await manager.shutdown();
  });

  it('keeps none for a folder outside git', async () => {
    const { manager, processes, messages, find } = setup({});
    await manager.init();
    const { id } = await manager.create({ cwd: projectA(), text: 'hi' });
    processes[0].feed('simple-turn');
    await until(() => find(id).turns === 1);
    await new Promise((resolve) => setTimeout(resolve, 200));
    assert.deepEqual(checkpoints(messages, id), []);
    await manager.shutdown();
  });
});
