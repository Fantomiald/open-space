// The speech libraries snowkite-dictation (server/dictation) is linked with: the shared build of sherpa-onnx for one
// system, fetched from its own releases and checked against the fingerprint written here. The crate would download
// them by itself, without checking anything: it is given this folder instead (SHERPA_ONNX_LIB_DIR).
//
//   node scripts/speech-engines.mjs <system>      prints the folder of the libraries
//   node scripts/speech-engines.mjs notices       prints the third party notices of the ONNX Runtime they hold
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
/** of the ONNX Runtime in those archives, from its own repository: the packages carry them beside the library */
const NOTICES = {
  version: '1.28.2',
  fingerprint: '0e07b95f3a8d6230037707c5c4a2b554d12c4cb67369669ac255635528ffcee2',
};
/** some 15 MB: past this, the line is as good as dead */
const PATIENCE = 10 * 60_000;

// cargo's own folder, as scripts/server.ts finds it
const speechFolder = () => path.resolve(process.env.CARGO_TARGET_DIR || fileURLToPath(new URL('../server/target', import.meta.url)), 'speech');

async function download(url, fingerprint, what) {
  const response = await fetch(url, { signal: AbortSignal.timeout(PATIENCE) });
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  const content = Buffer.from(await response.arrayBuffer());
  if (createHash('sha256').update(content).digest('hex') !== fingerprint) throw new Error(`${url} is not the expected ${what} (SHA-256)`);
  return content;
}

async function notices() {
  const speech = speechFolder();
  const file = path.join(speech, `onnxruntime-${NOTICES.version}.ThirdPartyNotices.txt`);
  if (existsSync(file)) return file;
  const content = await download(`https://raw.githubusercontent.com/microsoft/onnxruntime/v${NOTICES.version}/ThirdPartyNotices.txt`, NOTICES.fingerprint, 'file');
  mkdirSync(speech, { recursive: true });
  // moved there whole: a fetch cut short leaves nothing under that name
  const part = `${file}.${process.pid}`;
  writeFileSync(part, content);
  renameSync(part, file);
  return file;
}

async function libraries(system) {
  if (!Object.hasOwn(ARCHIVES, system)) throw new Error(`there is no speech library for ${system}: ${Object.keys(ARCHIVES).join(', ')}`);
  const [named, fingerprint] = ARCHIVES[system];
  const name = `sherpa-onnx-v${VERSION}-${named}`;
  const speech = speechFolder();
  const lib = path.join(speech, name, 'lib');
  // it is moved there whole: what is there is complete
  if (existsSync(lib)) return lib;
  const url = `https://github.com/k2-fsa/sherpa-onnx/releases/download/v${VERSION}/${name}.tar.bz2`;
  console.error(`Fetching the speech libraries: ${url}`);
  const archive = await download(url, fingerprint, 'archive');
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
  const asked = process.argv[2] ?? '';
  console.log(await (asked === 'notices' ? notices() : libraries(asked)));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
