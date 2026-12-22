import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { MASK } from '../shared/redact.ts';
import { conditionOf, MAX_SCRIPT_OUTPUT } from '../shared/scripts.ts';
import type { SecretEntry } from '../shared/secrets.ts';
import { resolveAllowedDirectory } from './paths.ts';
import { createScripts, ScriptRefused, type ScriptOwner, type ScriptRequest } from './scripts.ts';
import { createShellRunner } from './shell.ts';

const windows = process.platform === 'win32';
const TOKEN = 'tk_Test-0123456789abcdefghijklmnopqrstuv';

const base = realpathSync(mkdtempSync(path.join(tmpdir(), 'scripts-test-')));
const root = path.join(base, 'root');
const work = path.join(root, 'work');
const outside = path.join(base, 'outside');
for (const folder of [work, outside]) mkdirSync(folder, { recursive: true });
after(() => rmSync(base, { recursive: true, force: true }));

/** A command that runs `code` with node, the same under sh and cmd. */
function node(name: string, code: string) {
  const file = path.join(base, `${name}.cjs`);
  writeFileSync(file, code);
  return `"${process.execPath}" "${file}"`;
}

/** False once the process is gone. One that just ended stays a moment until it is reaped: it has a little time. */
async function stillAlive(pid: number) {
  for (let tries = 0; tries < 100; tries += 1) {
    try { process.kill(pid, 0); } catch { return false; }
    await delay(20);
  }
  return true;
}

function setUp(saved: SecretEntry[] = [{ name: 'TOKEN', value: TOKEN }, { name: 'OTHER', value: 'other-value' }]) {
  const asked: { owner: ScriptOwner; names: readonly string[]; cwd: string }[] = [];
  const scripts = createScripts({
    runShell: createShellRunner({ PATH: process.env.PATH, SHELL: '/bin/sh', ComSpec: process.env.ComSpec, SystemRoot: process.env.SystemRoot }),
    allowedFolder: (cwd) => resolveAllowedDirectory(cwd, [root]),
    keysOf: (owner, names, cwd) => {
      asked.push({ owner, names, cwd });
      return saved;
    },
  });
  const run = (command: string, request: Partial<ScriptRequest> = {}) => scripts.run({ command, cwd: work, minutes: 1, keys: [], owner: { kind: 'run', id: 'r1' }, ...request });
  return { scripts, run, asked };
}

const refused = (reason: string, key?: string) => (error: unknown) => error instanceof ScriptRefused && error.reason === reason && error.key === key && !error.message.includes(TOKEN);

