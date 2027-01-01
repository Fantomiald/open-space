import assert from 'node:assert/strict';
import test from 'node:test';
import { TOOL_LOGOS } from '../../shared/tool-logos.ts';
import { PAINTED, toolMarkStyle } from './tool-mark.ts';

const light = (hex: string) => {
  const [red, green, blue] = [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16) / 255).map((part) => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue + 0.05;
};
const contrast = (one: string, other: string) => Math.max(light(one), light(other)) / Math.min(light(one), light(other));

test('a logo painted in the tint of its brand is seen on a dark and on a light ground', () => {
  for (const logo of PAINTED) for (const ground of ['#1a1d24', '#ffffff']) assert.ok(contrast(TOOL_LOGOS[logo] ?? '', ground) >= 3, `${logo} on ${ground}`);
});

test('a black and white brand keeps the colour of the text', () => {
  for (const logo of ['github', 'vercel', 'notion', 'openai']) assert.equal(toolMarkStyle(logo, '')['--mark-ink'], undefined);
  assert.equal(toolMarkStyle('sentry', '')['--mark-ink'], '#8f6bff');
});
