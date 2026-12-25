import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { LANGUAGES } from '../../shared/i18n.ts';
import { MOD_ICONS } from '../../shared/mods.ts';
import { TOOL_LOGOS } from '../../shared/tool-logos.ts';
import { cellReached, iconLabel, iconsNamed, logoLabel, logosNamed } from './mod-icon-search.ts';

describe('the search of the mod icons', () => {
  it('gives each icon a label of its own in each language', () => {
    for (const language of LANGUAGES) {
      const labels = MOD_ICONS.map((name) => iconLabel(name, language));
      for (const [at, label] of labels.entries()) assert.ok(label, `${MOD_ICONS[at]} has no label in ${language}`);
      assert.deepEqual(labels.filter((label, at) => labels.indexOf(label) !== at), [], `labels given twice in ${language}`);
    }
  });

  it('finds an icon by what people call it, in French or in English', () => {
    const expected = {
      facture: 'receipt', branche: 'branch', argent: 'coins', maison: 'home', calendrier: 'calendar',
      invoice: 'receipt', money: 'coins', email: 'mail', settings: 'wrench', 'pull request': 'pull-request',
    } as const;
    for (const [asked, icon] of Object.entries(expected)) assert.ok(iconsNamed(asked).includes(icon), `${asked} does not find ${icon}`);
    for (const icon of ['branch', 'merge', 'commit', 'pull-request'] as const) assert.ok(iconsNamed('git').includes(icon), `git does not find ${icon}`);
  });

  it('ignores case, accents, hyphens, spaces and a plural', () => {
    for (const asked of ['pull request', 'Pull-Request', 'PULLREQUEST', ' pull  requests ']) assert.ok(iconsNamed(asked).includes('pull-request'), asked);
    for (const asked of ['écran', 'ecran', 'ÉCRANS']) assert.ok(iconsNamed(asked).includes('monitor'), asked);
  });

  it('still finds each icon by the name an agent writes', () => {
    for (const name of MOD_ICONS) assert.ok(iconsNamed(name).includes(name), name);
  });

  it('gives everything for an empty search and nothing for an unknown word', () => {
    assert.deepEqual(iconsNamed(' '), [...MOD_ICONS]);
    assert.equal(logosNamed(' ').length, Object.keys(TOOL_LOGOS).length);
    for (const asked of ['zzzz', '???']) assert.deepEqual([...iconsNamed(asked), ...logosNamed(asked)], [], asked);
  });

  it('names the logos as their makers write them, and finds them that way', () => {
    assert.equal(logoLabel('googleanalytics'), 'Google Analytics');
    assert.equal(logoLabel('slack'), 'Slack');
    for (const asked of ['Google Analytics', 'google-analytics', 'analytics']) assert.ok(logosNamed(asked).includes('googleanalytics'), asked);
    assert.deepEqual(logosNamed('jira'), ['atlassian']);
  });
});

describe('the arrows in the grid of the mod icons', () => {
  const row = (top: number, count: number) => Array.from({ length: count }, (_, column) => ({ top, left: column * 40 }));
  const cells = [...row(0, 4), ...row(40, 2), ...row(110, 4)];

  it('goes one cell aside, from the last one back to the first', () => {
    assert.equal(cellReached('ArrowRight', 1, cells), 2);
    assert.equal(cellReached('ArrowLeft', 1, cells), 0);
    assert.equal(cellReached('ArrowRight', 9, cells), 0);
    assert.equal(cellReached('ArrowLeft', 0, cells), 9);
  });

  it('goes to the row below or above, the nearest cell of a shorter one, and stays at the edge', () => {
    assert.equal(cellReached('ArrowDown', 1, cells), 5);
    assert.equal(cellReached('ArrowDown', 3, cells), 5);
    assert.equal(cellReached('ArrowDown', 5, cells), 7);
    assert.equal(cellReached('ArrowUp', 9, cells), 5);
    assert.equal(cellReached('ArrowUp', 2, cells), 2);
    assert.equal(cellReached('ArrowDown', 8, cells), 8);
  });

  it('goes to both ends, and leaves the other keys alone', () => {
    assert.equal(cellReached('Home', 5, cells), 0);
    assert.equal(cellReached('End', 5, cells), 9);
    assert.equal(cellReached('Tab', 5, cells), null);
  });
});
