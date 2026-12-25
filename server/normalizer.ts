// Translates what a `claude -p --output-format stream-json` process says into OfficeEvents.
// `who` is "chef" (the main agent of the session) or the tool_use id of the Task/Agent call that
// started a sub-agent (every message of that sub-agent carries it as parent_tool_use_id).
import path from 'node:path';
import { actDetail, isSubagentHandback, permissionDetail, cut } from '../shared/activity.ts';
import { cacheRequest } from '../shared/cache.ts';
import { type BackgroundTask, type CacheRequest, type GeneratedPicture, type ImageType, type ImageUpload, isWorkerCli, type OfficeEvent, type PlanItem, type Question, type Quota, quotaOf, type SlashCommand } from '../shared/protocol.ts';
import { ALWAYS_ASKED_TOOLS } from '../shared/triggers.ts';
import { storedOptions, type WorkerOption } from '../shared/agent-options.ts';
import { toolOutput } from './actions.ts';
import { IMAGE_EXTENSIONS } from './attachments.ts';
import { DIFF_TOOLS, fileDiff, requestDiff } from './diffs.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';
import { addTokens, costOf, isPriced, modelKey, NO_TOKENS, totalTokens, type Tokens } from '../shared/usage.ts';
import { answerUsage, TRAIL_IDS } from './usage.ts';

/** `answered`: the model answered in it; `signedOut`: it failed because the account's sign-in was refused (expired, revoked) */
export interface TurnResult { ok: boolean; text: string; ms: number; answered?: true; signedOut?: true }

/** `socket`: where other Claude Code sessions reach this one ("/tmp/cc-socks/<pid>.sock"; their SendMessage calls write "uds:" before it). */
/** `conversationId`: the conversation Claude Code goes on with (a new one after /clear) */
export interface InitInfo { model: string; commands: string[]; socket: string; conversationId: string; version: string }

/** A can_use_tool control request: a tool call (or an AskUserQuestion call) waiting for the user. */
/** `callId`: the tool call the request is about (its tool_use_id), when Claude Code or the agent names it. */
export interface ToolRequest { requestId: string; who: string; tool: string; input: Record<string, unknown>; suggestions: Json[]; cause?: string; callId?: string }

export type AskEvent = Extract<OfficeEvent, { k: 'ask' }>;

/** One value an MCP server asks for, from a property of its requested schema: `kind` says how its answer is sent back. */
export interface ElicitationField { name: string; label: string; description: string; kind: 'boolean' | 'choice' | 'number' | 'integer' | 'text'; options: string[] }

/**
 * An elicitation control request: an MCP server asking the user to confirm, fill in `fields`, or open `url`
 * (mode "url"). `server` is the name the MCP server is configured under, the only origin shown; `title` is what the
 * server calls the request (empty when it gives none), shown as text only, so a server cannot pass for another tool.
 */
export interface ElicitationRequest { requestId: string; server: string; title: string; message: string; url?: string; fields: ElicitationField[] }

/** Something the session's agent planned to do later on its own, once the tool call that plans it went through. */
export type ScheduleChange =
  | { kind: 'wakeup'; seconds: number } | { kind: 'wakeup_stop' }
  | { kind: 'cron'; cron: string; recurring: boolean } | { kind: 'cron_delete' };

/** The tab a claude-in-chrome call worked on, as its result tells it, and the screenshot the call took there, if any. */
export interface ChromeSight { url: string; title: string; picture?: ImageUpload }

/** The tools `claude --chrome` gives, on the user's own Chrome (shared/browser.ts CHROME_SERVER). */
const CHROME_TOOL = /^mcp__claude-in-chrome__/;

/** The longest prompt suggestion kept: Claude Code predicts a short message, a field's worth at most. */
const MAX_SUGGESTION = 2000;
const SPENT_KEPT = 500;
const SENT_MESSAGES_KEPT = 200;

/**
 * What starts a command the field runs in the session's folder without Claude nor any permission (shell mode): a
 * suggestion starting with it is dropped, as Tab would write it there and Enter run it.
 */
const SHELL_PREFIX = '!';

/**
 * What a claude-in-chrome result says of the tab it worked on (checked with 2.1.318): its text ends with a "Tab Context"
 * that names the tab ("- Executed on tabId: N") among the group's (`• tabId N: "<title>" ("<url>")`); a screenshot comes
 * as an image block. Null for a call on no tab (a closed one), or a tab still blank.
 */
export function chromeSight(content: unknown): ChromeSight | null {
  const blocks = asArray(content).map(asJson);
  const text = blocks.filter((block) => block.type === 'text').map((block) => asString(block.text)).join('\n');
  const tab = /Executed on tabId: (\d+)/.exec(text)?.[1];
  if (!tab) return null;
  const line = new RegExp(`tabId ${tab}: "(.*)" \\("(.*)"\\)\\s*$`, 'm').exec(text);
  if (!line?.[2]) return null;
  const picture = pictureOf(content);
  return { url: line[2], title: line[1], ...(picture ? { picture } : {}) };
}

/** What a session on an agent says of a picture its agent made (server/workers/acp-session.ts), when it is well formed. */
export function generatedOf(value: unknown): GeneratedPicture | undefined {
  const generated = asJson(value);
  if (!isWorkerCli(generated.by)) return undefined;
  const width = asNumber(generated.width);
  const height = asNumber(generated.height);
  return { by: generated.by, prompt: asString(generated.prompt), ...(width > 0 && height > 0 ? { width, height } : {}) };
}

/** The first picture of a tool result (an image block in base64 of a type the thread shows), or null. */
export function pictureOf(content: unknown): ImageUpload | null {
  const image = asArray(content).map(asJson).map((block) => asJson(block.source)).find((source) => source.type === 'base64' && asString(source.data));
  const mediaType = asString(image?.media_type);
  return image && Object.hasOwn(IMAGE_EXTENSIONS, mediaType) ? { mediaType: mediaType as ImageType, data: asString(image.data) } : null;
}

/**
 * A turn stopped by the usage limit: when the limit resets, in milliseconds (null when no rate limit event told it),
 * and which window ran out.
 */
export interface LimitHit { resetsAt: number | null; kind: 'five_hour' | 'weekly' | 'other' }

/** What a turn stopped by the usage limit ends with ("You've hit your 5-hour limit · resets 7pm (Europe/Paris)", 2.1.319). */
const LIMIT_TEXT = /hit your .*limit/i;
/** What a limit hit says when no rejecting rate limit event came before it. */
const NO_LIMIT: LimitHit = Object.freeze({ resetsAt: null, kind: 'other' });

