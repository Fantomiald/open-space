import assert from 'node:assert/strict';
import { it } from 'node:test';
import { retryModels } from './retry-models.ts';

const models = [['default', 'Default'], ['opus', 'Opus 5.6 (1M context)'], ['fable', 'Fable 5.2'], ['haiku', 'Haiku 5.5'], ['claude-opus-5-5', 'Opus 5.5'], ['claude-haiku-4-5', 'Haiku 4.5']]
  .map(([value, label]) => ({ value, label, efforts: [] }));

it('offers the latest of each family, without the one in use', () => {
  assert.deepEqual(retryModels(models, 'haiku').map((model) => model.value), ['opus', 'fable']);
  assert.deepEqual(retryModels(models, 'default').map((model) => model.value), ['opus', 'fable', 'haiku']);
  assert.deepEqual(retryModels(models, 'claude-opus-5-5').map((model) => model.value), ['opus', 'fable', 'haiku']);
});
