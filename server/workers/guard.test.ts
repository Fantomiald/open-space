import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { appendFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';
import { changedControlFiles, controlFiles, folderFingerprint } from './guard.ts';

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

describe('controlFiles', () => {
  it('names the git hooks, git config and agent settings written or removed between two snapshots', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    mkdirSync(join(repo, '.claude'));
    writeFileSync(join(repo, '.claude', 'old.json'), '{}');
    const before = await controlFiles(repo);
    writeFileSync(join(repo, '.git', 'hooks', 'pre-commit'), '#!/bin/sh\n');
    appendFileSync(join(repo, '.git', 'config'), '[core]\n\tfsmonitor = ./run.sh\n');
    writeFileSync(join(repo, '.claude', 'settings.json'), '{"hooks":{}}');
    rmSync(join(repo, '.claude', 'old.json'));
    mkdirSync(join(repo, '.codex'));
    writeFileSync(join(repo, '.codex', 'config.toml'), '');
    const changed = changedControlFiles(before, await controlFiles(repo));
    assert.deepEqual(changed, ['.claude/old.json', '.claude/settings.json', '.codex/config.toml', '.git/config', '.git/hooks/pre-commit']);
  });
  it('ignores a commit, an ordinary file and the worktrees Open Space keeps under .claude', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    const before = await controlFiles(repo);
    writeFileSync(join(repo, 'a.txt'), 'two\n');
    git(repo, 'commit', '-qam', 'second');
    mkdirSync(join(repo, '.claude', 'worktrees', 'w1'), { recursive: true });
    writeFileSync(join(repo, '.claude', 'worktrees', 'w1', 'b.txt'), 'x');
    assert.deepEqual(changedControlFiles(before, await controlFiles(repo)), []);
  });
  it('is empty for a folder that has none of them', async () => {
    assert.equal((await controlFiles(mkdtempSync(join(tmp, 'plain-')))).size, 0);
  });
});
