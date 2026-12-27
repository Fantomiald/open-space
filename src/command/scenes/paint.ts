import type { Banner } from '../../../shared/app-preferences.ts';
import { readPreference } from '../../lib/preferences.ts';
import type { BannerScene } from './grid.ts';
import { KiteScene } from './kite.ts';
import { TrainScene } from './train.ts';

export type PaintedBanner = Exclude<Banner, 'aquarium'>;
export const KITE_BEST = 'kiteBest';
const SEED = 7;

export const createScene = (banner: PaintedBanner): BannerScene => {
  if (banner === 'train') return new TrainScene(SEED);
  return new KiteScene(SEED, readPreference(KITE_BEST, 0));
};

export function fit(canvas: HTMLCanvasElement, scene: BannerScene, cssWidth: number) {
  const width = Math.ceil(cssWidth / scene.pixel);
  if (width === scene.grid.width) return;
  scene.resize(width);
  canvas.width = width;
  canvas.height = scene.grid.height;
  canvas.style.width = `${width * scene.pixel}px`;
  canvas.style.height = `${scene.grid.height * scene.pixel}px`;
}

export function show(canvas: HTMLCanvasElement, { grid }: BannerScene) {
  if (grid.width) canvas.getContext('2d', { alpha: false })!.putImageData(new ImageData(grid.data, grid.width, grid.height), 0, 0);
}
