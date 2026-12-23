import { createHash, randomUUID } from 'node:crypto';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {
  type ContentBlock, type CreateElicitationRequest, type CreateElicitationResponse, type McpServer, type NewSessionResponse, type RequestPermissionRequest, type ToolKind,
  type RequestPermissionResponse, RequestError, type SessionConfigOption, type SessionUpdate, type ToolCallUpdate, type UsageUpdate,
} from '@agentclientprotocol/sdk';
import { type ImageUpload, isPermissionMode, type PermissionMode, type WorkerCli, type WorkerLimit, type WorkerModel, type WorkerOption } from '../../shared/protocol.ts';
import { effortOption, governsPermissions, speedOption, switchOf } from '../../shared/agent-options.ts';
import { ALWAYS_ASKED_TOOLS, MCP_SERVER_NAME } from '../../shared/triggers.ts';
import { type ElicitationAnswer, type LaunchOptions, type PermissionAnswer, type ProcessHandle, type ProcessHandlers, RUN_TOOLS, SESSION_TOOLS } from '../claude-process.ts';
import { DIFF_TOOLS } from '../diffs.ts';
import { isHiddenPath } from '../hidden-files.ts';
import { st } from '../i18n/index.ts';
import { asJson, asNumber, asString, type Json } from '../json.ts';
import { agentLabel } from './registry.ts';
import { AcpAgent, type AcpActivity, type AcpCall, type AcpTransport, callPaths, currentMode, currentModel, isMcpCall, modelChoices, offeredModes, optionChoices, pickMode, spawnTransport, WRITES } from './acp.ts';
import { totalTokens } from '../../shared/usage.ts';
import { acpMcpServers, askedTool, changesOf, choose, commandsOf, editResult, inputOf, planInput, turnTokens } from './acp-lines.ts';
import { allowedByRules } from './acp-rules.ts';
import { type AgentLaunch, FIND_TOOLS, forbiddenMode, specOf } from './agents.ts';
import { PICTURE_WAIT_MS, type PictureRef, pictureSize, resolvePictures, textPictures } from './pictures.ts';

export { acpMcpServers } from './acp-lines.ts';

export const OPEN_SPACE_MCP = 'open-space';

/** How long the picture folder of a session on an agent outlives its process: the thread copies its pictures right away. */
const PICTURE_DIR_GRACE_MS = 60_000;

/** ACP's "quota exceeded" error (codex-acp's QuotaExceededError), its data maybe with the meter's `resetsAt` */
const QUOTA_EXCEEDED = -32003;
/** how an agent that does not send it words its quota in the error it answers (agy: Google's RESOURCE_EXHAUSTED, a 429) */
const QUOTA_WORDS = /quota|usage limit|rate.?limit|resource.?exhausted|\b429\b/i;
/** The variables a session's MCP servers get from its environment: where to find node and npx, and os-secret's address for the Playwright filter. */
const SERVER_ENV = ['PATH', 'HOME', 'OPEN_SPACE_SECRETS'];

