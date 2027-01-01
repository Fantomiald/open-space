import assert from 'node:assert/strict';
import { it } from 'node:test';
import { useSessions } from './sessions.ts';

it('the tab of the page in sight closes with it, and the one beside it takes its place', () => {
  const s = useSessions.getState();
  s.showPageTab('pipelines');
  s.showPageTab('automata');
  assert.deepEqual(useSessions.getState().pageTabs, ['pipelines', 'automata']);
  s.closePageTab('automata');
  assert.deepEqual(useSessions.getState().pageTabs, ['pipelines']);
  assert.equal(useSessions.getState().teamsOpen, true);
  s.closePageTab('pipelines');
  assert.deepEqual(useSessions.getState().pageTabs, []);
  assert.equal(useSessions.getState().teamsOpen, false);
});
