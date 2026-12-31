import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { WINDOW_STYLES } from '../../shared/protocol.ts';
import { badgesOf, contrast, PROVIDER_HUES, RATIOS, surfacesOf, THEMES, themeColors, themeOf, themeVariables, tintedOf } from './themes.ts';
import { BUILT_IN_CLIS } from '../../shared/providers.ts';

const worst = (color: string, grounds: string[]) => Math.min(...grounds.map((ground) => contrast(color, ground)));

const CUSTOM = {
  unreadable: { bg: '#101014', surface: '#1a1b26', border: '#20212c', text: '#3a3b46', muted: '#24252f', accent: '#30314a' },
  paper: { bg: '#f3efe6', surface: '#fbf8f1', border: '#e3dccb', text: '#5a5246', muted: '#d8d0bf', accent: '#b4532a' },
  neon: { bg: '#000000', surface: '#05000a', border: '#ff00ff', text: '#00ffcc', muted: '#002233', accent: '#ff00ff', more: { permission: '#331100', reply: '#003300' } },
};

const cases = [
  ...WINDOW_STYLES.filter((style) => style !== 'custom').map((style) => [style, THEMES[style]] as const),
  ...Object.entries(CUSTOM),
];

describe('every window style stays readable', () => {
  for (const [name, style] of cases) {
    it(name, () => {
      const colors = themeColors(style);
      const surfaces = surfacesOf(colors);
      assert.ok(worst(colors.text, surfaces) >= RATIOS.text, `text ${worst(colors.text, surfaces)}`);
      assert.ok(worst(colors.secondary, surfaces) >= 4.5, `secondary ${worst(colors.secondary, surfaces)}`);
      const tinted = tintedOf(surfaces, colors.text);
      assert.ok(worst(colors.muted, [...surfaces, ...tinted]) >= RATIOS.muted, `muted ${worst(colors.muted, [...surfaces, ...tinted])}`);
      assert.ok(worst(colors.faint, surfaces) >= RATIOS.faint, `faint ${worst(colors.faint, surfaces)}`);
      for (const [tone, { tone: color, soft }] of Object.entries(colors.tones)) {
        assert.ok(worst(color, [colors.floor, colors.work, colors.nav, colors.field, soft, ...badgesOf([colors.floor, colors.work, colors.nav, colors.field, colors.node], color)]) >= RATIOS.tone, `${tone} ${worst(color, [colors.work, soft])}`);
      }
      assert.ok(contrast(colors.accentText, colors.accent) >= 3, `accent text ${contrast(colors.accentText, colors.accent)}`);
      for (const [cli, color] of Object.entries(colors.providers)) {
        assert.ok(worst(color, [colors.floor, colors.work, colors.nav, colors.field, colors.node]) >= RATIOS.tone, `${cli} ${worst(color, [colors.floor, colors.work, colors.nav, colors.field, colors.node])}`);
      }
    });
  }
});

describe('the agents’ colours', () => {
  it('cover every agent of the registry, apart from the state tones', () => {
    assert.deepEqual([...PROVIDER_HUES].sort(), [...BUILT_IN_CLIS, 'custom'].sort());
    const colors = themeColors(THEMES.classic);
    const tones = Object.values(colors.tones).map(({ tone }) => tone);
    for (const color of Object.values(colors.providers)) assert.ok(!tones.includes(color), color);
  });
});

describe('the light style', () => {
  it('is light, with dark ink and soft shadows', () => {
    const variables = themeVariables(THEMES.light);
    assert.equal(variables['color-scheme'], 'light');
    assert.equal(variables['--ink'], '24 24 27');
    assert.notEqual(variables['--theme-floor'], '#ffffff');
  });
});

describe('a custom style', () => {
  it('moves every surface with its fields', () => {
    const before = themeVariables(THEMES.classic);
    const after = themeVariables({ ...THEMES.classic, bg: '#202040', surface: '#303060', border: '#505090' });
    for (const name of ['--theme-floor', '--theme-nav', '--theme-work', '--theme-head', '--theme-field', '--theme-canvas', '--theme-node', '--theme-edge']) {
      assert.notEqual(after[name], before[name], name);
    }
  });

  it('keeps the theme it was made from for the colours it does not set', () => {
    const edited = themeOf('nord', { ...THEMES.nord, bg: '#000000', more: undefined });
    assert.equal(edited.more?.permission, THEMES.nord.more?.permission);
    assert.equal(edited.bg, '#000000');
  });
});