/** The window a rate limit event names (rate_limit_info.rateLimitType). */
function limitKind(type: string): LimitHit['kind'] {
  if (type === 'five_hour') return 'five_hour';
  return type.startsWith('seven_day') ? 'weekly' : 'other';
}

/** The Agent call that first started a sub-agent, and the sub-agent's type. */
export interface AgentLaunch { call: string; type: string; description?: string }

/**
 * One conversation's tokens by model, kept by its session across processes: `totals` as the last result's modelUsage
 * said them (null: resumed, nothing remembered), `counted` from the message_delta events since.
 */
export interface Tally { totals: Map<string, Tokens> | null; counted: Map<string, Tokens> }
export const newTally = (resumed: boolean): Tally => ({ totals: resumed ? null : new Map(), counted: new Map() });

export interface NormalizerOptions {
  emit: (event: OfficeEvent) => void;
  onFile?: (file: string) => void;
  onCommand?: (command: string) => void;
  onInit: (info: InitInfo) => void;
  onCommands: (commands: SlashCommand[]) => void;
  /** the options an agent offers the session now (ACP configOptions, server/workers/acp-session.ts) */
  onOptions?: (options: WorkerOption[]) => void;
  onQuota: (quota: Quota) => void;
  /**
   * what an answer cost in dollars, once per answer (sub-agents' too), and the model that gave it; `uncounted`: the
   * model has no price and none was said, so the dollars miss it
   */
  onSpend?: (dollars: number, model: string, uncounted?: true) => void;
  /**
   * true: the account's assistant messages hold no final counts (OpenRouter, DeepSeek), so answers are counted once finished, at
   * their message_delta, and at each result for what only its modelUsage tells
   */
  settles?: () => boolean;
  /** the conversation's totals so far (left out: a new conversation) */
  tally?: Tally;
  /** the tokens an agent says its turn used (input plus output), when it says them */
  onTurnTokens?: (tokens: number) => void;
  /**
   * each answer of the session's own agent (sub-agents left out), once: the request it answered, for the prompt cache
   * (shared/cache.ts); `reset` when a compaction came before it
   */
  onAnswer?: (request: CacheRequest, reset?: 'compact') => void;
  /** Claude Code started compacting the conversation (it ends with a compact event) */
  onCompacting?: () => void;
  onResult: (result: TurnResult) => void;
  /** why Claude Code does not serve fast mode (undefined: it does), told at the start and at each turn's end */
  onFastMode?: (blocked: string | undefined) => void;
  onRequest: (request: ToolRequest) => void;
  /** an MCP server asks the user something (an elicitation): left out, it is refused, which Claude Code takes as a cancel */
  onElicitation?: (request: ElicitationRequest) => void;
  /** Claude Code withdrew a request (it will not wait for the answer any more) */
  onCancel: (requestId: string) => void;
  /** the text of a message still being written, so far (it then arrives whole as a `say` event) */
  onPartial: (who: string, text: string) => void;
  /** files Claude sent the user (SendUserFile, see claude-process.ts): their paths as Claude Code checked them */
  onFiles?: (who: string, caption: string, files: readonly { path: string; size: number; image: boolean }[], display: string, generated?: GeneratedPicture) => void;
  /** stores a picture a Read call gave back and returns its name; left out, the thread only says the call gave nothing to show */
  saveImage?: (image: ImageUpload) => string;
  /**
   * a page Claude published with its Artifact tool: its claude.ai address, the local HTML file it came from, and the local
   * files it loads by the path it names them with (its own files, and the assets uploaded to it as "_blob/<id>")
   */
  onArtifact?: (who: string, artifact: { url: string; path: string; title: string; files: Record<string, string> }) => void;
  /** how full the context is: `used` as of the session's own agent's last answer, `max` the model's window (from a turn's end) */
  onContext?: (context: { used?: number; max?: number }) => void;
  /** where Remote Control is at, once turned on (system/bridge_state: "ready", "connected", "failed"…) */
  onRemoteState?: (state: string) => void;
  /** the commands running in the background now, sub-agents left out (they come as hire and leave events) */
  onBackground?: (tasks: BackgroundTask[]) => void;
  /** a /loop wake-up or a cron job planned or cancelled (ScheduleWakeup, CronCreate, CronDelete) */
  onSchedule?: (change: ScheduleChange) => void;
  /** a claude-in-chrome call worked on a page of the user's own Chrome (see chromeSight) */
  onChrome?: (sight: ChromeSight) => void;
  /** the next message Claude Code predicts the user will send, after a turn (claude --prompt-suggestions) */
  onSuggestion?: (suggestion: string) => void;
  /** the turn stopped on the usage limit: told once per turn, from the answer's error or the result's text */
  onLimitHit?: (hit: LimitHit) => void;
  /** the name of the session a SendMessage call goes to: its `to` is a name, or a socket address when answering one */
  peerName?: (address: string) => string;
  /** how a sub-agent was launched, by its agentId: one woken up again may come from an earlier process of the conversation */
  agentLaunch?: (agentId: string) => AgentLaunch | null;
  /** the session's folder, where the Artifact tool's relative paths start */
  cwd?: string;
  /** time source, replaceable in tests */
  now?: () => number;
}

