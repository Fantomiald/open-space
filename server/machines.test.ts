import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import type { Machine } from '../shared/machines.ts';
import { st } from './i18n/index.ts';
import { findSsh, fingerprint, MAX_MACHINES, MachineStore, parseKeyscan, resolveMachineAddress, sshArgs } from './machines.ts';

// a real key and what `ssh-keygen -lf` printed for it (OpenSSH for Windows 9.5)
const PUBLIC_KEY = 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAB2MCIm6aEzgxoA5D5QlE3jv1jA2syLQDqPhEMaSnBT';
const FINGERPRINT = 'SHA256:RBJ38mfRTHRKXAXgXSO7Yl9e5v8tFjd1Nn5mEd0yRv0';

describe('host keys', () => {
  it('shows the fingerprint ssh-keygen shows', () => {
    assert.equal(fingerprint(PUBLIC_KEY), FINGERPRINT);
  });

  it('takes the ed25519 key from ssh-keyscan, and none from a line that only looks like one', () => {
    assert.equal(parseKeyscan(`# 192.168.1.20:22 SSH-2.0-OpenSSH_9.6\n192.168.1.20 ${PUBLIC_KEY}\n`), PUBLIC_KEY);
    assert.equal(parseKeyscan('192.168.1.20 ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQ\n'), null);
    // right type, but a blob that is not an ed25519 key
    assert.equal(parseKeyscan(`192.168.1.20 ssh-ed25519 ${Buffer.from('ssh-ed25519 but not a key').toString('base64')}\n`), null);
  });
});

describe('where a machine is reached', () => {
  const lookup = (addresses: string[]) => async () => addresses.map((address) => ({ address, family: address.includes(':') ? 6 : 4 }));
  const tailnet = (peers: Record<string, { DNSName: string; TailscaleIPs: string[]; Online: boolean }>) => async () => ({ BackendState: 'Running', Peer: peers });
  const pi = { DNSName: 'pi.tail875b6e.ts.net.', TailscaleIPs: ['100.101.102.103', 'fd7a:115c:a1e0::1'], Online: true };

  it('goes to a private address of the local network, and nowhere public', async () => {
    assert.deepEqual(await resolveMachineAddress({ host: 'pi.local', network: 'lan' }, { lookup: lookup(['fe80::1', '192.168.1.20']) }), { ok: true, ip: '192.168.1.20' });
    assert.deepEqual(await resolveMachineAddress({ host: '8.8.8.8', network: 'lan' }), { ok: false, reason: st.machines.publicAddress('8.8.8.8') });
    assert.deepEqual(await resolveMachineAddress({ host: '127.0.0.1', network: 'lan' }), { ok: false, reason: st.machines.publicAddress('127.0.0.1') });
  });

  it('refuses a name that resolves to a public address besides a private one', async () => {
    const check = await resolveMachineAddress({ host: 'pi.example.com', network: 'lan' }, { lookup: lookup(['192.168.1.20', '203.0.113.9']) });
    assert.deepEqual(check, { ok: false, reason: st.machines.publicAddress('203.0.113.9') });
  });

  it('sends a Tailscale address on the local network to Tailscale', async () => {
    assert.deepEqual(await resolveMachineAddress({ host: '100.101.102.103', network: 'lan' }), { ok: false, reason: st.machines.goTailscale('100.101.102.103') });
  });

  it('goes through Tailscale only to an online peer of the tailnet, by its address or its MagicDNS name', async () => {
    const status = tailnet({ pi });
    assert.deepEqual(await resolveMachineAddress({ host: '100.101.102.103', network: 'tailscale' }, { tailscaleStatus: status }), { ok: true, ip: '100.101.102.103' });
    // the name is Tailscale's own: no DNS asked, the peer's IPv4 address taken
    const noDns = async () => { throw new Error('no MagicDNS'); };
    assert.deepEqual(await resolveMachineAddress({ host: 'PI.tail875b6e.ts.net', network: 'tailscale' }, { tailscaleStatus: status, lookup: noDns }), { ok: true, ip: '100.101.102.103' });
    assert.deepEqual(await resolveMachineAddress({ host: '100.64.0.9', network: 'tailscale' }, { tailscaleStatus: status }), { ok: false, reason: st.machines.notPeer('100.64.0.9') });
    assert.deepEqual(await resolveMachineAddress({ host: '100.101.102.103', network: 'tailscale' }, { tailscaleStatus: tailnet({ pi: { ...pi, Online: false } }) }), { ok: false, reason: st.machines.peerOffline('100.101.102.103') });
    assert.deepEqual(await resolveMachineAddress({ host: '100.101.102.103', network: 'tailscale' }, { tailscaleStatus: async () => null }), { ok: false, reason: st.machines.noTailscale });
  });

  it('refuses a name resolving to addresses of two different peers', async () => {
    const other = { DNSName: 'nas.tail875b6e.ts.net.', TailscaleIPs: ['100.90.0.1'], Online: true };
    const check = await resolveMachineAddress({ host: 'box', network: 'tailscale' }, { tailscaleStatus: tailnet({ pi, other }), lookup: lookup(['100.101.102.103', '100.90.0.1']) });
    assert.deepEqual(check, { ok: false, reason: st.machines.notPeer('box') });
  });
});

