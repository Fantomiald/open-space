import { spawn } from 'node:child_process';
import path from 'node:path';
import { Readable, Writable } from 'node:stream';
import {
  client, type ClientConnection, type Cost, type CreateElicitationRequest, type CreateElicitationResponse, type InitializeRequest, type InitializeResponse, ndJsonStream, PROTOCOL_VERSION, RequestError, type RequestPermissionRequest, type RequestPermissionResponse,
  type SessionConfigOption, type NewSessionResponse, type SessionUpdate, type StopReason, type Stream, type ToolCallUpdate, type ToolKind,
  type ContentBlock, type McpServer, type NewSessionRequest,
} from '@agentclientprotocol/sdk';
import { toolOutput } from '../actions.ts';
import { asArray, asJson, asString, type Json } from '../json.ts';
import { signalTree } from '../process-tree.ts';
import type { WorkerLimit, WorkerOption } from '../../shared/protocol.ts';
import { storedOptions } from '../../shared/agent-options.ts';
import type { PictureCall, PictureRef } from './pictures.ts';
import { limitsOfQuota } from './quota.ts';
import type { WorkerEvent } from './types.ts';

export const AUTH_REQUIRED = -32000;
const KILL_DELAY_MS = 3000;
const STDERR_TAIL = 1000;
const AUTH_WAIT_MS = 5000;
const EXIT_WAIT_MS = 1000;

export interface AcpTransport { stream: Stream; exited: Promise<string>; kill(): void }

export class AcpSignedOut extends Error {}

export type SignIn = 'ready' | 'signedOut';

export type AcpActivity = Extract<WorkerEvent, { t: 'act' | 'act_done' | 'say' }>;

export interface AcpAgentOptions {
  cwd: string;
  client: { name: string; version: string };
  allow: (call: ToolCallUpdate) => boolean;
  onActivity: (event: AcpActivity) => void;
  /** A session's agent: every call it tells of, as known so far, before the thread hears of it. */
  onCall?: (id: string, call: AcpCall) => void;
  /** A session's agent: the user answers its permission requests, instead of `allow`. */
  onPermission?: (request: RequestPermissionRequest, call: ToolCallUpdate) => Promise<RequestPermissionResponse>;
  /** The message being written, whole so far, before its `say`. */
  onPartial?: (text: string) => void;
  /**
   * A session's agent: what it tells besides its messages and calls (thoughts, a plan, its meter, its commands, its
   * options). A thought and a plan come after the message written before them (it is said first).
   */
  onUpdate?: (update: SessionUpdate) => void;
  /** A session's agent: a question it asks the user (elicitation, form mode); advertised only with this. */
  onElicitation?: (request: CreateElicitationRequest) => Promise<CreateElicitationResponse>;
  /** A session's agent: its usage windows (ACP's `quota/status_update`, or the answer of `quota/status`), when it has any */
  onQuota?: (limits: WorkerLimit[]) => void;
  /** The pictures a finished call made (AgentSpec.images.ofCall), for an agent that draws. */
  picturesOf?: (call: PictureCall, output: string) => PictureRef[];
}

export interface AcpOpenOptions {
  mcpServers?: McpServer[];
  /** appended to the agent's own instructions when it can take them (codex-acp), else returned for the first message */
  systemPrompt?: string;
  /** the agent's conversation to go on with (session/load); a new one when it cannot be loaded */
  load?: string;
  /** asks auth/status first (a worker); a session learns it from session/new instead */
  checkAuth?: boolean;
}

export type AcpOpened = NewSessionResponse & { loaded: boolean; systemPromptTaken: boolean };

interface Call {
  kind?: ToolKind | null; title?: string | null; name?: string | null; rawInput?: unknown; rawOutput?: unknown; locations?: ToolCallUpdate['locations'];
  content?: ToolCallUpdate['content']; done: boolean;
  /** whether the thread was told of it: held until its input is known (OpenCode sends it in a later update) */
  announced?: boolean;
  /** what its terminal printed, as codex-acp sends it (`_meta.terminal_output_delta`, in pieces): no `terminal` capability is announced */
  terminal?: string;
}

