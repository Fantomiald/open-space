import { spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const WORKFLOW = 'release-programs.yml';

export interface Run { databaseId: number; status: string; conclusion: string; event: string; headSha: string }
export type Tool = (program: 'gh' | 'git', args: string[], shown?: boolean) => string;

export const programsOf = (system: string) => {
  const end = system.startsWith('win32') ? '.exe' : '';
  return { server: `snowkite-server${end}`, dictation: `snowkite-dictation${end}`, window: `snowkite-rune${end}` };
};

export type Scope = 'all' | 'windows';

const EVENTS: Record<Scope, string[]> = { all: ['workflow_dispatch'], windows: ['push', 'workflow_dispatch'] };

export function runOf(runs: Run[], commit: string, scope: Scope): Run | undefined {
  const own = runs.filter((run) => run.headSha === commit && EVENTS[scope].includes(run.event));
  return own.find((run) => run.conclusion === 'success') ?? own.find((run) => run.status !== 'completed') ?? own[0];
}

export function pushedCommit(tool: Tool): { commit: string; branch: string } {
  if (tool('git', ['status', '--porcelain']).trim()) throw new Error('GitHub builds what is committed: commit or remove the changes first.');
  tool('git', ['fetch', '--quiet', 'origin']);
  const commit = tool('git', ['rev-parse', 'HEAD']).trim();
  const branches = tool('git', ['for-each-ref', '--points-at', commit, '--format=%(refname:lstrip=3)', 'refs/remotes/origin']).split('\n').filter((name) => name && name !== 'HEAD');
  const branch = branches.includes('main') ? 'main' : branches[0];
  if (!branch) throw new Error('This commit is not the last one of a branch on GitHub: push it first.');
  return { commit, branch };
}

export async function startPrograms(tool: Tool, repository: string, scope: Scope): Promise<number> {
  const { commit, branch } = pushedCommit(tool);
  const find = () => runOf(JSON.parse(tool('gh', ['run', 'list', '--repo', repository, '--workflow', WORKFLOW, '--commit', commit, '--json', 'databaseId,status,conclusion,event,headSha'])) as Run[], commit, scope);
  let run = find();
  if (!run) {
    tool('gh', ['workflow', 'run', WORKFLOW, '--repo', repository, '--ref', branch]);
    for (let tries = 0; !run && tries < 24; tries++) {
      await sleep(5000);
      run = find();
    }
  }
  if (!run) throw new Error(`GitHub started no build of ${commit}.`);
  console.log(`Built by https://github.com/${repository}/actions/runs/${run.databaseId}`);
  return run.databaseId;
}

async function finish(tool: Tool, repository: string, run: number, settle: number) {
  const { status, conclusion } = JSON.parse(tool('gh', ['run', 'view', String(run), '--repo', repository, '--json', 'status,conclusion'])) as Pick<Run, 'status' | 'conclusion'>;
  if (conclusion === 'success') return;
  if (status === 'completed') {
    console.log('Some of its programs failed or found no free machine: they are started again.');
    tool('gh', ['run', 'rerun', String(run), '--repo', repository, '--failed']);
    await sleep(settle);
  }
  tool('gh', ['run', 'watch', String(run), '--repo', repository, '--exit-status', '--interval', '20'], true);
}

async function download(tool: Tool, repository: string, run: number, name: string, folder: string, settle: number): Promise<string> {
  for (let attempt = 1; ; attempt++) {
    const to = path.join(folder, `${name}-${attempt}`);
    try {
      tool('gh', ['run', 'download', String(run), '--repo', repository, '--name', name, '--dir', to]);
      return to;
    } catch (error) {
      if (attempt === 4) throw error;
      console.log(`${name} did not arrive whole: asked again.`);
      await sleep(settle);
    }
  }
}

export async function fetchPrograms(tool: Tool, repository: string, run: number, systems: string[], root: string, settle = 10_000) {
  await finish(tool, repository, run, settle);
  const downloaded = mkdtempSync(path.join(os.tmpdir(), 'snowkite-programs-'));
  try {
    for (const system of systems) {
      const folder = path.join(root, 'out', 'native', system);
      mkdirSync(folder, { recursive: true });
      const { server, dictation, window } = programsOf(system);
      // the build named after the server holds what hears what is dictated too
      for (const [part, names] of [['server', [server, dictation]], ['window', [window]]] as const) {
        const artifact = await download(tool, repository, run, `program-${part}-${system}`, downloaded, settle);
        for (const name of names) {
          const from = path.join(artifact, name);
          if (!existsSync(from)) throw new Error(`The build ${run} has no ${name} for ${system}.`);
          const to = path.join(folder, name);
          rmSync(to, { force: true });
          copyFileSync(from, to);
          chmodSync(to, 0o755);
        }
      }
    }
  } finally {
    rmSync(downloaded, { recursive: true, force: true });
  }
}

export const tools = (root: string): Tool => (program, args, shown = false) => {
  // eslint-disable-next-line sonarjs/no-os-command-from-path -- installed where its user chose
  const done = spawnSync(program, args, { cwd: root, encoding: 'utf8', stdio: ['ignore', shown ? 'inherit' : 'pipe', 'inherit'], maxBuffer: 64 * 1024 * 1024 });
  if (done.error) throw new Error(`${program} could not run: ${done.error.message}`);
  if (done.status !== 0) throw new Error(`${program} ${args.slice(0, 3).join(' ')} failed (${done.status ?? done.signal}).`);
  return done.stdout ?? '';
};
