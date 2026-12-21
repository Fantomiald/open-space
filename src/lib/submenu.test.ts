import assert from 'node:assert/strict';
import { it } from 'node:test';
import { menuPlace, submenuPlace } from './submenu.ts';

const view = { width: 1000, height: 800 };
const size = { width: 200, height: 150 };

it('opens a submenu on the right of its item when it fits', () => {
  assert.deepEqual(submenuPlace({ left: 300, right: 500, top: 100 }, size, view), { left: 504, top: 96, side: 'right' });
});

it('opens it on the left when the right edge of the window is too close', () => {
  assert.deepEqual(submenuPlace({ left: 600, right: 900, top: 100 }, size, view), { left: 396, top: 96, side: 'left' });
});

it('takes the side with more room and stays inside the window when neither side fits', () => {
  assert.deepEqual(submenuPlace({ left: 100, right: 300, top: 100 }, size, { width: 450, height: 800 }), { left: 246, top: 96, side: 'right' });
  assert.deepEqual(submenuPlace({ left: 150, right: 350, top: 100 }, size, { width: 450, height: 800 }), { left: 4, top: 96, side: 'left' });
});

it('raises it when it would pass the bottom of the window', () => {
  assert.equal(submenuPlace({ left: 300, right: 500, top: 750 }, size, view).top, 646);
});

it('opens a menu at the pointer, on its left near the right edge, raised near the bottom', () => {
  const menu = { width: 200, height: 300 }, screen = { width: 1000, height: 800 };
  assert.deepEqual(menuPlace({ x: 100, y: 50 }, menu, screen), { left: 100, top: 50 });
  assert.deepEqual(menuPlace({ x: 950, y: 50 }, menu, screen), { left: 750, top: 50 });
  assert.deepEqual(menuPlace({ x: 100, y: 700 }, menu, screen), { left: 100, top: 492 });
  assert.deepEqual(menuPlace({ x: 150, y: 700 }, menu, { width: 300, height: 200 }), { left: 8, top: 8 });
});