/** What the agent said of a call so far. */
export type AcpCall = Readonly<Call>;

/** Whether a call says what it does: an input beyond its folder, or a diff (OpenCode's first message has only its folder or nothing). */
function callKnown(call: Call): boolean {
  const input = asJson(call.rawInput);
  return Object.keys(input).some((key) => key !== 'cwd') || (call.content ?? []).some((each) => each.type === 'diff');
}

/** A text with each of these values written as `***`, the longest first. */
export function masked(text: string, values: readonly string[]): string {
  return [...values].filter(Boolean).sort((a, b) => b.length - a.length).reduce((shown, value) => shown.split(value).join('***'), text);
}

/** A text cut on its left: the end of a value it starts with is written as `***` too. */
function maskedCut(text: string, values: readonly string[]): string {
  const ends = values.flatMap((value) => Array.from({ length: value.length - 1 }, (_, index) => value.slice(index + 1))).sort((a, b) => b.length - a.length);
  const end = ends.find((each) => text.startsWith(each));
  return masked(end ? `***${text.slice(end.length)}` : text, values);
}

/**
 * The agent's process, JSON-RPC on its stdin and stdout. The end of its stderr becomes the error a session shows, devices
 * included: the values of `secrets` (a custom command's NAME=value words) are masked in it, a value cut by the kept tail too.
 */
