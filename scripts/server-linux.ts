// The Rust server built and tried on Linux, in containers: its clippy and tests, the contract with no Node on the PATH of
// the server, then the release program on the oldest systems it is for. It needs Docker, and works on a copy of the files.
//
//   node scripts/server-linux.ts [arm64] [x64]
//
// What it builds is kept in the Docker volumes snowkite-server-linux-*, so that the next run is short. A processor that
// is emulated is slow, and some tests of time and of missing programs fail there.
import { spawnSync, type SpawnSyncOptionsWithStringEncoding } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const PROCESSORS: Record<string, string> = { arm64: 'linux/arm64', x64: 'linux/amd64' };
/** Ubuntu 22.04 has glibc 2.35, Debian 12 has 2.36 */
const OLDEST_GLIBC = '2.35';
const SYSTEMS = ['debian:12', 'ubuntu:22.04'];
const PROGRAM = '/target/release/snowkite-server';
const DICTATION = '/target/release/snowkite-dictation';

// Node is in /opt/node, away from the system's own folders, so that it can be taken off the server's PATH
const IMAGE = `FROM node:24-bookworm-slim AS node
FROM rust:1.100.1-bookworm
COPY --from=node /usr/local /opt/node
RUN rustup component add clippy && useradd --create-home snowkite && mkdir -p /target /work /home/snowkite/.npm /usr/local/cargo/registry \\
  && chown snowkite /target /work /home/snowkite/.npm /usr/local/cargo/registry
ENV PATH=/opt/node/bin:$PATH
USER snowkite
`;

// The stand-ins of the contract are Node scripts: they are given node's whole path, and the server is started
// through a script that takes that folder off its PATH.
const TESTS = String.raw`set -eu
tar -C /src --exclude=.git --exclude=node_modules --exclude=target --exclude=out --exclude=dist --exclude=release -cf - . | tar -C /work -xf -
cd /work
grep -rlF '#!/usr/bin/env node' contract server/fixtures | xargs sed -i 's|#!/usr/bin/env node|#!/opt/node/bin/node|g'
# the agent added in the made up data folder is a script too
sed -i 's|"customCommand": "node |"customCommand": "/opt/node/bin/node |' contract/office-data.ts
cat > /work/without-node <<'EOF'
#!/bin/sh
PATH=$(printf %s "$PATH" | tr : '\n' | grep -vx /opt/node/bin | paste -sd:)
export PATH
if command -v node >/dev/null; then echo 'node is still on the PATH of the server' >&2; exit 1; fi
exec /target/debug/snowkite-server "$@"
EOF
chmod +x /work/without-node
npm ci --ignore-scripts --no-audit --no-fund
npm run build
# kept in the volume of CARGO_TARGET_DIR; on a line of its own so that a fetch that fails ends the run
SHERPA_ONNX_LIB_DIR=$(node scripts/speech-engines.mjs "linux-$(node -p process.arch)")
export SHERPA_ONNX_LIB_DIR
cargo clippy --manifest-path server/Cargo.toml --workspace --all-targets --locked -- -D warnings
cargo test --manifest-path server/Cargo.toml --workspace --locked --no-fail-fast
cargo build --manifest-path server/Cargo.toml --locked
SNOWKITE_SERVER_CMD=/work/without-node npm run contract
cargo build --manifest-path server/Cargo.toml --release --locked --workspace
`;

// it has no --version: without a model it ends with 1 once its libraries are loaded, where a library that cannot be is
// 127. Its stdin is held open, as its end is another way out
const STARTS = 'sleep 5 | "$0"; test $? = 1';

/**
 * How the container runs `script`: Docker passes Ctrl+C on to its first process alone, and a shell busy with a step
 * would go on after it. This one only waits, so it can leave at once, and the container ends with it.
 */
export function interruptible(script: string): string[] {
  return ['sh', '-c', 'trap "exit 130" INT TERM HUP; sh -c "$1" & wait $!', 'sh', script];
}

