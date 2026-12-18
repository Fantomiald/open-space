import { randomUUID } from 'node:crypto';
import path from 'node:path';
import type { ContentBlock, McpServer, RequestPermissionRequest, RequestPermissionResponse, ToolCallUpdate } from '@agentclientprotocol/sdk';
import { type ImageUpload, PROVIDER_NAMES, type WorkerCli } from '../../shared/protocol.ts';
import { ALWAYS_ASKED_TOOLS } from '../../shared/triggers.ts';
import { type ElicitationAnswer, type LaunchOptions, type PermissionAnswer, type ProcessHandle, type ProcessHandlers, RUN_TOOLS, SESSION_TOOLS } from '../claude-process.ts';
import { st } from '../i18n/index.ts';
import { asArray, asJson, asString, type Json } from '../json.ts';
import { RequestError } from '@agentclientprotocol/sdk';
import { AcpAgent, type AcpActivity, type AcpTransport, callPaths, currentMode, mcpArguments, pickMode, spawnTransport, unwrapShell, WRITES } from './acp.ts';
import { allowedByRules } from './acp-rules.ts';
import { type AgentLaunch, AGENTS } from './agents.ts';

export const OPEN_SPACE_MCP = 'open-space';

/** ACP's "quota exceeded" error (codex-acp's QuotaExceededError), its data maybe with the meter's `resetsAt` */
const QUOTA_EXCEEDED = -32003;
/** how an agent that does not send it words its quota (agy: Google's RESOURCE_EXHAUSTED, a 429) */
const QUOTA_WORDS = /quota|usage limit|rate.?limit|resource.?exhausted|\b429\b/i;

/** Whether a failed turn is the agent at its usage limit, not a crash. */
export function isQuotaError(error: unknown): boolean {
  if (error instanceof RequestError && error.code === QUOTA_EXCEEDED) return true;
  return error instanceof Error && QUOTA_WORDS.test(error.message);
}

/** When the agent's quota resets, in epoch seconds as Claude Code says it, when its error tells. */
function quotaReset(error: unknown): number | null {
  if (!(error instanceof RequestError)) return null;
  const resetsAt = Date.parse(asString(asJson(error.data).resetsAt));
  return Number.isNaN(resetsAt) ? null : resetsAt / 1000;
}

export interface AcpLaunch extends LaunchOptions {
  provider: WorkerCli;
  /** the agent's own conversation to go on with (session/load) */
  conversation?: string;
  /** the agent's conversation, once opened: kept by the session for its next launch */
  onConversation: (id: string) => void;
  systemPrompt: string;
  openSpaceMcpUrl?: string;
  /** the whole thread as a handoff, sent first when the agent lost its conversation (session/load failed) */
  history?: () => string;
}

export interface AcpProcessDeps {
  launches: Partial<Record<WorkerCli, AgentLaunch>>;
  client: { name: string; version: string };
  transport?: (cwd: string, launch: AgentLaunch) => AcpTransport;
}

export type AcpProcessFactory = (launch: AcpLaunch, handlers: ProcessHandlers) => ProcessHandle;

const TOOL_INPUT: Record<string, string> = { Bash: 'command', Read: 'file_path', Edit: 'file_path', Grep: 'pattern', WebFetch: 'url' };

export function createAcpProcessFactory(deps: AcpProcessDeps): AcpProcessFactory {
  return (launch, handlers) => new AcpProcess(deps, launch, handlers);
}

interface Asked { resolve: (response: RequestPermissionResponse) => void; options: RequestPermissionRequest['options'] }

/**
 * A session's process on an ACP agent: what the agent does comes out as the lines of `claude -p` (init, partial text,
 * assistant messages with tool_use, tool_result, can_use_tool, result), so the session reads it like Claude Code's.
 */