export class Normalizer {
  private whoOfTool = new Map<string, string>(); // tool call id -> who made it
  private reported = new Set<string>();
  /** the answers whose cost was told */
  private spent = new Set<string>();
  /** the answer being streamed by each writer, as its message_start gave it (accounts that `settles`) */
  private streaming = new Map<string, Json>();
  private tally: Tally;
  /** every sub-agent called, gone or not */
  private hired = new Set<string>();
  /** the text being written, by who writes it */
  private writing = new Map<string, string>();
  /** SendUserFile calls waiting for their result (what they sent comes with it), with how Claude asked them shown: 'render', 'attach' or '' */
  private sending = new Map<string, string>();
  /** Artifact calls publishing a page or uploading assets, waiting for their result (the address comes with it): their input */
  private publishing = new Map<string, Record<string, unknown>>();
  /** the same through the claude-artifacts MCP server, whose result is its JSON as text */
  private publishingMcp = new Map<string, Record<string, unknown>>();
  /** the local files of each artifact so far, by its address: what a later publish of its page leaves out is kept there */
  private artifactFiles = new Map<string, Map<string, string>>();
  /** the tool of each call waiting for its result, which says what it gave back (server/actions.ts) */
  private toolOf = new Map<string, string>();
  /** Edit, MultiEdit and Write calls waiting for their result, which holds their diff: the tool, by call id */
  private editing = new Map<string, string>();
  /** claude-in-chrome calls waiting for their result, which tells the page they worked on */
  private inChrome = new Set<string>();
  /** ScheduleWakeup, CronCreate and CronDelete calls waiting for their result, by tool call id */
  private scheduling = new Map<string, ScheduleChange>();
  /** the Task call of each sub-agent, by the id Claude Code gives its task (agentId, in the call's result) */
  private agentTasks = new Map<string, string>();
  /** what each SendMessage call said: a sub-agent it wakes up again works on it */
  private sentMessages = new Map<string, string>();
  /** the Task call of each sub-agent woken up again, by the SendMessage call that woke it up */
  private revived = new Map<string, string>();
  /** sub-agents currently working (called, not yet gone) */
  readonly present = new Set<string>();
  /** the last rate limit event's reset time (ms) and window */
  private lastLimit: LimitHit = NO_LIMIT;
  /** the limit was already told for the turn under way */
  private limitTold = false;
  /** Claude refused the account's sign-in in the turn under way */
  private signInRefused = false;
  /** the session's own agent's answers already told (onAnswer) */
  private answered = new Set<string>();
  /** when the session's own agent was last given something to answer (a message, a tool result), until its next answer */
  private askedAt: number | null = null;
  /** the session's own agent answered since the last result */
  private answeredInTurn = false;
  /** a compaction happened since its last answer */
  private compacted = false;

  private options: NormalizerOptions;

  constructor(options: NormalizerOptions) {
    this.options = options;
    this.tally = options.tally ?? newTally(false);
  }

  private now() { return (this.options.now ?? Date.now)(); }

  /** A message of the user's went to Claude Code now: the next answer's request is taken to start here. */
  prompted() { this.askedAt = this.now(); }

  /** Handles one line of the stream. Returns the id of a control request that must be refused (unknown kind), else null. */
  handle(message: Json): string | null {
    switch (message.type) {
      case 'system': this.system(message); break;
      case 'assistant': this.assistant(message); break;
      case 'user': this.user(message); break;
      case 'stream_event': this.partial(message); break;
      case 'result': {
        // a turn started by another session's message: Claude Code only says so here, at its end
        const origin = asJson(message.origin);
        // one of this session's sub-agents writes like another session (signed with its type, "general-purpose"), with
        // its task's id as senderTaskId (transcripts of 2.1.302): its hand-back repeats its report, its other messages
        // (how far it got) are marked as its own
        const body = asString(origin.body);
        const senderTask = asString(origin.senderTaskId);
        if (origin.kind === 'peer' && body.trim() && !isSubagentHandback(body)) {
          this.options.emit({
            k: 'peer', from: asString(origin.name) || st.normalizer.peerUnknown, text: body.slice(0, 20000),
            ...(senderTask ? { subagent: this.agentTasks.get(senderTask) ?? senderTask } : {}),
          });
        }
        // the window of the model that answered (Claude Code tells it per model at a turn's end)
        const windows = Object.values(asJson(message.modelUsage)).map((usage) => asNumber(asJson(usage).contextWindow)).filter(Boolean);
        if (windows.length) this.options.onContext?.({ max: Math.max(...windows) });
        // `limit`: an ACP agent at its own quota (server/workers/acp-session.ts), whatever its words
        if (message.is_error && (LIMIT_TEXT.test(asString(message.result)) || message.limit === true)) this.tellLimit();
        this.limitTold = false;
        const signedOut = message.is_error === true && (this.signInRefused || message.api_error_status === 401);
        this.signInRefused = false;
        const answered = this.answeredInTurn;
        // what was given to answer was answered (or was a command with no request): a turn Claude Code starts next is its own.
        // After an answer, what is still asked was sent once the turn's last answer: it keeps its time.
        if (!this.answeredInTurn) this.askedAt = null;
        this.answeredInTurn = false;
        this.tellFastMode(message);
        // before the turn is told over, so that its cost is whole
        this.settle(asJson(message.modelUsage));
        this.options.onResult({
          ok: !message.is_error && message.subtype === 'success', text: asString(message.result), ms: asNumber(message.duration_ms),
          ...(answered ? { answered: true as const } : {}), ...(signedOut ? { signedOut: true as const } : {}),
        });
        break;
      }
      case 'rate_limit_event': {
        const info = asJson(message.rate_limit_info);
        const resetsAt = asNumber(info.resetsAt);
        this.lastLimit = info.status === 'rejected'
          ? { resetsAt: resetsAt ? (resetsAt < 1e12 ? resetsAt * 1000 : resetsAt) : null, kind: limitKind(asString(info.rateLimitType)) }
          : NO_LIMIT;
        const windows = Object.entries(asJson(asJson(message.rate_limit_info).unifiedWindows)).map(([name, raw]) => {
          const window = asJson(raw);
          return { name, utilization: asNumber(window.utilization), resetsAt: asNumber(window.resetsAt) || null };
        });
        const quota = quotaOf(windows);
        if (quota) this.options.onQuota(quota);
        break;
      }
      case 'agent_usage': {
        // an ACP agent's meter (server/workers/acp-session.ts): its context as it says it, and what it spent
        const used = asNumber(message.used);
        const max = asNumber(message.size);
        if (used || max) this.options.onContext?.({ ...(used ? { used } : {}), ...(max ? { max } : {}) });
        const dollars = asNumber(message.cost_usd);
        if (dollars > 0) this.options.onSpend?.(dollars, asString(message.model));
        if (isJson(message.tokens)) this.options.onSpend?.(costOf(asString(message.model), { ...NO_TOKENS, ...message.tokens }, false, Date.now()), asString(message.model));
        const turnTokens = asNumber(message.turn_input) + asNumber(message.turn_output);
        if (turnTokens > 0) this.options.onTurnTokens?.(turnTokens);
        break;
      }
      case 'prompt_suggestion': {
        const suggestion = asString(message.suggestion).trim();
        if (suggestion && !suggestion.startsWith(SHELL_PREFIX)) this.options.onSuggestion?.(suggestion.slice(0, MAX_SUGGESTION));
        break;
      }
      case 'control_request': return this.controlRequest(message);
      case 'control_cancel_request': this.options.onCancel(asString(message.request_id)); break;
    }
    return null;
  }

