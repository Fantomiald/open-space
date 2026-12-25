import { execFile } from 'node:child_process';
import path from 'node:path';
import { promisify } from 'node:util';
import { AGENT_CATALOG } from '../../shared/agent-catalog-data.ts';
import { parseCustomCommand } from '../../shared/custom-command.ts';
import type { AddedAgent, WorkerCli } from '../../shared/providers.ts';
import { isBuiltIn } from '../../shared/providers.ts';
import type { AgentProgram } from '../../shared/protocol.ts';
import { specOf } from './agents.ts';
import { findCli, findNode, findProgram, onNode, unshimmed } from './run.ts';

const runFile = promisify(execFile);
const VERSION_MS = 10_000;
const UPDATE_MS = 300_000;

export const UPDATE_COMMANDS: Readonly<Record<string, readonly string[]>> = {
  codex: ['update'],
  agy: ['update'],
  kimi: ['upgrade', '-y'],
  opencode: ['upgrade'],
  'cursor-agent': ['update'],
  copilot: ['update'],
  grok: ['update'],
  goose: ['update'],
  cline: ['update'],
};

const programName = (file: string) => path.basename(file).replace(/\.(exe|cmd)$/i, '');

function catalogProgram({ id, command }: AddedAgent): string | null {
  const known = AGENT_CATALOG.find((agent) => `acp-${agent.id}` === id);
  const parsed = known && command === known.command ? parseCustomCommand(known.command) : null;
  return parsed?.ok ? parsed.command.program : null;
}

/** Null for a command of the user's own: nothing says what `--version` would do there. */
export async function agentFile(cli: WorkerCli, added: readonly AddedAgent[], env: NodeJS.ProcessEnv): Promise<string | null> {
  if (isBuiltIn(cli)) return findCli(specOf(cli).binary, env);
  const agent = added.find((each) => each.id === cli);
  const program = agent && catalogProgram(agent);
  return program ? findProgram(program, env) : null;
}

async function run(file: string, args: readonly string[], env: NodeJS.ProcessEnv, timeout: number): Promise<string> {
  const launch = onNode(unshimmed({ file, args: [...args], env }), await findNode(env));
  const running = runFile(launch.file, launch.args, { env, timeout, windowsHide: true });
  running.child.stdin?.end();
  const { stdout, stderr } = await running;
  return stdout.trim() || stderr.trim();
}

export const readVersion = (text: string): string | undefined => /\d+\.\d+(?:\.\d+)?(?:-[\w.]+)?/.exec(text)?.[0];

export async function agentProgram(file: string, env: NodeJS.ProcessEnv): Promise<AgentProgram> {
  const version = readVersion(await run(file, ['--version'], env, VERSION_MS).catch(() => ''));
  return { ...(version ? { version } : {}), updates: programName(file) in UPDATE_COMMANDS };
}

export async function updateAgent(file: string, env: NodeJS.ProcessEnv): Promise<void> {
  const args = UPDATE_COMMANDS[programName(file)];
  if (args) await run(file, args, env, UPDATE_MS);
}
