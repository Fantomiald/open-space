// A session on a remote machine, from the SessionManager down to the real daemon (agent/daemon.ts, with
// agent/fixtures/fake-claude.mjs for claude): what ssh would carry is the daemon's socket itself.
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { PassThrough } from 'node:stream';
import { after, describe, it } from 'node:test';
import { startDaemon } from '../agent/daemon.ts';
import type { HubFrame } from '../shared/agent-protocol.ts';
import type { Machine } from '../shared/machines.ts';
import type { OfficeEvent, ServerMessage } from '../shared/protocol.ts';
import { attachmentsFolder } from './attachments.ts';
import type { Config } from './config.ts';
import { st } from './i18n/index.ts';
import { type LinkChannel, MachineLink } from './machine-link.ts';
import { SessionManager, type SessionLink } from './sessions.ts';

const claude = { command: process.execPath, args: [path.join(import.meta.dirname, '..', 'agent', 'fixtures', 'fake-claude.mjs')] };
const BUNDLE = { version: 'v-hub', files: [] };

// short: the daemon's socket is under it, and a unix socket's path has at most 104 bytes on macOS (its tmpdir is long)
const dir = realpathSync(mkdtempSync(path.join(tmpdir(), 'os-remote-')));
const work = path.join(dir, 'work');
const elsewhere = path.join(dir, 'elsewhere');
mkdirSync(work);
mkdirSync(elsewhere);
const agentDir = path.join(dir, 'agent');
let daemon = await startDaemon({ dir: agentDir, claude });
/** the links of every Open Space started here, ended even when a test fails half way */
const links: MachineLink[] = [];
after(async () => {
  for (const link of links) link.stop();
  await daemon.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
});

