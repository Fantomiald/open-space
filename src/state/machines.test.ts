import assert from 'node:assert/strict';
import { beforeEach, describe, it } from 'node:test';
import type { Machine } from '../../shared/machines.ts';
import type { ClientMessage } from '../../shared/protocol.ts';
import {
  askSubfolders, closePairing, commandAvailable, foldersToList, hearHostKey, hearMachines, hearSetup, hearSubfolders, machineOnline, machineProblem, parseRoots, remoteChoices, startScan, useMachines,
  type MachineForm,
} from './machines.ts';

const pi: Machine = { id: 'abcdefghij12', name: 'Pi', host: '192.168.1.20', port: 22, user: 'pi', network: 'lan', roots: ['/home/pi/code'] };
const form = (changes: Partial<MachineForm> = {}): MachineForm => ({ name: 'Pi', host: '192.168.1.20', port: '22', user: 'pi', network: 'lan', ...changes });

beforeEach(() => useMachines.setState({ received: false, machines: [], links: {}, pairing: {}, subfolders: {} }));

describe('adding a machine', () => {
  it('refuses an address that is not on the network chosen, and says which one fits', () => {
    assert.equal(machineProblem(form()), null);
    assert.deepEqual(machineProblem(form({ host: '100.101.102.103' })), { field: 'host', problem: 'useTailscale' });
    assert.deepEqual(machineProblem(form({ host: '8.8.8.8' })), { field: 'host', problem: 'notLan' });
    assert.deepEqual(machineProblem(form({ host: '192.168.1.20', network: 'tailscale' })), { field: 'host', problem: 'notTailscale' });
    assert.equal(machineProblem(form({ host: '100.101.102.103', network: 'tailscale' })), null);
  });

  it('leaves a name to the server, which resolves it', () => {
    assert.equal(machineProblem(form({ host: 'pi.local' })), null);
    assert.equal(machineProblem(form({ host: 'vps.tail1234.ts.net', network: 'tailscale' })), null);
  });

  it('refuses a port out of range and a user that is not a login', () => {
    assert.deepEqual(machineProblem(form({ port: '70000' })), { field: 'port', problem: 'invalid' });
    assert.deepEqual(machineProblem(form({ user: 'pi; rm' })), { field: 'user', problem: 'invalid' });
  });
});

describe('pairing a machine', () => {
  it('goes from the command to the key read, and ends once the key is pinned', () => {
    hearMachines([pi], { [pi.id]: { state: 'unpaired' } });
    hearSetup(pi.id, 'curl … | sh');
    startScan(pi.id);
    assert.equal(useMachines.getState().pairing[pi.id]?.scanning, true);
    hearHostKey(pi.id, 'SHA256:abc', undefined);
    assert.deepEqual(useMachines.getState().pairing[pi.id], { command: 'curl … | sh', step: 'scan', scanning: false, fingerprint: 'SHA256:abc' });
    hearMachines([{ ...pi, hostKey: 'ssh-ed25519 AAAA' }], { [pi.id]: { state: 'connecting' } });
    assert.deepEqual(useMachines.getState().pairing, {});
  });

  it('keeps the reason a key could not be read, for the user to retry', () => {
    hearSetup(pi.id, 'cmd');
    hearHostKey(pi.id, undefined, 'nothing answers');
    const { pairing } = useMachines.getState();
    assert.equal(pairing[pi.id]?.error, 'nothing answers');
    assert.equal(pairing[pi.id]?.fingerprint, undefined);
  });

  it('after "not the same", forgets the fingerprint: asking again reads the key afresh and nothing is pinned', () => {
    hearMachines([pi], { [pi.id]: { state: 'unpaired' } });
    hearSetup(pi.id, 'cmd');
    startScan(pi.id);
    hearHostKey(pi.id, 'SHA256:intruder', undefined);
    closePairing(pi.id);
    hearMachines([pi], { [pi.id]: { state: 'unpaired' } });
    assert.deepEqual(useMachines.getState().pairing, {});
    startScan(pi.id);
    assert.equal(useMachines.getState().pairing[pi.id]?.fingerprint, undefined, 'the refused fingerprint is not shown again');
    assert.equal(useMachines.getState().machines[0]?.hostKey, undefined);
  });

  it('forgets the pairing of a machine that was removed', () => {
    hearMachines([pi], {});
    hearSetup(pi.id, 'cmd');
    hearMachines([], {});
    assert.deepEqual(useMachines.getState().pairing, {});
  });
});

