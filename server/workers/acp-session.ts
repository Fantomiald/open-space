import { randomUUID } from 'node:crypto';
import path from 'node:path';
import {
  type ContentBlock, type CreateElicitationRequest, type CreateElicitationResponse, type McpServer, type NewSessionResponse, type RequestPermissionRequest, type ToolKind,
  type RequestPermissionResponse, RequestError, type SessionConfigOption, type SessionUpdate, type ToolCallUpdate, type UsageUpdate,
} from '@agentclientprotocol/sdk';
import { type ImageUpload, isPermissionMode, type PermissionMode, type WorkerCli, type WorkerLimit, type WorkerModel } from '../../shared/protocol.ts';
import { ALWAYS_ASKED_TOOLS } from '../../shared/triggers.ts';
import { type ElicitationAnswer, type LaunchOptions, type PermissionAnswer, type ProcessHandle, type ProcessHandlers, RUN_TOOLS, SESSION_TOOLS } from '../claude-process.ts';
import { DIFF_TOOLS } from '../diffs.ts';
import { st } from '../i18n/index.ts';
import { asJson, asNumber, asString, type Json } from '../json.ts';
import { CLI_LABEL } from './registry.ts';
import { AcpAgent, type AcpActivity, type AcpTransport, callPaths, currentMode, currentModel, isMcpCall, modelChoices, pickMode, spawnTransport, WRITES } from './acp.ts';
import { acpMcpServers, askedTool, changesOf, choose, commandsOf, editResult, inputOf, planInput } from './acp-lines.ts';
import { allowedByRules } from './acp-rules.ts';
import { type AgentLaunch, AGENTS } from './agents.ts';

export { acpMcpServers } from './acp-lines.ts';

export const OPEN_SPACE_MCP = 'open-space';

/** ACP's "quota exceeded" error (codex-acp's QuotaExceededError), its data maybe with the meter's `resetsAt` */
const QUOTA_EXCEEDED = -32003;
/** how an agent that does not send it words its quota (agy: Google's RESOURCE_EXHAUSTED, a 429) */
const QUOTA_WORDS = /quota|usage limit|rate.?limit|resource.?exhausted|\b429\b/i;
/** The variables a session's MCP servers get from its environment: where to find node and npx, and os-secret's address for the Playwright filter. */
const SERVER_ENV = ['PATH', 'HOME', 'OPEN_SPACE_SECRETS'];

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
  /** the models an agent offers its sessions (its `model` option), each time a session opens or the list changes */
  onModels?: (provider: WorkerCli, models: WorkerModel[]) => void;
  /** the usage windows an agent says in its ACP traffic (`quota/status_update`), when it does; read again after each turn */
  onLimits?: (provider: WorkerCli, limits: WorkerLimit[]) => void;
}

export type AcpProcessFactory = (launch: AcpLaunch, handlers: ProcessHandlers) => ProcessHandle;

const READ_ONLY_KINDS: readonly (ToolKind | undefined)[] = ['read', 'search', 'fetch'];
const TOOL_INPUT: Record<string, string> = { Bash: 'command', Read: 'file_path', Edit: 'file_path', Grep: 'pattern', WebFetch: 'url' };

export function createAcpProcessFactory(deps: AcpProcessDeps): AcpProcessFactory {
  return (launch, handlers) => new AcpProcess(deps, launch, handlers);
}

interface Asked { resolve: (response: RequestPermissionResponse) => void; options: RequestPermissionRequest['options'] }

/**
 * A session's process on an ACP agent: what the agent does comes out as the lines of `claude -p` (init, partial text,
 * thinking, assistant messages with tool_use, tool_result with an edit's diff, TodoWrite for its plan, commands_changed,
 * can_use_tool, elicitation, result), so the session reads it like Claude Code's. Its meter comes as `agent_usage`, the
 * one line Claude Code has no equivalent of (Normalizer).
 */
