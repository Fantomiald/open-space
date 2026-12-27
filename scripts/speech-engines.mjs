// The speech libraries atrium-dictation (server/dictation) is linked with: the shared build of sherpa-onnx for one
// system, fetched from its own releases and checked against the fingerprint written here. The crate would download
// them by itself, without checking anything: it is given this folder instead (SHERPA_ONNX_LIB_DIR).
//
//   node scripts/speech-engines.mjs <system>      prints the folder of the libraries
//
// <system> is darwin, win32 or linux, then -x64 or -arm64. A new version of the crate in server/dictation/Cargo.toml
// takes its own fingerprints.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const VERSION = '2.0.4';
const ARCHIVES = {
  'darwin-arm64': ['osx-arm64-shared-lib', '9a4eed2cc5315d1de1edd5bba8c826605f1c2e319410c50c900f1b5df172751c'],
  'darwin-x64': ['osx-x64-shared-lib', 'eeec93f462987619adfa83799fecf81c7a919566909948f2bbfc241fba706397'],
  'linux-arm64': ['linux-aarch64-shared-cpu-lib', '1d2aa0aa974438cca101bb7cbf54995bf305ac0f6992d058f2b3fe29b5c2008c'],
  'linux-x64': ['linux-x64-shared-lib', 'aa6c181dc00285bb56ad0c9d7dcce77e536d44e265f96cb87da29cc8761ab242'],
  'win32-arm64': ['win-arm64-shared-MT-Release-lib', 'e8da283ed187faa322fe2037822e1cb91f37a78d83e31adb1d1961b8ab52a528'],
  'win32-x64': ['win-x64-shared-MT-Release-lib', '895a0160132486804490370626028fc97eac9c2fa3fcf6284b838ebbe4d15050'],
};
/** some 15 MB: past this, the line is as good as dead */
const PATIENCE = 10 * 60_000;

async function libraries(system) {
  if (!Object.hasOwn(ARCHIVES, system)) throw new Error(`there is no speech library for ${system}: ${Object.keys(ARCHIVES).join(', ')}`);
  const [named, fingerprint] = ARCHIVES[system];
  const name = `sherpa-onnx-v${VERSION}-${named}`;
  // cargo's own folder, as scripts/server.ts finds it
  const target = process.env.CARGO_TARGET_DIR || fileURLToPath(new URL('../server/target', import.meta.url));
  const speech = path.resolve(target, 'speech');
  const lib = path.join(speech, name, 'lib');
  // it is moved there whole: what is there is complete
  if (existsSync(lib)) return lib;
  const url = `https://github.com/k2-fsa/sherpa-onnx/releases/download/v${VERSION}/${name}.tar.bz2`;
  console.error(`Fetching the speech libraries: ${url}`);
  const response = await fetch(url, { signal: AbortSignal.timeout(PATIENCE) });
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  const archive = Buffer.from(await response.arrayBuffer());
  if (createHash('sha256').update(archive).digest('hex') !== fingerprint) throw new Error(`${url} is not the expected archive (SHA-256)`);
  mkdirSync(speech, { recursive: true });
  // a folder of its own: two builds may fetch at once
  const unpacked = mkdtempSync(path.join(speech, '.unpacking-'));
  try {
    writeFileSync(path.join(unpacked, 'archive.tar.bz2'), archive);
    // Windows: its own tar, which reads bzip2 and drive letters, not one an installed Git puts first on the PATH
    const tar = process.platform === 'win32' ? path.join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'tar.exe') : 'tar';
    execFileSync(tar, ['-xjf', 'archive.tar.bz2'], { cwd: unpacked, stdio: ['ignore', 'ignore', 'inherit'] });
    try {
      renameSync(path.join(unpacked, name), path.join(speech, name));
    } catch (error) {
      // the other build was first
      if (!existsSync(lib)) throw error;
    }
  } finally {
    rmSync(unpacked, { recursive: true, force: true });
  }
  return lib;
}

try {
  console.log(await libraries(process.argv[2] ?? ''));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
