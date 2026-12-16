import assert from 'node:assert/strict';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { parseCodexLimits, parseCodexModels, readCodexDetails } from './codex-info.ts';

const MODELS = JSON.stringify({
  models: [
    { slug: 'gpt-reserve', display_name: 'GPT-Reserve', visibility: 'hide', priority: 1 },
    { slug: 'gpt-5.6-mini', display_name: 'GPT-5.6-Mini', visibility: 'list', priority: 5 },
    { slug: 'gpt-5.6-luna', display_name: 'GPT-5.6-Luna', visibility: 'list', priority: 3 },
  ],
});

const tokenCount = (primary: unknown, secondary: unknown = null) =>
  JSON.stringify({ type: 'event_msg', payload: { type: 'token_count', rate_limits: { primary, secondary, plan_type: 'plus' } } });

test('codex models: only the listed ones, in their order', () => {
  assert.deepEqual(parseCodexModels(MODELS), [{ id: 'gpt-5.6-luna', name: 'GPT-5.6-Luna' }, { id: 'gpt-5.6-mini', name: 'GPT-5.6-Mini' }]);
  assert.deepEqual(parseCodexModels('not json'), []);
});

test('codex limits: the last ones written, in percent with their reset in ms', () => {
  const text = [tokenCount({ used_percent: 10, window_minutes: 300, resets_at: 100 }), '{"type":"other"}', tokenCount({ used_percent: 42.5, window_minutes: 300, resets_at: 200 }, { used_percent: 7, window_minutes: 10080, resets_at: 300 })].join('\n');
  assert.deepEqual(parseCodexLimits(text), {
    limits: [{ percent: 42.5, windowMinutes: 300, resetsAt: 200_000 }, { percent: 7, windowMinutes: 10080, resetsAt: 300_000 }],
    plan: 'plus',
  });
  assert.equal(parseCodexLimits('{"type":"other"}'), null);
});

test('codex details: from the cache and the newest session', async () => {
  const home = await mkdtemp(join(tmpdir(), 'codex-'));
  await writeFile(join(home, 'models_cache.json'), MODELS);
  for (const [day, percent] of [['15', 90], ['16', 3]] as const) {
    await mkdir(join(home, 'sessions', '2026', '12', day), { recursive: true });
    await writeFile(join(home, 'sessions', '2026', '12', day, 'rollout.jsonl'), `${tokenCount({ used_percent: percent, window_minutes: 43200, resets_at: 1 })}\n`);
  }
  const details = await readCodexDetails(home);
  assert.equal(details.models.length, 2);
  assert.deepEqual(details.limits, [{ percent: 3, windowMinutes: 43200, resetsAt: 1000 }]);
  assert.deepEqual(await readCodexDetails(join(home, 'missing')), { models: [], limits: [] });
});
