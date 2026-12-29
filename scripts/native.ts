// The native window's part of `npm run check` (clippy), `lint` (fmt and clippy) and `test`.
//
//   node scripts/native.ts check|lint|test
//
// SNOWKITE_NATIVE=skip leaves native/ out. Without Rust it says so in one line and lets the other checks go on, but fails
// under CI, where nothing may pass unchecked.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { prepareBuild, shareLibraries } from './build-cache.ts';
import './compiler-slots.ts';

const MANIFEST = ['--manifest-path', fileURLToPath(new URL('../native/Cargo.toml', import.meta.url))];
const CLIPPY = ['clippy', ...MANIFEST, '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings'];
// the stack of a test's thread: cargo only looks for this file from the folder it is started in
const SETTINGS = ['--config', fileURLToPath(new URL('../native/.cargo/config.toml', import.meta.url))];
const STEPS: Record<string, string[][]> = {
  check: [CLIPPY],
  lint: [['fmt', ...MANIFEST, '--all', '--check'], CLIPPY],
  test: [['test', ...SETTINGS, ...MANIFEST, '--workspace', '--locked']],
};

/** Why this cargo cannot build the window, or null. An older one does not get as far as `rust-version`: it stops on
 *  the manifest of Rune, and only says it finds no package of that name. */
export function tooOld(cargo: string): string | null {
  const needed = /^rust-version = "([\d.]+)"$/m.exec(readFileSync(new URL('../native/app/Cargo.toml', import.meta.url), 'utf8'))![1];
  const have = /^cargo (\d+)\.(\d+)\.(\d+)/.exec(spawnSync(cargo, ['--version'], { encoding: 'utf8' }).stdout ?? '');
  if (!have) return null;
  const [major, minor] = needed.split('.').map(Number);
  const older = Number(have[1]) < major || (Number(have[1]) === major && Number(have[2]) < minor);
  return older ? `native/ needs Rust ${needed} or newer, this one is ${have.slice(1).join('.')}: rustup update stable` : null;
}

/** Runs the cargo commands of one step, up to the first that fails, and gives the exit code of the command. */
function run(step: string): number {
  if (!Object.hasOwn(STEPS, step)) {
    console.error(`node scripts/native.ts ${Object.keys(STEPS).join('|')}`);
    return 2;
  }
  if (process.env.SNOWKITE_NATIVE === 'skip') return 0;
  prepareBuild('native');
  for (const args of STEPS[step]) {
    // CARGO: the variable cargo itself sets, to name another one than the first of the PATH
    const cargo = process.env.CARGO || 'cargo';
    const result = spawnSync(cargo, args, { stdio: 'inherit' });
    if ((result.error as NodeJS.ErrnoException | undefined)?.code === 'ENOENT') {
      console.error(`Rust is not installed (https://rustup.rs): native/ was not checked (cargo ${args[0]}).`);
      return process.env.CI ? 1 : 0;
    }
    if (result.error) console.error(result.error.message);
    // no status: cargo did not start, or was killed
    if (result.status !== 0) {
      const why = tooOld(cargo);
      if (why) console.error(why);
      return result.status ?? 1;
    }
  }
  if (step === 'test') shareLibraries('native');
  return 0;
}

if (import.meta.main) process.exitCode = run(process.argv[2] ?? '');
