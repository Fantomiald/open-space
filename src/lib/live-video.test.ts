import assert from 'node:assert/strict';
import { afterEach, describe, it, mock } from 'node:test';
import { codecOf, envelopeReader, playLive } from './live-video.ts';

const envelope = (tag: number, ...content: number[]) => { const all = new Uint8Array(5 + content.length); new DataView(all.buffer).setUint32(0, content.length + 1); all[4] = tag; all.set(content, 5); return all; };
const join = (...parts: Uint8Array[]) => new Uint8Array(parts.flatMap((part) => [...part]));
const AVCC = [1, 0x64, 0, 0x33];

describe('the envelopes of a live video', () => {
  it('are the same whatever the pieces they come in', () => {
    const all = join(envelope(1, ...AVCC), envelope(2, 7, 8, 9), envelope(3));
    for (const size of [1, 3, 6, all.length]) {
      const take = envelopeReader(), found = [];
      for (let at = 0; at < all.length; at += size) found.push(...take(all.subarray(at, at + size)));
      assert.deepEqual(found.map(({ tag, content }) => [tag, [...content]]), [[1, AVCC], [2, [7, 8, 9]], [3, []]], `by ${size}`);
    }
  });

  it('are refused when they are none, rather than waited for without end', () => {
    assert.throws(() => envelopeReader()(new TextEncoder().encode('<html>')), /not a live video/);
    assert.throws(() => envelopeReader()(new Uint8Array(5)), /not a live video/);
  });

  it('say how to decode', () => { assert.equal(codecOf(new Uint8Array(AVCC)), 'avc1.640033'); });
});

describe('a live video', () => {
  afterEach(() => mock.reset());
  /** A browser that decodes at once, and the answers given to the page, one a start. */
  function browser(...answers: (Uint8Array | 'refused')[]) {
    const sockets: { closed: boolean }[] = [], decoded: string[] = [], closed: string[] = [];
    let drawn = 0;
    class Decoder {
      state = 'unconfigured'; decodeQueueSize = 0;
      private readonly output: (frame: object) => void;
      constructor({ output }: { output: (frame: object) => void }) { this.output = output; }
      configure({ codec }: { codec: string }) { this.state = 'configured'; decoded.push(codec); }
      decode({ type }: { type: string }) { decoded.push(type); this.output({ displayWidth: 4, displayHeight: 8, close: () => { closed.push('frame'); } }); }
      close() { this.state = 'closed'; closed.push('decoder'); }
    }
    Object.assign(globalThis, { VideoDecoder: Decoder, EncodedVideoChunk: class { type: string; constructor({ type }: { type: string }) { this.type = type; } } });
    Object.assign(globalThis, {
      location: { href: 'http://127.0.0.1:4848/' },
      WebSocket: class {
        closed = false;
        onmessage?: (event: { data: ArrayBuffer }) => void;
        onclose?: () => void;
        constructor() {
          sockets.push(this);
          const answer = answers.shift() ?? 'refused';
          setImmediate(() => { if (answer === 'refused') this.onclose?.(); else this.onmessage?.({ data: answer.slice().buffer }); });
        }
        close() { this.closed = true; }
      },
    });
    const canvas = { width: 0, height: 0, clientWidth: 2, getContext: () => ({ drawImage: () => { drawn++; } }) } as unknown as HTMLCanvasElement;
    return { canvas, sockets, decoded, closed, drawn: () => drawn };
  }
  const turn = async () => { for (let count = 0; count < 20; count++) await new Promise((resolve) => setImmediate(resolve)); };

  it('is drawn at the size it shows, and let go of at once when it is no longer watched', async () => {
    const { canvas, sockets, decoded, closed, drawn } = browser(join(envelope(3, 1), envelope(1, ...AVCC), envelope(2, 1), envelope(3, 1)));
    const stop = playLive(canvas, '/live', () => assert.fail('it plays'));
    await turn();
    assert.deepEqual([decoded, drawn(), canvas.width, canvas.height], [['avc1.640033', 'key', 'delta'], 2, 2, 4], 'nothing is decoded before it is known how');
    stop();
    assert.deepEqual([sockets[0].closed, closed], [true, ['frame', 'decoder', 'frame']], 'no frame is kept');
  });

  it('starts again, then gives up for pictures when nothing ever shows', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    const { canvas, sockets } = browser();
    let failed = 0;
    playLive(canvas, '/live', () => { failed++; });
    for (let count = 0; count < 6; count++) { await turn(); mock.timers.tick(1000); }
    assert.deepEqual([sockets.length, failed], [4, 1]);
  });

  it('leaves to its page what to do when it is told to be too slow', async () => {
    const { canvas, sockets } = browser(envelope(1, ...AVCC));
    let late = 0;
    const stop = playLive(canvas, '/live', () => assert.fail('it is no failure'), () => { late++; });
    await turn();
    (sockets[0] as unknown as { onclose(event: { code: number }): void }).onclose({ code: 4001 });
    await turn();
    assert.deepEqual([late, sockets.length], [1, 1]);
    stop();
  });

  it('gives up on a computer that sends no frame, and never after it was stopped', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    const silent = envelope(1, ...AVCC), { canvas, sockets } = browser(silent, silent, silent, silent);
    let failed = 0;
    const stop = playLive(canvas, '/live', () => { failed++; });
    await turn();
    mock.timers.tick(5000);
    assert.equal(sockets[0].closed, true);
    stop();
    for (let count = 0; count < 6; count++) { await turn(); mock.timers.tick(6000); }
    assert.deepEqual([sockets.length, failed], [1, 0]);
  });
});
