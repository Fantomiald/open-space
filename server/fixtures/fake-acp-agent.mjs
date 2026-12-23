// A small ACP agent for tests and for trying Open Space without an account: `node server/fixtures/fake-acp-agent.mjs`.
// Deterministic, it answers what the last text of its prompt (the user's message) asks by the words found in it, several
// combined at will:
//   "plan"   sends a plan of three steps
//   "run"    runs a command (`echo hello`), asking first unless its mode is "auto"
//   "edit"   writes notes.txt in its folder, asking first in its "default" mode, its diff in the request and the update
// Its "plan" mode runs and writes nothing.
//   "mcp"    calls the set_pending tool of the open-space MCP server it was given in session/new, for real (plain HTTP
//            JSON-RPC: initialize, then tools/call; Open Space allows it without asking); given none, it only says so
//   "ask"    asks the user a question (an elicitation form) and says the answer
//   "slow"   works for 5 s, or until it is cancelled
// Every turn thinks first, says what it did, and sends its meter (cost in dollars, growing). Pictures are taken unless
// FAKE_ACP_IMAGES=0; FAKE_ACP_TAG is put before what it says (a test reads its environment that way). It has a `model` and a `mode` option and loads any session it made (`fake-...`). Nothing is written
// besides notes.txt, and nothing goes on the network but to the open-space MCP server it was given.
import { writeFileSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { Readable, Writable } from 'node:stream';
import { agent, ndJsonStream, PROTOCOL_VERSION, RequestError } from '@agentclientprotocol/sdk';

const MODELS = [{ value: 'fake-small', name: 'Fake Small' }, { value: 'fake-large', name: 'Fake Large' }];
const MODES = [{ value: 'default', name: 'Default' }, { value: 'accept-edits', name: 'Accept edits' }, { value: 'auto', name: 'Auto' }, { value: 'plan', name: 'Plan' }];
const COMMANDS = [{ name: 'review', description: 'Review the changes', input: { hint: '[file]' } }, { name: 'plan', description: 'Plan before working' }];
const SLOW_MS = 5000;
const images = process.env.FAKE_ACP_IMAGES !== '0';
const tag = process.env.FAKE_ACP_TAG ? `${process.env.FAKE_ACP_TAG} ` : '';

/** each session: its folder, its option values, its turns so far, the cancel of the turn under way, its commands told */
const sessions = new Map();
let made = 0;

const EFFORTS = [{ value: 'low', name: 'Low' }, { value: 'medium', name: 'Medium' }, { value: 'high', name: 'High' }];
const SPEEDS = [{ value: 'off', name: 'Standard' }, { value: 'fast', name: 'Fast' }];
const POLICIES = [{ value: 'ask', name: 'Ask' }, { value: 'never', name: 'Never ask' }];
/** the efforts of the session's model: its last model takes one more, and a change of model puts the effort back to medium */
const effortsOf = (session) => (session.model === MODELS[MODELS.length - 1].value ? [...EFFORTS, { value: 'max', name: 'Max' }] : EFFORTS);

const optionsOf = (session) => [
  { id: 'model', name: 'Model', category: 'model', type: 'select', currentValue: session.model, options: MODELS },
  { id: 'reasoning', name: 'Reasoning', category: 'thought_level', type: 'select', currentValue: session.reasoning, options: effortsOf(session) },
  { id: 'speed', name: 'Speed', category: 'speed', type: 'select', currentValue: session.speed, options: SPEEDS },
  { id: 'web_search', name: 'Web search', type: 'boolean', currentValue: session.web_search },
  { id: 'approval_policy', name: 'Approval policy', type: 'select', currentValue: session.approval_policy, options: POLICIES },
  { id: 'mode', name: 'Mode', category: 'mode', type: 'select', currentValue: session.mode, options: MODES },
];

const sessionOf = (sessionId) => {
  const session = sessions.get(sessionId);
  if (!session) throw new RequestError(-32002, `Resource not found: ${sessionId}`);
  return session;
};

/** The address of the open-space MCP server among those a session was given (session/new, session/load), or null. */
const openSpaceOf = (servers) => (servers ?? []).find((server) => server.type === 'http' && server.name === 'open-space')?.url ?? null;

const open = (sessionId, cwd, servers) => {
  const session = { cwd, model: 'fake-small', mode: 'default', reasoning: 'medium', speed: 'off', web_search: false, approval_policy: 'ask', turns: 0, cancel: null, told: false, openSpace: openSpaceOf(servers) };
  sessions.set(sessionId, session);
  return session;
};

/** One JSON-RPC request to an MCP server over HTTP (a POST per message, as Open Space serves it): its result. */
function mcpRequest(url, id, method, params) {
  const body = JSON.stringify({ jsonrpc: '2.0', id, method, params });
  return new Promise((resolve, reject) => {
    const request = http.request(url, { method: 'POST', headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream', 'Content-Length': Buffer.byteLength(body) } }, (response) => {
      let text = '';
      response.setEncoding('utf8');
      response.on('data', (chunk) => { text += chunk; });
      response.on('end', () => {
        try {
          const answer = JSON.parse(text);
          if (answer.error) reject(new Error(answer.error.message));
          else resolve(answer.result);
        } catch { reject(new Error(`MCP server answered ${response.statusCode}`)); }
      });
    });
    request.on('error', reject);
    request.end(body);
  });
}

/** Calls a tool of the open-space MCP server: initialize first, then tools/call; the text it answered. */
async function callOpenSpace(url, tool, args) {
  await mcpRequest(url, 1, 'initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'fake-acp-agent', version: '1.0.0' } });
  const result = await mcpRequest(url, 2, 'tools/call', { name: tool, arguments: args });
  const text = (result?.content ?? []).filter((block) => block.type === 'text').map((block) => block.text).join('\n');
  if (result?.isError) throw new Error(text || 'refused');
  return text;
}

const update = (client, sessionId, value) => client.notify('session/update', { sessionId, update: value });
const say = (client, sessionId, text) => update(client, sessionId, { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } });

/** Asks the permission of a call; true when it is allowed. */
async function allowed(client, sessionId, toolCall) {
  const answer = await client.request('session/request_permission', {
    sessionId, toolCall, options: [{ optionId: 'allow', name: 'Allow', kind: 'allow_once' }, { optionId: 'deny', name: 'Deny', kind: 'reject_once' }],
  });
  return answer.outcome.outcome === 'selected' && answer.outcome.optionId === 'allow';
}

async function runCommand(client, sessionId, session) {
  if (session.mode === 'plan') return 'ran nothing (plan mode)';
  const toolCallId = 'call-run';
  const call = { toolCallId, title: 'echo hello', kind: 'execute', status: 'pending', rawInput: { command: 'echo hello' } };
  await update(client, sessionId, { sessionUpdate: 'tool_call', ...call });
  const yes = session.mode === 'auto' || (await allowed(client, sessionId, call));
  await update(client, sessionId, yes
    ? { sessionUpdate: 'tool_call_update', toolCallId, status: 'completed', content: [{ type: 'content', content: { type: 'text', text: 'hello' } }] }
    : { sessionUpdate: 'tool_call_update', toolCallId, status: 'failed' });
  return yes ? 'ran echo hello' : 'was refused the command';
}

async function edit(client, sessionId, session) {
  if (session.mode === 'plan') return 'wrote nothing (plan mode)';
  const toolCallId = 'call-edit';
  const file = path.join(session.cwd, 'notes.txt');
  const diff = { type: 'diff', path: file, oldText: 'one\n', newText: 'one\ntwo\n' };
  await update(client, sessionId, { sessionUpdate: 'tool_call', toolCallId, title: 'Editing notes.txt', kind: 'edit', status: 'pending', locations: [{ path: file }] });
  if (session.mode === 'default' && !(await allowed(client, sessionId, { toolCallId, title: 'Editing notes.txt', kind: 'edit', status: 'pending', content: [diff] }))) {
    await update(client, sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status: 'failed' });
    return 'was refused the edit';
  }
  writeFileSync(file, diff.newText);
  await update(client, sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status: 'completed', content: [diff] });
  return 'wrote notes.txt';
}

