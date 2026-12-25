export const HOLD_MS = 400;
export const MAX_DICTATION_MS = 30 * 60_000;
export const RECOVERABLE_SECONDS = 3;

const PAUSE_SECONDS = 0.5;
const MIN_SEGMENT_SECONDS = 4;
const MAX_SEGMENT_SECONDS = 20;
const FORCED_CUT_SECONDS = 6;
const WHOLE_SECONDS = 30;
const SHORT_TAIL_SECONDS = 4;
const SILENT_PEAK = 0.0025;
const SPEECH_FLOOR = 0.006;
const LOUDEST_NOISE = 0.03;
const FLOOR_RISE = 0.00005;

export function loudness(samples: ArrayLike<number>): number {
  if (!samples.length) return 0;
  let sum = 0;
  for (let index = 0; index < samples.length; index++) sum += samples[index] * samples[index];
  return Math.sqrt(sum / samples.length);
}

export function waveHeight(rms: number): number {
  if (rms <= 0.005) return 0;
  return Math.min(1, Math.log2(rms / 0.005) / Math.log2(0.4 / 0.005));
}

export function pushSample(history: readonly number[], value: number, size: number): number[] {
  const next = [...history, value];
  return next.length > size ? next.slice(next.length - size) : next;
}

export function elapsedLabel(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

export function toSpeech(samples: ArrayLike<number>): Int16Array<ArrayBuffer> {
  const speech = new Int16Array(samples.length);
  for (let index = 0; index < samples.length; index++) speech[index] = Math.round(Math.max(-1, Math.min(1, samples[index])) * 32_767);
  return speech;
}

export function joinSpeech(parts: readonly Int16Array[]): Int16Array<ArrayBuffer> {
  const whole = new Int16Array(parts.reduce((length, part) => length + part.length, 0));
  let at = 0;
  for (const part of parts) { whole.set(part, at); at += part.length; }
  return whole;
}

interface Chunk { speech: Int16Array; rms: number }

export class SpeechCutter {
  private readonly rate: number;
  private chunks: Chunk[] = [];
  private length = 0;
  private quiet = 0;
  private floor = Number.POSITIVE_INFINITY;

  constructor(rate: number) {
    this.rate = rate;
  }

  push(samples: ArrayLike<number>): Int16Array<ArrayBuffer> | null {
    const rms = loudness(samples);
    this.floor = Math.min(rms, this.floor + FLOOR_RISE);
    this.chunks.push({ speech: toSpeech(samples), rms });
    this.length += samples.length;
    this.quiet = rms > Math.min(LOUDEST_NOISE, Math.max(SPEECH_FLOOR, this.floor * 2.5)) ? 0 : this.quiet + samples.length;
    if (this.length >= MIN_SEGMENT_SECONDS * this.rate && this.quiet >= PAUSE_SECONDS * this.rate) return this.take(this.chunks.length);
    if (this.length >= MAX_SEGMENT_SECONDS * this.rate) return this.take(this.quietestCut());
    return null;
  }

  finish(): Int16Array<ArrayBuffer> | null {
    return this.take(this.chunks.length);
  }

  private quietestCut(): number {
    let reach = FORCED_CUT_SECONDS * this.rate;
    let best = this.chunks.length;
    for (let index = this.chunks.length - 1; index > 0 && reach > 0; index--) {
      reach -= this.chunks[index].speech.length;
      if (best === this.chunks.length || this.chunks[index].rms < this.chunks[best].rms) best = index;
    }
    return best;
  }

  private take(count: number): Int16Array<ArrayBuffer> | null {
    const taken = this.chunks.slice(0, count);
    this.chunks = this.chunks.slice(count);
    this.length = this.chunks.reduce((length, { speech }) => length + speech.length, 0);
    this.quiet = Math.min(this.quiet, this.length);
    return taken.some(({ rms }) => rms > SILENT_PEAK) ? joinSpeech(taken.map(({ speech }) => speech)) : null;
  }
}

export interface Segment { speech: Int16Array<ArrayBuffer>; text: string | null }

const secondsOf = (segments: readonly Segment[], rate: number) => segments.reduce((length, { speech }) => length + speech.length, 0) / rate;

export function closeSegments(segments: readonly Segment[], tail: Int16Array<ArrayBuffer> | null, rate: number): Segment[] {
  const all = tail ? [...segments, { speech: tail, text: null }] : [...segments];
  const merge = (from: number): Segment[] => [...all.slice(0, from), { speech: joinSpeech(all.slice(from).map(({ speech }) => speech)), text: null }];
  if (all.length < 2) return all;
  if (secondsOf(all, rate) <= WHOLE_SECONDS) return merge(0);
  if (tail && tail.length < SHORT_TAIL_SECONDS * rate && secondsOf(all.slice(-2), rate) <= WHOLE_SECONDS) return merge(all.length - 2);
  return all;
}

export function heardSoFar(segments: readonly Segment[]): string {
  const missing = segments.findIndex(({ text }) => text === null);
  return (missing < 0 ? segments : segments.slice(0, missing)).map(({ text }) => text?.trim()).filter(Boolean).join(' ');
}

export interface Place { before: string; after: string; written: string }

function spaced(left: string, right: string): string {
  if (!left || !right || /\s$/.test(left) || /^[\s,.;:!?)]/.test(right)) return `${left}${right}`;
  return `${left} ${right}`;
}

const composed = ({ before, after, written }: Place) => (written ? spaced(spaced(before, written), after) : `${before}${after}`);

export function openPlace(text: string, caret: number): Place {
  return { before: text.slice(0, caret), after: text.slice(caret), written: '' };
}

export function writeDictated(current: string, place: Place, heard: string): { text: string; caret: number; place: Place } {
  const own = current === composed(place) ? place : reopened(current, place);
  const next = { ...own, written: heard };
  return { text: composed(next), caret: heard ? spaced(next.before, heard).length : next.before.length, place: next };
}

function reopened(current: string, { written }: Place): Place {
  const at = written ? current.lastIndexOf(written) : -1;
  if (at < 0) return openPlace(current, current.length);
  return { before: current.slice(0, at), after: current.slice(at + written.length), written };
}
