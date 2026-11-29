// The agent's entry, run by its gate over ssh (`node --no-warnings agent/agent.ts <command>`):
//   info    what the machine runs, one JSON line;
//   attach  pipes stdin/stdout to the daemon, started when none answers (and restarted onto new files when idle);
//   daemon  the daemon itself (agent/daemon.ts).
import { spawn } from 'node:child_process';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { daemonAnswers, daemonLog, type RetireFrame, type RetireReply, socketPath, startDaemon } from './daemon.ts';
import { diskVersion, findClaude, machineFacts } from './rpc.ts';

const START_TIMEOUT_MS = 5000;
const RETRY_MS = 100;

const dir = process.env.OPEN_SPACE_AGENT_DIR || path.join(os.homedir(), '.open-space-agent');

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Asks the running daemon, if any, to make way for the files on disk; true when it does. */
function askRetire(file: string): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = net.connect(file);
    let text = '';
    const done = (ok: boolean) => { socket.destroy(); resolve(ok); };
    socket.setTimeout(START_TIMEOUT_MS, () => done(false));
    socket.on('connect', () => socket.write(`${JSON.stringify({ t: 'retireIfIdle', version: diskVersion() } satisfies RetireFrame)}\n`));
    socket.on('data', (chunk) => {
      text += chunk;
      if (!text.includes('\n')) return;
      try { done((JSON.parse(text) as RetireReply).ok === true); } catch { done(false); }
    });
    socket.on('error', () => done(false));
    socket.on('close', () => done(false));
  });
}

/** Waits until a daemon answers on `file` (or no longer does), for START_TIMEOUT_MS at most. */
async function waitFor(file: string, answering: boolean) {
  for (let waited = 0; (await daemonAnswers(file)) !== answering; waited += RETRY_MS) {
    if (waited >= START_TIMEOUT_MS) return false;
    await pause(RETRY_MS);
  }
  return true;
}

async function attach() {
  const file = socketPath(dir);
  if (await askRetire(file)) await waitFor(file, false);
  if (!(await daemonAnswers(file))) {
    // its own session (setsid), so it outlives this ssh connection
    spawn(process.execPath, ['--no-warnings', path.join(import.meta.dirname, 'agent.ts'), 'daemon'], { detached: true, stdio: 'ignore', windowsHide: true, env: { ...process.env, OPEN_SPACE_AGENT_DIR: dir } }).unref();
    if (!(await waitFor(file, true))) { process.stderr.write('open-space-agent: the daemon did not start\n'); process.exit(1); }
  }
  const socket = net.connect(file);
  socket.on('error', (error) => { process.stderr.write(`open-space-agent: ${error.message}\n`); process.exit(1); });
  socket.on('close', () => process.exit(0));
  process.stdin.on('end', () => socket.end());
  process.stdin.pipe(socket);
  socket.pipe(process.stdout);
}

async function daemon() {
  // Past the daemon's own guards, its state can no longer be trusted: it leaves, and the journals tell the next one
  // what was kept (its sessions' claude end with their stdin, and are `lost`).
  const crash = (error: unknown) => {
    daemonLog(dir, `crashed: ${error instanceof Error ? error.stack : String(error)}`);
    process.exit(1);
  };
  process.on('uncaughtException', crash);
  process.on('unhandledRejection', crash);
  let running: Awaited<ReturnType<typeof startDaemon>>;
  try {
    running = await startDaemon({ dir });
  } catch (error) {
    // another daemon answers: it is the one
    daemonLog(dir, `not started: ${error instanceof Error ? error.message : String(error)}`);
    process.exit(1);
  }
  running.retired.then(() => process.exit(0));
  const quit = () => { running.close().finally(() => process.exit(0)); };
  process.on('SIGTERM', quit);
  process.on('SIGINT', quit);
  // without a terminal: a closed ssh session never reaches it
  process.on('SIGHUP', () => {});
}

process.umask(0o077);
const command = process.argv[2];
if (command === 'info') {
  process.stdout.write(`${JSON.stringify({ installed: true, ...(await machineFacts(findClaude(), diskVersion(), 0)) })}\n`);
} else if (command === 'attach') {
  await attach();
} else if (command === 'daemon') {
  await daemon();
} else {
  process.stderr.write('usage: agent.ts info | attach | daemon\n');
  process.exit(1);
}
