import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { readTheme } from './theme-file.ts';

const INK = {
  name: 'Encre du soir',
  colors: { 'editor.background': '#1b1d2a', 'editor.foreground': '#d8dcec', 'sideBar.background': '#12141d', 'button.background': '#e0a458', descriptionForeground: '#9aa0b8' },
};

describe('a VS Code theme', () => {
  it('gives the six colors of a style', () => {
    assert.deepEqual(readTheme(JSON.stringify(INK), 'ink.json'), {
      name: 'Encre du soir',
      colors: { bg: '#12141d', surface: '#1b1d2a', border: '#323441', text: '#d8dcec', muted: '#9aa0b8', accent: '#e0a458' },
    });
  });

  it('is read with its comments, its last commas and the // of an address', () => {
    const text = '\uFEFF// made by hand\n{ "$schema": "vscode://schemas/color-theme", /* two\nlines */ "colors": { "editor.background": "#fff", "editor.foreground": "#222", // ink\n },\n}';
    const theme = readTheme(text, 'My Paper-color-theme.json');
    assert.equal(theme?.name, 'My Paper');
    assert.deepEqual([theme?.colors.surface, theme?.colors.text, theme?.colors.bg], ['#ffffff', '#222222', '#f2f2f2']);
  });

  it('lays a see-through color over the background, and leaves one that cannot be seen', () => {
    const colors = { ...INK.colors, 'button.background': '#1b1d2b', focusBorder: '#ffffff80', descriptionForeground: '#d8dcec10' };
    const theme = readTheme(JSON.stringify({ colors }), 'ink.json');
    assert.deepEqual([theme?.colors.accent, theme?.colors.muted], ['#8d8e95', '#8c909e']);
  });

  it('takes the color of the functions over buttons too dark to stand out, and calms a vivid secondary text', () => {
    const colors = { 'editor.background': '#011627', 'editor.foreground': '#dadada', 'button.background': '#7e57c2cc', 'activityBarBadge.background': '#44596b', 'tab.inactiveForeground': '#568ab5' };
    const tokenColors = [{ settings: { foreground: '#ffffff' } }, { scope: 'string, comment', settings: { foreground: '#ecc48d' } }, { scope: ['meta', 'entity.name.function'], settings: { foreground: '#82AAFF' } }];
    const theme = readTheme(JSON.stringify({ colors, tokenColors }), 'owl.json');
    assert.deepEqual([theme?.colors.accent, theme?.colors.muted], ['#82aaff', '#6d8ba4']);
    assert.equal(readTheme(JSON.stringify({ colors }), 'owl.json')?.colors.accent, '#654aa3', 'without them, the buttons');
  });

  it('is refused when it is something else', () => {
    for (const text of ['', 'null', '[]', '{}', '{"colors":[]}', '{"colors":{"editor.background":"red"}}', '{"name":"x","dependencies":{}}']) assert.equal(readTheme(text, 'x.json'), null, text);
  });

  it('keeps a name that fits', () => {
    assert.equal(readTheme(JSON.stringify({ ...INK, name: ` A  ${'long '.repeat(20)}` }), 'x.json')?.name.length, 30);
  });
});
