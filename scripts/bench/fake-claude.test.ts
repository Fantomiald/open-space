import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import path from 'node:path';
import readline from 'node:readline';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { STAMP } from './stamp.ts';

const fake = fileURLToPath(new URL('fake-claude.ts', import.meta.url));
const env = { PATH: `${path.dirname(process.execPath)}${path.delimiter}${process.env.PATH}` };

// the server starts it as it starts claude: the file itself, not through node
test('runs on its own and says its version', { skip: process.platform === 'win32' }, () => {
  assert.match(execFileSync(fake, ['--version'], { env, encoding: 'utf8' }), /Claude Code/);
});

test('writes for the time asked, under the session id it was given, and stamps its tool calls', { skip: process.platform === 'win32' }, async () => {
  const child = spawn(fake, ['-p', '--session-id', 'abc12345-test'], { env, stdio: ['pipe', 'pipe', 'inherit'] });
  const from = Date.now();
  child.stdin.write(`${JSON.stringify({ type: 'user', message: { content: [{ type: 'text', text: 'write for 1s' }] } })}\n`);
  const seen: { type: string; session_id: string }[] = [];
  const stamps: number[] = [];
  for await (const line of readline.createInterface({ input: child.stdout })) {
    const message = JSON.parse(line) as { type: string; session_id: string };
    seen.push(message);
    const stamp = STAMP.exec(line);
    if (stamp) stamps.push(Number(stamp[1]));
    if (message.type === 'result') break;
  }
  child.stdin.end();
  assert.ok(seen.every((message) => message.session_id === 'abc12345-test'));
  assert.ok(Date.now() - from >= 1000);
  assert.ok(stamps.length > 0 && stamps.every((at) => at >= from && at <= Date.now()));
});

// the same work whatever the machine does meanwhile: two servers are then asked to carry the same lines
test('writes the number of steps asked: the same lines every time', { skip: process.platform === 'win32' }, async () => {
  const write = async () => {
    const child = spawn(fake, ['-p', '--session-id', 'abc12345-test'], { env, stdio: ['pipe', 'pipe', 'inherit'] });
    child.stdin.write(`${JSON.stringify({ type: 'user', message: { content: [{ type: 'text', text: 'write 2 steps' }] } })}\n`);
    let lines = 0;
    for await (const line of readline.createInterface({ input: child.stdout })) {
      lines++;
      if ((JSON.parse(line) as { type: string }).type === 'result') break;
    }
    child.stdin.end();
    return lines;
  };
  const [first, second] = await Promise.all([write(), write()]);
  assert.equal(first, second);
  // 2 steps of 3 tool calls each
  assert.ok(first > 100, `${first} lines`);
});
