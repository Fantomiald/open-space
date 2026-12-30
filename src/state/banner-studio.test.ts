import assert from 'node:assert/strict';
import { it } from 'node:test';
import type { SessionInfo } from '../../shared/protocol.ts';
import { isChanging, writerOf } from './banner-studio.ts';

const session = (state: string, more: object = {}) => ({ id: 's1', cwd: '/mods/sea', state, stateSince: 500, createdAt: 1, ...more }) as SessionInfo;
const asked = { id: 'sea', text: 'more boats', at: 1000 };

it('a banner is being changed from the request to the end of its turn', () => {
  assert.equal(isChanging(asked, null, 2000), true, 'its session is about to start');
  assert.equal(isChanging(asked, session('wait'), 2000), true, 'its session has not heard it yet');
  assert.equal(isChanging(asked, session('work'), 900_000), true);
  assert.equal(isChanging(asked, session('wait', { stateSince: 3000 }), 4000), false, 'done');
  assert.equal(isChanging(asked, null, 90_000), false, 'nothing started');
  assert.equal(isChanging(null, session('work'), 2000), true, 'asked in its thread');
  assert.equal(isChanging(null, session('wait'), 2000), false);
});

it('the agent of a banner is the last one opened in its folder, here', () => {
  const all = [session('wait'), session('work', { id: 's2', createdAt: 2 }), session('work', { id: 's3', createdAt: 3, machine: 'box' })];
  assert.equal(writerOf({ folder: '/mods/sea' }, all)?.id, 's2');
  assert.equal(writerOf({ folder: '/mods/other' }, all), null);
});
