import assert from 'node:assert/strict';
import { test } from 'node:test';
import { paintPreview, PREVIEW_PLANES, PREVIEW_SIZE } from './mod-previews.ts';

test('a picture of the catalogue takes the colours it is given, as much as its planes say', () => {
  const size = PREVIEW_SIZE.width * PREVIEW_SIZE.height;
  const planes = new Uint8ClampedArray(size * PREVIEW_PLANES.length * 4);
  planes[0] = 255;
  planes[(2 * size + 1) * 4 + 1] = 128;
  planes[2 * 4 + 1] = 100;
  planes[(size + 2) * 4] = 100;
  const colors = PREVIEW_PLANES.flat().map(() => [0, 0, 0] as [number, number, number]);
  [colors[0], colors[1], colors[3], colors[7]] = [[10, 20, 30], [200, 0, 0], [0, 100, 0], [7, 8, 9]];
  assert.deepEqual([...paintPreview(planes, colors).slice(0, 16)], [10, 20, 30, 255, 7, 8, 9, 128, 100, 50, 0, 200, 0, 0, 0, 0]);
});
