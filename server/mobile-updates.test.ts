import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { assetFile, latestUpdate, manifestAnswer } from './mobile-updates.ts';

const RUNTIME = '60e1940c40df6ff7c392a05102dd3982f2f1933c';
const HEX = 'a'.repeat(64);

function folder(): string {
  const dir = mkdtempSync(path.join(tmpdir(), 'mobile-updates-'));
  const update = path.join(dir, 'updates', 'u-1');
  mkdirSync(update, { recursive: true });
  writeFileSync(path.join(update, 'manifest.json'), '{"id":"u-1"}');
  writeFileSync(path.join(update, 'signature.txt'), 'c2ln');
  mkdirSync(path.join(dir, 'runtimes', RUNTIME), { recursive: true });
  writeFileSync(path.join(dir, 'runtimes', RUNTIME, 'latest.json'), JSON.stringify({ id: 'u-1' }));
  mkdirSync(path.join(dir, 'assets'), { recursive: true });
  writeFileSync(path.join(dir, 'assets', HEX), 'bundle');
  return dir;
}

describe('the updates of the mobile app, served to the phone', () => {
  it('finds the latest update published for the phone\'s runtime, nothing for another or a forged one', () => {
    const dir = folder();
    assert.deepEqual(latestUpdate(dir, RUNTIME), { id: 'u-1', body: '{"id":"u-1"}', signature: 'c2ln' });
    assert.equal(latestUpdate(dir, 'b'.repeat(40)), null);
    assert.equal(latestUpdate(dir, '../updates'), null);
    assert.equal(latestUpdate(dir, ''), null);
  });

  it('never follows a link out of the folder, for an asset nor for a manifest', { skip: process.platform === 'win32' && 'links need a right on Windows' }, () => {
    const dir = folder();
    const secret = path.join(mkdtempSync(path.join(tmpdir(), 'mobile-updates-out-')), 'secret');
    writeFileSync(secret, 'key');
    const asset = path.join(dir, 'assets', 'b'.repeat(64));
    symlinkSync(secret, asset);
    assert.equal(assetFile(dir, 'b'.repeat(64)), null);
    const manifest = path.join(dir, 'updates', 'u-1', 'manifest.json');
    rmSync(manifest);
    symlinkSync(secret, manifest);
    assert.equal(latestUpdate(dir, RUNTIME), null);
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

  it('serves an asset by its SHA-256, nothing outside the folder', () => {
    const dir = folder();
    assert.equal(assetFile(dir, HEX), path.join(dir, 'assets', HEX));
    assert.equal(assetFile(dir, 'b'.repeat(64)), null, 'not published');
    assert.equal(assetFile(dir, '../../etc/passwd'), null);
    assert.equal(assetFile(dir, HEX.toUpperCase()), null);
  });
});
