import { createHmac } from 'node:crypto';
import type { ComputerSupport } from '../shared/computer.ts';
import type { ComputerCommand, SessionInfo } from '../shared/protocol.ts';
import type { ComputerDriver, ComputerOutcome, ComputerRequest, Computers, Control, Picture } from './computer.ts';
import { DriverError } from './computer-driver.ts';
import { st } from './i18n/index.ts';
import { asJson, asString, isJson, type Json } from './json.ts';
import type { McpReply } from './mcp.ts';

export const COMPUTER_SERVER = 'computer';
/** The rule that lets the server's tools run without a permission of Claude Code: Atrium checks each action itself. */
export const COMPUTER_TOOLS = `mcp__${COMPUTER_SERVER}`;
const PROTOCOL_VERSIONS = ['2025-06-18', '2025-03-26', '2024-11-05'];
/** macOS 15, the oldest the driver runs on */
const OLDEST_DARWIN = 24;
const MAX_SCROLL = 50;

/** The key to a session's address, in its --mcp-config. */
export const computerKey = (secret: string, sessionId: string) => createHmac('sha256', secret).update(`computer:${sessionId}`).digest('base64url');
export const computerMcpConfig = (url: string) => JSON.stringify({ mcpServers: { [COMPUTER_SERVER]: { type: 'http', url } } });

function serversOf(config: string | undefined): Json {
  try { return config ? asJson(asJson(JSON.parse(config)).mcpServers) : {}; } catch { return {}; }
}

export const hasComputerServer = (config: string | undefined): boolean => COMPUTER_SERVER in serversOf(config);

/** The --mcp-config of a launch with the computer server (`computer`, its own config) added to the others. */
export const withComputerServer = (config: string | undefined, computer: string): string =>
  JSON.stringify({ mcpServers: { ...serversOf(config), ...serversOf(computer) } });

// ── the tools ──

const number = { type: 'number' };
const string = { type: 'string' };
const tool = (name: string, description: string, properties: Json, required: string[] = []) => ({
  name, description,
  inputSchema: { type: 'object', properties, required },
  annotations: name === 'look' ? { readOnlyHint: true, destructiveHint: false } : { readOnlyHint: false, destructiveHint: true },
});

const ELEMENT = { type: 'integer', description: 'Its number in the last list' };
const TOOLS = [
  tool('open_app', 'Opens an app of the Mac in the background, or goes to it when it is open already. The other tools then act in it.', { app: { ...string, description: 'Its name, as in the Applications folder' } }, ['app']),
  tool('look', 'A picture of the app’s window, and the list of its elements.', {}),
  tool('click', 'Clicks an element of the last list, or else a point of the last picture. Prefer the element.', {
    element: ELEMENT, x: { ...number, description: 'In pixels of the last picture' }, y: { ...number, description: 'In pixels of the last picture' },
    button: { type: 'string', enum: ['left', 'right', 'middle'] }, double: { type: 'boolean' },
  }),
  tool('set_value', 'Gives an element of the last list its value: the option of a menu, a slider, a field.', { element: ELEMENT, value: string }, ['element', 'value']),
  tool('type', 'Types a text where the focus is: click the field first.', { text: string }, ['text']),
  tool('press', 'Presses one key or chord.', { keys: { ...string, description: 'One at a time, as "return", "escape" or "cmd+s"' } }, ['keys']),
  tool('scroll', 'Scrolls the app’s window, or what is at a point of the last picture.', {
    direction: { type: 'string', enum: ['up', 'down', 'left', 'right'] }, amount: { ...number, description: `1 to ${MAX_SCROLL}, 3 by default` }, x: number, y: number,
  }, ['direction']),
];

const isNumber = (value: unknown): value is number => Number.isFinite(value);
const isText = (value: unknown): value is string => typeof value === 'string';
const optional = <T>(value: unknown, fits: (value: unknown) => value is T): boolean => value === undefined || fits(value);
const isBoolean = (value: unknown): value is boolean => typeof value === 'boolean';
const isButton = (value: unknown): value is 'left' | 'right' | 'middle' => value === 'left' || value === 'right' || value === 'middle';
const isDirection = (value: unknown): value is 'up' | 'down' | 'left' | 'right' => value === 'up' || value === 'down' || value === 'left' || value === 'right';
const isAmount = (value: unknown): value is number => isNumber(value) && value >= 1 && value <= MAX_SCROLL;

const isElement = (value: unknown): value is number => Number.isInteger(value) && (value as number) >= 0;

function clickRequest({ element, x, y, button, double }: Json): ComputerRequest | null {
  if (!optional(button, isButton) || !optional(double, isBoolean)) return null;
  const at = isElement(element) ? { element } : isNumber(x) && isNumber(y) ? { x, y } : null;
  return at && { kind: 'click', at, ...(isButton(button) ? { button } : {}), ...(isBoolean(double) ? { double } : {}) };
}

