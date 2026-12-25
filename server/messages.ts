// Runtime validation of what a WebSocket client sends. Nothing from the network is trusted: unknown or
// malformed messages are dropped (null), strings are bounded.
import { isAccountColor } from '../shared/account-colors.ts';
import { apiKeyFor, MAX_KEY, parseAccountApi } from '../shared/api-accounts.ts';
import { MACHINE_ID } from '../shared/machines.ts';
import { MESSENGER_ID, parseMessengerInput } from '../shared/messengers.ts';
import { RUN_ID } from '../shared/automata.ts';
import { isOwnServer, MAX_HOOK_BODY, parseTriggerInput, TRIGGER_ID } from '../shared/triggers.ts';
import { MAX_TEAM_TASK, MEMBER_ID, parseTeamInput, TEAM_ID } from '../shared/teams.ts';
import { AGENT_ID, parseAgent } from '../shared/agents.ts';
import { choiceChanges, storedChoices } from '../shared/agent-options.ts';
import { ACCOUNT_ID, ACCOUNTS_BROWSERS, BRANCH_ACTIONS, EFFORTS, isPermissionMode, MAX_SESSION_FILE, MAX_TEXT, type BranchAction, type CleanedBranch, type ClientMessage, type ComputerCommand, type Effort, type FileAction, type ImageUpload, type InspectView, type McpAction, type PermissionDecision, type ServerMessage, type SessionOptions, type TypedText } from '../shared/protocol.ts';
import { gitRoot, parseGitAction, parseGitRange, parsePrAction } from './git-messages.ts';
import { IMAGE_EXTENSIONS } from './attachments.ts';
import { MAX_FILES, UPLOAD_ID } from './uploads.ts';
import { MAX_NOTE, NOTE_NAME } from '../shared/journal.ts';
import { isEntryName } from './files.ts';
import { isPasteScope, isSecretName, MAX_SECRET_LENGTH, MAX_SECRETS, type SecretEntry } from '../shared/secrets.ts';
import { MAX_TAG, storedTags } from '../shared/tags.ts';
import { GH_ACCOUNT, isModCallName, isModId, isModStoreName, isShippedLogo, MAX_MOD_CALL, MAX_MOD_DESCRIPTION, MAX_MOD_ENV, MAX_MOD_NAME, MAX_MOD_REQUEST, MAX_MOD_STORE, MOD_ICONS, MOD_REFRESH, type ModSettings } from '../shared/mods.ts';
import { isLogoPicture } from '../shared/tool-logos.ts';
import type { BrowserAction, BrowserInput, MouseButton } from '../shared/browser.ts';
import { APP_UPLOAD, BUNDLE_ID, type SimulatorAppAction } from '../shared/simulator-app.ts';
import { ALL_PERMISSIONS, ANSWERS, isRoute, MAX_MEDIA, openableUrl, placeOf, pushPayload, type SimulatorSettingsAction, TEXT_SIZES } from '../shared/simulator-settings.ts';
import { MAX_SIMULATOR_TEXT, SIMULATOR_BUTTONS, SIMULATOR_FOLDS, SIMULATOR_KEYS, SIMULATOR_UDID, type SimulatorAction, type SimulatorInput } from '../shared/simulator.ts';
import type { ComputerAnswer } from '../shared/computer.ts';
import { MAX_TERMINAL_INPUT, OPEN_TARGETS, type OpenTarget } from '../shared/terminal.ts';
import { cleanLabel, isConnectionId, isServerName, serverUrl, TOOLS } from '../shared/tools.ts';
import { DEFAULT_PREFERENCES, parsePreferences } from './settings.ts';
import { CONVERSATION_ID } from './conversations.ts';
import { asArray, asJson, asNumber, isJson } from './json.ts';
import { DEVICE_KINDS, DEVICE_VIAS, deviceName, type DeviceKind, type DeviceVia } from '../shared/devices.ts';
import { ID as DEVICE_ID, SECRET as DEVICE_SECRET } from './devices.ts';
import { parseActivityToken, parseApnsRegistration } from './apns.ts';
import { browserSubscription, parsePushSubscription } from './push.ts';
import { isLimitChoice } from './limit-question.ts';
import { isWorkerCli } from '../shared/protocol.ts';

export const MAX_NAME = 40;
/** A machine's link as printed: an address and the offer after it. */
const MAX_LINK = 500;
/** The search over every session's threads takes a few words. */
const MAX_QUERY = 200;
/** Pictures per message, and the size of one in base64 (Claude takes 5 MB a picture; the page shrinks them first). */
export const MAX_IMAGES = 8;
const MAX_IMAGE_BASE64 = Math.floor(5 * 1024 * 1024 * 4 / 3);
// "provider/model" and "model:tag" are what some agents list
const MODEL_PATTERN = /^[A-Za-z0-9][A-Za-z0-9._:/[\]-]{0,99}$/;

const boundedString = (value: unknown, max: number): string | null => (typeof value === 'string' && value.length <= max ? value : null);
const INSPECT_VIEWS: ReadonlySet<InspectView> = new Set(['mcp', 'context', 'usage']);
const MCP_ACTIONS: ReadonlySet<McpAction> = new Set(['reconnect', 'enable', 'disable', 'authenticate']);
/** A session, or a device beside its own (shared/simulator.ts simulatorId). */
const simulatorAt = (value: unknown): string | null => (typeof value === 'string' && /^[\w-]{1,100}(?:\.[12])?$/.test(value) ? value : null);
const COMPUTER_COMMANDS: ReadonlySet<ComputerCommand> = new Set(['on', 'off', 'install', 'check', 'askScreen', 'askAccessibility', 'openScreen', 'openAccessibility']);
const COMPUTER_ANSWERS: ReadonlySet<ComputerAnswer> = new Set(['allow', 'always', 'refuse']);
const identifier = (value: unknown): string | null => (typeof value === 'string' && /^[\w-]{1,100}$/.test(value) ? value : null);
/** An MCP server of the user's own: never Open Space's nor a browser's, which nothing here replaces or removes. */
const userServer = (value: unknown): value is string => isServerName(value) && !isOwnServer(value);
const MAX_NOTE_QUERY = 200;
/** What follows an "@" in the message field: a path from the session's folder, as long as the explorer takes one. */
const MAX_PATH_QUERY = 1024;
const noteName = (value: unknown): string | null => (typeof value === 'string' && NOTE_NAME.test(value) ? value : null);

/** A path from a session's folder, as the explorer sends it ("/" between names, '' for the folder itself): no ".." nor absolute path. */
export function relativePath(value: unknown): string | null {
  if (typeof value !== 'string' || value.length > 1024 || value.includes('\0') || value.includes('\\') || value.startsWith('/')) return null;
  return value.split('/').every((name) => name !== '..' && name !== '.') ? value.replace(/\/+$/, '') : null;
}

function parseFileAction(raw: unknown): FileAction | null {
  if (!isJson(raw)) return null;
  const name = typeof raw.name === 'string' && isEntryName(raw.name) ? raw.name : null;
  switch (raw.kind) {
    case 'newFile':
    case 'newFolder': {
      const folder = relativePath(raw.folder);
      return folder !== null && name ? { kind: raw.kind, folder, name } : null;
    }
    case 'rename': {
      const at = relativePath(raw.path);
      return at && name ? { kind: 'rename', path: at, name } : null;
    }
    case 'delete': {
      const at = relativePath(raw.path);
      return at ? { kind: 'delete', path: at } : null;
    }
    default: return null;
  }
}

/** The upload ids of the files sent with a message (see uploads.ts): undefined when none, null when malformed. */
function parseFiles(raw: unknown): string[] | undefined | null {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw) || raw.length > MAX_FILES || !raw.every((id) => typeof id === 'string' && UPLOAD_ID.test(id))) return null;
  return raw.length ? raw as string[] : undefined;
}

