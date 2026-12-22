// The bridge end to end, on a real ACP agent process: server/fixtures/fake-acp-agent.mjs, spawned as an agent of the
// registry would be, its lines read by the Normalizer as a session reads them.
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, it } from 'node:test';
import type { OfficeEvent, SlashCommand, WorkerModel, WorkerOption } from '../../shared/protocol.ts';
import type { ProcessHandle } from '../claude-process.ts';
import type { Json } from '../json.ts';
import { Normalizer, type ElicitationRequest, type ToolRequest } from '../normalizer.ts';
import { type AcpLaunch, createAcpProcessFactory } from './acp-session.ts';
import { type AgentLaunch, AGENTS } from './agents.ts';

const FAKE = fileURLToPath(new URL('../fixtures/fake-acp-agent.mjs', import.meta.url));
const WAIT_MS = 10_000;

function run(cwd: string, extra: Partial<AcpLaunch> = {}, env: NodeJS.ProcessEnv = {}) {
  const launch: AgentLaunch = { file: process.execPath, args: [FAKE], env: { PATH: process.env.PATH, ...env } };
  const provider = extra.provider ?? 'gemini';
  const models: WorkerModel[][] = [];
  const conversations: string[] = [];
  const factory = createAcpProcessFactory({ launches: { [provider]: launch }, client: { name: 'Open Space', version: 'test' }, onModels: (_cli, offered) => models.push(offered) });
  const seen = { lines: [] as Json[], events: [] as OfficeEvent[], requests: [] as ToolRequest[], elicitations: [] as ElicitationRequest[], commands: [] as SlashCommand[][], contexts: [] as { used?: number; max?: number }[], spent: [] as number[], results: [] as { ok: boolean; text: string }[], exits: 0 };
  const normalizer = new Normalizer({
    emit: (event) => seen.events.push(event), onInit: () => {}, onCommands: (commands) => seen.commands.push(commands), onQuota: () => {},
    onResult: (result) => seen.results.push(result), onRequest: (request) => seen.requests.push(request), onElicitation: (request) => seen.elicitations.push(request),
    onCancel: () => {}, onPartial: () => {}, onContext: (context) => seen.contexts.push(context), onSpend: (dollars) => seen.spent.push(dollars), cwd,
  });
  let wake: (() => void) | null = null;
  const handle: ProcessHandle = factory({
    cwd, sessionId: 'claude-conversation', resume: false, model: '', permissionMode: 'manual', name: 'Ada', provider: 'gemini', systemPrompt: 'You are Ada.',
    openSpaceMcpUrl: 'http://127.0.0.1:9/mcp/fake/key', onConversation: (id) => conversations.push(id), ...extra,
  }, {
    onMessage: (message) => { seen.lines.push(message); normalizer.handle(message); wake?.(); },
    onExit: () => { seen.exits++; wake?.(); },
  });
  const until = async (test: () => boolean) => {
    const deadline = Date.now() + WAIT_MS;
    while (!test()) {
      if (Date.now() > deadline) throw new Error('the fake agent did not get there in time');
      await new Promise<void>((resolve) => { wake = resolve; setTimeout(resolve, 20); });
    }
  };
  return { handle, seen, models, conversations, until };
}

/** A tiny stand-in for Open Space's MCP server: a POST per JSON-RPC message, what it was asked kept. */
async function mcpServer() {
  const asked: Json[] = [];
  const server = http.createServer((request, response) => {
    let body = '';
    request.on('data', (chunk: Buffer) => { body += chunk.toString('utf8'); });
    request.on('end', () => {
      const message = JSON.parse(body) as Json;
      asked.push(message);
      const result = message.method === 'initialize' ? { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'open-space', version: 'test' } } : { content: [{ type: 'text', text: 'pending: none' }] };
      response.writeHead(200, { 'Content-Type': 'application/json' }).end(JSON.stringify({ jsonrpc: '2.0', id: message.id, result }));
    });
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const url = `http://127.0.0.1:${(server.address() as AddressInfo).port}/mcp/s1/key`;
  return { url, asked, close: () => new Promise<void>((resolve) => server.close(() => resolve())) };
}

const folder = () => {
  const cwd = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'open-space-fake-acp-')));
  writeFileSync(path.join(cwd, 'notes.txt'), 'one\n');
  return cwd;
};

