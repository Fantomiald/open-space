import assert from 'node:assert/strict';
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import { parseAccountApi, type AccountApi } from '../shared/api-accounts.ts';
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

  it('never links a lock of the main folder, and frees an account from one linked before: its sign-in could not be saved', async () => {
    const home = fakeHome();
    const accounts = new Accounts({ dataDir: path.join(base, `data-${homes}`), env: {}, home });
    await accounts.load();
    const main = path.join(home, '.claude', '.storage-write.lock');
    mkdirSync(main);
    const own = path.join(accounts.dirOf((await accounts.add('Taf')).id), '.storage-write.lock');
    const held = () => !!lstatSync(own, { throwIfNoEntry: false });
    accounts.env('taf');
    assert.equal(held(), false);
    rmSync(main, { recursive: true });
    symlinkSync(main, own);
    accounts.env('taf');
    assert.equal(held(), false);
    mkdirSync(own);
    accounts.env('taf');
    assert.equal(held(), true, 'a lock the account holds itself stays');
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

describe('the email each account was first seen with', () => {
  it('keeps it until the user confirms another, and forgets it with the account', async () => {
    const home = fakeHome();
    const dataDir = path.join(base, 'data-emails');
    const accounts = new Accounts({ dataDir, env: {}, home });
    await accounts.load();
    await accounts.add('Perso');
    await accounts.pin('', 'work@example.com');
    await accounts.pin('perso', 'me@example.com');
    await accounts.pin('gone', 'x@example.com');
    const again = new Accounts({ dataDir, env: {}, home });
    await again.load();
    assert.equal(again.pinnedEmail(''), 'work@example.com');
    assert.equal(again.pinnedEmail('perso'), 'me@example.com');
    assert.equal(again.pinnedEmail('gone'), undefined);
    await again.remove('perso');
    assert.equal(again.pinnedEmail('perso'), undefined);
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

describe('the colour of an account', () => {
  it('gives one to each subscription, keeps the one chosen, and none to a key', async () => {
    const home = fakeHome();
    const dataDir = path.join(base, 'data-colors');
    const accounts = new Accounts({ dataDir, env: {}, home });
    await accounts.load();
    await accounts.add('Taf');
    await accounts.add('Client');
    await accounts.setColor('client', 'pink');
    await accounts.setColor('nope', 'pink');
    await accounts.remove('taf');
    const again = new Accounts({ dataDir, env: {}, home });
    await again.load();
    assert.deepEqual(['', 'client', 'taf', 'nope'].map((id) => again.colorOf(id)), ['orange', 'pink', undefined, undefined]);
  });

  it('checks the colour the page sends', () => {
    assert.deepEqual(parseClientMessage({ t: 'accountColor', id: '', color: 'pink' }), { t: 'accountColor', id: '', color: 'pink' });
    assert.equal(parseClientMessage({ t: 'accountColor', id: '', color: 'red' }), null);
    assert.equal(parseClientMessage({ t: 'accountColor', id: '../x', color: 'pink' }), null);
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
    const added = parseClientMessage({ t: 'addApiAccount', name: ' DeepSeek ', api: { provider: 'deepseek', budget: 20 }, key: ' sk-1 ' });
    assert.ok(added?.t === 'addApiAccount');
    assert.deepEqual([added.name, added.key, added.api.budget, added.api.url], ['DeepSeek', 'sk-1', 20, 'https://api.deepseek.com/anthropic']);
    assert.equal(parseClientMessage({ t: 'addApiAccount', name: 'X', api: { provider: 'deepseek' }, key: '' }), null);
    assert.equal(parseClientMessage({ t: 'addApiAccount', name: 'X', api: { provider: 'nope' }, key: 'k' }), null);
    const local = parseClientMessage({ t: 'addApiAccount', name: 'Ollama', api: { provider: 'ollama', models: { opus: 'qwen3-coder' } } });
    assert.ok(local?.t === 'addApiAccount');
    assert.deepEqual([local.key, local.api.url], ['ollama', 'http://localhost:11434'], 'a local model is added without a key');
    assert.equal(parseClientMessage({ t: 'addApiAccount', name: 'X', api: { provider: 'custom', url: 'https://llm.example.org' } }), null, 'a remote endpoint still needs its key');
    const updated = parseClientMessage({ t: 'updateApiAccount', id: 'deepseek', api: { provider: 'deepseek' } });
    assert.ok(updated?.t === 'updateApiAccount' && updated.key === undefined);
  });
});

describe('accounts on a key', () => {
  it('runs Claude Code on the provider with the key of the vault, and counts what it spends against its budget', async () => {
    const home = fakeHome();
    const dataDir = path.join(base, `data-api-${homes}`);
    const keys: Record<string, string> = {};
    const accounts = new Accounts({ dataDir, env: {}, home, keyOf: (id) => keys[id] ?? '' });
    await accounts.load();
    const api = parseAccountApi({ provider: 'deepseek', budget: 10 }) as AccountApi;
    const added = await accounts.add('DeepSeek', api);
    keys[added.id] = 'sk-1';
    const env = accounts.env(added.id);
    assert.deepEqual([env.CLAUDE_CONFIG_DIR, env.ANTHROPIC_BASE_URL, env.ANTHROPIC_AUTH_TOKEN], [accounts.dirOf(added.id), 'https://api.deepseek.com/anthropic', 'sk-1']);
    const december = Date.UTC(2026, 11, 16);
    await Promise.all([accounts.spend(added.id, 6, december), accounts.spend(added.id, 3, december)]);
    assert.equal(accounts.spentOf(added.id, december), 9);
    assert.equal(accounts.overBudget(added.id, december), false);
    await accounts.spend(added.id, 1, december);
    assert.equal(accounts.overBudget(added.id, december), true);
    assert.equal(accounts.spentOf(added.id, Date.UTC(2027, 0, 1)), 0, 'a new month starts again');
    const again = new Accounts({ dataDir, env: {}, home });
    await again.load();
    assert.deepEqual([again.apiOf(added.id)?.provider, again.spentOf(added.id, december)], ['deepseek', 10]);
    assert.equal(readFileSync(path.join(dataDir, 'accounts.json'), 'utf8').includes('sk-1'), false, 'the key stays out of the file');
    const plain = await accounts.add('Perso');
    assert.equal(accounts.env(plain.id).ANTHROPIC_AUTH_TOKEN, undefined);
    await accounts.spend(plain.id, 5, december);
    assert.equal(accounts.spentOf(plain.id, december), 0);
  });
});

describe('a local model account', () => {
  it('costs nothing, whatever its model name would cost on a price list', async () => {
    const home = fakeHome();
    const accounts = new Accounts({ dataDir: path.join(base, `data-local-${homes}`), env: {}, home, keyOf: () => 'ollama' });
    await accounts.load();
    const added = await accounts.add('Ollama', parseAccountApi({ provider: 'ollama', models: { opus: 'qwen3-coder' } }) as AccountApi);
    const now = Date.UTC(2026, 11, 18);
    await accounts.spend(added.id, 12, now);
    assert.equal(accounts.spentOf(added.id, now), 0);
    assert.equal(accounts.overBudget(added.id, now), false);
    assert.equal(accounts.env(added.id).ANTHROPIC_BASE_URL, 'http://localhost:11434');
  });

  it('a custom endpoint on this computer (a proxy to a paid API) keeps its budget and counts its spend, saved and loaded again', async () => {
    const home = fakeHome();
    const dataDir = path.join(base, `data-proxy-${homes}`);
    const accounts = new Accounts({ dataDir, env: {}, home, keyOf: () => 'local' });
    await accounts.load();
    const added = await accounts.add('Proxy', parseAccountApi({ provider: 'custom', url: 'http://localhost:4000', budget: 10 }) as AccountApi);
    const now = Date.UTC(2026, 11, 18);
    await accounts.spend(added.id, 12, now);
    assert.equal(accounts.spentOf(added.id, now), 12);
    assert.equal(accounts.overBudget(added.id, now), true);
    const again = new Accounts({ dataDir, env: {}, home, keyOf: () => 'local' });
    await again.load();
    assert.equal(again.apiOf(added.id)?.budget, 10);
    assert.equal(again.overBudget(added.id, now), true);
  });
});

describe('the models an account spent on without a price', () => {
  it('keeps their names with the month, once each, ten at most', async () => {
    const home = fakeHome();
    const dataDir = path.join(base, `data-uncounted-${homes}`);
    const accounts = new Accounts({ dataDir, env: {}, home, keyOf: () => 'sk-1' });
    await accounts.load();
    const added = await accounts.add('OpenRouter', parseAccountApi({ provider: 'openrouter', budget: 10 }) as AccountApi);
    const december = Date.UTC(2026, 11, 18);
    const january = Date.UTC(2027, 0, 2);
    await accounts.spend(added.id, 0, december, 'acme/unknown');
    await accounts.spend(added.id, 2, december, 'acme/unknown');
    assert.deepEqual([accounts.uncountedOf(added.id, december), accounts.spentOf(added.id, december)], [['acme/unknown'], 2]);
    const saved = () => readFileSync(path.join(dataDir, 'accounts.json'), 'utf8');
    rmSync(path.join(dataDir, 'accounts.json'));
    await accounts.spend(added.id, 0, december, 'acme/unknown');
    await accounts.spend(added.id, 0, december);
    assert.equal(existsSync(path.join(dataDir, 'accounts.json')), false, 'nothing new, nothing written');
    for (let n = 0; n < 12; n++) await accounts.spend(added.id, 0, december, `acme/model-${n}`);
    assert.equal(accounts.uncountedOf(added.id, december).length, 10);
    const again = new Accounts({ dataDir, env: {}, home });
    await again.load();
    assert.deepEqual(again.uncountedOf(added.id, december), accounts.uncountedOf(added.id, december));
    assert.equal(again.spentOf(added.id, december), 2);
    assert.deepEqual(again.uncountedOf(added.id, january), []);
    await again.spend(added.id, 1, january);
    assert.equal(saved().includes('uncounted'), false, 'gone with its month');
  });

  it('reads an old file, and drops what is not a name', () => {
    const api = { provider: 'openrouter' };
    const [old] = parseAccounts({ accounts: [{ id: 'a', name: 'A', api, spent: { month: '2026-12', dollars: 1 } }] });
    assert.deepEqual(old.spent, { month: '2026-12', dollars: 1 });
    const [bad] = parseAccounts({ accounts: [{ id: 'a', name: 'A', api, spent: { month: '2026-12', dollars: 1, uncounted: ['x', 'x', 3, ''] } }] });
    assert.deepEqual(bad.spent?.uncounted, ['x']);
  });

  it('never names one on a local model', async () => {
    const home = fakeHome();
    const accounts = new Accounts({ dataDir: path.join(base, `data-local-uncounted-${homes}`), env: {}, home, keyOf: () => 'ollama' });
    await accounts.load();
    const added = await accounts.add('Ollama', parseAccountApi({ provider: 'ollama', models: { opus: 'qwen3-coder' } }) as AccountApi);
    await accounts.spend(added.id, 0, Date.UTC(2026, 11, 18), 'qwen3-coder');
    assert.deepEqual(accounts.uncountedOf(added.id, Date.UTC(2026, 11, 18)), []);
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
