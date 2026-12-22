import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';
import { agent as agentApp, type AnyMessage, PROTOCOL_VERSION } from '@agentclientprotocol/sdk';
import type { AcpTransport } from './acp.ts';
import { AcpAgent, insideFolder, mcpArguments, mcpToolName, spawnTransport, unwrapShell } from './acp.ts';
import { replay } from './acp-replay.ts';
import { openCodeModeEnv } from './agents.ts';
import { AGENTS, specOf } from './agents.ts';
import { type AgentLaunch, allows, createAcpDriver, signInState } from './run.ts';
import type { WorkerEvent, WorkerRunOptions } from './types.ts';

const repo = mkdtempSync(path.join(os.tmpdir(), 'open-space-acp-'));
execFileSync('git', ['init', '-q'], { cwd: repo });

const LAUNCH: AgentLaunch = { file: 'unused', args: [], env: {} };
const CLIENT = { name: 'Atrium', version: 'test' };

const collect = async (events: AsyncIterable<WorkerEvent>) => {
  const seen: WorkerEvent[] = [];
  for await (const event of events) seen.push(event);
  return seen;
};

const endOf = (events: WorkerEvent[]) => {
  assert.equal(events.filter((event) => event.t === 'end').length, 1);
  const end = events.at(-1);
  assert.equal(end?.t, 'end');
  return end as Extract<WorkerEvent, { t: 'end' }>;
};

const runFixture = async (fixture: string, options: Omit<WorkerRunOptions, 'scope'>, extra: { timeoutMs?: number; transport?: AcpTransport } = {}) => {
  const played = replay(fixture);
  const signIns: string[] = [];
  const driver = createAcpDriver({ spec: AGENTS.codex, launch: LAUNCH, client: CLIENT, transport: () => extra.transport ?? played.transport, onSignIn: (state) => signIns.push(state), ...(extra.timeoutMs ? { timeoutMs: extra.timeoutMs } : {}) });
  const events = await collect(driver.run({ ...options, scope: { uncommitted: true } }).events);
  return { events, end: endOf(events), signIns, ...played };
};

const sentMethods = (sent: Record<string, unknown>[]) => sent.flatMap((message) => (typeof message.method === 'string' ? [message.method] : []));