describe('scripts', () => {
  const { run } = setUp();

  it('gives the input on stdin as it is, never in the command', { skip: windows }, async () => {
    const input = '$(touch x)"; exit 9';
    const result = await run('cat', { input });
    assert.deepEqual([result.code, result.stdout, result.output], [0, input, input]);
    assert.equal(existsSync(path.join(work, 'x')), false);
  });

  it('ends the input at once when there is none', async () => {
    const result = await run(node('empty', "let read = ''; process.stdin.on('data', (chunk) => { read += chunk; }).on('end', () => process.stdout.write(JSON.stringify([read])));"));
    assert.deepEqual([result.code, result.stdout], [0, '[""]']);
  });

  it('tells nothing to do from an error by the exit code', async () => {
    const verdicts = [];
    for (const code of [0, 118, 1, 77, 127]) verdicts.push(conditionOf(await run(windows ? `exit /b ${code}` : `exit ${code}`)));
    assert.deepEqual(verdicts, ['go', 'nothing', 'error', 'error', 'error']);
  });

  it('is an error out of time, with no code even from a script that then exits 0', { skip: windows }, async () => {
    const result = await run("trap 'exit 0' TERM; sleep 30 & wait", { minutes: 0.005 });
    assert.deepEqual([result.code, result.timedOut, result.stopped, conditionOf(result)], [null, true, undefined, 'error']);
    assert.ok(result.ms < 5000);
  });

  it('stops when its signal says so, with what it started', { skip: windows }, async () => {
    const stop = new AbortController();
    const running = run('sleep 30 & echo $!; wait', { signal: stop.signal });
    await delay(300);
    stop.abort();
    const result = await running;
    assert.deepEqual([result.code, result.stopped, result.timedOut, conditionOf(result)], [null, true, undefined, 'error']);
    assert.equal(await stillAlive(Number(result.stdout)), false);
  });

  it('kills the background process of a script out of time', { skip: windows }, async () => {
    const result = await run('sleep 30 & echo $!; wait', { minutes: 0.005 });
    assert.equal(result.timedOut, true);
    assert.equal(await stillAlive(Number(result.stdout)), false);
  });

  it('starts nothing when stopped before it began', async () => {
    const result = await run('echo ran > marker-early', { signal: AbortSignal.abort() });
    assert.deepEqual([result.code, result.stopped, result.output], [null, true, '']);
    assert.equal(existsSync(path.join(work, 'marker-early')), false);
  });

  it('starts nothing in a folder out of the roots, checked again at each run', async () => {
    const marker = 'echo ran > marker';
    await assert.rejects(run(marker, { cwd: outside }), refused('folder'));
    await assert.rejects(run(marker, { cwd: path.join(root, 'missing') }), refused('folder'));
    const linked = path.join(root, 'linked');
    mkdirSync(linked);
    assert.equal((await run(windows ? 'exit /b 0' : 'exit 0', { cwd: linked })).code, 0);
    rmSync(linked, { recursive: true });
    symlinkSync(outside, linked, 'junction');
    await assert.rejects(run(marker, { cwd: linked }), refused('folder'));
    assert.equal(existsSync(path.join(outside, 'marker')), false);
  });

  it('starts nothing when a key is missing, and names it', async () => {
    for (const saved of [[], [{ name: 'TOKEN', value: '' }], [{ name: 'TOKEN', value: `${TOKEN}\0` }]]) {
      await assert.rejects(setUp(saved).run('echo ran > marker-key', { keys: ['TOKEN'] }), refused('key', 'TOKEN'));
    }
    assert.equal(existsSync(path.join(work, 'marker-key')), false);
  });

  it('gives the keys it asks for, and those only, in the environment', async () => {
    const { run: runWithKeys, asked } = setUp();
    const result = await runWithKeys(node('keys', 'process.stdout.write(process.env.TOKEN?.length + " " + process.env.OTHER)'), { keys: ['TOKEN'], owner: { kind: 'trigger', id: 't1' } });
    assert.equal(result.stdout, `${TOKEN.length} undefined`);
    assert.deepEqual(asked, [{ owner: { kind: 'trigger', id: 't1' }, names: ['TOKEN'], cwd: work }]);
  });

  it('masks a key the script writes, in both streams and however it is written', async () => {
    const code = 'const key = process.env.TOKEN; process.stdout.write(["out", key, Buffer.from(key).toString("base64url")].join(" ") + "\\n"); setTimeout(() => process.stderr.write("err " + key), 100);';
    const result = await run(node('echo', code), { keys: ['TOKEN'] });
    assert.equal(result.stdout, `out ${MASK} ${MASK}`);
    assert.equal(result.output, `out ${MASK} ${MASK}\nerr ${MASK}`);
  });

  it('takes the colours out before it looks for keys', async () => {
    const code = 'const key = process.env.TOKEN; process.stdout.write("\\u001b[32m" + key.slice(0, 9) + "\\u001b[1m" + key.slice(9) + "\\u001b[0m done");';
    const result = await run(node('colour', code), { keys: ['TOKEN'] });
    assert.equal(result.output, `${MASK} done`);
  });

  it('keeps the last characters of a long output', async () => {
    const result = await run(node('long', "process.stdout.write('x'.repeat(100000) + 'end')"));
    assert.equal(result.output.length, MAX_SCRIPT_OUTPUT);
    assert.equal(result.stdout.length, MAX_SCRIPT_OUTPUT);
    assert.ok(result.output.endsWith('xend'));
  });

  it('leaves nothing of a key cut in two by the limit on what is kept', async () => {
    // only keys: once masked, what is kept is shorter than the last characters asked for, the cut start included
    // the odd character puts the limit in the middle of a key
    const result = await run(node('flood', "process.stdout.write(process.env.TOKEN.repeat(2000) + '!')"), { keys: ['TOKEN'] });
    assert.match(result.output, /^•+!$/);
    assert.match(result.stdout, /^•+!$/);
  });

  it('stops every running script, and starts none after', async () => {
    const { scripts, run: runOne } = setUp();
    const wait = node('wait', 'setTimeout(() => {}, 30000)');
    const running = [runOne(wait), runOne(wait, { signal: new AbortController().signal })];
    await delay(300);
    let ended = 0;
    for (const each of running) each.then(() => { ended += 1; });
    await scripts.stopAll();
    assert.equal(ended, 2);
    assert.deepEqual((await Promise.all(running)).map((result) => result.stopped), [true, true]);
    assert.equal((await runOne('echo ran > marker-late')).stopped, true);
    assert.equal(existsSync(path.join(work, 'marker-late')), false);
  });
});