export function spawnTransport(file: string, args: string[], cwd: string, env: NodeJS.ProcessEnv, secrets: readonly string[] = []): AcpTransport {
  const child = spawn(file, args, { cwd, env, detached: process.platform !== 'win32', stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
  const longest = Math.max(0, ...secrets.map((value) => value.length));
  let stderr = '';
  let cut = false;
  let closed = false;
  child.stderr.on('data', (chunk: Buffer) => {
    const kept = stderr + chunk.toString('utf8');
    cut ||= kept.length > STDERR_TAIL + longest;
    stderr = kept.slice(-(STDERR_TAIL + longest));
  });
  child.stdin.on('error', () => {});
  const tail = () => (cut ? maskedCut(stderr, secrets) : masked(stderr, secrets)).slice(-STDERR_TAIL).trim();
  const exited = new Promise<string>((resolve) => {
    child.on('error', (error) => resolve(masked(error.message, secrets)));
    child.on('close', (code, signal) => {
      closed = true;
      resolve(tail() || `code ${code ?? signal}`);
    });
  });
  return {
    stream: ndJsonStream(Writable.toWeb(child.stdin) as WritableStream<Uint8Array>, Readable.toWeb(child.stdout) as ReadableStream<Uint8Array>),
    exited,
    kill: () => {
      if (closed) return;
      signalTree(child.pid, 'SIGTERM');
      setTimeout(() => { if (!closed) signalTree(child.pid, 'SIGKILL'); }, KILL_DELAY_MS).unref();
    },
  };
}

const optionValues = (option: SessionConfigOption): string[] =>
  option.type === 'select' ? asArray(option.options).flatMap((each) => { const entry = asJson(each); return 'group' in entry ? asArray(entry.options).map((inner) => asString(asJson(inner).value)) : [asString(entry.value)]; }) : [];

const findOption = (options: readonly SessionConfigOption[], category: string) => options.find((option) => option.category === category || option.id === category);

/** The values of a session's `model` option, with their names, as the model menu lists them; none without one. */
export function modelChoices(options: readonly SessionConfigOption[]): { id: string; name: string }[] {
  const option = findOption(options, 'model');
  if (option?.type !== 'select') return [];
  const entries = asArray(option.options).flatMap((each) => { const entry = asJson(each); return 'group' in entry ? asArray(entry.options).map(asJson) : [entry]; });
  return entries.filter((entry) => asString(entry.value)).map((entry) => ({ id: asString(entry.value), name: asString(entry.name) || asString(entry.value) }));
}

/** The model a session is on now, as its `model` option says; '' without one. */
export function currentModel(options: readonly SessionConfigOption[]): string {
  const option = findOption(options, 'model');
  return option ? asString(asJson(option).currentValue) : '';
}

/** A boolean option's two values, as a select's. */
const BOOLEAN_VALUES = [{ id: 'off', name: '' }, { id: 'on', name: '' }];

/** What a session can be set to besides its model and its mode: its other options, a boolean one as off and on. */
export function optionChoices(options: readonly SessionConfigOption[]): WorkerOption[] {
  const model = findOption(options, 'model'), mode = findOption(options, 'mode');
  return storedOptions(options.filter((option) => option !== model && option !== mode).map((option) => {
    const raw = asJson(option);
    const entries = option.type === 'select' ? asArray(option.options).flatMap((each) => { const entry = asJson(each); return 'group' in entry ? asArray(entry.options).map(asJson) : [entry]; }) : [];
    return {
      id: option.id, name: asString(raw.name), category: asString(raw.category),
      current: option.type === 'boolean' ? (raw.currentValue === true ? 'on' : 'off') : asString(raw.currentValue),
      values: option.type === 'boolean' ? BOOLEAN_VALUES : entries.map((entry) => ({ id: asString(entry.value), name: asString(entry.name), description: asString(entry.description) })),
    };
  }));
}

/** The mode a session is in now, as the agent said when it was opened or loaded. */
export function currentMode(session: NewSessionResponse): string | null {
  const option = findOption(session.configOptions ?? [], 'mode');
  return (option ? asString(asJson(option).currentValue) : session.modes?.currentModeId) || null;
}

/** A mode the session offers, with what the agent says of it. */
export interface OfferedMode { id: string; name: string; description: string }

/** The modes the session offers (its `mode` option, else its modes), with their names and descriptions. */
export function offeredModes(session: NewSessionResponse): OfferedMode[] {
  const option = findOption(session.configOptions ?? [], 'mode');
  if (option) {
    const entries = asArray(asJson(option).options).flatMap((each) => { const entry = asJson(each); return 'group' in entry ? asArray(entry.options).map(asJson) : [entry]; });
    return entries.filter((entry) => asString(entry.value)).map((entry) => ({ id: asString(entry.value), name: asString(entry.name), description: asString(entry.description) }));
  }
  return (session.modes?.availableModes ?? []).map((each) => ({ id: each.id, name: each.name ?? '', description: each.description ?? '' }));
}

/** The first of the wanted modes the session offers, or null when it offers none of them. */
export function pickMode(session: NewSessionResponse, wanted: readonly string[]): string | null {
  const option = findOption(session.configOptions ?? [], 'mode');
  const offered = option ? optionValues(option) : (session.modes?.availableModes ?? []).map((each) => each.id);
  return wanted.find((mode) => offered.includes(mode)) ?? null;
}

export const TOOLS: Partial<Record<ToolKind, string>> ={ execute: 'Bash', read: 'Read', edit: 'Edit', delete: 'Edit', move: 'Edit', search: 'Grep', fetch: 'WebFetch' };
export const WRITES: readonly ToolKind[] = ['edit', 'delete', 'move'];

const SHELL = /^\/bin\/(?:zsh|bash|sh) -lc (['"])([\s\S]*)\1$/;

export function unwrapShell(command: string): string {
  const match = SHELL.exec(command);
  if (!match) return command;
  return match[1] === '"' ? match[2].replace(/\\(["\\$`])/g, '$1') : match[2];
}

const MCP_NAME = /^mcp__[\w.-]+__[\w.-]+$/;
const MCP_TOOL = /^[\w.-]+$/;
const SEPARATORS = [': ', ':', '.', '__', '/'];

/** Whether a call's raw input carries a command (codex-acp's `command`, agy's `CommandLine`): a shell call, never an MCP one. */
function carriesCommand(raw: Json): boolean {
  return raw.command !== undefined || raw.CommandLine !== undefined;
}

/** Whether a call is an MCP tool's by its raw input (codex-acp's {server, tool, arguments}), of whatever server. */
export function isMcpCall(rawInput: unknown): boolean {
  const raw = asJson(rawInput);
  return !!asString(raw.server) && !carriesCommand(raw);
}

/** the kinds an MCP call comes as: codex-acp's {server, tool} input as execute, OpenCode's titled call as other, or none */
const MCP_INPUT_KINDS: readonly (ToolKind | null | undefined)[] = ['execute', 'other', null, undefined];
const MCP_TITLE_KINDS: readonly (ToolKind | null | undefined)[] = ['other', null, undefined];

/**
 * The MCP tool a call runs, named as under Claude (mcp__<server>__<tool>), or null; only ever a server Open Space gave the
 * session (`servers`), never a call that carries a command, and never a call of a kind that reads, writes, deletes, moves
 * or fetches (OpenCode titles a write with its file: `open-space/set_pending` would pass for the tool). codex-acp gives it
 * in its raw input ({server, tool, arguments}, of kind execute: fixtures/acp-codex-key-files.jsonl) and titles it
 * "<server>: <tool>"; for a call of kind other or none, a title in Claude's form, or a title or name that starts with one of
 * the servers ("<server>: <tool>", "<server>.<tool>", "<server>__<tool>", "mcp_<server>_<tool>", and for a call of kind
 * other "<server>_<tool>" as OpenCode gives it), its dashes maybe turned into underscores.
 */
export function mcpToolName(call: { kind?: ToolKind | null; title?: string | null; name?: string | null; rawInput?: unknown }, servers: readonly string[]): string | null {
  const raw = asJson(call.rawInput);
  if (carriesCommand(raw) || !MCP_INPUT_KINDS.includes(call.kind)) return null;
  if (asString(raw.server)) return servers.includes(asString(raw.server)) && MCP_TOOL.test(asString(raw.tool)) ? `mcp__${asString(raw.server)}__${asString(raw.tool)}` : null;
  if (!MCP_TITLE_KINDS.includes(call.kind)) return null;
  const labels = [call.title, call.name].map((label) => (label ?? '').trim()).filter(Boolean);
  const byLength = [...servers].sort((a, b) => b.length - a.length);
  const named = labels.find((label) => MCP_NAME.test(label) && byLength.some((server) => label.startsWith(`mcp__${server}__`) && MCP_TOOL.test(label.slice(`mcp__${server}__`.length))));
  if (named) return named;
  for (const label of labels) {
    for (const server of byLength) {
      for (const spelled of new Set([server, server.replace(/-/g, '_')])) {
        const starts = [...SEPARATORS.map((separator) => `${spelled}${separator}`), `mcp_${spelled}_`, ...(call.kind === 'other' ? [`${spelled}_`] : [])];
        const start = starts.find((each) => label.startsWith(each));
        const tool = start ? label.slice(start.length).trim() : '';
        if (tool && MCP_TOOL.test(tool)) return `mcp__${server}__${tool}`;
      }
    }
  }
  return null;
}

/** What an MCP call was given: codex-acp's `arguments`, else the raw input as it is. */
export function mcpArguments(rawInput: unknown): Record<string, unknown> {
  const raw = asJson(rawInput);
  return asString(raw.server) && 'arguments' in raw ? asJson(raw.arguments) : raw;
}

export function callPaths(call: Pick<ToolCallUpdate, 'locations' | 'content'>): string[] {
  const located = (call.locations ?? []).map((location) => location.path);
  const diffs = (call.content ?? []).flatMap((each) => (each.type === 'diff' ? [each.path] : []));
  return [...new Set([...located, ...diffs])];
}

export const insideFolder = (cwd: string, file: string) => {
  const relative = path.relative(cwd, path.resolve(cwd, file));
  return relative !== '' && !relative.startsWith('..') && !path.isAbsolute(relative);
};

function commandOf(rawInput: unknown): string {
  const command = asJson(rawInput).command;
  if (Array.isArray(command)) return command.map((part) => asString(part)).join(' ');
  return asString(command);
}

/** A call's output: its text content (agy), else what its terminal printed (codex-acp), else its raw output's text. */
function outputOf(call: Call): string {
  const text = (call.content ?? []).flatMap((each) => (each.type === 'content' && each.content.type === 'text' ? [each.content.text] : [])).join('\n');
  if (text) return text;
  if (call.terminal) return call.terminal;
  const raw = call.rawOutput;
  if (typeof raw === 'string') return raw;
  const json = asJson(raw);
  return asString(json.output) || [asString(json.stdout), asString(json.stderr)].filter(Boolean).join('\n');
}

/** how much of a terminal's output is kept for its result (the thread shows its first lines) */
const TERMINAL_KEPT = 100_000;
/** how many ended calls are remembered by id, so that a late update of one is not told as a new call */
const ENDED_KEPT = 1000;

/** The piece of its terminal's output an update carries (codex-acp's `_meta.terminal_output_delta.data`). */
const terminalDelta = (update: ToolCallUpdate) => asString(asJson(asJson(update._meta).terminal_output_delta).data);

export class AcpAgent {
  readonly files = new Set<string>();
  denied = 0;
  cost: Cost | null = null;
  report = '';
  private readonly transport: AcpTransport;
  private readonly options: AcpAgentOptions;
  private readonly connection: ClientConnection;
  /** the calls not ended yet: an ended one is let go, its input, diffs and output with it */
  private readonly calls = new Map<string, Call>();
  private readonly ended = new Set<string>();
  private sessionId: string | null = null;
  private message: { id: string | null; text: string } = { id: null, text: '' };
  private signIn: SignIn | 'unknown' = 'unknown';
  private signInChanged: (() => void) | null = null;
  private canLoad = false;
  private takesSystemPrompt = false;
  /** the MCP servers the session was given, by name: how its MCP calls are recognized (mcpToolName) */
  private servers: string[] = [];
  /** it takes pictures in a prompt (promptCapabilities.image) */
  takesImages = false;
  /** it says its usage windows (agentCapabilities.quota) */
  hasQuota = false;
  /** what the last turn's answer said it used (codex-acp's `usage`, outside the protocol's schema) */
  turnUsage: Record<string, unknown> | null = null;

  constructor(transport: AcpTransport, options: AcpAgentOptions) {
    this.transport = transport;
    this.options = options;
    this.connection = client({ name: options.client.name })
      .onRequest('session/request_permission', ({ params }) => this.answerPermission(params))
      .onRequest('elicitation/create', ({ params }) => this.options.onElicitation?.(params) ?? { action: 'decline' })
      .onNotification('session/update', ({ params }) => { if (params.sessionId === this.sessionId) this.update(params.update); })
      .onNotification('quota/status_update', (params: unknown) => params, ({ params }) => this.options.onQuota?.(limitsOfQuota(params)))
      .onNotification('auth/status_update', ({ params }) => this.authState(params.state))
      .connect(transport.stream);
  }

  /** Asks the agent for its usage windows now (only when it advertised them); told to onQuota, never throws. */
  async readQuota(): Promise<void> {
    if (!this.hasQuota) return;
    try {
      const answer = await this.request(() => this.connection.agent.request('quota/status', {}));
      this.options.onQuota?.(limitsOfQuota(answer));
    } catch {}
  }

  async start(): Promise<{ authMethods: number; status: boolean }> {
    const init = await this.request(() => this.connection.agent.request<InitializeResponse, InitializeRequest>('initialize', {
      protocolVersion: PROTOCOL_VERSION,
      clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false, ...(this.options.onElicitation ? { elicitation: { form: {} } } : {}) },
      clientInfo: this.options.client,
    }));
    const capabilities = asJson(init.agentCapabilities);
    this.canLoad = capabilities.loadSession === true;
    this.takesSystemPrompt = !!asJson(capabilities.sessionCapabilities).systemPrompt;
    this.takesImages = asJson(capabilities.promptCapabilities).image === true;
    this.hasQuota = capabilities.quota !== undefined && capabilities.quota !== null;
    return { authMethods: init.authMethods?.length ?? 0, status: !!init.agentCapabilities?.auth?.status };
  }

  async signedIn(): Promise<SignIn> {
    const { authMethods, status } = await this.start();
    if (!authMethods || !status) return 'ready';
    const answer = await this.request(() => this.connection.agent.request('auth/status', {}));
    this.authState(answer.state);
    if (this.signIn === 'unknown') await new Promise<void>((resolve) => { this.signInChanged = resolve; setTimeout(resolve, AUTH_WAIT_MS).unref(); });
    return this.signIn === 'signedOut' ? 'signedOut' : 'ready';
  }

  async open(options: AcpOpenOptions = {}): Promise<AcpOpened> {
    const { status } = await this.start();
    if (status && options.checkAuth !== false) {
      const answer = await this.request(() => this.connection.agent.request('auth/status', {}));
      if (answer.state === 'unauthenticated') throw new AcpSignedOut();
    }
    this.servers = (options.mcpServers ?? []).map((server) => server.name);
    const systemPrompt = this.takesSystemPrompt ? options.systemPrompt ?? '' : '';
    const systemPromptTaken = systemPrompt !== '';
    const params: NewSessionRequest = {
      cwd: this.options.cwd,
      mcpServers: options.mcpServers ?? [],
      ...(systemPromptTaken ? { systemPrompt: { mode: 'append', content: [{ type: 'text', text: systemPrompt }] } } : {}),
    };
    try {
      if (options.load && this.canLoad) {
        const loaded = await this.loadSession(options.load, params);
        if (loaded) return { ...loaded, systemPromptTaken };
      }
      const session = await this.request(() => this.connection.agent.request<NewSessionResponse, NewSessionRequest>('session/new', params));
      this.sessionId = session.sessionId;
      return { ...session, loaded: false, systemPromptTaken };
    } catch (error) {
      if (error instanceof RequestError && error.code === AUTH_REQUIRED) throw new AcpSignedOut();
      throw error;
    }
  }

  private async loadSession(sessionId: string, params: { cwd: string; mcpServers: McpServer[] }): Promise<(NewSessionResponse & { loaded: true }) | null> {
    try {
      const session = await this.request(() => this.connection.agent.request('session/load', { ...params, sessionId }));
      this.sessionId = sessionId;
      return { ...session, sessionId, loaded: true };
    } catch (error) {
      if (!(error instanceof RequestError) || error.code === AUTH_REQUIRED) throw error;
      return null;
    }
  }

  async setMode(session: NewSessionResponse, mode: string): Promise<boolean> {
    const sessionId = session.sessionId;
    const option = findOption(session.configOptions ?? [], 'mode');
    if (option && optionValues(option).includes(mode)) {
      await this.request(() => this.connection.agent.request('session/set_config_option', { sessionId, configId: option.id, value: mode }));
      return true;
    }
    if (!session.modes?.availableModes.some((each) => each.id === mode)) return false;
    await this.request(() => this.connection.agent.request('session/set_mode', { sessionId, modeId: mode }));
    return true;
  }

  /** The session's model, when it has a `model` option that takes it; the options as they are after, null when it does not. */
  async setModel(session: NewSessionResponse, model: string): Promise<SessionConfigOption[] | null> {
    const option = findOption(session.configOptions ?? [], 'model');
    if (!option) return null;
    const values = optionValues(option);
    if (values.length && !values.includes(model)) return null;
    const answer = await this.request(() => this.connection.agent.request('session/set_config_option', { sessionId: session.sessionId, configId: option.id, value: model }));
    return asArray(asJson(answer).configOptions).length ? (asJson(answer).configOptions as SessionConfigOption[]) : (session.configOptions ?? []);
  }

  /** One of the session's other options (optionChoices), when it has it and offers that value; the options as they are after, null when not. */
  async setOption(session: NewSessionResponse, id: string, value: string): Promise<SessionConfigOption[] | null> {
    const option = (session.configOptions ?? []).find((each) => each.id === id);
    if (!option) return null;
    if (option.type !== 'boolean' && !optionValues(option).includes(value)) return null;
    const params = option.type === 'boolean' ? { type: 'boolean' as const, value: value === 'on' } : { value };
    const answer = await this.request(() => this.connection.agent.request('session/set_config_option', { sessionId: session.sessionId, configId: option.id, ...params }));
    return asArray(asJson(answer).configOptions).length ? (asJson(answer).configOptions as SessionConfigOption[]) : (session.configOptions ?? []);
  }

  /** One turn. `keepOpenCalls`: a call still open at its end stays open (a session: its last update may come after). */
  async prompt(content: string | ContentBlock[], options: { keepOpenCalls?: boolean } = {}): Promise<StopReason> {
    const sessionId = this.sessionId;
    if (!sessionId) throw new Error('no session');
    this.report = '';
    this.denied = 0;
    this.files.clear();
    this.turnUsage = null;
    const prompt = typeof content === 'string' ? [{ type: 'text' as const, text: content }] : content;
    try {
      const answer = await this.request(() => this.connection.agent.request('session/prompt', { sessionId, prompt }));
      this.turnUsage = 'usage' in answer ? asJson(answer.usage) : null;
      return answer.stopReason;
    } finally {
      this.flushMessage();
      if (!options.keepOpenCalls) for (const [id, call] of this.calls) if (!call.done) this.finishCall(id, call, false);
    }
  }

  /** The calls of a turn still open, failed: the turn ended without them (stopped, or the agent gone). */
  failOpenCalls() {
    for (const [id, call] of this.calls) if (!call.done) this.finishCall(id, call, false);
  }

  /** session/close when the agent has it, then the process. */
  async shut() {
    if (this.sessionId) await Promise.race([this.connection.agent.request('session/close', { sessionId: this.sessionId }).catch(() => {}), new Promise((resolve) => setTimeout(resolve, EXIT_WAIT_MS).unref())]);
    this.close();
  }

  get exited(): Promise<string> { return this.transport.exited; }

  cancel() {
    if (this.sessionId) this.connection.agent.notify('session/cancel', { sessionId: this.sessionId }).catch(() => {});
  }

  close() {
    this.connection.close();
    this.transport.kill();
  }

  private async request<T>(send: () => Promise<T>): Promise<T> {
    try {
      return await Promise.race([send(), this.transport.exited.then((why) => { throw new Error(why); })]);
    } catch (error) {
      if (error instanceof RequestError) throw error;
      const why = await Promise.race([this.transport.exited, new Promise<null>((resolve) => setTimeout(() => resolve(null), EXIT_WAIT_MS).unref())]);
      throw why ? new Error(why) : error;
    }
  }

  private authState(state: string) {
    if (state === 'authenticated' || state === 'not_required') this.signIn = 'ready';
    else if (state === 'unauthenticated') this.signIn = 'signedOut';
    if (this.signIn !== 'unknown') this.signInChanged?.();
  }

  private answerPermission(params: RequestPermissionRequest): RequestPermissionResponse | Promise<RequestPermissionResponse> {
    const known = this.calls.get(params.toolCall.toolCallId);
    const call = { ...params.toolCall, kind: params.toolCall.kind ?? known?.kind, locations: params.toolCall.locations ?? known?.locations, content: params.toolCall.content ?? known?.content, rawInput: params.toolCall.rawInput ?? known?.rawInput };
    // what the request tells of the call (its diff, its command) is kept for its end
    if (known) Object.assign(known, Object.fromEntries(Object.entries({ kind: call.kind, locations: call.locations, content: call.content, rawInput: call.rawInput }).filter(([, value]) => value !== undefined && value !== null)));
    if (this.options.onPermission) {
      this.flushMessage();
      if (!known) this.toolCall({ ...call, status: 'pending' });
      return this.options.onPermission(params, call);
    }
    const allowed = this.options.allow(call);
    const wanted = allowed ? ['allow_once'] : ['reject_once', 'reject_always'];
    const option = wanted.map((kind) => params.options.find((each) => each.kind === kind)).find(Boolean);
    if (!allowed) this.denied++;
    return option ? { outcome: { outcome: 'selected', optionId: option.optionId } } : { outcome: { outcome: 'cancelled' } };
  }

  private update(update: SessionUpdate) {
    if (update.sessionUpdate === 'agent_message_chunk') {
      if (update.content.type !== 'text') return;
      const id = update.messageId ?? null;
      if (id !== this.message.id) this.flushMessage();
      this.message = { id, text: this.message.text + update.content.text };
      this.options.onPartial?.(this.message.text);
      return;
    }
    if (update.sessionUpdate === 'usage_update' && update.cost) this.cost = update.cost;
    if (update.sessionUpdate === 'agent_thought_chunk' || update.sessionUpdate === 'plan') this.flushMessage();
    if (update.sessionUpdate === 'tool_call' || update.sessionUpdate === 'tool_call_update') {
      this.flushMessage();
      this.toolCall(update);
      return;
    }
    this.options.onUpdate?.(update);
  }

  /** What the agent said of a call so far (its kind, input, diffs), by its id. */
  callOf(id: string): Readonly<Call> | undefined { return this.calls.get(id); }

  private flushMessage() {
    const text = this.message.text.trim();
    this.message = { id: null, text: '' };
    if (!text) return;
    this.report = text;
    this.options.onActivity({ t: 'say', text });
  }

  private toolCall(update: ToolCallUpdate) {
    const id = update.toolCallId;
    if (this.ended.has(id)) {
      this.options.onCall?.(id, { kind: update.kind, title: update.title, rawInput: update.rawInput, locations: update.locations, content: update.content, done: true });
      return;
    }
    let call = this.calls.get(id);
    if (!call) {
      call = { kind: update.kind, title: update.title, name: update.name, rawInput: update.rawInput, rawOutput: update.rawOutput, locations: update.locations, content: update.content, done: false };
      this.calls.set(id, call);
    } else {
      Object.assign(call, Object.fromEntries(Object.entries({ kind: update.kind, title: update.title, rawInput: update.rawInput, rawOutput: update.rawOutput, locations: update.locations, content: update.content }).filter(([, value]) => value !== undefined && value !== null)));
    }
    const printed = terminalDelta(update);
    if (printed && (call.terminal?.length ?? 0) < TERMINAL_KEPT) call.terminal = ((call.terminal ?? '') + printed).slice(0, TERMINAL_KEPT);
    this.options.onCall?.(id, call);
    if (callKnown(call)) this.announce(id);
    if (!call.done && (update.status === 'completed' || update.status === 'failed')) this.finishCall(id, call, update.status === 'completed');
  }

  /** Tell the thread of a call now, with what is known of it (before the user is asked about it). */
  announce(id: string) {
    const call = this.calls.get(id);
    if (!call || call.announced) return;
    call.announced = true;
    this.options.onActivity({ t: 'act', id, tool: this.toolName(call), detail: this.detail(call) });
  }

  private finishCall(id: string, call: Call, ok: boolean) {
    this.announce(id);
    call.done = true;
    if (ok && call.kind && WRITES.includes(call.kind)) {
      for (const file of callPaths(call)) if (insideFolder(this.options.cwd, file)) this.files.add(path.relative(this.options.cwd, path.resolve(this.options.cwd, file)));
    }
    const text = outputOf(call);
    const output = toolOutput('Bash', text, {});
    const pictures = ok ? this.options.picturesOf?.(call, text) ?? [] : [];
    this.options.onActivity({ t: 'act_done', id, ok, ...(output ? { output } : {}), ...(pictures.length ? { pictures } : {}) });
    this.calls.delete(id);
    this.ended.add(id);
    if (this.ended.size > ENDED_KEPT) this.ended.delete(this.ended.values().next().value as string);
  }

  /**
   * Claude's name for the call's tool: an MCP tool's of a server the session was given, else by its kind, else what the
   * agent calls it; an MCP tool of a server Open Space did not give (codex's own) by its title, never as a command.
   */
  toolName(call: Pick<Call, 'kind' | 'title' | 'name' | 'rawInput'>): string {
    const named = mcpToolName(call, this.servers);
    if (named) return named;
    if (isMcpCall(call.rawInput)) return call.title || call.name || 'Tool';
    return (call.kind && TOOLS[call.kind]) || call.name || call.title || 'Tool';
  }

  private detail(call: Call): string {
    const command = commandOf(call.rawInput);
    if (call.kind === 'execute' && command) return unwrapShell(command);
    const paths = callPaths(call).map((file) => (insideFolder(this.options.cwd, file) ? path.relative(this.options.cwd, path.resolve(this.options.cwd, file)) : file));
    return paths.length ? paths.join(', ') : call.title ?? '';
  }
}