describe('the ssh command line', () => {
  const machine = { id: 'abcdefghij12', user: 'pi', port: 2222 };
  const paths = { key: path.resolve('/office/machines/abcdefghij12/key'), knownHosts: path.resolve('/office/machines/abcdefghij12/known_hosts') };

  it('uses the machine’s key and pinned host key only, forwards nothing and ends with the gate’s command', () => {
    assert.deepEqual(sshArgs(machine, '192.168.1.20', paths, 'attach'), [
      '-T', '-F', 'none',
      '-o', `IdentityFile="${paths.key}"`, '-o', 'IdentitiesOnly=yes', '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes',
      '-o', `UserKnownHostsFile="${paths.knownHosts}"`, '-o', `GlobalKnownHostsFile="${paths.knownHosts}"`, '-o', 'HostKeyAlias=os-abcdefghij12', '-o', 'UpdateHostKeys=no',
      '-o', 'ServerAliveInterval=15', '-o', 'ServerAliveCountMax=3', '-o', 'ConnectTimeout=10',
      '-o', 'ClearAllForwardings=yes', '-o', 'ForwardAgent=no', '-o', 'ForwardX11=no', '-o', 'PermitLocalCommand=no', '-o', 'RequestTTY=no',
      '-p', '2222', '-l', 'pi', '192.168.1.20', 'attach',
    ]);
  });

  it('lets no value become an option of ssh', () => {
    assert.throws(() => sshArgs({ ...machine, user: '-oProxyCommand=touch /tmp/x' }, '192.168.1.20', paths, 'info'));
    assert.throws(() => sshArgs(machine, '-oProxyCommand=touch /tmp/x', paths, 'info'));
    // a host name is resolved first: only an IP reaches ssh
    assert.throws(() => sshArgs(machine, 'pi.local', paths, 'info'));
    assert.throws(() => sshArgs(machine, '192.168.1.20', paths, 'sh -c id' as 'info'));
  });

  it('keeps an Open Space folder with spaces or % whole (checked with OpenSSH 10.6), and refuses one ssh would read otherwise', () => {
    const office = path.resolve('/Users/Jean Dupont/100%/.open-space');
    const args = sshArgs(machine, '192.168.1.20', { key: path.join(office, 'key'), knownHosts: path.join(office, 'known_hosts') }, 'info');
    assert.ok(args.includes(`IdentityFile="${path.join(office.replace('%', '%%'), 'key')}"`));
    assert.ok(args.includes(`UserKnownHostsFile="${path.join(office.replace('%', '%%'), 'known_hosts')}"`));
    for (const odd of ['/Users/a"b', '/Users/$' + '{HOME}']) {
      assert.throws(() => sshArgs(machine, '192.168.1.20', { ...paths, key: path.resolve(odd, 'key') }, 'info'));
    }
  });
});

describe('finding OpenSSH', () => {
  it('falls back on Windows’ own OpenSSH when PATH has none', () => {
    const folder = 'C:\\Windows\\System32\\OpenSSH';
    const present = new Set(['ssh.exe', 'ssh-keygen.exe', 'ssh-keyscan.exe'].map((name) => `${folder}\\${name}`));
    assert.deepEqual(findSsh({ PATH: 'C:\\Tools', SystemRoot: 'C:\\Windows' }, 'win32', (file) => present.has(file)), {
      ssh: `${folder}\\ssh.exe`, keygen: `${folder}\\ssh-keygen.exe`, keyscan: `${folder}\\ssh-keyscan.exe`,
    });
    assert.equal(findSsh({ PATH: '/usr/bin' }, 'linux', () => false), null);
  });
});