describe('a session on a real ACP agent (fake-acp-agent.mjs through AcpProcess)', () => {
  it('a whole turn: thought, plan, a command asked and allowed, an edit with its diff, an MCP call allowed by the session\'s rules, its words, meter and commands', async () => {
    const cwd = folder();
    const mcp = await mcpServer();
    const agent = run(cwd, { openSpaceMcpUrl: mcp.url });
    agent.handle.send('Please plan, run, edit and mcp.');
    await agent.until(() => agent.seen.requests.length === 1);
    assert.equal(agent.seen.requests[0].tool, 'Bash');
    assert.equal(agent.seen.requests[0].input.command, 'echo hello');
    agent.handle.answerPermission(agent.seen.requests[0].requestId, { allow: true, input: agent.seen.requests[0].input, updates: [] });
    await agent.until(() => agent.seen.requests.length === 2);
    const edit = agent.seen.requests[1];
    assert.equal(edit.tool, 'Edit');
    assert.deepEqual(edit.input, { file_path: path.join(cwd, 'notes.txt'), old_string: 'one\n', new_string: 'one\ntwo\n' }, 'the diff comes with the request');
    agent.handle.answerPermission(edit.requestId, { allow: true, input: edit.input, updates: [] });
    await agent.until(() => agent.seen.results.length === 1);
    assert.equal(agent.seen.results[0].ok, true);
    assert.equal(agent.seen.requests.length, 2, 'set_pending went through without asking');
    assert.equal(readFileSync(path.join(cwd, 'notes.txt'), 'utf8'), 'one\ntwo\n');
    const kinds = agent.seen.events.map((event) => event.k);
    assert.equal(kinds.filter((kind) => kind === 'think').length, 1, 'one thought, told once');
    assert.ok(kinds.indexOf('think') < kinds.indexOf('plan'));
    const plan = agent.seen.events.find((event) => event.k === 'plan');
    assert.deepEqual(plan?.k === 'plan' && plan.items.map((item) => item.status), ['completed', 'in_progress', 'pending']);
    const acts = agent.seen.events.flatMap((event) => (event.k === 'act' ? [event.tool] : []));
    assert.deepEqual(acts, ['Bash', 'Edit', 'mcp__open-space__set_pending']);
    assert.deepEqual(mcp.asked.map((message) => [message.method, (message.params as Json).name ?? null]), [['initialize', null], ['tools/call', 'set_pending']], 'it reached the server it was given');
    const called = agent.seen.events.find((event) => event.k === 'act_done' && event.ok && event.output?.lines.includes('pending: none'));
    assert.ok(called, 'with the server\'s answer');
    const ran = agent.seen.events.find((event) => event.k === 'act_done' && event.output?.lines.includes('hello'));
    assert.ok(ran, 'the command\'s output');
    const diff = agent.seen.events.find((event) => event.k === 'diff');
    assert.ok(diff?.k === 'diff');
    assert.equal(diff.diff.path, 'notes.txt');
    assert.deepEqual([diff.diff.added, diff.diff.removed], [1, 0]);
    const said = agent.seen.events.flatMap((event) => (event.k === 'say' ? [event.text] : []));
    assert.deepEqual(said, ['fake-small planned, ran echo hello, wrote notes.txt, called set_pending.']);
    assert.deepEqual(agent.seen.contexts.at(-1), { used: 1000, max: 200000 });
    assert.deepEqual(agent.seen.spent, [0.01]);
    assert.deepEqual(agent.seen.commands.at(-1)?.map((command) => command.name), ['review', 'plan']);
    assert.ok(agent.models.at(-1)?.some((model) => model.id === 'fake-large' && model.name === 'Fake Large'));
    await agent.handle.stop(0);
    await mcp.close();
  });

  it('offers its own options, takes those chosen at its start and at once, and keeps a choice through a change of model', async () => {
    const cwd = folder();
    const agent = run(cwd, { options: { reasoning: 'high', speed: 'fast', approval_policy: 'never' } });
    const offered = () => (agent.seen.lines.findLast((line) => line.subtype === 'options_changed')?.options ?? []) as WorkerOption[];
    agent.handle.send('Hello.');
    await agent.until(() => agent.seen.results.length === 1);
    assert.match(agent.seen.results[0].text, /^fake-small high fast did nothing\.$/, 'set before its first turn; the option that governs what it asks is never set');
    assert.deepEqual(offered().map((option) => [option.id, option.category ?? '', option.current, option.values.map((value) => value.id).join(' ')]), [
      ['reasoning', 'thought_level', 'high', 'low medium high'], ['speed', 'speed', 'fast', 'off fast'], ['web_search', '', 'off', 'off on'],
    ], 'neither its model, its mode, nor what governs its permissions');
    await agent.handle.control({ subtype: 'set_options', options: { web_search: 'on', speed: '' } });
    assert.equal(offered().find((option) => option.id === 'web_search')?.current, 'on', 'a boolean option, set as one');
    assert.deepEqual(await agent.handle.control({ subtype: 'set_model', model: 'fake-large' }), { model: 'fake-large' });
    assert.deepEqual(offered().find((option) => option.id === 'reasoning'), { id: 'reasoning', name: 'Reasoning', category: 'thought_level', current: 'high', values: [{ id: 'low', name: 'Low' }, { id: 'medium', name: 'Medium' }, { id: 'high', name: 'High' }, { id: 'max', name: 'Max' }] }, 'the new model put it back to medium: the choice is set again');
    await agent.handle.control({ subtype: 'set_options', options: { reasoning: 'max' } });
    assert.deepEqual(await agent.handle.control({ subtype: 'set_model', model: 'fake-small' }), { model: 'fake-small' });
    assert.equal(offered().find((option) => option.id === 'reasoning')?.current, 'medium', 'a value the model does not take is left alone');
    agent.handle.send('Hello.');
    await agent.until(() => agent.seen.results.length === 2);
    assert.match(agent.seen.results[1].text, /^fake-small fast web did nothing\.$/);
    await agent.handle.stop(0);
  });

  it('gives a run\'s effort and fast mode to the options of those categories', async () => {
    const agent = run(folder(), { effort: 'low', fastMode: true });
    agent.handle.send('Hello.');
    await agent.until(() => agent.seen.results.length === 1);
    assert.match(agent.seen.results[0].text, /^fake-small low fast did nothing\.$/);
    await agent.handle.stop(0);
  });

  it('takes a model at once, asks the user a question, and loads its conversation in a new process', async () => {
    const cwd = folder();
    const first = run(cwd, { permissionMode: 'acceptEdits' });
    first.handle.send('Hello.');
    await first.until(() => first.seen.results.length === 1);
    assert.deepEqual(await first.handle.control({ subtype: 'set_model', model: 'fake-large' }), { model: 'fake-large' });
    first.handle.send('Please ask.');
    await first.until(() => first.seen.elicitations.length === 1);
    const question = first.seen.elicitations[0];
    assert.equal(question.message, 'Which color?');
    assert.deepEqual(question.fields.map((field) => [field.name, field.kind, field.options]), [['color', 'choice', ['red', 'blue']]]);
    first.handle.answerElicitation(question.requestId, { action: 'accept', content: { color: 'blue' } });
    await first.until(() => first.seen.results.length === 2);
    assert.match(first.seen.results[1].text, /^fake-large heard blue\.$/);
    await first.handle.stop(0);
    const conversation = first.conversations[0];
    const second = run(cwd, { conversation, resume: true, permissionMode: 'acceptEdits' });
    second.handle.send('Hello again.');
    await second.until(() => second.seen.results.length === 1);
    assert.deepEqual(second.conversations, [conversation], 'the same conversation, loaded');
    assert.equal(second.seen.results[0].ok, true);
    await second.handle.stop(0);
  });

  it('an agent whose modes are unknown keeps its own default but never runs a plan, and gets the variables of its mode', async () => {
    const known = AGENTS.kimi;
    AGENTS.kimi = { ...known, sessionModes: { auto: ['yolo'], acceptEdits: ['yolo'], manual: ['ask'], plan: ['read-only'] }, lenientModes: true, modeEnv: (mode) => ({ FAKE_ACP_TAG: mode }) };
    try {
      const cwd = folder();
      const lenient = run(cwd, { provider: 'kimi', permissionMode: 'manual' });
      lenient.handle.send('Hello.');
      await lenient.until(() => lenient.seen.results.length === 1);
      assert.equal(lenient.seen.results[0].text, 'manual fake-small did nothing.', 'in its default mode, with its mode\'s variables');
      await assert.rejects(lenient.handle.control({ subtype: 'set_permission_mode', mode: 'auto' }), 'other variables: only at its next start');
      await lenient.handle.stop(0);
      const planning = run(cwd, { provider: 'kimi', permissionMode: 'plan' });
      planning.handle.send('Please edit.');
      await planning.until(() => planning.seen.results.length === 1);
      assert.equal(planning.seen.results[0].ok, false, 'no plan mode: nothing runs');
      assert.equal(readFileSync(path.join(cwd, 'notes.txt'), 'utf8'), 'one\n');
      await planning.handle.stop(0);
    } finally {
      AGENTS.kimi = known;
    }
  });

  it('refuses pictures to an agent that takes none, saying so, and plan mode never writes', async () => {
    const cwd = folder();
    const blind = run(cwd, {}, { FAKE_ACP_IMAGES: '0' });
    blind.handle.send('Look at this.', [{ mediaType: 'image/png', data: 'iVBORw0KGgo=' }]);
    await blind.until(() => blind.seen.results.length === 1);
    assert.equal(blind.seen.results[0].ok, false);
    assert.match(blind.seen.results[0].text, /Gemini/);
    await blind.handle.stop(0);
    const planning = run(cwd, { permissionMode: 'plan' });
    planning.handle.send('Please edit.');
    await planning.until(() => planning.seen.results.length === 1);
    assert.match(planning.seen.results[0].text, /wrote nothing \(plan mode\)/, 'put in the agent\'s own plan mode');
    assert.equal(readFileSync(path.join(cwd, 'notes.txt'), 'utf8'), 'one\n');
    await planning.handle.stop(0);
  });
});
