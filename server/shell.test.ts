import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { setTimeout as delay } from 'node:timers/promises';
import { createShellRunner } from './shell.ts';

describe('shell runner', () => {
  const run = createShellRunner({ ...process.env, SHELL: '/bin/sh' });

  it('runs a command in the folder and keeps what it wrote', async () => {
    const result = await run(process.platform === 'win32' ? '(echo out)&(echo err)>&2&exit /b 3' : 'echo out; echo err >&2; exit 3', tmpdir());
    assert.deepEqual([result.code, result.stdout, result.stderr, result.stopped], [3, 'out', 'err', false]);
  });

  it('stops the command and what it started when asked', async () => {
    const stop = new AbortController();
    const running = run(process.platform === 'win32' ? '(echo started)&ping -n 31 127.0.0.1 >nul' : 'echo started; sleep 30 & wait', tmpdir(), stop.signal);
    setTimeout(() => stop.abort(), 200);
    const result = await running;
    assert.equal(result.stopped, true);
    assert.equal(result.timedOut, false);
    assert.equal(result.stdout, 'started');
    assert.ok(result.ms < 5000);
  });

  it('runs a quoted executable path and keeps quoted arguments intact', async () => {
    const result = await run(`"${process.execPath}" -e "process.stdout.write('spaces & symbols')"`, tmpdir());
    assert.equal(result.code, 0, result.stderr);
    assert.equal(result.stdout, 'spaces & symbols');
  });

  it('kills a command that ignores being asked to stop', { skip: process.platform === 'win32' }, async () => {
    const stop = new AbortController();
    const running = run("trap '' TERM; sleep 30", tmpdir(), stop.signal);
    setTimeout(() => stop.abort(), 200);
    const result = await running;
    assert.equal(result.stopped, true);
    assert.ok(result.ms < 8000);
  });
});

const windows = process.platform === 'win32';

/** False once the process is gone. One that just ended stays a moment until it is reaped: it has a little time. */
async function stillAlive(pid: number) {
  for (let tries = 0; tries < 100; tries += 1) {
    try { process.kill(pid, 0); } catch { return false; }
    await delay(20);
  }
  return true;
}

describe('shell runner for a script', () => {
  const run = createShellRunner({ ...process.env, SHELL: '/bin/sh' });
  const folder = mkdtempSync(path.join(tmpdir(), 'shell-test-'));
  after(() => rmSync(folder, { recursive: true, force: true }));

  /** A command that runs `code` with node, the same under sh and cmd. */
  const node = (name: string, code: string) => {
    const file = path.join(folder, `${name}.cjs`);
    writeFileSync(file, code);
    return `"${process.execPath}" "${file}"`;
  };

  it('writes the input on stdin as it is', async () => {
    const input = '$(touch x)"; exit 9';
    const result = await run(node('cat', 'process.stdin.pipe(process.stdout)'), folder, undefined, { input });
    assert.deepEqual([result.code, result.stdout], [0, input]);
    assert.equal(existsSync(path.join(folder, 'x')), false);
  });

  it('ends normally when the command never reads a large input', async () => {
    const result = await run(windows ? 'exit /b 0' : 'exit 0', folder, undefined, { input: 'x'.repeat(4_000_000) });
    assert.equal(result.code, 0, result.stderr);
  });

  it('adds the variables given to the environment', async () => {
    const result = await run(node('env', 'process.stdout.write(process.env.GIVEN + " " + !!process.env.PATH)'), folder, undefined, { env: { GIVEN: 'value' } });
    assert.equal(result.stdout, 'value true');
  });

  it('keeps both streams in the order they came', async () => {
    const code = "const say = (stream, text, at) => setTimeout(() => process[stream].write(text), at); say('stdout', 'a', 0); say('stderr', 'b', 150); say('stdout', 'c', 300);";
    const result = await run(node('order', code), folder);
    assert.deepEqual([result.output, result.stdout, result.stderr], ['abc', 'ac', 'b']);
  });

  it('keeps the end of a long output', async () => {
    const result = await run(node('long', "process.stdout.write('x'.repeat(100000) + 'end')"), folder);
    assert.equal(result.output.length, 30_001);
    assert.ok(result.output.startsWith('…') && result.output.endsWith('end'));
  });

  it('stops after the time it is given, with what it started', { skip: windows }, async () => {
    const result = await run('sleep 30 & echo $!; wait', folder, undefined, { timeoutMs: 300 });
    assert.deepEqual([result.timedOut, result.stopped], [true, true]);
    assert.ok(result.ms < 5000);
    assert.equal(await stillAlive(Number(result.stdout)), false);
  });

  it('kills what it started and that ignores being asked to stop, its output elsewhere', { skip: windows }, async () => {
    const stop = new AbortController();
    const running = run("(trap '' TERM; exec sleep 30) >/dev/null 2>&1 & echo $!; wait", folder, stop.signal, {});
    await delay(300);
    stop.abort();
    const result = await running;
    assert.equal(await stillAlive(Number(result.stdout)), false);
  });

  it('says stopped, not out of time, when the time runs out after it was told to stop', { skip: windows }, async () => {
    const stop = new AbortController();
    const running = run("trap '' TERM; sleep 30", folder, stop.signal, { timeoutMs: 600 });
    await delay(200);
    stop.abort();
    const result = await running;
    assert.deepEqual([result.stopped, result.timedOut], [true, false]);
  });

  it('ends even when a process that left its group still holds the output', { skip: windows }, async () => {
    const leaver = "const child = require('child_process').spawn(process.execPath, ['-e', 'setTimeout(() => {}, 20000)'], { detached: true, stdio: 'inherit' }); child.unref(); process.stdout.write(String(child.pid));";
    const result = await run(node('leaver', leaver), folder, undefined, { timeoutMs: 500 });
    const pid = Number(result.stdout);
    try { if (pid) process.kill(pid, 'SIGKILL'); } catch { /* already gone */ }
    assert.equal(result.timedOut, true);
    assert.ok(result.ms < 8000, `took ${result.ms} ms`);
  });
});
