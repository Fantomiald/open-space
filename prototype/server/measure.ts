// One server, measured: what has to ship, the time to its first answer, its memory idle and while 8 sessions write, and
// the time from an agent's line to a client of the WebSocket. Made up data and a stand-in for claude (scripts/bench),
// free ports, a temporary folder. The figures are the server process alone, not the agents it starts.
//
//   node prototype/server/measure.ts --server node [--runs 3] [--seconds 20] [--json out.json]
//   node prototype/server/measure.ts --server bun
//   node prototype/server/measure.ts --server /path/to/a/program   (its folder is what ships)
//
// `node` and `bun` are the folders of prototype/server/bun/build.ts. Any other server works when it takes PORT,
// OFFICE_HOOKS_PORT, OFFICE_MODS_PORT, OFFICE_DIR, OFFICE_ROOTS and CLAUDE_BIN from the environment, prints its
// `http://…/pair?secret=…` link and speaks the same WebSocket. macOS and Linux.
import { execFile, execFileSync } from 'node:child_process';
import { once } from 'node:events';
import { chmodSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { parseArgs, promisify } from 'node:util';
import { until } from '../../scripts/bench/chrome.ts';
import { seed } from '../../scripts/bench/seed.ts';
import { connectDesk } from '../../scripts/bench/server.ts';
import { throwaway } from '../../scripts/bench/throwaway.ts';

const ROOT = path.resolve(import.meta.dirname, '../..');
const MB = 1024 ** 2;
// memory is read once the server has settled
const SETTLE_MS = 8_000;

export interface Figures { sizeMB: number; gzipMB: number; firstAnswerMs: number; idleMB: number; writingMB: number; delayP50Ms: number; delayP95Ms: number; delays: number }

const ROWS: [keyof Figures, string][] = [
  ['sizeMB', 'size with what must ship, MB'], ['gzipMB', 'the same, gzipped, MB'], ['firstAnswerMs', 'start to first answer, ms'],
  ['idleMB', 'memory idle, MB'], ['writingMB', 'memory with 8 sessions writing (peak), MB'],
  ['delayP50Ms', 'output to client p50, ms'], ['delayP95Ms', 'output to client p95, ms'], ['delays', 'lines timed a run'],
];

export function median(values: number[]) {
  const sorted = [...values].sort((a, b) => a - b), half = sorted.length >> 1;
  return sorted.length % 2 ? sorted[half] : (sorted[half - 1] + sorted[half]) / 2;
}

export function percentile(values: number[], rank: number) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.max(0, Math.ceil((rank / 100) * sorted.length) - 1)];
}

export function bytesOfTop(output: string) {
  const found = /^(?:\d+\s+)?([\d.]+)([KMG])[+-]?\s*$/m.exec(output);
  if (!found) throw new Error(`no memory in what top said: ${output}`);
  return Number(found[1]) * 1024 ** ('KMG'.indexOf(found[2]) + 1);
}

// not the sync one: while top runs, the client must go on reading, or the delays would be top's
const command = promisify(execFile);

