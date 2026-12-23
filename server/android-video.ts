// The live screen of an Android emulator: the H.264 of its own `screenrecord`, put in the envelopes the page already reads
// for iOS (src/lib/live-video.ts), so that nothing is encoded twice nor by this computer. A still screen sends nothing.
import { spawn } from 'node:child_process';

const DESCRIPTION = 1, KEYFRAME = 2, DELTA = 3;
const SLICE = 1, WHOLE = 5, SPS = 7, PPS = 8;
/** without anything more by then, what came is a whole frame: the next one, which would say so, may be long to come */
const STILL_MS = 25;
const MAX_HELD = 16 * 1024 * 1024;

export function envelope(tag: number, content: Buffer): Buffer {
  const head = Buffer.alloc(5);
  head.writeUInt32BE(content.length + 1);
  head[4] = tag;
  return Buffer.concat([head, content]);
}

/** How to decode, as an MP4 says it (avcC), from the two sets of parameters of the stream. */
export function description(sps: Buffer, pps: Buffer): Buffer {
  const length = (part: Buffer) => { const two = Buffer.alloc(2); two.writeUInt16BE(part.length); return two; };
  return Buffer.concat([Buffer.from([1, sps[1], sps[2], sps[3], 0xff, 0xe1]), length(sps), sps, Buffer.from([1]), length(pps), pps]);
}

/** Reads a stream whose units are apart by "00 00 01", in pieces of any size, and gives the page's envelopes. `end`: what is held is whole. */
export function videoReader(): { read(piece: Buffer): Buffer[]; end(): Buffer[] } {
  let held: Buffer = Buffer.alloc(0), sps: Buffer | null = null, whole = false;
  const unit = (content: Buffer): Buffer[] => {
    let end = content.length;
    while (end > 0 && content[end - 1] === 0) end--;
    const nal = content.subarray(0, end), kind = nal[0] & 31;
    if (!nal.length) return [];
    if (kind === SPS) { sps = Buffer.from(nal); return []; }
    if (kind === PPS) return sps ? [envelope(DESCRIPTION, description(sps, nal))] : [];
    if (kind !== SLICE && kind !== WHOLE) return [];
    const length = Buffer.alloc(4);
    length.writeUInt32BE(nal.length);
    return [envelope(kind === WHOLE ? KEYFRAME : DELTA, Buffer.concat([length, nal]))];
  };
  const mark = Buffer.from([0, 0, 1]);
  return {
    read: (piece) => {
      const seen = held.length - 2, found: Buffer[] = [];
      held = Buffer.concat([held, piece]);
      if (held.length > MAX_HELD) throw new Error('not a live video');
      const first = held.indexOf(mark);
      // more of a frame given as whole: those after it are told from one the page never had
      if (whole && held.length >= 3 && (first < 0 || first > 1)) throw new Error('a frame came in two parts');
      if (first < 0) return found;
      whole = false;
      held = held.subarray(first);
      for (let next = held.indexOf(mark, Math.max(3, seen - first)); next > 0; next = held.indexOf(mark, 3)) {
        found.push(...unit(held.subarray(3, next)));
        held = held.subarray(next);
      }
      return found;
    },
    end: () => {
      const last = held.indexOf(mark) === 0 ? held.subarray(3) : Buffer.alloc(0);
      held = Buffer.alloc(0);
      whole = last.length > 0;
      return unit(last);
    },
  };
}

export interface Recorder { stop(): void }
export interface RecorderOptions { adb: string; env: NodeJS.ProcessEnv; serial: string; size?: { width: number; height: number }; bitRate: number; /** in seconds, 0 for none */ limit: number; onFrame: (envelope: Buffer) => void; onEnd: () => void }
export type Record = (options: RecorderOptions) => Recorder;

/** Films the screen for one who watches, until it is stopped or the device goes. */
export const record: Record = ({ adb, env, serial, size, bitRate, limit, onFrame, onEnd }) => {
  const child = spawn(adb, ['-s', serial, 'exec-out', 'screenrecord', '--output-format=h264', '--time-limit', String(limit), '--bit-rate', String(bitRate), ...(size ? ['--size', `${size.width}x${size.height}`] : []), '-'], { env, stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true });
  const reader = videoReader();
  let still: NodeJS.Timeout | undefined, over = false;
  const end = () => { if (over) return; over = true; clearTimeout(still); onEnd(); };
  child.stdout.on('data', (piece: Buffer) => {
    if (over) return;
    clearTimeout(still);
    try { for (const each of reader.read(piece)) onFrame(each); } catch { child.kill(); return; }
    still = setTimeout(() => { for (const each of reader.end()) onFrame(each); }, STILL_MS);
  });
  child.once('error', end);
  child.once('close', end);
  return { stop: () => { over = true; clearTimeout(still); child.kill(); } };
};

/** A size the encoder takes, the shape kept: half of the pixels each way for the light picture. */
export function lightSize({ width, height }: { width: number; height: number }, widest: number): { width: number; height: number } {
  const scale = Math.min(1, widest / Math.min(width, height)), even = (side: number) => Math.round(side * scale / 16) * 16;
  return { width: even(width), height: even(height) };
}
