import assert from 'node:assert/strict';
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import { accountGlobal, accountId, Accounts, mainConfig, parseAccounts } from './accounts.ts';
import { parseClientMessage } from './messages.ts';

let base: string;
before(() => { base = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'office-accounts-'))); });
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

let homes = 0;
/** a home with a main Claude Code folder (a skill, settings, conversations) and its .claude.json */
function fakeHome() {
  const home = path.join(base, `home-${homes++}`);
  mkdirSync(path.join(home, '.claude', 'skills', 'deploy'), { recursive: true });
  mkdirSync(path.join(home, '.claude', 'projects'), { recursive: true });
  writeFileSync(path.join(home, '.claude', 'settings.json'), '{"model":"opus"}');
  writeFileSync(path.join(home, '.claude.json'), JSON.stringify({ oauthAccount: { emailAddress: 'main@example.com' }, userID: 'u1', mcpServers: { posthog: { command: 'npx' } }, hasCompletedOnboarding: true }));
  return home;
}

describe('accountId', () => {
  it('takes the letters of the name, unique among the others', () => {
    assert.equal(accountId('Taf', []), 'taf');
    assert.equal(accountId('Pote à Léo', []), 'pote-a-leo');
    assert.equal(accountId('Taf', ['taf']), 'taf-2');
    assert.equal(accountId('!!!', []), 'compte');
  });
});

describe('parseAccounts', () => {
  it('keeps the valid accounts, once each', () => {
    assert.deepEqual(parseAccounts({ accounts: [{ id: 'taf', name: ' Taf ' }, { id: 'taf', name: 'Again' }, { id: '../x', name: 'Bad' }, { id: 'perso', name: '' }, 'junk'] }), [{ id: 'taf', name: 'Taf' }]);
    assert.deepEqual(parseAccounts(null), []);
  });
});

describe('accountGlobal', () => {
  it('starts from the main file without who is signed in, and follows its MCP servers', () => {
    const main = { oauthAccount: { emailAddress: 'a' }, userID: 'u', mcpServers: { a: {} }, theme: 'dark' };
    assert.deepEqual(accountGlobal(main, null), { mcpServers: { a: {} }, theme: 'dark' });
    assert.deepEqual(accountGlobal({ ...main, mcpServers: { b: {} } }, { oauthAccount: { emailAddress: 'b' }, mcpServers: { a: {} } }), { oauthAccount: { emailAddress: 'b' }, mcpServers: { b: {} } });
  });
});

describe('mainConfig', () => {
  it('is ~/.claude, or the CLAUDE_CONFIG_DIR of the shell', () => {
    assert.deepEqual(mainConfig({}, '/h'), { dir: path.join('/h', '.claude'), globalFile: path.join('/h', '.claude.json') });
    assert.deepEqual(mainConfig({ CLAUDE_CONFIG_DIR: '/c' }, '/h'), { dir: path.resolve('/c'), globalFile: path.join(path.resolve('/c'), '.claude.json') });
  });
});

describe('Accounts', () => {
  it('gives an added account a folder of links to the main one, with its own .claude.json', async () => {
    const home = fakeHome();
    const dataDir = path.join(base, `data-${homes}`);
    const accounts = new Accounts({ dataDir, env: {}, home });
    await accounts.load();
    const added = await accounts.add('Taf');
    assert.equal(added.id, 'taf');
    const env = accounts.env('taf');
    const dir = env.CLAUDE_CONFIG_DIR!;
    assert.equal(dir, path.join(dataDir, 'accounts', 'taf'));
    assert.ok(lstatSync(path.join(dir, 'skills')).isSymbolicLink());
    assert.equal(readlinkSync(path.join(dir, 'projects')), path.join(home, '.claude', 'projects'));
    const global = JSON.parse(readFileSync(path.join(dir, '.claude.json'), 'utf8'));
    assert.equal(global.oauthAccount, undefined);
    assert.deepEqual(global.mcpServers, { posthog: { command: 'npx' } });
    assert.deepEqual(accounts.env(''), {});
    assert.deepEqual(accounts.env('gone'), {});

    // a skill added later is linked at the next launch, and the MCP servers follow
    mkdirSync(path.join(home, '.claude', 'agents'));
    writeFileSync(path.join(home, '.claude.json'), JSON.stringify({ mcpServers: { sentry: {} } }));
    writeFileSync(path.join(dir, '.claude.json'), JSON.stringify({ oauthAccount: { emailAddress: 'work@example.com' }, mcpServers: {} }));
    accounts.env('taf');
    assert.ok(lstatSync(path.join(dir, 'agents')).isSymbolicLink());
    assert.deepEqual(JSON.parse(readFileSync(path.join(dir, '.claude.json'), 'utf8')), { oauthAccount: { emailAddress: 'work@example.com' }, mcpServers: { sentry: {} } });

    const again = new Accounts({ dataDir, env: {}, home });
    await again.load();
    assert.deepEqual(again.list(), [{ id: 'taf', name: 'Taf' }]);
  });

  it('removes an account without touching what its links point to', async () => {
    const home = fakeHome();
    const accounts = new Accounts({ dataDir: path.join(base, `data-${homes}`), env: {}, home });
    await accounts.load();
    await accounts.add('Perso');
    const dir = accounts.dirOf('perso');
    await accounts.remove('perso');
    assert.equal(existsSync(dir), false);
    assert.ok(existsSync(path.join(home, '.claude', 'skills', 'deploy')));
    assert.ok(existsSync(path.join(home, '.claude', 'settings.json')));
    assert.equal(accounts.has('perso'), false);
    assert.equal(accounts.has(''), true);
  });
});

