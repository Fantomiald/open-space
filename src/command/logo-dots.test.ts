import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { logoDots } from './logo-dots.ts';

describe('the dots that draw the logo', () => {
  it('keeps only the dots that touch the shape, more covered inside than on its edge', () => {
    const dots = logoDots((x, y) => x > 14 && x < 24 && y > 20 && y < 58);
    assert.ok(dots.length > 0);
    for (const { x, y } of dots) assert.ok(x > 13 && x < 25 && y > 19 && y < 59);
    assert.equal(Math.max(...dots.map(({ cover }) => cover)), 1);
    assert.ok(Math.min(...dots.map(({ cover }) => cover)) < 0.5);
  });

  it('sends each from a place of its own', () => {
    const dots = logoDots(() => true);
    assert.equal(new Set(dots.map(({ turn }) => turn)).size, dots.length);
    for (const { late, far } of dots) assert.ok(late >= 0 && late < 1 && far >= 0 && far < 1);
  });
});
