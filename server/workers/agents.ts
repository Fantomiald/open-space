import type { PermissionMode, WorkerCli, WorkerKind } from '../../shared/protocol.ts';
import { PROVIDERS } from '../../shared/providers.ts';

export interface AgentLaunch { file: string; args: string[]; env: NodeJS.ProcessEnv }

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
  /** a delegated review or task */
  modes: Record<WorkerKind, readonly string[]>;
  /** a session running on it, by the session's permission mode */
  sessionModes: Record<PermissionMode, readonly string[]>;
  /** its modes that leave the folder's sandbox or skip the permission prompts: never asked for */
  never: readonly string[];
  /** extra environment for a session, by its permission mode (an agent whose prompts are set by its config) */
  modeEnv?: (mode: PermissionMode) => NodeJS.ProcessEnv;
  /** an agent Open Space knows nothing about: when it offers none of the wanted modes, it keeps its own default (plan excepted) */
  lenientModes?: true;
}

const plainAcp = (file: string, _tools: LaunchTools, env: NodeJS.ProcessEnv): AgentLaunch => ({ file, args: ['acp'], env });

/**
 * As relevé on 2026-12-16: codex-acp 2.16.1 (read-only, workspace-write, agent, agent-full-access), agy 1.5.30 (default,
 * accept-edits, auto, plan), kimi 2.10.1 (default: manual approvals; plan: no tool runs; auto: unattended, sensitive
 * operations included; yolo: routine operations approved). Kimi has no folder sandbox: its default, whose requests Open
 * Space puts to the user, serves every mode but plan.
 */
export const AGENTS: Record<WorkerCli, AgentSpec> = {
  codex: {
    cli: 'codex',
    login: PROVIDERS.codex.signIn,
    binary: { name: 'codex', windows: ['codex.exe', 'codex.cmd'], homeFolders: [] },
    launch: (file, tools, env) => (tools.node && tools.codexScript ? { file: tools.node, args: [tools.codexScript], env: { ...env, CODEX_PATH: file } } : null),
    modes: { review: ['read-only'], task: ['workspace-write'] },
    sessionModes: { auto: ['workspace-write'], acceptEdits: ['workspace-write'], manual: ['read-only'], plan: ['read-only'] },
    never: ['agent-full-access'],
  },
  gemini: {
    cli: 'gemini',
    login: PROVIDERS.gemini.signIn,
    binary: { name: 'agy', windows: ['agy.exe'], homeFolders: ['.local/bin'] },
    launch: plainAcp,
    modes: { review: ['plan'], task: ['accept-edits'] },
    sessionModes: { auto: ['auto'], acceptEdits: ['accept-edits'], manual: ['default'], plan: ['plan'] },
    never: [],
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
};
