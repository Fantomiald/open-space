import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const HOST = fileURLToPath(new URL('./simulator-host.mjs', import.meta.url));
/** serve-sim is for Macs with Apple Silicon */
const skip = process.platform !== 'darwin' || process.arch !== 'arm64';

test('serves a device’s picture, size, input and elements alone, behind an address nobody knows, until its stdin closes', { skip, timeout: 30_000 }, async (t) => {
  const child = spawn(process.execPath, [HOST], { stdio: ['pipe', 'pipe', 'inherit'] });
  t.after(() => child.kill('SIGKILL'));
  // 'close' comes after the output is read, so an address printed just before the end still wins
  const ended = once(child, 'close').then(([code, signal]) => assert.fail(`the host ended before its address, exit ${code ?? signal}`));
  const [line] = await Promise.race([once(createInterface({ input: child.stdout }), 'line'), ended]) as [string];
  const { address } = JSON.parse(line) as { address: string };
  assert.match(address, /^http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{48}$/);
  const udid = '00000000-0000-0000-0000-000000000000';
  const status = async (url: string, method = 'GET') => (await fetch(url, { method })).status;
  for (const path of ['', '/', '/exec', `/helper/${udid}/exec`, `/helper/${udid}/ax/act`]) assert.equal(await status(address + path), 404, path);
  assert.equal(await status(`${address}/helper/${udid}/config`, 'POST'), 404);
  // without the secret of the address, nothing
  assert.equal(await status(`${new URL(address).origin}/helper/${udid}/config`), 404);
  child.stdin.end();
  const [code] = await once(child, 'exit') as [number];
  assert.equal(code, 0);
});
