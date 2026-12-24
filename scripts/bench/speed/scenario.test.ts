import assert from 'node:assert/strict';
import path from 'node:path';
import { test } from 'node:test';
import { standIn } from '../stand-in-server.ts';
import { throwaway } from '../throwaway.ts';
import { FIGURES } from './figures.ts';
import { measureRound, type Screen } from './scenario.ts';

test('a round reads the delay by its second client, beside the other figures', { skip: process.platform === 'win32' }, async (t) => {
  const here = throwaway();
  t.after(() => here.remove());
  let shown = 0;
  const screen: Screen = { pid: 0, startedMs: 1, press: async () => { shown++; }, keys: async () => Array.from({ length: shown }, () => 1), pauses: async () => [1], close: async () => {} };
  const figures = await measureRound({ ...here, root: path.join(here.root, 'round') }, standIn(path.join(here.root, 'checkout')), async (round) => ({ ...screen, pid: round.run('sleep', ['60']).pid! }));
  for (const { name } of FIGURES.filter((figure) => figure.name !== 'size')) assert.ok(Number.isFinite(figures[name]), name);
  assert.ok(figures['delay-p50']! >= 0 && figures['delay-p95']! >= figures['delay-p50']!);
  assert.ok(FIGURES.some(({ name }) => name === 'delay-p95'));
});
