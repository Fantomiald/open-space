// The filter between this computer and a machine it drives (server/machine-link.ts), which is not trusted with anything
// here. Coming in: a type not listed is nothing, what is kept is rebuilt field by field, and every id gets the machine's
// prefix, so a machine only ever names its own sessions. Going out: the prefix comes off, another's id is refused.
import { z } from 'zod';
import { OPTION_ID, storedOptions } from '../shared/agent-options.ts';
import {
  MERGE_METHODS,
  type GitCommit, type GitFile, type GitFlight, type GitOutcome, type GitRange, type GitRepo, type GitState, type PilotOptions, type PrCheck, type PrComment, type PrDetail, type PrFix, type PrPilot, type PrReviewer, type PrThread, type PrVerdict, type ReviewPoint,
} from '../shared/git.ts';
import type { MachineSnapshot } from '../shared/machines.ts';
import {
  ACCOUNTS_BROWSERS, EFFORTS, FORGES, isWorkerCli, PERMISSION_MODES,
  type AnswerVersion, type AnswerVersions, type Aside, type ConversationPlace, type Rewound, type BackgroundTask, type BranchRow, type BranchStatus, type CacheRequest, type ChromeView, type ClientMessage, type Conversation, type FileChange, type FileDiff, type FolderRepo,
  type GeneratedPicture, type GitPending, type ImageFailure, type LimitChoice, type LimitQuestion, type LoggedEvent, type MergeProblem, type ModelChoice, type OfficeEvent, type PendingItem, type PermissionPrompt,
  type PullRequestLink, type Question, type QueuedMessage, type Quota, type ResultCheck, type ResultInfo, type SentFile, type ServerMessage, type SessionCache, type SessionInfo, type SlashCommand, type SubagentInfo, type TestCount, type ToolOutput, type UploadedFile,
  type WorkerCli, type WorkerDetails, type WorkerInfo, type WorkerOption, type WorktreeInfo,
} from '../shared/protocol.ts';
import { RUN_ENDS, type TriggerRestrict } from '../shared/triggers.ts';
import { ATTACHMENT_NAME } from './attachments.ts';
import { computerMay } from './computer-scope.ts';
import { isJson, type Json } from './json.ts';
import { isLimitChoice } from './limit-question.ts';
import { MEMORY_LIMIT } from './session-log.ts';
import { DEFAULT_PREFERENCES, parsePreferences } from './settings.ts';
import { UPLOAD_ID } from './uploads.ts';

/** A message of a machine as the page gets it: `machine` on what no prefixed id says it of. */
export type FromMachine = MachineSnapshot | (Exclude<ServerMessage, { t: 'hello' | 'took' }> & { machine?: string });

/** A decision for every field of `T`: `npm run check` fails on one added without it. */
type Shape<T> = { [K in keyof T]-?: z.ZodType<T[K]> };
type Events = { [K in OfficeEvent['k']]: Shape<Omit<Extract<OfficeEvent, { k: K }>, 'k' | 'keys' | 'bundle'>> };

/**
 * A machine may send 32 MB of junk, and checking all of it stops this computer's server for as long: what is read of the
 * lists is bounded before anything is checked. One list: twice the longest log a session keeps. All the lists of one
 * message together, however they are nested: many times what a real one holds.
 */
const MAX_LIST = 2 * MEMORY_LIMIT;
const MAX_ITEMS = 50 * MAX_LIST;
/** what is left of MAX_ITEMS for the message being read (reading one is synchronous) */
let left = MAX_ITEMS;
const take = <T>(found: readonly T[]) => {
  const taken = found.slice(0, Math.min(MAX_LIST, left));
  left -= taken.length;
  return taken;
};
const items = z.custom<unknown[]>(Array.isArray).transform(take);
/** a list that must check out whole, as far as it is read */
const array = <T>(shape: z.ZodType<T>) => items.pipe(z.array(shape));