  private controlRequest(message: Json): string | null {
    const requestId = asString(message.request_id);
    const request = asJson(message.request);
    if (request.subtype === 'elicitation' && this.options.onElicitation) {
      this.options.onElicitation(parseElicitation(requestId, request));
      return null;
    }
    if (request.subtype !== 'can_use_tool') return requestId;
    this.options.onRequest({
      requestId,
      who: this.whoOfTool.get(asString(request.tool_use_id)) ?? 'chef',
      tool: asString(request.tool_name),
      input: asJson(request.input) as Record<string, unknown>,
      suggestions: asArray(request.permission_suggestions).map(asJson).filter((s) => s.type === 'addRules'),
      cause: permissionCause(request),
      ...(asString(request.tool_use_id) ? { callId: asString(request.tool_use_id) } : {}),
    });
    return null;
  }

  /** A chunk of a message being written (--include-partial-messages): only text is passed on, thinking is not shown. */
  private partial(message: Json) {
    const who = asString(message.parent_tool_use_id) || 'chef';
    const event = asJson(message.event);
    this.streamed(who, event);
    if (event.type === 'content_block_start') this.writing.delete(who);
    const delta = asJson(event.delta);
    if (event.type !== 'content_block_delta' || delta.type !== 'text_delta') return;
    const text = (this.writing.get(who) ?? '') + asString(delta.text);
    this.writing.set(who, text);
    this.options.onPartial(who, text);
  }

  /** message_start names the answer being written, message_delta says what it used. */
  private streamed(who: string, event: Json) {
    if (!this.options.settles?.()) return;
    if (event.type === 'message_start') this.streaming.set(who, asJson(event.message));
    const answer = this.streaming.get(who);
    const id = asString(answer?.id);
    if (event.type !== 'message_delta' || !answer || !id || this.spent.has(id)) return;
    this.markSpent(id);
    const usage: Json = { ...asJson(answer.usage), ...Object.fromEntries(Object.entries(asJson(event.usage)).filter(([, value]) => value !== null)) };
    // a split of zeros (message_start's) would hide the cache writes message_delta counts
    const split = asJson(usage.cache_creation);
    const splitSaid = asNumber(split.ephemeral_5m_input_tokens) + asNumber(split.ephemeral_1h_input_tokens) > 0;
    const model = asString(answer.model);
    const { tokens } = answerUsage(splitSaid ? usage : { ...usage, cache_creation: undefined });
    this.tally.counted.set(model, addTokens(this.tally.counted.get(model) ?? NO_TOKENS, tokens));
    // with a key of the user's own at the provider, `cost` is only OpenRouter's fee
    this.charge(model, tokens, usage.is_byok === true ? undefined : usage.cost);
  }

  /**
   * A result's modelUsage has all the conversation used since it started, sub-agents included (their answers get no
   * message_delta): for an account that `settles`, what it adds since the last one and was not counted is counted now.
   */
  private settle(modelUsage: Json) {
    const now = Object.entries(modelUsage).map(([model, used]) => [model, modelTokens(asJson(used))] as const);
    if (!now.length) return;
    const before = this.tally.totals;
    const counted = [...this.tally.counted];
    this.tally.totals = new Map([...(before ?? []), ...now]);
    this.tally.counted.clear();
    // resumed with nothing remembered: the old turns cannot be told apart, so none of it is counted
    if (!before || !this.options.settles?.()) return;
    const left = new Map(now.map(([model, tokens]) => [model, tokensSince(tokens, before.get(model))]));
    for (const [model, tokens] of counted) takeOff(left, model, tokens);
    for (const [model, tokens] of left) if (totalTokens(tokens)) this.charge(model.replace(CONTEXT_TAIL, ''), tokens);
  }

  /** Tells what tokens cost: the price the provider `said`, else the list price. */
  private charge(model: string, tokens: Tokens, said?: unknown) {
    if (typeof said === 'number' && Number.isFinite(said) && said >= 0) {
      this.options.onSpend?.(said, model);
      return;
    }
    const unpriced = !!model && model !== '<synthetic>' && !isPriced(model);
    this.options.onSpend?.(costOf(model, tokens, false, Date.now()), model, unpriced || undefined);
  }

  private markSpent(id: string) {
    this.spent.add(id);
    if (this.spent.size > SPENT_KEPT) this.spent.delete(this.spent.values().next().value as string);
  }

  /** fast_mode_state of an init or a result: 'on' serves; 'cooldown' after a rate limit; 'off' with its reason. */
  private tellFastMode(message: Json) {
    const state = asString(message.fast_mode_state);
    if (!state) return;
    this.options.onFastMode?.(state === 'on' ? undefined : state === 'cooldown' ? state : asString(message.fast_mode_disabled_reason) || 'unknown');
  }

