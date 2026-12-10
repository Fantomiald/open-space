import assert from 'node:assert/strict';
import test from 'node:test';
import { createStore } from 'zustand/vanilla';
import { batched, deferring } from './batch.ts';

interface Counter { count: number; other: number }
const counter = () => createStore<Counter>()(deferring(() => ({ count: 0, other: 0 })));

test('a change outside a batch is told at once, as before', () => {
  const store = counter();
  const told: [number, number][] = [];
  store.subscribe((state, previous) => told.push([state.count, previous.count]));
  store.setState({ count: 1 });
  assert.deepEqual(told, [[1, 0]]);
});

test('changes inside a batch are told once, at its end, with the state before the batch', () => {
  const store = counter();
  const told: [number, number][] = [];
  store.subscribe((state, previous) => told.push([state.count, previous.count]));
  batched(() => {
    store.setState({ count: 1 });
    store.setState({ count: 2 });
    store.setState({ other: 5 });
    assert.deepEqual(told, [], 'nothing told during the batch');
    assert.equal(store.getState().count, 2, 'the state itself changes at once');
  });
  assert.deepEqual(told, [[2, 0]]);
});

test('a batch inside a batch tells only at the end of the outer one', () => {
  const store = counter();
  let told = 0;
  store.subscribe(() => told++);
  batched(() => {
    batched(() => store.setState({ count: 1 }));
    assert.equal(told, 0);
    store.setState({ count: 2 });
  });
  assert.equal(told, 1);
});

test('a subscriber gone during the batch is not told', () => {
  const store = counter();
  let told = 0;
  const unsubscribe = store.subscribe(() => told++);
  batched(() => {
    store.setState({ count: 1 });
    unsubscribe();
  });
  assert.equal(told, 0);
});

test('a batch that throws still tells the changes made before', () => {
  const store = counter();
  let told = 0;
  store.subscribe(() => told++);
  assert.throws(() => batched(() => { store.setState({ count: 1 }); throw new Error('boom'); }));
  assert.equal(told, 1);
});

test('nothing changed in the batch: nobody is told', () => {
  const store = counter();
  let told = 0;
  store.subscribe(() => told++);
  batched(() => {});
  assert.equal(told, 0);
});
