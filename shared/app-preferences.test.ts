import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DEFAULT_APP_PREFERENCES, isBranchPrefix, isWorktreesFolder, parseAppPreferences, wantsNews } from './app-preferences.ts';

describe('the settings of the app', () => {
  it('keeps what is valid and leaves the rest out', () => {
    assert.deepEqual(parseAppPreferences({ keepAwake: false, sendKey: 'mod', threadSize: 'huge', cleanWorktreesDays: 14, gitModel: 'gpt', branchPrefix: '-x', notifyDone: 'no' }), { keepAwake: false, sendKey: 'mod', cleanWorktreesDays: 14 });
    assert.deepEqual(parseAppPreferences({ cleanWorktreesDays: 0 }), { cleanWorktreesDays: 0 });
    assert.deepEqual(parseAppPreferences(JSON.parse(JSON.stringify(DEFAULT_APP_PREFERENCES))), DEFAULT_APP_PREFERENCES);
  });

  it('takes a prefix git accepts', () => {
    for (const prefix of ['', 'os/', 'feat/', 'jul-', 'team/web/', 'v1.2/']) assert.ok(isBranchPrefix(prefix), prefix);
    for (const prefix of ['-x', '/x', 'a//b', 'a..b', 'a b', 'x.lock/', 'a/-b', 'é/', '@{', 'x'.repeat(41)]) assert.ok(!isBranchPrefix(prefix), prefix);
  });

  it('refuses a worktrees folder that would open a whole disk or a relative path', () => {
    for (const folder of ['', '~/worktrees', '/Users/me/worktrees', 'C:\\Users\\me\\worktrees']) assert.ok(isWorktreesFolder(folder), folder);
    for (const folder of ['/', '~', '/Users', 'worktrees', '~/a/../..', '/a/./b']) assert.ok(!isWorktreesFolder(folder), folder);
  });

  it('keeps scripts by full path and prompts by id, once each', () => {
    assert.deepEqual(parseAppPreferences({ projectScripts: { '/code/a': { setup: 'npm ci' }, relative: { setup: 'x' }, '/code/b': 'x' } }).projectScripts, { '/code/a': { setup: 'npm ci', archive: '' } });
    assert.deepEqual(parseAppPreferences({ snippets: [{ id: 'abcd', name: 'qa', text: '!npm test' }, { id: 'abcd', name: 'again', text: '' }, { id: '../x', name: 'x', text: 'x' }] }).snippets, [{ id: 'abcd', name: 'qa', text: '!npm test' }]);
  });

  it('tells only the news the user wants', () => {
    const wanted = { notifyAsks: true, notifyDone: false, notifyErrors: true };
    assert.deepEqual((['permission', 'question', 'finished', 'error'] as const).map((kind) => wantsNews(kind, wanted)), [true, true, false, true]);
  });
});
