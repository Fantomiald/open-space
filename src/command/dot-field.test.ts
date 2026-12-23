import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { haloLight } from './dot-field.ts';

const at = (x: number, y = 0, time = 0) => haloLight({ x, y, time, reach: 120, hole: 30, row: 3, column: 5 });

describe('the ring of dots around an icon', () => {
  it('leaves the icon alone and fades out before the edge, all around', () => {
    for (let turn = 0; turn < 8; turn++) {
      const x = Math.cos(turn * Math.PI / 4), y = Math.sin(turn * Math.PI / 4);
      assert.equal(at(x * 20, y * 20), 0);
      assert.equal(at(x * 121, y * 121), 0);
      assert.ok(at(x * 60, y * 60) > 0);
    }
  });

  it('stays within what the dots can draw, whatever the moment', () => {
    for (let time = 0; time < 20; time += 0.5) for (let x = 0; x < 130; x += 7) assert.ok(at(x, 10, time) >= 0 && at(x, 10, time) <= 1);
  });
});
