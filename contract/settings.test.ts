// Settings changed and kept, and Claude accounts added and removed, as a page sees them and as the folders keep them.
import assert from 'node:assert/strict';
import { existsSync, lstatSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import type { AccountInfo } from '../shared/protocol.ts';
import { type Page, start } from './harness.ts';

const LIMIT = { timeout: 90_000 };
const KEY = 'made-up-key-0123456789';
const json = (file: string) => JSON.parse(readFileSync(file, 'utf8')) as Record<string, unknown>;

/** The values `from` holds under the keys of `wanted`. */
const picked = (from: object, wanted: object) => Object.fromEntries(Object.keys(wanted).map((key) => [key, (from as Record<string, unknown>)[key]]));

test('a setting changed is told to every page, written down and still there after a restart', LIMIT, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const other = await server.connect();
  const wanted = { timestamps: true, timeFormat: '24h', agentNote: 'be brief', isolate: 'never', idleCompact: 0, windowStyle: 'nord' } as const;
  const from = other.messages.length;
  page.send({ t: 'preferences', preferences: { ...wanted, agentNote: '  be brief  ' } });
  const told = await other.wait('preferences', {}, from);
  assert.deepEqual(picked(told.preferences, wanted), wanted);
  assert.deepEqual(picked(json(path.join(server.office, 'settings.json')), wanted), wanted);
  await server.restart();
  const hello = await (await server.connect()).wait('hello');
  assert.deepEqual(picked(hello.preferences, wanted), wanted);
});

test('a value no setting takes is left out, the rest of the change goes through', LIMIT, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const before = (await page.wait('hello')).preferences;
  const wrong = { permissionMode: 'bypassPermissions', timeFormat: 'sundial', notifications: 'yes', defaultAccount: 'nobody', journalFolder: 'relative/path' };
  const from = page.send({ t: 'preferences', preferences: { ...wrong, detailedActions: true } as never });
  const { preferences } = await page.wait('preferences', {}, from);
  assert.equal(preferences.detailedActions, true);
  assert.deepEqual(picked(preferences, wrong), picked(before, wrong));
  assert.equal(json(path.join(server.office, 'settings.json')).permissionMode, 'auto');
});

/** The accounts as this page was last told, once `ready` says they are as expected. */
async function accounts(page: Page, from: number, shape: object) {
  return (await page.wait('accounts', { accounts: shape }, from)).accounts;
}
const summary = (list: AccountInfo[]) => list.map(({ id, name, loggedIn }) => ({ id, name, loggedIn }));

test('a Claude account is added in a folder of its own, renamed and removed, the main one left as it was', LIMIT, async (t) => {
  const mine = '{"theme":"dark"}\n';
  const server = await start(t, { prepare: ({ home }) => {
    mkdirSync(path.join(home, '.claude'));
    writeFileSync(path.join(home, '.claude', 'settings.json'), mine);
    writeFileSync(path.join(home, '.claude.json'), JSON.stringify({ oauthAccount: { emailAddress: 'main@example.com' }, mcpServers: { files: { command: 'files' } } }));
  } });
  const page = await server.connect();
  let from = page.send({ t: 'addAccount', name: 'Work' });
  const added = await accounts(page, from, { 1: { id: 'work', loggedIn: true } });
  assert.deepEqual(summary(added).slice(1), [{ id: 'work', name: 'Work', loggedIn: true }]);
  assert.equal(added[1].email, 'dev@example.com');

  // its folder shares the main one's settings, and not who is signed in there
  const folder = path.join(server.office, 'accounts', 'work');
  assert.ok(lstatSync(path.join(folder, 'settings.json')).isSymbolicLink());
  assert.deepEqual(json(path.join(folder, '.claude.json')), { mcpServers: { files: { command: 'files' } } });

  from = page.send({ t: 'renameAccount', id: 'work', name: 'Office' });
  await accounts(page, from, { 1: { name: 'Office' } });
  from = page.send({ t: 'accountColor', id: 'work', color: 'teal' });
  await accounts(page, from, { 1: { color: 'teal' } });
  from = page.send({ t: 'preferences', preferences: { defaultAccount: 'work' } });
  await page.wait('preferences', { preferences: { defaultAccount: 'work' } }, from);

  await server.restart();
  const again = await server.connect();
  const kept = await accounts(again, 0, { 1: { name: 'Office', color: 'teal', loggedIn: true } });
  assert.equal(kept.length, 2);

  from = again.send({ t: 'removeAccount', id: 'work' });
  await again.wait('preferences', { preferences: { defaultAccount: '' } }, from);
  assert.deepEqual((await accounts(again, from, { length: 1 })).map(({ id }) => id), ['']);
  assert.ok(!existsSync(folder), 'the folder of the account is gone');
  assert.equal(readFileSync(path.join(server.home, '.claude', 'settings.json'), 'utf8'), mine);
});

test('an account with a key keeps it on the computer, out of every message, and forgets it when removed', LIMIT, async (t) => {
  const server = await start(t);
  const page = await server.connect();
  const models = { opus: 'large', sonnet: 'medium', haiku: 'small' };
  const api = { provider: 'custom', url: 'https://models.example.com', region: '', models, budget: 5 } as const;
  let from = page.send({ t: 'addApiAccount', name: 'Gateway', api, key: KEY });
  const [, added] = await accounts(page, from, { 1: { id: 'gateway' } });
  assert.deepEqual(added.api, api);

  const keys = path.join(server.office, 'account-keys.json');
  assert.ok(readFileSync(keys, 'utf8').includes(KEY));
  if (process.platform !== 'win32') assert.equal(statSync(keys).mode & 0o077, 0, 'nobody else reads the keys');

  from = page.send({ t: 'updateApiAccount', id: 'gateway', api: { ...api, budget: 9 } });
  await accounts(page, from, { 1: { api: { budget: 9 } } });
  assert.ok(readFileSync(keys, 'utf8').includes(KEY), 'a change without a key keeps the one there was');

  const other = await server.connect();
  await accounts(other, 0, { 1: { id: 'gateway' } });
  from = page.send({ t: 'removeAccount', id: 'gateway' });
  await accounts(page, from, { length: 1 });
  assert.ok(!readFileSync(keys, 'utf8').includes(KEY), 'its key went with it');
  assert.ok(!JSON.stringify([page.messages, other.messages]).includes(KEY), 'no page was ever sent the key');
});
