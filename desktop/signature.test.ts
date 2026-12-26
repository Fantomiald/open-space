// The real codesign, on a made up app of two tiny programs signed ad hoc.
import { test, type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { sealedProgram, type Codesign } from './signature.ts';

const mac = { skip: process.platform !== 'darwin' };

const sign = (file: string) => execFileSync('/usr/bin/codesign', ['--force', '--sign', '-', '--options', 'runtime', file], { stdio: 'pipe' });

/** A program that waits, one for each `name`: the names make them differ. */
function compile(folder: string, name: string): string {
  const source = path.join(folder, `${name}.c`);
  const out = path.join(folder, name);
  writeFileSync(source, `#include <unistd.h>\nconst char *name = "${name}";\nint main(void) { for (;;) pause(); }\n`);
  execFileSync('/usr/bin/cc', ['-o', out, source]);
  sign(out);
  return out;
}

function madeUpApp(t: TestContext) {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'signed-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const bundle = path.join(folder, 'Acme.app');
  const program = path.join(bundle, 'Contents/Resources/atrium-server');
  mkdirSync(path.join(bundle, 'Contents/MacOS'), { recursive: true });
  mkdirSync(path.dirname(program), { recursive: true });
  writeFileSync(path.join(bundle, 'Contents/Info.plist'), '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>Acme</string><key>CFBundleIdentifier</key><string>com.example.acme</string></dict></plist>');
  const genuine = compile(folder, 'genuine');
  const other = compile(folder, 'other');
  copyFileSync(genuine, program);
  copyFileSync(genuine, path.join(bundle, 'Contents/MacOS/Acme'));
  /** a new file, as a replacement makes one: writing over a signed program leaves the kernel's old view of it */
  const put = (from: string) => { rmSync(program, { force: true }); copyFileSync(from, program); };
  const run = () => {
    const child = spawn(program, [], { stdio: 'ignore' });
    t.after(() => { child.kill('SIGKILL'); });
    return child.pid as number;
  };
  return { bundle, program, genuine, other, put, run, seal: () => sign(bundle) };
}

test('the program the app was signed with is given keys', mac, async (t) => {
  const app = madeUpApp(t);
  app.seal();
  assert.equal(await sealedProgram(app.bundle, app.program, app.run()), true);
});

test('a program put in its place is not', mac, async (t) => {
  const app = madeUpApp(t);
  app.seal();
  app.put(app.other);
  assert.equal(await sealedProgram(app.bundle, app.program, app.run()), false);
});

test('nor is one that was run and then replaced by the right file again', mac, async (t) => {
  const app = madeUpApp(t);
  app.seal();
  app.put(app.other);
  const pid = app.run();
  await new Promise((resolve) => setTimeout(resolve, 100));
  app.put(app.genuine);
  assert.equal(await sealedProgram(app.bundle, app.program, pid), false);
});

test('nor is the right one once another file has taken its place on disk', mac, async (t) => {
  const app = madeUpApp(t);
  app.seal();
  const pid = app.run();
  await new Promise((resolve) => setTimeout(resolve, 100));
  app.put(app.other);
  assert.equal(await sealedProgram(app.bundle, app.program, pid), false);
});

test('an app that was never signed gives no key', mac, async (t) => {
  const app = madeUpApp(t);
  assert.equal(await sealedProgram(app.bundle, app.program, app.run()), false);
});

test('no program running, no key', mac, async (t) => {
  const app = madeUpApp(t);
  app.seal();
  assert.equal(await sealedProgram(app.bundle, app.program, undefined), false);
});

test('an app signed by a team asks the running program to be signed by the same one', async () => {
  const asked: string[][] = [];
  const codesign: Codesign = async (args) => {
    asked.push(args);
    const of = args.at(-1);
    return { ok: !args.some((arg) => arg.startsWith('-R=')), said: of === '/Acme.app' ? 'TeamIdentifier=ABCDE12345\n' : 'CDHash=00ff\n' };
  };
  assert.equal(await sealedProgram('/Acme.app', '/Acme.app/p', 42, codesign), false);
  assert.deepEqual(asked.find((args) => args.some((arg) => arg.startsWith('-R='))),
    ['--verify', '-R=anchor apple generic and certificate leaf[subject.OU] = "ABCDE12345"', '42']);
});