/** Undefined when there are none; null when something is wrong with them (the whole message is then dropped). */
function parseImages(raw: unknown): ImageUpload[] | undefined | null {
  if (raw === undefined) return undefined;
  if (!Array.isArray(raw) || raw.length > MAX_IMAGES) return null;
  const images: ImageUpload[] = [];
  for (const item of raw) {
    const image = asJson(item);
    const mediaType = image.mediaType;
    if (typeof mediaType !== 'string' || !Object.hasOwn(IMAGE_EXTENSIONS, mediaType)) return null;
    if (typeof image.data !== 'string' || !image.data || image.data.length > MAX_IMAGE_BASE64 || !/^[A-Za-z0-9+/]+={0,2}$/.test(image.data)) return null;
    images.push({ mediaType: mediaType as ImageUpload['mediaType'], data: image.data });
  }
  return images.length ? images : undefined;
}

/** What the user typed in a message to a session, as its field takes it back. */
export function typedIn(message: ClientMessage): TypedText | null {
  if (message.t === 'send') return message.text ? { sessionId: message.sessionId, text: message.text } : null;
  if (message.t === 'aside') return { sessionId: message.sessionId, text: `/btw ${message.question}` };
  return message.t === 'shell' ? { sessionId: message.sessionId, text: `!${message.command}` } : null;
}

/** What is told when `message` is refused: a request for a session is named, so that the page stops waiting for that one. */
export function refusal(message: ClientMessage, text: string): Extract<ServerMessage, { t: 'toast' }> {
  const ref = message.t === 'create' ? message.options.ref : undefined;
  return { t: 'toast', kind: 'error', text, ...(ref ? { ref } : {}) };
}

function parseOptions(raw: unknown): SessionOptions | null {
  const options = asJson(raw);
  const cwd = boundedString(options.cwd, 1000);
  if (!cwd) return null;
  const result: SessionOptions = { cwd };
  if (options.model !== undefined) {
    if (typeof options.model !== 'string' || (options.model !== '' && !MODEL_PATTERN.test(options.model))) return null;
    result.model = options.model;
  }
  if (options.providerModel !== undefined) {
    if (typeof options.providerModel !== 'string' || (options.providerModel !== '' && !MODEL_PATTERN.test(options.providerModel))) return null;
    result.providerModel = options.providerModel;
  }
  if (options.providerOptions !== undefined) {
    const choices = storedChoices(options.providerOptions);
    if (choices) result.providerOptions = choices;
  }
  if (options.effort !== undefined) {
    if (!(EFFORTS as readonly unknown[]).includes(options.effort)) return null;
    result.effort = options.effort as Effort;
  }
  if (options.ultracode !== undefined) {
    if (typeof options.ultracode !== 'boolean') return null;
    result.ultracode = options.ultracode;
  }
  if (options.fastMode !== undefined) {
    if (typeof options.fastMode !== 'boolean') return null;
    result.fastMode = options.fastMode;
  }
  if (options.permissionMode !== undefined) {
    if (!isPermissionMode(options.permissionMode)) return null;
    result.permissionMode = options.permissionMode;
  }
  if (options.ref !== undefined) {
    if (typeof options.ref !== 'string' || !/^[\w-]{1,64}$/.test(options.ref)) return null;
    result.ref = options.ref;
  }
  if (options.name !== undefined) {
    const name = boundedString(options.name, MAX_NAME);
    if (name === null) return null;
    result.name = name;
  }
  if (options.text !== undefined) {
    const text = boundedString(options.text, MAX_TEXT);
    if (text === null) return null;
    result.text = text;
  }
  if (options.trust !== undefined) {
    if (options.trust !== 'folder' && options.trust !== 'restricted') return null;
    result.trust = options.trust;
  }
  const images = parseImages(options.images);
  if (images === null) return null;
  if (images) result.images = images;
  const files = parseFiles(options.files);
  if (files === null) return null;
  if (files) result.files = files;
  if (options.resumeId !== undefined) {
    if (typeof options.resumeId !== 'string' || !CONVERSATION_ID.test(options.resumeId)) return null;
    result.resumeId = options.resumeId;
  }
  if (options.isolate !== undefined) {
    const base = isJson(options.isolate) ? options.isolate.base : null;
    if (base !== undefined && !isBranchName(base)) return null;
    result.isolate = base ? { base: base as string } : {};
  }
  if (options.provider !== undefined) {
    if (options.provider !== 'claude' && !isWorkerCli(options.provider)) return null;
    result.provider = options.provider;
  }
  if (options.account !== undefined) {
    if (typeof options.account !== 'string' || !ACCOUNT_ID.test(options.account)) return null;
    result.account = options.account;
  }
  if (options.agent !== undefined) {
    if (typeof options.agent !== 'string' || !AGENT_ID.test(options.agent)) return null;
    result.agent = options.agent;
  }
  if (options.background !== undefined) {
    if (options.background !== 'pipeline') return null;
    result.background = options.background;
  }
  return result;
}

/**
 * A local branch's name as git takes it (git check-ref-format: accents and other letters are fine): no control
 * character, space, ~ ^ : ? * [ or backslash, no "..", "@{" or "//", not starting with "-" or "/", not ending with
 * "/", "." or ".lock". Only ever compared with the server's own lists, and passed to git as one argument.
 */