class AcpProcess implements ProcessHandle {
  private readonly agent: AcpAgent;
  private readonly launch: AcpLaunch;
  private readonly handlers: ProcessHandlers;
  private opening: Promise<boolean> | null = null;
  private firstPrefix = '';
  private exitedOnce = false;
  private turn: { started: number; content: ContentBlock[] } | null = null;
  private queue: ContentBlock[][] = [];
  private asked = new Map<string, Asked>();
  private messageId = randomUUID();
  private stopping = false;
  private lastPartial = '';
  private cancelNext = false;
  private readonly serverEnv: Record<string, string>;

  constructor(deps: AcpProcessDeps, launch: AcpLaunch, handlers: ProcessHandlers) {
    this.launch = launch;
    this.handlers = handlers;
    const agentLaunch = deps.launches[launch.provider];
    if (!agentLaunch) throw new Error(st.sessions.providerMissing(PROVIDER_NAMES[launch.provider]));
    const env = { ...agentLaunch.env, ...launch.env };
    // what an agent's MCP servers need of its environment: it may start them with only what it is given
    this.serverEnv = Object.fromEntries(SERVER_ENV.flatMap((name) => (env[name] ? [[name, env[name] as string]] : [])));
    const transport = deps.transport ? deps.transport(launch.cwd, agentLaunch) : spawnTransport(agentLaunch.file, agentLaunch.args, launch.cwd, env);
    this.agent = new AcpAgent(transport, {
      cwd: launch.cwd,
      client: deps.client,
      allow: () => false,
      onActivity: (event) => this.activity(event),
      onPartial: (text) => this.partial(text),
      onPermission: (request, call) => this.ask(request, call),
    });
    void transport.exited.then((why) => this.gone(why));
  }

  get alive() { return !this.exitedOnce; }

  send(text: string, images: readonly ImageUpload[] = []) {
    if (this.exitedOnce || this.stopping) return false;
    const content: ContentBlock[] = [
      ...(text ? [{ type: 'text' as const, text }] : []),
      ...images.map(({ mediaType, data }) => ({ type: 'image' as const, mimeType: mediaType, data })),
    ];
    this.queue.push(content);
    void this.next();
    return true;
  }

  answerPermission(requestId: string, answer: PermissionAnswer) {
    const asked = this.asked.get(requestId);
    if (!asked) return;
    this.asked.delete(requestId);
    asked.resolve(choose(asked.options, answer.allow ? ['allow_once', 'allow_always'] : ['reject_once', 'reject_always']));
  }

  answerElicitation(_requestId: string, _answer: ElicitationAnswer) {}

  refuseControl(_requestId: string) {}

  interrupt() {
    for (const [id, asked] of this.asked) {
      asked.resolve({ outcome: { outcome: 'cancelled' } });
      this.asked.delete(id);
    }
    if (this.turn) this.agent.cancel();
    else if (this.queue.length) this.cancelNext = true;
  }

  control(_request: Json): Promise<Json> {
    return Promise.reject(new Error(st.process.refused));
  }

  async stop(_graceMs: number): Promise<void> {
    if (this.exitedOnce) return;
    this.stopping = true;
    this.interrupt();
    await this.agent.shut();
    await this.agent.exited;
  }

  private async open(): Promise<boolean> {
    const mcpServers: McpServer[] = [
      ...(this.launch.openSpaceMcpUrl ? [{ type: 'http' as const, name: OPEN_SPACE_MCP, url: this.launch.openSpaceMcpUrl, headers: [] }] : []),
      ...acpMcpServers(this.launch.mcpConfig, this.serverEnv),
    ];
    try {
      const session = await this.agent.open({ mcpServers, systemPrompt: this.launch.systemPrompt, checkAuth: false, ...(this.launch.conversation ? { load: this.launch.conversation } : {}) });
      const lost = !!this.launch.conversation && !session.loaded;
      this.firstPrefix = [!session.systemPromptTaken && !session.loaded ? this.launch.systemPrompt : '', lost ? this.launch.history?.() ?? '' : ''].filter(Boolean).join('\n\n');
      this.launch.onConversation(session.sessionId);
      const wanted = AGENTS[this.launch.provider].sessionModes[this.launch.permissionMode];
      const mode = pickMode(session, wanted) ?? wanted[0];
      if ((!session.loaded || currentMode(session) !== mode) && !(await this.agent.setMode(session, mode))) throw new Error(st.sessions.providerMode(mode));
      if (this.launch.model) await this.agent.setModel(session, this.launch.model).catch(() => false);
      this.handlers.onMessage({ type: 'system', subtype: 'init', session_id: this.launch.sessionId, model: this.launch.model || this.launch.provider, slash_commands: [] });
      return true;
    } catch (error) {
      this.fail(error instanceof Error ? error.message : String(error));
      this.stopping = true;
      this.agent.close();
      return false;
    }
  }

