import assert from 'node:assert/strict';
import { it } from 'node:test';

const saved = { on: true, groups: [['a', 'b'], ['c']], previews: ['b'], closed: ['d'], after: { d: 'a' }, folded: ['pro'], visited: { a: 1, b: 2 }, pages: {} };
const stored = new Map([['poste:tabs', JSON.stringify(saved)]]);
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
});

it('the page starts with the tabs this browser kept', async () => {
  const { useSessions } = await import('./sessions.ts');
  assert.deepEqual(useSessions.getState().tabs, saved);
});