async function callMcp(client, sessionId, session) {
  const toolCallId = 'call-mcp';
  const args = { items: ['Look at what the fake agent did'] };
  const call = { toolCallId, title: 'open-space: set_pending', kind: 'other', status: 'pending', rawInput: { server: 'open-space', tool: 'set_pending', arguments: args }, _meta: { is_mcp_tool_call: true } };
  await update(client, sessionId, { sessionUpdate: 'tool_call', ...call });
  const yes = await allowed(client, sessionId, call);
  const reply = (status, text) => update(client, sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status, content: [{ type: 'content', content: { type: 'text', text } }] });
  if (!yes) { await reply('failed', 'refused'); return 'was refused set_pending'; }
  if (!session.openSpace) { await reply('completed', 'no open-space server was given'); return 'called set_pending'; }
  try {
    await reply('completed', (await callOpenSpace(session.openSpace, 'set_pending', args)) || 'done');
    return 'called set_pending';
  } catch (error) {
    await reply('failed', error instanceof Error ? error.message : String(error));
    return 'could not reach set_pending';
  }
}

async function ask(client, sessionId) {
  const answer = await client.request('elicitation/create', {
    sessionId, mode: 'form', message: 'Which color?',
    requestedSchema: { type: 'object', title: 'Color', properties: { color: { type: 'string', title: 'Color', enum: ['red', 'blue'] } }, required: ['color'] },
  });
  return answer.action === 'accept' ? `heard ${answer.content?.color ?? 'nothing'}` : `heard no answer (${answer.action})`;
}

function slow(session) {
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve(true), SLOW_MS);
    session.cancel = () => { clearTimeout(timer); resolve(false); };
  });
}