describe('the folders of a machine', () => {
  const roots = ['/home/pi/code', '/srv'];

  it('lists a folder and its siblings, but nothing outside the roots', () => {
    assert.deepEqual(foldersToList('/home/pi/code/app/', roots), ['/home/pi/code/app', '/home/pi/code']);
    assert.deepEqual(foldersToList('/home/pi/code', roots), ['/home/pi/code']);
    assert.deepEqual(foldersToList('/etc', roots), []);
    assert.deepEqual(foldersToList('/home/pi/codex', roots), [], 'a name that only starts like a root is not inside it');
  });

  it('keeps the answer for the folder it was asked for, and drops one that was not asked', () => {
    const sent: ClientMessage[] = [];
    askSubfolders((message) => { sent.push(message); return true; }, pi.id, '/home/pi/code/');
    const [question] = sent;
    assert.ok(question?.t === 'machineDirs');
    assert.equal(question.path, '/home/pi/code');
    hearSubfolders(question.id + 100, pi.id, '/home/pi/code', ['/home/pi/code/stray'], undefined);
    hearSubfolders(question.id, pi.id, '/home/pi/code', ['/home/pi/code/app'], undefined);
    assert.deepEqual(remoteChoices(pi.id, roots, '/home/pi/code/', useMachines.getState().subfolders), ['/home/pi/code', '/srv', '/home/pi/code/app']);
  });

  it('drops an answer that is not for the folder asked under its id, and one already taken', () => {
    const sent: ClientMessage[] = [];
    askSubfolders((message) => { sent.push(message); return true; }, pi.id, '/home/pi/code');
    const question = sent[0];
    assert.ok(question?.t === 'machineDirs');
    hearSubfolders(question.id, pi.id, '/home/pi/other', ['/home/pi/other/x'], undefined);
    hearSubfolders(question.id, 'zzzzzzzzzzzz', '/home/pi/code', ['/home/pi/code/y'], undefined);
    assert.deepEqual(useMachines.getState().subfolders, {});
    hearSubfolders(question.id, pi.id, '/home/pi/code', ['/home/pi/code/app'], undefined);
    hearSubfolders(question.id, pi.id, '/home/pi/code', ['/home/pi/code/late'], undefined);
    assert.deepEqual(remoteChoices(pi.id, ['/home/pi/code'], '/home/pi/code', useMachines.getState().subfolders), ['/home/pi/code', '/home/pi/code/app']);
  });

  it('reads one root per line, and sets apart what is not an absolute path', () => {
    assert.deepEqual(parseRoots('/home/pi/code/\n\n  /srv \n/srv\nrelative/dir'), { roots: ['/home/pi/code', '/srv'], invalid: ['relative/dir'] });
  });
});

describe('what a remote session lacks', () => {
  it('counts a session of this computer as always reachable, a remote one only while its link is online', () => {
    assert.equal(machineOnline({}, undefined), true);
    assert.equal(machineOnline({ [pi.id]: { state: 'offline', reason: 'x' } }, pi.id), false);
    assert.equal(machineOnline({ [pi.id]: { state: 'online', node: '24.1.0', claude: null, nodeOutdated: false } }, pi.id), true);
  });

  it('leaves out the commands that need a feature of this computer, for a remote session only', () => {
    assert.equal(commandAvailable(undefined, 'fork'), true);
    assert.equal(commandAvailable(pi.id, 'fork'), false);
    assert.equal(commandAvailable(pi.id, 'tag'), true);
  });
});
