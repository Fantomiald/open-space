import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DEFAULT_APP_PREFERENCES, isBranchPrefix, isWorktreesFolder, MAX_SCRIPT, parseAppPreferences, wantsNews } from './app-preferences.ts';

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

  it('keeps scripts by full path', () => {
    assert.deepEqual(parseAppPreferences({ projectScripts: { '/code/a': { setup: 'npm ci' }, relative: { setup: 'x' }, '/code/b': 'x' } }).projectScripts, { '/code/a': { setup: 'npm ci', archive: '' } });
  });

  it('keeps the check of a project and how long it may take, a wrong number left out', () => {
    const read = (scripts: object) => parseAppPreferences({ projectScripts: { '/code/a': scripts } }).projectScripts?.['/code/a'];
    assert.deepEqual(read({ check: 'npm test', checkMinutes: 5 }), { setup: '', archive: '', check: 'npm test', checkMinutes: 5 });
    assert.deepEqual(read({ checkMinutes: 1440 }), { setup: '', archive: '', checkMinutes: 1440 });
    for (const checkMinutes of [0, -1, 1.5, 1441, '5', null]) assert.deepEqual(read({ check: 'npm test', checkMinutes }), { setup: '', archive: '', check: 'npm test' });
    for (const check of ['', 3, null, ['npm test']]) assert.deepEqual(read({ check }), { setup: '', archive: '' });
    assert.equal(read({ check: 'a\0'.repeat(3000) })?.check?.length, MAX_SCRIPT);
  });

  it('tells only the news the user wants', () => {
    const wanted = { notifyAsks: true, notifyDone: false, notifyErrors: true };
    assert.deepEqual((['permission', 'question', 'finished', 'error'] as const).map((kind) => wantsNews(kind, wanted)), [true, true, false, true]);
  });

  it('keeps what the sessions of a project start on, and nothing it does not know', () => {
    const start = { provider: 'codex', model: 'gpt-6', permissionMode: 'manual', isolate: false };
    assert.deepEqual(parseAppPreferences({ projectScripts: { '/code/a': { ...start, setup: '' } } }).projectScripts, { '/code/a': { setup: '', archive: '', ...start } });
    assert.deepEqual(parseAppPreferences({ projectScripts: { '/code/a': { provider: '--help', model: 3, permissionMode: 'bypassPermissions', isolate: 'yes' } } }).projectScripts, { '/code/a': { setup: '', archive: '' } });
  });
});
