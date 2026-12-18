import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { paletteOf, plainColor, WINDOW_PALETTES, type BuiltInStyle, type WindowPalette } from './window-palettes.ts';

const css = readFileSync(new URL('./tokens.css', import.meta.url), 'utf8');

const VARIABLES: Record<keyof WindowPalette, string> = {
  bg: '--color-bg', surface: '--color-surface', raised: '--color-surface-raised', sunken: '--color-surface-sunken',
  border: '--color-border', borderStrong: '--color-border-strong', text: '--color-text', muted: '--color-text-muted',
  accent: '--color-accent', accentText: '--color-accent-text', accentSoft: '--color-accent-soft',
  permission: '--tone-permission', permissionSoft: '--tone-permission-soft', reply: '--tone-reply', work: '--tone-work',
  error: '--tone-error', bubbleMine: '--bubble-mine',
};

function block(selector: string): Record<string, string> {
  const start = css.indexOf(selector);
  if (start < 0) return {};
  const body = css.slice(css.indexOf('{', start) + 1, css.indexOf('\n}', start));
  return Object.fromEntries([...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((match) => [match[1]!, match[2]!.trim()]));
}

describe('the window styles for the native app', () => {
  it('say what tokens.css says, style by style', () => {
    const root = block(':root {');
    for (const style of Object.keys(WINDOW_PALETTES) as BuiltInStyle[]) {
      const own = style === 'classic' ? {} : block(`:root[data-window-style='${style}']`);
      for (const [key, variable] of Object.entries(VARIABLES) as [keyof WindowPalette, string][]) {
        assert.equal(WINDOW_PALETTES[style][key], plainColor(own[variable] ?? root[variable] ?? ''), `${style} ${key}`);
      }
    }
  });

  it('shows a retouched style, the saved style picked, and the classic one for anything unknown', () => {
    const colors = { bg: '#101010', surface: '#202020', border: '#303030', text: '#f0f0f0', muted: '#909090', accent: '#ff8800' };
    const retouched = paletteOf({ windowStyle: 'terminal', styleOverrides: { terminal: colors } });
    assert.equal(retouched.bg, '#101010');
    assert.equal(retouched.permission, WINDOW_PALETTES.terminal.permission);
    assert.match(retouched.accentSoft, /^rgba\(255, 136, 0, /);
    assert.equal(paletteOf({ windowStyle: 'custom', customStyles: [{ id: 'mine', name: 'Mine', colors }], customStyleId: 'mine' }).accent, '#ff8800');
    assert.deepEqual(paletteOf({ windowStyle: 'custom', customStyles: [], customStyleId: 'gone' }), WINDOW_PALETTES.classic);
    assert.deepEqual(paletteOf({ windowStyle: 'dracula' }), WINDOW_PALETTES.dracula);
  });
});
