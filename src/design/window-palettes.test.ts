import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { THEMES, themeVariables, type BuiltInStyle } from './themes.ts';
import { PALETTE_VARIABLES, paletteOf, plainColor, WINDOW_PALETTES, type WindowPalette } from './window-palettes.ts';

const COLOR = /^(#[0-9a-f]{6}|rgba\(\d+, \d+, \d+, [\d.]+\))$/;

describe('the window styles for the native app', () => {
  it('give every built-in style, each color as the page computes it, in a form any client reads', () => {
    assert.deepEqual(Object.keys(WINDOW_PALETTES).sort(), Object.keys(THEMES).sort());
    for (const style of Object.keys(THEMES) as BuiltInStyle[]) {
      const variables = themeVariables(THEMES[style]);
      for (const [key, variable] of Object.entries(PALETTE_VARIABLES) as [keyof WindowPalette, string][]) {
        const color = WINDOW_PALETTES[style][key];
        assert.equal(color, plainColor(variables[variable] ?? ''), `${style} ${key}`);
        assert.match(color, COLOR, `${style} ${key}`);
      }
    }
  });

  it('writes rgb with a slash as rgba, and leaves anything else', () => {
    assert.equal(plainColor('rgb(232 233 238 / 0.16)'), 'rgba(232, 233, 238, 0.16)');
    assert.equal(plainColor('#112233'), '#112233');
  });

  it('shows a retouched style, the saved style picked, and the classic one for anything unknown', () => {
    const colors = { bg: '#101010', surface: '#202020', border: '#303030', text: '#f0f0f0', muted: '#909090', accent: '#ff8800' };
    const retouched = paletteOf({ windowStyle: 'terminal', styleOverrides: { terminal: colors } });
    assert.equal(retouched.bg, '#101010');
    assert.match(retouched.accentSoft, /^rgba\(255, 136, 0, /);
    assert.equal(paletteOf({ windowStyle: 'custom', customStyles: [{ id: 'mine', name: 'Mine', colors }], customStyleId: 'mine' }).accent, '#ff8800');
    assert.deepEqual(paletteOf({ windowStyle: 'custom', customStyles: [], customStyleId: 'gone' }), WINDOW_PALETTES.classic);
    assert.deepEqual(paletteOf({ windowStyle: 'dracula' }), WINDOW_PALETTES.dracula);
  });
});
