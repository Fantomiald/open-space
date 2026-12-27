export type DictationProblem = 'network' | 'disk' | 'damaged' | 'node';

export type DictationModel =
  | { state: 'missing'; total: number; canInstall: boolean; problem?: DictationProblem }
  | { state: 'installing'; total: number; canInstall: boolean; received: number }
  | { state: 'ready' };

export const speechType = (rate: number) => `audio/l16;rate=${rate}`;

export function speechRate(contentType: string | undefined): number | null {
  const rate = Number(/^audio\/l16;rate=(\d{4,6})$/.exec(contentType ?? '')?.[1]);
  return rate >= 8000 && rate <= 192_000 ? rate : null;
}