const isBranchName = (value: unknown): value is string => typeof value === 'string' && value.length > 0 && value.length <= 200
  // biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are what this refuses
  && !/[\u0000-\u0020\u007f~^:?*[\\]/.test(value) && !value.startsWith('-') && !value.startsWith('/')
  && !value.includes('..') && !value.includes('@{') && !value.includes('//') && !value.endsWith('/') && !value.endsWith('.') && !value.endsWith('.lock');
/** A commit's name as git prints it (sha-1 or sha-256). */
const COMMIT = /^[0-9a-f]{40}([0-9a-f]{24})?$/;
const SWITCH_OFF_BRANCH: ReadonlySet<string> = new Set(['merge', 'keep', 'discard']);
/** How many branches the cleaning panel may remove at once. */
const MAX_CLEANED = 200;

const DECISIONS: readonly PermissionDecision[] = ['allow', 'deny', 'always'];
/** AskUserQuestion takes at most 4 questions */
const MAX_ANSWERS = 4;

/** question text -> answer, both bounded strings */
function parseAnswers(raw: unknown): Record<string, string> | null {
  if (!isJson(raw)) return null;
  const entries = Object.entries(raw);
  if (entries.length === 0 || entries.length > MAX_ANSWERS) return null;
  const answers: Record<string, string> = {};
  for (const [question, answer] of entries) {
    const text = boundedString(answer, MAX_TEXT);
    if (question.length > MAX_TEXT || text === null) return null;
    answers[question] = text;
  }
  return answers;
}

/** A message about a folder, with the machine it names; null when that is none: without the field the message would run here. */
function aboutFolder(raw: { machine?: unknown }, message: ClientMessage): ClientMessage | null {
  if (raw.machine === undefined) return message;
  return typeof raw.machine === 'string' && MACHINE_ID.test(raw.machine) ? { ...message, machine: raw.machine } as ClientMessage : null;
}

/** The user's bust is 20 x 21 pixels: a few kilobytes at most. */

const isSeq = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 1;

export function parseClientMessage(raw: unknown): ClientMessage | null {
  if (!isJson(raw) || typeof raw.t !== 'string') return null;
  const sessionId = identifier(raw.sessionId);
  switch (raw.t) {
    case 'create': {
      const options = parseOptions(raw.options);
      return options ? aboutFolder(raw, { t: 'create', options }) : null;
    }
    case 'send': {
      const text = boundedString(raw.text, MAX_TEXT);
      const images = parseImages(raw.images);
      const files = parseFiles(raw.files);
      if (!sessionId || text === null || images === null || files === null) return null;
      return { t: 'send', sessionId, text, ...(images ? { images } : {}), ...(files ? { files } : {}) };
    }
    case 'answer': {
      const requestId = identifier(raw.requestId);
      const decision = DECISIONS.find((candidate) => candidate === raw.decision);
      return sessionId && requestId && decision ? { t: 'answer', sessionId, requestId, decision } : null;
    }
    case 'reply': {
      const requestId = identifier(raw.requestId);
      const answers = parseAnswers(raw.answers);
      return sessionId && requestId && answers ? { t: 'reply', sessionId, requestId, answers } : null;
    }
    case 'secrets': {
      const requestId = raw.requestId === undefined ? undefined : identifier(raw.requestId);
      const entries = Array.isArray(raw.entries) && raw.entries.length <= MAX_SECRETS ? raw.entries.map(parseSecret) : null;
      const stored = raw.stored === undefined ? [] : Array.isArray(raw.stored) && raw.stored.length <= MAX_SECRETS && raw.stored.every((name) => typeof name === 'string' && isSecretName(name)) ? raw.stored as string[] : null;
      if (!sessionId || requestId === null || !entries || !stored || !(entries.length || stored.length) || entries.some((entry) => !entry)) return null;
      return { t: 'secrets', sessionId, ...(requestId ? { requestId } : {}), entries: entries as SecretEntry[], ...(stored.length ? { stored } : {}), ...(raw.always === true ? { always: true } : {}) };
    }
    case 'forgetSecrets': {
      if (!sessionId) return null;
      if (raw.names === undefined) return { t: 'forgetSecrets', sessionId };
      const names = Array.isArray(raw.names) && raw.names.length <= MAX_SECRETS && raw.names.every((name) => typeof name === 'string' && isSecretName(name)) ? raw.names as string[] : null;
      return names ? { t: 'forgetSecrets', sessionId, names } : null;
    }
    case 'interrupt': return sessionId ? { t: 'interrupt', sessionId } : null;
    case 'unqueue': {
      const queueId = identifier(raw.queueId);
      return sessionId && queueId ? { t: 'unqueue', sessionId, queueId } : null;
    }
    case 'sendNow': return sessionId ? { t: 'sendNow', sessionId } : null;
    case 'resumeNow': return sessionId ? { t: 'resumeNow', sessionId } : null;
    case 'limitAnswer': {
      const questionId = boundedString(raw.questionId, 100);
      if (!questionId || !isLimitChoice(raw.choice)) return null;
      if (raw.sessions === undefined) return { t: 'limitAnswer', questionId, choice: raw.choice };
      const sessions = asArray(raw.sessions).slice(0, 1000).flatMap((id) => identifier(id) ?? []);
      return sessions.length ? { t: 'limitAnswer', questionId, choice: raw.choice, sessions } : null;
    }
    case 'switchProvider': return sessionId && (raw.to === 'claude' || isWorkerCli(raw.to)) ? { t: 'switchProvider', sessionId, to: raw.to } : null;
    case 'aside': {
      const question = boundedString(raw.question, MAX_TEXT)?.trim();
      return sessionId && question ? { t: 'aside', sessionId, question, ...(raw.follow === true ? { follow: true } : {}) } : null;
    }
    case 'asideClose': return sessionId ? { t: 'asideClose', sessionId } : null;
    case 'presence': return typeof raw.active === 'boolean' ? { t: 'presence', active: raw.active, ...(raw.input === true ? { input: true as const } : {}), ...(raw.inBrowser === true ? { inBrowser: true as const } : {}) } : null;
    case 'pushSubscribe': {
      // an address of the push services we send to, and the phone's keys, checked field by field (server/push.ts)
      const subscription = parsePushSubscription(raw.subscription);
      return subscription ? { t: 'pushSubscribe', subscription: browserSubscription(subscription) } : null;
    }
    case 'pushUnsubscribe': return { t: 'pushUnsubscribe' };
    case 'apnsRegister': {
      const registration = parseApnsRegistration(raw);
      return registration ? { t: 'apnsRegister', ...registration } : null;
    }
    case 'apnsUnregister': return { t: 'apnsUnregister' };
    case 'apnsActivity': {
      if (raw.token === null) return { t: 'apnsActivity', token: null };
      const token = parseActivityToken(raw.token);
      return token ? { t: 'apnsActivity', token } : null;
    }
    case 'renameTag': {
      const from = typeof raw.from === 'string' ? raw.from.trim().slice(0, MAX_TAG) : '';
      const to = typeof raw.to === 'string' ? raw.to.trim().slice(0, MAX_TAG) : '';
      return from && to && from !== to ? { t: 'renameTag', from, to } : null;
    }
    case 'preferences': return { t: 'preferences', preferences: parsePreferences(raw.preferences) };
    case 'suggestRoots': return { t: 'suggestRoots' };
    case 'forges': return { t: 'forges' };
    case 'tools': return { t: 'tools', ...(raw.again === true ? { again: true as const } : {}), ...(raw.list === true ? { list: true as const } : {}) };
    case 'addTool': {
      const tool = TOOLS.find((each) => each.url && each.id === raw.tool);
      if (!tool || (raw.account !== undefined && (typeof raw.account !== 'string' || !ACCOUNT_ID.test(raw.account)))) return null;
      return { t: 'addTool', tool: tool.id, ...(raw.account !== undefined ? { account: raw.account as string } : {}) };
    }
    case 'addServer': {
      const url = serverUrl(raw.url);
      return userServer(raw.name) && url ? { t: 'addServer', name: raw.name, url } : null;
    }
    case 'connection':
      return isConnectionId(raw.id) && (raw.do === 'login' || raw.do === 'cancel' || raw.do === 'remove') ? { t: 'connection', id: raw.id, do: raw.do } : null;
    case 'nameConnection': return isConnectionId(raw.id) && typeof raw.label === 'string' ? { t: 'nameConnection', id: raw.id, label: cleanLabel(raw.label) } : null;
    case 'removeServer': return userServer(raw.name) ? { t: 'removeServer', name: raw.name } : null;
    case 'serverLogin':
    case 'serverLoginCancel':
    case 'serverLogout':
      return userServer(raw.name) && typeof raw.account === 'string' && ACCOUNT_ID.test(raw.account) ? { t: raw.t, name: raw.name, account: raw.account } : null;
    case 'checkSetup': return { t: 'checkSetup' };
    case 'testNotification': return { t: 'testNotification' };
    case 'onboard': {
      return { t: 'onboard', preferences: { ...DEFAULT_PREFERENCES, ...parsePreferences(raw.preferences) } };
    }
    case 'close': return sessionId ? { t: 'close', sessionId } : null;
    case 'forget': {
      if (!sessionId) return null;
      if (raw.branch === undefined) return { t: 'forget', sessionId };
      return typeof raw.branch === 'string' && SWITCH_OFF_BRANCH.has(raw.branch) ? { t: 'forget', sessionId, branch: raw.branch as 'merge' | 'keep' | 'discard' } : null;
    }
    case 'folderInfo': {
      const cwd = boundedString(raw.cwd, 4096);
      return cwd ? aboutFolder(raw, { t: 'folderInfo', cwd }) : null;
    }
    case 'branch': return sessionId && BRANCH_ACTIONS.some((action) => action === raw.action) ? { t: 'branch', sessionId, action: raw.action as BranchAction } : null;
    case 'branches': {
      const cwd = boundedString(raw.cwd, 4096);
      return cwd ? aboutFolder(raw, { t: 'branches', cwd }) : null;
    }
    case 'cleanBranches': {
      const cwd = boundedString(raw.cwd, 4096);
      if (!cwd || !Array.isArray(raw.branches) || raw.branches.length > MAX_CLEANED) return null;
      const branches: CleanedBranch[] = [];
      for (const item of raw.branches) {
        if (!isJson(item)) return null;
        const branch = item.branch === '' ? '' : isBranchName(item.branch) ? item.branch : null;
        const folder = item.folder === null ? null : boundedString(item.folder, 4096);
        if (branch === null || (folder === null && item.folder !== null) || (!branch && !folder)) return null;
        if (typeof item.head !== 'string' || !COMMIT.test(item.head) || !Number.isInteger(item.dirty) || (item.dirty as number) < 0) return null;
        branches.push({ branch, folder, head: item.head, dirty: item.dirty as number });
      }
      return aboutFolder(raw, { t: 'cleanBranches', cwd, branches });
    }
    case 'rename': {
      const name = boundedString(raw.name, MAX_NAME);
      return sessionId && name !== null ? { t: 'rename', sessionId, name } : null;
    }
    case 'rest': return sessionId ? { t: 'rest', sessionId } : null;
    case 'wake': return sessionId ? { t: 'wake', sessionId } : null;
    case 'unread': return sessionId ? { t: 'unread', sessionId } : null;
    case 'tags': return sessionId && Array.isArray(raw.tags) ? { t: 'tags', sessionId, tags: storedTags({ tags: raw.tags }) } : null;
    case 'seen': return sessionId && typeof raw.seq === 'number' && Number.isInteger(raw.seq) && raw.seq >= 0 ? { t: 'seen', sessionId, seq: raw.seq } : null;
    case 'pullRequest': {
      const url = boundedString(raw.url, 2000);
      return sessionId && url && raw.watched === false ? { t: 'pullRequest', sessionId, url, watched: false, ...(raw.unlink === true ? { unlink: true as const } : {}) } : null;
    }
    case 'dismissSuggestedTag': return sessionId ? { t: 'dismissSuggestedTag', sessionId } : null;
    case 'dismissPending': {
      const id = boundedString(raw.id, 40);
      return sessionId && id ? { t: 'dismissPending', sessionId, id } : null;
    }
    case 'accountsBrowser': {
      const browser = ACCOUNTS_BROWSERS.find((each) => each === raw.browser);
      return sessionId && browser ? { t: 'accountsBrowser', sessionId, browser } : null;
    }
    case 'log': return sessionId ? { t: 'log', sessionId, after: Math.max(0, Math.floor(asNumber(raw.after))) } : null;
    case 'directories': return aboutFolder(raw, { t: 'directories' });
    case 'getLogs': return { t: 'getLogs' };
    case 'stopLogs': return { t: 'stopLogs' };
    case 'clearLogs': return { t: 'clearLogs' };
    case 'updateClaude': return { t: 'updateClaude' };
    case 'updateAgent': return isWorkerCli(raw.cli) ? { t: 'updateAgent', cli: raw.cli } : null;
    case 'claudeLogin': return { t: 'claudeLogin' };
    case 'claudeLogout': return { t: 'claudeLogout' };
    case 'addAccount': {
      const name = boundedString(raw.name, MAX_NAME)?.trim();
      return name ? { t: 'addAccount', name } : null;
    }
    case 'renameAccount': {
      const name = boundedString(raw.name, MAX_NAME)?.trim() ?? '';
      if (typeof raw.id !== 'string' || !ACCOUNT_ID.test(raw.id) || (raw.id && !name)) return null;
      return { t: 'renameAccount', id: raw.id, name };
    }
    case 'accountColor':
      return typeof raw.id === 'string' && ACCOUNT_ID.test(raw.id) && isAccountColor(raw.color) ? { t: 'accountColor', id: raw.id, color: raw.color } : null;
    case 'addApiAccount': {
      const name = boundedString(raw.name, MAX_NAME)?.trim();
      const typed = raw.key === undefined ? '' : boundedString(raw.key, MAX_KEY)?.trim();
      const api = parseAccountApi(raw.api);
      // a model on this computer is sent a placeholder token: no key is asked for it
      const key = typed === undefined || 'error' in api ? undefined : apiKeyFor(api, typed);
      return name && key && !('error' in api) ? { t: 'addApiAccount', name, api, key } : null;
    }
    case 'updateApiAccount': {
      const key = raw.key === undefined ? '' : boundedString(raw.key, MAX_KEY)?.trim();
      const api = parseAccountApi(raw.api);
      if (typeof raw.id !== 'string' || !raw.id || !ACCOUNT_ID.test(raw.id) || key === undefined || 'error' in api) return null;
      return { t: 'updateApiAccount', id: raw.id, api, ...(key ? { key } : {}) };
    }
    case 'accountLogin':
    case 'removeAccount':
      return typeof raw.id === 'string' && raw.id && ACCOUNT_ID.test(raw.id) ? { t: raw.t, id: raw.id } : null;
    case 'confirmAccount':
      return typeof raw.id === 'string' && ACCOUNT_ID.test(raw.id) ? { t: 'confirmAccount', id: raw.id } : null;
    case 'sessionAccount':
      return sessionId && typeof raw.account === 'string' && ACCOUNT_ID.test(raw.account) ? { t: 'sessionAccount', sessionId, account: raw.account } : null;
    case 'duplicate': return sessionId ? { t: 'duplicate', sessionId } : null;
    case 'restartOutdated': return { t: 'restartOutdated' };
    case 'restartApp': return { t: 'restartApp' };
    case 'checkApp': return { t: 'checkApp' };
    case 'git': return sessionId ? { t: 'git', sessionId } : null;
    case 'gitFiles': {
      const root = gitRoot(raw.root), range = parseGitRange(raw.range);
      return sessionId && root && range ? { t: 'gitFiles', sessionId, root, range } : null;
    }
    case 'gitAct': {
      const id = identifier(raw.id), action = parseGitAction(raw.action);
      return sessionId && id && action ? { t: 'gitAct', sessionId, id, action } : null;
    }
    case 'pr': case 'prFiles': {
      const url = boundedString(raw.url, 2000);
      if (!sessionId || !url) return null;
      return raw.t === 'pr' ? { t: 'pr', sessionId, url, ...(raw.known === true ? { known: true as const } : {}) } : { t: 'prFiles', sessionId, url };
    }
    case 'prAct': {
      const id = identifier(raw.id), url = boundedString(raw.url, 2000), action = parsePrAction(raw.action);
      return sessionId && id && url && action ? { t: 'prAct', sessionId, url, id, action } : null;
    }
    case 'changes': return sessionId ? { t: 'changes', sessionId } : null;
    case 'fork': return sessionId && (raw.before === null || isSeq(raw.before)) ? { t: 'fork', sessionId, before: raw.before } : null;
    case 'previewRewind': return sessionId && isSeq(raw.before) ? { t: 'previewRewind', sessionId, before: raw.before } : null;
    case 'rewind': return sessionId && isSeq(raw.before) && typeof raw.files === 'boolean' ? { t: 'rewind', sessionId, before: raw.before, files: raw.files } : null;
    case 'undoRewind': return sessionId ? { t: 'undoRewind', sessionId } : null;
    case 'retry': {
      if (!sessionId || (raw.model !== undefined && !(typeof raw.model === 'string' && (raw.model === '' || MODEL_PATTERN.test(raw.model))))) return null;
      return { t: 'retry', sessionId, ...(raw.model === undefined ? {} : { model: raw.model }) };
    }
    case 'showVersion': return sessionId && typeof raw.version === 'number' && Number.isSafeInteger(raw.version) && raw.version >= 0 ? { t: 'showVersion', sessionId, version: raw.version } : null;
    case 'listFolder': {
      const folder = relativePath(raw.folder);
      return sessionId && folder !== null ? { t: 'listFolder', sessionId, folder } : null;
    }
    case 'readFile':
    case 'revealFile': {
      const at = relativePath(raw.path);
      return sessionId && at ? { t: raw.t, sessionId, path: at } : null;
    }
    case 'openIn': return sessionId && OPEN_TARGETS.includes(raw.target as OpenTarget) ? { t: 'openIn', sessionId, target: raw.target as OpenTarget } : null;
    case 'findPaths': {
      const query = boundedString(raw.query, MAX_PATH_QUERY);
      const id = asNumber(raw.id, -1);
      if (query === null || !Number.isInteger(id) || id < 0) return null;
      // a session's folder (its own, on the server) or a folder of the launcher, never both
      // a session's id says its machine itself
      if (raw.sessionId !== undefined) return sessionId && raw.cwd === undefined && raw.machine === undefined ? { t: 'findPaths', id, query, sessionId } : null;
      const cwd = boundedString(raw.cwd, 4096);
      return cwd ? aboutFolder(raw, { t: 'findPaths', id, query, cwd }) : null;
    }
    case 'writeFile': {
      const at = relativePath(raw.path);
      const text = boundedString(raw.text, MAX_SESSION_FILE);
      const version = typeof raw.version === 'string' && /^[0-9a-f]{16}$/.test(raw.version) ? raw.version : null;
      return sessionId && at && text !== null && version ? { t: 'writeFile', sessionId, path: at, text, version } : null;
    }
    case 'fileAction': {
      const action = parseFileAction(raw.action);
      return sessionId && action ? { t: 'fileAction', sessionId, action } : null;
    }
    case 'tune': {
      if (!sessionId) return null;
      const model = raw.model === undefined || (typeof raw.model === 'string' && (raw.model === '' || MODEL_PATTERN.test(raw.model))) ? raw.model as string | undefined : null;
      const effort = raw.effort === undefined || raw.effort === '' || (EFFORTS as readonly unknown[]).includes(raw.effort) ? raw.effort as Effort | '' | undefined : null;
      const ultracode = raw.ultracode === undefined || typeof raw.ultracode === 'boolean' ? raw.ultracode : null;
      const fastMode = raw.fastMode === undefined || typeof raw.fastMode === 'boolean' ? raw.fastMode : null;
      const permissionMode = raw.permissionMode === undefined || isPermissionMode(raw.permissionMode) ? raw.permissionMode : null;
      const options = choiceChanges(raw.options);
      if (model === null || effort === null || ultracode === null || fastMode === null || permissionMode === null || options === null) return null;
      if (model === undefined && effort === undefined && ultracode === undefined && fastMode === undefined && permissionMode === undefined && options === undefined) return null;
      return {
        t: 'tune', sessionId, ...(model !== undefined ? { model } : {}), ...(effort !== undefined ? { effort } : {}), ...(ultracode !== undefined ? { ultracode } : {}),
        ...(fastMode !== undefined ? { fastMode } : {}), ...(permissionMode !== undefined ? { permissionMode } : {}), ...(options ? { options } : {}),
      };
    }
    case 'remoteControl': return sessionId && typeof raw.enabled === 'boolean' ? { t: 'remoteControl', sessionId, enabled: raw.enabled } : null;
    case 'openTerminal': return raw.sessionId === undefined ? { t: 'openTerminal' } : sessionId ? { t: 'openTerminal', sessionId } : null;
    case 'shell': {
      const command = boundedString(raw.command, 10_000)?.trim();
      return sessionId && command ? { t: 'shell', sessionId, command } : null;
    }
    case 'stopShell': {
      const shellId = boundedString(raw.shellId, 100);
      return sessionId && shellId ? { t: 'stopShell', sessionId, shellId } : null;
    }
    case 'stopTask': {
      const taskId = boundedString(raw.taskId, 100);
      return sessionId && taskId ? { t: 'stopTask', sessionId, taskId } : null;
    }
    case 'stopWorker': {
      const workerId = boundedString(raw.workerId, 100);
      return sessionId && workerId ? { t: 'stopWorker', sessionId, workerId } : null;
    }
    case 'inspect': return sessionId && INSPECT_VIEWS.has(raw.view as InspectView) ? { t: 'inspect', sessionId, view: raw.view as InspectView } : null;
    case 'mcpAction': {
      const server = boundedString(raw.server, 200);
      return sessionId && server && MCP_ACTIONS.has(raw.action as McpAction) ? { t: 'mcpAction', sessionId, server, action: raw.action as McpAction } : null;
    }
    case 'conversations': {
      const cwd = boundedString(raw.cwd, 4096);
      const query = boundedString(raw.query, 200);
      return cwd ? aboutFolder(raw, { t: 'conversations', cwd, ...(query ? { query } : {}) }) : null;
    }
    case 'saveAgent': {
      const agent = parseAgent(raw.agent);
      return agent ? { t: 'saveAgent', agent } : null;
    }
    case 'removeAgent': case 'resetAgent':
      return typeof raw.id === 'string' && AGENT_ID.test(raw.id) ? { t: raw.t === 'removeAgent' ? 'removeAgent' : 'resetAgent', id: raw.id } : null;
    case 'notes': return { t: 'notes' };
    case 'readNote': {
      const name = noteName(raw.name);
      return name ? { t: 'readNote', name } : null;
    }
    case 'writeNote': {
      const name = noteName(raw.name);
      const text = boundedString(raw.text, MAX_NOTE);
      const version = raw.version === null ? null : typeof raw.version === 'string' && /^[0-9a-f]{16}$/.test(raw.version) ? raw.version : undefined;
      return name && text !== null && version !== undefined ? { t: 'writeNote', name, text, version } : null;
    }
    case 'renameNote': {
      const name = noteName(raw.name);
      const newName = noteName(raw.newName);
      return name && newName && name !== newName ? { t: 'renameNote', name, newName } : null;
    }
    case 'deleteNote': {
      const name = noteName(raw.name);
      return name ? { t: 'deleteNote', name } : null;
    }
    case 'searchNotes': {
      const query = boundedString(raw.query, MAX_NOTE_QUERY);
      return query !== null ? { t: 'searchNotes', query } : null;
    }
    case 'automatonLog': return typeof raw.runId === 'string' && RUN_ID.test(raw.runId) ? { t: 'automatonLog', runId: raw.runId } : null;
    case 'saveTrigger': {
      const id = raw.id === undefined ? undefined : typeof raw.id === 'string' && TRIGGER_ID.test(raw.id) ? raw.id : null;
      // the page checks the same rules first (shared/triggers.ts) and says what does not fit
      const parsed = parseTriggerInput(raw.trigger);
      return id !== null && 'input' in parsed ? { t: 'saveTrigger', ...(id ? { id } : {}), trigger: parsed.input } : null;
    }
    case 'deleteTrigger': return typeof raw.id === 'string' && TRIGGER_ID.test(raw.id) ? { t: raw.t, id: raw.id } : null;
    case 'restoreTrigger': return typeof raw.id === 'string' && TRIGGER_ID.test(raw.id) && typeof raw.at === 'number' && Number.isFinite(raw.at) ? { t: raw.t, id: raw.id, at: raw.at } : null;
    case 'saveTeam': {
      const id = raw.id === undefined ? undefined : typeof raw.id === 'string' && TEAM_ID.test(raw.id) ? raw.id : null;
      const parsed = parseTeamInput(raw.team);
      return id !== null && 'input' in parsed ? { t: 'saveTeam', ...(id ? { id } : {}), team: parsed.input } : null;
    }
    case 'deleteTeam': return typeof raw.id === 'string' && TEAM_ID.test(raw.id) ? { t: raw.t, id: raw.id } : null;
    case 'launchTeam': {
      if (typeof raw.id !== 'string' || !TEAM_ID.test(raw.id) || typeof raw.task !== 'string') return null;
      const account = typeof raw.account === 'string' && (raw.account === 'main' || ACCOUNT_ID.test(raw.account)) ? raw.account : undefined;
      return { t: 'launchTeam', id: raw.id, task: raw.task.slice(0, MAX_TEAM_TASK), ...(account !== undefined ? { account } : {}) };
    }
    case 'approveTeamMember': {
      if (typeof raw.runId !== 'string' || !TEAM_ID.test(raw.runId) || typeof raw.memberId !== 'string' || !MEMBER_ID.test(raw.memberId)) return null;
      const words = typeof raw.words === 'string' ? raw.words.trim().slice(0, MAX_TEAM_TASK) : '';
      return { t: 'approveTeamMember', runId: raw.runId, memberId: raw.memberId, ...(raw.go === false ? { go: false as const } : {}), ...(words ? { words } : {}) };
    }
    case 'sendBackTeamMember':
      return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) && typeof raw.memberId === 'string' && MEMBER_ID.test(raw.memberId) && typeof raw.note === 'string'
        ? { t: 'sendBackTeamMember', runId: raw.runId, memberId: raw.memberId, note: raw.note.slice(0, MAX_TEAM_TASK) } : null;
    case 'teamSay': {
      const images = parseImages(raw.images);
      const files = parseFiles(raw.files);
      if (typeof raw.runId !== 'string' || !TEAM_ID.test(raw.runId) || typeof raw.text !== 'string' || images === null || files === null || (!raw.text.trim() && !images && !files)) return null;
      return { t: 'teamSay', runId: raw.runId, text: raw.text.slice(0, MAX_TEAM_TASK), ...(images ? { images } : {}), ...(files ? { files } : {}) };
    }
    case 'forgetTeamRun': return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) ? { t: 'forgetTeamRun', runId: raw.runId } : null;
    case 'tagTeamRun': return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) && Array.isArray(raw.tags) ? { t: 'tagTeamRun', runId: raw.runId, tags: storedTags({ tags: raw.tags }) } : null;
    case 'renameTeamRun': {
      const name = boundedString(raw.name, 60);
      return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) && name?.trim() ? { t: 'renameTeamRun', runId: raw.runId, name: name.trim() } : null;
    }
    case 'teamSecrets': {
      const entries = Array.isArray(raw.entries) && raw.entries.length && raw.entries.length <= MAX_SECRETS ? raw.entries.map(parseSecret) : null;
      if (typeof raw.runId !== 'string' || !TEAM_ID.test(raw.runId) || !entries || entries.some((entry) => !entry)) return null;
      return { t: 'teamSecrets', runId: raw.runId, entries: entries as SecretEntry[] };
    }
    case 'teamAccount': return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) && typeof raw.account === 'string' && ACCOUNT_ID.test(raw.account) ? { t: 'teamAccount', runId: raw.runId, account: raw.account } : null;
    case 'stopTeamRun': return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) ? { t: 'stopTeamRun', runId: raw.runId } : null;
    case 'haltTeamRun': case 'continueTeamRun': return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) ? { t: raw.t, runId: raw.runId } : null;
    case 'reopenTeamRun': return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) ? { t: 'reopenTeamRun', runId: raw.runId } : null;
    case 'relaunchTeamMember': return typeof raw.runId === 'string' && TEAM_ID.test(raw.runId) && typeof raw.memberId === 'string' && MEMBER_ID.test(raw.memberId) ? { t: 'relaunchTeamMember', runId: raw.runId, memberId: raw.memberId } : null;
    case 'triggerKeys': {
      if (typeof raw.id !== 'string' || !TRIGGER_ID.test(raw.id)) return null;
      const entries = Array.isArray(raw.entries) && raw.entries.length <= MAX_SECRETS ? raw.entries.map(parseSecret) : null;
      return entries?.length && entries.every((entry) => entry) ? { t: raw.t, id: raw.id, entries: entries as SecretEntry[] } : null;
    }
    case 'linkTriggerKeys': {
      if (typeof raw.id !== 'string' || !TRIGGER_ID.test(raw.id) || !Array.isArray(raw.keys) || !raw.keys.length || raw.keys.length > MAX_SECRETS) return null;
      const keys = raw.keys.filter((key): key is string => typeof key === 'string' && KEY_ID.test(key));
      return keys.length === raw.keys.length ? { t: raw.t, id: raw.id, keys } : null;
    }
    case 'saveMessenger': {
      const id = raw.id === undefined ? undefined : typeof raw.id === 'string' && MESSENGER_ID.test(raw.id) ? raw.id : null;
      const parsed = id === null ? null : parseMessengerInput(raw.messenger, id === undefined);
      return parsed && 'input' in parsed ? { t: raw.t, ...(id ? { id } : {}), messenger: parsed.input } : null;
    }
    case 'testMessenger': case 'relinkMessenger':
    case 'deleteMessenger': return typeof raw.id === 'string' && MESSENGER_ID.test(raw.id) ? { t: raw.t, id: raw.id } : null;
    case 'saveKey': {
      if (typeof raw.name !== 'string' || !isSecretName(raw.name) || !isKeyValue(raw.value) || !isJson(raw.scope)) return null;
      if (raw.scope.kind === 'all') return { t: raw.t, name: raw.name, value: raw.value, scope: { kind: 'all' } };
      return raw.scope.kind === 'project' && typeof raw.scope.path === 'string' && raw.scope.path.length <= 4096 ? { t: raw.t, name: raw.name, value: raw.value, scope: { kind: 'project', path: raw.scope.path } } : null;
    }
    case 'replaceKey': return typeof raw.id === 'string' && KEY_ID.test(raw.id) && isKeyValue(raw.value) ? { t: raw.t, id: raw.id, value: raw.value } : null;
    case 'deleteKey': return typeof raw.id === 'string' && KEY_ID.test(raw.id) ? { t: raw.t, id: raw.id } : null;
    case 'forgetTriggerKey':
      return typeof raw.id === 'string' && TRIGGER_ID.test(raw.id) && typeof raw.name === 'string' && isSecretName(raw.name) ? { t: raw.t, id: raw.id, name: raw.name } : null;
    case 'runTrigger': {
      if (typeof raw.id !== 'string' || !TRIGGER_ID.test(raw.id)) return null;
      const body = typeof raw.body === 'string' ? raw.body.slice(0, MAX_HOOK_BODY) : undefined;
      return { t: raw.t, id: raw.id, ...(raw.test === true ? { test: true } : {}), ...(body !== undefined ? { body } : {}) };
    }
    case 'cancelTriggerRun': return typeof raw.id === 'string' && TRIGGER_ID.test(raw.id) ? { t: raw.t, id: raw.id } : null;
    case 'agentRoles': {
      const cwd = boundedString(raw.cwd, 1000);
      return cwd ? { t: 'agentRoles', cwd } : null;
    }
    case 'externalMcp': return typeof raw.enabled === 'boolean' ? { t: 'externalMcp', enabled: raw.enabled } : null;
    case 'createMod': {
      const text = boundedString(raw.text, MAX_MOD_REQUEST)?.trim();
      return text ? { t: 'createMod', text, ...(raw.background === true ? { background: true as const } : {}) } : null;
    }
    case 'installMod': return isModId(raw.entry) ? { t: 'installMod', entry: raw.entry, ...(raw.another === true ? { another: true as const } : {}) } : null;
    case 'updateMod': return isModId(raw.id) ? { t: 'updateMod', id: raw.id } : null;
    case 'deleteMod': return isModId(raw.id) ? { t: 'deleteMod', id: raw.id } : null;
    case 'modSeen': return isModId(raw.id) ? { t: 'modSeen', id: raw.id } : null;
    case 'connectMod': {
      if (raw.connection !== undefined) return isModId(raw.id) && (raw.connection === GH_ACCOUNT || isConnectionId(raw.connection)) ? { t: 'connectMod', id: raw.id, connection: raw.connection } : null;
      const env = parseModEnv(raw.env);
      return isModId(raw.id) && env ? { t: 'connectMod', id: raw.id, env } : null;
    }
    case 'disconnectMod': return isModId(raw.id) ? { t: 'disconnectMod', id: raw.id } : null;
    case 'modCall': {
      if (!isModId(raw.id) || !isModCallName(raw.call) || !isModCallName(raw.operation) || !isJson(raw.args)) return null;
      return JSON.stringify(raw.args).length <= MAX_MOD_CALL ? { t: 'modCall', id: raw.id, call: raw.call, operation: raw.operation, args: raw.args } : null;
    }
    case 'modEnv': return isModId(raw.id) ? { t: 'modEnv', id: raw.id } : null;
    case 'modStoreGet': return isModId(raw.id) && isModStoreName(raw.name) ? { t: 'modStoreGet', id: raw.id, name: raw.name } : null;
    case 'modStoreSet': {
      if (!isModId(raw.id) || !isModStoreName(raw.name) || raw.value === undefined) return null;
      return JSON.stringify(raw.value).length <= MAX_MOD_STORE ? { t: 'modStoreSet', id: raw.id, name: raw.name, value: raw.value } : null;
    }
    case 'configureMod': {
      const settings = parseModSettings(raw.settings);
      return isModId(raw.id) && settings ? { t: 'configureMod', id: raw.id, settings } : null;
    }
    case 'search': {
      const query = boundedString(raw.query, MAX_QUERY);
      const id = asNumber(raw.id, -1);
      return query !== null && Number.isInteger(id) && id >= 0 ? { t: 'search', id, query } : null;
    }
    case 'costs': return { t: 'costs', ...(raw.fresh === true ? { fresh: true } : {}) };
    case 'browser': {
      const action = parseBrowserAction(raw.action);
      return sessionId && action ? { t: 'browser', sessionId, lane: laneNumber(raw.lane), action } : null;
    }
    case 'browserInput': {
      const input = parseBrowserInput(raw.input);
      return sessionId && input ? { t: 'browserInput', sessionId, lane: laneNumber(raw.lane), input } : null;
    }
    case 'simulator': {
      const at = simulatorAt(raw.sessionId);
      const action = parseSimulatorAction(raw.action);
      return at && action ? { t: 'simulator', sessionId: at, action, ...(raw.all === true ? { all: true as const } : {}) } : null;
    }
    case 'simulatorInput': {
      const at = simulatorAt(raw.sessionId);
      const input = parseSimulatorInput(raw.input);
      return at && input ? { t: 'simulatorInput', sessionId: at, input, ...(raw.all === true ? { all: true as const } : {}) } : null;
    }
    case 'simulatorApp': {
      const at = simulatorAt(raw.sessionId);
      const action = parseSimulatorAppAction(raw.action);
      return at && action ? { t: 'simulatorApp', sessionId: at, action } : null;
    }
    case 'simulatorSettings': {
      const at = simulatorAt(raw.sessionId);
      const action = parseSimulatorSettingsAction(raw.action);
      return at && action ? { t: 'simulatorSettings', sessionId: at, action } : null;
    }
    case 'computer': return sessionId && COMPUTER_COMMANDS.has(raw.action as ComputerCommand) ? { t: 'computer', sessionId, action: raw.action as ComputerCommand } : null;
    case 'computerAnswer': {
      const cardId = identifier(raw.cardId), answer = raw.answer as ComputerAnswer;
      return sessionId && cardId && COMPUTER_ANSWERS.has(answer) ? { t: 'computerAnswer', sessionId, cardId, answer } : null;
    }
    case 'computerForget': return typeof raw.bundleId === 'string' && raw.bundleId && raw.bundleId.length <= 200 ? { t: 'computerForget', bundleId: raw.bundleId } : null;
    case 'computerStop': return sessionId ? { t: 'computerStop', sessionId } : null;
    case 'deviceOffer': return DEVICE_VIAS.includes(raw.via as DeviceVia) && DEVICE_KINDS.includes(raw.kind as DeviceKind) ? { t: 'deviceOffer', via: raw.via as DeviceVia, kind: raw.kind as DeviceKind } : null;
    case 'deviceOfferCancel': case 'deviceRevokeAll': case 'accessRetry': case 'unlinkMe': return { t: raw.t };
    case 'deviceDecide': return typeof raw.requestId === 'string' && DEVICE_SECRET.test(raw.requestId) && typeof raw.allow === 'boolean' ? { t: 'deviceDecide', requestId: raw.requestId, allow: raw.allow } : null;
    case 'deviceRename': {
      const name = deviceName(raw.name);
      return typeof raw.id === 'string' && DEVICE_ID.test(raw.id) && name ? { t: 'deviceRename', id: raw.id, name } : null;
    }
    case 'deviceRevoke': return typeof raw.id === 'string' && DEVICE_ID.test(raw.id) ? { t: 'deviceRevoke', id: raw.id } : null;
    case 'machineLink': {
      const address = boundedString(raw.address, MAX_LINK);
      return address ? { t: 'machineLink', address } : null;
    }
    case 'machineLinkCancel': return { t: 'machineLinkCancel' };
    case 'machineRename': case 'machineRemove': case 'machineRetry': {
      if (typeof raw.id !== 'string' || !MACHINE_ID.test(raw.id)) return null;
      if (raw.t !== 'machineRename') return { t: raw.t, id: raw.id };
      const name = deviceName(raw.name);
      return name ? { t: raw.t, id: raw.id, name } : null;
    }
    case 'terminalOpen': {
      const size = terminalSize(raw), requestId = identifier(raw.requestId);
      return sessionId && requestId && size ? { t: 'terminalOpen', sessionId, requestId, ...size } : null;
    }
    case 'terminalResize': {
      const terminalId = identifier(raw.terminalId), size = terminalSize(raw);
      return terminalId && size ? { t: 'terminalResize', terminalId, ...size } : null;
    }
    case 'terminalAttach': case 'terminalDetach': case 'terminalClose': {
      const terminalId = identifier(raw.terminalId);
      return terminalId ? { t: raw.t, terminalId } : null;
    }
    case 'terminalInput': {
      const terminalId = identifier(raw.terminalId);
      const data = boundedString(raw.data, MAX_TERMINAL_INPUT);
      return terminalId && data ? { t: 'terminalInput', terminalId, data } : null;
    }
    default: return null;
  }
}

