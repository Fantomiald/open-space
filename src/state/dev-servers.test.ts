import assert from 'node:assert/strict';
import { it } from 'node:test';
import { tasksBeside } from './dev-servers.ts';

it('leaves out the tasks a server already shows, and keeps the others', () => {
  const tasks = [{ id: 'b1', description: 'npm run dev' }, { id: 'b2', description: 'npm test' }];
  const servers = [{ sessionId: 'a', port: 5173, name: 'node', taskId: 'b1' }, { sessionId: 'a', port: 8000, name: 'python3' }];
  assert.deepEqual(tasksBeside(tasks, servers), [tasks[1]]);
  assert.deepEqual(tasksBeside(tasks, []), tasks);
});
