import { create } from 'zustand';
import { useSessions } from './sessions.ts';
import type { Preferences } from '../../shared/protocol.ts';
import { wallpaperName, wallpaperPath, type SavedWallpaper, type WallpaperVersion } from '../../shared/wallpapers.ts';
import { applyCurve, isLightPicture, lightOf, type Pixels, SOFT_WIDTH, soften, toneCurve, type WallpaperLight } from '../lib/wallpaper-light.ts';

export interface WallpaperLook { id: string; version: WallpaperVersion; opacity: number }
interface Prepared { key: string; sharp: string; soft: string; light: WallpaperLight }
interface Wallpaper { tried: WallpaperLook | null; shown: Prepared | null }

export const useWallpaper = create<Wallpaper>(() => ({ tried: null, shown: null }));

export const lookOf = ({ wallpaper, wallpaperVersion, panelOpacity }: Preferences): WallpaperLook => ({ id: wallpaper ?? '', version: wallpaperVersion ?? 'auto', opacity: panelOpacity ?? 100 });

export function wallpaperNow() {
  const { tried, shown } = useWallpaper.getState();
  return { shown, opacity: (tried ?? lookOf(useSessions.getState().preferences)).opacity };
}

const GRAIN = 3, LARGEST = 2560, SOFT_DRAWN = 1280;

async function pictureAt(address: string): Promise<HTMLImageElement> {
  const image = new Image();
  image.src = address;
  await image.decode();
  return image;
}

function drawn(image: CanvasImageSource, width: number, height: number) {
  const canvas = Object.assign(document.createElement('canvas'), { width, height });
  const pen = canvas.getContext('2d', { willReadFrequently: true })!;
  pen.imageSmoothingQuality = 'high';
  pen.drawImage(image, 0, 0, width, height);
  return { canvas, pen, pixels: pen.getImageData(0, 0, width, height) };
}

const addressOf = (canvas: HTMLCanvasElement) => new Promise<string>((resolve, reject) => canvas.toBlob((blob) => (blob ? resolve(URL.createObjectURL(blob)) : reject(new Error('no picture'))), 'image/jpeg', 0.95));

function softPicture(planes: Float32Array[], { width, height }: Pixels) {
  const canvas = Object.assign(document.createElement('canvas'), { width: SOFT_DRAWN, height: Math.round(SOFT_DRAWN * height / width) });
  const pen = canvas.getContext('2d')!, picture = pen.createImageData(canvas.width, canvas.height);
  for (let y = 0; y < canvas.height; y++) {
    const down = Math.max(0, Math.min(height - 1.001, (y + 0.5) * height / canvas.height - 0.5)), top = Math.floor(down), low = down - top;
    for (let x = 0; x < canvas.width; x++) {
      const across = Math.max(0, Math.min(width - 1.001, (x + 0.5) * width / canvas.width - 0.5)), left = Math.floor(across), right = across - left;
      const from = top * width + left, to = (y * canvas.width + x) * 4, grain = (Math.random() - 0.5) * GRAIN;
      for (let channel = 0; channel < 3; channel++) {
        const plane = planes[channel]!;
        picture.data[to + channel] = (plane[from]! * (1 - right) + plane[from + 1]! * right) * (1 - low) + (plane[from + width]! * (1 - right) + plane[from + width + 1]! * right) * low + grain;
      }
      picture.data[to + 3] = 255;
    }
  }
  pen.putImageData(picture, 0, 0);
  return addressOf(canvas);
}

async function prepare(address: string, darkTheme: boolean, key: string): Promise<Prepared> {
  const image = await pictureAt(address);
  const small = drawn(image, SOFT_WIDTH, Math.max(2, Math.round(SOFT_WIDTH * image.naturalHeight / image.naturalWidth))).pixels;
  let sharp = new URL(address, location.href).href;
  if (isLightPicture(small) === darkTheme) {
    const curve = toneCurve(darkTheme), scale = Math.min(1, LARGEST / image.naturalWidth);
    const whole = drawn(image, Math.round(image.naturalWidth * scale), Math.round(image.naturalHeight * scale));
    applyCurve(whole.pixels, curve);
    whole.pen.putImageData(whole.pixels, 0, 0);
    sharp = await addressOf(whole.canvas);
    applyCurve(small, curve);
  }
  const planes = soften(small);
  return { key, sharp, soft: await softPicture(planes, small), light: lightOf(small, planes) };
}

const forget = (prepared: Prepared | null) => { for (const address of prepared ? [prepared.sharp, prepared.soft] : []) if (address.startsWith('blob:')) URL.revokeObjectURL(address); };

let wanted = '';
export async function showWallpaper({ id, version }: WallpaperLook, darkTheme: boolean) {
  const address = id && wallpaperPath(id, version, darkTheme), key = id && `${address} ${darkTheme}`;
  if (wanted === key) return;
  wanted = key;
  const next = id ? await prepare(address, darkTheme, key).catch(() => null) : null;
  if (wanted !== key) { forget(next); return; }
  const before = useWallpaper.getState().shown;
  useWallpaper.setState({ shown: next });
  setTimeout(() => forget(before), 1000);
}

export async function sendWallpaper(file: File): Promise<SavedWallpaper | null> {
  const address = URL.createObjectURL(file);
  try {
    await pictureAt(address);
    const answer = await fetch('/wallpapers', { method: 'POST', body: file });
    if (!answer.ok) return null;
    const { id } = await answer.json() as { id: string };
    return { id, name: wallpaperName(file.name) };
  } catch {
    return null;
  } finally {
    URL.revokeObjectURL(address);
  }
}
