import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';
import { isGitRef } from './git.ts';
import { reviewPrompt, scopeDiff } from './run.ts';

const tmp = mkdtempSync(join(os.tmpdir(), 'open-space-workers-'));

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

describe('scopeDiff', () => {
  it('includes untracked files for uncommitted work', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    writeFileSync(join(repo, 'a.txt'), 'two\n');
    writeFileSync(join(repo, 'new.txt'), 'fresh\n');
    const diff = await scopeDiff(repo, { uncommitted: true });
    assert.match(diff, /-one/);
    assert.match(diff, /\+two/);
    assert.match(diff, /new\.txt/);
    assert.match(diff, /\+fresh/);
  });
  it('leaves out what an untracked link points to', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    const outside = mkdtempSync(join(tmp, 'outside-'));
    mkdirSync(join(outside, 'deep'));
    writeFileSync(join(outside, 'deep', 'secret.txt'), 'do not send\n');
    symlinkSync(join(outside, 'deep', 'secret.txt'), join(repo, 'link.txt'));
    assert.doesNotMatch(await scopeDiff(repo, { uncommitted: true }), /do not send/);
  });
  it('shows one commit, and a branch against its base', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    git(repo, 'branch', '-M', 'main');
    git(repo, 'checkout', '-qb', 'feature');
    writeFileSync(join(repo, 'a.txt'), 'three\n');
    git(repo, 'commit', '-qam', 'second');
    const commit = git(repo, 'rev-parse', 'HEAD').trim();
    assert.match(await scopeDiff(repo, { commit }), /\+three/);
    assert.match(await scopeDiff(repo, { base: 'main' }), /\+three/);
    assert.match(await scopeDiff(repo, { commit: 'HEAD' }), /\+three/);
    assert.match(await scopeDiff(repo, { base: 'HEAD~1' }), /\+three/);
    assert.match(await scopeDiff(repo, { base: 'HEAD^' }), /\+three/);
  });
  it('reads untracked files in a repository without a commit yet', async () => {
    const repo = mkdtempSync(join(tmp, 'empty-'));
    git(repo, 'init', '-q');
    writeFileSync(join(repo, 'first.txt'), 'hello\n');
    assert.match(await scopeDiff(repo, { uncommitted: true }), /\+hello/);
  });
  it('fails rather than sending an empty diff when git cannot give it', async () => {
    const repo = gitRepoWith({ 'big.txt': 'small\n' });
    writeFileSync(join(repo, 'big.txt'), 'x'.repeat(100).concat('\n').repeat(110_000));
    await assert.rejects(scopeDiff(repo, { uncommitted: true }));
  });
  it('refuses a ref that could be an option', async () => {
    const repo = gitRepoWith({ 'a.txt': 'one\n' });
    await assert.rejects(scopeDiff(repo, { base: '--output=/tmp/x' }));
  });
});

describe('isGitRef', () => {
  it('takes branches, tags, commits and HEAD~1 or HEAD^, never an option nor a range', () => {
    for (const ref of ['main', 'feature/x', 'v1.2.0', 'a1b2c3d', 'HEAD', 'HEAD~1', 'HEAD^', 'HEAD~', 'main^2', 'HEAD~2^']) assert.equal(isGitRef(ref), true, ref);
    for (const ref of ['--output=x', '-p', 'main..dev', 'a b', '~1', '^HEAD', '']) assert.equal(isGitRef(ref), false, ref);
  });
});

describe('reviewPrompt', () => {
  it('carries the diff, cut past its limit', () => {
    assert.match(reviewPrompt('look', { commit: 'HEAD^' }, '+added line'), /\+added line/);
    assert.match(reviewPrompt('look', { uncommitted: true }, 'x'.repeat(200_001)), /200000/);
  });
});