  private system(message: Json) {
    switch (message.subtype) {
      case 'init':
        this.options.onInit({
          model: asString(message.model),
          commands: asArray(message.slash_commands).filter((name): name is string => typeof name === 'string'),
          socket: asString(message.messaging_socket_path),
          conversationId: asString(message.session_id),
          version: asString(message.claude_code_version),
        });
        this.tellFastMode(message);
        this.options.emit({ k: 'init', model: asString(message.model) });
        break;
      case 'status':
        if (message.status === 'compacting') this.options.onCompacting?.();
        break;
      case 'compact_boundary': {
        const metadata = asJson(message.compact_metadata);
        const after = asNumber(metadata.post_tokens);
        this.options.emit({ k: 'compact', auto: metadata.trigger === 'auto', before: asNumber(metadata.pre_tokens), after });
        this.compacted = true;
        if (after) this.options.onContext?.({ used: after });
        break;
      }
      case 'bridge_state':
        this.options.onRemoteState?.(asString(message.state));
        break;
      case 'background_tasks_changed':
        // the whole list each time (fixtures/bash-background.jsonl, 2.1.304)
        this.options.onBackground?.(asArray(message.tasks).map(asJson).filter((task) => asString(task.task_id) && !asString(task.task_type).includes('agent'))
          .map((task) => backgroundTask(task)));
        break;
      case 'agent_touched':
        for (const touched of asArray(message.paths)) this.options.onFile?.(asString(touched));
        break;
      case 'options_changed':
        this.options.onOptions?.(storedOptions(message.options));
        break;
      case 'commands_changed':
        this.options.onCommands(asArray(message.commands).map(asJson).filter((c) => asString(c.name)).map((c) => ({
          name: asString(c.name), description: cut(c.description, 200) || undefined, argumentHint: asString(c.argumentHint) || undefined,
        })));
        break;
      case 'task_started': {
        // a sub-agent woken up again by a SendMessage call, after its end or after the process that launched it
        // stopped: its messages carry the id of the Agent call that first started it, its end the id of the SendMessage
        // call (fixtures/subagent-revived.jsonl, 2.1.303)
        const via = asString(message.tool_use_id);
        if (message.task_type !== 'local_agent' || !this.sentMessages.has(via)) break;
        const agentId = asString(message.task_id);
        const launch = this.options.agentLaunch?.(agentId) ?? null;
        const call = this.agentTasks.get(agentId) ?? launch?.call;
        if (!call || this.present.has(call)) break;
        this.revived.set(via, call);
        this.agentTasks.set(agentId, call);
        this.hire(call, launch?.type ?? '', asString(message.description), this.sentMessages.get(via) ?? '');
        break;
      }
      case 'task_progress': {
        // a workflow's agents: Claude Code streams none of their messages, only how each one stands, all of them in
        // each progress (fixtures/workflow.jsonl, 2.1.322; a big workflow's rows lose their agentId and previews)
        const call = asString(message.tool_use_id);
        for (const row of asArray(message.workflow_progress).map(asJson)) {
          if (row.type === 'workflow_agent' && call && asNumber(row.index)) this.workflowAgent(`${call}:${asNumber(row.index)}`, asString(message.summary), row);
        }
        break;
      }
      case 'task_notification': {
        // the end of a task, sub-agents included (in the background or not, it comes before the Task call's result).
        // The report is in handback_report when the sub-agent handed it back; the summary then only says so.
        const raw = asString(message.tool_use_id);
        const id = this.revived.get(raw) ?? raw;
        if (!id || !message.status) break;
        // a workflow's end: the agents it still listed as working will not say more (stopped, or it failed)
        for (const agent of [...this.present].filter((each) => each.startsWith(`${raw}:`))) this.leave(agent, message.status === 'completed');
        const report = asString(asJson(message.handback_report).text) || asString(message.summary);
        if (report.trim() && this.present.has(id) && !this.reported.has(id)) {
          this.reported.add(id);
          this.options.emit({ k: 'report', who: id, text: report.slice(0, 20000) });
        }
        this.leave(id, message.status === 'completed', asJson(message.usage));
        break;
      }
    }
  }

  private hire(id: string, type: string, task: string, prompt: string, workflow?: string) {
    this.present.add(id);
    this.hired.add(id);
    const title = cut(task || type, 48);
    this.options.emit({ k: 'hire', id, type, name: title, task: title, prompt: cut(prompt, 2000), ...(workflow === undefined ? {} : { workflow: cut(workflow, 90) }) });
  }

  /** One agent of a workflow, as its row stands: hired when first listed, gone once done or failed, with its result. */
  private workflowAgent(id: string, workflow: string, row: Json) {
    // ponytail: an agent the workflow runs again after a failure (same index) stays failed; re-hire it if retries show up
    if (!this.hired.has(id)) this.hire(id, asString(row.agentType), asString(row.label), asString(row.promptPreview), workflow);
    if ((row.state !== 'done' && row.state !== 'error') || !this.present.has(id)) return;
    const report = asString(row.resultPreview) || asString(row.error);
    if (report.trim() && !this.reported.has(id)) {
      this.reported.add(id);
      this.options.emit({ k: 'report', who: id, text: report.slice(0, 20000) });
    }
    this.leave(id, row.state === 'done', { total_tokens: row.tokens, tool_uses: row.toolCalls, duration_ms: row.durationMs });
  }

  /** Claude Code repeats an answer's usage on each of its blocks: it is counted once, by the answer's id. */
  private spend(answer: Json, usage: Json) {
    const id = asString(answer.id);
    if (this.options.settles?.() || !this.options.onSpend || !id || !Object.keys(usage).length || this.spent.has(id)) return;
    this.markSpent(id);
    this.charge(asString(answer.model), answerUsage(usage).tokens);
  }

  /**
   * An answer of the session's own agent, told once by its id: its request was sent at the last input before it (a
   * message, a tool result), else when the answer came (a turn Claude Code started by itself).
   */
  private answer(answer: Json, usage: Json) {
    const id = asString(answer.id);
    const model = asString(answer.model);
    if (!this.options.onAnswer || !id || !model || model === '<synthetic>' || !Object.keys(usage).length || this.answered.has(id)) return;
    this.answered.add(id);
    if (this.answered.size > TRAIL_IDS) this.answered.delete(this.answered.values().next().value as string);
    this.answeredInTurn = true;
    const at = this.askedAt ?? this.now();
    const reset = this.compacted ? 'compact' as const : undefined;
    this.askedAt = null;
    this.compacted = false;
    const { tokens, fast } = answerUsage(usage);
    this.options.onAnswer(cacheRequest(model, tokens, at, fast), reset);
  }

  private leave(id: string, ok: boolean, usage: Json = {}) {
    if (!this.present.delete(id)) return;
    this.writing.delete(id);
    this.options.emit({ k: 'leave', who: id, ok, tokens: asNumber(usage.total_tokens), tools: asNumber(usage.tool_uses), ms: asNumber(usage.duration_ms) });
  }

  /** Tells the turn stopped on the usage limit, once per turn. */
  private tellLimit() {
    if (this.limitTold) return;
    this.limitTold = true;
    this.options.onLimitHit?.(this.lastLimit);
    this.lastLimit = NO_LIMIT;
  }

  private assistant(message: Json) {
    const who = asString(message.parent_tool_use_id) || 'chef';
    if (who === 'chef' && message.error === 'rate_limit' && LIMIT_TEXT.test(textOf(asJson(message.message).content))) this.tellLimit();
    if (who === 'chef' && message.error === 'authentication_failed') this.signInRefused = true;
    // what this answer was given to read is the context as it stands (cache included); a sub-agent has its own
    const usage = asJson(asJson(message.message).usage);
    this.spend(asJson(message.message), usage);
    if (who === 'chef') this.answer(asJson(message.message), usage);
    if (who === 'chef' && Object.keys(usage).length) {
      const used = asNumber(usage.input_tokens) + asNumber(usage.cache_creation_input_tokens) + asNumber(usage.cache_read_input_tokens) + asNumber(usage.output_tokens);
      if (used) this.options.onContext?.({ used });
    }
    for (const block of asArray(asJson(message.message).content).map(asJson)) {
      if (block.type === 'thinking') {
        this.options.emit({ k: 'think', who });
      } else if (block.type === 'text' && asString(block.text).trim()) {
        this.options.emit({ k: 'say', who, text: asString(block.text) });
      } else if (block.type === 'tool_use') {
        this.toolUse(who, block);
      }
    }
  }

