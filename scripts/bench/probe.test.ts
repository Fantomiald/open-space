import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { test } from 'node:test';
import type { ServerNumbers } from './probe.ts';

test('measures a process from inside: event loop, CPU, memory, and the synchronous calls with where they are made', async () => {
  const source = `
    import { readFileSync } from 'node:fs';
    process.on('message', (m) => {
      if (m !== 'work') return;
      for (let i = 0; i < 3; i++) readFileSync(process.execPath, { flag: 'r' }).length;
      const until = Date.now() + 120; while (Date.now() < until) {}
      setTimeout(() => process.send('worked'), 50);
    });
  `;
  const child = spawn(process.execPath, ['--import', new URL('probe.ts', import.meta.url).href, '--input-type=module', '-e', source], { stdio: ['ignore', 'inherit', 'inherit', 'ipc'] });
  const ask = async (message: string) => {
    const answer = once(child, 'message');
    child.send(message);
    return (await answer)[0];
  };
  await ask('bench:start');
  await ask('work');
  const numbers = await ask('bench:read') as ServerNumbers;
  child.kill();
  assert.ok(numbers.loopDelayMaxMs >= 100, `longest pause ${numbers.loopDelayMaxMs}`);
  assert.ok(numbers.cpuPercent > 0 && numbers.rssMB > 0);
  const reads = numbers.syncCalls.find((call) => call.call.startsWith('readFileSync '));
  assert.equal(reads?.count, 3);
  assert.match(reads.call, /eval/);
  // what readFileSync calls by itself is not counted a second time
  assert.ok(!numbers.syncCalls.some((call) => call.call.startsWith('openSync ')));
});
