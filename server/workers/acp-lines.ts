// What an ACP agent says, in the shape of the lines of `claude -p` the Normalizer reads (server/fixtures/*.jsonl): a
// tool's input and result as Claude's own tools give them, a plan as a TodoWrite call, the commands of a session.
import type { AvailableCommand, McpServer, PlanEntry, RequestPermissionRequest, RequestPermissionResponse, ToolCallUpdate } from '@agentclientprotocol/sdk';
import type { SlashCommand } from '../../shared/protocol.ts';
import { type Tokens, totalTokens } from '../../shared/usage.ts';
import { changeHunk } from '../diffs.ts';
import { asArray, asJson, asNumber, type Json } from '../json.ts';
import { callPaths, isMcpCall, mcpArguments, unwrapShell } from './acp.ts';

/** A change of a file a call carries: its path, the text before (null for a new file) and after. */
export interface FileChange { path: string; oldText: string | null; newText: string }

/** The changes of files a call carries (ACP's `diff` content). */
export function changesOf(call: Pick<ToolCallUpdate, 'content'>): FileChange[] {
  return (call.content ?? []).flatMap((each) => (each.type === 'diff' ? [{ path: each.path, oldText: each.oldText ?? null, newText: each.newText }] : []));
}

/** The tool asked for an edit, as Claude names it: Write for a new file, so its permission shows the file whole. */
export function askedTool(tool: string, call: Pick<ToolCallUpdate, 'content'>): string {
  const [first] = changesOf(call);
  return tool === 'Edit' && first && first.oldText === null ? 'Write' : tool;
}

/** A change as the input of Claude's Write (a new file) or Edit. */
const changeInput = ({ path, oldText, newText }: FileChange) => (oldText === null ? { file_path: path, content: newText } : { file_path: path, old_string: oldText, new_string: newText });

/** A call's input as Claude's tool of that name takes it: an MCP tool's arguments, a command, a file and its change. */
export function inputOf(call: ToolCallUpdate, tool = ''): Record<string, unknown> {
  if (tool.startsWith('mcp__') || isMcpCall(call.rawInput)) return mcpArguments(call.rawInput);
  const raw = asJson(call.rawInput);
  const command = Array.isArray(raw.command) ? raw.command.join(' ') : typeof raw.command === 'string' ? raw.command : typeof raw.CommandLine === 'string' ? raw.CommandLine : '';
  if (call.kind === 'execute') return { command: unwrapShell(command || call.title || '') };
  const [change, ...others] = changesOf(call);
  // the page shows the first change; the others are told so that a request's whole text has them all
  if (change) return { ...changeInput(change), ...(others.length ? { others: others.map(changeInput) } : {}) };
  const file = callPaths(call)[0];
  return file ? { file_path: file } : { description: call.title ?? '' };
}

/** The result Claude Code gives an Edit or a Write (fixtures/edit-turn.jsonl), from which the thread shows its diff. */
export function editResult(change: FileChange): Json {
  if (change.oldText === null) return { type: 'create', filePath: change.path, content: change.newText, structuredPatch: [] };
  const lines = (text: string) => text.replace(/\n$/, '').split('\n');
  return { filePath: change.path, structuredPatch: [changeHunk(lines(change.oldText), lines(change.newText), 1)] };
}

/** A plan as the input of Claude's TodoWrite, the thread's plan. */
export function planInput(entries: readonly PlanEntry[]): Json {
  return { todos: entries.map((entry) => ({ content: entry.content, status: entry.status })) };
}

/** The commands of a session on an agent, as Claude Code's commands_changed gives them. */
export function commandsOf(commands: readonly AvailableCommand[]): SlashCommand[] {
  return commands.filter((command) => command.name).map((command) => ({
    name: command.name.replace(/^\//, ''), ...(command.description ? { description: command.description.slice(0, 200) } : {}), ...(command.input?.hint ? { argumentHint: command.input.hint } : {}),
  }));
}

/** The option of the kinds wanted, the first one the agent offers; cancelled when it offers none of them. */
export function choose(options: RequestPermissionRequest['options'], kinds: readonly string[]): RequestPermissionResponse {
  const option = kinds.map((kind) => options.find((each) => each.kind === kind)).find(Boolean);
  return option ? { outcome: { outcome: 'selected', optionId: option.optionId } } : { outcome: { outcome: 'cancelled' } };
}

/**
 * The servers of a Claude Code --mcp-config (JSON text) in ACP's form: a command with its arguments and its environment
 * as name/value pairs, `env` added to each (an agent may start them with nothing else), or an http server by its address.
 */
export function acpMcpServers(config: string | undefined, env: Record<string, string>): McpServer[] {
  if (!config) return [];
  let servers: Json;
  try { servers = asJson(asJson(JSON.parse(config)).mcpServers); } catch { return []; }
  return Object.entries(servers).flatMap(([name, raw]): McpServer[] => {
    const server = asJson(raw);
    const pairs = (values: unknown) => Object.entries(asJson(values)).flatMap(([key, value]) => (typeof value === 'string' ? [{ name: key, value }] : []));
    if (typeof server.url === 'string' && server.url) return [{ type: 'http', name, url: server.url, headers: pairs(server.headers) }];
    if (typeof server.command !== 'string' || !server.command) return [];
    const args = asArray(server.args).filter((arg): arg is string => typeof arg === 'string');
    return [{ name, command: server.command, args, env: [...pairs(server.env), ...pairs(env).filter((pair) => !(pair.name in asJson(server.env)))] }];
  });
}

export function turnTokens(usage: Json): Tokens {
  const known = { input: asNumber(usage.inputTokens), output: asNumber(usage.outputTokens), cacheRead: asNumber(usage.cachedReadTokens), cacheWrite5m: asNumber(usage.cachedWriteTokens), cacheWrite1h: 0 };
  const missing = Math.max(0, asNumber(usage.totalTokens) - totalTokens(known));
  if (typeof usage.inputTokens !== 'number') return { ...known, input: missing };
  return { ...known, output: known.output + Math.min(missing, asNumber(usage.thoughtTokens)) };
}