/** The size of a terminal as the page measured it: whole numbers, kept inside what a pty takes (a hidden panel measures 0). */
function terminalSize(raw: { cols?: unknown; rows?: unknown }): { cols: number; rows: number } | null {
  const { cols, rows } = raw;
  if (typeof cols !== 'number' || typeof rows !== 'number' || !Number.isFinite(cols) || !Number.isFinite(rows)) return null;
  return { cols: Math.max(2, Math.min(500, Math.round(cols))), rows: Math.max(1, Math.min(300, Math.round(rows))) };
}

/** which browser of the session (shared/browser.ts browserId): its own when not said */
const laneNumber = (value: unknown) => (typeof value === 'number' && Number.isInteger(value) && value >= 0 && value < 100 ? value : 0);

function parseBrowserAction(value: unknown): BrowserAction | null {
  if (!isJson(value)) return null;
  switch (value.kind) {
    case 'open': case 'back': case 'forward': case 'reload': case 'stop': return { kind: value.kind };
    case 'navigate': { const url = boundedString(value.url, 4000); return url ? { kind: 'navigate', url } : null; }
    case 'tab': case 'closeTab': { const id = boundedString(value.id, 100); return id ? { kind: value.kind, id } : null; }
    case 'format': return value.format === 'desktop' || value.format === 'mobile' ? { kind: 'format', format: value.format } : null;
    default: return null;
  }
}

