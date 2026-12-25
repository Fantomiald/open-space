import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import type { TriggerScript } from '../shared/scripts.ts';
import { NO_TRIGGERS } from '../shared/triggers.ts';
import { DEFAULT_DEVICE_PERMISSIONS } from '../shared/devices.ts';
import { forDevice } from './device-scope.ts';
import { st } from './i18n/index.ts';
import { KeyFile } from './key-file.ts';
import { parseClientMessage } from './messages.ts';
import { TriggerKeys } from './trigger-keys.ts';
import { readVaultOwners, Vault, VaultShelf, writeVaultOwners, type Cipher } from './vault.ts';

const base = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'trigger-keys-')));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
const app = path.join(base, 'app'), other = path.join(base, 'other');
for (const repo of [app, other]) mkdirSync(path.join(repo, '.git'), { recursive: true });

const cipher: Cipher = {
  seal: async (text) => `sealed:${Buffer.from(text).toString('base64')}`,
  open: async (sealed) => sealed.map((each) => (each.startsWith('sealed:') ? Buffer.from(each.slice(7), 'base64').toString() : null)),
};
let files = 0;
const trigger = { id: 'night0001', name: 'Night', cwd: app };

async function setup(file = path.join(base, `vault-${files++}.json`)) {
  const vault = await Vault.open(file, cipher, 'keychain');
  return { file, vault, keys: new TriggerKeys(new VaultShelf(vault, 'trigger'), vault) };
}
const idOf = (vault: Vault, name: string, scope = 'all') => vault.list().find((key) => key.name === name && key.scope === scope)!.id;

