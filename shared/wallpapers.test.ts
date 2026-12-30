import assert from 'node:assert/strict';
import { test } from 'node:test';
import { MAX_WALLPAPER_NAME, wallpaperName, wallpaperPath } from './wallpapers.ts';

test('a picture follows the theme unless one version was chosen', () => {
  assert.equal(wallpaperPath('halo', 'auto', true), '/backdrops/halo-dark.webp');
  assert.equal(wallpaperPath('halo', 'auto', false, true), '/backdrops/halo-light-small.webp');
  assert.equal(wallpaperPath('halo', 'light', true), '/backdrops/halo-light.webp');
  assert.equal(wallpaperPath('0123456789abcdef.png', 'light', true, true), '/wallpapers/0123456789abcdef.png');
});

test('a picture is named after its file', () => {
  assert.equal(wallpaperName(' The  sea.at night.jpeg'), 'The sea.at night');
  assert.equal(wallpaperName(`${'a'.repeat(60)}.png`).length, MAX_WALLPAPER_NAME);
});
