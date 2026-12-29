#!/usr/bin/env node
// A stand-in for claude -p: it does what the message asks for, and says back what reached it, so that a test sees both
// sides of the server. The messages it knows: "ask permission", "ask question", "keep writing", "your pid",
// "your servers", "outlive the server"; any other is repeated. Its environment is the one the server gives Claude Code:
// nothing of the test reaches it but its messages.
import { randomUUID } from 'node:crypto';
import readline from 'node:readline';

const args = process.argv.slice(2);
if (args.includes('--version')) { console.log('2.1.337 (Claude Code)'); process.exit(0); }
if (args[0] === 'auth') { console.log(JSON.stringify({ loggedIn: true, email: 'dev@example.com', authMethod: 'claude.ai', apiProvider: 'firstParty' })); process.exit(0); }
if (!args.includes('-p')) process.exit(0);

const resumed = args.includes('--resume');
const id = args[args.indexOf(resumed ? '--resume' : '--session-id') + 1];
const model = 'claude-haiku-5-5';
const usage = { input_tokens: 2, output_tokens: 30 };
const out = (message: object) => process.stdout.write(`${JSON.stringify({ session_id: id, ...message })}\n`);
const assistant = (content: object) => out({ type: 'assistant', message: { id: `msg_${randomUUID()}`, role: 'assistant', model, type: 'message', content: [content], usage }, parent_tool_use_id: null });
const result = (text: string, ok = true) => out({ type: 'result', subtype: ok ? 'success' : 'error_during_execution', is_error: !ok, duration_ms: 5, num_turns: 1, result: text, usage, modelUsage: {}, total_cost_usd: 0 });
const say = (text: string) => { assistant({ type: 'text', text }); result(text); };

interface Answer { behavior: string; message?: string; updatedInput?: Record<string, unknown>; updatedPermissions?: { destination: string }[] }
const waiting = new Map<string, (answer: Answer) => void>();

/** A tool call that waits for the user, as --permission-prompt-tool stdio sends it. */
function ask(tool: string, input: object, suggestions: object[], then: (answer: Answer) => void) {
  const call = `toolu_${randomUUID()}`, request = randomUUID();
  assistant({ type: 'tool_use', id: call, name: tool, input });
  waiting.set(request, (answer) => {
    const ok = answer.behavior === 'allow';
    out({ type: 'user', message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: call, content: ok ? 'done' : answer.message, is_error: !ok }] }, parent_tool_use_id: null });
    then(answer);
  });
  out({ type: 'control_request', request_id: request, request: { subtype: 'can_use_tool', tool_name: tool, input, permission_suggestions: suggestions, tool_use_id: call } });
}

const QUESTION = { question: 'Which color?', header: 'Color', multiSelect: false, options: [{ label: 'Red', description: 'warm' }, { label: 'Blue', description: 'cold' }] };
const ECHO_RULE = { type: 'addRules', rules: [{ toolName: 'Bash', ruleContent: 'echo hello' }], behavior: 'allow', destination: 'localSettings' };
let writing = false;
let started = false;
let outlives = false;

function turn(text: string) {
  if (!started) {
    started = true;
    out({ type: 'system', subtype: 'init', cwd: process.cwd(), tools: ['Bash'], mcp_servers: [], model, permissionMode: 'default', slash_commands: ['compact'], claude_code_version: '2.1.337' });
  }
  if (text.includes('ask permission')) {
    ask('Bash', { command: 'echo hello' }, [ECHO_RULE], ({ behavior, message, updatedInput, updatedPermissions }) => {
      const kept = updatedPermissions ? `, kept for the ${updatedPermissions.map((rule) => rule.destination).join()}` : '';
      say(behavior === 'allow' ? `allowed: ${String(updatedInput?.command)}${kept}` : `refused: ${message}`);
    });
  } else if (text.includes('ask question')) {
    ask('AskUserQuestion', { questions: [QUESTION] }, [], ({ updatedInput }) => say(`answered: ${JSON.stringify(updatedInput?.answers)}`));
  } else if (text.includes('keep writing')) {
    // never ends on its own: only an interrupt does
    writing = true;
    out({ type: 'stream_event', event: { type: 'message_start', message: { id: 'msg_long', role: 'assistant', model, content: [], usage } }, parent_tool_use_id: null });
    out({ type: 'stream_event', event: { type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } }, parent_tool_use_id: null });
    out({ type: 'stream_event', event: { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'Still writing' } }, parent_tool_use_id: null });
  } else if (text.includes('your pid')) say(`pid ${process.pid}`);
  else if (text.includes('outlive the server')) {
    outlives = true;
    setInterval(() => {}, 1000);
    assistant({ type: 'text', text: `pid ${process.pid}` });
  } else if (text.includes('your servers')) say(args.find((each) => each.includes('"open-space"')) ?? 'no open-space server');
  else say(`${resumed ? 'resumed' : 'new'} conversation, you said: ${text}`);
}

interface Line {
  type: string;
  request_id: string;
  request?: { subtype: string };
  response?: { request_id: string; response: Answer };
  message?: { content: { text?: string }[] };
}

readline.createInterface({ input: process.stdin }).on('line', (line) => {
  const message = JSON.parse(line) as Line;
  if (message.type === 'control_request') {
    out({ type: 'control_response', response: { subtype: 'success', request_id: message.request_id, response: { commands: [], models: [], account: {} } } });
    if (message.request?.subtype === 'interrupt' && writing) { writing = false; result('', false); }
  } else if (message.type === 'control_response') {
    waiting.get(message.response!.request_id)?.(message.response!.response);
  } else if (message.type === 'user') turn(message.message!.content.map((part) => part.text ?? '').join(''));
}).on('close', () => { if (!outlives) process.exit(0); });