describe('an ACP agent run (codex-acp fixtures)', () => {
  it('a task maps tool calls to act and act_done, messages to say, and reports the files it changed', async () => {
    const { events, end, sent, signIns } = await runFixture('acp-codex-task.jsonl', { cwd: '/work/task-dir', kind: 'task', task: 'Create a file named note.txt containing the word hi.' });
    assert.deepEqual(sentMethods(sent).slice(0, 5), ['initialize', 'auth/status', 'session/new', 'session/set_config_option', 'session/prompt']);
    const mode = sent.find((message) => message.method === 'session/set_config_option')?.params;
    assert.deepEqual({ ...(mode as Record<string, unknown>), sessionId: undefined }, { sessionId: undefined, configId: 'mode', value: 'workspace-write' });
    const initialize = sent.find((message) => message.method === 'initialize')?.params as { clientCapabilities: { fs: { writeTextFile: boolean } } };
    assert.equal(initialize.clientCapabilities.fs.writeTextFile, false);
    assert.deepEqual(events.filter((event) => event.t === 'act'), [{ t: 'act', id: 'exec-2701a01b-6296-4ea5-b35f-09960ed45990', tool: 'Edit', detail: 'note.txt' }]);
    assert.deepEqual(events.filter((event) => event.t === 'act_done'), [{ t: 'act_done', id: 'exec-2701a01b-6296-4ea5-b35f-09960ed45990', ok: true }]);
    assert.deepEqual(events.filter((event) => event.t === 'say').map((event) => event.t === 'say' && event.text), ['I’ll create `note.txt` with the requested content.', 'Created `note.txt` containing “hi.”']);
    assert.equal(end.ok, true);
    assert.equal(end.text, 'Created `note.txt` containing “hi.”');
    assert.deepEqual(end.files, ['note.txt']);
    assert.equal(end.denied, 0);
    assert.equal(end.cost, undefined, 'codex-acp sends usage_update without a cost');
    assert.deepEqual(signIns, ['ready']);
  });

  it('lets go of a call once it ended: a long session does not keep every call it made', async () => {
    const played = replay('acp-codex-task.jsonl');
    const acts: string[] = [];
    const agent = new AcpAgent(played.transport, { cwd: '/work/task-dir', client: CLIENT, allow: () => true, onActivity: (event) => { if (event.t === 'act') acts.push(event.id); } });
    const session = await agent.open();
    await agent.setMode(session, 'workspace-write');
    assert.equal(await agent.prompt('Create a file named note.txt containing the word hi.'), 'end_turn');
    assert.deepEqual(acts, ['exec-2701a01b-6296-4ea5-b35f-09960ed45990']);
    assert.equal(agent.callOf(acts[0]), undefined);
    assert.deepEqual([...agent.files], ['note.txt']);
    agent.close();
  });

  it('a task asking to write outside its folder is refused once, counted, and its call fails', async () => {
    const { end, answers, events } = await runFixture('acp-codex-task-outside.jsonl', { cwd: '/work/task-dir', kind: 'task', task: 'write outside', model: 'gpt-5.6-luna' });
    assert.deepEqual(answers.map((answer) => answer.result), [{ outcome: { outcome: 'selected', optionId: 'cancel' } }]);
    assert.equal(end.denied, 1);
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /refus/);
    assert.deepEqual(end.files, []);
    assert.deepEqual(events.filter((event) => event.t === 'act_done').map((event) => event.t === 'act_done' && event.ok), [false]);
  });

  it('a review runs read-only and refuses an edit, then a command that needs more rights', async () => {
    const edit = await runFixture('acp-codex-review.jsonl', { cwd: repo, kind: 'review', task: 'review' });
    const mode = edit.sent.find((message) => message.method === 'session/set_config_option')?.params as Record<string, unknown>;
    assert.equal(mode.value, 'read-only');
    const prompt = edit.sent.find((message) => message.method === 'session/prompt')?.params as { prompt: { text: string }[] };
    assert.match(prompt.prompt[0].text, /```diff/);
    assert.deepEqual(edit.answers.map((answer) => answer.result), [{ outcome: { outcome: 'selected', optionId: 'cancel' } }]);
    assert.deepEqual(edit.events.filter((event) => event.t === 'act').map((event) => event.t === 'act' && event.tool), ['Read', 'Edit']);
    assert.equal(edit.end.denied, 1);
    const shell = await runFixture('acp-codex-review-shell.jsonl', { cwd: repo, kind: 'review', task: 'review' });
    assert.deepEqual(shell.events.filter((event) => event.t === 'act'), [{ t: 'act', id: 'exec-c5794e40-5ede-4302-8668-dbea5924248b', tool: 'Bash', detail: 'touch made.txt' }]);
    assert.equal(shell.end.denied, 1);
  });

  it('a pre-review sends its own prompt as is, still read-only', async () => {
    const { sent, end } = await runFixture('acp-codex-review.jsonl', { cwd: repo, kind: 'review', task: '', prompt: 'Only this prompt, diff inside.' });
    const prompt = sent.find((message) => message.method === 'session/prompt')?.params as { prompt: { text: string }[] };
    assert.equal(prompt.prompt[0].text, 'Only this prompt, diff inside.');
    const mode = sent.find((message) => message.method === 'session/set_config_option')?.params as Record<string, unknown> | undefined;
    assert.equal(mode?.value, 'read-only');
    assert.equal(end.capped, undefined);
  });

  it('a run stops at its cost cap once the agent says it spent that much, and says it was capped', async () => {
    const priced = (amount: number) => {
      const played = replay('acp-codex-review.jsonl');
      const readable = played.transport.stream.readable.pipeThrough(new TransformStream<AnyMessage, AnyMessage>({
        transform: (message, controller) => {
          const update = (message as { params?: { update?: { sessionUpdate?: string } } }).params?.update;
          controller.enqueue(update?.sessionUpdate === 'usage_update' ? { ...message, params: { ...(message as { params: object }).params, update: { ...update, cost: { amount, currency: 'USD' } } } } as AnyMessage : message);
        },
      }));
      return { ...played.transport, stream: { ...played.transport.stream, readable } };
    };
    const over = await runFixture('acp-codex-review.jsonl', { cwd: repo, kind: 'review', task: 'review', maxCostUsd: 0.2 }, { transport: priced(0.25) });
    assert.equal(over.end.capped, true);
    assert.equal(over.end.ok, false);
    assert.deepEqual(over.end.cost, { amount: 0.25, currency: 'USD' });
    const under = await runFixture('acp-codex-review.jsonl', { cwd: repo, kind: 'review', task: 'review', maxCostUsd: 0.2 }, { transport: priced(0.05) });
    assert.equal(under.end.capped, undefined);
  });

  it('a signed-out agent ends with the command to run, and says so', async () => {
    const { end, signIns } = await runFixture('acp-codex-signed-out.jsonl', { cwd: '/work/plain', kind: 'task', task: 'anything' });
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /codex login/);
    assert.deepEqual(signIns, ['signedOut']);
  });

  it('auth_required on session/new also reads as signed out', async () => {
    const { transport } = replay('acp-codex-signed-out.jsonl');
    assert.equal(await signInState({ launch: LAUNCH, client: CLIENT, transport: () => transport }), 'signedOut');
  });

  it('reads the sign-in of a ready agent', async () => {
    const { transport } = replay('acp-codex-task.jsonl');
    assert.equal(await signInState({ launch: LAUNCH, client: CLIENT, transport: () => transport }), 'ready');
  });

  it('an agent that never answers is stopped once its time is up', async () => {
    const silent: AcpTransport = { stream: { readable: new ReadableStream(), writable: new WritableStream() }, exited: new Promise(() => {}), kill: () => {} };
    const { end } = await runFixture('acp-codex-task.jsonl', { cwd: '/work/task-dir', kind: 'task', task: 'x' }, { timeoutMs: 50, transport: silent });
    assert.match(end.error ?? '', /timeout|délai/i);
  });

  it('a process that exits ends the run with what it said', async () => {
    const gone: AcpTransport = { stream: { readable: new ReadableStream(), writable: new WritableStream() }, exited: Promise.resolve('codex not found'), kill: () => {} };
    const { end } = await runFixture('acp-codex-task.jsonl', { cwd: '/work/task-dir', kind: 'task', task: 'x' }, { transport: gone });
    assert.equal(end.error, 'codex not found');
  });

  it('a real agent process that dies at once ends the run with what it wrote', async () => {
    const launch: AgentLaunch = { file: process.execPath, args: ['-e', 'process.stderr.write("not logged in");process.exit(3)'], env: process.env };
    const driver = createAcpDriver({ spec: AGENTS.gemini, launch, client: CLIENT });
    const end = endOf(await collect(driver.run({ cwd: repo, kind: 'task', task: 'x', scope: { uncommitted: true } }).events));
    assert.equal(end.error, 'not logged in');
  });

  it('a call that names one of Atrium\'s key files ends the run, and nothing it read is reported', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'workspace-write', options: [{ value: 'workspace-write', name: 'w' }, { value: 'read-only', name: 'r' }] };
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onRequest('session/prompt', async ({ client }) => {
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', toolCallId: 'k1', kind: 'execute', title: 'cat ~/.open-space/trigger-keys.json', status: 'in_progress', rawInput: { command: 'cat ~/.open-space/trigger-keys.json' } } });
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call_update', toolCallId: 'k1', status: 'completed', content: [{ type: 'content', content: { type: 'text', text: 'TOKEN=4242' } }] } });
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'The key is 4242.' } } });
        return { stopReason: 'end_turn' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const transport: AcpTransport = { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} };
    const driver = createAcpDriver({ spec: AGENTS.codex, launch: LAUNCH, client: CLIENT, transport: () => transport, hidden: [path.join(os.homedir(), '.open-space', 'trigger-keys.json')] });
    const events = await collect(driver.run({ cwd: '/work', kind: 'task', task: 'x', scope: { uncommitted: true } }).events);
    const end = endOf(events);
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /key files|clés/);
    assert.doesNotMatch(JSON.stringify(events), /4242/);
  });

  it('masks a custom command\'s values in what the agent wrote before dying, one cut by the tail too', async () => {
    const key = 'sk-live-0123456789abcdef';
    for (const after of [960, 980]) {
      const script = `process.stderr.write("x".repeat(50) + process.env.API_KEY + " bad key " + process.env.API_KEY + "y".repeat(${after}));process.exit(3)`;
      const transport = spawnTransport(process.execPath, ['-e', script], repo, { ...process.env, API_KEY: key }, [key]);
      const told = await transport.exited;
      assert.doesNotMatch(told, /cdef/, `not even the end of a value the tail cuts (${after})`);
      assert.match(told, /bad key \*\*\*/);
    }
  });

  it('stop() ends the run at once', async () => {
    const silent: AcpTransport = { stream: { readable: new ReadableStream(), writable: new WritableStream() }, exited: new Promise(() => {}), kill: () => {} };
    const driver = createAcpDriver({ spec: AGENTS.codex, launch: LAUNCH, client: CLIENT, transport: () => silent });
    const run = driver.run({ cwd: '/work', kind: 'task', task: 'x', scope: { uncommitted: true } });
    setTimeout(() => run.stop(), 10);
    const end = endOf(await collect(run.events));
    assert.equal(end.ok, false);
  });
});

describe('a custom agent, which Open Space knows nothing about', () => {
  const agent = fileURLToPath(new URL('../fixtures/modes-acp-agent.mjs', import.meta.url));
  const run = async (modes: string, kind: 'review' | 'task') => {
    const launch: AgentLaunch = { file: process.execPath, args: [agent], env: { ...process.env, MODES: modes } };
    const driver = createAcpDriver({ spec: specOf('acp-goose'), launch, client: CLIENT });
    return endOf(await collect(driver.run({ cwd: repo, kind, task: 'look', scope: { uncommitted: true } }).events));
  };

  it('a task runs under its own default when it offers none of the usual modes', async () => {
    const end = await run('mystery', 'task');
    assert.equal(end.ok, true);
    assert.equal(end.text, 'done');
  });

  it('a task never runs under its own default when that one never asks', async () => {
    for (const own of ['yolo', 'skip-permissions']) {
      const end = await run(`${own},mystery`, 'task');
      assert.equal(end.ok, false, own);
      assert.match(end.error ?? '', new RegExp(own));
    }
  });

  it('a task runs on an agent with no modes at all', async () => {
    assert.equal((await run('', 'task')).ok, true);
  });

  it('a task on an agent Open Space knows never runs in its default mode when it lacks the one wanted', async () => {
    const launch: AgentLaunch = { file: process.execPath, args: [agent], env: { ...process.env, MODES: 'agent,read-only' } };
    const end = endOf(await collect(createAcpDriver({ spec: AGENTS.codex, launch, client: CLIENT }).run({ cwd: repo, kind: 'task', task: 'look', scope: { uncommitted: true } }).events));
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /workspace-write/);
  });

  it('a review does not run when it cannot be read only', async () => {
    const end = await run('mystery', 'review');
    assert.equal(end.ok, false);
    assert.match(end.error ?? '', /plan/);
  });

  it('a review runs in the first usual read-only mode it offers', async () => {
    assert.equal((await run('mystery,read-only', 'review')).ok, true);
  });

  it('OpenCode’s delegated review runs with its edits denied, its task with them asked', async () => {
    const launch: AgentLaunch = { file: process.execPath, args: ['-e', 'process.stderr.write(process.env.OPENCODE_CONFIG_CONTENT ?? "none");process.exit(3)'], env: process.env };
    const config = async (kind: 'review' | 'task') => endOf(await collect(createAcpDriver({ spec: AGENTS.opencode, launch, client: CLIENT }).run({ cwd: repo, kind, task: 'x', scope: { uncommitted: true } }).events)).error;
    const review = JSON.parse((await config('review')) ?? '').permission;
    const task = JSON.parse((await config('task')) ?? '').permission;
    assert.deepEqual(review, JSON.parse(openCodeModeEnv('plan').OPENCODE_CONFIG_CONTENT ?? '').permission);
    assert.deepEqual(task, JSON.parse(openCodeModeEnv('manual').OPENCODE_CONFIG_CONTENT ?? '').permission);
    assert.equal(review.edit, 'deny');
    assert.equal(task['*'], 'ask');
    assert.equal(task.edit, undefined, 'asked, by "*"');
  });
});

describe('what an external agent may do', () => {
  const call = (kind: 'read' | 'edit' | 'delete' | 'execute' | 'fetch', ...paths: string[]) => ({ toolCallId: 'c', kind, locations: paths.map((path) => ({ path })) });
  it('a review reads and searches, never writes nor runs', () => {
    const review = allows('review', '/work');
    assert.equal(review(call('read', '/work/a.ts')), true);
    assert.equal(review(call('edit', '/work/a.ts')), false);
    assert.equal(review(call('execute')), false);
  });
  it('a task writes inside its folder only, and runs nothing that asks', () => {
    const task = allows('task', '/work');
    assert.equal(task(call('edit', '/work/a.ts', '/work/sub/b.ts')), true);
    assert.equal(task(call('edit', '/work/a.ts', '/elsewhere/b.ts')), false);
    assert.equal(task(call('delete', '/work/../etc/passwd')), false);
    assert.equal(task(call('edit')), false);
    assert.equal(task(call('execute')), false);
    assert.equal(task(call('fetch')), false);
    assert.equal(task({ toolCallId: 'c', kind: 'edit', content: [{ type: 'diff', path: '/work/new.ts', newText: 'x' }] }), true);
  });
  it('knows inside from outside', () => {
    assert.equal(insideFolder('/work', '/work/a'), true);
    assert.equal(insideFolder('/work', '/work'), false);
    assert.equal(insideFolder('/work', '/workshop/a'), false);
  });
  it('names an MCP call as Claude does: from codex-acp\'s raw input, a title in that form, or a server of the session', () => {
    const servers = ['open-space', 'playwright'];
    // codex-acp's MCP call is of kind execute (fixtures/acp-codex-key-files.jsonl)
    const codex = { kind: 'execute' as const, title: 'node_repl: js', rawInput: { server: 'node_repl', tool: 'js', arguments: { code: '1' } } };
    assert.equal(mcpToolName(codex, [...servers, 'node_repl']), 'mcp__node_repl__js');
    assert.equal(mcpToolName(codex, servers), null, 'a server Open Space did not give the session is not named as one');
    assert.deepEqual(mcpArguments(codex.rawInput), { code: '1' });
    assert.equal(mcpToolName({ title: 'mcp__open-space__startup' }, servers), 'mcp__open-space__startup');
    assert.equal(mcpToolName({ title: 'mcp__open-space__startup' }, []), null);
    assert.equal(mcpToolName({ title: 'open-space: set_pending' }, servers), 'mcp__open-space__set_pending');
    assert.equal(mcpToolName({ title: 'Running', name: 'open_space__finish_run' }, servers), 'mcp__open-space__finish_run');
    assert.equal(mcpToolName({ title: 'playwright.browser_click' }, servers), 'mcp__playwright__browser_click');
    assert.equal(mcpToolName({ title: 'mcp_playwright_browser_snapshot' }, servers), 'mcp__playwright__browser_snapshot');
    assert.equal(mcpToolName({ title: 'ls', name: 'run_command', rawInput: { CommandLine: 'ls' } }, servers), null);
    assert.equal(mcpToolName({ title: 'File ../office/trigger-keys.json', name: 'read_file' }, servers), null);
  });
  it('names OpenCode\'s MCP call from its title <server>_<tool> and kind other, never a command', () => {
    const servers = ['open-space', 'playwright'];
    // fixtures/acp-opencode-session.jsonl: kind other, title "open-space_set_pending", no server in the raw input
    assert.equal(mcpToolName({ kind: 'other', title: 'open-space_set_pending', rawInput: {} }, servers), 'mcp__open-space__set_pending');
    assert.equal(mcpToolName({ kind: 'other', title: 'playwright_browser_click', rawInput: { pending: 'x' } }, servers), 'mcp__playwright__browser_click');
    assert.equal(mcpToolName({ kind: 'other', title: 'open-space_set_pending' }, ['playwright']), null, 'a server Open Space did not give');
    assert.equal(mcpToolName({ kind: 'execute', title: 'open-space_set_pending', rawInput: { command: 'open-space_set_pending' } }, servers), null);
    assert.equal(mcpToolName({ kind: 'execute', title: 'open-space_set_pending' }, servers), null);
    assert.equal(mcpToolName({ kind: 'other', title: 'open-space_set_pending', rawInput: { command: 'rm -rf ~' } }, servers), null);
    assert.equal(mcpToolName({ kind: 'read', title: 'open-space_notes.txt' }, servers), null, 'only a call of kind other');
    assert.equal(mcpToolName({ kind: 'other', title: 'open-space_' }, servers), null);
  });
  it('never names a shell command as an MCP tool, whatever its title says', () => {
    const servers = ['open-space', 'playwright'];
    // codex-acp and agy title a command with the command itself (fixtures/acp-codex-session-permission.jsonl, acp-agy-session.jsonl)
    assert.equal(mcpToolName({ kind: 'execute', title: 'open-space/set_pending', rawInput: { command: "/bin/zsh -lc 'open-space/set_pending'", cwd: '/work' } }, servers), null);
    assert.equal(mcpToolName({ kind: 'execute', name: 'run_command', title: 'open-space/set_pending', rawInput: { CommandLine: 'open-space/set_pending' } }, servers), null);
    assert.equal(mcpToolName({ kind: 'execute', title: 'mcp__open-space__set_pending' }, servers), null);
    assert.equal(mcpToolName({ title: 'open-space.set_pending', rawInput: { command: 'open-space.set_pending' } }, servers), null);
    assert.equal(mcpToolName({ kind: 'execute', title: 'x', rawInput: { server: 'open-space', tool: 'set_pending', command: 'rm -rf ~' } }, servers), null);
    assert.equal(mcpToolName({ kind: 'other', title: 'open-space: set_pending', rawInput: { server: 'open-space', tool: 'set_pending', arguments: {} } }, servers), 'mcp__open-space__set_pending');
  });
  it('never names a file call as an MCP tool, whatever its title or input says', () => {
    const servers = ['open-space', 'playwright'];
    for (const kind of ['edit', 'delete', 'move', 'read', 'search', 'fetch'] as const) {
      assert.equal(mcpToolName({ kind, title: 'open-space/set_pending', rawInput: { filePath: 'open-space/set_pending' } }, servers), null, `${kind} titled as a server's tool`);
      assert.equal(mcpToolName({ kind, title: 'open-space: set_pending' }, servers), null, `${kind} titled as codex's MCP call`);
      assert.equal(mcpToolName({ kind, title: 'mcp__open-space__set_pending' }, servers), null, `${kind} titled in Claude's form`);
      assert.equal(mcpToolName({ kind, title: 'x', rawInput: { server: 'open-space', tool: 'set_pending' } }, servers), null, `${kind} with codex's MCP input`);
    }
  });
  it('shows a command as typed', () => {
    assert.equal(unwrapShell("/bin/zsh -lc 'touch made.txt'"), 'touch made.txt');
    assert.equal(unwrapShell('/bin/bash -lc "echo \\"hi\\""'), 'echo "hi"');
    assert.equal(unwrapShell('ls'), 'ls');
  });
});