const str = z.string(), num = z.number(), bool = z.boolean(), yes = z.literal(true), strs = array(str);
/** a field that may be left out: one that does not check out is left out too */
const may = <T>(shape: z.ZodType<T>) => shape.optional().catch(undefined);
/** what checks out of a list, the rest dropped */
const list = <T>(shape: z.ZodType<T>) => items.transform((found) => found.flatMap((item) => {
  const kept = shape.safeParse(item);
  return kept.success ? [kept.data] : [];
}));
/** links the page lets the user follow: the web's only */
const url = str.regex(/^https?:\/\//i);
/** a picture or page kept under /attachments/ */
const stored = str.regex(ATTACHMENT_NAME);
/** the entries of an object that check out, the rest dropped */
const entries = <T>(key: z.ZodType<string>, shape: z.ZodType<T>) => z.custom<Json>(isJson).transform((found) => Object.fromEntries(take(Object.keys(found)).flatMap((name) => {
  const named = key.safeParse(name), kept = shape.safeParse(found[name]);
  return named.success && kept.success ? [[named.data, kept.data] as const] : [];
})));
const cli = z.custom<WorkerCli>((value) => typeof value === 'string' && isWorkerCli(value));
const agent = z.union([z.literal('claude'), cli]);
const perCli = <T>(shape: z.ZodType<T>) => entries(str, shape) as unknown as z.ZodType<Partial<Record<WorkerCli, T>>>;
const state = z.enum(['starting', 'work', 'perm', 'wait', 'done', 'closed', 'error']);

const diff = z.object({
  path: str, created: bool, added: num, removed: num, truncated: may(yes),
  hunks: array(z.object({ oldStart: num, newStart: num, lines: strs })),
} satisfies Shape<FileDiff>);
const question = z.object({
  question: str, header: str, multiSelect: bool, hint: may(str),
  options: array(z.object({ label: str, description: str })),
} satisfies Shape<Question>);
/** an ask, without the keys of the machine's vault: this computer hands it none and saves none there */
const ask = {
  who: str, requestId: str, tool: str, detail: str, canAlways: bool, always: may(strs), questions: may(array(question)), secrets: may(strs), declinable: may(bool), diff: may(diff), reason: may(str), cause: may(str),
};
const uploaded = z.object({ id: str.regex(UPLOAD_ID), name: str, size: num } satisfies Shape<UploadedFile>);
const failure = z.object({ by: cli, cause: z.enum(['limit', 'signedOut', 'noImage', 'error']), reason: str } satisfies Shape<ImageFailure>);
const sentFile = z.object({ title: str, stored: stored.nullable().catch(null), image: bool, page: may(yes), video: may(yes), size: num } satisfies Shape<SentFile>);

const output = z.object({
  lines: strs, total: num, read: may(yes), image: may(stored), end: may(strs), tests: may(z.object({ passed: num, failed: num } satisfies Shape<TestCount>)),
} satisfies Shape<ToolOutput>);
const check = z.object({ command: str, label: may(str), status: z.enum(['passed', 'failed', 'stale', 'unseen']), output: may(output), fixed: may(yes) } satisfies Shape<ResultCheck>);
const result = z.object({ title: str, labels: strs, checks: array(check) } satisfies Shape<ResultInfo>);

const EVENTS = {
  start: { text: str, images: may(list(stored)), files: may(list(uploaded)), handoff: may(yes), quiet: may(yes) },
  init: { model: str },
  think: { who: str },
  say: { who: str, text: str, provider: may(cli), renamed: may(str), relay: may(z.object({ to: cli, failure })) },
  plan: { items: array(z.object({ text: str, status: z.enum(['pending', 'in_progress', 'completed']) })) },
  hire: { id: str, type: str, name: str, task: str, prompt: str, workflow: may(str), worker: may(cli) },
  act: { who: str, id: str, tool: str, detail: str },
  act_done: { who: str, id: str, ok: bool, quiet: may(yes), output: may(output) },
  diff: { who: str, id: str, diff },
  report: { who: str, text: str, provider: may(cli) },
  leave: { who: str, ok: bool, tokens: num, tools: num, ms: num, failure: may(failure) },
  ask: { ...ask, callId: may(str) },
  ask_done: { requestId: str, allow: bool, cancelled: may(bool) },
  end: { ok: bool, text: str, ms: num, stopped: may(bool) },
  error: { message: str },
  peer: { from: str, text: str, subagent: may(str) },
  shell: { id: str, command: str },
  shell_done: { id: str, code: num.nullable(), output: str, ms: num, byUser: may(yes) },
  files: { who: str, caption: may(str), files: list(sentFile), generated: may(z.object({ by: cli, prompt: str, width: may(num), height: may(num), run: may(str) } satisfies Shape<GeneratedPicture>)), result: may(result) },
  // `bundle` is left out: a page of a machine is the single one kept in /attachments/
  artifact: { who: str, title: str, url, stored: stored.nullable().catch(null) },
  compact: { auto: bool, before: num, after: num, idle: may(yes) },
  cleared: {},
  note: { text: str },
  branch: { what: z.enum(['moved', 'merged', 'discarded', 'kept', 'cleaned']), branch: str, base: str, behind: may(num) },
  state: { state, reason: may(str) },
  checkpoint: { n: num, turn: num, files: num, undo: may(num) },
  cut: { why: z.enum(['rewind', 'retry', 'version']), from: num, to: num, exchanges: may(num), files: may(num) },
  uncut: { of: num },
  forked: { from: str, name: str },
} satisfies Events;
const EVENT_SHAPES = new Map(Object.entries(EVENTS).map(([k, fields]) => [k, z.object({ k: z.literal(k), ...fields })]));
const event = z.unknown().transform((raw, context) => {
  const found = isJson(raw) && typeof raw.k === 'string' ? EVENT_SHAPES.get(raw.k)?.safeParse(raw) : undefined;
  if (found?.success) return found.data as unknown as OfficeEvent;
  context.addIssue({ code: 'custom' });
  return z.NEVER;
});
const logged = z.object({ seq: num, at: num, ev: event } satisfies Shape<LoggedEvent>);

const command = z.object({ name: str, description: may(str), argumentHint: may(str), aliases: may(strs) } satisfies Shape<SlashCommand>);
const quota = z.object({
  fiveHour: num.nullable(), resetsAt: num.nullable(), seenAt: may(num),
  windows: array(z.object({ name: str, utilization: num, resetsAt: num.nullable() })),
} satisfies Shape<Quota>);
/** an agent's own options (effort, speed…), bounded as those a local agent says */
const agentOptions = list(z.object({
  id: str, name: str, category: may(str), current: str, values: list(z.object({ id: str, name: str, description: may(str) })),
} satisfies Shape<WorkerOption>)).transform(storedOptions);
const optionId = str.regex(OPTION_ID);
const workerDetails = z.object({
  models: array(z.object({ id: str, name: str })), limits: array(z.object({ percent: num, windowMinutes: num, resetsAt: num })), plan: may(str), options: may(agentOptions),
} satisfies Shape<WorkerDetails>);
const signIns = perCli(z.enum(['ready', 'signedOut']));
const claude = z.object({ found: bool, version: may(str) });
const model = z.object({ value: str, label: str, description: may(str), efforts: list(z.enum(EFFORTS)), fast: may(bool) } satisfies Shape<ModelChoice>);
/** A machine's settings cut to what a user sets by hand: part of parsePreferences is quadratic, written for this computer's own page. */
function trimmed(value: unknown, room: { left: number }): unknown {
  const cut = <T>(found: readonly T[]) => {
    const taken = found.slice(0, Math.min(500, room.left));
    room.left -= taken.length;
    return taken;
  };
  if (Array.isArray(value)) return cut(value).map((each) => trimmed(each, room));
  if (!isJson(value)) return value;
  return Object.fromEntries(cut(Object.keys(value)).map((key) => [key, trimmed(value[key], room)]));
}
const cut = (raw: unknown) => trimmed(raw, { left: MAX_LIST });
const settings = (raw: unknown) => parsePreferences(cut(raw));
/**
 * The agents added there come without their command (server/device-scope.ts), which parsePreferences requires: a
 * stand-in for the reading, then none, for nothing of a machine is run here.
 */
const added = (raw: unknown) => (isJson(raw) && Array.isArray(raw.agents) ? { ...raw, agents: raw.agents.map((agent) => (isJson(agent) ? { ...agent, command: '-' } : agent)) } : raw);
const preferences = z.custom<Json>(isJson).transform((raw) => {
  const found = parsePreferences(added(cut(raw)));
  return { ...DEFAULT_PREFERENCES, ...found, ...(found.agents ? { agents: found.agents.map((agent) => ({ ...agent, command: '' })) } : {}) };
});
const claudeDefaults = z.object({ current: z.custom<Json>(isJson).transform((claudeSettings) => settings({ claude: claudeSettings }).claude ?? {}), outputStyles: strs });
const browserState = z.object({
  tabs: array(z.object({ id: str, url: str, title: str })), active: str.nullable(), format: z.enum(['desktop', 'mobile']),
  size: z.object({ width: num, height: num }).nullable(), pointer: z.object({ x: num, y: num, clicks: num }).nullable(), typing: bool, password: bool.optional(), typingChecks: num.optional(),
});
const scope = z.object({ messages: strs, preferences: strs, full: may(yes) });

/** what git and GitHub say there (shared/git.ts): the links lead to the web only */
const reviewPoint = z.object({ id: str, path: str, line: num.nullable(), text: str, root: may(str) } satisfies Shape<ReviewPoint>);
const gitFile = z.object({ path: str, status: z.enum(['modified', 'added', 'deleted', 'conflict']), added: num, removed: num, patch: str, binary: may(yes), truncated: may(yes), mine: bool, by: may(str) } satisfies Shape<GitFile>);
const gitCommit = z.object({ sha: str, subject: str, author: str, at: num, pushed: bool } satisfies Shape<GitCommit>);
const pilotOptions = z.object({ review: bool.default(true), checks: bool, comments: bool, conflicts: bool, merge: bool } satisfies Shape<PilotOptions>);
const pilotStop = z.enum(['attempts', 'budget', 'moved', 'empty', 'failed']);
const gitRepo = z.object({
  root: str, name: str, branch: str.nullable(), base: str.nullable(), onBase: bool, behind: num, unpushed: num, published: bool, remote: may(z.object({ host: str, repo: str })),
  operation: may(z.enum(['merge', 'rebase', 'cherry-pick', 'revert'])), files: list(gitFile), more: num, commits: list(gitCommit), reviewed: may(z.enum(['clean', 'fixed', 'skipped'])), options: may(pilotOptions),
  flight: may(z.object({ options: pilotOptions, step: may(z.enum(['commit', 'repair', 'review', 'fix', 'open'])), attempts: num, costUsd: num, stopped: may(pilotStop), problem: may(str) } satisfies Shape<GitFlight>)),
} satisfies Shape<GitRepo>);
const gitState = z.object({ repos: list(gitRepo), outside: strs, points: list(reviewPoint), reviewing: bool, fixing: may(yes) } satisfies Shape<GitState>);
const gitRange = z.union([z.object({ kind: z.literal('branch') }), z.object({ kind: z.enum(['commit', 'since']), sha: str })]) as z.ZodType<GitRange>;
const gitOutcome = z.union([
  z.object({ ok: yes, undo: may(str), text: may(str), title: may(str), url: may(url) }),
  z.object({ ok: z.literal(false), why: str, refused: may(z.enum(['commit', 'push'])), conflict: may(strs) }),
]) as z.ZodType<GitOutcome>;
const prThread = z.object({
  id: str, path: str, line: num.nullable(), side: z.enum(['old', 'new']), resolved: bool, outdated: may(yes), trusted: bool, url: may(url),
  comments: list(z.object({ id: num, author: str, bot: may(yes), body: str, at: num } satisfies Shape<PrComment>)),
} satisfies Shape<PrThread>);
const prDetail = z.object({
  url, number: num, host: str, repo: str, title: str, body: str, state: z.enum(['open', 'draft', 'merged', 'closed']), author: str, viewer: str, mine: bool, canWrite: bool, base: str, head: str, headSha: str,
  conflicts: bool, moved: may(yes), computing: bool, held: bool, needsReview: bool, checks: list(z.object({ name: str, state: z.enum(['success', 'failure', 'pending', 'skipped']), url: may(url), job: may(str), run: may(str), redOnBase: may(yes) } satisfies Shape<PrCheck>)),
  threads: list(prThread), reviewers: list(z.object({ login: str, state: z.enum(['approved', 'changes_requested', 'commented', 'pending']) } satisfies Shape<PrReviewer>)), methods: list(z.enum(MERGE_METHODS)),
  added: num, removed: num, files: num, root: str.nullable(), readAt: num,
} satisfies Shape<PrDetail>);
const prPilot = z.object({
  mode: z.enum(['manual', 'auto']), options: pilotOptions, attempts: num, costUsd: num, stopped: may(pilotStop), problem: may(str),
  verdicts: entries(str, z.object({ verdict: z.enum(['fix', 'ask', 'leave']), title: may(str), reason: may(str), reply: may(str), options: may(strs), heard: num } satisfies Shape<PrVerdict>)), choices: entries(str, str), busy: may(z.enum(['triage', 'review'])),
  fix: may(z.object({ status: z.enum(['working', 'ready', 'pushing']), items: strs, from: str, at: num, replies: entries(str, str), commits: may(strs), files: may(num), auto: may(yes) } satisfies Shape<PrFix>)),
  points: may(list(reviewPoint)), heads: strs, method: may(z.enum(MERGE_METHODS)), toldReady: may(str),
} satisfies Shape<PrPilot>);

/** An id a machine gave: with the prefix it must still be one (messages.ts takes 100 characters of [\w-]). */
const rawId = str.regex(/^[\w-]{1,91}$/);
const place = z.object({ conversationId: may(rawId), forkOf: may(rawId), forkAt: may(rawId), resumable: bool } satisfies Shape<ConversationPlace>);
const rewound = z.object({ cut: num, place, checkpoint: may(num) } satisfies Shape<Rewound>);
const versions = z.object({
  shown: num, list: list(z.object({ from: num, to: num, model: str, place, cut: may(num), checkpoint: may(num) } satisfies Shape<AnswerVersion>)),
} satisfies Shape<AnswerVersions>);
/** a session's browser, by its lane (shared/browser.ts browserId) */
const rawBrowserId = str.regex(/^[\w-]{1,91}(\.\d{1,2})?$/);

/** The shapes of what a machine sends, its ids given its prefix. */
function shapes(machine: string) {
  const prefix = (id: string) => `${machine}_${id}`;
  const id = rawId.transform(prefix);

  const permission = z.object(ask satisfies Shape<Omit<PermissionPrompt, 'keys'>>);
  const cacheRequest = z.object({
    at: num, model: str, fast: may(yes), read: num, write: num, uncached: num, output: num, ttl: may(z.enum(['5m', '1h'])), rebuild: may(z.enum(['idle', 'compact', 'model', 'prefix'])), rebuildUsd: may(num),
  } satisfies Shape<CacheRequest>);
  const problem = z.union([
    z.object({ kind: z.enum(['dirty', 'overlap']), count: num }), z.object({ kind: z.enum(['behind', 'stopped']) }), z.object({ kind: z.literal('elsewhere'), folder: str }), z.object({ kind: z.literal('git'), text: str }),
  ]) as z.ZodType<MergeProblem>;
  const worktree = z.object({
    branch: str, base: str, root: str, mainRoot: str, home: str, canPr: may(bool), borrowed: may(yes),
    status: may(z.object({ ahead: num, behind: num, files: num, dirty: num, head: str } satisfies Shape<BranchStatus>)),
    merge: may(z.union([z.object({ step: z.literal('asked'), retried: bool, thenOff: may(yes) }), z.object({ step: z.literal('failed'), problem, thenOff: may(yes) })])),
  } satisfies Shape<WorktreeInfo>);
  // team, trigger, hidden and spawnedBy are left out: they name things this computer does not have
  const session = z.object({
    ref: may(str), id, name: str, cwd: str, model: str, activeModel: str, forkOf: may(rawId), forkAt: may(rawId), checkpointFrom: may(num), filesMovedOn: may(yes), leftConversations: may(list(rawId)), rewound: may(rewound), versions: may(versions), claudeVersion: may(str), compacting: may(z.enum(['auto', 'manual'])), quietFrom: may(num), effort: may(z.enum(EFFORTS)),
    ultracode: may(bool), fastMode: may(bool), fastModeBlocked: may(str), permissionMode: z.enum(PERMISSION_MODES), introducedAs: may(str), tags: may(strs), suggestedTag: may(str), title: may(str), titleDraft: may(yes), named: may(yes),
    untrusted: may(bool), pending: may(list(z.object({ id: str, text: str, since: num } satisfies Shape<PendingItem>))), dismissedPending: may(strs),
    git: may(z.object({ dirty: num, unpushed: num, noUpstream: bool, branch: str } satisfies Shape<GitPending>)),
    pullRequests: may(list(z.object({
      forge: z.enum(FORGES), host: str, repo: str, number: num, url, title: str, state: z.enum(['open', 'draft', 'merged', 'closed']), base: may(str), head: may(str), checks: z.enum(['none', 'pending', 'success', 'failure']),
      review: z.enum(['approved', 'changes_requested', 'commented', 'none']), headSha: may(str), changesAt: may(str), conflicts: may(bool), watched: bool, checkedAt: num,
    } satisfies Shape<PullRequestLink>))),
    repo: may(z.object({ root: str, main: str, branch: may(str) })), firstMessage: may(str), manual: may(z.object({ tags: may(yes), section: may(yes), added: may(strs), removed: may(strs) })), autoTag: may(str), resting: may(bool),
    queued: may(list(z.object({ id: str, text: str, images: may(num), files: may(num), handoff: may(agent), relay: may(z.object({ from: agent, since: num.nullable() })), quiet: may(yes) } satisfies Shape<QueuedMessage>))),
    state, stateSince: num, busySince: may(num), remoteSession: may(str), createdAt: num, turns: num, permissions: list(permission), secrets: may(strs), inheritedSecrets: may(strs), project: may(str), spawned: may(yes),
    fromRun: may(yes), strictModes: may(yes), restWhenDone: may(yes),
    subagents: list(z.object({ id: str, name: str, type: str, task: may(str) } satisfies Shape<SubagentInfo>)),
    workers: may(list(z.object({ id: str, name: str, worker: cli, kind: z.enum(['review', 'task', 'image']), since: num } satisfies Shape<WorkerInfo>))),
    background: may(list(z.object({ id: str, description: str, kind: may(z.enum(['shell', 'monitor'])) } satisfies Shape<BackgroundTask>))),
    scheduled: may(num), pausedUntil: may(num), pausedCrons: may(num), command: str, lastMessage: str, lastWords: may(str), result: may(z.object({ text: str, turn: num })), error: may(str), turnFailed: may(yes), signedOut: may(yes),
    resumable: bool, lastSeq: num, seenSeq: may(num), unread: may(yes), conversationId: may(rawId), context: may(z.object({ used: num, max: num })), agentCostUsd: may(num),
    cache: may(z.object({ requests: list(cacheRequest), totals: z.object({ requests: num, read: num, write: num, uncached: num, output: num, rebuilds: num, rebuildUsd: num }) } satisfies Shape<SessionCache>)),
    remote: may(z.object({ url: z.union([z.literal(''), url]), state: z.enum(['connecting', 'connected', 'failed']) })),
    chrome: may(z.object({ url, title: str, at: num, picture: may(z.object({ name: stored, url: str, at: num })) } satisfies Shape<ChromeView>)),
    suggestion: may(str), accountsBrowser: may(z.enum(ACCOUNTS_BROWSERS)), account: may(str), provider: may(cli), providerConversations: may(perCli(str)),
    providerSeen: may(perCli(num) as unknown as z.ZodType<NonNullable<SessionInfo['providerSeen']>>), providerModels: may(perCli(str)), providerOptions: may(perCli(entries(optionId, optionId))), agentOptions: may(agentOptions), commands: may(list(command)),
    limitOrigin: may(z.object({ agent, backAt: may(num) })), agentLimits: may(perCli(num)), pendingHandoff: may(z.object({ from: agent, since: num.nullable() })), pendingSwitch: may(z.object({ to: agent, reason: z.enum(['limit', 'user']) })),
    accountChosen: may(yes), worktree: may(worktree), checkout: may(str), toldPlace: may(str), toldSharedBrowser: may(yes), toldChrome: may(yes), toldSecrets: may(yes), toldWorkers: may(yes), agent: may(str), runEnd: may(z.enum(RUN_ENDS)), role: may(str), allowedTools: may(strs),
    restrict: may(z.object({ plugins: strs, mcpServers: strs, claudeMd: strs, skills: strs, autoMemoryOff: bool } satisfies Shape<TriggerRestrict>)),
  } satisfies Shape<Omit<SessionInfo, 'team' | 'trigger' | 'hidden' | 'spawnedBy' | 'machine'>>).transform((found) => ({ ...found, machine }));

  const bySession = { sessionId: id };
  const servers = array(z.object({ name: str, state: z.enum(['connected', 'pending', 'failed', 'needs-auth', 'disabled']), source: z.enum(['user', 'project', 'local', 'plugin', 'claudeai', 'other']), transport: str, tools: num, error: may(str) }));
  const shares = array(z.object({ name: str, percent: num }));
  const inspection = z.union([
    z.object({ view: z.literal('mcp'), servers }),
    z.object({
      view: z.literal('context'), usage: z.object({
        model: str, used: num, max: num, autoCompactAt: num.nullable(), memoryFiles: array(z.object({ path: str, kind: str, tokens: num })),
        categories: array(z.object({ name: str, tokens: num, kind: z.enum(['used', 'deferred', 'buffer', 'free']) })),
      }),
    }),
    z.object({
      view: z.literal('usage'), report: z.object({
        plan: str, limits: array(z.object({ kind: z.enum(['session', 'weekly', 'weeklyModel', 'other']), model: may(str), percent: num, resetsAt: num.nullable() })),
        session: z.object({ costUsd: num, durationMs: num, apiMs: num, linesAdded: num, linesRemoved: num }),
        week: z.object({ requests: num, sessions: num, skills: shares, agents: shares, mcpServers: shares }).nullable(),
      }),
    }),
  ]);
  const repo = z.object({ root: str, sub: str, branch: str, branches: strs, dirty: num, merged: num } satisfies Shape<FolderRepo>);
  const branchRow = z.object({
    branch: str, folder: str.nullable(), base: str, name: may(str), conversation: may(str), at: num, head: str, ahead: num, dirty: num, merged: bool, claude: bool, inUse: may(yes),
  } satisfies Shape<BranchRow>);
  const conversation = z.object({
    id: rawId, title: str, preview: str, updatedAt: num, name: may(str), tags: may(strs), archived: may(bool), match: may(z.object({ text: str, start: num, length: num })),
  } satisfies Shape<Conversation>);
  const change = z.object({ path: str, status: z.enum(['modified', 'added', 'deleted', 'outside']), added: num, removed: num, patch: str, binary: may(yes), truncated: may(yes) } satisfies Shape<FileChange>);
  const aside = z.object({ question: str, answer: str, state: z.enum(['asking', 'answered', 'failed']), earlier: may(array(z.object({ question: str, answer: str }))) } satisfies Shape<Aside>);
  const limitQuestion = z.object({
    id, account: str, direction: z.enum(['away', 'back']), resetsAt: num.nullable(), sessions: list(id), answer: may(z.custom<LimitChoice>(isLimitChoice)), agent: may(cli),
  } satisfies Shape<LimitQuestion>);

  /** what is about no id of the machine says which machine it is */
  const here = <T extends z.ZodRawShape>(fields: T) => z.object(fields).transform((found) => ({ ...found, machine }));

  return new Map<string, z.ZodType>(Object.entries({
    session: z.object({ session }),
    forgotten: z.object(bySession),
    ev: z.object({ ...bySession, seq: num, at: num, ev: event }),
    aside: z.object({ ...bySession, aside: aside.nullable() }),
    partial: z.object({ ...bySession, who: str, text: str }),
    log: z.object({ ...bySession, events: list(logged), truncated: bool }),
    rewindPreview: z.object({ ...bySession, before: num, exchanges: num, files: strs.nullable(), why: may(str) }),
    changes: z.object({ ...bySession, changes: z.object({ files: list(change), added: num, removed: num, touched: num }) }),
    git: z.object({ ...bySession, state: gitState }),
    gitStale: z.object(bySession),
    gitFiles: z.object({ ...bySession, root: str, range: gitRange, files: list(gitFile) }),
    // the page's own request id, given back as it was
    gitDone: here({ id: str, outcome: gitOutcome }),
    pr: z.object({ ...bySession, url, detail: may(prDetail), pilot: prPilot, error: may(str) }),
    prFiles: z.object({ ...bySession, url, files: list(gitFile), error: may(str) }),
    folder: z.object({ ...bySession, folder: str, entries: list(z.object({ name: str, folder: bool })).nullable() }),
    file: z.object({
      ...bySession, outcome: z.enum(['read', 'saved', 'conflict']),
      file: z.object({ path: str, text: str.nullable(), unreadable: may(z.enum(['binary', 'tooBig', 'missing'])), version: str, size: may(num) }),
    }),
    inspection: z.object({ ...bySession, inspection }),
    browser: z.object({ ...bySession, lane: z.int().min(0).max(99), browser: browserState.nullable() }),
    terminalOutput: z.object({ terminalId: id, data: str, replay: may(bool) }),
    terminalTabs: here({ available: bool, tabs: list(z.object({ id, sessionId: id, title: str, exitCode: may(num), shell: may(z.enum(['cmd', 'powershell', 'posix'])) })) }),
    // the page's own request id, given back as it was
    terminalOpened: here({ requestId: str, terminalId: may(id), error: may(str) }),
    limitQuestions: here({ questions: list(limitQuestion) }),
    commands: here({ commands: list(command) }),
    folderCommands: here({ cwd: str, commands: list(command) }),
    models: here({ models: list(model) }),
    directories: here({ directories: strs }),
    folderInfo: here({ cwd: str, repo: repo.nullable() }),
    trustNeeded: here({ cwd: str, code: z.object({ hooks: strs, mcpServers: strs, settings: strs, instructions: bool }) }),
    conversations: here({ cwd: str, query: may(str), conversations: list(conversation) }),
    branches: here({ cwd: str, root: str, branches: list(branchRow), failed: may(strs) }),
    paths: here({ id: num, query: str, paths: list(z.object({ path: str, folder: bool })) }),
    quota: here({ quota }),
    workerStatus: here({ workers: signIns, details: may(perCli(workerDetails)), catalogFound: may(strs) }),
    claude: here({ claude }),
    preferences: here({ preferences, roots: strs, onboarded: bool, claudeDefaults }),
    toast: here({ kind: z.enum(['info', 'error']), text: str, ref: may(str) }),
    // one odd part must not cost the whole snapshot: the machine would show nothing
    hello: z.object({
      sessions: list(session), models: list(model), commands: list(command), folderCommands: entries(str, list(command)), roots: strs.catch([]), quota: quota.nullable().catch(null),
      claude: claude.catch({ found: false }), preferences: preferences.catch(DEFAULT_PREFERENCES), workerStatus: may(signIns), workerDetails: may(perCli(workerDetails)), browserAvailable: bool.catch(false),
      browsers: entries(rawBrowserId.transform(prefix), browserState), device: z.object({ scope }),
    }).transform(({ sessions, device, ...hello }) => ({ sessions, hello: { ...hello, device } })),
  }));
}

/** by machine: one at most today, a handful at worst */
const built = new Map<string, ReturnType<typeof shapes>>();

/** A message of the machine `machine` as this computer takes it; null when it gets nothing of it. Never throws. */
export function fromMachine(machine: string, raw: unknown): FromMachine | null {
  if (!isJson(raw) || typeof raw.t !== 'string') return null;
  let known = built.get(machine);
  if (!known) {
    known = shapes(machine);
    built.set(machine, known);
  }
  left = MAX_ITEMS;
  // a shape that threw, on something no one thought of, would take the whole server down
  try {
    const found = known.get(raw.t)?.safeParse(raw);
    if (!found?.success) return null;
    // `hello` becomes the machine's snapshot; every other type keeps its name
    return (raw.t === 'hello' ? { t: 'machine', id: machine, ...(found.data as object) } : { t: raw.t, ...(found.data as object) }) as FromMachine;
  } catch {
    return null;
  }
}

/**
 * A message of the page as the machine `machine` takes it: its ids without the prefix; null when one is not of that
 * machine, or when a linked computer may not send it (computer-scope.ts): nothing else leaves this computer.
 */
export function toMachine(machine: string, message: ClientMessage & { machine?: string }): ClientMessage | null {
  const { machine: named, ...rest } = message;
  if (named !== undefined && named !== machine) return null;
  const out: Record<string, unknown> = rest;
  const own = (id: unknown) => (typeof id === 'string' && id.startsWith(`${machine}_`) ? id.slice(machine.length + 1) : null);
  for (const key of ['sessionId', 'terminalId', 'questionId']) {
    if (out[key] === undefined) continue;
    const id = own(out[key]);
    if (id === null) return null;
    out[key] = id;
  }
  if (message.t === 'limitAnswer' && message.sessions) {
    const sessions = message.sessions.map(own);
    if (sessions.includes(null)) return null;
    out.sessions = sessions;
  }
  const sent = out as unknown as ClientMessage;
  return computerMay(sent) ? sent : null;
}
