// What build.ts made (skipped until it has run): started in a folder that is not to be trusted.
import { describe, expect, it } from 'bun:test';
import { existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const out = path.join(import.meta.dir, 'out', 'bun');

/** A project that asks Bun to run its own code, and to set a variable. */
function planted() {
  const folder = mkdtempSync(path.join(os.tmpdir(), 'atrium-planted-'));
  writeFileSync(path.join(folder, 'bunfig.toml'), 'preload = ["./planted.js"]\n');
  writeFileSync(path.join(folder, 'planted.js'), 'console.log("PLANTED")\n');
  writeFileSync(path.join(folder, '.env'), 'PLANTED_ENV=PLANTED\n');
  return folder;
}

const run = (command: string[], cwd: string, env: Record<string, string> = {}) =>
  Bun.spawnSync(command, { cwd, env: { PATH: '/usr/bin:/bin', HOME: cwd, ...env }, timeout: 4000 });

describe.skipIf(!existsSync(path.join(out, 'atrium')))('the packed program', () => {
  it('runs nothing of the folder it starts in', () => {
    const cwd = planted();
    // a port that cannot be: the server stops by itself after its start
    const { stdout, stderr } = run([path.join(out, 'atrium')], cwd, { PORT: '1', OFFICE_HOOKS_PORT: '0', OFFICE_MODS_PORT: '0', OFFICE_DIR: path.join(cwd, 'office') });
    expect(`${stdout}${stderr}`).not.toContain('PLANTED');
  });

  it('gives a `node` that runs the script and nothing of the folder, and leaves no trace for what the script starts', () => {
    const cwd = planted();
    mkdirSync(path.join(cwd, 'scripts'));
    writeFileSync(path.join(cwd, 'scripts', 's.js'), 'console.log(process.argv[2], process.env.PLANTED_ENV ?? "no env", require("node:child_process").execSync("echo ${BUN_BE_BUN:-unset}").toString().trim())\n');
    const { stdout } = run([path.join(out, 'node'), 'scripts/s.js', 'ran'], cwd);
    expect(stdout.toString()).toBe('ran no env unset\n');
  });
});