  private async next() {
    if (this.turn || this.exitedOnce) return;
    this.opening ??= this.open();
    if (!(await this.opening) || this.turn) return;
    const content = this.queue.shift();
    if (!content) return;
    const prompt = this.firstPrefix ? [{ type: 'text' as const, text: this.firstPrefix }, ...content] : content;
    this.firstPrefix = '';
    this.turn = { started: Date.now(), content: prompt };
    this.messageId = randomUUID();
    try {
      const turn = this.agent.prompt(prompt, { keepOpenCalls: true });
      if (this.cancelNext) {
        this.cancelNext = false;
        this.agent.cancel();
      }
      const stopReason = await turn;
      this.endTurn(stopReason === 'end_turn' || stopReason === 'max_tokens' ? null : stopReason);
    } catch (error) {
      this.agent.failOpenCalls();
      const limited = isQuotaError(error);
      if (limited) {
        const resetsAt = quotaReset(error);
        this.handlers.onMessage({ type: 'rate_limit_event', rate_limit_info: { status: 'rejected', ...(resetsAt !== null ? { resetsAt } : {}), rateLimitType: 'five_hour' } });
      }
      this.endTurn(error instanceof Error ? error.message : String(error), limited);
    }
    void this.next();
  }

  private endTurn(problem: string | null, limit = false) {
    if (!this.turn) return;
    const ms = Date.now() - this.turn.started;
    this.turn = null;
    this.handlers.onMessage({
      type: 'result', subtype: problem ? 'error_during_execution' : 'success', is_error: !!problem, result: problem ? problem : this.agent.report, duration_ms: ms, session_id: this.launch.sessionId,
      ...(limit ? { limit: true } : {}),
    });
  }

