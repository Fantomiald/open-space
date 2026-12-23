import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { linkSync, mkdirSync, mkdtempSync, renameSync, rmSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs';
import fsPromises from 'node:fs/promises';
import { syncBuiltinESMExports } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { latestUpdate, manifestAnswer, MAX_ASSET_BYTES, openAsset } from './mobile-updates.ts';

const RUNTIME = '60e1940c40df6ff7c392a05102dd3982f2f1933c';
const BUNDLE = Buffer.alloc(700_001, 'var bundle;é');
const sha256 = (bytes: string | Buffer) => createHash('sha256').update(bytes).digest('hex');
const HEX = sha256(BUNDLE);
const MANIFEST = JSON.stringify({ id: 'u-1', runtimeVersion: RUNTIME, launchAsset: { key: 'é' } });
const SIGNATURE = Buffer.alloc(256, 7).toString('base64');
const POSIX = { skip: process.platform === 'win32' && 'links and pipes need POSIX', timeout: 10_000 };

function folder(): string {
  const dir = mkdtempSync(path.join(tmpdir(), 'mobile-updates-'));
  const update = path.join(dir, 'updates', 'u-1');
  mkdirSync(update, { recursive: true });
  writeFileSync(path.join(update, 'manifest.json'), MANIFEST);
  writeFileSync(path.join(update, 'signature.txt'), SIGNATURE);
  mkdirSync(path.join(dir, 'runtimes', RUNTIME), { recursive: true });
  writeFileSync(path.join(dir, 'runtimes', RUNTIME, 'latest.json'), JSON.stringify({ id: 'u-1' }));
  mkdirSync(path.join(dir, 'assets'), { recursive: true });
  writeFileSync(path.join(dir, 'assets', HEX), BUNDLE);
  return dir;
}

function outside(content: string | Buffer): string {
  const file = path.join(mkdtempSync(path.join(tmpdir(), 'mobile-updates-out-')), 'secret');
  writeFileSync(file, content);
  return file;
}

async function joined(chunks: AsyncIterable<Buffer>): Promise<Buffer> {
  const all: Buffer[] = [];
  for await (const chunk of chunks) all.push(chunk);
  return Buffer.concat(all);
}

async function served(dir: string, hex: string): Promise<Buffer | null> {
  const asset = await openAsset(dir, hex);
  if (!asset) return null;
  try { return await joined(asset.chunks()); } finally { await asset.close(); }
}

/** Runs `read` with `swap` done right after the first check of the path of `file`, before it is opened. */
async function swappedOnceChecked<T>(file: string, swap: () => void, read: () => Promise<T>): Promise<T> {
  const original = fsPromises.realpath;
  let swapped = false;
  const spy = async (asked: string) => {
    const real = await original(asked);
    if (!swapped && real.endsWith(path.join(path.basename(path.dirname(file)), path.basename(file)))) { swapped = true; swap(); }
    return real;
  };
  Object.assign(fsPromises, { realpath: spy });
  syncBuiltinESMExports();
  try {
    const result = await read();
    assert.ok(swapped, 'the swap took place');
    return result;
  } finally {
    Object.assign(fsPromises, { realpath: original });
    syncBuiltinESMExports();
  }
}

describe('the updates of the mobile app, served to the phone', () => {
  it('finds the latest update published for the phone\'s runtime, nothing for another or a forged one', async () => {
    const dir = folder();
    assert.deepEqual(await latestUpdate(dir, RUNTIME), { id: 'u-1', body: MANIFEST, signature: SIGNATURE });
    assert.equal(await latestUpdate(dir, 'b'.repeat(40)), null);
    assert.equal(await latestUpdate(dir, '../updates'), null);
    assert.equal(await latestUpdate(dir, ''), null);
  });

  it('gives nothing of a file hard-linked there: its bytes must be those of an update', POSIX, async () => {
    const dir = folder();
    const files = { manifest: path.join(dir, 'updates', 'u-1', 'manifest.json'), signature: path.join(dir, 'updates', 'u-1', 'signature.txt') };
    linkSync(outside('key'), path.join(dir, 'assets', 'b'.repeat(64)));
    assert.equal(await openAsset(dir, 'b'.repeat(64)), null);
    for (const [file, contents] of [
      [files.manifest, ['key', '["u-1"]', '{"token":"key"}', '{"id":"u-1","token":"key"}', `{"id":"u-2","runtimeVersion":"${RUNTIME}"}`]],
      [files.signature, ['key', 'a'.repeat(64), `${SIGNATURE}\r\nx: y`, `-----BEGIN PRIVATE KEY-----\n${SIGNATURE}`]],
    ] as const) {
      renameSync(file, `${file}.kept`);
      for (const content of contents) {
        linkSync(outside(content), file);
        assert.equal(await latestUpdate(dir, RUNTIME), null, content);
        rmSync(file);
      }
      renameSync(`${file}.kept`, file);
    }
    assert.ok(await latestUpdate(dir, RUNTIME));
  });

  it('follows no link, for a file nor for a folder on the way to it', POSIX, async () => {
    for (const parts of [[], ['assets'], ['assets', HEX], ['updates'], ['updates', 'u-1'], ['updates', 'u-1', 'manifest.json'], ['updates', 'u-1', 'signature.txt'], ['runtimes'], ['runtimes', RUNTIME], ['runtimes', RUNTIME, 'latest.json']]) {
      const dir = folder();
      const linked = path.join(dir, ...parts);
      renameSync(linked, `${linked}.kept`);
      symlinkSync(`${linked}.kept`, linked);
      if (parts[0] === 'assets' || !parts.length) assert.equal(await openAsset(dir, HEX), null, linked);
      if (parts[0] !== 'assets') assert.equal(await latestUpdate(dir, RUNTIME), null, linked);
    }
  });

  it('is not fooled by a link or a named pipe put in place once the path was checked', POSIX, async () => {
    const dir = folder();
    const file = path.join(dir, 'assets', HEX);
    const link = () => { rmSync(file); symlinkSync(outside(BUNDLE), file); };
    assert.ok(await swappedOnceChecked(file, link, () => served(dir, HEX)) === null, 'the link is not followed');
    const pipe = () => { rmSync(file); execFileSync('mkfifo', [file]); };
    rmSync(file);
    writeFileSync(file, BUNDLE);
    const writer = setTimeout(() => writeFileSync(file, ''), 3000);
    const started = Date.now();
    assert.ok(await swappedOnceChecked(file, pipe, () => served(dir, HEX)) === null, 'the pipe is not read');
    clearTimeout(writer);
    assert.ok(Date.now() - started < 2500, 'it did not wait for a writer');
    execFileSync('mkfifo', [path.join(dir, 'assets', sha256(''))]);
    assert.equal(await openAsset(dir, sha256('')), null, 'a pipe is no empty asset');
  });

  it('gives no byte that changed after the check', async () => {
    const dir = folder();
    const asset = await openAsset(dir, HEX);
    writeFileSync(path.join(dir, 'assets', HEX), Buffer.alloc(BUNDLE.length, 'key'));
    try { await assert.rejects(joined(asset!.chunks()), /changed/); } finally { await asset!.close(); }
  });

  it('refuses a file too big, whatever it holds', async () => {
    const dir = folder();
    writeFileSync(path.join(dir, 'updates', 'u-1', 'manifest.json'), MANIFEST + ' '.repeat(1024 * 1024));
    assert.equal(await latestUpdate(dir, RUNTIME), null);
    const hex = sha256(Buffer.alloc(MAX_ASSET_BYTES + 1));
    writeFileSync(path.join(dir, 'assets', hex), '');
    truncateSync(path.join(dir, 'assets', hex), MAX_ASSET_BYTES + 1);
    assert.equal(await openAsset(dir, hex), null);
  });

  it('answers the manifest as one signed part, or 204 when the phone runs it already or there is none', () => {
    const update = { id: 'u-1', body: '{"id":"u-1"}', signature: 'c2ln' };
    const answer = manifestAnswer(update, { expectSignature: true, currentUpdateId: 'u-0' });
    assert.equal(answer.status, 200);
    assert.equal(answer.headers['expo-protocol-version'], '1');
    const boundary = /boundary=(.+)$/.exec(answer.headers['content-type']!)![1]!;
    assert.match(answer.body, new RegExp(`^--${boundary}\\r\\n`));
    assert.match(answer.body, /content-disposition: form-data; name="manifest"/);
    assert.match(answer.body, /expo-signature: sig="c2ln", keyid="main"/);
    assert.match(answer.body, /\r\n\r\n\{"id":"u-1"\}\r\n/);
    assert.doesNotMatch(manifestAnswer(update, { expectSignature: false, currentUpdateId: null }).body, /expo-signature/, 'only when asked for');
    assert.equal(manifestAnswer(update, { expectSignature: true, currentUpdateId: 'u-1' }).status, 204);
    assert.equal(manifestAnswer(null, { expectSignature: true, currentUpdateId: null }).status, 204);
  });

  it('serves an asset by its SHA-256, byte for byte, nothing outside the folder', async () => {
    const dir = folder();
    assert.ok(BUNDLE.equals((await served(dir, HEX))!));
    writeFileSync(path.join(dir, 'assets', sha256('')), '');
    assert.equal((await served(dir, sha256('')))?.length, 0, 'an empty one');
    assert.equal(await openAsset(dir, 'b'.repeat(64)), null, 'not published');
    assert.equal(await openAsset(dir, '../../etc/passwd'), null);
    assert.equal(await openAsset(dir, HEX.toUpperCase()), null);
  });
});
