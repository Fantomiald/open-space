// What of the lab is checked without Docker; the scenario itself is `run.ts check`.
import assert from 'node:assert/strict';
import { type ChildProcess, execFile, spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { test, type TestContext } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { promisify } from 'node:util';
import { servesBridge, tailscaleName } from '../../server/tailscale.ts';
import { Thread } from './page.ts';

const run = promisify(execFile);
const here = import.meta.dirname;
const preload = pathToFileURL(path.join(here, 'preload.ts')).href;
const NAME = 'box.example.ts.net';

const script = (code: string, env: NodeJS.ProcessEnv) =>
  run(process.execPath, ['--import', preload, '--input-type=module', '-e', code], { env: { ...process.env, ...env }, timeout: 20_000 });

async function listening(t: TestContext) {
  const server = net.createServer((socket) => socket.destroy());
  await once(server.listen(0, '127.0.0.1'), 'listening');
  t.after(() => server.close());
  return { server, port: (server.address() as net.AddressInfo).port };
}

test('preload: the name of the machine goes to the published port', async (t) => {
  const { server, port } = await listening(t);
  const reached = once(server, 'connection', { signal: AbortSignal.timeout(15_000) });
  const code = `import tls from 'node:tls';
    tls.connect({ host: '${NAME}', port: 443, servername: '${NAME}' }).on('error', () => {});`;
  const [[socket]] = await Promise.all([reached, script(code, { LAB_NAME: NAME, LAB_PORT: String(port) })]);
  assert.ok(socket instanceof net.Socket);
});

test('preload: the Tailscale of this computer is not to be found', async (t) => {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'atrium-lab-test-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  for (const name of ['tailscale', 'Tailscale', 'other']) writeFileSync(path.join(folder, name), '');
  const code = `import { existsSync } from 'node:fs';
    console.log(JSON.stringify(['tailscale', 'Tailscale', 'other'].map((name) => existsSync(process.env.FOLDER + '/' + name))));`;
  const { stdout } = await script(code, { LAB_NAME: NAME, LAB_PORT: '1', FOLDER: folder });
  assert.deepEqual(JSON.parse(stdout), [false, false, true]);
});

test('the stand-in tailscale says what the server reads', { skip: process.platform === 'win32' }, async () => {
  const ask = async (...args: string[]) => JSON.parse((await run(path.join(here, 'tailscale'), args)).stdout) as unknown;
  assert.equal(tailscaleName(await ask('status', '--json')), NAME);
  assert.ok(servesBridge(await ask('serve', 'status', '--json'), NAME, 4848));
});

test('check without Docker says so and ends well', async (t) => {
  const empty = mkdtempSync(path.join(os.tmpdir(), 'atrium-lab-test-'));
  t.after(() => rmSync(empty, { recursive: true, force: true }));
  const { stdout } = await run(process.execPath, [path.join(here, 'run.ts'), 'check'], { env: { ...process.env, PATH: empty }, timeout: 20_000 });
  assert.match(stdout, /Docker/);
});

const event = (seq: number) => ({ seq, at: seq, ev: { k: 'note' as const, text: `${seq}` } });
const live = (seq: number) => ({ t: 'ev' as const, sessionId: 'aaaaaaaa_1', ...event(seq) });

test('a thread asks for what it missed, and keeps each event once', () => {
  const thread = new Thread('aaaaaaaa_1');
  assert.equal(thread.hear(live(1)), null);
  assert.equal(thread.hear(live(1)), null);
  assert.deepEqual(thread.hear(live(3)), { t: 'log', sessionId: 'aaaaaaaa_1', after: 1 });
  assert.equal(thread.hear({ t: 'log', sessionId: 'aaaaaaaa_1', events: [event(2), event(3)], truncated: false }), null);
  assert.deepEqual(thread.events.map((each) => each.seq), [1, 2, 3]);
});

test('a machine that tells its sessions anew is asked for what came meanwhile', () => {
  const thread = new Thread('aaaaaaaa_1');
  thread.hear(live(1));
  const told = (id: string) => ({ t: 'machine' as const, id: 'aaaaaaaa', sessions: [{ id }], hello: {} });
  assert.deepEqual(thread.hear(told('aaaaaaaa_1') as never), { t: 'log', sessionId: 'aaaaaaaa_1', after: 1 });
  assert.equal(thread.hear(told('aaaaaaaa_2') as never), null);
});

test('a run whose lab another one took over removes nothing of it', { skip: process.platform === 'win32' }, async (t) => {
  const temporary = mkdtempSync(path.join(os.tmpdir(), 'atrium-lab-test-'));
  t.after(() => rmSync(temporary, { recursive: true, force: true }));
  const calls = path.join(temporary, 'calls');
  // a docker that writes down what it is asked and, while it builds, lets another run have the folder
  writeFileSync(path.join(temporary, 'docker'), `#!/bin/sh
echo "$1" >> '${calls}'
if [ "$1" = build ]; then
  for lab in '${temporary}'/atrium-lab-*; do rm -r "$lab"; mkdir "$lab"; echo another > "$lab/owner"; done
fi
`, { mode: 0o755 });
  const env = { ...process.env, TMPDIR: temporary, PATH: [temporary, '/usr/bin', '/bin'].join(path.delimiter) };
  await assert.rejects(run(process.execPath, [path.join(here, 'run.ts'), 'check'], { env, timeout: 30_000 }), /taken down/);
  const asked = readFileSync(calls, 'utf8').trim().split('\n');
  assert.deepEqual(asked.slice(asked.indexOf('build') + 1), []);
  const lab = readdirSync(temporary).find((name) => name.startsWith('atrium-lab-'))!;
  assert.equal(readFileSync(path.join(temporary, lab, 'owner'), 'utf8').trim(), 'another');
});

/** A temporary folder of its own, with a docker that does what `script` says. */
function withDocker(t: TestContext, script: string) {
  const temporary = mkdtempSync(path.join(os.tmpdir(), 'atrium-lab-test-'));
  t.after(() => rmSync(temporary, { recursive: true, force: true }));
  writeFileSync(path.join(temporary, 'docker'), `#!/bin/sh\n${script}\n`, { mode: 0o755 });
  const env = { ...process.env, TMPDIR: temporary, PATH: [temporary, '/usr/bin', '/bin'].join(path.delimiter) };
  return {
    temporary,
    env,
    lab: (command: string) => run(process.execPath, [path.join(here, 'run.ts'), command], { env, timeout: 30_000 }),
    labs: () => readdirSync(temporary).filter((name) => name.startsWith('atrium-lab-')),
  };
}

test('down when Docker stopped answering still takes down what is on this computer, and says what is left', { skip: process.platform === 'win32' }, async (t) => {
  // a first run fails at the build, to learn the name of the folder
  const bench = withDocker(t, 'if [ "$1" = build ]; then ls "$TMPDIR" > "$TMPDIR/named"; exit 1; fi');
  await assert.rejects(bench.lab('up'));
  const name = readFileSync(path.join(bench.temporary, 'named'), 'utf8').split('\n').find((line) => line.startsWith('atrium-lab-'))!;
  mkdirSync(path.join(bench.temporary, name));
  writeFileSync(path.join(bench.temporary, 'docker'), '#!/bin/sh\nexit 1\n');
  const { stdout } = await bench.lab('down');
  assert.match(stdout, /container/);
  assert.deepEqual(bench.labs(), []);
});

test('a cleaning that fails too does not hide why the lab did not come up', { skip: process.platform === 'win32' }, async (t) => {
  const bench = withDocker(t, 'case "$1" in build) exit 1 ;; rm) echo "daemon gone" >&2; exit 1 ;; esac');
  await assert.rejects(bench.lab('up'), /did not build/);
});

/**
 * `run.ts check` under a docker whose `build` and `run` take 3 s, stopped by `stop` once it is at `step`; then long
 * enough for what was left running to finish.
 */
async function interrupted(t: TestContext, step: 'build' | 'run', stop: (child: ChildProcess) => unknown) {
  const bench = withDocker(t, `case "$1" in
  build) touch "$TMPDIR/at-build"; sleep 3; touch "$TMPDIR/build-done" ;;
  run) touch "$TMPDIR/at-run"; sleep 3; touch "$TMPDIR/container" "$TMPDIR/run-done" ;;
  rm) rm -f "$TMPDIR/container" ;;
esac`);
  const made = (name: string) => existsSync(path.join(bench.temporary, name));
  // a process group of its own, as a terminal gives a command
  const child = spawn(process.execPath, [path.join(here, 'run.ts'), 'check'], { env: bench.env, detached: true, stdio: 'ignore' });
  const gone = once(child, 'exit', { signal: AbortSignal.timeout(20_000) });
  for (let waited = 0; !made(`at-${step}`) && waited < 100; waited++) await sleep(100);
  assert.ok(made(`at-${step}`), `the lab got to docker ${step}`);
  await stop(child);
  const [code] = await gone as [number | null];
  await sleep(3500);
  return { code, made, labs: bench.labs() };
}

test('stopped while the container starts, no container is left', { skip: process.platform === 'win32' }, async (t) => {
  const { code, made, labs } = await interrupted(t, 'run', (child) => child.kill('SIGTERM'));
  assert.equal(code, 130);
  assert.ok(!made('container'), 'the container is removed');
  assert.deepEqual(labs, []);
});

test('Ctrl+C, pressed twice, lets the starting container finish and removes it', { skip: process.platform === 'win32' }, async (t) => {
  const { code, made, labs } = await interrupted(t, 'run', async (child) => {
    process.kill(-child.pid!, 'SIGINT');
    await sleep(500);
    if (child.exitCode === null) process.kill(-child.pid!, 'SIGINT');
  });
  assert.equal(code, 130);
  assert.ok(made('run-done'), 'docker run was not cut short, so what it makes is known when it is removed');
  assert.ok(!made('container'));
  assert.deepEqual(labs, []);
});

test('stopped while the image builds, the build stops too', { skip: process.platform === 'win32' }, async (t) => {
  const { code, made, labs } = await interrupted(t, 'build', (child) => child.kill('SIGTERM'));
  assert.equal(code, 130);
  assert.ok(!made('build-done'), 'nothing goes on building');
  assert.deepEqual(labs, []);
});
