import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { Lru } from './lru.ts';

describe('a bounded cache', () => {
  it('lets go of the entry used least recently once full', () => {
    const cache = new Lru<string, number>(2);
    cache.set('a', 1);
    cache.set('b', 2);
    assert.equal(cache.get('a'), 1);
    cache.set('c', 3);
    assert.equal(cache.get('b'), undefined);
    assert.equal(cache.get('a'), 1);
    assert.equal(cache.get('c'), 3);
    assert.equal(cache.size, 2);
  });

  it('keeps a key set again once, with its new value', () => {
    const cache = new Lru<string, number>(2);
    cache.set('a', 1);
    cache.set('a', 4);
    cache.set('b', 2);
    assert.equal(cache.size, 2);
    assert.equal(cache.get('a'), 4);
    cache.clear();
    assert.equal(cache.size, 0);
  });
});
