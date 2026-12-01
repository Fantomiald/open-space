// A stand-in for `claude -p --input-format stream-json --output-format stream-json`, for the daemon's tests.
// What it does depends on the text of each user message:
//   hello          init, a partial message, the answer, the result
//   ask            calls Bash (bash-1) and asks to use it (control_request perm-1); once the control_response comes,
//                  the call's result, the answer and the result
//   many <n>       n answers, then the result
//   stream         an answer every 2 ms, until it is stopped
//   huge           one answer too large to be sent once escaped, then the result
//   after <file>   waits for <file> to exist, then a partial message, the answer and the result
//   send <file>    sends <file> to the user (SendUserFile, as Claude Code reports it), then the result
import { existsSync } from 'node:fs';
import readline from 'node:readline';

const args = process.argv.slice(2);
if (args[0] === '--version') { process.stdout.write('9.9.9 (Claude Code)\n'); process.exit(0); }
if (args[0] === 'auth') { process.stdout.write(`${JSON.stringify({ loggedIn: true, email: 'fake@example.com' })}\n`); process.exit(0); }

const say = (message) => process.stdout.write(`${JSON.stringify(message)}\n`);
const partial = () => say({ type: 'stream_event', event: { type: 'content_block_delta', delta: { type: 'text_delta', text: '…' } } });
const answer = (text) => say({ type: 'assistant', message: { content: [{ type: 'text', text }] } });
const result = (text) => say({ type: 'result', subtype: 'success', is_error: false, result: text });
const textOf = (content) => (typeof content === 'string' ? content : content.map((block) => block.text ?? '').join(''));

process.stdout.write('not json, left out\n');
readline.createInterface({ input: process.stdin }).on('line', (line) => {
  const message = JSON.parse(line);
  if (message.type === 'control_response') {
    if (message.response.request_id === 'perm-1') {
      const { behavior } = message.response.response;
      say({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'bash-1', content: behavior === 'allow' ? 'a.txt' : 'denied', is_error: behavior !== 'allow' }] } });
      answer(`answered ${behavior}`);
      result('done');
    }
    return;
  }
  const text = textOf(message.message.content);
  if (text === 'hello') {
    say({ type: 'system', subtype: 'init', cwd: process.cwd(), marker: process.env.FAKE_MARKER ?? null });
    partial();
    answer('hi');
    result('hi');
  } else if (text === 'ask') {
    answer('let me look');
    say({ type: 'assistant', message: { content: [{ type: 'tool_use', id: 'bash-1', name: 'Bash', input: { command: 'ls' } }] } });
    say({ type: 'control_request', request_id: 'perm-1', request: { subtype: 'can_use_tool', tool_name: 'Bash', input: { command: 'ls' } } });
  } else if (text.startsWith('many ')) {
    for (let index = 0; index < Number(text.slice(5)); index++) answer(`line ${index}`);
    result('many');
  } else if (text === 'stream') {
    setInterval(() => answer('more'), 2);
  } else if (text === 'huge') {
    // under the frame cap as it is, over it once its quotes are escaped
    answer('"'.repeat(17 * 1024 * 1024));
    result('huge');
  } else if (text.startsWith('send ')) {
    const file = text.slice(5);
    say({ type: 'assistant', message: { content: [{ type: 'tool_use', id: 'send-1', name: 'SendUserFile', input: { files: [file], caption: 'here', status: 'normal' } }] } });
    say({ type: 'user', message: { content: [{ type: 'tool_result', tool_use_id: 'send-1', content: '1 file delivered to user.' }] }, tool_use_result: { caption: 'here', attachments: [{ path: file, size: 5, isImage: false, pathValidated: true }] } });
    result('sent');
  } else if (text.startsWith('after ')) {
    const file = text.slice(6);
    const timer = setInterval(() => {
      if (!existsSync(file)) return;
      clearInterval(timer);
      partial();
      answer('later');
      result('later');
    }, 20);
  }
});
process.stdin.on('end', () => process.exit(0));
