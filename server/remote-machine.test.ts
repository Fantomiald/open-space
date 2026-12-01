// The hub's side against the real daemon (agent/daemon.ts, with agent/fixtures/fake-claude.mjs for claude): what ssh
// would carry is the daemon's socket itself, which `agent.ts attach` pipes to on a machine.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import net from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { PassThrough } from 'node:stream';
import { after, it } from 'node:test';
import { startDaemon } from '../agent/daemon.ts';
import type { Machine } from '../shared/machines.ts';
import type { ExitInfo } from './claude-process.ts';
import type { Json } from './json.ts';
import { type LinkChannel, MachineLink } from './machine-link.ts';
import { spawnRemote } from './remote-process.ts';

const claude = { command: process.execPath, args: [path.join(import.meta.dirname, '..', 'agent', 'fixtures', 'fake-claude.mjs')] };
const machine: Machine = { id: 'abcdefghij12', name: 'Pi', host: '192.168.1.20', port: 22, user: 'pi', network: 'lan', roots: [], hostKey: 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAB2MCIm6aEzgxoA5D5QlE3jv1jA2syLQDqPhEMaSnBT' };
const BUNDLE = { version: 'v-hub', files: [] };

const dir = mkdtempSync(path.join(tmpdir(), 'office-remote-'));
const work = path.join(dir, 'work');
mkdirSync(work);
const daemon = await startDaemon({ dir, claude });
after(async () => {
  await daemon.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
});

/** `info` says the hub's agent is there; `attach` is a connection to the daemon's socket. */
function channelTo(command: string): LinkChannel {
  if (command === 'info') {
    const stdout = new PassThrough();
    const listeners: ((code: number | null) => void)[] = [];
    stdout.end(`${JSON.stringify({ installed: true, agentVersion: BUNDLE.version })}\n`);
    setImmediate(() => { for (const listener of listeners) listener(0); });
    return { stdin: new PassThrough(), stdout, stderr: new PassThrough(), kill: () => {}, onExit: (listener) => listeners.push(listener) };
  }
  const socket = net.connect(daemon.socketPath);
  socket.on('error', () => {});
  return { stdin: socket, stdout: socket, stderr: new PassThrough(), kill: () => socket.destroy(), onExit: (listener) => socket.on('close', () => listener(0)) };
}

async function settled(done: () => boolean) {
  const deadline = Date.now() + 10_000;
  while (!done()) {
    if (Date.now() > deadline) throw new Error('timed out');
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}

it('a permission asked while Open Space was away is asked again when it comes back, and its answer goes through', async () => {
  const link = new MachineLink({ machine, transport: channelTo, bundle: () => BUNDLE, hubPort: 1, resolve: async () => ({ ok: true, ip: '192.168.1.20' }), log: () => {} });
  const messages: Json[] = [];
  const exits: ExitInfo[] = [];
  link.start();
  await settled(() => link.state.state === 'online');
  const sid = randomUUID();
  const remote = spawnRemote(link, { cwd: work, sessionId: sid, resume: false, model: '', permissionMode: 'auto', name: 'Ada' }, { onMessage: (message) => messages.push(message), onExit: (info) => exits.push(info) }, 0);
  const asks = () => messages.filter((message) => message.type === 'control_request').length;
  remote.send('ask');
  await settled(() => asks() === 1);

  // Open Space goes away and comes back: the session never stopped waiting
  link.stop();
  assert.equal(remote.alive, true);
  link.start();
  await settled(() => asks() === 2);

  remote.answerPermission('perm-1', { allow: true, input: {}, updates: [] });
  await settled(() => messages.some((message) => message.type === 'result'));
  assert.ok(remote.lastSeq > 0);
  await remote.stop(500);
  assert.equal(exits.length, 1);
  link.stop();
});