  private partial(text: string) {
    const fresh = !this.lastPartial || !text.startsWith(this.lastPartial);
    if (fresh) this.stream({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
    this.stream({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: fresh ? text : text.slice(this.lastPartial.length) } });
    this.lastPartial = text;
  }

  private stream(event: Json) {
    this.handlers.onMessage({ type: 'stream_event', parent_tool_use_id: null, event });
  }

  private activity(event: AcpActivity) {
    if (event.t === 'say') {
      this.lastPartial = '';
      this.assistant([{ type: 'text', text: event.text }]);
    } else if (event.t === 'act') {
      this.lastPartial = '';
      const key = TOOL_INPUT[event.tool] ?? 'description';
      this.assistant([{ type: 'tool_use', id: event.id, name: event.tool, input: { [key]: event.detail } }]);
    } else {
      const text = event.output?.lines.join('\n') ?? '';
      this.handlers.onMessage({ type: 'user', parent_tool_use_id: null, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: event.id, content: text, is_error: !event.ok }] } });
    }
  }

  private assistant(content: Json[]) {
    this.handlers.onMessage({ type: 'assistant', parent_tool_use_id: null, message: { id: this.messageId, role: 'assistant', model: this.launch.model || this.launch.provider, content } });
  }

  private ask(request: RequestPermissionRequest, call: ToolCallUpdate): Promise<RequestPermissionResponse> {
    if (touchesKeyFile(call, this.launch.hidden ?? [], this.launch.cwd)) return Promise.resolve(choose(request.options, ['reject_once', 'reject_always']));
    const tool = this.agent.toolName(call);
    const input = inputOf(call, tool);
    if (this.allowedByRules(tool, call, input)) return Promise.resolve(choose(request.options, ['allow_once', 'allow_always']));
    const requestId = randomUUID();
    return new Promise((resolve) => {
      this.asked.set(requestId, { resolve, options: request.options });
      this.handlers.onMessage({ type: 'control_request', request_id: requestId, request: { subtype: 'can_use_tool', tool_name: tool, input, tool_use_id: call.toolCallId } });
    });
  }

  /**
   * What the session does without asking, as Claude Code with --allowedTools: its own rules (a trigger's, a pipeline
   * agent's) and the open-space tools of every session or run. switch_browser and keep_signed_in are always asked, and in
   * plan mode nothing that writes or runs a command goes through.
   */
  private allowedByRules(tool: string, call: ToolCallUpdate, input: Record<string, unknown>): boolean {
    if (ALWAYS_ASKED_TOOLS.includes(tool)) return false;
    if (this.launch.permissionMode === 'plan' && (tool === 'Bash' || (!tool.startsWith('mcp__') && !!call.kind && WRITES.includes(call.kind)))) return false;
    const rules = [...(this.launch.allowedTools ?? []), ...(this.launch.run ? RUN_TOOLS : this.launch.openSpaceMcpUrl ? SESSION_TOOLS : [])];
    return allowedByRules(rules, { tool, kind: call.kind, ...(tool === 'Bash' ? { command: String(input.command ?? '') } : {}) });
  }

  private fail(why: string) {
    if (!this.turn) this.turn = { started: Date.now(), content: [] };
    this.endTurn(why || st.process.stopped);
  }

  private gone(why: string) {
    if (this.exitedOnce) return;
    for (const asked of this.asked.values()) asked.resolve({ outcome: { outcome: 'cancelled' } });
    this.asked.clear();
    if (this.turn) {
      this.agent.failOpenCalls();
      this.endTurn(this.stopping ? st.process.stopped : why || st.process.stopped);
    }
    this.exitedOnce = true;
    this.handlers.onExit({ code: this.stopping ? 0 : 1, signal: null, stderr: this.stopping ? '' : why });
  }
}

/** The variables a session's MCP servers get from its environment: where to find node and npx, and os-secret's address for the Playwright filter. */
const SERVER_ENV = ['PATH', 'HOME', 'OPEN_SPACE_SECRETS'];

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

/**
 * Whether a call names one of Open Space's key files (LaunchOptions.hidden): by its paths, or by a word of its command
 * that resolves to one from the folder. A call that reads without asking is not seen here: see docs/ARCHITECTURE.md.
 */
export function touchesKeyFile(call: ToolCallUpdate, keyFiles: readonly string[], cwd: string): boolean {
  if (!keyFiles.length) return false;
  const keys = new Set(keyFiles.map((file) => path.resolve(file)));
  const words = String(inputOf(call).command ?? '').split(/[\s'"<>|;&()=]+/).filter(Boolean);
  return [...callPaths(call), ...words].some((word) => keys.has(path.resolve(cwd, word)));
}

/** The option of the kinds wanted, the first one the agent offers; cancelled when it offers none of them. */
function choose(options: RequestPermissionRequest['options'], kinds: readonly string[]): RequestPermissionResponse {
  const option = kinds.map((kind) => options.find((each) => each.kind === kind)).find(Boolean);
  return option ? { outcome: { outcome: 'selected', optionId: option.optionId } } : { outcome: { outcome: 'cancelled' } };
}

/** A call's input as Claude's tool of that name takes it: an MCP tool's arguments, a command, a file. */
function inputOf(call: ToolCallUpdate, tool = ''): Record<string, unknown> {
  if (tool.startsWith('mcp__')) return mcpArguments(call.rawInput);
  const raw = (call.rawInput ?? {}) as Record<string, unknown>;
  const command = Array.isArray(raw.command) ? raw.command.join(' ') : typeof raw.command === 'string' ? raw.command : typeof raw.CommandLine === 'string' ? raw.CommandLine : '';
  if (call.kind === 'execute') return { command: unwrapShell(command || call.title || '') };
  const file = callPaths(call)[0];
  return file ? { file_path: file } : { description: call.title ?? '' };
}
