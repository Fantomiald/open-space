import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { askedRatio, pictureRatio } from './picture-ratio.ts';

describe('the shape of a picture before it comes', () => {
  it('reads a size, a named ratio or a word of the request, else a square', () => {
    assert.equal(askedRatio('A banner, 1200 x 500 px'), 2.4);
    assert.equal(askedRatio('une affiche 1024×1536'), 1024 / 1536);
    assert.equal(askedRatio('a lighthouse, 16:9, flat colours'), 16 / 9);
    assert.equal(askedRatio('une illustration, format portrait'), 2 / 3);
    assert.equal(askedRatio('a clock showing 10:30'), 1);
    assert.equal(askedRatio('un phare'), 1);
  });

  it('holds extreme shapes, and knows nothing of a picture without its size', () => {
    assert.equal(askedRatio('9000 x 100'), 4);
    assert.equal(pictureRatio({ width: 100, height: 4000 }), 0.4);
    assert.equal(pictureRatio({ width: 1200, height: 500 }), 2.4);
    assert.equal(pictureRatio({}), null);
  });
});