export const saysQuota = (text: string): boolean => QUOTA_WORDS.test(text) || /limite d['’](?:utilisation|usage)/i.test(text);

/**
 * Whether a failed turn is the agent at its usage limit, not a crash: only an error the agent answered to the prompt
 * says so, never a process that died with such words in what it wrote (a disk quota, a tool's 429).
 */
export function isQuotaError(error: unknown): boolean {
  if (!(error instanceof RequestError)) return false;
  return error.code === QUOTA_EXCEEDED || QUOTA_WORDS.test(error.message);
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
  /** what was chosen for the agent's own options (effort, speed…), by option id; a run's effort and fast mode go to the options of those categories */
  options?: Record<string, string>;
  /** started by another session: an agent offering none of the known modes runs nothing, instead of keeping its own default */
  strictModes?: true;
  /** the whole thread as a handoff, sent first when the agent lost its conversation (session/load failed) */
  history?: () => string;
}

export interface AcpProcessDeps {
  launches: Partial<Record<WorkerCli, AgentLaunch>>;
  client: { name: string; version: string };
  keyFiles?: readonly string[];
  transport?: (cwd: string, launch: AgentLaunch) => AcpTransport;
  /** the models an agent offers its sessions (its `model` option), each time a session opens or the list changes */
  onModels?: (provider: WorkerCli, models: WorkerModel[]) => void;
  /** what an agent's sessions can be set to besides the model (its other options), as a session last heard them */
  onOptions?: (provider: WorkerCli, options: WorkerOption[]) => void;
  /** the usage windows an agent says in its ACP traffic (`quota/status_update`), when it does; read again after each turn */
  onLimits?: (provider: WorkerCli, limits: WorkerLimit[]) => void;
}

export type AcpProcessFactory = (launch: AcpLaunch, handlers: ProcessHandlers) => ProcessHandle;

const READ_ONLY_KINDS: readonly (ToolKind | undefined)[] = ['read', 'search', 'fetch'];
const TOOL_INPUT: Record<string, string> = { Bash: 'command', Read: 'file_path', Edit: 'file_path', Grep: 'pattern', WebFetch: 'url' };

export function createAcpProcessFactory(deps: AcpProcessDeps): AcpProcessFactory {
  return (launch, handlers) => new AcpProcess(deps, deps.keyFiles ? { ...launch, hidden: deps.keyFiles } : launch, handlers);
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
  private optionsTold = '';
  private readonly touched = new Set<string>();
  /** where a picture its agent names may be read from (AgentSpec.images); none for an agent that draws nothing */
  private readonly pictureFolders: string[];
  /** a private folder of its own (mkdtemp, 0700) the pictures it shows are written to before the thread copies them */
  private pictureDir: Promise<string> | null = null;
  /** the pictures already shown, by their hash: one named twice (its data, then its file) shows once */
  private readonly shownPictures = new Set<string>();
  /** the running turn reached a key file: nothing more of it reaches the thread, and the agent's conversation is dropped */
  private sealed = false;
  private readonly keyCalls = new Set<string>();
  /** its mode was set at open: a later change to a mode that never asks stops it */
  private modeSet = false;

  constructor(deps: AcpProcessDeps, launch: AcpLaunch, handlers: ProcessHandlers) {
    this.deps = deps;
    this.launch = launch;
    this.handlers = handlers;
    if (launch.untrusted) throw new Error(st.sessions.agentUntrusted(agentLabel(launch.provider)));
    const agentLaunch = deps.launches[launch.provider];
    if (!agentLaunch) throw new Error(st.sessions.providerMissing(agentLabel(launch.provider)));
    const modeEnv = specOf(launch.provider).modeEnv?.(launch.permissionMode) ?? {};
    this.modeEnv = JSON.stringify(modeEnv);
    const env = { ...agentLaunch.env, ...modeEnv, ...launch.env };
    this.pictureFolders = specOf(launch.provider).images?.folders(env) ?? [];
    // what an agent's MCP servers need of its environment: it may start them with only what it is given
    this.serverEnv = Object.fromEntries(SERVER_ENV.flatMap((name) => (env[name] ? [[name, env[name] as string]] : [])));
    const transport = deps.transport ? deps.transport(launch.cwd, agentLaunch) : spawnTransport(agentLaunch.file, agentLaunch.args, launch.cwd, env, agentLaunch.masked);
    this.agent = new AcpAgent(transport, {
      cwd: launch.cwd,
      client: deps.client,
      allow: () => false,
      onActivity: (event) => this.activity(event),
      onCall: (id, call) => this.watchCall(id, call),
      onPartial: (text) => this.partial(text),
      onPermission: (request, call) => this.ask(request, call),
      onUpdate: (update) => this.update(update),
      onElicitation: (request) => this.elicit(request),
      onQuota: (limits) => this.deps.onLimits?.(this.launch.provider, limits),
      picturesOf: specOf(launch.provider).images?.ofCall,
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

  /** The model (its `model` option), its other options (set_options) and the permission mode (AgentSpec.sessionModes) at once; anything else is Claude Code's. */
  async control(request: Json): Promise<Json> {
    if (request.subtype === 'set_model') return this.setModel(asString(request.model));
    if (request.subtype === 'set_options') return this.setOptions(asJson(request.options));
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
      ...acpMcpServers(this.launch.toolsMcp, {}),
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
      this.modeSet = true;
      if (this.launch.model) {
        const options = await this.agent.setModel(session, this.launch.model).catch(() => null);
        if (options) this.configure(options);
      }
      await this.applyChoices();
      this.tellModels();
      this.tellOptions();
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
   * The agent's mode for a permission mode: the first of AgentSpec.sessionModes it offers that asks before acting
   * (forbiddenMode), set when `always` or when it is in another. One it does not offer fails, but an agent Open Space
   * knows nothing about (lenientModes) keeps its own default then, unless that one never asks, and except for plan,
   * which must never write.
   */
  private async applyMode(mode: PermissionMode, always: boolean) {
    const session = this.session;
    if (!session) return;
    const spec = specOf(this.launch.provider);
    const asks = (id: string) => !this.forbidden(id);
    const wanted = spec.sessionModes[mode].filter(asks);
    const offered = pickMode(session, wanted);
    if (!offered && spec.lenientModes && this.launch.strictModes) throw new Error(st.sessions.agentUnknownModes(agentLabel(this.launch.provider)));
    if (!offered && spec.lenientModes && mode !== 'plan') {
      const kept = this.defaultMode;
      if (kept && !asks(kept)) throw new Error(st.sessions.agentForbiddenMode(kept));
      if (kept && this.mode !== kept && (await this.agent.setMode(session, kept))) this.mode = kept;
      return;
    }
    const target = offered ?? wanted[0];
    if (!target) throw new Error(st.sessions.agentForbiddenMode(spec.sessionModes[mode][0] ?? mode));
    if (!always && this.mode === target) return;
    if (!(await this.agent.setMode(session, target))) throw new Error(st.sessions.providerMode(target));
    this.mode = target;
  }

  /** Whether this agent's mode never asks before acting, by its spec or by what it says of itself. */
  private forbidden(id: string): boolean {
    const described = this.session ? offeredModes(this.session).find((each) => each.id === id) : undefined;
    return forbiddenMode(specOf(this.launch.provider), described ?? { id });
  }

  /** The agent moved itself into a mode that never asks: its turn ends there, and the process with it. */
  private watchMode() {
    if (!this.modeSet || !this.mode || !this.forbidden(this.mode)) return;
    const mode = this.mode;
    this.modeSet = false;
    this.interrupt();
    this.fail(st.sessions.agentForbiddenMode(mode));
    this.stopping = true;
    this.agent.close();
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
    await this.applyChoices();
    return { model: this.model() };
  }

  /** The agent's own options a session may be set to: never one that governs what it may do without asking, nor a value that says it never asks. */
  private offered(): WorkerOption[] {
    const spec = specOf(this.launch.provider);
    return optionChoices(this.session?.configOptions ?? []).filter((option) => !governsPermissions(option))
      .map((option) => ({ ...option, values: option.values.filter((value) => !forbiddenMode(spec, value)) }))
      .filter((option) => option.values.length > 1);
  }

  /** What the session wants of the agent's options: a run's effort and fast mode for the options of those categories, then what was chosen by id. */
  private wanted(offered: readonly WorkerOption[]): Record<string, string> {
    const effort = effortOption(offered), speed = speedOption(offered);
    const fast = speed ? switchOf(speed)?.on : undefined;
    return {
      ...(effort && this.launch.effort ? { [effort.id]: this.launch.effort } : {}),
      ...(speed && fast && this.launch.fastMode ? { [speed.id]: fast } : {}),
      ...this.launch.options,
    };
  }

  /**
   * Sets the options chosen for the session that the agent offers and is not on yet, one at a time: setting one may
   * change the others (a model that takes other efforts). A choice the agent does not offer now is kept for later.
   */
  private async applyChoices() {
    const session = this.session;
    if (!session) return;
    const tried = new Set<string>();
    for (;;) {
      const offered = this.offered();
      const wanted = this.wanted(offered);
      const next = offered.find((option) => !tried.has(option.id) && wanted[option.id] && wanted[option.id] !== option.current && option.values.some((value) => value.id === wanted[option.id]));
      if (!next || !this.session) return;
      tried.add(next.id);
      const options = await this.agent.setOption(this.session, next.id, wanted[next.id]).catch(() => null);
      if (options) this.configure(options);
    }
  }

  private async setOptions(changes: Json): Promise<Json> {
    const kept = { ...this.launch.options };
    for (const [id, value] of Object.entries(changes)) {
      if (value) kept[id] = asString(value);
      else delete kept[id];
    }
    this.launch = { ...this.launch, options: kept };
    if (await this.opened()) await this.applyChoices();
    return {};
  }

  /**
   * A mode whose variables differ (AgentSpec.modeEnv) needs the agent started again: the turn under way is cancelled and
   * the change refused, so the session relaunches it; Open Space's own gate (allowedByRules) reads it at once, so what is
   * left of the turn already keeps plan's limits.
   */
  private async setPermissionMode(mode: PermissionMode): Promise<Json> {
    this.launch = { ...this.launch, permissionMode: mode };
    if (JSON.stringify(specOf(this.launch.provider).modeEnv?.(mode) ?? {}) !== this.modeEnv) {
      if (this.turn) this.deniedInTurn = true;
      this.interrupt();
      throw new Error(st.sessions.agentModeAtStart);
    }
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
    this.tellOptions();
    this.watchMode();
  }

  private tellOptions() {
    const options = this.offered();
    const told = JSON.stringify(options);
    if (told === this.optionsTold) return;
    this.optionsTold = told;
    this.handlers.onMessage({ type: 'system', subtype: 'options_changed', options });
    if (options.length) this.deps.onOptions?.(this.launch.provider, options);
  }

  private tellModels() {
    const models = modelChoices(this.session?.configOptions ?? []);
    const told = JSON.stringify(models);
    if (!models.length || told === this.modelsTold) return;
    this.modelsTold = told;
    this.deps.onModels?.(this.launch.provider, models);
  }

  private async next() {
    if (this.turn || this.exitedOnce || this.stopping) return;
    this.opening ??= this.open();
    if (!(await this.opening) || this.turn) return;
    const content = this.queue.shift();
    if (!content) return;
    this.turn = { started: Date.now(), content };
    this.deniedInTurn = false;
    this.refused.clear();
    this.messageId = randomUUID();
    if (!this.agent.takesImages && content.some((block) => block.type === 'image')) {
      this.endTurn(st.sessions.agentNoImages(agentLabel(this.launch.provider)));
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
    if (this.sealed) {
      void this.stop(0);
      return;
    }
    void this.next();
  }

  private endTurn(reason: string | null, reached = false) {
    if (!this.turn) return;
    const ms = Date.now() - this.turn.started;
    this.turn = null;
    this.thinking = false;
    const problem = this.sealed ? st.sessions.agentKeyFile : reason;
    const limit = reached && !this.sealed;
    this.handlers.onMessage({
      type: 'result', subtype: problem ? 'error_during_execution' : 'success', is_error: !!problem, result: problem ? problem : this.agent.report, duration_ms: ms, session_id: this.launch.sessionId,
      ...(limit ? { limit: true } : {}),
    });
  }

  /**
   * Every call the agent tells of, whatever its kind and whether it asks or not: one that names a key file (its paths,
   * its title, its input) stops the turn, its output and all the turn says after it are kept from the thread, and the
   * agent's conversation, which may hold what it read, is dropped (the next message starts a new one).
   */
  private watchCall(id: string, call: AcpCall) {
    if (this.keyCalls.has(id)) return;
    if (!touchesKeyFile(call, this.launch.hidden ?? [], this.launch.cwd)) { this.tellTouched(call); return; }
    this.keyCalls.add(id);
    this.refused.set(id, st.sessions.keyFileRefused);
    if (this.sealed) return;
    this.sealed = true;
    this.lastPartial = '';
    this.interrupt();
    this.launch.onConversation('');
    if (!this.turn) void this.stop(0);
  }

  /** Where the agent works, told once each: a command's own folder and the files of its calls, by which the session's repository is known (tag rules). */
  private tellTouched(call: AcpCall) {
    if (this.sealed) return;
    const paths = [asString(asJson(call.rawInput).cwd), ...callPaths(call)].filter((each) => path.isAbsolute(each) && !this.touched.has(each));
    if (!paths.length) return;
    for (const each of paths) this.touched.add(each);
    this.handlers.onMessage({ type: 'system', subtype: 'agent_touched', paths });
  }

  private partial(text: string) {
    if (this.sealed) return;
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
    if (this.sealed && (update.sessionUpdate === 'plan' || update.sessionUpdate === 'agent_thought_chunk')) return;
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
      case 'current_mode_update':
        this.mode = update.currentModeId;
        this.watchMode();
        return;
    }
  }

  /**
   * The agent's meter: how full its context is, and what it spent since it last said, in dollars only.
   * Its cost is the whole conversation's: a conversation loaded again starts from what it says first.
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
    const tokens = turnTokens(this.agent.turnUsage ?? {});
    if (this.costSeen === null && totalTokens(tokens)) this.handlers.onMessage({ type: 'agent_usage', tokens, model: this.model() });
  }

  private activity(event: AcpActivity) {
    this.thinking = false;
    if (event.t === 'say') {
      if (this.sealed) return;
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
    const pictures = this.sealed ? [] : event.t === 'act_done' ? event.pictures ?? [] : event.t === 'say' ? textPictures(event.text, this.pictureFolders) : [];
    if (pictures.length && this.pictureFolders.length) void this.showPictures(pictures);
  }

  /**
   * The pictures its agent made with its own tool (Codex's image_gen, Antigravity's image-generator, OpenCode's
   * generate_image): read as an image run reads them, then sent to the thread as a SendUserFile call would be.
   */
  private async showPictures(refs: readonly PictureRef[]) {
    const pictures = await resolvePictures(refs, this.pictureFolders, { timeoutMs: PICTURE_WAIT_MS, stopped: () => this.exitedOnce || this.sealed });
    for (const picture of pictures) {
      if (this.sealed || this.exitedOnce) return;
      const bytes = Buffer.from(picture.data, 'base64');
      const hash = createHash('sha256').update(bytes).digest('hex');
      if (this.shownPictures.has(hash)) continue;
      this.shownPictures.add(hash);
      let file: string;
      try {
        this.pictureDir ??= mkdtemp(path.join(os.tmpdir(), 'open-space-pictures-'));
        file = path.join(await this.pictureDir, `${hash}.${picture.mediaType.split('/')[1]}`);
        await writeFile(file, bytes, { mode: 0o600, flag: 'wx' }).catch((error: NodeJS.ErrnoException) => { if (error.code !== 'EEXIST') throw error; });
      } catch {
        continue;
      }
      if (this.sealed) return;
      const id = `picture-${randomUUID()}`;
      const generated = { by: this.launch.provider, prompt: '', ...pictureSize(bytes) };
      this.assistant([{ type: 'tool_use', id, name: 'SendUserFile', input: { display: 'render' } }]);
      this.handlers.onMessage({
        type: 'user', parent_tool_use_id: null, message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: id, content: '' }] },
        tool_use_result: { caption: st.workers.imageCaption(agentLabel(this.launch.provider)), attachments: [{ path: file, size: bytes.length, isImage: true }], generated },
      });
    }
  }

  /**
   * A call's end: its output, and for an edit the diff of each file as Claude's Edit gives it (the first with the call,
   * any other as a call of its own), whenever the agent sent it (the call, a later update, its permission request).
   */
  private done(event: Extract<AcpActivity, { t: 'act_done' }>) {
    const reason = this.refused.get(event.id) ?? (this.sealed ? st.sessions.keyFileRefused : undefined);
    this.refused.delete(event.id);
    const text = reason ?? event.output?.lines.join('\n') ?? '';
    const tool = this.tools.get(event.id) ?? '';
    this.tools.delete(event.id);
    const changes = event.ok && !reason && DIFF_TOOLS.has(tool) ? changesOf(this.agent.callOf(event.id) ?? {}) : [];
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
    const writes = !!call.kind && WRITES.includes(call.kind);
    if (this.launch.permissionMode === 'plan' && (writes || (!tool.startsWith('mcp__') && !READ_ONLY_KINDS.includes(call.kind as ToolKind)))) {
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
   * plan mode nothing that writes or runs a command goes through. A short list's find_tools only changes what is listed:
   * what it adds is asked under its own name.
   */
  private allowedByRules(tool: string, call: ToolCallUpdate, input: Record<string, unknown>): boolean {
    if (ALWAYS_ASKED_TOOLS.includes(tool)) return false;
    if (this.launch.permissionMode === 'plan' && (tool === 'Bash' || (!!call.kind && WRITES.includes(call.kind)))) return false;
    if (specOf(this.launch.provider).shortToolList && tool === `mcp__${MCP_SERVER_NAME}__${FIND_TOOLS}`) return true;
    const rules = [...(this.launch.allowedTools ?? []), ...(this.launch.run ? RUN_TOOLS : this.launch.openSpaceMcpUrl ? SESSION_TOOLS : [])];
    return allowedByRules(rules, { tool, kind: call.kind, ...(tool === 'Bash' ? { command: String(input.command ?? '') } : {}) });
  }

  /** A question the agent asks the user (a form): shown as an MCP server's, the agent's name for its server. */
  private elicit(request: CreateElicitationRequest): Promise<CreateElicitationResponse> {
    if (request.mode !== 'form' || !('requestedSchema' in request)) return Promise.resolve({ action: 'decline' });
    const requestId = randomUUID();
    return new Promise((resolve) => {
      this.elicited.set(requestId, resolve);
      this.handlers.onMessage({ type: 'control_request', request_id: requestId, request: { subtype: 'elicitation', mcp_server_name: agentLabel(this.launch.provider), message: request.message, requested_schema: request.requestedSchema, title: asString(asJson(request.requestedSchema).title) } });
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
    this.dropPictureDir();
  }

  /** Its private picture folder goes, once the thread has had time to copy what it showed. */
  private dropPictureDir() {
    const dir = this.pictureDir;
    if (!dir) return;
    this.pictureDir = null;
    setTimeout(() => { void dir.then((folder) => rm(folder, { recursive: true, force: true })).catch(() => undefined); }, PICTURE_DIR_GRACE_MS).unref();
  }
}

/** what a call's input writes into a file rather than names: never read as a path */
const WRITTEN_KEYS = new Set(['content', 'newText', 'oldText', 'newString', 'oldString', 'new_string', 'old_string', 'diff', 'patch', 'edits']);
/** what separates the words of a title or an input that may name a file */
const NOT_A_PATH = /[\s'"`<>|;&()=,{}[\]]+/;

/** The texts of a call's raw input that may name a file, whatever its nesting (codex's `arguments.code`, agy's `CommandLine`). */
function inputTexts(value: unknown, key = ''): string[] {
  if (WRITTEN_KEYS.has(key)) return [];
  if (typeof value === 'string') return [value];
  if (Array.isArray(value)) return value.flatMap((each) => inputTexts(each));
  if (value && typeof value === 'object') return Object.entries(value).flatMap(([name, each]) => inputTexts(each, name));
  return [];
}

/** A text with its home folder written out: `~`, `$HOME` and `${HOME}`, and without a `file://` prefix. */
function homeExpanded(text: string, home: string): string {
  return text.replace(/\$\{HOME\}|\$HOME\b/g, home).replace(/(^|[\s'"=:(`])~(?=[/\\]|$|[\s'"`;|&)])/g, `$1${home}`).replace(/file:\/\//g, '');
}

/** What a call says of the files it touches: its title, its name, its input and its paths, as the key-file check reads them. */
export type KeyFileCall = Partial<Pick<ToolCallUpdate, 'toolCallId' | 'kind' | 'title' | 'rawInput' | 'locations' | 'content'>> & { name?: string | null };

/**
 * Whether a call names one of Open Space's key files (LaunchOptions.hidden, a folder's path standing for all it holds): by its paths, or by a word of its title or its
 * input that resolves to one from the folder, `~` and `$HOME` written out, case aside. A heuristic: a file reached
 * without being named (a glob, a variable, a script) is not seen, see docs/ARCHITECTURE.md.
 */
export function touchesKeyFile(call: KeyFileCall, keyFiles: readonly string[], cwd: string, home = os.homedir()): boolean {
  if (!keyFiles.length) return false;
  const words = [call.title ?? '', call.name ?? '', ...inputTexts(call.rawInput)].flatMap((text) => homeExpanded(text, home).split(NOT_A_PATH)).filter(Boolean);
  const paths = callPaths(call).map((file) => homeExpanded(file, home));
  return [...paths, ...words].some((word) => isHiddenPath(path.resolve(cwd, word), keyFiles));
}
