import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { appHeight, appShift, keyboardOpen } from './viewport.ts';

describe('appHeight', () => {
  it('follows the visual viewport, so the page grows back when the keyboard closes', () => {
    assert.equal(appHeight({ height: 520, scale: 1 }, 844), 520);
    assert.equal(appHeight({ height: 844, scale: 1 }, 520), 844);
  });

  it('does not shrink the page when the user pinch-zooms', () => {
    assert.equal(appHeight({ height: 422, scale: 2 }, 844), 844);
  });

  it('falls back on the window when the browser has no visual viewport', () => {
    assert.equal(appHeight(null, 844.4), 844);
  });
});

describe('appShift', () => {
  it('moves the page to the view the browser panned and scrolled down to, both at once', () => {
    assert.equal(appShift({ offsetTop: 210, scale: 1 }, 0, true), 210);
    assert.equal(appShift({ offsetTop: 120, scale: 1 }, 90, true), 210);
  });

  it('leaves a page that scrolls on its own, or a pinch-zoomed view, where they are', () => {
    assert.equal(appShift({ offsetTop: 210, scale: 1 }, 40, false), 0);
    assert.equal(appShift({ offsetTop: 210, scale: 2 }, 0, true), 0);
  });
});

describe('keyboardOpen', () => {
  it('sees the keyboard when the visual viewport is much shorter than the window', () => {
    assert.equal(keyboardOpen(400, 844), true);
    assert.equal(keyboardOpen(800, 844), false);
  });
});