describe('renaming', () => {
  it('renames the main account and an added one, and keeps the names', async () => {
    const home = fakeHome();
    const dataDir = path.join(base, 'data-rename');
    const accounts = new Accounts({ dataDir, env: {}, home });
    await accounts.load();
    await accounts.add('Taf');
    await accounts.rename('', 'Perso');
    await accounts.rename('taf', 'Boulot');
    await accounts.rename('taf', ' ');
    await accounts.rename('nope', 'X');
    const again = new Accounts({ dataDir, env: {}, home });
    await again.load();
    assert.equal(again.mainName(), 'Perso');
    assert.deepEqual(again.list(), [{ id: 'taf', name: 'Boulot' }]);
    await again.rename('', '');
    assert.equal(again.mainName(), '');
  });
});

describe('account messages', () => {
  it('checks what the page sends', () => {
    assert.deepEqual(parseClientMessage({ t: 'addAccount', name: ' Taf ' }), { t: 'addAccount', name: 'Taf' });
    assert.equal(parseClientMessage({ t: 'addAccount', name: '' }), null);
    assert.deepEqual(parseClientMessage({ t: 'removeAccount', id: 'taf' }), { t: 'removeAccount', id: 'taf' });
    assert.equal(parseClientMessage({ t: 'removeAccount', id: '../x' }), null);
    assert.equal(parseClientMessage({ t: 'accountLogin', id: '' }), null);
    assert.deepEqual(parseClientMessage({ t: 'renameAccount', id: '', name: ' Perso ' }), { t: 'renameAccount', id: '', name: 'Perso' });
    assert.deepEqual(parseClientMessage({ t: 'renameAccount', id: '', name: '' }), { t: 'renameAccount', id: '', name: '' });
    assert.equal(parseClientMessage({ t: 'renameAccount', id: 'taf', name: ' ' }), null);
    assert.equal(parseClientMessage({ t: 'renameAccount', id: '../x', name: 'X' }), null);
    assert.deepEqual(parseClientMessage({ t: 'sessionAccount', sessionId: '0f8fad5b-d9cb-469f-a165-70867728950e', account: '' }), { t: 'sessionAccount', sessionId: '0f8fad5b-d9cb-469f-a165-70867728950e', account: '' });
    assert.equal(parseClientMessage({ t: 'create', options: { cwd: '/x', account: 'Bad Id' } }), null);
  });
});

describe('account settings', () => {
  it('keeps a trigger\'s account and the automatons\' one only when valid', async () => {
    const { parseTriggerInput } = await import('../shared/triggers.ts');
    const { parsePreferences } = await import('./settings.ts');
    const parsed = parseTriggerInput({ name: 'Daily', cwd: '/x', prompt: 'go', kind: 'cron', cron: '0 8 * * *', account: 'taf' });
    assert.ok('input' in parsed && parsed.input.account === 'taf');
    const bad = parseTriggerInput({ name: 'Daily', cwd: '/x', prompt: 'go', kind: 'cron', cron: '0 8 * * *', account: '../x' });
    assert.ok('input' in bad && bad.input.account === '');
    assert.deepEqual(parsePreferences({ automataAccount: 'main', defaultAccount: 'taf', accountFallback: false }), { automataAccount: 'main', defaultAccount: 'taf', accountFallback: false });
    assert.deepEqual(parsePreferences({ automataAccount: 'Bad Id', defaultAccount: '../x' }), {});
  });
});
