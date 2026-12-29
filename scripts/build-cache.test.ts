import { beforeEach, test, type TestContext } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { type Place, prepareBuild, shareLibraries } from './build-cache.ts';

const mac = { skip: process.platform !== 'darwin' };
const LIBRARY = 'server/target/debug/build/tokio/0a1b/out/libtokio.rlib';
const OWN = 'server/target/debug/build/snowkite-server/2c3d/out/server';

/** what the project's other crates leave in cargo's folder */
const OWN_CRATES = ['common', 'coding', 'drivers', 'flows'].map((name) => `server/target/debug/build/${name}/4e5f/out/lib${name}.rlib`);

beforeEach(() => {
  delete process.env.CI;
  delete process.env.CARGO_TARGET_DIR;
});

function world(t: TestContext) {
  const top = mkdtempSync(path.join(os.tmpdir(), 'build-cache-'));
  t.after(() => rmSync(top, { recursive: true, force: true }));
  const cargo = path.join(top, 'cargo');
  writeFileSync(cargo, '#!/bin/sh\necho "cargo 1.101.0"\n');
  chmodSync(cargo, 0o755);
  process.env.CARGO = cargo;
  t.after(() => { delete process.env.CARGO; });
  const cache = path.join(top, 'cache');
  const copy = (name: string, lock = 'one'): Place => {
    const root = path.join(top, name);
    mkdirSync(path.join(root, 'server'), { recursive: true });
    writeFileSync(path.join(root, 'server/Cargo.lock'), lock);
    writeFileSync(path.join(root, 'server/Cargo.toml'), '[workspace]');
    return { root, cache, limitKilobytes: 1024 };
  };
  return { cache, copy };
}

function write(place: Place, file: string, content: string | Buffer = 'built') {
  mkdirSync(path.dirname(path.join(place.root, file)), { recursive: true });
  writeFileSync(path.join(place.root, file), content);
}

const has = (place: Place, file: string) => existsSync(path.join(place.root, file));

function built(place: Place): Place {
  write(place, LIBRARY);
  write(place, OWN);
  for (const file of OWN_CRATES) write(place, file);
  write(place, 'server/target/debug/incremental/snowkite_server/work');
  return place;
}

test('a new copy starts from the libraries of another, never from its own code', mac, (t) => {
  const { copy } = world(t);
  shareLibraries('server', built(copy('first')));
  const second = copy('second');
  prepareBuild('server', second);
  assert.ok(has(second, LIBRARY));
  assert.ok(!has(second, OWN) && !has(second, 'server/target/debug/incremental'));
  assert.deepEqual(OWN_CRATES.filter((file) => has(second, file)), []);
  assert.match(readFileSync(path.join(second.root, 'server/target/CACHEDIR.TAG'), 'utf8'), /^Signature: 8a477f597d28d172789f06886806bc55/);
});

test('a copy that already built, or with other libraries, takes nothing', mac, (t) => {
  const { copy } = world(t);
  shareLibraries('server', built(copy('first')));
  const started = copy('started');
  write(started, OWN);
  prepareBuild('server', started);
  assert.ok(!has(started, LIBRARY));
  const other = copy('other', 'two');
  prepareBuild('server', other);
  assert.ok(!has(other, 'server/target'));
});

test('only the libraries of the last version are kept', mac, (t) => {
  const { cache, copy } = world(t);
  shareLibraries('server', built(copy('first')));
  const [before] = readdirSync(cache);
  shareLibraries('server', built(copy('second', 'two')));
  assert.equal(readdirSync(cache).length, 1);
  assert.notEqual(readdirSync(cache)[0], before);
});

test('a build folder past its limit starts afresh, unless cargo is at work in it', mac, (t) => {
  const { copy } = world(t);
  const place = built(copy('big'));
  write(place, 'server/target/debug/build/old/out/big', Buffer.alloc(2 * 1024 * 1024, 1));
  write(place, 'server/target/debug/.cargo-build-lock', '');
  const held = openSync(path.join(place.root, 'server/target/debug/.cargo-build-lock'), 'r');
  prepareBuild('server', place);
  assert.ok(has(place, OWN));
  closeSync(held);
  prepareBuild('server', place);
  assert.ok(!has(place, 'server/target/debug'));
});

test('a build folder under its limit is left alone', mac, (t) => {
  const place = built(world(t).copy('small'));
  prepareBuild('server', place);
  assert.ok(has(place, OWN) && has(place, LIBRARY));
});

test('under CI, or with a build folder of the user\'s own, nothing is touched', mac, (t) => {
  const { cache, copy } = world(t);
  for (const name of ['CI', 'CARGO_TARGET_DIR']) {
    process.env[name] = 'set';
    shareLibraries('server', built(copy(name)));
    assert.ok(!existsSync(cache));
    delete process.env[name];
  }
});