function scrollRequest({ direction, amount, x, y }: Json): ComputerRequest | null {
  if (!isDirection(direction) || !optional(amount, isAmount)) return null;
  const scroll = { kind: 'scroll' as const, direction, ...(isAmount(amount) ? { amount } : {}) };
  if (x === undefined && y === undefined) return scroll;
  return isNumber(x) && isNumber(y) ? { ...scroll, x, y } : null;
}

/** Each tool's arguments as what Computers is asked: null when they are wrong. */
const REQUESTS: Record<string, (args: Json) => ComputerRequest | null> = {
  open_app: ({ app }) => (isText(app) && app.trim() ? { kind: 'open', app } : null),
  look: () => ({ kind: 'look' }),
  click: clickRequest,
  set_value: ({ element, value }) => (isElement(element) && isText(value) ? { kind: 'set', element, text: value } : null),
  type: ({ text }) => (isText(text) ? { kind: 'type', text } : null),
  press: ({ keys }) => (isText(keys) && keys ? { kind: 'press', keys: [keys] } : null),
  scroll: scrollRequest,
};

// ── the answers ──

type Content = { type: 'text'; text: string } | { type: 'image'; data: string; mimeType: string };
interface ToolResult { content: Content[]; isError?: true }

const said = (...lines: (string | undefined)[]): Content => ({ type: 'text', text: lines.filter(Boolean).join('\n') });
const failure = (...lines: (string | undefined)[]): ToolResult => ({ content: [said(...lines)], isError: true });
const imageOf = ({ data, type }: Picture): Content => ({ type: 'image', data: data.toString('base64'), mimeType: type });

const LABEL_LENGTH = 80;
const cut = (text: string) => {
  const line = text.replace(/\s+/g, ' ').trim();
  return line.length > LABEL_LENGTH ? `${line.slice(0, LABEL_LENGTH)}…` : line;
};
const rowOf = ({ element, role, label, value }: Control) => `[${element}] ${role} ${JSON.stringify(cut(label))}${value ? ` = ${JSON.stringify(cut(value))}` : ''}`;

function done(name: string, outcome: Extract<ComputerOutcome, { done: 'ok' }>): ToolResult {
  const { app, confirmed, picture, controls, hidden, unread } = outcome;
  const none = unread ? st.computer.unread : st.computer.noPicture;
  const seen = picture ? st.computer.picture(picture.size.width, picture.size.height) : none;
  const text = said(st.computer.done(name, app?.name ?? ''), confirmed ? undefined : st.computer.unconfirmed, hidden ? st.computer.hidden : seen, st.computer.data, controls.length ? `${st.computer.elements}\n${controls.map(rowOf).join('\n')}` : undefined);
  return { content: picture ? [text, imageOf(picture)] : [text] };
}

type Unfinished = Extract<ComputerOutcome, { done: 'waiting' | 'refused' | 'blocked' | 'failed' }>;

function waitingFor(outcome: Extract<ComputerOutcome, { done: 'waiting' }>): string {
  return outcome.for === 'card' ? st.computer.waiting.card(outcome.app?.name ?? '') : st.computer.waiting[outcome.for];
}

function reasonOf(outcome: Unfinished): string {
  if (outcome.done === 'waiting') return waitingFor(outcome);
  if (outcome.done === 'refused') return st.computer.refused(outcome.app.name);
  if (outcome.done === 'blocked') return st.computer.blocked[outcome.why];
  const { why } = outcome;
  return why === 'turnEnded' || why === 'idle' || why === 'noReading' ? st.computer.failed[why] : st.computer.failed.other(why);
}

function resultOf(name: string, outcome: ComputerOutcome): ToolResult {
  switch (outcome.done) {
    case 'ok': return done(name, outcome);
    case 'unknownApp': return failure(st.computer.unknownApp(outcome.close));
    case 'missing': return failure(st.computer.missing(outcome.missing));
    case 'off': return failure(st.computer.off);
    case 'stopped': return failure(st.computer.stopped);
    default: {
      const lines = [reasonOf(outcome), outcome.typed ? st.computer.typed(outcome.typed) : undefined];
      // still waiting is not a failure: the same call goes on
      return outcome.done === 'waiting' ? { content: [said(...lines)] } : failure(...lines);
    }
  }
}

// ── JSON-RPC (as server/mcp.ts) ──

export interface ComputerCaller {
  act: (request: ComputerRequest) => Promise<ComputerOutcome>;
  /** the session's mode, asked at each call */
  planMode: () => boolean;
}

async function callTool(caller: ComputerCaller, name: string, args: Json): Promise<ToolResult> {
  if (!Object.hasOwn(REQUESTS, name)) return failure(st.computer.unknownTool(name));
  if (name !== 'look' && caller.planMode()) return failure(st.computer.blocked.planMode);
  const request = REQUESTS[name](args);
  if (!request) return failure(st.computer.badArguments(name));
  return resultOf(name, await caller.act(request));
}

const error = (id: unknown, code: number, message: string) => ({ jsonrpc: '2.0', id: id ?? null, error: { code, message } });

