#!/usr/bin/env node
// A stand-in for claude -p: answers the control requests and writes a long Markdown answer, a few words at a time.
import readline from 'node:readline';
import { stamp } from './stamp.ts';

const args = process.argv.slice(2);
if (args.includes('--version')) { console.log('2.1.337 (Claude Code)'); process.exit(0); }
if (args[0] === 'auth') { console.log(JSON.stringify({ loggedIn: true, email: 'dev@example.com', authMethod: 'claude.ai', apiProvider: 'firstParty' })); process.exit(0); }
if (!args.includes('-p')) process.exit(0);

const id = args[args.indexOf(args.includes('--session-id') ? '--session-id' : '--resume') + 1];
const model = 'claude-haiku-5-5';
const out = (message: object) => process.stdout.write(`${JSON.stringify({ session_id: id, ...message })}\n`);
const WORDS = 'the build reads each file once and keeps what changed so the next run is shorter than the one before it and the tests say so'.split(' ');
const usage = { input_tokens: 2, cache_creation_input_tokens: 500, cache_read_input_tokens: 42_000, output_tokens: 300 };
const CODE = '\n\n```ts\nexport const total = (list: number[]) => list.reduce((a, b) => a + b, 0);\nconsole.log(total([1, 2, 3]));\n```\n';
let turn = 0, stopped = false, started = false;
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const event = (value: object) => out({ type: 'stream_event', event: value, parent_tool_use_id: null });
const assistant = (messageId: string, content: object) => out({ type: 'assistant', message: { id: messageId, role: 'assistant', model, type: 'message', content: [content], usage }, parent_tool_use_id: null });

/** One message streamed word by word, as the real one comes. */
async function say(messageId: string, step: number) {
  event({ type: 'message_start', message: { id: messageId, role: 'assistant', model, content: [], usage } });
  event({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
  let text = '';
  const piece = async (more: string) => {
    text += more;
    event({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: more } });
    await sleep(40);
  };
  await piece(`### Step ${step}\n\n`);
  for (let n = 0; n < 50 && !stopped; n++) {
    const word = WORDS[(n + step) % WORDS.length];
    await piece(n % 11 === 0 ? `**${word}** ` : `${word} `);
  }
  if (step % 2) await piece(CODE);
  assistant(messageId, { type: 'text', text });
}

async function tool(messageId: string, call: string, n: number) {
  const at = stamp();
  assistant(messageId, { type: 'tool_use', id: call, name: 'Bash', input: { command: `npm test -- part-${n} ${at}`, description: `Runs the tests ${at}` } });
  await sleep(150);
  out({ type: 'user', message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: call, content: 'ok 12 tests passed' }] }, parent_tool_use_id: null });
}

/** Writes until `ms` have passed or `steps` steps are written, whichever comes first. */
async function work(ms: number, steps: number) {
  if (!started) {
    started = true;
    out({ type: 'system', subtype: 'init', cwd: process.cwd(), tools: ['Bash', 'Read', 'Edit'], mcp_servers: [], model, permissionMode: 'default', slash_commands: ['compact'], claude_code_version: '2.1.337', agents: [], skills: [], plugins: [] });
  }
  const from = Date.now();
  stopped = false;
  let step = 0;
  while (!stopped && step < steps && Date.now() - from < ms) {
    const messageId = `msg_${id.slice(0, 8)}_${turn}_${step}`;
    await say(messageId, step);
    for (let n = 0; n < 3 && !stopped; n++) await tool(`${messageId}_${n}`, `toolu_${id.slice(0, 8)}_${turn}_${step}_${n}`, n);
    step++;
  }
  turn++;
  out({ type: 'result', subtype: 'success', is_error: false, duration_ms: Date.now() - from, num_turns: 1, result: 'Done.', usage, modelUsage: {}, total_cost_usd: 0 });
}

interface Request {
  type: string;
  request_id?: string;
  request?: { subtype: string };
  message?: { content: { text?: string }[] };
}

let queue = Promise.resolve();
function read(line: string) {
  let message: Request;
  try { message = JSON.parse(line) as Request; } catch { return; }
  if (message.type === 'control_request') {
    if (message.request?.subtype === 'interrupt') stopped = true;
    out({ type: 'control_response', response: { subtype: 'success', request_id: message.request_id, response: { commands: [], models: [], account: {} } } });
  } else if (message.type === 'user') {
    const text = message.message?.content.map((part) => part.text ?? '').join('') ?? '';
    const steps = Number(/write (\d+) steps/.exec(text)?.[1] ?? Number.POSITIVE_INFINITY);
    const seconds = Number(/write for (\d+)s/.exec(text)?.[1] ?? 1);
    queue = queue.then(() => work(steps === Number.POSITIVE_INFINITY ? seconds * 1000 : steps * 60_000, steps));
  }
}
readline.createInterface({ input: process.stdin }).on('line', read).on('close', () => process.exit(0));
