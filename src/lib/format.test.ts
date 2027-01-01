import assert from 'node:assert/strict';
import { it } from 'node:test';
import { isAbsolutePath } from '../../shared/paths.ts';
import { folderName, formatClock, formatShortCount, homeRelative, plainText, setClockFormat, shortPath, splitPath, withoutTrailingSeparator } from './format.ts';
import { setLanguage } from '../i18n/index.ts';
import { matchFolders } from '../state/folders.ts';

it('accepts drive and UNC roots, including a drive root, and rejects relative Windows paths', () => {
  for (const folder of ['C:\\', 'D:\\My Projects', 'D:/code', '\\\\server\\share', '/home/me']) assert.ok(isAbsolutePath(folder), folder);
  for (const folder of ['C:relative', 'code', '\\relative', '']) assert.ok(!isAbsolutePath(folder), folder);
});

it('shows and searches Windows folders with spaces and either separator', () => {
  assert.equal(folderName('D:\\My Projects\\garden'), 'garden');
  assert.deepEqual(splitPath('D:\\code\\app.ts'), { folder: 'D:\\code\\', name: 'app.ts' });
  assert.equal(homeRelative('C:\\Users\\Ada\\code\\garden'), 'C:\\Users\\Ada\\code\\garden');
  assert.equal(homeRelative('C:/Users/Ada/Journal'), 'C:\\Users\\Ada\\Journal');
  assert.equal(homeRelative('\\\\server\\share\\notes'), '\\\\server\\share\\notes');
  assert.equal(homeRelative('/Users/Ada/Journal'), '~/Journal');
  assert.equal(shortPath('/Users/Ada/Journal'), '~/Journal');
  assert.equal(shortPath('/Users/Ada/work/shop/api'), '…/shop/api');
  assert.equal(shortPath('C:/Users/Ada/code/garden'), '…\\code\\garden');
  assert.deepEqual(matchFolders(['D:\\code\\garden', 'D:\\code\\garden-web'], 'd:/code/garden'), ['D:\\code\\garden', 'D:\\code\\garden-web']);
});

it('drops the separator ending a parent folder, except for a root', () => {
  assert.equal(withoutTrailingSeparator('D:\\Projets\\'), 'D:\\Projets');
  assert.equal(withoutTrailingSeparator('~/code/'), '~/code');
  assert.equal(withoutTrailingSeparator('~/'), '~');
  assert.equal(withoutTrailingSeparator('C:\\'), 'C:\\');
  assert.equal(withoutTrailingSeparator('/'), '/');
});

it('writes a time of day as the user chose, also after the language or the time format changed', () => {
  const at = new Date(2026, 11, 10, 14, 5).getTime();
  setLanguage('en');
  setClockFormat('12h');
  assert.match(formatClock(at), /^02:05\s?PM$/);
  setClockFormat('24h');
  assert.equal(formatClock(at), '14:05');
  setLanguage('fr');
  setClockFormat('auto');
  assert.equal(formatClock(at), new Date(at).toLocaleTimeString('fr', { hour: '2-digit', minute: '2-digit' }));
});

it('shows a message preview without its markdown marks', () => {
  assert.equal(plainText('Fait : `leo.txt` contient **BONJOUR**'), 'Fait : leo.txt contient BONJOUR');
  assert.equal(plainText('## Bilan\n- [la PR](https://example.com) est ~~fermée~~ ouverte'), 'Bilan la PR est fermée ouverte');
  assert.equal(plainText('2 * 3 = 6'), '2 * 3 = 6');
});

it('shortens a count for a chip, cut and never rounded up', () => {
  setLanguage('en');
  assert.deepEqual([0, 999, 1000, 1999, 2027, 9999, 11_402, 999_999, 1_250_000].map(formatShortCount), ['0', '999', '1k', '1.9k', '2k', '9.9k', '11k', '999k', '1.2M']);
  setLanguage('fr');
  assert.equal(formatShortCount(1402), '1,4k');
});