class AcpProcess implements ProcessHandle {
  private readonly agent: AcpAgent;
  private readonly deps: AcpProcessDeps;
  /** as launched, then with the model and the mode the session changed since (control) */
  private launch: AcpLaunch;
  private readonly handlers: ProcessHandlers;
  private opening: Promise<boolean> | null = null;
  /** the agent's session once opened, its options as they last were */
  private session: NewSessionResponse | null = null;
  private loaded = false;
  /** the mode it is in now, and the one it was in when opened (an unknown agent keeps it) */
  private mode: string | null = null;
  private defaultMode: string | null = null;
  private firstPrefix = '';
  private exitedOnce = false;
  private turn: { started: number; content: ContentBlock[] } | null = null;
  private queue: ContentBlock[][] = [];
  private asked = new Map<string, Asked>();
  /** calls refused or denied in the running turn, by call id: a refused one carries its reason to the thread */
  private refused = new Map<string, string>();
  private deniedInTurn = false;
  private elicited = new Map<string, (response: CreateElicitationResponse) => void>();
  private messageId = randomUUID();
  private stopping = false;
  private lastPartial = '';
  private cancelNext = false;
  private readonly serverEnv: Record<string, string>;
  /** the variables the agent was started with for its mode (AgentSpec.modeEnv) */
  private readonly modeEnv: string;
  /** Claude's tool name of each call shown, by its id */
  private readonly tools = new Map<string, string>();
  /** a thought is being told: one think line for its chunks */
  private thinking = false;
  private plans = 0;
  /** the cumulative cost the agent last said, in dollars; null before it said one */
  private costSeen: number | null = null;
  private metered = false;
  private modelsTold = '';

  constructor(deps: AcpProcessDeps, launch: AcpLaunch, handlers: ProcessHandlers) {
    this.deps = deps;
    this.launch = launch;
    this.handlers = handlers;
    const agentLaunch = deps.launches[launch.provider];
    if (!agentLaunch) throw new Error(st.sessions.providerMissing(CLI_LABEL[launch.provider]));
    const modeEnv = AGENTS[launch.provider].modeEnv?.(launch.permissionMode) ?? {};
    this.modeEnv = JSON.stringify(modeEnv);
    const env = { ...agentLaunch.env, ...modeEnv, ...launch.env };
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
      onUpdate: (update) => this.update(update),
      onElicitation: (request) => this.elicit(request),
      onQuota: (limits) => this.deps.onLimits?.(this.launch.provider, limits),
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
    if (!answer.allow) this.deniedInTurn = true;
    asked.resolve(choose(asked.options, answer.allow ? ['allow_once', 'allow_always'] : ['reject_once', 'reject_always']));
  }

  answerElicitation(requestId: string, answer: ElicitationAnswer) {
    const resolve = this.elicited.get(requestId);
    if (!resolve) return;
    this.elicited.delete(requestId);
    resolve(answer.action === 'accept' ? { action: 'accept', content: answer.content as Record<string, string | number | boolean | string[]> } : { action: 'decline' });
  }

  refuseControl(_requestId: string) {}

  interrupt() {
    for (const [id, asked] of this.asked) {
      asked.resolve({ outcome: { outcome: 'cancelled' } });
      this.asked.delete(id);
    }
    for (const resolve of this.elicited.values()) resolve({ action: 'cancel' });
    this.elicited.clear();
    if (this.turn) this.agent.cancel();
    else if (this.queue.length) this.cancelNext = true;
  }

