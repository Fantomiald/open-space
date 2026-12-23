import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { description, lightSize, videoReader } from './android-video.ts';

const SPS = [0x67, 0x64, 0, 0x28, 1], PPS = [0x68, 0xee, 2], WHOLE = [0x65, 9, 9, 9], SLICE = [0x41, 7, 7];
const stream = Buffer.from([0, 0, 0, 1, ...SPS, 0, 0, 0, 1, ...PPS, 0, 0, 0, 1, ...WHOLE, 0, 0, 1, ...SLICE]);
const tags = (envelopes: Buffer[]) => envelopes.map((each) => [each[4], each.length]);

describe('the video of an Android screen', () => {
  it('is given frame by frame, in pieces of any size, the last one once nothing more comes', () => {
    for (const size of [1, 2, 3, 5, 100]) {
      const reader = videoReader(), found: Buffer[] = [];
      for (let at = 0; at < stream.length; at += size) found.push(...reader.read(stream.subarray(at, at + size)));
      assert.deepEqual(tags(found).map(([tag]) => tag), [1, 2], `by ${size}`);
      found.push(...reader.end());
      assert.deepEqual(tags(found).map(([tag]) => tag), [1, 2, 3]);
      const [how, whole] = found;
      assert.equal(how.readUInt32BE(0), how.length - 4);
      assert.deepEqual([...how.subarray(5)], [...description(Buffer.from(SPS), Buffer.from(PPS))]);
      assert.deepEqual([...whole.subarray(5)], [0, 0, 0, 4, ...WHOLE], 'its length, then itself');
      assert.deepEqual(tags(reader.read(Buffer.from([0, 0, 1, ...SLICE, 0, 0, 1]))), [[3, 5 + 4 + SLICE.length]], 'and goes on after');
    }
  });

  it('starts again rather than show a frame that came in two parts', () => {
    const reader = videoReader();
    reader.read(stream);
    reader.end();
    assert.throws(() => reader.read(Buffer.from([5, 5, 5, 5])), /two parts/);
  });

  it('is lighter in a size its encoder takes', () => {
    assert.deepEqual(lightSize({ width: 1080, height: 2400 }, 540), { width: 544, height: 1200 });
    assert.deepEqual(lightSize({ width: 320, height: 640 }, 540), { width: 320, height: 640 });
  });
});
