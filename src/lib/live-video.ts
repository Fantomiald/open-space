// The live screen of a simulator as a video: serve-sim's H.264, decoded by the browser (WebCodecs) and drawn on a canvas as
// each frame comes, with none held back as a player of films would. The stream is a series of envelopes: a length on four
// bytes, a tag, then the content.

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

/** Draws the video at `address` on a canvas until what it returns is called; `onFail` once it cannot be shown here. */
export function playLive(canvas: HTMLCanvasElement, address: string, onFail: () => void): () => void {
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
    context.drawImage(last.picture, 0, 0, width, height);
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
    timer = setTimeout(start, AGAIN_MS);
  };
  const start = () => {
    const request = new AbortController();
    let decoder: VideoDecoder | null = null, frames = 0, current = true;
    stop = () => {
      if (!current) return;
      current = false;
      clearTimeout(first);
      request.abort();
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
    const read = async () => {
      const answer = await fetch(address, { credentials: 'same-origin', signal: request.signal });
      if (!answer.ok || !answer.body) throw new Error(String(answer.status));
      const pieces = answer.body.getReader(), take = envelopeReader();
      for (;;) {
        const { done, value } = await pieces.read();
        if (done) throw new Error('over');
        for (const envelope of take(value)) show(envelope);
      }
    };
    read().catch(failed);
  };
  start();
  return () => {
    over = true;
    clearTimeout(timer);
    resized?.disconnect();
    stop();
    last?.picture.close();
    last = null;
  };
}
