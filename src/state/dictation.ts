export const DICTATION_LEVELS = 4;
export const HOLD_MS = 400;
export const MAX_DICTATION_MS = 5 * 60_000;

export function loudness(samples: ArrayLike<number>): number {
  if (!samples.length) return 0;
  let sum = 0;
  for (let index = 0; index < samples.length; index++) sum += samples[index] * samples[index];
  return Math.sqrt(sum / samples.length);
}

export function levelOf(rms: number): number {
  if (rms < 0.01) return 0;
  return Math.min(DICTATION_LEVELS, 1 + Math.floor(Math.log2(rms / 0.01) / 1.5));
}

export function withDictated(current: string, dictated: string): string {
  const text = dictated.trim();
  if (!text) return current;
  if (current === '' || /\s$/.test(current)) return `${current}${text}`;
  return `${current} ${text}`;
}

export function elapsedLabel(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}
