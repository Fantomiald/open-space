import { MEETING, OFFICE } from '../../shared/room-layout.ts';
import { paintBackdrop, paintWallItems } from './backdrop.ts';
import { Floor } from './floor.ts';
import { CANVAS_HEIGHT, CANVAS_WIDTH } from './geometry.ts';
import { lightingAt } from './lighting.ts';
import { furnitureDepth, pixelFurniture } from './pixel-furniture.ts';
import { themedLighting } from './themes/index.ts';

export type ThumbnailRoom = 'office' | 'team';

const SIZE = { width: 288, height: 192 };
const NOON = 12;
const drawn = new Map<string, string>();

export function roomThumbnail(room: ThumbnailRoom, theme: string): string {
  const key = `${room}:${theme}`;
  const known = drawn.get(key);
  if (known) return known;
  const { layout } = room === 'office' ? new Floor(OFFICE, null, true, true) : new Floor(MEETING);
  const full = document.createElement('canvas');
  full.width = CANVAS_WIDTH;
  full.height = CANVAS_HEIGHT;
  const context = full.getContext('2d')!;
  context.imageSmoothingEnabled = false;
  context.drawImage(paintBackdrop(layout, null, 'office'), 0, 0, CANVAS_WIDTH, CANVAS_HEIGHT);
  context.drawImage(paintWallItems(layout, themedLighting(lightingAt(NOON)), NOON, null), 0, 0, CANVAS_WIDTH, CANVAS_HEIGHT);
  const furniture = pixelFurniture();
  for (const piece of [...layout.furniture].sort((a, b) => furnitureDepth(a) - furnitureDepth(b))) furniture.draw(context, piece);
  const small = document.createElement('canvas');
  small.width = SIZE.width;
  small.height = SIZE.height;
  const scaled = small.getContext('2d')!;
  scaled.imageSmoothingQuality = 'high';
  const cropped = CANVAS_WIDTH * SIZE.height / SIZE.width;
  scaled.drawImage(full, 0, (CANVAS_HEIGHT - cropped) / 2, CANVAS_WIDTH, cropped, 0, 0, SIZE.width, SIZE.height);
  const url = small.toDataURL();
  drawn.set(key, url);
  return url;
}
