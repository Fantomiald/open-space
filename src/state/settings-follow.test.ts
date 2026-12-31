import assert from 'node:assert/strict';
import { test } from 'node:test';
import { followedFolders } from './settings-follow.ts';

const kept = { roots: ['/w'], defaultFolder: '/w' };
const refused = { roots: ['/w', '/nowhere'], defaultFolder: '/nowhere' };

test('folders sent and refused give way to what the server has', () => {
  assert.deepEqual(followedFolders(refused, refused, kept), kept);
});

test('a folder change not sent yet stays', () => {
  assert.deepEqual(followedFolders(kept, refused, kept), {});
});

test('nothing moves when the server says the same', () => {
  assert.deepEqual(followedFolders(kept, kept, { roots: ['/w'], defaultFolder: '/w' }), {});
});
