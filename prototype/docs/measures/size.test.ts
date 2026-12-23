import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { bytes, electron } from './size.ts';

test('the bytes of the files of a folder that are asked for, links not followed', () => {
  const folder = mkdtempSync(path.join(tmpdir(), 'size-'));
  try {
    mkdirSync(path.join(folder, 'in'));
    writeFileSync(path.join(folder, 'in', 'a.woff2'), '12345');
    writeFileSync(path.join(folder, 'b.js'), '123');
    symlinkSync(path.join(folder, 'in'), path.join(folder, 'again'));
    assert.equal(bytes(folder), 8);
    assert.equal(bytes(folder, (file) => file.endsWith('.woff2')), 5);
  } finally {
    rmSync(folder, { recursive: true });
  }
});

test('the parts of the Electron app add up to the app', () => {
  const parts = electron({ app: 100, page: 10, fonts: 4, server: 5, terminal: 1 });
  assert.equal(Object.values(parts).reduce<number>((sum, value) => sum + (value ?? 0), 0), 100);
  assert.equal(parts.program, 84);
});
