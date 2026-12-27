import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const SCRIPT = fileURLToPath(new URL('speech-engines.mjs', import.meta.url));
const NO_NETWORK = 'globalThis.fetch = () => { throw new Error("no network here"); }';

/** Runs the script for `system` with `target` as cargo's folder, and `fetch` replaced by `network`. */
function run(t: import('node:test').TestContext, system: string, network = NO_NETWORK, before?: (target: string) => void) {
  const target = mkdtempSync(path.join(os.tmpdir(), 'snowkite-speech-test-'));
  t.after(() => rmSync(target, { recursive: true, force: true }));
  before?.(target);
  const result = spawnSync(process.execPath, ['--import', `data:text/javascript,${encodeURIComponent(network)}`, SCRIPT, system], {
    encoding: 'utf8', env: { ...process.env, CARGO_TARGET_DIR: target },
  });
  const speech = path.join(target, 'speech');
  return { ...result, target, left: existsSync(speech) ? readdirSync(speech) : [] };
}

test('libraries already there are given without the network, under the name each system has', (t) => {
  for (const [system, name] of [
    ['darwin-arm64', 'osx-arm64-shared-lib'], ['darwin-x64', 'osx-x64-shared-lib'],
    ['linux-arm64', 'linux-aarch64-shared-cpu-lib'], ['linux-x64', 'linux-x64-shared-lib'],
    ['win32-arm64', 'win-arm64-shared-MT-Release-lib'], ['win32-x64', 'win-x64-shared-MT-Release-lib'],
  ]) {
    const folder = (target: string) => path.join(target, 'speech', `sherpa-onnx-v2.0.4-${name}`, 'lib');
    const result = run(t, system!, NO_NETWORK, (target) => mkdirSync(folder(target), { recursive: true }));
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout, `${folder(result.target)}\n`, system);
  }
});

test('an archive with another fingerprint is refused, and nothing of it is left', (t) => {
  const result = run(t, 'linux-x64', 'globalThis.fetch = async () => new Response("not the archive")');
  assert.equal(result.status, 1);
  assert.equal(result.stdout, '');
  assert.match(result.stderr, /sherpa-onnx-v2\.0\.4-linux-x64-shared-lib\.tar\.bz2 is not the expected archive/);
  assert.deepEqual(result.left, []);
});

test('an archive that cannot be had says from where', (t) => {
  const result = run(t, 'darwin-arm64', 'globalThis.fetch = async () => new Response("", { status: 404 })');
  assert.equal(result.status, 1);
  assert.match(result.stderr, /https:\/\/github\.com\/k2-fsa\/sherpa-onnx\/releases\/download\/v2\.0\.4\/sherpa-onnx-v2\.0\.4-osx-arm64-shared-lib\.tar\.bz2: 404/);
  assert.deepEqual(result.left, []);
});

test('a system there is no library for is refused', (t) => {
  const result = run(t, 'sunos-x64');
  assert.equal(result.status, 1);
  assert.match(result.stderr, /sunos-x64/);
});

const noticesIn = (target: string) => path.join(target, 'speech', 'onnxruntime-1.28.2.ThirdPartyNotices.txt');

test('the third party notices of ONNX Runtime already there are given without the network', (t) => {
  const result = run(t, 'notices', NO_NETWORK, (target) => {
    mkdirSync(path.dirname(noticesIn(target)), { recursive: true });
    writeFileSync(noticesIn(target), 'notices');
  });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout, `${noticesIn(result.target)}\n`);
});

test('notices with another fingerprint are refused, and nothing of them is left', (t) => {
  const result = run(t, 'notices', 'globalThis.fetch = async () => new Response("not the notices")');
  assert.equal(result.status, 1);
  assert.match(result.stderr, /microsoft\/onnxruntime\/v1\.28\.2\/ThirdPartyNotices\.txt is not the expected file/);
  assert.deepEqual(result.left, []);
});
