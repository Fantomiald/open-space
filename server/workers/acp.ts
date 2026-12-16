import { spawn } from 'node:child_process';
import path from 'node:path';
import { Readable, Writable } from 'node:stream';
import {
  client, type ClientConnection, type Cost, type InitializeRequest, type InitializeResponse, ndJsonStream, PROTOCOL_VERSION, RequestError, type RequestPermissionRequest, type RequestPermissionResponse,
  type SessionConfigOption, type NewSessionResponse, type SessionUpdate, type StopReason, type Stream, type ToolCallUpdate, type ToolKind,
} from '@agentclientprotocol/sdk';
import { toolOutput } from '../actions.ts';
import { asArray, asJson, asString } from '../json.ts';
import { signalTree } from '../process-tree.ts';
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
}

interface Call { kind?: ToolKind | null; title?: string | null; name?: string | null; rawInput?: unknown; locations?: ToolCallUpdate['locations']; content?: ToolCallUpdate['content']; done: boolean }

export function spawnTransport(file: string, args: string[], cwd: string, env: NodeJS.ProcessEnv): AcpTransport {
  const child = spawn(file, args, { cwd, env, detached: process.platform !== 'win32', stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true });
  let stderr = '';
  let closed = false;
  child.stderr.on('data', (chunk: Buffer) => { stderr = (stderr + chunk.toString('utf8')).slice(-STDERR_TAIL); });
  child.stdin.on('error', () => {});
  const exited = new Promise<string>((resolve) => {
    child.on('error', (error) => resolve(error.message));
    child.on('close', (code, signal) => {
      closed = true;
      resolve(stderr.trim() || `code ${code ?? signal}`);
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

const TOOLS: Partial<Record<ToolKind, string>> = { execute: 'Bash', read: 'Read', edit: 'Edit', delete: 'Edit', move: 'Edit', search: 'Grep', fetch: 'WebFetch' };
export const WRITES: readonly ToolKind[] = ['edit', 'delete', 'move'];

const SHELL = /^\/bin\/(?:zsh|bash|sh) -lc (['"])([\s\S]*)\1$/;

export function unwrapShell(command: string): string {
  const match = SHELL.exec(command);
  if (!match) return command;
  return match[1] === '"' ? match[2].replace(/\\(["\\$`])/g, '$1') : match[2];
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

function outputOf(call: Call): string {
  return (call.content ?? []).flatMap((each) => (each.type === 'content' && each.content.type === 'text' ? [each.content.text] : [])).join('\n');
}

export class AcpAgent {
  readonly files = new Set<string>();
  denied = 0;
  cost: Cost | null = null;
  report = '';
  private readonly transport: AcpTransport;
  private readonly options: AcpAgentOptions;
  private readonly connection: ClientConnection;
  private readonly calls = new Map<string, Call>();
  private sessionId: string | null = null;
  private message: { id: string | null; text: string } = { id: null, text: '' };
  private signIn: SignIn | 'unknown' = 'unknown';
  private signInChanged: (() => void) | null = null;

  constructor(transport: AcpTransport, options: AcpAgentOptions) {
    this.transport = transport;
    this.options = options;
    this.connection = client({ name: options.client.name })
      .onRequest('session/request_permission', ({ params }) => this.answerPermission(params))
      .onNotification('session/update', ({ params }) => { if (params.sessionId === this.sessionId) this.update(params.update); })
      .onNotification('auth/status_update', ({ params }) => this.authState(params.state))
      .connect(transport.stream);
  }

  async start(): Promise<{ authMethods: number; status: boolean }> {
    const init = await this.request(() => this.connection.agent.request<InitializeResponse, InitializeRequest>('initialize', {
      protocolVersion: PROTOCOL_VERSION,
      clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false },
      clientInfo: this.options.client,
    }));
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

  async open(): Promise<NewSessionResponse> {
    const { status } = await this.start();
    if (status) {
      const answer = await this.request(() => this.connection.agent.request('auth/status', {}));
      if (answer.state === 'unauthenticated') throw new AcpSignedOut();
    }
    try {
      const session = await this.request(() => this.connection.agent.request('session/new', { cwd: this.options.cwd, mcpServers: [] }));
      this.sessionId = session.sessionId;
      return session;
    } catch (error) {
      if (error instanceof RequestError && error.code === AUTH_REQUIRED) throw new AcpSignedOut();
      throw error;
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

  async setModel(session: NewSessionResponse, model: string): Promise<boolean> {
    const option = findOption(session.configOptions ?? [], 'model');
    if (!option) return false;
    const values = optionValues(option);
    if (values.length && !values.includes(model)) return false;
    await this.request(() => this.connection.agent.request('session/set_config_option', { sessionId: session.sessionId, configId: option.id, value: model }));
    return true;
  }

  async prompt(text: string): Promise<StopReason> {
    const sessionId = this.sessionId;
    if (!sessionId) throw new Error('no session');
    const { stopReason } = await this.request(() => this.connection.agent.request('session/prompt', { sessionId, prompt: [{ type: 'text', text }] }));
    this.flushMessage();
    for (const [id, call] of this.calls) if (!call.done) this.finishCall(id, call, false);
    return stopReason;
  }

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

  private answerPermission(params: RequestPermissionRequest): RequestPermissionResponse {
    const known = this.calls.get(params.toolCall.toolCallId);
    const call = { ...params.toolCall, kind: params.toolCall.kind ?? known?.kind, locations: params.toolCall.locations ?? known?.locations, content: params.toolCall.content ?? known?.content };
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
      return;
    }
    if (update.sessionUpdate === 'agent_thought_chunk' || update.sessionUpdate === 'usage_update' || update.sessionUpdate === 'session_info_update') {
      if (update.sessionUpdate === 'usage_update' && update.cost) this.cost = update.cost;
      return;
    }
    this.flushMessage();
    if (update.sessionUpdate === 'tool_call' || update.sessionUpdate === 'tool_call_update') this.toolCall(update);
  }

  private flushMessage() {
    const text = this.message.text.trim();
    this.message = { id: null, text: '' };
    if (!text) return;
    this.report = text;
    this.options.onActivity({ t: 'say', text });
  }

  private toolCall(update: ToolCallUpdate) {
    const id = update.toolCallId;
    let call = this.calls.get(id);
    if (!call) {
      call = { kind: update.kind, title: update.title, name: update.name, rawInput: update.rawInput, locations: update.locations, content: update.content, done: false };
      this.calls.set(id, call);
      this.options.onActivity({ t: 'act', id, tool: (call.kind && TOOLS[call.kind]) || call.name || call.title || 'Tool', detail: this.detail(call) });
    } else {
      Object.assign(call, Object.fromEntries(Object.entries({ kind: update.kind, title: update.title, rawInput: update.rawInput, locations: update.locations, content: update.content }).filter(([, value]) => value !== undefined && value !== null)));
    }
    if (!call.done && (update.status === 'completed' || update.status === 'failed')) this.finishCall(id, call, update.status === 'completed');
  }

  private finishCall(id: string, call: Call, ok: boolean) {
    call.done = true;
    if (ok && call.kind && WRITES.includes(call.kind)) {
      for (const file of callPaths(call)) if (insideFolder(this.options.cwd, file)) this.files.add(path.relative(this.options.cwd, path.resolve(this.options.cwd, file)));
    }
    const output = toolOutput('Bash', outputOf(call), {});
    this.options.onActivity({ t: 'act_done', id, ok, ...(output ? { output } : {}) });
  }

  private detail(call: Call): string {
    const command = commandOf(call.rawInput);
    if (call.kind === 'execute' && command) return unwrapShell(command);
    const paths = callPaths(call).map((file) => (insideFolder(this.options.cwd, file) ? path.relative(this.options.cwd, path.resolve(this.options.cwd, file)) : file));
    return paths.length ? paths.join(', ') : call.title ?? '';
  }
}