  /** The model (its `model` option) and the permission mode (AgentSpec.sessionModes) at once; anything else is Claude Code's. */
  async control(request: Json): Promise<Json> {
    if (request.subtype === 'set_model') return this.setModel(asString(request.model));
    if (request.subtype === 'set_permission_mode' && isPermissionMode(request.mode)) return this.setPermissionMode(request.mode);
    throw new Error(st.sessions.agentRefused);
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
      this.session = session;
      this.loaded = session.loaded;
      this.mode = currentMode(session);
      this.defaultMode = this.mode;
      const lost = !!this.launch.conversation && !session.loaded;
      this.firstPrefix = [!session.systemPromptTaken && !session.loaded ? this.launch.systemPrompt : '', lost ? this.launch.history?.() ?? '' : ''].filter(Boolean).join('\n\n');
      this.launch.onConversation(session.sessionId);
      await this.applyMode(this.launch.permissionMode, !session.loaded);
      if (this.launch.model) {
        const options = await this.agent.setModel(session, this.launch.model).catch(() => null);
        if (options) this.configure(options);
      }
      this.tellModels();
      void this.agent.readQuota();
      this.handlers.onMessage({ type: 'system', subtype: 'init', session_id: this.launch.sessionId, model: this.model(), slash_commands: [] });
      return true;
    } catch (error) {
      this.fail(error instanceof Error ? error.message : String(error));
      this.stopping = true;
      this.agent.close();
      return false;
    }
  }

  /**
   * The agent's mode for a permission mode: the first of AgentSpec.sessionModes it offers, set when `always` or when it
   * is in another. One it does not offer fails, but an agent Open Space knows nothing about (lenientModes) keeps its own
   * default then, except for plan, which must never write.
   */
  private async applyMode(mode: PermissionMode, always: boolean) {
    const session = this.session;
    if (!session) return;
    const spec = AGENTS[this.launch.provider];
    const wanted = spec.sessionModes[mode];
    const offered = pickMode(session, wanted);
    if (!offered && spec.lenientModes && mode !== 'plan') {
      if (this.defaultMode && this.mode !== this.defaultMode && (await this.agent.setMode(session, this.defaultMode))) this.mode = this.defaultMode;
      return;
    }
    const target = offered ?? wanted[0];
    if (!always && this.mode === target) return;
    if (!(await this.agent.setMode(session, target))) throw new Error(st.sessions.providerMode(target));
    this.mode = target;
  }

  /** The session once opened, null when it is not (never asked yet, or it failed). */
  private async opened(): Promise<NewSessionResponse | null> {
    return this.opening && (await this.opening) ? this.session : null;
  }

  private async setModel(asked: string): Promise<Json> {
    const model = asked === 'default' ? '' : asked;
    this.launch = { ...this.launch, model };
    const session = await this.opened();
    if (!session || !model) return { model: this.model() };
    const options = await this.agent.setModel(session, model);
    if (!options) throw new Error(st.sessions.agentModel(model));
    this.configure(options);
    return { model: this.model() };
  }

  /**
   * A mode whose variables differ (AgentSpec.modeEnv) needs the agent started again: refused, the session relaunches it,
   * but Open Space's own gate (allowedByRules) reads it at once, so the rest of the turn already keeps plan's limits.
   */
  private async setPermissionMode(mode: PermissionMode): Promise<Json> {
    this.launch = { ...this.launch, permissionMode: mode };
    if (JSON.stringify(AGENTS[this.launch.provider].modeEnv?.(mode) ?? {}) !== this.modeEnv) throw new Error(st.sessions.agentModeAtStart);
    if (await this.opened()) await this.applyMode(mode, false);
    return {};
  }

  /** The model the session is on: its `model` option's value, else the one asked, else the agent's name. */
  private model(): string {
    return currentModel(this.session?.configOptions ?? []) || this.launch.model || this.launch.provider;
  }

  private configure(options: SessionConfigOption[]) {
    if (!this.session) return;
    this.session = { ...this.session, configOptions: options };
    this.mode = currentMode(this.session) ?? this.mode;
    this.tellModels();
  }

  private tellModels() {
    const models = modelChoices(this.session?.configOptions ?? []);
    const told = JSON.stringify(models);
    if (!models.length || told === this.modelsTold) return;
    this.modelsTold = told;
    this.deps.onModels?.(this.launch.provider, models);
  }

  private async next() {
    if (this.turn || this.exitedOnce) return;
    this.opening ??= this.open();
    if (!(await this.opening) || this.turn) return;
    const content = this.queue.shift();
    if (!content) return;
    this.turn = { started: Date.now(), content };
    this.deniedInTurn = false;
    this.refused.clear();
    this.messageId = randomUUID();
    if (!this.agent.takesImages && content.some((block) => block.type === 'image')) {
      this.endTurn(st.sessions.agentNoImages(CLI_LABEL[this.launch.provider]));
      void this.next();
      return;
    }
    const prompt = this.firstPrefix ? [{ type: 'text' as const, text: this.firstPrefix }, ...content] : content;
    this.firstPrefix = '';
    this.turn.content = prompt;
    try {
      const turn = this.agent.prompt(prompt, { keepOpenCalls: true });
      if (this.cancelNext) {
        this.cancelNext = false;
        this.agent.cancel();
      }
      const stopReason = await turn;
      this.meterFromAnswer();
      void this.agent.readQuota();
      // codex-acp ends a turn whose permission was denied with `cancelled`: the user's no, not a failure
      const ready = stopReason === 'end_turn' || stopReason === 'max_tokens' || (stopReason === 'cancelled' && this.deniedInTurn);
      this.endTurn(ready ? null : stopReason);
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
    this.thinking = false;
    this.handlers.onMessage({
      type: 'result', subtype: problem ? 'error_during_execution' : 'success', is_error: !!problem, result: problem ? problem : this.agent.report, duration_ms: ms, session_id: this.launch.sessionId,
      ...(limit ? { limit: true } : {}),
    });
  }

  private partial(text: string) {
    this.thinking = false;
    const fresh = !this.lastPartial || !text.startsWith(this.lastPartial);
    if (fresh) this.stream({ type: 'content_block_start', index: 0, content_block: { type: 'text', text: '' } });
    this.stream({ type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: fresh ? text : text.slice(this.lastPartial.length) } });
    this.lastPartial = text;
  }

  private stream(event: Json) {
    this.handlers.onMessage({ type: 'stream_event', parent_tool_use_id: null, event });
  }

  /** What the agent tells besides its messages and calls. */
  private update(update: SessionUpdate) {
    switch (update.sessionUpdate) {
      case 'agent_thought_chunk':
        if (this.thinking) return;
        this.thinking = true;
        this.lastPartial = '';
        this.assistant([{ type: 'thinking', thinking: '' }]);
        return;
      case 'plan':
        this.thinking = false;
        this.lastPartial = '';
        this.assistant([{ type: 'tool_use', id: `plan-${++this.plans}`, name: 'TodoWrite', input: planInput(update.entries) }]);
        return;
      case 'usage_update': this.meter(update); return;
      case 'available_commands_update': this.handlers.onMessage({ type: 'system', subtype: 'commands_changed', commands: commandsOf(update.availableCommands) }); return;
      case 'config_option_update': this.configure(update.configOptions); return;
      case 'current_mode_update': this.mode = update.currentModeId; return;
    }
  }

  /**
   * The agent's meter: how full its context is, and what it spent since it last said, in dollars only (no price table
   * for an agent). Its cost is the whole conversation's: a conversation loaded again starts from what it says first.
   */
  private meter(update: UsageUpdate) {
    this.metered = true;
    const cost = update.cost && update.cost.currency.toUpperCase() === 'USD' ? update.cost.amount : null;
    let dollars = 0;
    if (cost !== null) {
      dollars = this.costSeen === null ? (this.loaded ? 0 : cost) : Math.max(0, cost - this.costSeen);
      this.costSeen = cost;
    }
    this.handlers.onMessage({ type: 'agent_usage', used: update.used, size: update.size, ...(dollars > 0 ? { cost_usd: dollars, model: this.model() } : {}) });
  }

  /** An agent that sends no meter: the tokens its answer says the turn used (codex-acp's `usage`). */
  private meterFromAnswer() {
    const used = asNumber(this.agent.turnUsage?.totalTokens);
    if (!this.metered && used) this.handlers.onMessage({ type: 'agent_usage', used });
    const input = asNumber(this.agent.turnUsage?.inputTokens);
    const output = asNumber(this.agent.turnUsage?.outputTokens);
    if (input || output) this.handlers.onMessage({ type: 'agent_usage', turn_input: input, turn_output: output });
  }

  private activity(event: AcpActivity) {
    this.thinking = false;
    if (event.t === 'say') {
      this.lastPartial = '';
      this.assistant([{ type: 'text', text: event.text }]);
    } else if (event.t === 'act') {
      this.lastPartial = '';
      this.tools.set(event.id, event.tool);
      const call = this.agent.callOf(event.id);
      const input = call && (event.tool.startsWith('mcp__') || isMcpCall(call.rawInput)) ? inputOf({ toolCallId: event.id, ...call }, event.tool) : { [TOOL_INPUT[event.tool] ?? 'description']: event.detail };
      this.assistant([{ type: 'tool_use', id: event.id, name: event.tool, input }]);
    } else {
      this.done(event);
    }
  }

  /**
   * A call's end: its output, and for an edit the diff of each file as Claude's Edit gives it (the first with the call,
   * any other as a call of its own), whenever the agent sent it (the call, a later update, its permission request).
   */
  private done(event: Extract<AcpActivity, { t: 'act_done' }>) {
    const reason = this.refused.get(event.id);
    this.refused.delete(event.id);
    const text = reason ?? event.output?.lines.join('\n') ?? '';
    const tool = this.tools.get(event.id) ?? '';
    this.tools.delete(event.id);
    const changes = event.ok && DIFF_TOOLS.has(tool) ? changesOf(this.agent.callOf(event.id) ?? {}) : [];
    this.result(event.id, text, !event.ok || !!reason, changes[0], event.ok && !text);
    changes.slice(1).forEach((change, index) => {
      const id = `${event.id}:${index + 1}`;
      this.assistant([{ type: 'tool_use', id, name: 'Edit', input: { file_path: change.path } }]);
      this.result(id, '', false, change);
    });
  }

  private result(id: string, text: string, isError: boolean, change?: Parameters<typeof editResult>[0], quiet = false) {
    this.handlers.onMessage({
      type: 'user', parent_tool_use_id: null, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content: text, is_error: isError, ...(quiet ? { quiet: true } : {}) }] },
      ...(change ? { tool_use_result: editResult(change) } : {}),
    });
  }

  private assistant(content: Json[]) {
    this.handlers.onMessage({ type: 'assistant', parent_tool_use_id: null, message: { id: this.messageId, role: 'assistant', model: this.model(), content } });
  }

  private ask(request: RequestPermissionRequest, call: ToolCallUpdate): Promise<RequestPermissionResponse> {
    if (touchesKeyFile(call, this.launch.hidden ?? [], this.launch.cwd)) return Promise.resolve(choose(request.options, ['reject_once', 'reject_always']));
    const tool = askedTool(this.agent.toolName(call), call);
    const input = inputOf(call, tool);
    if (this.launch.permissionMode === 'plan' && !tool.startsWith('mcp__') && !READ_ONLY_KINDS.includes(call.kind as ToolKind)) {
      this.agent.announce(call.toolCallId);
      this.refused.set(call.toolCallId, st.sessions.planNoWrite);
      this.deniedInTurn = true;
      return Promise.resolve(choose(request.options, ['reject_once', 'reject_always']));
    }
    if (this.allowedByRules(tool, call, input)) return Promise.resolve(choose(request.options, ['allow_once', 'allow_always']));
    this.agent.announce(call.toolCallId);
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

  /** A question the agent asks the user (a form): shown as an MCP server's, the agent's name for its server. */
  private elicit(request: CreateElicitationRequest): Promise<CreateElicitationResponse> {
    if (request.mode !== 'form' || !('requestedSchema' in request)) return Promise.resolve({ action: 'decline' });
    const requestId = randomUUID();
    return new Promise((resolve) => {
      this.elicited.set(requestId, resolve);
      this.handlers.onMessage({ type: 'control_request', request_id: requestId, request: { subtype: 'elicitation', mcp_server_name: CLI_LABEL[this.launch.provider], message: request.message, requested_schema: request.requestedSchema, title: asString(asJson(request.requestedSchema).title) } });
    });
  }

  private fail(why: string) {
    if (!this.turn) this.turn = { started: Date.now(), content: [] };
    this.endTurn(why || st.process.stopped);
  }

  private gone(why: string) {
    if (this.exitedOnce) return;
    for (const asked of this.asked.values()) asked.resolve({ outcome: { outcome: 'cancelled' } });
    this.asked.clear();
    for (const resolve of this.elicited.values()) resolve({ action: 'cancel' });
    this.elicited.clear();
    if (this.turn) {
      this.agent.failOpenCalls();
      this.endTurn(this.stopping ? st.process.stopped : why || st.process.stopped);
    }
    this.exitedOnce = true;
    this.handlers.onExit({ code: this.stopping ? 0 : 1, signal: null, stderr: this.stopping ? '' : why });
  }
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