describe('the machines file', () => {
  const base = realpathSync(mkdtempSync(path.join(os.tmpdir(), 'office-machines-')));
  after(() => rmSync(base, { recursive: true, force: true }));
  let count = 0;
  const officeDir = () => path.join(base, String(++count));
  // stands in for ssh-keygen: the store's job is where the pair goes and what is kept of it
  const keys = async (keyFile: string) => {
    await writeFile(keyFile, 'private', { mode: 0o600 });
    await writeFile(`${keyFile}.pub`, `${PUBLIC_KEY} open-space\n`);
  };
  const fields = { name: 'Pi du salon', host: 'Pi.local', port: 22, user: 'pi', network: 'lan', roots: ['/home/pi/code'] };

  it('keeps an added machine across restarts, with its own key, and its pinned key in a known_hosts of its own', async () => {
    const dir = officeDir();
    const store = new MachineStore(dir, { keys });
    const added = await store.add(fields);
    assert.ok(added);
    assert.match(added.id, /^[a-z0-9]{12}$/);
    assert.equal(await store.authorizedKeyOf(added.id), `${PUBLIC_KEY} open-space`);
    await store.update(added.id, { hostKey: PUBLIC_KEY });
    assert.equal(readFileSync(store.paths(added.id).knownHosts, 'utf8'), `os-${added.id} ${PUBLIC_KEY}\n`);

    const reopened = new MachineStore(dir, { keys });
    await reopened.load();
    assert.deepEqual(reopened.list(), [{ id: added.id, name: 'Pi du salon', host: 'pi.local', port: 22, user: 'pi', network: 'lan', roots: ['/home/pi/code'], hostKey: PUBLIC_KEY }]);
  });

  it('refuses fields that do not validate', async () => {
    const store = new MachineStore(officeDir(), { keys });
    assert.equal(await store.add({ ...fields, user: '-oProxyCommand=x' }), null);
    assert.equal(await store.add({ ...fields, host: '-oProxyCommand=x' }), null);
    assert.equal(await store.add({ ...fields, port: 70000 }), null);
    assert.equal(await store.add({ ...fields, roots: ['code'] }), null);
    assert.equal(await store.add({ ...fields, network: 'internet' }), null);
    assert.deepEqual(store.list(), []);
  });

  it('drops the entries of the file that do not validate, and keeps the others', async () => {
    const dir = officeDir();
    const good: Machine = { id: 'abcdefghij12', name: 'VPS', host: 'vps.tail875b6e.ts.net', port: 22, user: 'ubuntu', network: 'tailscale', roots: ['/srv'] };
    const stored = [good, { ...good, id: 'BAD' }, { ...good, id: 'abcdefghij13', user: '-oProxyCommand=x' }, { ...good, id: 'abcdefghij14', hostKey: 'ssh-ed25519 AAAA' }, 'junk'];
    mkdirSync(dir, { recursive: true });
    writeFileSync(path.join(dir, 'machines.json'), JSON.stringify({ version: 1, machines: stored }));
    const store = new MachineStore(dir, { keys });
    await store.load();
    assert.deepEqual(store.list(), [good]);
  });

  it('deletes a removed machine’s folder, its key with it', async () => {
    const store = new MachineStore(officeDir(), { keys });
    const added = await store.add(fields);
    assert.ok(added);
    assert.equal(await store.remove(added.id), true);
    assert.equal(existsSync(store.paths(added.id).dir), false);
    assert.deepEqual(store.list(), []);
  });

  it('never holds more than MAX_MACHINES, even added all at once', async () => {
    const store = new MachineStore(officeDir(), { keys });
    const added = await Promise.all(Array.from({ length: MAX_MACHINES + 1 }, () => store.add(fields)));
    assert.equal(added.filter(Boolean).length, MAX_MACHINES);
    assert.equal(store.list().length, MAX_MACHINES);
  });

  it('unpins the key when the address, port or network changes, and only then', async () => {
    const store = new MachineStore(officeDir(), { keys });
    const added = await store.add({ ...fields, hostKey: PUBLIC_KEY });
    assert.ok(added);
    assert.equal((await store.update(added.id, { name: 'Pi', hostKey: undefined }))?.hostKey, PUBLIC_KEY);
    assert.equal((await store.update(added.id, { port: 2222 }))?.hostKey, undefined);
    assert.equal(existsSync(store.paths(added.id).knownHosts), false);
    // a change that pins the new machine's key along with its address keeps it
    assert.equal((await store.update(added.id, { host: '192.168.1.30', hostKey: PUBLIC_KEY }))?.hostKey, PUBLIC_KEY);
  });

  it('closes again a machine’s folder and key left readable by others', { skip: process.platform === 'win32' }, async () => {
    const dir = officeDir();
    const store = new MachineStore(dir, { keys });
    const added = await store.add(fields);
    assert.ok(added);
    const paths = store.paths(added.id);
    chmodSync(paths.dir, 0o755);
    chmodSync(paths.key, 0o644);
    await new MachineStore(dir, { keys }).load();
    assert.equal(statSync(paths.dir).mode & 0o777, 0o700);
    assert.equal(statSync(paths.key).mode & 0o777, 0o600);
  });
});
