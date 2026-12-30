import assert from 'node:assert/strict';
import { test } from 'node:test';
import { tileRows } from './tile-rows.ts';

const rows = (count: number, room: number) => { const laid = tileRows(count, room); return laid.beside ? 'beside' : laid.rows; };

test('three tiles share a line when there is room for them', () => {
  assert.deepEqual(rows(3, 624), [3]);
  assert.deepEqual(rows(3, 1100), [3]);
});

test('no tile is left alone on a line of several', () => {
  for (const room of [412, 624, 840, 1100, 1400]) {
    for (let count = 2; count <= 20; count++) {
      const laid = tileRows(count, room);
      if (laid.beside) continue;
      assert.equal(laid.rows.reduce((sum, row) => sum + row, 0), count);
      assert.ok(Math.min(...laid.rows) > 1 && Math.max(...laid.rows) - Math.min(...laid.rows) <= 1, `${count} in ${room}: ${laid.rows}`);
    }
  }
  assert.deepEqual(rows(4, 624), [2, 2]);
  assert.deepEqual(rows(5, 624), [3, 2]);
});

test('with room for two, an odd number takes one line each', () => {
  assert.equal(rows(3, 412), 'beside');
  assert.deepEqual(rows(4, 412), [2, 2]);
  assert.equal(rows(1, 412), 'beside');
});

test('a phone has one column', () => {
  assert.deepEqual(rows(3, 330), [1, 1, 1]);
  assert.deepEqual(rows(1, 330), [1]);
});