describe('the saved keys linked to a trigger', () => {
  it('are given to its runs with the value they have then, and stay linked after a restart', async () => {
    const { file, vault, keys } = await setup();
    vault.set('API', { kind: 'all' }, 'api-old');
    vault.set('DB', { kind: 'project', path: app }, 'db-1');
    keys.link(trigger, [idOf(vault, 'API'), idOf(vault, 'DB', 'project')]);
    vault.replace(idOf(vault, 'API'), 'api-new');
    assert.deepEqual(keys.forRun(trigger), [{ name: 'API', value: 'api-new' }, { name: 'DB', value: 'db-1' }]);
    assert.deepEqual(keys.names(trigger.id), ['API', 'DB']);
    assert.equal(vault.list().find((key) => key.name === 'API')?.lastUsed?.by, 'Night');
    await vault.flush();
    assert.doesNotMatch(readFileSync(file, 'utf8'), /api-new|db-1/);
    const again = await setup(file);
    assert.deepEqual(again.keys.forRun(trigger).map((each) => each.value), ['api-new', 'db-1']);
    assert.deepEqual(again.vault.list().find((key) => key.name === 'API')?.triggers, [trigger.id]);
  });

  it('stop the run and say why once deleted, and work again once saved anew', async () => {
    const { vault, keys } = await setup();
    vault.set('API', { kind: 'all' }, 'api-1');
    keys.link(trigger, [idOf(vault, 'API')]);
    vault.remove(idOf(vault, 'API'));
    assert.deepEqual(keys.shown([trigger]).links[trigger.id], [{ name: 'API', scope: 'all', problem: 'gone' }]);
    assert.throws(() => keys.forRun(trigger), { message: st.triggers.linkedKeys(['API']) });
    assert.throws(() => keys.forRun(trigger, ['API']), { message: st.triggers.linkedKeys(['API']) });
    assert.deepEqual(keys.forRun(trigger, ['ELSE']), [], 'a script that does not name it still runs');
    vault.set('API', { kind: 'all' }, 'api-2');
    assert.deepEqual(keys.forRun(trigger), [{ name: 'API', value: 'api-2' }]);
  });

  it('say so when their value cannot be opened, and are not offered', async () => {
    const { file, vault, keys } = await setup();
    vault.set('API', { kind: 'all' }, 'api-1');
    keys.link(trigger, [idOf(vault, 'API')]);
    await vault.flush();
    const raw = JSON.parse(readFileSync(file, 'utf8'));
    raw.keys[0].sealed = 'from another keychain';
    writeFileSync(file, JSON.stringify(raw));
    const broken = await setup(file);
    assert.equal(broken.keys.shown([trigger]).links[trigger.id][0].problem, 'unreadable');
    assert.equal(broken.vault.list()[0].unreadable, true);
    assert.throws(() => broken.keys.forRun(trigger));
  });

  it('are those for every session or for its own project, never another’s nor another owner’s', async () => {
    const { vault, keys } = await setup();
    vault.set('THEIRS', { kind: 'project', path: other }, 'other-1');
    vault.set('MOD', { kind: 'mod', id: 'my-mod' }, 'mod-1');
    keys.link(trigger, [...vault.list().map((key) => key.id), 'unknown']);
    assert.deepEqual(keys.names(trigger.id), []);
    vault.set('DB', { kind: 'project', path: app }, 'db-1');
    keys.link(trigger, [idOf(vault, 'DB', 'project')]);
    const moved = { ...trigger, cwd: other };
    assert.equal(keys.shown([moved]).links[trigger.id][0].problem, 'otherProject');
    assert.throws(() => keys.forRun(moved));
  });

  it('take the place of the key pasted under that name, and the other way round', async () => {
    const { vault, keys } = await setup();
    vault.set('API', { kind: 'all' }, 'saved');
    vault.set('API', { kind: 'project', path: app }, 'project');
    keys.paste(trigger.id, [{ name: 'API', value: 'pasted' }]);
    keys.link(trigger, [idOf(vault, 'API')]);
    assert.deepEqual(keys.forRun(trigger), [{ name: 'API', value: 'saved' }]);
    keys.link(trigger, [idOf(vault, 'API', 'project')]);
    assert.deepEqual(keys.forRun(trigger), [{ name: 'API', value: 'project' }]);
    keys.paste(trigger.id, [{ name: 'API', value: 'pasted' }]);
    assert.deepEqual(keys.forRun(trigger), [{ name: 'API', value: 'pasted' }]);
    assert.deepEqual(keys.shown([trigger]).links, {});
  });

  it('go with the trigger, the saved key staying', async () => {
    const { vault, keys } = await setup();
    vault.set('API', { kind: 'all' }, 'api-1');
    keys.link(trigger, [idOf(vault, 'API')]);
    keys.prune((id) => id === trigger.id);
    assert.deepEqual(keys.names(trigger.id), ['API']);
    keys.prune(() => false);
    assert.deepEqual(keys.names(trigger.id), []);
    assert.equal(vault.lookup('API', app)?.value, 'api-1');
  });

  it('of a pipeline’s trigger follow the folder of its script', async () => {
    const { vault, keys } = await setup();
    vault.set('DB', { kind: 'project', path: app }, 'db-1');
    const launcher = { ...trigger, cwd: '', script: { cwd: app } as TriggerScript };
    keys.link(launcher, [idOf(vault, 'DB', 'project')]);
    assert.deepEqual(keys.forRun(launcher, ['DB']), [{ name: 'DB', value: 'db-1' }]);
  });

  it('are named beside the data for a server without the app, and never told to a phone', async () => {
    const { vault, keys } = await setup();
    vault.set('API', { kind: 'all' }, 'api-1');
    keys.link(trigger, [idOf(vault, 'API')]);
    const file = path.join(base, 'owners.json');
    writeVaultOwners(file, vault);
    assert.deepEqual(readVaultOwners(file)?.triggers, { [trigger.id]: ['API'] });
    const shown = keys.shown([trigger]);
    assert.doesNotMatch(JSON.stringify(shown), /api-1/);
    const phone = JSON.stringify(forDevice({ t: 'triggers', state: { ...NO_TRIGGERS, ...shown } }, DEFAULT_DEVICE_PERMISSIONS));
    assert.doesNotMatch(phone, /API|trigger-keys-/);
  });

  it('do not exist without a vault', () => {
    const keys = new TriggerKeys(new KeyFile(path.join(base, 'trigger-keys.json')), null);
    keys.paste(trigger.id, [{ name: 'TOKEN', value: 'tok-1' }]);
    keys.link(trigger, ['any']);
    assert.deepEqual(keys.forRun(trigger), [{ name: 'TOKEN', value: 'tok-1' }]);
    assert.deepEqual(keys.shown([trigger]), { keys: { [trigger.id]: ['TOKEN'] }, links: {}, projects: {} });
  });

  it('are named by their ids in the page’s message', () => {
    const message = { t: 'linkTriggerKeys', id: 'abc12345', keys: ['0f-1'] };
    assert.deepEqual(parseClientMessage(message), message);
    assert.equal(parseClientMessage({ ...message, keys: [] }), null);
    assert.equal(parseClientMessage({ ...message, keys: ['../x'] }), null);
  });
});
