import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { codeRepoOf, codeRepoOfCommand, commandFolders } from './code-repo.ts';
import { asJson } from './json.ts';
import { Normalizer } from './normalizer.ts';

describe('commandFolders', () => {
  const folders = (command: string) => commandFolders(command, '/Users/me');

  it('reads the folders of cd and git -C', () => {
    assert.deepEqual(folders('cd ~/work/app && git push'), ['/Users/me/work/app']);
    assert.deepEqual(folders('ls; git -C /srv/app status; cd "$HOME/my app"'), ['/srv/app', '/Users/me/my app']);
    assert.deepEqual(folders("(cd '/srv/my app' && ls)\ncd /srv/other\\ app"), ['/srv/my app', '/srv/other app']);
  });

  it('leaves out relative folders, variables and other words', () => {
    assert.deepEqual(folders('cd src && git -C "$d" status; echo cd /srv/app; cat /srv/app/a.ts'), []);
  });
});

describe('the repository of a command', () => {
  const root = realpathSync(mkdtempSync(path.join(tmpdir(), 'code-repo-')));
  after(() => rmSync(root, { recursive: true, force: true }));
  const repo = path.join(root, 'app');
  mkdirSync(path.join(repo, '.git'), { recursive: true });
  mkdirSync(path.join(repo, 'src'));
  mkdirSync(path.join(root, 'plain'));
  writeFileSync(path.join(repo, '.git', 'HEAD'), 'ref: refs/heads/EX-1\n');
  const found = { root: repo, main: repo, branch: 'EX-1' };
  const typed = (folder: string) => folder.replaceAll('\\', '/');

  it('finds the repository a command works in, past the folders without one', () => {
    assert.deepEqual(codeRepoOfCommand(`cd ${typed(root)}/plain; cd ${typed(repo)} && git push`), found);
    assert.deepEqual(codeRepoOfCommand(`cd ${typed(repo)}/src && ls`), found);
    assert.deepEqual(codeRepoOf(path.join(repo, 'src', 'a.ts')), found);
    assert.equal(codeRepoOfCommand(`cd ${typed(root)}/plain && ls`), null);
  });

  it('is given the commands of Bash only', () => {
    const commands: string[] = [];
    const normalizer = new Normalizer({
      emit: () => {}, onInit: () => {}, onCommands: () => {}, onQuota: () => {}, onResult: () => {}, onRequest: () => {}, onCancel: () => {}, onPartial: () => {},
      onCommand: (command) => commands.push(command),
    });
    const call = (name: string, input: object) => normalizer.handle(asJson({ type: 'assistant', message: { content: [{ type: 'tool_use', id: name, name, input }] } }));
    call('Bash', { command: `cd ${repo}` });
    call('Read', { file_path: `${repo}/a.ts` });
    assert.deepEqual(commands, [`cd ${repo}`]);
  });
});