async function resultFor(caller: ComputerCaller, method: string, params: Json, version: string): Promise<unknown> {
  switch (method) {
    case 'initialize': {
      const asked = asString(params.protocolVersion);
      return {
        protocolVersion: PROTOCOL_VERSIONS.includes(asked) ? asked : PROTOCOL_VERSIONS[0],
        capabilities: { tools: {} }, serverInfo: { name: COMPUTER_SERVER, version }, instructions: `${st.computer.instructions} ${st.computer.data}`,
      };
    }
    case 'ping': return {};
    case 'tools/list': return { tools: TOOLS };
    case 'tools/call': return callTool(caller, asString(params.name), asJson(params.arguments));
    default: return undefined;
  }
}

/** A POST to a session's address: the JSON-RPC answer, or null when there is nothing to answer (202). */
export async function handleComputer(caller: ComputerCaller, body: string, version: string): Promise<McpReply> {
  let message: unknown;
  try { message = JSON.parse(body); } catch { return { status: 400, json: error(null, -32700, 'Parse error') }; }
  // no batches: the protocol's latest version has none
  if (!isJson(message) || message.jsonrpc !== '2.0' || typeof message.method !== 'string') return { status: 200, json: error(isJson(message) ? message.id : null, -32600, 'Invalid request') };
  if (message.id === undefined) return { status: 202, json: null };
  const result = await resultFor(caller, message.method, asJson(message.params), version);
  if (result === undefined) return { status: 200, json: error(message.id, -32601, `Method not found: ${message.method}`) };
  return { status: 200, json: { jsonrpc: '2.0', id: message.id, result } };
}

// ── around Computers (server/index.ts) ──

/**
 * Only a session the user opened, on Claude, in a trusted folder: never one of a trigger, a pipeline or another agent.
 * The page shows the switch by the same rule (src/state/computer.ts).
 */
export const mayUseComputer = (info: SessionInfo): boolean =>
  !info.trigger && !info.team && !info.spawned && !info.spawnedBy && !info.fromRun && !info.untrusted && !info.provider;

export function computerSupport(platform: NodeJS.Platform, release: string): ComputerSupport {
  if (platform !== 'darwin') return 'notMac';
  return Number.parseInt(release, 10) >= OLDEST_DARWIN ? 'yes' : 'oldMac';
}

const TERMINALS: Record<string, string> = { Apple_Terminal: 'Terminal', 'iTerm.app': 'iTerm' };

/** The program macOS gives the permissions to: the app, or the terminal the server was started from. */
export function computerHost(inApp: boolean, env: NodeJS.ProcessEnv): string {
  if (inApp) return 'Atrium';
  const terminal = env.TERM_PROGRAM;
  return terminal ? TERMINALS[terminal] ?? terminal : st.computer.terminal;
}

/**
 * The driver, its failures to install, start or ask said in the user's language, for the page. What it answered itself
 * ('refused') stays in its words.
 */
export function translatedDriver(driver: ComputerDriver, log: (message: string, error: unknown) => void): ComputerDriver {
  const said = <A extends unknown[], R>(call: (...args: A) => Promise<R>) => async (...args: A): Promise<R> => {
    try {
      return await call(...args);
    } catch (error) {
      if (!(error instanceof DriverError) || error.reason === 'refused') throw error;
      log('computer use driver', error);
      throw new DriverError(error.reason, st.computer.driver[error.reason]);
    }
  };
  return { installed: driver.installed, install: said(driver.install), start: said(driver.start), ask: said(driver.ask), openPane: said(driver.openPane) };
}

/** The Mac apps follow their session: off when it rests or closes, or once it may not have them any more. */
export function followSessions(computers: Pick<Computers, 'rest' | 'turnOff'>) {
  const asleep = new Set<string>();
  return (info: SessionInfo): void => {
    const gone = info.resting === true || info.state === 'closed';
    if (gone && !asleep.has(info.id)) computers.rest(info.id);
    if (gone) asleep.add(info.id);
    else asleep.delete(info.id);
    if (!mayUseComputer(info)) computers.turnOff(info.id);
  };
}

/** What the page asks for a session (server/device-scope.ts keeps it to the computer's own browsers). */
export async function computerCommand(computers: Computers, follow: ReturnType<typeof followSessions>, support: ComputerSupport, session: SessionInfo, action: ComputerCommand): Promise<void> {
  if (action === 'off') { computers.turnOff(session.id); return; }
  if (support !== 'yes') throw new Error(st.computer.unsupported);
  if (!mayUseComputer(session)) throw new Error(st.computer.notHere);
  switch (action) {
    case 'on':
      // a session already closed or at rest is not taken for one that closes now
      follow(session);
      return computers.turnOn(session.id);
    case 'install': return computers.install();
    case 'check': return computers.check();
    case 'askScreen': return computers.ask('screen');
    case 'askAccessibility': return computers.ask('accessibility');
    case 'openScreen': return computers.openPane('screen');
    case 'openAccessibility': return computers.openPane('accessibility');
  }
}
