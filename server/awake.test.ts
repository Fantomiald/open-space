import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { it } from 'node:test';
import { Awake } from './awake.ts';

class FakeChild extends EventEmitter {
  killed = false;
  kill() { this.killed = true; return true; }
}

it('holds one process while a session works, and starts another if it ended', () => {
  const started: FakeChild[] = [];
  const awake = new Awake(() => { const child = new FakeChild(); started.push(child); return child; });
  awake.keep(false);
  awake.keep(true);
  awake.keep(true);
  assert.equal(started.length, 1);
  started[0]!.emit('exit');
  awake.keep(true);
  assert.equal(started.length, 2);
  awake.keep(false);
  assert.ok(started[1]!.killed);
});
