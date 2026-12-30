import assert from 'node:assert/strict';
import { test } from 'node:test';
import { contrast, mix, THEMES, themeColors } from '../design/themes.ts';
import { applyCurve, isLightPicture, lightOf, type Pixels, soften, toneCurve, veilOf } from './wallpaper-light.ts';

const WIDTH = 96, HEIGHT = 60;
function picture(colorAt: (x: number, y: number) => [number, number, number]): Pixels {
  const data = new Uint8ClampedArray(WIDTH * HEIGHT * 4);
  for (let at = 0; at < WIDTH * HEIGHT; at++) data.set([...colorAt(at % WIDTH, Math.floor(at / WIDTH)), 255], at * 4);
  return { width: WIDTH, height: HEIGHT, data };
}
const light = (shown: Pixels) => lightOf(shown, soften(shown));
const checks = () => picture((x, y) => ((x >> 2) + (y >> 2)) % 2 ? [255, 255, 255] : [0, 0, 0]);

test('text reads over any picture, in every style and at any opacity', () => {
  const pictures = [picture(() => [255, 255, 255]), picture(() => [0, 0, 0]), checks(), picture((x) => [x * 2, 40, 255 - x])];
  for (const shown of pictures.map(light)) {
    for (const [name, style] of Object.entries(THEMES)) {
      const surfaces = themeColors(style);
      for (const opacity of [0, 15, 30, 60, 99]) {
        const { grounds } = veilOf(shown, opacity, surfaces);
        const { text, muted } = themeColors(style, grounds);
        for (const ground of grounds) {
          assert.ok(contrast(text, ground) >= 4.5, `${name} at ${opacity}`);
          assert.ok(contrast(muted, ground) >= 4.5, `muted, ${name} at ${opacity}`);
        }
      }
    }
  }
});

test('opaque panels, or no picture, leave the colours of the style as they are', () => {
  assert.deepEqual(veilOf(light(checks()), 100, themeColors(THEMES.classic)).grounds, []);
  assert.deepEqual(veilOf(null, 0, themeColors(THEMES.classic)), { veil: 0, grounds: [] });
  assert.deepEqual(themeColors(THEMES.nord, []), themeColors(THEMES.nord));
});

test('a light picture on a dark theme keeps its colours under the veil', () => {
  const pale = () => picture((x) => (x < 48 ? [255, 195, 160] : [245, 244, 242]));
  const toned = pale();
  assert.ok(isLightPicture(toned));
  applyCurve(toned, toneCurve(true));
  const surfaces = themeColors(THEMES.classic);
  const colourOf = (shown: Pixels) => {
    const { veil } = veilOf(light(shown), 0, surfaces);
    const hex = mix(`#${[...shown.data.slice(0, 3)].map((part) => part.toString(16).padStart(2, '0')).join('')}`, surfaces.floor, veil);
    const parts = [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
    return (Math.max(...parts) - Math.min(...parts)) / Math.max(...parts);
  };
  assert.ok(colourOf(toned) > colourOf(pale()) * 1.5);
});