const MOUSE_TYPES = new Set(['mousePressed', 'mouseReleased', 'mouseMoved']);
const MOUSE_BUTTONS = new Set(['left', 'middle', 'right', 'none']);
const fraction = (value: unknown) => (typeof value === 'number' && value >= 0 && value <= 1 ? value : null);
const modifiers = (value: unknown) => (typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 15 ? value : 0);
const delta = (value: unknown) => (typeof value === 'number' && Number.isFinite(value) ? Math.max(-10_000, Math.min(10_000, value)) : 0);

function parseBrowserInput(value: unknown): BrowserInput | null {
  if (!isJson(value)) return null;
  const x = fraction(value.x), y = fraction(value.y);
  switch (value.kind) {
    case 'mouse': {
      if (x === null || y === null || !MOUSE_TYPES.has(value.type as string) || !MOUSE_BUTTONS.has(value.button as string)) return null;
      const clicks = typeof value.clicks === 'number' && Number.isInteger(value.clicks) ? Math.max(0, Math.min(3, value.clicks)) : 0;
      return { kind: 'mouse', type: value.type as 'mouseMoved', x, y, button: value.button as MouseButton, clicks, modifiers: modifiers(value.modifiers) };
    }
    case 'wheel': return x === null || y === null ? null : { kind: 'wheel', x, y, dx: delta(value.dx), dy: delta(value.dy) };
    case 'key': {
      const key = boundedString(value.key, 40), code = boundedString(value.code, 40);
      if (!key || code === null || (value.type !== 'keyDown' && value.type !== 'keyUp')) return null;
      return { kind: 'key', type: value.type, key, code, modifiers: modifiers(value.modifiers) };
    }
    case 'text': { const text = boundedString(value.text, MAX_TEXT); return text ? { kind: 'text', text } : null; }
    default: return null;
  }
}

