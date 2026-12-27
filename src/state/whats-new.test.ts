import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { existsSync, readFileSync } from 'node:fs';
import { captureOf, parseChangelog, RELEASES, releaseToShow } from './whats-new.ts';

const releases = ['1.31', '1.30', '1.29', '1.28', '1.27'];

describe('the "What\'s new" window', () => {
  it('tells the latest release up to the version running to someone who never saw it', () => {
    assert.equal(releaseToShow('1.30.1', null, releases), '1.30');
    assert.equal(releaseToShow('1.31.0', null, releases), '1.31');
  });

  it('tells only the latest release, even after several updates', () => {
    assert.equal(releaseToShow('1.31.0', '1.30.1', releases), '1.31');
    assert.equal(releaseToShow('1.31.2', '1.20.0', releases), '1.31');
  });

  it('stays closed on a patch of a release already seen, or on an older version', () => {
    assert.equal(releaseToShow('1.30.2', '1.30.0', releases), null);
    assert.equal(releaseToShow('1.29.0', '1.30.1', releases), null);
  });

  // the guard of a release (CLAUDE.md, « Sortir une version »): a new minor without its news would show nothing
  it('has the news of the version being released', () => {
    const { version } = JSON.parse(readFileSync(new URL('../../package.json', import.meta.url), 'utf8')) as { version: string };
    const [major, minor] = version.split('.').map(Number);
    const [newsMajor, newsMinor] = RELEASES[0].split('.').map(Number);
    assert.ok(major < newsMajor || (major === newsMajor && minor <= newsMinor),
      `Snowkite ${version} has no news: write its release in src/state/whats-new.ts, i18n showcase.whatsNew and WhatsNewDialog.tsx`);
  });

  it('has the capture of the latest release', () => {
    assert.ok(existsSync(new URL(`../../public${captureOf(RELEASES[0])}`, import.meta.url)),
      `Snowkite ${RELEASES[0]} has no capture: take one of its main change, with fake data, into public${captureOf(RELEASES[0])}`);
  });

  it('compares the numbers, not the text', () => {
    assert.equal(releaseToShow('1.10.0', '1.9.0', ['1.10', '1.9']), '1.10');
  });

  it('tells nothing for a version it cannot read, and the latest release for a seen version it cannot read', () => {
    assert.equal(releaseToShow('dev', null, releases), null);
    assert.equal(releaseToShow('1.30.0', 'x', releases), '1.30');
  });
});

describe('the changelog, as the history of the versions', () => {
  const text = ['# Versions', '', '## 1.31.1', '', '- Fixed `x`.', '', '## 1.31.0', '', '- One.', '  still one.', '- Two.', '', 'Came from someone:', '', '## 1.30.0', '', '- Old.'].join('\n');

  it('groups the versions by minor, the latest first', () => {
    assert.deepEqual(parseChangelog(text), [
      { minor: '1.31', patches: [{ version: '1.31.1', items: ['Fixed `x`.'] }, { version: '1.31.0', items: ['One. still one.', 'Two.', 'Came from someone:'] }] },
      { minor: '1.30', patches: [{ version: '1.30.0', items: ['Old.'] }] },
    ]);
  });

  it('leaves out the versions after the one running', () => {
    assert.deepEqual(parseChangelog(text, '1.30.2').map(({ minor }) => minor), ['1.30']);
  });

  it('reads the real changelog', () => {
    const minors = parseChangelog(readFileSync(new URL('../../CHANGELOG.md', import.meta.url), 'utf8'));
    assert.ok(minors.length > 1);
    assert.ok(minors.every(({ patches }) => patches.every(({ items }) => items.length > 0)));
  });
});