/** What the process takes: the footprint Activity Monitor shows on macOS, the resident size on Linux. */
async function memory(pid: number) {
  if (process.platform === 'linux') return Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${pid}/status`, 'utf8'))![1]) * 1024;
  const { stdout } = await command('/usr/bin/top', ['-l', '1', '-pid', String(pid), '-stats', 'pid,mem']);
  return bytesOfTop(stdout.split(/^PID\s+/m)[1]);
}

export function serverNamed(name: string, node: string): { command: string; args: string[]; ship: string[] } {
  const out = path.join(import.meta.dirname, 'bun', 'out');
  if (name === 'node') return { command: node, args: [path.join(out, 'node', 'server', 'index.js')], ship: [node, path.join(out, 'node')] };
  const command = name === 'bun' ? path.join(out, 'bun', 'atrium') : path.resolve(name);
  return { command, args: [], ship: [path.dirname(command)] };
}

function files(entry: string): string[] {
  return statSync(entry).isDirectory() ? readdirSync(entry).flatMap((name) => files(path.join(entry, name))) : [entry];
}

function size(ship: string[]) {
  const all = ship.flatMap(files);
  const gzip = execFileSync('/bin/sh', ['-c', 'cat "$@" | gzip -6 | wc -c', 'sh', ...all], { encoding: 'utf8' });
  return { sizeMB: all.reduce((sum, file) => sum + statSync(file).size, 0) / MB, gzipMB: Number(gzip) / MB };
}

export function table(servers: Record<string, Figures>) {
  const names = Object.keys(servers);
  return [
    `| | ${names.join(' | ')} |`, `|---|${names.map(() => '---|').join('')}`,
    ...ROWS.map(([key, label]) => `| ${label} | ${names.map((name) => Math.round(servers[name][key] * 10) / 10).join(' | ')} |`),
  ].join('\n');
}

async function freePort() {
  const probe = net.createServer().listen(0, '127.0.0.1');
  await once(probe, 'listening');
  const { port } = probe.address() as net.AddressInfo;
  probe.close();
  return port;
}

async function run(name: string, seconds: number) {
  const here = throwaway();
  try {
    const data = seed(here.root, 200);
    const claude = path.join(here.root, 'claude');
    // the same stand-in on the same Node whatever the server runs on
    writeFileSync(claude, `#!/bin/sh\nexec "${process.execPath}" "${path.join(ROOT, 'scripts/bench/fake-claude.ts')}" "$@"\n`);
    chmodSync(claude, 0o755);
    const [port, hooks, mods] = [await freePort(), await freePort(), await freePort()];
    const env = {
      PATH: '/usr/bin:/bin', HOME: path.join(here.root, 'home'), TMPDIR: path.join(here.root, 'tmp'), SHELL: '/bin/sh',
      PORT: String(port), OFFICE_HOOKS_PORT: String(hooks), OFFICE_MODS_PORT: String(mods),
      OFFICE_DIR: data.office, OFFICE_ROOTS: data.roots, OFFICE_MAX_LIVE: '20', CLAUDE_BIN: claude,
    };
    const { command, args } = serverNamed(name, process.execPath);
    const from = performance.now();
    const server = here.run(command, args, { cwd: here.root, env, stdio: ['ignore', 'pipe', 'pipe'] });
    let said = '';
    const hear = (chunk: Buffer) => { said = `${said}${chunk.toString()}`.slice(-10_000); };
    server.stdout!.on('data', hear);
    server.stderr!.on('data', hear);
    let firstAnswerMs = 0;
    while (!firstAnswerMs) {
      if (server.exitCode !== null || performance.now() - from > 60_000) throw new Error(`no answer:\n${said}`);
      await fetch(`http://127.0.0.1:${port}/`).then(() => { firstAnswerMs = performance.now() - from; }, () => new Promise((resolve) => setTimeout(resolve, 2)));
    }
    const pair = await until('the server to print its link', 30, () => /http:\S+pair\?secret=\S+/.exec(said)?.[0]);
    const answer = await fetch(pair, { redirect: 'manual' });
    const desk = await connectDesk(port, answer.headers.getSetCookie().map((cookie) => cookie.split(';')[0]).join('; '));
    await new Promise((resolve) => setTimeout(resolve, SETTLE_MS));
    const idleMB = await memory(server.pid!) / MB;
    desk.reset();
    for (const sessionId of data.writers) desk.send({ t: 'send', sessionId, text: `write for ${seconds}s` });
    let writingMB = 0;
    const until_ = Date.now() + seconds * 1000;
    while (Date.now() < until_) {
      writingMB = Math.max(writingMB, await memory(server.pid!) / MB);
      await new Promise((resolve) => setTimeout(resolve, 500));
    }
    const writers = data.writers.filter((id) => desk.heard.writers.has(id)).length;
    if (writers < data.writers.length) throw new Error(`only ${writers} of the ${data.writers.length} sessions wrote:\n${said}`);
    const { delays } = desk.heard;
    return { firstAnswerMs, idleMB, writingMB, delayP50Ms: percentile(delays, 50), delayP95Ms: percentile(delays, 95), delays: delays.length };
  } finally {
    await here.remove();
  }
}

async function main() {
  const { values } = parseArgs({ options: { server: { type: 'string', multiple: true }, runs: { type: 'string', default: '3' }, seconds: { type: 'string', default: '20' }, json: { type: 'string' } } });
  const names = values.server ?? ['node', 'bun'];
  const all: Record<string, Awaited<ReturnType<typeof run>>[]> = {};
  // one run of each in turn, so that what else the computer does weighs on all of them
  for (let turn = 0; turn < Number(values.runs); turn++) {
    for (const name of names) {
      const one = await run(name, Number(values.seconds));
      all[name] = [...(all[name] ?? []), one];
    }
  }
  const medians: Record<string, Figures> = {};
  for (const name of names) {
    const shipped = size(serverNamed(name, process.execPath).ship);
    const timed = Object.fromEntries(Object.keys(all[name][0]).map((key) => [key, median(all[name].map((one) => one[key as keyof typeof one]))]));
    medians[name] = { ...shipped, ...timed } as Figures;
  }
  console.log(`\n${table(medians)}\n\nmedian of ${values.runs} runs, ${process.platform} ${process.arch}`);
  if (values.json) writeFileSync(values.json, `${JSON.stringify({ medians, runs: all }, null, 2)}\n`);
  process.exit(0);
}

if (process.argv[1] === import.meta.filename) await main();
