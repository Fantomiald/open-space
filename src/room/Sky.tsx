import { useEffect, useRef, useState } from 'react';
import type { Festival } from '../../shared/festivals.ts';
import { useSessions } from '../state/sessions.ts';
import { useReducedMotion } from '../lib/motion.ts';
import { currentHour, lightingAt } from './lighting.ts';
import { SKY_PIXEL, frostChanged, paintClouds, paintSky, paintSkyFestival, skyIsBusy } from './sky.ts';
import { DRESS_EVENT, isDressed, themeKit, themedLighting } from './themes/index.ts';
import { onTick, ticksIn } from './tick.ts';

/** How often what moves in the sky moves on: the clouds go a sky pixel a second at most, snow and fireworks need more. */
const CLOUD_MS = 1000;
const FESTIVAL_MS = 100;
/** CSS pixels per pixel of the frost, and how often it follows what moves behind the panes. */
const FROST_PIXEL = 12;
const FROST_MS = 1000;
const FROST_IDLE_MS = 8000;
const RESIZE_SETTLE_MS = 200;
const FROST_EVENT = 'cp:frost';

/** The frost follows at once what was just moved behind the panes (the room), rather than within FROST_MS. */
export const refreshFrost = () => window.dispatchEvent(new Event(FROST_EVENT));

/**
 * The sky behind the page, at the room's hour (or the hour being tried): painted again each quarter of an hour; its
 * clouds (and the festival's snow or fireworks) move on a layer of their own, still when the tab is hidden or the
 * system asks for less motion.
 */
export function Sky({ festival }: { festival: Festival | null }) {
  const still = useReducedMotion(useSessions((s) => s.preferences.reduceMotion));
  const sky = useRef<HTMLCanvasElement>(null);
  const moving = useRef<HTMLCanvasElement>(null);
  const previewHour = useSessions((s) => s.preview.hour);
  // a room in its own dress (the automatons' server room) brings its own sky: painted again when it comes or goes
  const [dress, setDress] = useState(0);
  useEffect(() => {
    const changed = () => setDress((count) => count + 1);
    window.addEventListener(DRESS_EVENT, changed);
    return () => window.removeEventListener(DRESS_EVENT, changed);
  }, []);
  useEffect(() => {
    const back = sky.current!, front = moving.current!;
    let painted = '';
    let lighting = themedLighting(lightingAt(previewHour ?? currentHour()));
    const move = () => {
      const context = front.getContext('2d')!;
      const seconds = still ? 0 : Date.now() / 1000;
      const kit = themeKit();
      if (kit?.paintSkyMotion) kit.paintSkyMotion(context, front.width, front.height, seconds, lighting);
      else if (!kit?.paintSky) paintClouds(context, front.width, front.height, lighting, seconds);
      else context.clearRect(0, 0, front.width, front.height);
      if (!still && !isDressed()) paintSkyFestival(context, front.width, front.height, festival, lighting, seconds);
    };
    const paint = () => {
      const hour = previewHour ?? currentHour();
      const width = Math.ceil(window.innerWidth / SKY_PIXEL), height = Math.ceil(window.innerHeight / SKY_PIXEL);
      const key = `${width}x${height}@${Math.round(hour * 4)}`;
      if (key === painted) return;
      painted = key;
      lighting = themedLighting(lightingAt(hour));
      for (const canvas of [back, front]) { canvas.width = width; canvas.height = height; }
      (themeKit()?.paintSky ?? paintSky)(back.getContext('2d')!, width, height, lighting);
      move();
    };
    paint();
    const hourly = window.setInterval(paint, 60_000);
    const stopFrames = still ? undefined : onTick(() => { if (!document.hidden) move(); }, ticksIn(skyIsBusy(festival) && !isDressed() ? FESTIVAL_MS : themeKit()?.skyFrameMs ?? CLOUD_MS));
    window.addEventListener('resize', paint);
    return () => { window.clearInterval(hourly); stopFrames?.(); window.removeEventListener('resize', paint); };
  }, [previewHour, festival, still, dress]);
  useEffect(() => frost([sky.current!, moving.current!]), []);
  return <><canvas ref={sky} className="cp-sky" /><canvas ref={moving} className="cp-sky" /></>;
}