const TOUCH_TYPES = new Set(['begin', 'move', 'end']);

function parseSimulatorAction(value: unknown): SimulatorAction | null {
  if (!isJson(value)) return null;
  switch (value.kind) {
    case 'start': case 'copy': return typeof value.udid === 'string' && SIMULATOR_UDID.test(value.udid) ? { kind: value.kind, udid: value.udid, ...(value.beside === true ? { beside: true as const } : {}) } : null;
    case 'fold': { const to = SIMULATOR_FOLDS.find((each) => each === value.to); return to ? { kind: 'fold', to } : null; }
    case 'stop': case 'home': case 'back': case 'rotate': case 'devices': case 'check': case 'elements': case 'film': case 'cut': case 'dropVideo': return { kind: value.kind };
    default: { const button = SIMULATOR_BUTTONS.find((each) => each === value.kind); return button ? { kind: button } : null; }
  }
}

function parseSimulatorAppAction(value: unknown): SimulatorAppAction | null {
  if (!isJson(value)) return null;
  switch (value.kind) {
    case 'look': case 'launch': case 'reload': case 'stop': case 'installed': case 'pick': case 'clearLog': case 'readLog': return { kind: value.kind };
    case 'choose': {
      const app = value.app === undefined ? undefined : boundedString(value.app, 1000);
      if (app === null || (value.configuration !== undefined && value.configuration !== 'Debug' && value.configuration !== 'Release') || (value.relaunch !== undefined && typeof value.relaunch !== 'boolean')) return null;
      return { kind: 'choose', ...(app ? { app } : {}), ...(value.configuration ? { configuration: value.configuration } : {}), ...(typeof value.relaunch === 'boolean' ? { relaunch: value.relaunch } : {}) };
    }
    case 'open': case 'close': case 'uninstall': return typeof value.bundleId === 'string' && BUNDLE_ID.test(value.bundleId) ? { kind: value.kind, bundleId: value.bundleId } : null;
    case 'install': return typeof value.upload === 'string' && APP_UPLOAD.test(value.upload) ? { kind: 'install', upload: value.upload } : null;
    default: return null;
  }
}