  private toolUse(who: string, block: Json) {
    const id = asString(block.id);
    const name = asString(block.name);
    const input = asJson(block.input) as Record<string, unknown>;
    // how a sub-agent hands its report back: the report itself comes with its end
    if (name === 'SubagentHandback') return;
    const file = asString(input.file_path) || asString(input.notebook_path);
    if (file) this.options.onFile?.(file);
    if (name === 'Bash') this.options.onCommand?.(asString(input.command));
    this.whoOfTool.set(id, who);
    this.toolOf.set(id, name);
    // the files are shown with the call's result, no action line
    if (name === 'SendUserFile') { this.sending.set(id, asString(input.display)); return; }
    const schedule = who === 'chef' ? scheduleOf(name, input) : null;
    if (schedule) this.scheduling.set(id, schedule);
    // a page or an asset upload, not a read, list or delete
    if (name === 'Artifact' && (input.action ?? 'publish') === 'publish' && (input.file_path || input.file_paths)) this.publishing.set(id, input);
    if (ARTIFACT_MCP.test(name)) this.publishingMcp.set(id, input);
    if (DIFF_TOOLS.has(name)) this.editing.set(id, name);
    if (CHROME_TOOL.test(name)) this.inChrome.add(id);
    if (name === 'Agent' || name === 'Task') {
      this.hire(id, asString(input.subagent_type), asString(input.description), asString(input.prompt));
    } else if (name === 'TodoWrite' && who === 'chef') {
      const items: PlanItem[] = asArray(input.todos).map(asJson).map((todo) => ({
        text: cut(todo.content ?? todo.activeForm, 90),
        status: todo.status === 'completed' ? 'completed' : todo.status === 'in_progress' ? 'in_progress' : 'pending',
      }));
      this.options.emit({ k: 'plan', items });
    } else if (name === 'SendMessage') {
      const to = asString(input.to);
      const recipient = this.options.peerName?.(to) ?? to;
      this.sentMessages.set(id, asString(input.message));
      if (this.sentMessages.size > SENT_MESSAGES_KEPT) this.sentMessages.delete(this.sentMessages.keys().next().value as string);
      this.options.emit({ k: 'act', who, id, tool: name, detail: cut(st.normalizer.sentTo(recipient || st.normalizer.recipientUnknown, asString(input.summary) || asString(input.message)), 160) });
    } else {
      this.options.emit({ k: 'act', who, id, tool: name, detail: actDetail(name, input, st.normalizer.searchIn) });
    }
  }

  private user(message: Json) {
    // a tool result for the session's own agent: its next request is sent now
    if (!message.parent_tool_use_id && asArray(asJson(message.message).content).some((block) => asJson(block).type === 'tool_result')) this.askedAt = this.now();
    for (const block of asArray(asJson(message.message).content).map(asJson)) {
      if (block.type !== 'tool_result') continue;
      const id = asString(block.tool_use_id);
      const who = this.whoOfTool.get(id);
      if (who === undefined) continue;
      this.whoOfTool.delete(id);
      const tool = this.toolOf.get(id) ?? '';
      this.toolOf.delete(id);
      const display = this.sending.get(id);
      if (display !== undefined) {
        this.sending.delete(id);
        const result = asJson(message.tool_use_result);
        const files = asArray(result.attachments).map(asJson).filter((file) => asString(file.path) && file.pathValidated !== false)
          .map((file) => ({ path: asString(file.path), size: asNumber(file.size), image: file.isImage === true }));
        if (files.length) this.options.onFiles?.(who, asString(result.caption), files, display, generatedOf(result.generated));
        continue;
      }
      const schedule = this.scheduling.get(id);
      if (schedule) {
        this.scheduling.delete(id);
        if (!block.is_error) this.options.onSchedule?.(schedule);
      }
      const viaMcp = this.publishingMcp.get(id);
      if (viaMcp) {
        this.publishingMcp.delete(id);
        if (!block.is_error) this.publishedMcp(who, viaMcp, textOf(block.content));
      }
      const publish = this.publishing.get(id);
      if (publish) {
        this.publishing.delete(id);
        if (!block.is_error) this.published(who, publish, asJson(message.tool_use_result));
      }
      const edited = this.editing.get(id);
      if (edited) {
        this.editing.delete(id);
        const diff = block.is_error ? null : fileDiff(edited, asJson(message.tool_use_result), this.options.cwd);
        if (diff) this.options.emit({ k: 'diff', who, id, diff });
      }
      if (this.inChrome.delete(id)) {
        const sight = chromeSight(block.content);
        if (sight) this.options.onChrome?.(sight);
      }
      if (this.present.has(id)) {
        // a sub-agent's report comes back to the main agent as the tool result of the Task call
        const result = asJson(message.tool_use_result);
        if (asString(result.agentId)) this.agentTasks.set(asString(result.agentId), id);
        // except for one sent to the background (or elsewhere): that result is a placeholder, and the sub-agent goes on
        // working until its task_notification
        if (result.status === 'async_launched' || result.status === 'remote_launched') {
          this.whoOfTool.set(id, who);
          this.toolOf.set(id, tool);
          continue;
        }
        if (!this.reported.has(id)) {
          const text = asString(asJson(result.handbackReport).text) || textOf(block.content);
          if (text.trim()) { this.reported.add(id); this.options.emit({ k: 'report', who: id, text: text.slice(0, 20000) }); }
        }
        const usage = asJson(result.usage);
        this.leave(id, !block.is_error && result.status !== 'failed', Object.keys(usage).length ? usage : { total_tokens: result.totalTokens, tool_uses: result.totalToolUseCount, duration_ms: result.totalDurationMs });
        continue;
      }
      // the result of a Task call whose sub-agent already left with its task_notification
      if (this.hired.has(id)) continue;
      const picture = tool === 'Read' && this.options.saveImage ? pictureOf(block.content) : null;
      const output = picture && this.options.saveImage ? { lines: [], total: 0, image: this.options.saveImage(picture) } : toolOutput(tool, block.content, asJson(message.tool_use_result));
      this.options.emit({ k: 'act_done', who, id, ok: !block.is_error, ...(output ? { output } : {}), ...(block.quiet === true && !output ? { quiet: true as const } : {}) });
      const refusal = asArray(message.tool_result_meta).map(asJson).find((meta) => meta.id === id);
      if (refusal?.refused_by === 'rule') this.options.emit({ k: 'note', text: st.normalizer.refusedByRule(tool) });
    }
  }

