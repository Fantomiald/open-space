import assert from 'node:assert/strict';
import { it } from 'node:test';

const kept = JSON.stringify({ on: true, groups: [['a', 'b']] });
const stored = new Map([['poste:tabs', kept]]);
Object.defineProperty(globalThis, 'localStorage', {
  configurable: true,
  value: { getItem: (key: string) => stored.get(key) ?? null, setItem: (key: string, value: string) => stored.set(key, value), removeItem: (key: string) => stored.delete(key) },
});
Object.defineProperty(globalThis, 'location', { configurable: true, value: { search: '?out=session%3Aa', hash: '', pathname: '/' } });

it('a window taken out has no tabs, and leaves those of the page it comes from alone', async () => {
  const { useSessions } = await import('./sessions.ts');
  const { NO_TABS } = await import('./tabs.ts');
  const { tabs, setTabs } = useSessions.getState();
  assert.deepEqual(tabs, NO_TABS);
  setTabs({ ...NO_TABS, groups: [['a']] });
  assert.equal(stored.get('poste:tabs'), kept);
});
