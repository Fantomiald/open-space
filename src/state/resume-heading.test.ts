import assert from 'node:assert/strict';
import { test } from 'node:test';
import { resumeHeading } from './resume-heading.ts';

test('a conversation loses the name of its session', () => {
  assert.deepEqual(resumeHeading({ name: 'Ada', title: 'Ada · Checkout' }), { title: 'Checkout', site: null });
  assert.deepEqual(resumeHeading({ name: 'Ada', title: 'Adaptive layout' }), { title: 'Adaptive layout', site: null });
});

test('a conversation that starts with a link is told by its words, then its site', () => {
  assert.deepEqual(resumeHeading({ title: 'https://www.example.com/p/a1?b=c what is this' }), { title: 'what is this', site: 'example.com' });
  assert.deepEqual(resumeHeading({ title: 'https://example.com/p/a1' }), { title: 'example.com', site: null });
  assert.deepEqual(resumeHeading({ title: 'see https://example.com' }), { title: 'see https://example.com', site: null });
});
