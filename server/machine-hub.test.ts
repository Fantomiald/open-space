// What the Machines panel asks of the hub, with a real store: the host key it pins is the one it read, never one the
// page names, and a machine stays while sessions are on it.
import assert from 'node:assert/strict';
import { mkdtempSync, realpathSync, rmSync } from 'node:fs';
import { writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { st } from './i18n/index.ts';
import { MachineHub } from './machine-hub.ts';
import { fingerprint, MachineStore } from './machines.ts';

/** An ed25519 public key as OpenSSH writes it, from 32 bytes all `fill`. */
const hostKey = (fill: number) => {
  const type = Buffer.from('ssh-ed25519');
  const length = (bytes: Buffer) => { const prefix = Buffer.alloc(4); prefix.writeUInt32BE(bytes.length); return prefix; };
  const point = Buffer.alloc(32, fill);
  return `ssh-ed25519 ${Buffer.concat([length(type), type, length(point), point]).toString('base64')}`;
};
const SHOWN = hostKey(1);
const OTHER = hostKey(2);

const base = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'office-hub-')));
after(() => rmSync(base, { recursive: true, force: true }));
let count = 0;

// stands in for ssh-keygen
const keys = async (keyFile: string) => {
  await writeFile(keyFile, 'private', { mode: 0o600 });
  await writeFile(`${keyFile}.pub`, `${SHOWN} open-space\n`);
};

async function setup(sessions: { alive: boolean }[] = []) {
  const store = new MachineStore(path.join(base, String(++count)), { keys });
  await store.load();
  const hub = new MachineHub({ store, makeLink: () => null, scan: async () => SHOWN, sessionsOn: () => sessions, onWelcome: () => {}, broadcast: () => {} });
  const { id } = await hub.add({ name: 'Pi', host: 'pi.local', port: 22, user: 'pi', network: 'lan', roots: ['/home/pi/code'] });
  return { store, hub, id };
}

describe('pairing a machine', () => {
  it('pins only the key it read, once the fingerprint shown is that one', async () => {
    const { store, hub, id } = await setup();
    assert.deepEqual(await hub.scan(id), { fingerprint: fingerprint(SHOWN) });

    await assert.rejects(hub.pin(id, fingerprint(OTHER) ?? ''), { message: st.machines.fingerprintChanged });
    assert.equal(store.get(id)?.hostKey, undefined);

    await hub.pin(id, fingerprint(SHOWN) ?? '');
    assert.equal(store.get(id)?.hostKey, SHOWN);
  });

  it('pins nothing before a key was read', async () => {
    const { store, hub, id } = await setup();
    await assert.rejects(hub.pin(id, fingerprint(SHOWN) ?? ''), { message: st.machines.notScanned });
    assert.equal(store.get(id)?.hostKey, undefined);
  });
});

describe('removing a machine', () => {
  it('is refused while a session is on it, even a closed one', async () => {
    const { store, hub, id } = await setup([{ alive: false }]);
    await assert.rejects(hub.remove(id), { message: st.machines.hasSessions(1) });
    assert.ok(store.get(id));
  });

  it('removes it once no session is on it', async () => {
    const { store, hub, id } = await setup();
    await hub.remove(id);
    assert.equal(store.get(id), null);
  });
});
