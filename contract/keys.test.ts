import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync } from 'node:fs';
import path from 'node:path';
import { test, type TestContext } from 'node:test';
import { type Server, start, until } from './harness.ts';
import { SPY, keysOf, session } from './requests.ts';

const LIMIT = { timeout: 120_000, skip: process.platform === 'win32' };
const VALUE = 'made-up-value-4242';

async function office(t: TestContext) {
  const server = await start(t, { env: { CLAUDE_BIN: SPY } });
  const page = await server.connect();
  const id = await session(server, page);
  const { secrets } = await keysOf(server);
  const from = page.send({ t: 'secrets', sessionId: id, entries: [{ name: 'API_KEY', value: VALUE }, { name: 'SIGNING_KEY', value: `first line of it\nsecond line of it` }] });
  await page.wait('session', { session: { secrets: ['API_KEY', 'SIGNING_KEY'] } }, from);
  return { server, address: `http://127.0.0.1:${server.port}${secrets}` };
}

function osSecret({ server, address }: { server: Server; address: string }, args: string[], input?: string) {
  const temporary = path.join(server.work, 'temporary');
  mkdirSync(temporary, { recursive: true });
  const child = spawn(path.join(server.office, 'bin', 'os-secret'), args, {
    cwd: server.work,
    env: { PATH: process.env.PATH, TMPDIR: temporary, OPEN_SPACE_SECRETS: address, OWN: 'from the session' },
    stdio: [input === undefined ? 'ignore' : 'pipe', 'pipe', 'pipe'],
  });
  let [out, err] = ['', ''];
  child.stdout?.on('data', (data) => (out += data));
  child.stderr?.on('data', (data) => (err += data));
  if (input !== undefined) child.stdin?.end(input);
  const ended = new Promise<{ code: number | null; out: string; err: string }>((done) => child.on('close', (code) => done({ code, out, err })));
  return { child, ended, temporary, printed: () => out };
}

test('a key is used without the session ever being given it', LIMIT, async (t) => {
  const world = await office(t);
  const run = (args: string[], input?: string) => osSecret(world, args, input).ended;
  const { server, address } = world;

  for (const action of ['value', 'values', 'run']) {
    const answer = await fetch(`${address}/${action}`, { method: 'POST', body: new URLSearchParams({ name: 'API_KEY' }) });
    assert.equal(answer.status, 404, action);
    assert.ok(!(await answer.text()).includes(VALUE), action);
  }

  const used = await run(['run', 'API_KEY', '--', 'sh', '-c', 'echo "key=$API_KEY $OWN"; echo "$API_KEY" >&2; [ -z "$(cat)" ] && pwd -P; exit 3']);
  assert.deepEqual([used.code, used.err], [3, '']);
  assert.match(used.out, /^key=\[secret\] from the session\n\[secret\]\n\/.*\n$/);
  assert.equal(path.basename(used.out.trim().split('\n')[2]), path.basename(server.work));

  assert.deepEqual(await run(['run', 'API_KEY', '--', 'sh', '-c', 'cat; echo " $#"', 'sh', 'two words', '*'], 'typed in'), { code: 0, out: 'typed in 2\n', err: '' });

  const long = await run(['run', 'API_KEY', '--', 'sh', '-c', 'i=0; while [ $i -lt 20000 ]; do echo "line $i $API_KEY"; i=$((i+1)); done']);
  assert.equal(long.out, Array.from({ length: 20_000 }, (_, i) => `line ${i} [secret]\n`).join(''));

  const missing = await run(['run', 'NOPE', '--', 'true']);
  assert.deepEqual([missing.code, missing.out], [1, '']);
  assert.match(missing.err, /No key named NOPE/);
  assert.equal((await run(['run', 'API_KEY', 'true', 'more'])).code, 2);
  assert.equal((await run(['run', 'API_KEY', '--', 'no-such-command'])).code, 127);
  assert.equal((await run(['list'])).out, 'API_KEY\nSIGNING_KEY\n');
});

test('a key handed as a file goes with its command, even one that is stopped', LIMIT, async (t) => {
  const world = await office(t);
  const script = 'ls -l "$SIGNING_KEY_FILE" | cut -c1-10; cat "$SIGNING_KEY_FILE"; exit 4';
  const done = osSecret(world, ['file', 'SIGNING_KEY', '--', 'sh', '-c', script]);
  assert.deepEqual(await done.ended, { code: 4, out: '-rw-------\n[secret]\n[secret]\n', err: '' });
  assert.deepEqual(readdirSync(done.temporary), []);

  for (const [signal, code] of [['SIGTERM', 143], ['SIGINT', 130], ['SIGKILL', null]] as const) {
    const pid = path.join(world.server.work, `pid-${signal}`);
    const stopped = osSecret(world, ['file', 'SIGNING_KEY', '--', 'sh', '-c', `sleep 60 & echo $! > ${pid}; echo ready; wait`]);
    await until('the command to start', 20, () => stopped.printed().includes('ready') && existsSync(pid));
    assert.equal(readdirSync(stopped.temporary).length, 1);
    stopped.child.kill(signal);
    assert.equal((await stopped.ended).code, code, signal);
    const sleeping = Number(readFileSync(pid, 'utf8'));
    await until(`what ${signal} left to end`, 20, () => {
      try {
        process.kill(sleeping, 0);
        return false;
      } catch {
        return readdirSync(stopped.temporary).length === 0;
      }
    });
  }
});
