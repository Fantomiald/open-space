import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import type { AddressInfo } from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { after, before, beforeEach, describe, it } from 'node:test';
import { speechRate, speechType } from '../shared/dictation.ts';
import { dictationEnvironment } from './app-port.ts';
import { Dictation, type DictationOptions, ModelMissing } from './dictation.ts';
import { ModelProblem, ModelStore } from './dictation-model.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'dictation-'));
const CONTENT = Buffer.from('0123456789'.repeat(100));
const FILE = { name: 'encoder.onnx', size: CONTENT.length, sha256: createHash('sha256').update(CONTENT).digest('hex') };
let source = '';
let served = CONTENT;
let failures = 0;
let ranges: (string | undefined)[] = [];
let folders = 0;

const files = http.createServer((req, res) => {
  ranges.push(req.headers.range);
  if (failures > 0) { failures--; res.writeHead(500).end(); return; }
  const from = Number(/^bytes=(\d+)-$/.exec(req.headers.range ?? '')?.[1] ?? 0);
  res.writeHead(from ? 206 : 200).end(served.subarray(from));
});
const model = (file = FILE) => new ModelStore(path.join(base, `model-${folders++}`), [file], source, 1);
const install = (store: ModelStore, signal = new AbortController().signal) => store.install(() => {}, signal);
const until = async (done: () => boolean) => { for (let turn = 0; turn < 200 && !done(); turn++) await new Promise((resolve) => setTimeout(resolve, 5)); assert.ok(done()); };

before(async () => {
  await new Promise<void>((resolve) => { files.listen(0, '127.0.0.1', resolve); });
  source = `http://127.0.0.1:${(files.address() as AddressInfo).port}`;
});
beforeEach(() => { served = CONTENT; failures = 0; ranges = []; });
after(() => { files.close(); files.closeAllConnections(); rmSync(base, { recursive: true, force: true, maxRetries: 10 }); });

describe('the dictation model', () => {
  it('is downloaded once, and told as it comes', async () => {
    const store = model();
    const told: number[] = [];
    assert.equal(store.ready, false);
    await store.install((received) => told.push(received), new AbortController().signal);
    assert.equal(store.ready, true);
    assert.equal(told.at(-1), store.total);
    assert.deepEqual(readFileSync(path.join(store.folder, FILE.name)), CONTENT);
    await install(store);
    assert.equal(ranges.length, 1);
  });

  it('goes on from where it stopped', async () => {
    const store = model();
    await install(store);
    rmSync(path.join(store.folder, FILE.name));
    writeFileSync(path.join(store.folder, `${FILE.name}.part`), CONTENT.subarray(0, 400));
    await install(store);
    assert.equal(ranges.at(-1), 'bytes=400-');
    assert.equal(store.ready, true);
  });

  it('tries again after a passing failure, and says it is the network when it lasts', async () => {
    failures = 2;
    const store = model();
    await install(store);
    assert.equal(store.ready, true);
    failures = 3;
    await assert.rejects(install(model()), (error: unknown) => error instanceof ModelProblem && error.kind === 'network');
  });

  it('refuses a file that is not the expected one, and keeps none of it', async () => {
    for (const other of [Buffer.from('x'.repeat(CONTENT.length)), Buffer.concat([CONTENT, CONTENT])]) {
      served = other;
      const store = model();
      await assert.rejects(install(store), (error: unknown) => error instanceof ModelProblem && error.kind === 'damaged');
      assert.equal(store.ready, false);
      assert.equal(existsSync(path.join(store.folder, `${FILE.name}.part`)), false);
    }
  });
});

describe('dictation', () => {
  const setup = (options: Partial<DictationOptions> = {}) => {
    const state = { started: 0, stopped: 0, gone: () => {} };
    const host = { start: async (gone: () => void) => { state.started++; state.gone = gone; return `${source}/hear`; }, stop: () => { state.stopped++; } };
    const store = { ready: true, total: 10, install: async () => {} };
    return { state, store, dictation: new Dictation({ store, host, log: () => {}, ...options }) };
  };

  it('starts its process once, again after a crash, and stops it when nobody talks', async () => {
    served = Buffer.from('{"text":"bonjour"}');
    const { state, dictation } = setup({ idleMs: 40 });
    assert.equal(await dictation.hear(Buffer.from('ab'), 16_000), 'bonjour');
    await dictation.hear(Buffer.from('ab'), 16_000);
    assert.equal(state.started, 1);
    state.gone();
    await dictation.hear(Buffer.from('ab'), 16_000);
    assert.equal(state.started, 2);
    await until(() => state.stopped === 1);
    dictation.stop();
  });

  it('hears nothing without its model, and says how its installation goes', async () => {
    let fail = (_error: Error) => {};
    const store = { ready: false, total: 10, install: (progress: (received: number) => void) => { progress(4); return new Promise<void>((_resolve, reject) => { fail = reject; }); } };
    const { state, dictation } = setup({ store });
    await assert.rejects(dictation.hear(Buffer.from('ab'), 16_000), ModelMissing);
    dictation.warm();
    assert.equal(state.started, 0);
    dictation.install();
    assert.deepEqual(dictation.status(true), { state: 'installing', total: 10, canInstall: true, received: 4 });
    fail(new ModelProblem('disk', 'full'));
    await until(() => dictation.status(true).state === 'missing');
    assert.deepEqual(dictation.status(false), { state: 'missing', total: 10, canInstall: false, problem: 'disk' });
  });

  it('gives its process none of the user’s keys', () => {
    assert.deepEqual(dictationEnvironment({ PATH: '/bin', GH_TOKEN: 'x', NODE_OPTIONS: '--import x' }, '/model'), { PATH: '/bin', DICTATION_MODEL: '/model' });
  });

  it('reads the rate of a recording, and nothing else', () => {
    assert.equal(speechRate(speechType(48_000)), 48_000);
    for (const other of [undefined, 'audio/webm', 'audio/l16', 'audio/l16;rate=1', 'audio/l16;rate=999999']) assert.equal(speechRate(other), null);
  });
});
