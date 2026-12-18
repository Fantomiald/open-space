// A small ACP agent for tests and for trying Open Space without an account: `node server/fixtures/fake-acp-agent.mjs`.
// Deterministic, it answers what the last text of its prompt (the user's message) asks by the words found in it, several
// combined at will:
//   "plan"   sends a plan of three steps
//   "run"    runs a command (`echo hello`), asking first unless its mode is "auto"
//   "edit"   writes notes.txt in its folder, asking first in its "default" mode, its diff in the request and the update
// Its "plan" mode runs and writes nothing.
//   "mcp"    calls the set_pending tool of the open-space MCP server (Open Space allows it without asking)
//   "ask"    asks the user a question (an elicitation form) and says the answer
//   "slow"   works for 5 s, or until it is cancelled
// Every turn thinks first, says what it did, and sends its meter (cost in dollars, growing). Pictures are taken unless
// FAKE_ACP_IMAGES=0; FAKE_ACP_TAG is put before what it says (a test reads its environment that way). It has a `model` and a `mode` option and loads any session it made (`fake-...`). Nothing is written
// besides notes.txt, and nothing goes on the network.
import { writeFileSync } from 'node:fs';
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

const optionsOf = (session) => [
  { id: 'model', name: 'Model', category: 'model', type: 'select', currentValue: session.model, options: MODELS },
  { id: 'mode', name: 'Mode', category: 'mode', type: 'select', currentValue: session.mode, options: MODES },
];

const sessionOf = (sessionId) => {
  const session = sessions.get(sessionId);
  if (!session) throw new RequestError(-32002, `Resource not found: ${sessionId}`);
  return session;
};

const open = (sessionId, cwd) => {
  const session = { cwd, model: 'fake-small', mode: 'default', turns: 0, cancel: null, told: false };
  sessions.set(sessionId, session);
  return session;
};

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

async function callMcp(client, sessionId) {
  const toolCallId = 'call-mcp';
  const call = { toolCallId, title: 'open-space: set_pending', kind: 'other', status: 'pending', rawInput: { server: 'open-space', tool: 'set_pending', arguments: { items: [] } }, _meta: { is_mcp_tool_call: true } };
  await update(client, sessionId, { sessionUpdate: 'tool_call', ...call });
  const yes = await allowed(client, sessionId, call);
  await update(client, sessionId, { sessionUpdate: 'tool_call_update', toolCallId, status: yes ? 'completed' : 'failed', content: [{ type: 'content', content: { type: 'text', text: yes ? 'pending: none' : 'refused' } }] });
  return yes ? 'called set_pending' : 'was refused set_pending';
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
  if (wants('mcp')) done.push(await callMcp(client, sessionId));
  if (wants('ask')) done.push(await ask(client, sessionId));
  if (wants('slow') && !(await slow(session))) return { stopReason: 'cancelled' };
  if (pictures) done.push(`saw ${pictures} picture${pictures > 1 ? 's' : ''}`);
  const words = `${tag}${session.model} ${done.length ? done.join(', ') : 'did nothing'}.`;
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
    return { sessionId, configOptions: optionsOf(open(sessionId, params.cwd)) };
  })
  .onRequest('session/load', ({ params }) => {
    if (!params.sessionId.startsWith('fake-')) throw new RequestError(-32002, `Resource not found: ${params.sessionId}`);
    return { configOptions: optionsOf(sessions.get(params.sessionId) ?? open(params.sessionId, params.cwd)) };
  })
  .onRequest('session/set_config_option', ({ params }) => {
    const session = sessionOf(params.sessionId);
    const known = params.configId === 'model' ? MODELS : params.configId === 'mode' ? MODES : null;
    if (!known?.some((each) => each.value === params.value)) throw new RequestError(-32602, `Unknown value ${params.value} for ${params.configId}`);
    session[params.configId] = params.value;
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