const machine: Machine = { id: 'abcdefghij12', name: 'Pi', host: '192.168.1.20', port: 22, user: 'pi', network: 'lan', roots: [work], hostKey: 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAB2MCIm6aEzgxoA5D5QlE3jv1jA2syLQDqPhEMaSnBT' };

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

let count = 0;

/** Open Space started: its sessions, and the link to the machine, wired as index.ts does it. */
async function openSpace(dataDir = path.join(dir, `data-${++count}`), idleMs = 60_000) {
  const messages: ServerMessage[] = [];
  const shells: string[] = [];
  /** the frames its sessions sent to the machine */
  const sent: HubFrame[] = [];
  /** writes lost on the way while set, as on a link that died without ssh noticing yet */
  const lossy = { writes: false };
  let current: Machine = machine;
  // the files of the machine as its readFile answers them: what is on this disk at the same path is another file
  const machineFiles = new Map<string, string>();
  const link = new MachineLink({ machine, transport: channelTo, bundle: () => BUNDLE, hubPort: 1, resolve: async () => ({ ok: true, ip: machine.host }), log: () => {} });
  // the folders of this disk include the machine's: what refuses a remote session below is its machine, not the roots
  const config: Config = { port: 0, hooksPort: 0, modsPort: 0, roots: [work, elsewhere], rootsLocked: false, dataDir, maxLive: 8, idleMs, passthrough: [] };
  const manager = new SessionManager({
    config, spawnProcess: null, broadcast: (message) => messages.push(message), log: () => {}, graceMs: 40,
    runShell: async (command) => { shells.push(command); return { code: 0, stdout: '', stderr: '', ms: 1, timedOut: false, stopped: false }; },
    machines: { machine: (id) => (id === machine.id ? current : null), link: (id) => (id === machine.id ? access : null) },
  });
  const access: SessionLink = {
    listen: (sid, listener) => link.listen(sid, listener),
    onWelcome: (listener) => link.onWelcome(listener),
    send: (frame) => {
      sent.push(frame);
      if (lossy.writes && frame.t === 'write') return link.state.state === 'online';
      return link.send(frame);
    },
    known: (sid) => link.known(sid),
    rpc: ((method, params) => {
      const there = method === 'readFile' ? machineFiles.get((params as { path: string }).path) : undefined;
      return there === undefined ? link.rpc(method, params) : Promise.resolve({ data: Buffer.from(there).toString('base64') });
    }) as MachineLink['rpc'],
    get state() { return link.state; },
    get machineFacts() { return link.machineFacts; },
  };
  links.push(link);
  link.onWelcome((sessions) => manager.machineWelcome(machine.id, sessions));
  await manager.init();
  link.start();
  await settled(() => link.state.state === 'online');
  const events = (id: string): OfficeEvent[] => manager.logSince(id, 0).events.map((logged) => logged.ev);
  const said = (id: string, text: string) => events(id).some((ev) => ev.k === 'say' && ev.text === text);
  const alive = (id: string) => manager.sessionsOn(machine.id).some((session) => session.id === id && session.alive);
  const stop = async () => { link.stop(); await manager.shutdown(); };
  const setRoots = (roots: string[]) => { current = { ...machine, roots }; manager.machineRootsChanged(machine.id); };
  return { manager, link, messages, shells, sent, lossy, dataDir, events, said, alive, stop, machineFiles, setRoots };
}

const daemonAlive = () => (JSON.parse(readFileSync(path.join(agentDir, 'run', 'daemon.json'), 'utf8')) as { alive: number }).alive;

describe('a session on a remote machine', () => {
  it('works in the folder the machine resolved, and talks with the claude there', async () => {
    const office = await openSpace();
    const info = await office.manager.create({ cwd: `${work}${path.sep}`, machine: machine.id });
    assert.equal(info.cwd, work);
    assert.equal(info.machine, machine.id);
    office.manager.send(info.id, 'hello');
    await settled(() => office.said(info.id, 'hi'));
    await office.manager.close(info.id);
    await office.stop();
  });

  it('is refused outside the machine’s roots', async () => {
    const office = await openSpace();
    await assert.rejects(office.manager.create({ cwd: elsewhere, machine: machine.id }), { message: st.sessions.outsideRoots });
    assert.equal(office.manager.list().length, 0);
    await office.stop();
  });

  it('goes on while Open Space is off, and a permission asked again on its return is shown once and answered', async () => {
    const first = await openSpace();
    const info = await first.manager.create({ cwd: work, machine: machine.id });
    first.manager.send(info.id, 'ask');
    await settled(() => first.events(info.id).some((ev) => ev.k === 'ask'));
    await first.stop();
    // the shutdown let the session go without stopping its claude
    assert.equal(daemonAlive(), 1);

    const second = await openSpace(first.dataDir);
    // followed again at once, but its question is open again only once the daemon asked it again (after the replay)
    await settled(() => second.alive(info.id) && (second.manager.list().find((listed) => listed.id === info.id)?.permissions.length ?? 0) > 0);
    const asks = second.events(info.id).flatMap((ev) => (ev.k === 'ask' ? [ev.requestId] : []));
    assert.equal(asks.length, 1);
    second.manager.answer(info.id, asks[0], 'allow');
    await settled(() => second.said(info.id, 'answered allow'));
    // the call seen starting before Open Space went off ends in the thread with its result
    assert.deepEqual(second.events(info.id).filter((ev) => ev.k === 'act_done').map((ev) => ev.k === 'act_done' && [ev.id, ev.ok]), [['bash-1', true]]);
    await second.manager.close(info.id);
    await second.stop();
  });

  it('let go by its machine at rest while Open Space was off, waits for a message on its return', async () => {
    const first = await openSpace(undefined, 1500);
    const info = await first.manager.create({ cwd: work, machine: machine.id });
    first.manager.send(info.id, 'hello');
    await settled(() => first.said(info.id, 'hi') && first.manager.list().some((listed) => listed.id === info.id && listed.state === 'wait'));
    const seen = first.manager.list().find((listed) => listed.id === info.id)?.remoteSeq ?? 0;
    await first.stop();
    await settled(() => daemonAlive() === 0);

    const second = await openSpace(first.dataDir, 1500);
    // its exit, kept by the daemon, has come through
    await settled(() => (second.manager.list().find((listed) => listed.id === info.id)?.remoteSeq ?? 0) > seen);
    const session = second.manager.list().find((listed) => listed.id === info.id);
    assert.equal(session?.state, 'wait');
    assert.equal(second.alive(info.id), false);
    assert.equal(second.events(info.id).some((ev) => ev.k === 'error'), false);
    // followed again once, and its next message starts a new process that hears nothing of the one before
    assert.equal(second.sent.filter((frame) => frame.t === 'resume' && frame.sid === info.id).length, 1);
    second.manager.send(info.id, 'hello');
    await settled(() => second.events(info.id).filter((ev) => ev.k === 'say' && ev.text === 'hi').length === 2 && second.manager.list().some((listed) => listed.id === info.id && listed.state === 'wait'));
    assert.equal(second.events(info.id).filter((ev) => ev.k === 'say' && ev.text === 'hi').length, 2);
    await second.manager.forget(info.id);
    await second.stop();
  });

  it('keeps a permission open while its machine is offline, and takes the answer once it is back', async () => {
    const office = await openSpace();
    const info = await office.manager.create({ cwd: work, machine: machine.id });
    office.manager.send(info.id, 'ask');
    await settled(() => office.events(info.id).some((ev) => ev.k === 'ask'));
    const requestId = office.manager.list().find((listed) => listed.id === info.id)?.permissions[0]?.requestId ?? '';
    office.link.stop();
    assert.throws(() => office.manager.answer(info.id, requestId, 'allow'), { message: st.machines.answerOffline });
    assert.deepEqual(office.manager.list().find((listed) => listed.id === info.id)?.permissions.map((wait) => wait.requestId), [requestId]);
    office.link.start();
    await settled(() => office.link.state.state === 'online');
    office.manager.answer(info.id, requestId, 'allow');
    await settled(() => office.said(info.id, 'answered allow'));
    await office.manager.close(info.id);
    await office.stop();
  });

  it('gets a message lost by a link that died unnoticed once the machine is back, and only once', async () => {
    const office = await openSpace();
    const info = await office.manager.create({ cwd: work, machine: machine.id });
    office.manager.send(info.id, 'hello');
    await settled(() => office.said(info.id, 'hi'));
    const reconnect = async () => {
      office.link.stop();
      office.link.start();
      await settled(() => office.link.state.state === 'online');
    };
    office.lossy.writes = true;
    office.manager.send(info.id, 'many 1');
    office.lossy.writes = false;
    await reconnect();
    await settled(() => office.said(info.id, 'line 0'));
    // the daemon said it took it: not sent again
    await reconnect();
    office.manager.send(info.id, 'hello');
    await settled(() => office.events(info.id).filter((ev) => ev.k === 'say' && ev.text === 'hi').length === 2);
    assert.equal(office.events(info.id).filter((ev) => ev.k === 'say' && ev.text === 'line 0').length, 1);
    await office.manager.close(info.id);
    await office.stop();
  });

  it('has its machine forget what it kept of it once closed', async () => {
    const office = await openSpace();
    const info = await office.manager.create({ cwd: work, machine: machine.id });
    office.manager.send(info.id, 'hello');
    await settled(() => office.said(info.id, 'hi'));
    const kept = path.join(agentDir, 'sessions', `${office.manager.list().find((listed) => listed.id === info.id)?.conversationId ?? info.id}.json`);
    assert.ok(existsSync(kept));
    await office.manager.close(info.id);
    await settled(() => !existsSync(kept));
    await office.stop();
  });

  it('shows a file it sends as its machine has it, never the file at that path on this disk', async () => {
    const office = await openSpace();
    const file = path.join(work, 'note.txt');
    writeFileSync(file, 'here');
    office.machineFiles.set(file, 'there');
    const info = await office.manager.create({ cwd: work, machine: machine.id });
    office.manager.send(info.id, `send ${file}`);
    await settled(() => office.events(info.id).some((ev) => ev.k === 'files'));
    const sent = office.events(info.id).flatMap((ev) => (ev.k === 'files' ? ev.files : []));
    assert.equal(readFileSync(path.join(attachmentsFolder(office.dataDir), sent[0]?.stored ?? ''), 'utf8'), 'there');
    await office.manager.close(info.id);
    await office.stop();
  });

  it('starts no more once its folder is out of its machine\'s roots', async () => {
    const office = await openSpace();
    const info = await office.manager.create({ cwd: work, machine: machine.id });
    office.setRoots([elsewhere]);
    assert.throws(() => office.manager.send(info.id, 'hello'), { message: st.sessions.folderGone });
    await office.manager.close(info.id);
    await office.stop();
  });

  it('starts in a folder resolved through a root that is a symlink', async (t) => {
    const real = path.join(dir, 'ssd');
    const linked = path.join(dir, 'projets');
    mkdirSync(real, { recursive: true });
    try { symlinkSync(real, linked, 'dir'); } catch { t.skip('symlinks are not permitted here'); return; }
    const office = await openSpace();
    office.setRoots([linked]);
    // the machine stored the folder by its real path, the root as typed is the link
    const info = await office.manager.create({ cwd: linked, machine: machine.id });
    assert.equal(info.cwd, real);
    await settled(() => { try { office.manager.send(info.id, 'hello'); return true; } catch { return false; } });
    await settled(() => office.said(info.id, 'hi'));
    await office.manager.close(info.id);
    await office.stop();
  });

  it('refuses what works on this disk: its files, the shell, a worktree', async () => {
    const office = await openSpace();
    const info = await office.manager.create({ cwd: work, machine: machine.id });
    const unsupported = { message: st.machines.unsupported };
    assert.throws(() => office.manager.localFolder(info.id, 'files'), unsupported);
    await assert.rejects(async () => office.manager.shell(info.id, 'ls'), unsupported);
    assert.deepEqual(office.shells, []);
    await assert.rejects(office.manager.create({ cwd: work, machine: machine.id, isolate: {} }), unsupported);
    assert.equal(office.manager.list().length, 1);
    await office.manager.close(info.id);
    await office.stop();
  });

  // last: its machine's daemon starts again, without the processes it had
  it('lost with its machine\'s restart, waits for a message with an error in its thread', async () => {
    const first = await openSpace();
    const info = await first.manager.create({ cwd: work, machine: machine.id });
    first.manager.send(info.id, 'hello');
    await settled(() => first.said(info.id, 'hi'));
    await first.stop();
    await daemon.close();
    daemon = await startDaemon({ dir: agentDir, claude });

    const second = await openSpace(first.dataDir);
    await settled(() => second.events(info.id).some((ev) => ev.k === 'error'));
    assert.equal(second.manager.list().find((listed) => listed.id === info.id)?.state, 'wait');
    assert.equal(second.alive(info.id), false);
    await second.manager.forget(info.id);
    await second.stop();
  });
});
