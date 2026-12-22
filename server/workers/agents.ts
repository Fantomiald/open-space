import type { PermissionMode, WorkerCli, WorkerKind } from '../../shared/protocol.ts';
import type { CustomCommand } from '../../shared/custom-command.ts';
import os from 'node:os';
import path from 'node:path';
import { type BuiltInCli, isBuiltIn, PROVIDERS } from '../../shared/providers.ts';
import { codexHome } from './codex-info.ts';
import { codexPictures, openCodePictures, type PictureCall, type PictureRef } from './pictures.ts';

/** How an agent is started; `masked`: values of its environment never shown (a custom command's NAME=value words). */
export interface AgentLaunch { file: string; args: string[]; env: NodeJS.ProcessEnv; masked?: string[] }

/** What an agent's ACP launch may need besides its own CLI. */
export interface LaunchTools { node: string | null; codexScript: string | null }

/**
 * How Open Space runs one agent of shared/providers.ts. Modes are lists of the agent's own mode ids, the first one it
 * offers wins: never one without the folder's sandbox or its permission prompts (codex-acp "agent-full-access", Kimi "yolo").
 */
export interface AgentSpec {
  cli: WorkerCli;
  login: string;
  /** its command, and the folders under the home it installs to besides PATH */
  binary: { name: string; windows: readonly string[]; homeFolders: readonly string[] };
  launch(file: string, tools: LaunchTools, env: NodeJS.ProcessEnv): AgentLaunch | null;
  /** a delegated review or task; an image runs in the review's modes, as it writes nothing */
  modes: Record<Exclude<WorkerKind, 'image'>, readonly string[]>;
  /** a session running on it, by the session's permission mode */
  sessionModes: Record<PermissionMode, readonly string[]>;
  /** its modes that leave the folder's sandbox or skip the permission prompts: never asked for */
  never: readonly string[];
  /** extra environment for a session, by its permission mode (an agent whose prompts are set by its config) */
  modeEnv?: (mode: PermissionMode) => NodeJS.ProcessEnv;
  /** an agent Open Space knows nothing about: when it offers none of the wanted modes, it keeps its own default (plan excepted) */
  lenientModes?: true;
  /**
   * It generates pictures, so sessions may hand it the generate_image tool's work: `folders`, the only ones a picture
   * file it names is read from (server/workers/pictures.ts); `ofCall`, the pictures a call of its own image tool made (none
   * from any other call; absent when it only names them in its words); `env`, what an image run adds to its environment.
   */
  images?: { folders(env: NodeJS.ProcessEnv): string[]; ofCall?(call: PictureCall, output: string): PictureRef[]; env?(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv };
  /**
   * It sends every MCP tool's schema to its model and reads tools/list again on list_changed: its sessions get a short
   * open-space list, and find_tools adds the others (server/mcp.ts).
   */
  shortToolList?: true;
}

/** The open-space tool of a short list (shortToolList) that adds the others, allowed without asking. */
export const FIND_TOOLS = 'find_tools';

/** OpenCode's image runs: its plan rules (nothing written), its image tool on (opt-in before 2.6.6) and allowed without asking. */
export function openCodeImageEnv(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const config = JSON.parse(openCodeModeEnv('plan').OPENCODE_CONFIG_CONTENT ?? '{}') as { permission?: Record<string, unknown> };
  return { ...env, OPENCODE_CONFIG_CONTENT: JSON.stringify({ ...config, permission: { ...config.permission, generate_image: 'allow' }, experimental: { image_generate: true } }) };
}

/** The agents that generate pictures, of those given. */
export const imageAgents = (clis: readonly WorkerCli[]): WorkerCli[] => clis.filter((cli) => specOf(cli).images);

/**
 * What OpenCode may do without asking in every mode: only read (its .env files still asked, as its own defaults do),
 * keep its todo list, load a skill, and ask the user a question.
 */
const OPENCODE_READS: Record<string, string | Record<string, string>> = {
  read: { '*': 'allow', '*.env': 'ask', '*.env.*': 'ask', '*.env.example': 'allow' },
  glob: 'allow', grep: 'allow', list: 'allow', lsp: 'allow', todowrite: 'allow', todoread: 'allow', skill: 'allow', question: 'allow',
};

/**
 * OpenCode (1.19.6) runs its build agent with every tool allowed (`* allow`). Its inline config (OPENCODE_CONFIG_CONTENT,
 * merged over the user's and the project's) adds rules after it, and the last matching rule wins (seen with `opencode
 * debug agent build`): "*" ask first, so every tool, MCP tools included, reaches the permission prompt and Open Space's
 * allowed rules, then what only reads. Auto asks like the other agents in auto: its edits allowed, the rest put to Open Space.
 */
const OPENCODE_ASKS: Record<PermissionMode, Record<string, string | Record<string, string>>> = {
  auto: { '*': 'ask', ...OPENCODE_READS, edit: 'allow' },
  acceptEdits: { '*': 'ask', ...OPENCODE_READS, edit: 'allow' },
  manual: { '*': 'ask', ...OPENCODE_READS },
  plan: { '*': 'ask', ...OPENCODE_READS, edit: 'deny' },
};
export const openCodeModeEnv = (mode: PermissionMode): NodeJS.ProcessEnv => ({ OPENCODE_CONFIG_CONTENT: JSON.stringify({ permission: OPENCODE_ASKS[mode] }) });

/** What a mode that never asks before acting says of itself, in its id, its name or its description. */
const NEVER_ASKS = /yolo|bypass|full[\s_-]?access|dangerous|unrestricted|unattended|skip[\s_-]?(?:all[\s_-]?)?permissions?|no[\s_-]?(?:approvals?|permissions?|prompts?)|never[\s_-]?asks?|don'?t[\s_-]?ask/i;

/** Whether Open Space must never run an agent in this mode: one its spec lists in `never`, or one that says it does not ask. */
export function forbiddenMode(spec: Pick<AgentSpec, 'never'>, mode: { id: string; name?: string; description?: string }): boolean {
  return spec.never.includes(mode.id) || [mode.id, mode.name ?? '', mode.description ?? ''].some((text) => NEVER_ASKS.test(text));
}

const plainAcp = (file: string, _tools: LaunchTools, env: NodeJS.ProcessEnv): AgentLaunch => ({ file, args: ['acp'], env });

/**
 * As relevé on 2026-12-16 (OpenCode 1.19.6 on 2026-12-18: modes build and plan, no auth status so always ready): codex-acp 2.16.1 (read-only, workspace-write, agent, agent-full-access), agy 1.5.30 (default,
 * accept-edits, auto, plan), kimi 2.10.1 (default: manual approvals; plan: no tool runs; auto: unattended, sensitive
 * operations included; yolo: routine operations approved). Kimi has no folder sandbox: its default, whose requests Open
 * Space puts to the user, serves every mode but plan.
 */
export const AGENTS: Record<BuiltInCli, AgentSpec> = {
  codex: {
    cli: 'codex',
    login: PROVIDERS.codex.signIn,
    binary: { name: 'codex', windows: ['codex.exe', 'codex.cmd'], homeFolders: [] },
    launch: (file, tools, env) => (tools.node && tools.codexScript ? { file: tools.node, args: [tools.codexScript], env: { ...env, CODEX_PATH: file } } : null),
    modes: { review: ['read-only'], task: ['workspace-write'] },
    sessionModes: { auto: ['workspace-write'], acceptEdits: ['workspace-write'], manual: ['read-only'], plan: ['read-only'] },
    never: ['agent-full-access'],
    /** codex-acp 2.16.1 gives the image in base64, or the file Codex saved under $CODEX_HOME/generated_images */
    images: { folders: (env) => [path.join(codexHome(env), 'generated_images')], ofCall: codexPictures },
  },
  gemini: {
    cli: 'gemini',
    login: PROVIDERS.gemini.signIn,
    binary: { name: 'agy', windows: ['agy.exe'], homeFolders: ['.local/bin'] },
    launch: plainAcp,
    modes: { review: ['plan'], task: ['accept-edits'] },
    sessionModes: { auto: ['auto'], acceptEdits: ['accept-edits'], manual: ['default'], plan: ['plan'] },
    never: [],
    /** agy 1.5.30's image-generator sub-agent saves the picture in its brain folder and answers with its path */
    images: { folders: (env) => [path.join(env.HOME || os.homedir(), '.gemini', 'antigravity-cli', 'brain')] },
  },
  kimi: {
    cli: 'kimi',
    login: PROVIDERS.kimi.signIn,
    binary: { name: 'kimi', windows: ['kimi.exe', 'kimi.cmd'], homeFolders: ['.local/bin', '.kimi-code/bin'] },
    launch: plainAcp,
    modes: { review: ['plan'], task: ['default'] },
    sessionModes: { auto: ['default'], acceptEdits: ['default'], manual: ['default'], plan: ['plan'] },
    never: ['auto', 'yolo'],
  },
  opencode: {
    cli: 'opencode',
    login: PROVIDERS.opencode.signIn,
    binary: { name: 'opencode', windows: ['opencode.exe', 'opencode.cmd'], homeFolders: ['.opencode/bin', '.local/bin'] },
    launch: plainAcp,
    modes: { review: ['plan'], task: ['build'] },
    sessionModes: { auto: ['build'], acceptEdits: ['build'], manual: ['build'], plan: ['plan'] },
    never: [],
    modeEnv: openCodeModeEnv,
    /** OpenCode 2.6.6's generate_image saves under $TMPDIR/opencode/images/<session>/, once an image model is connected */
    images: { folders: (env) => [path.join(env.TMPDIR || os.tmpdir(), 'opencode', 'images')], ofCall: openCodePictures, env: openCodeImageEnv },
    // measured on 1.19.6 with a fake API, without the browser tools: the first request goes from about 22,200 tokens to 9,800
    shortToolList: true,
  },
};

/** An agent the user added: launched from its command line (customLaunch), never found by name. */
const ADDED: Omit<AgentSpec, 'cli'> = {
  login: '',
  binary: { name: '', windows: [], homeFolders: [] },
  launch: () => null,
  modes: { review: ['plan', 'read-only'], task: ['accept-edits', 'acceptEdits', 'auto-edit', 'workspace-write'] },
  sessionModes: {
    auto: ['auto', 'workspace-write', 'default'],
    acceptEdits: ['accept-edits', 'acceptEdits', 'auto-edit', 'workspace-write'],
    manual: ['default', 'ask', 'read-only'],
    plan: ['plan', 'read-only'],
  },
  never: ['yolo', 'bypass', 'bypassPermissions', 'full-access', 'agent-full-access'],
  lenientModes: true,
};

/**
 * The mode a session gets when another session starts it on this agent, itself already capped at its caller's: lower where
 * the agent does more in it than Claude Code would. Codex accepts edits in `workspace-write`, which also runs commands
 * without asking; an added agent's own modes say nothing sure of what they let through, so it only gets those that ask.
 */
export function modeFromSession(cli: WorkerCli, mode: PermissionMode): PermissionMode {
  if (cli === 'codex' && mode === 'acceptEdits') return 'manual';
  return !isBuiltIn(cli) && mode !== 'plan' ? 'manual' : mode;
}

export const specOf = (cli: WorkerCli): AgentSpec => (isBuiltIn(cli) ? AGENTS[cli] : { cli, ...ADDED });

/** the shortest value of a custom command's variables that is masked in its errors: shorter ones (DEBUG=1) are no keys */
const MASKED_MIN = 4;

/** The custom agent's launch, once its program was found: the command's own environment over the cleaned one. */
export const customLaunch = (file: string, command: CustomCommand, env: NodeJS.ProcessEnv): AgentLaunch => {
  const masked = Object.values(command.env).filter((value) => value.length >= MASKED_MIN);
  return { file, args: command.args, env: { ...env, ...command.env }, ...(masked.length ? { masked } : {}) };
};