async function turn({ params, client }) {
  const { sessionId } = params;
  const session = sessionOf(sessionId);
  session.turns += 1;
  const text = params.prompt.filter((block) => block.type === 'text').at(-1)?.text ?? '';
  const pictures = params.prompt.filter((block) => block.type === 'image').length;
  const wants = (word) => new RegExp(`\\b${word}\\b`, 'i').test(text);
  const done = [];
  // told at its first turn, when the client surely knows the session (an update sent with session/new's answer may come first)
  if (!session.told) {
    session.told = true;
    await update(client, sessionId, { sessionUpdate: 'available_commands_update', availableCommands: COMMANDS });
  }
  await update(client, sessionId, { sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: 'Reading the request.' } });
  await update(client, sessionId, { sessionUpdate: 'agent_thought_chunk', content: { type: 'text', text: ' Deciding what to do.' } });
  if (wants('plan')) {
    await update(client, sessionId, { sessionUpdate: 'plan', entries: [
      { content: 'Read the code', priority: 'high', status: 'completed' },
      { content: 'Write the fix', priority: 'high', status: 'in_progress' },
      { content: 'Run the tests', priority: 'medium', status: 'pending' },
    ] });
    done.push('planned');
  }
  if (wants('run')) done.push(await runCommand(client, sessionId, session));
  if (wants('edit')) done.push(await edit(client, sessionId, session));
  if (wants('mcp')) done.push(await callMcp(client, sessionId, session));
  if (wants('ask')) done.push(await ask(client, sessionId));
  if (wants('slow') && !(await slow(session))) return { stopReason: 'cancelled' };
  if (pictures) done.push(`saw ${pictures} picture${pictures > 1 ? 's' : ''}`);
  const set = [session.reasoning !== 'medium' ? session.reasoning : '', session.speed === 'fast' ? 'fast' : '', session.web_search ? 'web' : '', session.approval_policy !== 'ask' ? session.approval_policy : ''].filter(Boolean).map((each) => ` ${each}`).join('');
  const words = `${tag}${session.model}${set} ${done.length ? done.join(', ') : 'did nothing'}.`;
  await say(client, sessionId, words.slice(0, 12));
  await say(client, sessionId, words.slice(12));
  await update(client, sessionId, { sessionUpdate: 'usage_update', used: 1000 * session.turns, size: 200000, cost: { amount: 0.01 * session.turns, currency: 'USD' } });
  return { stopReason: 'end_turn', usage: { inputTokens: 900 * session.turns, outputTokens: 100, totalTokens: 1000 * session.turns } };
}

const app = agent({ name: 'fake-acp-agent' })
  .onRequest('initialize', () => ({
    protocolVersion: PROTOCOL_VERSION,
    agentInfo: { name: 'fake-acp-agent', title: 'Fake agent', version: '1.0.0' },
    agentCapabilities: { loadSession: true, promptCapabilities: { image: images, embeddedContext: false }, mcpCapabilities: { http: true, sse: false } },
    authMethods: [],
  }))
  .onRequest('session/new', ({ params }) => {
    const sessionId = `fake-${process.pid}-${++made}`;
    return { sessionId, configOptions: optionsOf(open(sessionId, params.cwd, params.mcpServers)) };
  })
  .onRequest('session/load', ({ params }) => {
    if (!params.sessionId.startsWith('fake-')) throw new RequestError(-32002, `Resource not found: ${params.sessionId}`);
    const known = sessions.get(params.sessionId);
    if (known) known.openSpace = openSpaceOf(params.mcpServers);
    return { configOptions: optionsOf(known ?? open(params.sessionId, params.cwd, params.mcpServers)) };
  })
  .onRequest('session/set_config_option', ({ params }) => {
    const session = sessionOf(params.sessionId);
    const known = { model: MODELS, mode: MODES, reasoning: effortsOf(session), speed: SPEEDS, approval_policy: POLICIES }[params.configId] ?? null;
    const flag = params.configId === 'web_search' && typeof params.value === 'boolean';
    if (!flag && !known?.some((each) => each.value === params.value)) throw new RequestError(-32602, `Unknown value ${params.value} for ${params.configId}`);
    session[params.configId] = params.value;
    if (params.configId === 'model') session.reasoning = 'medium';
    return { configOptions: optionsOf(session) };
  })
  .onRequest('session/set_mode', ({ params }) => {
    const session = sessionOf(params.sessionId);
    if (!MODES.some((each) => each.value === params.modeId)) throw new RequestError(-32602, `Unknown mode ${params.modeId}`);
    session.mode = params.modeId;
    return {};
  })
  .onRequest('session/prompt', turn)
  .onRequest('session/close', ({ params }) => { sessions.delete(params.sessionId); return {}; })
  .onNotification('session/cancel', ({ params }) => { sessions.get(params.sessionId)?.cancel?.(); });

app.connect(ndJsonStream(Writable.toWeb(process.stdout), Readable.toWeb(process.stdin)));
