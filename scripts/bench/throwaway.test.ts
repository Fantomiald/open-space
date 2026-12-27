import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { assertUnderTemporary } from './throwaway.ts';

const home = path.resolve('/home/someone'), tmp = path.resolve('/var/tmp');

test('a folder inside the temporary folder is accepted', () => {
  assert.doesNotThrow(() => assertUnderTemporary(path.join(tmp, 'snowkite-bench-x', 'office'), tmp, home));
});

test('anything else is refused', () => {
  for (const folder of [path.join(home, '.open-space'), tmp, `${tmp}-other/office`, path.join(tmp, '..', 'office'), 'office']) {
    assert.throws(() => assertUnderTemporary(folder, tmp, home), /temporary/, folder);
  }
});

test('a temporary folder that holds the home folder is refused', () => {
  for (const temporary of [home, path.dirname(home), path.parse(home).root, '.']) {
    assert.throws(() => assertUnderTemporary(path.join(temporary, 'snowkite-bench-x'), temporary, home), /temporary/, temporary);
  }
});

const alive = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } };

/** A killed process takes a few milliseconds to go, more on a loaded machine: true if it is still there after 5 s. */
async function stays(pid: number) {
  for (let i = 0; i < 500 && alive(pid); i++) await sleep(10);
  return alive(pid);
}

/** A script that makes a throwaway folder, starts a child that never ends in it, says where, then does `then`. */
function startHolder(then: string, errors: 'inherit' | 'ignore' = 'inherit') {
  const source = `
    import { throwaway } from ${JSON.stringify(new URL('throwaway.ts', import.meta.url).href)};
    const here = throwaway();
    const sleeper = here.run(process.execPath, ['-e', 'setInterval(() => {}, 1000)']);
    console.log(JSON.stringify({ root: here.root, pid: sleeper.pid }));
    ${then}
  `;
  return spawn(process.execPath, ['--input-type=module', '-e', source], { stdio: ['ignore', 'pipe', errors] });
}

async function left(then: string, act: (holder: ReturnType<typeof startHolder>) => void, errors?: 'ignore') {
  const holder = startHolder(then, errors);
  const [line] = await once(readline.createInterface({ input: holder.stdout! }), 'line') as [string];
  const { root, pid } = JSON.parse(line) as { root: string; pid: number };
  assert.ok(root.startsWith(os.tmpdir()));
  const ended = once(holder, 'exit');
  act(holder);
  await ended;
  return { folder: existsSync(root), child: await stays(pid) };
}

const nothing = { folder: false, child: false };

test('nothing is left after a normal end', async () => {
  assert.deepEqual(await left('await here.remove();', () => {}), nothing);
});

test('nothing is left after an error', async () => {
  assert.deepEqual(await left(`setTimeout(() => { throw new Error('boom, on purpose'); }, 100);`, () => {}, 'ignore'), nothing);
});

test('nothing is left after Ctrl+C', { skip: process.platform === 'win32' }, async () => {
  assert.deepEqual(await left('setInterval(() => {}, 1000);', (holder) => holder.kill('SIGINT')), nothing);
});
