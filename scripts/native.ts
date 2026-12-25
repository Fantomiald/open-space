// The native window's part of `npm run check` (clippy), `lint` (fmt and clippy) and `test`.
//
//   node scripts/native.ts check|lint|test
//
// ATRIUM_NATIVE=skip leaves native/ out. Without Rust it says so in one line and lets the other checks go on, but fails
// under CI, where nothing may pass unchecked.
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const MANIFEST = ['--manifest-path', fileURLToPath(new URL('../native/Cargo.toml', import.meta.url))];
const CLIPPY = ['clippy', ...MANIFEST, '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings'];
// the stack of a test's thread: cargo only looks for this file from the folder it is started in
const SETTINGS = ['--config', fileURLToPath(new URL('../native/.cargo/config.toml', import.meta.url))];
const STEPS: Record<string, string[][]> = {
  check: [CLIPPY],
  lint: [['fmt', ...MANIFEST, '--all', '--check'], CLIPPY],
  test: [['test', ...SETTINGS, ...MANIFEST, '--workspace', '--locked']],
};

/** Runs the cargo commands of one step, up to the first that fails, and gives the exit code of the command. */
function run(step: string): number {
  if (!Object.hasOwn(STEPS, step)) {
    console.error(`node scripts/native.ts ${Object.keys(STEPS).join('|')}`);
    return 2;
  }
  if (process.env.ATRIUM_NATIVE === 'skip') return 0;
  for (const args of STEPS[step]) {
    // CARGO: the variable cargo itself sets, to name another one than the first of the PATH
    const result = spawnSync(process.env.CARGO || 'cargo', args, { stdio: 'inherit' });
    if ((result.error as NodeJS.ErrnoException | undefined)?.code === 'ENOENT') {
      console.error(`Rust is not installed (https://rustup.rs): native/ was not checked (cargo ${args[0]}).`);
      return process.env.CI ? 1 : 0;
    }
    if (result.error) console.error(result.error.message);
    // no status: cargo did not start, or was killed
    if (result.status !== 0) return result.status ?? 1;
  }
  return 0;
}

process.exitCode = run(process.argv[2] ?? '');
