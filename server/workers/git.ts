// Git as the workers read it: never prompts, never takes a lock, and never runs a program the folder's own
// .git/config or .gitattributes names (fsmonitor, external diff, textconv), like pending-git.ts and worktrees.ts.
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

const runFile = promisify(execFile);

const GIT_MAX_BUFFER = 10 * 1024 * 1024;
const GIT_TIMEOUT_MS = 30_000;

/** What `git <args>` prints in `cwd`; rejects when git fails. */
export async function workerGit(cwd: string, args: string[]): Promise<string> {
  const { stdout } = await runFile('git', ['-c', 'core.quotepath=off', '-c', 'core.fsmonitor=false', ...args], {
    cwd,
    encoding: 'utf8',
    maxBuffer: GIT_MAX_BUFFER,
    timeout: GIT_TIMEOUT_MS,
    windowsHide: true,
    env: { ...process.env, GIT_OPTIONAL_LOCKS: '0', LC_ALL: 'C', GIT_TERMINAL_PROMPT: '0' },
  });
  return stdout;
}

/** The options that keep a diff from running a program the folder names, and from colouring its output. */
export const PLAIN_DIFF = ['--no-color', '--no-ext-diff', '--no-textconv'];

const GIT_REF = /^[A-Za-z0-9][\w./-]{0,99}(?:[~^]\d{0,4})*$/;

export const isGitRef = (value: string) => GIT_REF.test(value) && !value.includes('..');
