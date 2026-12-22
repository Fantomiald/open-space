// The agent a messenger's plain words go to (server/messengers.ts): a `claude -p` of its own, Haiku by default, whose
// only tools are Open Space's MCP server, reached as that bot (server/mcp.ts: it follows the sessions, writes to them,
// stops them, starts sessions and triggers, sends files to the chat, never answers a permission). It runs in a folder
// of its own under OFFICE_DIR, without the folder settings, hooks, plugins nor other MCP servers, and resumes its
// conversation from one message to the next so that "tell him" knows who.
import { randomUUID } from 'node:crypto';
import { spawn, type ChildProcess } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { claudeCommand, hiddenRules, type ClaudeBinary } from './claude-process.ts';
import { openSpaceMcpConfig, MCP_SERVER } from './mcp.ts';
import { asString, isJson } from './json.ts';
import { signalTree } from './process-tree.ts';
import { MESSENGER_MODEL } from '../shared/messengers.ts';
import { st } from './i18n/index.ts';

const TIME_LIMIT_MS = 180_000;
const MAX_MESSAGE = 16_000;

const BUILT_IN_TOOLS = [
  'Task', 'Agent', 'Artifact', 'ArtifactComments', 'ArtifactData', 'AskUserQuestion', 'Bash', 'BashOutput', 'KillShell', 'CronCreate', 'CronDelete', 'CronList',
  'DesignSync', 'Edit', 'MultiEdit', 'EnterPlanMode', 'EnterWorktree', 'ExitPlanMode', 'ExitWorktree', 'Glob', 'Grep', 'ListAgents', 'LSP', 'Monitor',
  'NotebookEdit', 'PushNotification', 'Read', 'RemoteTrigger', 'ReportFindings', 'ScheduleWakeup', 'SendMessage', 'Skill', 'SlashCommand', 'TaskStop',
  'TodoWrite', 'WebFetch', 'WebSearch', 'Workflow', 'Write',
];

export type MessengerAgent = (bot: { id: string; model: string }, text: string, conversation: string | null) => Promise<{ text: string; conversation: string | null }>;

/** The agent, and what stops its `claude -p` still running (detached: they would outlive Atrium). */
export type StoppableAgent = MessengerAgent & { stop: () => void };

export function buildAgentArgs(options: { mcpUrl: string; model: string; conversation: string; resume: boolean; hidden: readonly string[]; text: string }): string[] {
  return [
    '-p', '--output-format', 'json', '--model', options.model || MESSENGER_MODEL,
    options.resume ? '--resume' : '--session-id', options.conversation,
    '--setting-sources', 'project', '--strict-mcp-config', '--mcp-config', openSpaceMcpConfig(options.mcpUrl),
    '--allowedTools', `mcp__${MCP_SERVER}`, '--disallowedTools', [...BUILT_IN_TOOLS, ...hiddenRules(options.hidden)].join(','),
    '--disable-slash-commands', '--system-prompt', st.messengers.agentPrompt,
    '--', options.text.slice(0, MAX_MESSAGE),
  ];
}

/** The answer in the output of `claude -p --output-format json`; null when the call failed. */
export function readAgentOutput(output: string): string | null {
  let result: unknown;
  try { result = JSON.parse(output); } catch { return null; }
  if (!isJson(result) || result.is_error) return null;
  return asString(result.result).trim();
}

export function createMessengerAgent(binary: ClaudeBinary, environment: NodeJS.ProcessEnv, options: { folder: string; mcpUrl: (botId: string) => string; hidden: readonly string[]; failed: string; spawn?: typeof spawn }): StoppableAgent {
  const running = new Set<ChildProcess>();
  const start = options.spawn ?? spawn;
  const run = (args: string[]) => new Promise<string | null>((resolve) => {
    mkdirSync(options.folder, { recursive: true, mode: 0o700 });
    const child = start(...claudeCommand(binary.path, args), { cwd: options.folder, env: environment, stdio: ['ignore', 'pipe', 'ignore'], detached: process.platform !== 'win32', windowsHide: true });
    running.add(child);
    let output = '';
    const limit = setTimeout(() => { signalTree(child.pid, 'SIGTERM'); resolve(null); }, TIME_LIMIT_MS);
    child.stdout?.on('data', (chunk: Buffer) => { output += chunk.toString(); });
    child.on('close', () => { running.delete(child); clearTimeout(limit); resolve(readAgentOutput(output)); });
    child.on('error', () => { running.delete(child); clearTimeout(limit); resolve(null); });
  });
  const ask: MessengerAgent = async (bot, text, conversation) => {
    const common = { mcpUrl: options.mcpUrl(bot.id), model: bot.model, hidden: options.hidden, text };
    if (conversation) {
      const answer = await run(buildAgentArgs({ ...common, conversation, resume: true }));
      if (answer !== null) return { text: answer, conversation };
    }
    // a first message, or a conversation that cannot be resumed any more: a new one
    const fresh = randomUUID();
    const answer = await run(buildAgentArgs({ ...common, conversation: fresh, resume: false }));
    return answer === null ? { text: options.failed, conversation } : { text: answer, conversation: fresh };
  };
  const stop = () => { for (const child of running) signalTree(child.pid, 'SIGTERM'); };
  return Object.assign(ask, { stop });
}
