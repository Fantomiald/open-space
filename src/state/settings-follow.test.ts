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

test('of the folders sent, those the server kept stay', () => {
  const sent = { roots: ['/w', '/nowhere', '/new'], defaultFolder: '/w' };
  assert.deepEqual(followedFolders(sent, sent, { roots: ['/w', '/new'], defaultFolder: '/w' }), { roots: ['/w', '/new'] });
});
