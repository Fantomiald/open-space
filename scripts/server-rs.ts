// The Rust server's part of `npm run check` (clippy), `lint` (fmt) and `test`.
//
//   node scripts/server-rs.ts clippy|fmt|test
//
// Without Rust it says so in one line and lets the other checks go on, but fails under CI, where nothing may pass unchecked.
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const MANIFEST = ['--manifest-path', fileURLToPath(new URL('../server-rs/Cargo.toml', import.meta.url))];
const STEPS: Record<string, string[]> = {
  clippy: ['clippy', ...MANIFEST, '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings'],
  fmt: ['fmt', ...MANIFEST, '--all', '--check'],
  test: ['test', ...MANIFEST, '--workspace', '--locked'],
};

/** Runs one step and gives the exit code of the command. */
function run(step: string): number {
  if (!Object.hasOwn(STEPS, step)) {
    console.error(`node scripts/server-rs.ts ${Object.keys(STEPS).join('|')}`);
    return 2;
  }
  // CARGO: the variable cargo itself sets, to name another one than the first of the PATH
  const result = spawnSync(process.env.CARGO || 'cargo', STEPS[step], { stdio: 'inherit' });
  if ((result.error as NodeJS.ErrnoException | undefined)?.code === 'ENOENT') {
    console.error(`Rust is not installed (https://rustup.rs): server-rs was not checked (cargo ${step}).`);
    return process.env.CI ? 1 : 0;
  }
  if (result.error) console.error(result.error.message);
  // no status: cargo did not start, or was killed
  return result.status ?? 1;
}

process.exitCode = run(process.argv[2] ?? '');
