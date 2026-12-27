// The judge judged: it fails with what the server said, and it leaves nothing behind when it is stopped.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, linkSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { claim, stable, start } from './harness.ts';

test('a server command that ends at once fails with what it printed', { timeout: 60_000 }, async (t) => {
  const command = `"${process.execPath}" -e "console.error('no server here'); process.exit(3)"`;
  await assert.rejects(start(t, { command }), /ended \(3\)[\s\S]*no server here/);
});

test('volatile values are replaced before a comparison, each id by the same name every time', () => {
  const first = '0b0f6c1e-9d1a-4c56-8f3e-2a7d5b9c1e11', second = '7d4a2f90-1111-4222-8333-944455556666';
  const value = { id: first, other: second, again: `session ${first}`, at: 1_795_000_000_000, ms: 12, turns: 1, url: 'http://127.0.0.1:51234/x', cwd: '/made/up/work/app' };
  assert.deepEqual(stable(value, { '/made/up': '<root>', '51234': '<port>' }), {
    id: '<id1>', other: '<id2>', again: 'session <id1>', at: '<time>', ms: '<ms>', turns: 1, url: 'http://127.0.0.1:<port>/x', cwd: '<root>/work/app',
  });
});

// a system hands the ports from 32768 up (Linux, 49152 elsewhere) to whoever asks for any, another test included
test('the ports of a server are none the system hands out by itself', { timeout: 60_000 }, async (t) => {
  const { port, hooksPort, modsPort } = await start(t);
  const ports = [port, hooksPort, modsPort];
  assert.ok(ports.every((each) => each >= 20_000 && each < 26_000), ports.join());
  assert.equal(new Set(ports).size, 3, ports.join());
});

// a server binds its port some time after it was chosen, and again after a restart: the test files run side by side
test('a port given to a test process is given to no other while it runs', { timeout: 60_000 }, async () => {
  let port = 20_000;
  while (!(await claim(port))) port++;
  const script = `import { claim } from ${JSON.stringify(new URL('./harness.ts', import.meta.url).href)}; process.exit((await claim(${port})) ? 1 : 0);`;
  assert.equal(spawnSync(process.execPath, ['--input-type=module', '-e', script], { stdio: 'inherit' }).status, 0, `${port} was given twice`);
});

// a test reads served.json while the stand-in is run again
test('the stand-in for Tailscale replaces its file whole, never rewrites it in place', (t) => {
  const home = mkdtempSync(path.join(os.tmpdir(), 'snowkite-tailscale-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const serve = (...args: string[]) => assert.equal(spawnSync(process.execPath, [path.join(import.meta.dirname, 'fake-tailscale.ts'), 'serve', ...args], { env: { ...process.env, HOME: home }, stdio: 'inherit' }).status, 0);
  const file = path.join(home, 'served.json'), before = path.join(home, 'before.json');
  serve('--bg', '--https=443', 'http://127.0.0.1:1');
  const written = readFileSync(file, 'utf8');
  // a second name of the file as it is now: what a reader that opened it then would get
  linkSync(file, before);
  serve('--https=443', 'off');
  assert.equal(readFileSync(before, 'utf8'), written);
  assert.equal(readFileSync(file, 'utf8'), '{}');
});

// Windows removes no folder a program is still in, and one that was stopped may stay there a moment
test('the folder of a server is removed though a program is in it for a moment more', { timeout: 60_000 }, async (t) => {
  let cleanUp: unknown;
  const server = await start({ after: (done) => { cleanUp = done; } });
  const late = spawn(process.execPath, ['-e', "console.log('in'); setTimeout(() => {}, 2000)"], { cwd: server.root, stdio: ['ignore', 'pipe', 'inherit'] });
  t.after(() => { late.kill(); });
  await once(late.stdout, 'data');
  await (cleanUp as () => Promise<void>)();
  assert.equal(existsSync(server.root), false, `${server.root} is still there`);
});

// Windows has no signals to send
test('Ctrl+C leaves no server, no agent and no folder', { timeout: 90_000, skip: process.platform === 'win32' }, async (t) => {
  const script = `
    import { start } from ${JSON.stringify(new URL('./harness.ts', import.meta.url).href)};
    // gone with the test itself, should that one be interrupted first
    process.stdin.on('end', () => process.exit()).resume();
    const server = await start({ after: () => {} });
    const page = await server.connect();
    page.send({ t: 'create', options: { cwd: server.work, name: 'Held' } });
    const { session } = await page.wait('session');
    page.send({ t: 'send', sessionId: session.id, text: 'your pid' });
    const said = await page.wait('ev', { ev: { k: 'say' } });
    console.log('ready ' + JSON.stringify({ root: server.root, pids: [server.pid(), Number(said.ev.text.slice(4))] }));
  `;
  const held = spawn(process.execPath, ['--input-type=module', '-e', script], { detached: true, stdio: ['pipe', 'pipe', 'inherit'] });
  t.after(() => { held.kill('SIGKILL'); });
  let heard = '';
  held.stdout.on('data', (chunk: Buffer) => { heard += chunk.toString(); });
  while (!heard.includes('\n')) {
    assert.equal(held.exitCode, null, 'the script ended before its server was ready');
    await once(held.stdout, 'data');
  }
  const { root, pids } = JSON.parse(heard.slice('ready '.length)) as { root: string; pids: number[] };
  assert.ok(existsSync(root));
  const gone = once(held, 'exit');
  // as a terminal does: the whole group gets it
  process.kill(-held.pid!, 'SIGINT');
  await gone;
  assert.equal(existsSync(root), false, `${root} is still there`);
  for (const pid of pids) await stopped(pid);
});

/** The agents end a moment after the server, once their input is closed. */
async function stopped(pid: number) {
  for (const until = Date.now() + 10_000; Date.now() < until;) {
    try { process.kill(pid, 0); } catch { return; }
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  assert.fail(`process ${pid} is still running`);
}