function parseSimulatorSettingsAction(value: unknown): SimulatorSettingsAction | null {
  if (!isJson(value)) return null;
  const bundleId = typeof value.bundleId === 'string' && BUNDLE_ID.test(value.bundleId) ? value.bundleId : null;
  switch (value.kind) {
    case 'read': return value.bundleId === undefined ? { kind: 'read' } : bundleId ? { kind: 'read', bundleId } : null;
    case 'appearance': return value.value === 'light' || value.value === 'dark' ? { kind: 'appearance', value: value.value } : null;
    case 'contrast': return typeof value.on === 'boolean' ? { kind: 'contrast', on: value.on } : null;
    case 'textSize': { const size = TEXT_SIZES.find((each) => each === value.value); return size ? { kind: 'textSize', value: size } : null; }
    case 'place': {
      if (value.place === null) return { kind: 'place', place: null };
      const place = typeof value.place === 'string' ? (isRoute(value.place) ? value.place : placeOf(value.place)) : null;
      return place ? { kind: 'place', place } : null;
    }
    case 'permission': {
      const permission = ALL_PERMISSIONS.find((each) => each === value.permission), answer = ANSWERS.find((each) => each === value.answer);
      return bundleId && permission && answer ? { kind: 'permission', bundleId, permission, answer } : null;
    }
    case 'askAgain': return bundleId ? { kind: 'askAgain', bundleId } : null;
    case 'notify': { const payload = typeof value.payload === 'string' ? pushPayload(value.payload) : null; return bundleId && payload ? { kind: 'notify', bundleId, payload } : null; }
    case 'open': { const url = typeof value.url === 'string' ? openableUrl(value.url) : null; return url ? { kind: 'open', url } : null; }
    case 'media': {
      const uploads = Array.isArray(value.uploads) ? value.uploads.filter((each): each is string => typeof each === 'string' && each.length <= 300) : [];
      return uploads.length && uploads.length <= MAX_MEDIA ? { kind: 'media', uploads } : null;
    }
    case 'erase': return { kind: 'erase' };
    default: return null;
  }
}