/**
 * The frost of the glass panes (--frost, see --glass-surface in tokens.css): the sky and the rooms behind the panes,
 * blurred into an image of a pixel per FROST_PIXEL, smoothed back up by the browser. Looked at again every FROST_MS
 * while the window has the focus (FROST_IDLE_MS without it), and replaced only when it changed; the next image is
 * decoded before it replaces the last one, so no frame goes without.
 */
function frost(skies: readonly HTMLCanvasElement[]) {
  const root = document.documentElement;
  const sharp = document.createElement('canvas'), blurred = document.createElement('canvas'), sample = document.createElement('canvas');
  let shown: string | null = null, shownPixels: Uint8ClampedArray | null = null, waiting = false, again = false, updatedAt = 0, settling: number | undefined;
  const update = () => {
    if (waiting) again = true;
    if (document.hidden || waiting) return;
    updatedAt = Date.now();
    const width = Math.ceil(window.innerWidth / FROST_PIXEL), height = Math.ceil(window.innerHeight / FROST_PIXEL);
    for (const canvas of [sharp, blurred, sample]) if (canvas.width !== width || canvas.height !== height) { canvas.width = width; canvas.height = height; }
    const context = sharp.getContext('2d')!;
    context.imageSmoothingQuality = 'high';
    for (const canvas of skies) context.drawImage(canvas, 0, 0, width, height);
    for (const room of document.querySelectorAll<HTMLCanvasElement>('.cp-room__canvas')) {
      const stage = (room.closest('.cp-room__stage') ?? room).getBoundingClientRect(), box = room.getBoundingClientRect();
      if (!stage.width) continue;
      context.save();
      context.beginPath();
      context.rect(stage.left / FROST_PIXEL, stage.top / FROST_PIXEL, stage.width / FROST_PIXEL, stage.height / FROST_PIXEL);
      context.clip();
      context.drawImage(room, box.left / FROST_PIXEL, box.top / FROST_PIXEL, box.width / FROST_PIXEL, box.height / FROST_PIXEL);
      context.restore();
    }
    const sampler = sample.getContext('2d', { willReadFrequently: true })!;
    sampler.clearRect(0, 0, width, height);
    sampler.drawImage(sharp, 0, 0);
    const pixels = sampler.getImageData(0, 0, width, height).data;
    if (!frostChanged(shownPixels, pixels)) return;
    // the sharp image under the blurred one: the blur fades out at the edges, the sharp one fills in
    const glass = blurred.getContext('2d')!;
    glass.drawImage(sharp, 0, 0);
    glass.filter = 'blur(2px) saturate(1.6)';
    glass.drawImage(sharp, 0, 0);
    glass.filter = 'none';
    waiting = true;
    blurred.toBlob((blob) => {
      if (!blob) { waiting = false; return; }
      const url = URL.createObjectURL(blob);
      const image = new Image();
      image.src = url;
      image.decode().then(() => {
        root.style.setProperty('--frost', `url(${url})`);
        if (shown) URL.revokeObjectURL(shown);
        shown = url;
        shownPixels = pixels;
      }, () => URL.revokeObjectURL(url)).finally(() => {
        waiting = false;
        if (again) { again = false; update(); }
      });
    });
  };
  const tick = () => { if (document.hasFocus() || Date.now() - updatedAt >= FROST_IDLE_MS) update(); };
  update();
  const timer = window.setInterval(tick, FROST_MS);
  const resized = () => { window.clearTimeout(settling); settling = window.setTimeout(update, RESIZE_SETTLE_MS); };
  window.addEventListener('resize', resized);
  window.addEventListener('focus', update);
  window.addEventListener(FROST_EVENT, update);
  return () => {
    window.clearInterval(timer);
    window.clearTimeout(settling);
    window.removeEventListener('resize', resized);
    window.removeEventListener('focus', update);
    window.removeEventListener(FROST_EVENT, update);
    root.style.removeProperty('--frost');
    if (shown) URL.revokeObjectURL(shown);
  };
}
