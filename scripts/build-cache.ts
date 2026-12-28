import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

export type Workspace = 'server' | 'native';

export interface Place {
  root: string;
  cache: string;
  limitKilobytes: number;
}

const HERE: Place = {
  root: fileURLToPath(new URL('..', import.meta.url)),
  cache: process.env.SNOWKITE_BUILD_CACHE || path.join(os.homedir(), 'Library', 'Caches', 'snowkite-builds'),
  limitKilobytes: 15 * 1024 * 1024,
};
const TIED_TO_ONE_COPY: Record<Workspace, string[]> = {
  server: ['snowkite-server', 'common', 'coding', 'drivers', 'flows', 'shared', 'snowkite-dictation', 'sherpa-onnx-sys'],
  native: ['snowkite-rune', 'snowkite-core'],
};
const CARGO_LOCKS = ['.cargo-lock', '.cargo-build-lock', '.cargo-artifact-lock'];
const CACHE_TAG = 'Signature: 8a477f597d28d172789f06886806bc55\n';

const isManaged = () => process.platform === 'darwin' && !process.env.CI && !process.env.CARGO_TARGET_DIR;
const targetFolder = (place: Place, workspace: Workspace) => path.join(place.root, workspace, 'target');
const debugFolder = (place: Place, workspace: Workspace) => path.join(targetFolder(place, workspace), 'debug');
const remove = (folder: string) => rmSync(folder, { recursive: true, force: true });

function sharedFolder(place: Place, workspace: Workspace): string | null {
  const version = spawnSync(process.env.CARGO || 'cargo', ['--version', '--verbose'], { encoding: 'utf8' });
  if (version.status !== 0) return null;
  const hash = createHash('sha256').update(version.stdout);
  for (const file of ['Cargo.lock', 'Cargo.toml']) hash.update(readFileSync(path.join(place.root, workspace, file)));
  return path.join(place.cache, `${workspace}-${hash.digest('hex').slice(0, 12)}`);
}

function cloneLibraries(from: string, to: string, workspace: Workspace): boolean {
  const libraries = readdirSync(from).filter((name) => !TIED_TO_ONE_COPY[workspace].includes(name)).map((name) => path.join(from, name));
  if (!libraries.length) return false;
  const partial = `${to}.${process.pid}`;
  mkdirSync(partial, { recursive: true });
  try {
    const copied = spawnSync('/bin/cp', ['-cRp', ...libraries, partial], { stdio: 'ignore' }).status === 0;
    if (!copied || existsSync(to)) return false;
    renameSync(partial, to);
    return true;
  } finally {
    remove(partial);
  }
}

function isBuilding(debug: string): boolean {
  const locks = CARGO_LOCKS.map((name) => path.join(debug, name)).filter((lock) => existsSync(lock));
  return locks.length > 0 && spawnSync('/usr/sbin/lsof', ['-t', ...locks], { encoding: 'utf8' }).stdout.trim() !== '';
}

function kilobytes(folder: string): number {
  return Number.parseInt(spawnSync('/usr/bin/du', ['-skx', folder], { encoding: 'utf8' }).stdout, 10) || 0;
}

export function prepareBuild(workspace: Workspace, place = HERE) {
  if (!isManaged()) return;
  const debug = debugFolder(place, workspace);
  if (existsSync(debug) && kilobytes(debug) > place.limitKilobytes && !isBuilding(debug)) {
    remove(debug);
    console.error(`${workspace}: its build folder was too big, it starts afresh`);
  }
  if (existsSync(debug)) return;
  const shared = sharedFolder(place, workspace);
  if (!shared || !existsSync(shared) || !cloneLibraries(shared, path.join(debug, 'build'), workspace)) return;
  writeFileSync(path.join(targetFolder(place, workspace), 'CACHEDIR.TAG'), CACHE_TAG);
  console.error(`${workspace}: starts from the libraries another copy compiled`);
}

export function shareLibraries(workspace: Workspace, place = HERE) {
  if (!isManaged()) return;
  const debug = debugFolder(place, workspace);
  const libraries = path.join(debug, 'build');
  const shared = sharedFolder(place, workspace);
  if (!shared || existsSync(shared) || !existsSync(libraries) || isBuilding(debug)) return;
  if (!cloneLibraries(libraries, shared, workspace)) return;
  for (const name of readdirSync(place.cache)) {
    const isOlder = name.startsWith(`${workspace}-`) && name !== path.basename(shared) && !name.includes('.');
    if (isOlder) remove(path.join(place.cache, name));
  }
}

if (import.meta.main) {
  prepareBuild('server');
  prepareBuild('native');
}
