// server-measures.ts in a Linux container, with the size of what a computer without the app downloads and installs.
// Both sides are commits: what is not committed is not measured. Needs Docker and the network.
//   node scripts/bench/server-measures-linux.ts --base <ref> [--rounds 3]
// Writes scripts/bench/results/server-linux-<processor>.json and size-linux-<processor>.json, both or neither.
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { parseArgs } from 'node:util';
import { interruptible } from '../server-linux.ts';

const ROOT = path.join(import.meta.dirname, '..', '..');
const RESULTS = path.join(import.meta.dirname, 'results');

const IMAGE = `FROM node:24-bookworm-slim AS node
FROM rust:1.100.1-bookworm
COPY --from=node /usr/local /opt/node
RUN apt-get update && apt-get install -y procps xz-utils
ENV PATH=/opt/node/bin:$PATH
`;

/** The older server is installed as its guide says (npm ci, npm run build), this one from its archive. */
const measures = (rounds: number) => String.raw`set -eu
processor=$(node -p process.arch)
version=$(node -p process.versions.node)
mkdir -p /work/base /work/branch /tmp/node /tmp/server
# -m: dated now. With the commit's own dates, cargo takes the pieces a later commit left in /target for up to date
tar -xzmf /src/base.tar.gz -C /work/base
tar -xzmf /src/branch.tar.gz -C /work/branch
(cd /work/base && npm_config_cache=/tmp/npm-base npm ci --no-audit --no-fund && npm run build)
(cd /work/branch && npm ci --ignore-scripts --no-audit --no-fund && npm run build && node scripts/server.ts archive)
curl -fsSL -o /tmp/node.tar.xz "https://nodejs.org/dist/v$version/node-v$version-linux-$processor.tar.xz"
tar -xf /tmp/node.tar.xz -C /tmp/node
tar -xzf /work/branch/release/snowkite-server-*.tar.gz -C /tmp/server
node /work/branch/scripts/bench/ship-size.ts "/out/size-linux-$processor.json" \
  "base:server download=/tmp/node.tar.xz+/tmp/npm-base/_cacache+/src/base.tar.gz" \
  "branch:server download=$(echo /work/branch/release/snowkite-server-*.tar.gz)" \
  "base:server installed=/tmp/node+/work/base" \
  "branch:server installed=/tmp/server"
node /work/branch/scripts/bench/server-measures.ts --base /work/base --branch /work/branch --rounds ${rounds} --json "/out/server-linux-$processor.json"
`;

function run(command: string, args: string[], input?: string) {
  const result = spawnSync(command, args, { cwd: ROOT, stdio: [input === undefined ? 'inherit' : 'pipe', 'inherit', 'inherit'], input });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} ${args[0]} failed`);
}

const git = (...args: string[]) => execFileSync('/usr/bin/git', args, { cwd: ROOT, encoding: 'utf8' }).trim();

function main() {
  const { values } = parseArgs({ options: { base: { type: 'string' }, rounds: { type: 'string', default: '3' } } });
  const rounds = Number(values.rounds);
  if (!values.base || !Number.isInteger(rounds) || rounds < 1) throw new Error('usage: node scripts/bench/server-measures-linux.ts --base <ref> [--rounds 3]');
  const commits = { base: values.base, branch: 'HEAD' };
  const docker = process.env.DOCKER || 'docker';
  const folder = mkdtempSync(path.join(os.tmpdir(), 'snowkite-measures-'));
  try {
    const src = path.join(folder, 'src'), out = path.join(folder, 'out');
    for (const each of [src, out]) mkdirSync(each);
    for (const [side, ref] of Object.entries(commits)) run('/usr/bin/git', ['archive', '--format=tar.gz', '--output', path.join(src, `${side}.tar.gz`), ref]);
    run(docker, ['build', '--tag', 'snowkite-server-measures', '-'], IMAGE);
    run(docker, ['run', '--rm', '--init', '--volume', `${src}:/src:ro`, '--volume', `${out}:/out`,
      '--volume', 'snowkite-server-measures-cargo:/usr/local/cargo/registry', '--volume', 'snowkite-server-measures-target:/target',
      '--env', 'CARGO_TARGET_DIR=/target', 'snowkite-server-measures', ...interruptible(measures(rounds))]);
    const processor = process.arch;
    const file = path.join(out, `server-linux-${processor}.json`);
    const result = JSON.parse(readFileSync(file, 'utf8')) as { base: object; branch: object; machine: object };
    // inside the container there is no repository, and no name for the processor
    Object.assign(result.base, { commit: git('rev-parse', '--short=8', `${commits.base}^{commit}`) });
    Object.assign(result.branch, { commit: git('rev-parse', '--short=8', 'HEAD') });
    Object.assign(result.machine, { cpu: os.cpus()[0]?.model, container: true });
    writeFileSync(file, `${JSON.stringify(result, null, 2)}\n`);
    mkdirSync(RESULTS, { recursive: true });
    for (const name of [`server-linux-${processor}.json`, `size-linux-${processor}.json`]) copyFileSync(path.join(out, name), path.join(RESULTS, name));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

try {
  main();
} catch (error) {
  console.error((error as Error).message);
  process.exitCode = 1;
}