/** a scroll of the simulator, as a fraction of its screen */
const share = (value: unknown) => (typeof value === 'number' && Number.isFinite(value) ? Math.max(-1, Math.min(1, value)) : 0);

function parseSimulatorInput(value: unknown): SimulatorInput | null {
  if (!isJson(value)) return null;
  const x = fraction(value.x), y = fraction(value.y);
  switch (value.kind) {
    case 'touch': case 'pinch': return x === null || y === null || !TOUCH_TYPES.has(value.type as string) ? null : { kind: value.kind, type: value.type as 'begin', x, y };
    case 'wheel': return x === null || y === null ? null : { kind: 'wheel', x, y, dx: share(value.dx), dy: share(value.dy) };
    case 'key': { const key = SIMULATOR_KEYS.find((each) => each === value.key); return key ? { kind: 'key', key } : null; }
    case 'shortcut': return typeof value.letter === 'string' && /^[a-z]$/.test(value.letter) ? { kind: 'shortcut', letter: value.letter } : null;
    case 'text': { const text = boundedString(value.text, MAX_SIMULATOR_TEXT); return text ? { kind: 'text', text } : null; }
    default: return null;
  }
}

/** A mod's settings: a name, a known icon and pace, a trigger's id or null for its refresh button, and distinct variables (a value of '' keeps the one given before). */
/** The variables given to a mod, each name once; null when one is not a variable. */
function parseModEnv(raw: unknown): { name: string; value: string }[] | null {
  if (!Array.isArray(raw) || raw.length > MAX_MOD_ENV) return null;
  const entries = raw.flatMap((entry) => (isJson(entry) && typeof entry.name === 'string' && isSecretName(entry.name) && typeof entry.value === 'string' && entry.value.length <= MAX_SECRET_LENGTH ? [{ name: entry.name, value: entry.value }] : []));
  return entries.length === raw.length && new Set(entries.map((entry) => entry.name)).size === entries.length ? entries : null;
}

function parseModSettings(raw: unknown): ModSettings | null {
  if (!isJson(raw)) return null;
  const name = boundedString(raw.name, MAX_MOD_NAME)?.trim(), description = boundedString(raw.description, MAX_MOD_DESCRIPTION)?.trim();
  const icon = MOD_ICONS.find((each) => each === raw.icon), refresh = MOD_REFRESH.find((each) => each === raw.refresh);
  const env = parseModEnv(raw.env);
  if (raw.logo !== undefined && raw.logo !== null && !isShippedLogo(raw.logo) && !isLogoPicture(raw.logo)) return null;
  const logo = raw.logo === undefined ? {} : { logo: raw.logo };
  const refreshTrigger = raw.refreshTrigger === null ? null : typeof raw.refreshTrigger === 'string' && TRIGGER_ID.test(raw.refreshTrigger) ? raw.refreshTrigger : undefined;
  if (!name || description === undefined || !icon || refresh === undefined || refreshTrigger === undefined || !env) return null;
  return { name, description, icon, ...logo, refresh, refreshTrigger, env };
}

/** A key given in the box: a variable name and a value, never trimmed (a token is taken as pasted). */
function parseSecret(raw: unknown): SecretEntry | null {
  if (!isJson(raw) || typeof raw.name !== 'string' || typeof raw.value !== 'string') return null;
  if (raw.scope !== undefined && !isPasteScope(raw.scope)) return null;
  const scope = raw.scope && raw.scope !== 'session' ? { scope: raw.scope } : {};
  return isSecretName(raw.name) && raw.value && raw.value.length <= MAX_SECRET_LENGTH ? { name: raw.name, value: raw.value, ...scope } : null;
}

const KEY_ID = /^[\w-]{1,64}$/;
const isKeyValue = (value: unknown): value is string => typeof value === 'string' && value !== '' && value.length <= MAX_SECRET_LENGTH;
