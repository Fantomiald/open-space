import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import type { ServerResponse } from 'node:http';
import { it } from 'node:test';
import { DeviceAnswers } from './device-answers.ts';

class Answer extends EventEmitter {
  closed = false;
  destroy() { this.closed = true; this.emit('close'); }
}

it('cuts what is still being sent to an unlinked device, and nothing of another', () => {
  const answers = new DeviceAnswers();
  const stream = new Answer(), video = new Answer(), ended = new Answer(), other = new Answer();
  for (const answer of [stream, video, ended]) answers.hold('laptop', answer as unknown as ServerResponse);
  answers.hold('phone', other as unknown as ServerResponse);
  ended.emit('close');
  answers.cut(['laptop']);
  assert.deepEqual([stream, video, ended, other].map((answer) => answer.closed), [true, true, false, false]);
});
