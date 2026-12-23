// The live screen of a simulator as a video: serve-sim's H.264, decoded by the browser (WebCodecs) and drawn on a canvas as
// each frame comes, with none held back as a player of films would. The stream is a series of envelopes: a length on four
// bytes, a tag, then the content.
import { TOO_LATE_CODE } from '../../shared/simulator.ts';

/** what an envelope holds: how to decode, a frame whole or told from the one before, a JPEG to show meanwhile */
const DESCRIPTION = 1, KEYFRAME = 2, DELTA = 3, SEED = 4;
const MAX_ENVELOPE = 32 * 1024 * 1024;
/** frames waiting to be decoded beyond which the picture is too late: it starts again from now */
const TOO_LATE = 30;
const AGAIN_MS = 800;
/** a frame comes at once to who starts watching: none by then means this computer encodes no video */
const FIRST_FRAME_MS = 5000;
/** starts in a row that showed nothing: this browser, or this computer, does not do it */
const MAX_FAILURES = 3;

export interface Envelope { tag: number; content: Uint8Array<ArrayBuffer> }

/** Puts together the envelopes of a stream that comes in pieces of any size. */
export function envelopeReader(): (piece: Uint8Array) => Envelope[] {
  let held = new Uint8Array(0);
  return (piece) => {
    const all = new Uint8Array(held.length + piece.length);
    all.set(held);
    all.set(piece, held.length);
    const view = new DataView(all.buffer), found: Envelope[] = [];
    let at = 0;
    while (all.length - at >= 5) {
      const length = view.getUint32(at);
      if (length < 1 || length > MAX_ENVELOPE) throw new Error('not a live video');
      if (all.length - at - 4 < length) break;
      found.push({ tag: all[at + 4], content: all.slice(at + 5, at + 4 + length) });
      at += 4 + length;
    }
    held = all.slice(at);
    return found;
  };
}

/** The codec's full name, "avc1.640033": its profile and level are in its description (avcC). */
export const codecOf = (description: Uint8Array) => `avc1.${[...description.subarray(1, 4)].map((byte) => byte.toString(16).padStart(2, '0')).join('')}`;

/** Whether this browser decodes a video by itself; only on a secure page. */
export const playsLive = typeof VideoDecoder !== 'undefined' && typeof EncodedVideoChunk !== 'undefined';

const benches: OffscreenCanvas[] = [];

/** A picture halved until it is less than twice as wide as it will show: reduced further at once, its letters lose their strokes. */
function halved(picture: CanvasImageSource, width: number, height: number, wanted: number): CanvasImageSource {
  if (typeof OffscreenCanvas === 'undefined') return picture;
  let from = picture;
  for (let step = 0; width >= wanted * 2; step++) {
    width = Math.ceil(width / 2);
    height = Math.ceil(height / 2);
    benches[step] ??= new OffscreenCanvas(width, height);
    const bench = benches[step];
    if (bench.width !== width || bench.height !== height) { bench.width = width; bench.height = height; }
    bench.getContext('2d', { alpha: false })?.drawImage(from, 0, 0, width, height);
    from = bench;
  }
  return from;
}

/** Draws the video at `address` on a canvas until what it returns is called; `onFail` once it cannot be shown here, `onLate` when the server finds this page too slow for it. */
export function playLive(canvas: HTMLCanvasElement, address: string, onFail: () => void, onLate?: () => void, prove?: () => Promise<string>): () => void {
  let over = false, failures = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stop = () => {};
  let last: { picture: VideoFrame | ImageBitmap; width: number; height: number } | null = null;
  /** at the size it shows, in the pixels of this screen: reduced here, it is smoother than a large canvas the page reduces */
  const paint = () => {
    if (!last) return;
    const shown = canvas.clientWidth * (globalThis.devicePixelRatio || 1);
    const scale = shown > 0 ? Math.min(1, shown / last.width) : 1, width = Math.round(last.width * scale), height = Math.round(last.height * scale);
    if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
    const context = canvas.getContext('2d', { alpha: false });
    if (!context) return;
    context.imageSmoothingQuality = 'high';
    context.drawImage(halved(last.picture, last.width, last.height, width), 0, 0, width, height);
  };
  const draw = (picture: VideoFrame | ImageBitmap, width: number, height: number) => {
    last?.picture.close();
    last = { picture, width, height };
    paint();
  };
  // a still screen sends no frame: the last one is painted again at its new size
  const resized = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(paint);
  resized?.observe(canvas);
  const again = () => {
    stop();
    if (over) return;
    if (++failures > MAX_FAILURES) { over = true; onFail(); return; }
    timer = setTimeout(begin, AGAIN_MS);
  };
  const begin = () => {
    if (!prove) { start(); return; }
    void prove().then((proof) => { if (!over) start(proof); }, () => again());
  };
  const start = (proof?: string) => {
    const url = new URL(address, location.href);
    if (proof) url.searchParams.set('proof', proof);
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
    const stream = new WebSocket(url), take = envelopeReader();
    stream.binaryType = 'arraybuffer';
    let decoder: VideoDecoder | null = null, frames = 0, current = true;
    stop = () => {
      if (!current) return;
      current = false;
      clearTimeout(first);
      stream.close();
      if (decoder && decoder.state !== 'closed') decoder.close();
    };
    const failed = () => { if (current) again(); };
    const first = setTimeout(failed, FIRST_FRAME_MS);
    const show = (envelope: Envelope) => {
      const { tag, content } = envelope;
      if (tag === SEED) {
        createImageBitmap(new Blob([content], { type: 'image/jpeg' })).then((picture) => {
          if (current && !frames) draw(picture, picture.width, picture.height);
          else picture.close();
        }, () => {});
      } else if (tag === DESCRIPTION) {
        if (decoder && decoder.state !== 'closed') decoder.close();
        decoder = new VideoDecoder({
          output: (frame) => {
            if (!current) { frame.close(); return; }
            frames++;
            failures = 0;
            clearTimeout(first);
            draw(frame, frame.displayWidth, frame.displayHeight);
          },
          error: failed,
        });
        decoder.configure({ codec: codecOf(content), description: content, optimizeForLatency: true });
      } else if (decoder?.state === 'configured' && (tag === KEYFRAME || tag === DELTA)) {
        decoder.decode(new EncodedVideoChunk({ type: tag === KEYFRAME ? 'key' : 'delta', timestamp: performance.now() * 1000, data: content }));
        if (decoder.decodeQueueSize > TOO_LATE) throw new Error('too late');
      }
    };
    stream.onmessage = ({ data }) => {
      if (!current) return;
      try { for (const envelope of take(new Uint8Array(data as ArrayBuffer))) show(envelope); } catch { failed(); }
    };
    stream.onclose = (event) => { if (current && event?.code === TOO_LATE_CODE && onLate) onLate(); else failed(); };
  };
  begin();
  return () => {
    over = true;
    clearTimeout(timer);
    resized?.disconnect();
    stop();
    last?.picture.close();
    last = null;
  };
}
