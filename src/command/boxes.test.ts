import assert from 'node:assert/strict';
import test from 'node:test';
import { FOCUS_TILING } from '../state/stack.ts';
import { gridBoxes } from '../state/windows.ts';
import { boxVariables } from './boxes.ts';

const px = (value: unknown) => Number.parseInt(String(value), 10);

test('two windows side by side on half pixels end on the stack edge and keep their gap', () => {
  const area = { width: 1596, height: 600 };
  const boxes = gridBoxes([['a'], ['b']], null, area, FOCUS_TILING, 1);
  const [first, second] = ['a', 'b'].map((id) => boxVariables(boxes[id]) as Record<string, string>);
  const firstRight = px(first['--x']) + px(first['--w']);
  const secondRight = px(second['--x']) + px(second['--w']);
  assert.equal(secondRight, area.width);
  assert.equal(px(second['--x']) - firstRight, 1);
});
