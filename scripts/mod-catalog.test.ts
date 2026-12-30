import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, it } from 'node:test';
import vm from 'node:vm';
import { LANGUAGES } from '../shared/i18n.ts';
import { readCatalogMod } from '../shared/mods.ts';

const CATALOG = path.join(import.meta.dirname, '..', 'public', 'mod-catalog');
const read = (...parts: string[]) => readFileSync(path.join(CATALOG, ...parts), 'utf8');
const mods = readdirSync(CATALOG, { withFileTypes: true }).filter((entry) => entry.isDirectory()).map((entry) => entry.name);

/** What a page's `const NAME = { … };` holds. */
function constantOf(page: string, name: string): unknown {
  const start = page.indexOf(`const ${name} = {`);
  const end = /^\s*\};$/m.exec(page.slice(start));
  return start < 0 || !end ? null : vm.runInNewContext(`(${page.slice(start + `const ${name} = `.length, start + end.index + end[0].length - 1)})`);
}
const shapeOf = (value: unknown): unknown => (value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([key, each]) => [key, shapeOf(each)]).sort()) : typeof value);

describe('the catalogue of mods', () => {
  it('ships mods whose manifest reads, with a page and no example data', () => {
    assert.ok(mods.length);
    for (const id of mods) {
      const entry = readCatalogMod(JSON.parse(read(id, 'mod.json')), id);
      assert.ok(entry, id);
      for (const language of LANGUAGES) {
        assert.ok(entry.description[language], `${id}: described in ${language}`);
        for (const need of entry.env) assert.ok(need.label[language], `${id}: ${need.name} explained in ${language}`);
      }
      for (const language of LANGUAGES) assert.ok(existsSync(path.join(CATALOG, id, `preview.${language}.webp`)), `${id}: shown in ${language}`);
      const page = read(id, 'index.html');
      assert.match(page, /\/mod-kit\/kit\.js/, id);
      for (const file of readdirSync(path.join(CATALOG, id)).filter((name) => /\.(html|js|json)$/.test(name))) assert.doesNotMatch(read(id, file), /maquette|mockup/i, `${id}/${file}`);
    }
  });

  it('says the same things in French and in English', () => {
    for (const id of mods) {
      const words = constantOf(read(id, 'index.html'), 'WORDS') as { fr?: unknown; en?: unknown } | null;
      if (words) assert.deepEqual(shapeOf(words.fr), shapeOf(words.en), id);
    }
  });

  it('shows Jira and Linear on the same page: only what speaks to the service differs', () => {
    assert.equal(read('jira', 'index.html'), read('linear', 'index.html'));
    assert.notEqual(read('jira', 'source.js'), read('linear', 'source.js'));
  });

  it('shows GitHub and GitLab on the same page: only the words of each forge differ', () => {
    assert.equal(read('github', 'index.html'), read('gitlab', 'index.html'));
    const wordsOf = (id: string) => (constantOf(read(id, 'source.js'), 'source') as { words: { fr: object; en: object } }).words;
    for (const id of ['github', 'gitlab']) assert.deepEqual(shapeOf(wordsOf(id).fr), shapeOf(wordsOf(id).en), id);
    assert.deepEqual(shapeOf(wordsOf('github')), shapeOf(wordsOf('gitlab')));
  });
});