  /**
   * Checked with the transcripts of 2.1.302: a page's result is { url, path, title, artifact_id, updated, … }; an upload's
   * is { written: { url }, asset_upload: { url: "/_blob/<id>", … } } for one file, { …, asset_uploads: { results: [{ file_path, url }] } } for several.
   */
  private published(who: string, input: Record<string, unknown>, result: Json) {
    if (input.asset === true) {
      const files = this.filesOf(asString(asJson(result.written).url) || asString(input.url));
      const one = asJson(result.asset_upload);
      if (asString(one.url) && asString(input.file_path)) files.set(asString(one.url).replace(/^\//, ''), asString(input.file_path));
      for (const upload of asArray(asJson(result.asset_uploads).results).map(asJson)) {
        if (asString(upload.url) && asString(upload.file_path)) files.set(asString(upload.url).replace(/^\//, ''), asString(upload.file_path));
      }
      return;
    }
    const url = asString(result.url);
    const file = asString(result.path);
    if (!ARTIFACT_URL.test(url) || !/\.html?$/i.test(file)) return;
    const files = this.filesOf(url);
    const root = path.resolve(this.options.cwd ?? '', asString(input.root));
    // `files`: a list of paths published as they are, or a map from the published path to a source (another artifact's file is left out)
    const listed: [string, unknown][] = Array.isArray(input.files)
      ? input.files.map((entry) => [asString(asJson(entry).path) || asString(entry), asString(asJson(entry).path) || asString(entry)])
      : Object.entries(asJson(input.files));
    for (const [published, source] of listed) {
      const from = typeof source === 'string' ? source : asString(asJson(source).from);
      if (source === null) files.delete(published);
      else if (published && from) files.set(published.replace(/^\.?\//, ''), path.resolve(root, from));
    }
    this.options.onArtifact?.(who, { url, path: file, title: asString(result.title).slice(0, 200), files: Object.fromEntries(files) });
  }

  /** A page published through the MCP server: its address and title; Open Space keeps a copy only of a page published from a file. */
  private publishedMcp(who: string, input: Record<string, unknown>, text: string) {
    let result: Json;
    try { result = asJson(JSON.parse(text)); } catch { return; }
    const url = asString(result.url);
    if (!ARTIFACT_URL.test(url)) return;
    const page = asArray(input.files).map(asJson).find((file) => asString(file.as) === 'index.html');
    const file = asString(page?.path);
    this.options.onArtifact?.(who, { url, path: path.isAbsolute(file) && /\.html?$/i.test(file) ? file : '', title: asString(result.title).slice(0, 200), files: {} });
  }

  private filesOf(url: string): Map<string, string> {
    let files = this.artifactFiles.get(url);
    if (!files) { files = new Map(); this.artifactFiles.set(url, files); }
    return files;
  }
}

/** One model's tokens in a result's modelUsage. */
function modelTokens(used: Json): Tokens {
  const cacheWrite1h = asNumber(used.cacheCreationEphemeral1hInputTokens);
  return {
    input: asNumber(used.inputTokens), output: asNumber(used.outputTokens), cacheRead: asNumber(used.cacheReadInputTokens),
    cacheWrite5m: Math.max(0, asNumber(used.cacheCreationInputTokens) - cacheWrite1h), cacheWrite1h,
  };
}

const KINDS = Object.keys(NO_TOKENS) as (keyof Tokens)[];

/** What a total adds to the one before; a total that went back started again from nothing. */
function tokensSince(now: Tokens, before = NO_TOKENS): Tokens {
  if (KINDS.some((kind) => now[kind] < before[kind])) return now;
  return Object.fromEntries(KINDS.map((kind) => [kind, now[kind] - before[kind]])) as unknown as Tokens;
}

/** Claude Code names the total of a long context "model[1m]", which the answers never say. */
const CONTEXT_TAIL = /\[\w+\]$/;

/** How close a total's model is to an answer's: the same, the one asked for of a dated answer, the other way round, 0. */
function closeness(total: string, answer: string): number {
  const asked = modelKey(total).replace(CONTEXT_TAIL, '');
  const given = modelKey(answer);
  if (asked === given) return Number.MAX_SAFE_INTEGER;
  if (given.startsWith(asked)) return 1 + asked.length;
  return asked.startsWith(given) ? 1 : 0;
}

/**
 * Takes an answer's counted tokens off the totals left, once: off its model's, else (a name no total matches, such as a
 * routing variant) off any, so that it is never counted twice.
 */
function takeOff(left: Map<string, Tokens>, model: string, counted: Tokens) {
  const names = [...left.keys()];
  const near = names.filter((name) => closeness(name, model) > 0).sort((a, b) => closeness(b, model) - closeness(a, model));
  const rest = { ...counted };
  for (const name of near.length ? near : names) {
    const tokens = { ...left.get(name) ?? NO_TOKENS };
    for (const kind of KINDS) {
      const taken = Math.min(tokens[kind], rest[kind]);
      tokens[kind] -= taken;
      rest[kind] -= taken;
    }
    left.set(name, tokens);
  }
}

/** The kinds Claude Code's own footer names, by task_type ("1 shell", "1 monitor"); any other type has none. */
const BACKGROUND_KINDS: Record<string, BackgroundTask['kind']> = { local_bash: 'shell', monitor_mcp: 'monitor', monitor_ws: 'monitor' };

function backgroundTask(task: Json): BackgroundTask {
  const kind = BACKGROUND_KINDS[asString(task.task_type)];
  return { id: asString(task.task_id), description: cut(task.description, 90), ...(kind ? { kind } : {}) };
}

function scheduleOf(tool: string, input: Record<string, unknown>): ScheduleChange | null {
  switch (tool) {
    case 'ScheduleWakeup': return input.stop === true ? { kind: 'wakeup_stop' } : { kind: 'wakeup', seconds: asNumber(input.delaySeconds) };
    case 'CronCreate': return { kind: 'cron', cron: asString(input.cron), recurring: input.recurring !== false };
    case 'CronDelete': return { kind: 'cron_delete' };
    default: return null;
  }
}

/** A page of claude.ai's artifacts, the only address an artifact card links to. */
const ARTIFACT_MCP = /^mcp__claude-artifacts__(?:publish_version|publish_files|edit_version)$/;
const ARTIFACT_URL = /^https:\/\/claude\.ai\/(code\/)?artifact\/[\w-]{1,100}$/;

function textOf(content: unknown): string {
  if (typeof content === 'string') return content;
  return asArray(content).map((part) => (asString(asJson(part).type) === 'text' ? asString(asJson(part).text) : '')).join('\n');
}

/** The questions of an AskUserQuestion call, or null when the input does not have the expected shape. */
export function parseQuestions(input: Record<string, unknown>): Question[] | null {
  const questions = asArray(input.questions).map(asJson).map((question) => ({
    question: asString(question.question),
    header: asString(question.header),
    multiSelect: question.multiSelect === true,
    options: asArray(question.options).map(asJson).map((option) => ({ label: asString(option.label), description: asString(option.description) })).filter((option) => option.label),
  })).filter((question) => question.question && question.options.length > 0);
  return questions.length ? questions : null;
}

/** An elicitation request as Claude Code sends it: its fields in the order the server listed them (`property_order`). */
export function parseElicitation(requestId: string, request: Json): ElicitationRequest {
  const server = asString(request.mcp_server_name);
  const properties = asJson(asJson(request.requested_schema).properties);
  const listed = asArray(request.property_order).map((name) => asString(name)).filter((name) => name in properties);
  const order = [...listed, ...Object.keys(properties).filter((name) => !listed.includes(name))];
  const fields = order.map((name) => elicitationField(name, asJson(properties[name])));
  const url = request.mode === 'url' ? asString(request.url) : '';
  return {
    requestId, server, fields,
    title: asString(request.title) || asString(request.display_name),
    message: asString(request.message),
    ...(url ? { url } : {}),
  };
}

/**
 * The values an MCP server receives for the user's answers, by field name: `answers` are keyed by the text of the
 * question each field was shown as (`questions`, in the order of `fields`). Fields left unanswered are left out.
 */
export function elicitationContent(fields: readonly ElicitationField[], questions: readonly Question[] = [], answers: Record<string, string>): Record<string, unknown> {
  return Object.fromEntries(fields.flatMap((field, index): [string, unknown][] => {
    const answer = answers[questions[index]?.question ?? '']?.trim();
    if (!answer) return [];
    if (field.kind === 'boolean') return [[field.name, answer === st.normalizer.yes]];
    if (field.kind === 'number' || field.kind === 'integer') {
      const value = Number(answer.replace(',', '.'));
      if (!Number.isFinite(value) || (field.kind === 'integer' && !Number.isInteger(value))) throw new Error(st.sessions.notANumber(field.label));
      return [[field.name, value]];
    }
    return [[field.name, answer]];
  }));
}

function elicitationField(name: string, schema: Json): ElicitationField {
  const label = asString(schema.title) || name;
  const description = asString(schema.description);
  const choices = asArray(schema.enum).map((choice) => asString(choice)).filter(Boolean);
  const titled = asArray(schema.oneOf).map(asJson).map((choice) => asString(choice.const)).filter(Boolean);
  if (choices.length || titled.length) return { name, label, description, kind: 'choice', options: choices.length ? choices : titled };
  if (schema.type === 'boolean') return { name, label, description, kind: 'boolean', options: [st.normalizer.yes, st.normalizer.no] };
  if (schema.type === 'number' || schema.type === 'integer') return { name, label, description, kind: schema.type, options: [] };
  return { name, label, description, kind: 'text', options: [] };
}

/**
 * What one rule suggested by Claude Code allows, in words. Bash rules ending in ":*" cover every command starting
 * with what comes before; a rule without content covers the whole tool.
 */
export function ruleText(rule: Json): string {
  const tool = asString(rule.toolName) || st.normalizer.thisTool;
  const content = asString(rule.ruleContent);
  if (!content) return st.normalizer.ruleWholeTool(tool);
  if (tool === 'Bash') return content.endsWith(':*') ? st.normalizer.ruleCommandsStartingWith(content.slice(0, -2).trim()) : st.normalizer.ruleCommand(content);
  return st.normalizer.ruleToolOn(tool, content);
}

const PROTECTED_FILE = /requested permissions to (?:edit|write to) (.+?),? (?:which|but it) is a sensitive file/;

/** Why Claude Code asks, in words: its own reason when it gives one, else what the request says of itself. */
export function permissionCause(request: Json): string {
  const words = st.normalizer.cause;
  const given = asString(request.decision_reason).trim();
  const file = PROTECTED_FILE.exec(given)?.[1];
  if (file) return words.protectedFile(path.basename(file));
  if (given) return words.given(cut(given, Infinity));
  if (request.decision_reason_type === 'rule') return words.askRule;
  const blocked = asString(request.blocked_path);
  return blocked ? words.path(blocked) : words.unknown;
}

/** The `ask` event shown for a request. An AskUserQuestion call with readable questions becomes a question, anything else a yes/no. */
export function describeRequest(request: ToolRequest, folder: string): AskEvent {
  const asked = describeAsk(request, folder);
  return request.callId ? { ...asked, callId: request.callId } : asked;
}

function describeAsk(request: ToolRequest, folder: string): AskEvent {
  const { requestId, who, tool, input, suggestions, cause } = request;
  const questions = tool === 'AskUserQuestion' ? parseQuestions(input) : null;
  if (questions) {
    return { k: 'ask', who, requestId, tool, detail: questions.map((question) => question.question).join('\n'), canAlways: false, questions };
  }
  const always = suggestions.flatMap((suggestion) => asArray(suggestion.rules).map(asJson)).map(ruleText);
  // "always" would add an allow rule, which the ask rule on switch_browser or keep_signed_in outweighs: it would ask again anyway
  if (ALWAYS_ASKED_TOOLS.includes(tool)) return { k: 'ask', who, requestId, tool, detail: permissionDetail(tool, input, folder), canAlways: false, ...(cause ? { cause } : {}) };
  const diff = requestDiff(tool, input, folder);
  const description = typeof input.description === 'string' ? input.description.trim() : '';
  return { k: 'ask', who, requestId, tool, detail: permissionDetail(tool, input, folder), canAlways: suggestions.length > 0, ...(always.length ? { always } : {}), ...(diff ? { diff } : {}), ...(description ? { reason: description } : {}), ...(cause ? { cause } : {}) };
}