/** The newest version of glibc named in the symbols `objdump -T` lists, null when none is. */
export function newestGlibc(symbols: string): string | null {
  const versions = [...symbols.matchAll(/GLIBC_(\d+\.\d+)/g)].map((found) => found[1]!);
  return versions.reduce<string | null>((newest, version) => (newest === null || newer(version, newest) ? version : newest), null);
}

export function newer(version: string, than: string): boolean {
  return version.localeCompare(than, 'en', { numeric: true }) > 0;
}

/** The processors to try, each with Docker's name for it: both unless some are named; null for one it does not know. */
export function platforms(named: string[]): [string, string][] | null {
  const wanted = named.length ? named : Object.keys(PROCESSORS);
  return wanted.every((name) => Object.hasOwn(PROCESSORS, name)) ? wanted.map((name) => [name, PROCESSORS[name]!]) : null;
}

class Failure extends Error {}

/** Runs docker and gives what it wrote when asked to keep it. */
function docker(what: string, args: string[], options: Partial<SpawnSyncOptionsWithStringEncoding> = {}): string {
  // DOCKER names another program that takes the same commands, as CARGO does for server.ts
  const result = spawnSync(process.env.DOCKER || 'docker', args, { stdio: 'inherit', encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, ...options });
  if ((result.error as NodeJS.ErrnoException | undefined)?.code === 'ENOENT') throw new Failure('Docker is needed to try the server on Linux, and `docker` was not found.');
  if (result.error) throw new Failure(result.error.message);
  if (result.status !== 0) throw new Failure(`${what} failed.`);
  return result.stdout ?? '';
}

const KEPT = { stdio: ['ignore', 'pipe', 'inherit'] } satisfies Partial<SpawnSyncOptionsWithStringEncoding>;

function tryOn(name: string, platform: string): void {
  const image = `snowkite-server-linux:${name}`, target = `snowkite-server-linux-target-${name}:/target`;
  console.log(`\n== ${name}: the image`);
  // the Dockerfile on stdin: nothing of this folder is sent
  docker(`${name}: building the image`, ['build', '--platform', platform, '--tag', image, '-'], { input: IMAGE, stdio: ['pipe', 'inherit', 'inherit'] });
  const run = ['run', '--rm', '--init', '--platform', platform];
  console.log(`\n== ${name}: clippy, tests, contract and release build`);
  docker(`${name}: the tests`, [...run, '--volume', `${ROOT}:/src:ro`, '--volume', target,
    '--volume', `snowkite-server-linux-cargo-${name}:/usr/local/cargo/registry`, '--volume', `snowkite-server-linux-npm-${name}:/home/snowkite/.npm`,
    '--env', 'CARGO_TARGET_DIR=/target', '--env', 'CARGO_PROFILE_DEV_DEBUG=0', image, ...interruptible(TESTS)]);
  const [asked] = [PROGRAM, DICTATION].map((program) => {
    const glibc = newestGlibc(docker(`${name}: reading ${program}`, [...run, '--volume', `${target}:ro`, image, 'objdump', '-T', program], KEPT));
    if (glibc === null || newer(glibc, OLDEST_GLIBC)) throw new Failure(`${name}: ${program} asks for glibc ${glibc}, more than ${OLDEST_GLIBC}.`);
    return glibc;
  });
  for (const system of SYSTEMS) {
    const version = docker(`${name}: starting on ${system}`, [...run, '--volume', `${target}:ro`, system, PROGRAM, '--version'], KEPT).trim();
    console.log(`${name}: ${version} starts on ${system} (glibc ${asked} at most)`);
    docker(`${name}: starting ${DICTATION} on ${system}`, [...run, '--volume', `${target}:ro`, system, 'sh', '-c', STARTS, DICTATION]);
  }
}

function main(named: string[]): number {
  const wanted = platforms(named);
  if (!wanted) {
    console.error(`node scripts/server-linux.ts [${Object.keys(PROCESSORS).join('] [')}]`);
    return 2;
  }
  try {
    for (const [name, platform] of wanted) tryOn(name, platform);
    return 0;
  } catch (error) {
    if (!(error instanceof Failure)) throw error;
    console.error(error.message);
    return 1;
  }
}

if (import.meta.main) process.exitCode = main(process.argv.slice(2));
