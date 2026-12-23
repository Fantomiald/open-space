import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { haloLight } from './dot-field.ts';

const at = (x: number, y = 0, time = 0) => haloLight({ x, y, time, reach: 120, half: 20, row: 3, column: 5 });

describe('the dots around an icon', () => {
  it('starts square, right around the icon', () => {
    for (const [x, y] of [[20, 0], [20, 20], [0, 20], [22, 22]] as const) assert.equal(at(x, y), 0);
    for (const [x, y] of [[28, 0], [28, 14], [28, 28], [0, 28]] as const) assert.ok(at(x, y) > 0);
  });

  it('ends round, before the edge', () => {
    for (let turn = 0; turn < 8; turn++) {
      const x = Math.cos(turn * Math.PI / 4), y = Math.sin(turn * Math.PI / 4);
      assert.equal(at(x * 121, y * 121), 0);
      assert.ok(at(x * 95, y * 95) > 0);
    }
  });

  it('stays within what the dots can draw, whatever the moment', () => {
    for (let time = 0; time < 20; time += 0.5) for (let x = 0; x < 130; x += 7) assert.ok(at(x, 10, time) >= 0 && at(x, 10, time) <= 1);
  });
});
