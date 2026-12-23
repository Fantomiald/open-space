import assert from 'node:assert/strict';
import { test } from 'node:test';
import { FIGURES, type Figures, type Limits } from './figures.ts';
import { judge } from './judge.ts';

const side = (typing: number[]) => typing.map((value) => ({ ...Object.fromEntries(FIGURES.map((figure) => [figure.name, 100])), 'typing-p50': value }) as Figures);
const limits = { ...Object.fromEntries(FIGURES.map((figure) => [figure.name, { atLeast: 5, share: 0.25 }])), 'longest-pause': null } as Limits;
const typing = (base: number[], branch: number[]) => judge(side(base), side(branch), limits)[0]!;

test('every figure comes back in order, and equal sides are ok', () => {
  const rows = judge(side([20, 20, 20, 20]), side([20, 20, 20, 20]), limits);
  assert.deepEqual(rows.map((row) => row.name), FIGURES.map((figure) => figure.name));
  assert.deepEqual(rows[0], { name: 'typing-p50', before: 20, after: 20, difference: 0, limit: 5, slowerRounds: 0, verdict: 'ok' });
});

test('30 ms more in 4 rounds of 4 is slower, medians compared', () => {
  const row = typing([19, 20, 20, 90], [49, 50, 50, 120]);
  assert.deepEqual([row.before, row.after, row.difference, row.slowerRounds, row.verdict], [20, 50, 30, 4, 'slower']);
});

test('the same median jump carried by 2 rounds of 4 is ok', () => {
  const row = typing([20, 20, 20, 20], [20, 20, 80, 80]);
  assert.deepEqual([row.difference, row.slowerRounds, row.verdict], [30, 2, 'ok']);
});

test('3 rounds of 4 are enough, but with 3 rounds all of them are needed', () => {
  assert.equal(typing([20, 20, 20, 20], [20, 50, 50, 50]).verdict, 'slower');
  assert.equal(typing([20, 20, 20], [20, 50, 50]).verdict, 'ok');
});

test('just at the limit is ok', () => {
  assert.equal(typing([20, 20, 20, 20], [25, 25, 25, 25]).verdict, 'ok');
  assert.equal(typing([20, 20, 20, 20], [25.1, 25.1, 25.1, 25.1]).verdict, 'slower');
});

test('the limit is the larger of the amount and the share of the base', () => {
  assert.equal(typing([40], [50]).limit, 10);
  assert.equal(typing([40], [50]).verdict, 'ok');
});

test('a faster branch is ok', () => {
  assert.equal(typing([50, 50, 50, 50], [20, 20, 20, 20]).verdict, 'ok');
});

test('a figure without limit is only shown, however much slower', () => {
  const slow = side([20]).map((figures) => ({ ...figures, 'longest-pause': 900 }));
  const row = judge(side([20]), slow, limits).find((each) => each.name === 'longest-pause')!;
  assert.deepEqual([row.limit, row.verdict], [null, 'shown']);
});

test('refuses rounds that cannot be compared', () => {
  assert.throws(() => judge(side([20, 20]), side([20]), limits), /rounds/);
  assert.throws(() => judge([], [], limits), /rounds/);
});

test('refuses a figure that was not measured, rather than pass it', () => {
  const missing = side([20]).map(({ memory: _, ...rest }) => rest as Figures);
  assert.throws(() => judge(side([20]), missing, limits), /memory/);
});
