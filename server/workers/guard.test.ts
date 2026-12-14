import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';
import { folderFingerprint } from './guard.ts';

const tmp = mkdtempSync(join(tmpdir(), 'open-space-guard-'));

const git = (cwd: string, ...args: string[]) => execFileSync('git', args, { cwd, encoding: 'utf8' });

const gitRepoWith = (files: Record<string, string>) => {
  const repo = mkdtempSync(join(tmp, 'repo-'));
  git(repo, 'init', '-q');
  git(repo, 'config', 'user.email', 'test@example.com');
  git(repo, 'config', 'user.name', 'Test');
  for (const [name, content] of Object.entries(files)) writeFileSync(join(repo, name), content);
  git(repo, 'add', '.');
  git(repo, 'commit', '-qm', 'first');
  return repo;
};

describe('folderFingerprint', () => {
  it('changes when a tracked file changes, not otherwise', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    const before = await folderFingerprint(repo);
    assert.equal(await folderFingerprint(repo), before);
    writeFileSync(join(repo, 'a.txt'), 'two\n');
    const dirty = await folderFingerprint(repo);
    assert.notEqual(dirty, before);
    writeFileSync(join(repo, 'a.txt'), 'three\n');
    assert.notEqual(await folderFingerprint(repo), dirty);
  });
  it('changes when an untracked file is written', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    writeFileSync(join(repo, 'new.txt'), 'fresh\n');
    const before = await folderFingerprint(repo);
    writeFileSync(join(repo, 'new.txt'), 'changed\n');
    assert.notEqual(await folderFingerprint(repo), before);
  });
  it('changes when a commit is made', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    const before = await folderFingerprint(repo);
    git(repo, 'commit', '-q', '--allow-empty', '-m', 'second');
    assert.notEqual(await folderFingerprint(repo), before);
  });
  it('is empty outside git', async () => {
    assert.equal(await folderFingerprint(mkdtempSync(join(tmp, 'plain-'))), '');
  });
});
