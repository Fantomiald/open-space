import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { ahead } from './ahead.ts';

// a git hook that runs the tests names its own repository here: these commands are for the made up one
for (const name of Object.keys(process.env)) if (name.startsWith('GIT_')) delete process.env[name];

const made: string[] = [];
after(() => {
  for (const folder of made) rmSync(folder, { recursive: true, force: true });
});

// eslint-disable-next-line sonarjs/no-os-command-from-path -- the git of whoever runs the tests
const git = (root: string, ...args: string[]) => execFileSync('git', ['-C', root, '-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...args], { encoding: 'utf8' }).trim();
const put = (root: string, file: string, text: string) => {
  mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
  writeFileSync(path.join(root, file), text);
};
const read = (root: string, file: string) => readFileSync(path.join(root, file), 'utf8');

/** A repository whose page has moved on since the commit that is ahead. */
function repository() {
  const root = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'atrium-ahead-')));
  made.push(root);
  git(root, 'init', '-q');
  put(root, '.gitignore', 'node_modules/\nnative/target/\n');
  put(root, 'src/page.ts', 'main\n');
  put(root, 'biome.jsonc', '{}\n');
  git(root, 'add', '.');
  git(root, 'commit', '-qm', 'main');
  const main = git(root, 'rev-parse', 'HEAD');
  put(root, 'src/page.ts', 'branch\n');
  put(root, 'node_modules/dep/index.js', 'dep\n');
  git(root, 'commit', '-qam', 'branch');
  return { root, main, folder: path.join(root, 'native', 'target', 'main') };
}
const name = (root: string, hash: string) => put(root, 'native/main-ahead.txt', `${hash}\n`);

describe('the sources of the commit that is ahead', () => {
  it('are the repository itself when no commit is named', () => {
    const { root, folder } = repository();
    assert.equal(ahead(root), root);
    assert.ok(!existsSync(folder));
  });

  it('are written once, with the dependencies of the branch', () => {
    const { root, main, folder } = repository();
    name(root, main);
    assert.equal(ahead(root), folder);
    assert.equal(read(folder, 'src/page.ts'), 'main\n');
    assert.equal(read(folder, 'node_modules/dep/index.js'), 'dep\n');
    // a second one under the repository stops `npm run lint`
    assert.ok(!existsSync(path.join(folder, 'biome.jsonc')));

    put(folder, 'src/page.ts', 'left as it is\n');
    assert.equal(ahead(root), folder);
    assert.equal(read(folder, 'src/page.ts'), 'left as it is\n');
  });

  it('are written again for another commit, and over what a stopped run left', () => {
    const { root, main, folder } = repository();
    name(root, main);
    put(folder, 'half.ts', 'half\n');
    ahead(root);
    assert.ok(!existsSync(path.join(folder, 'half.ts')));

    name(root, git(root, 'rev-parse', 'HEAD'));
    ahead(root);
    assert.equal(read(folder, 'src/page.ts'), 'branch\n');
    // the link was removed with the old folder, not what it leads to
    assert.equal(read(root, 'node_modules/dep/index.js'), 'dep\n');
  });

  it('say how to get a commit this clone does not have, and leave nothing', () => {
    const { root, folder } = repository();
    const hash = '0'.repeat(40);
    name(root, hash);
    assert.throws(() => ahead(root), new RegExp(`git fetch origin ${hash}`));
    assert.deepEqual(readdirSync(path.dirname(folder)), []);
  });

  it('take a full hash only', () => {
    const { root } = repository();
    name(root, '--output=elsewhere');
    assert.throws(() => ahead(root), /full commit hash/);
  });
});

describe('the throwaway server of the commit that is ahead', () => {
  it('takes --ahead beside the number of sessions', () => {
    const done = spawnSync(process.execPath, [path.join(import.meta.dirname, 'serve.ts'), '--ahead', '12'], { encoding: 'utf8' });
    assert.match(done.stderr, /the number of sessions is a whole number/);
    assert.doesNotMatch(done.stderr, /native\/target\/main/);
  });
});
