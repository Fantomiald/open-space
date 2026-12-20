export const HOLD_MS = 400;
export const MAX_DICTATION_MS = 5 * 60_000;
export const WAVE_STEP_MS = 70;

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

export function installCommand(missing: readonly string[]): string {
  return `brew install ${missing.join(' ')}`;
}
