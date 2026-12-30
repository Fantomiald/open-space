import { contrast, hexOf, luminance, mix } from '../design/themes.ts';

type Rgb = [number, number, number];
export interface Pixels { width: number; height: number; data: Uint8ClampedArray }
export interface Ends { low: string; high: string }
export interface WallpaperLight { sharp: Ends; soft: Ends; detail: number }

export const SOFT_WIDTH = 480;
export const SOFT_FROM = 30;
const SOFT_RADIUS = 9, SATURATION = 1.4, EDGE = 0.01, TONE = 3;
const TEXT_RATIO = 8, BUSY_RATIO = 13, BUSY_DETAIL = 0.1, MOST_VEIL = 0.94, VEIL_STEP = 0.02;
const LUMA: Rgb = [0.2126, 0.7152, 0.0722];

export function isLightPicture({ data }: Pixels): boolean {
  let sum = 0;
  for (let at = 0; at < data.length; at += 4) sum += LUMA[0] * data[at]! + LUMA[1] * data[at + 1]! + LUMA[2] * data[at + 2]!;
  return sum / (data.length / 4) > 127.5;
}

export function toneCurve(darkTheme: boolean): Uint8ClampedArray {
  return Uint8ClampedArray.from({ length: 256 }, (_, value) => {
    const part = value / 255;
    return Math.round(255 * (darkTheme ? part ** TONE : 1 - (1 - part) ** TONE));
  });
}

export function applyCurve({ data }: Pixels, curve: Uint8ClampedArray) {
  for (let at = 0; at < data.length; at += 4) for (let channel = 0; channel < 3; channel++) data[at + channel] = curve[data[at + channel]!]!;
}

function spread(from: Float32Array, to: Float32Array, length: number, lines: number, step: number, stride: number) {
  const reach = SOFT_RADIUS, share = 1 / (reach * 2 + 1);
  for (let line = 0; line < lines; line++) {
    const start = line * stride, value = (at: number) => from[start + Math.max(0, Math.min(length - 1, at)) * step]!;
    let sum = 0;
    for (let at = -reach; at <= reach; at++) sum += value(at);
    for (let at = 0; at < length; at++) {
      to[start + at * step] = sum * share;
      sum += value(at + reach + 1) - value(at - reach);
    }
  }
}

export function soften({ width, height, data }: Pixels): Float32Array[] {
  const planes = [0, 1, 2].map((channel) => {
    let plane = new Float32Array(width * height), other = new Float32Array(width * height);
    for (let at = 0; at < plane.length; at++) plane[at] = data[at * 4 + channel]!;
    for (let pass = 0; pass < 3; pass++) {
      spread(plane, other, width, height, 1, width);
      [plane, other] = [other, plane];
      spread(plane, other, height, width, width, 1);
      [plane, other] = [other, plane];
    }
    return plane;
  });
  for (let at = 0; at < width * height; at++) {
    const grey = LUMA[0] * planes[0]![at]! + LUMA[1] * planes[1]![at]! + LUMA[2] * planes[2]![at]!;
    for (const plane of planes) plane[at] = Math.max(0, Math.min(255, grey + (plane[at]! - grey) * SATURATION));
  }
  return planes;
}

function endsOf(count: number, colorAt: (at: number) => Rgb): { ends: Ends; lights: number[] } {
  const colors = Array.from({ length: Math.ceil(count / 7) }, (_, at) => {
    const hex = hexOf(colorAt(at * 7));
    return { hex, light: luminance(hex) };
  });
  const lights = colors.map((color) => color.light);
  colors.sort((a, b) => a.light - b.light);
  const edge = Math.floor(colors.length * EDGE);
  return { ends: { low: colors[edge]!.hex, high: colors[colors.length - 1 - edge]!.hex }, lights };
}

export function lightOf({ data }: Pixels, soft: Float32Array[]): WallpaperLight {
  const count = data.length / 4;
  const sharp = endsOf(count, (at) => [data[at * 4]!, data[at * 4 + 1]!, data[at * 4 + 2]!]);
  const blurred = endsOf(count, (at) => [soft[0]![at]!, soft[1]![at]!, soft[2]![at]!]);
  const detail = sharp.lights.reduce((sum, light, at) => sum + Math.abs(light - blurred.lights[at]!), 0) / sharp.lights.length;
  return { sharp: sharp.ends, soft: blurred.ends, detail };
}

interface Surfaces { floor: string; nav: string; work: string; text: string }

export function veilOf(light: WallpaperLight | null, opacity: number, surfaces: Surfaces): { veil: number; grounds: string[] } {
  if (!light) return { veil: 0, grounds: [] };
  const soft = Math.min(1, opacity / SOFT_FROM);
  const ends = [mix(light.sharp.low, light.soft.low, soft), mix(light.sharp.high, light.soft.high, soft)];
  const seen = (veil: number) => [surfaces.nav, surfaces.work].flatMap((surface) => ends.map((end) => mix(mix(end, surfaces.floor, veil), surface, opacity / 100)));
  const ratio = TEXT_RATIO + (BUSY_RATIO - TEXT_RATIO) * Math.min(1, light.detail / BUSY_DETAIL) * (1 - soft);
  const reads = (veil: number) => seen(veil).every((ground) => contrast(surfaces.text, ground) >= ratio);
  let steps = 0;
  while (steps * VEIL_STEP < MOST_VEIL && !reads(steps * VEIL_STEP)) steps++;
  return { veil: steps * VEIL_STEP, grounds: opacity < 100 ? seen(steps * VEIL_STEP) : [] };
}
