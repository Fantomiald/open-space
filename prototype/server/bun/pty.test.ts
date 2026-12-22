import { describe, expect, it } from 'bun:test';
import { spawn } from './pty.ts';

const options = { name: 'xterm-256color', cols: 90, rows: 20, cwd: '/', env: { PATH: '/usr/bin:/bin', PS1: '$ ' } };

/** Runs a shell and gives what it wrote and its exit code. */
function run(script: string) {
  const pty = spawn('/bin/sh', ['-c', script], options);
  let out = '';
  pty.onData((data) => { out += data; });
  return new Promise<{ out: string; code: number }>((resolve) => pty.onExit(({ exitCode }) => resolve({ out, code: exitCode })));
}

describe('the pseudo-terminal of Bun, in the shape of node-pty', () => {
  it('is a terminal of the asked size, and gives the exit code', async () => {
    const { out, code } = await run('tty; stty size; echo "$TERM é€"; exit 3');
    expect(out).toContain('/dev/');
    expect(out).toContain('20 90');
    expect(out).toContain('xterm-256color é€');
    expect(code).toBe(3);
  });

  it('takes what is typed, a long paste included', async () => {
    // typed once the shell has left line mode, which would cut a long line
    const pty = spawn('/bin/sh', ['-c', 'stty -icanon -echo; echo ready; head -c 200000 | wc -c'], options);
    let out = '';
    pty.onData((data) => {
      if (!out.includes('ready') && data.includes('ready')) pty.write('x'.repeat(200_000));
      out += data;
    });
    await new Promise((resolve) => pty.onExit(resolve));
    expect(out).toContain('200000');
  });

  it('takes a new size', async () => {
    const pty = spawn('/bin/sh', ['-c', 'read line; stty size'], options);
    let out = '';
    pty.onData((data) => { out += data; });
    const done = new Promise((resolve) => pty.onExit(resolve));
    pty.resize(120, 40);
    pty.write('\n');
    await done;
    expect(out).toContain('40 120');
  });

  it('ends the shell when killed, and Ctrl+C reaches what runs in it', async () => {
    const pty = spawn('/bin/sh', ['-i'], options);
    let out = '';
    pty.onData((data) => { out += data; });
    const done = new Promise((resolve) => pty.onExit(resolve));
    pty.write('sleep 30\n');
    await Bun.sleep(300);
    pty.write('\x03');
    pty.write('echo back-$((6*7))\n');
    await Bun.sleep(300);
    expect(out).toContain('back-42');
    pty.kill();
    await done;
    expect(() => process.kill(pty.pid, 0)).toThrow();
  });
});
