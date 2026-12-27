import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

// An installed server has no Node.js: a text may name npm only after the command that works there.
for (const language of ['en', 'fr']) {
  test(`${language}: a text that names an npm command names snowkite-server first`, () => {
    const folder = new URL(`./${language}/`, import.meta.url);
    const wrong = readdirSync(folder)
      .flatMap((file) => readFileSync(new URL(file, folder), 'utf8').split('\n'))
      .filter((line) => /npm (start|run)\b/.test(line) && !/snowkite-server.*npm (start|run)\b/.test(line));
    assert.deepEqual(wrong, []);
  });
}
