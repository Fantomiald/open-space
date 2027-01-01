// The triggers: what starts a session on its own, at a time (cron) or when another program calls Snowkite (webhook).
// A trigger's run is an ordinary Snowkite session, started the same way as from the page (server/flows/src/automation/triggers/), that
// stands in the server room as a robot. Shared by the server, the page and the open-space MCP server.
import { CHROME_SERVER, PLAYWRIGHT_SERVER, SHARED_SERVER } from './browser.ts';
import { isCron } from './cron.ts';
import { parseMessengerIds, type Messenger } from './messengers.ts';
import type { KeyLink } from './secrets.ts';
import { parseTriggerScript, type ScriptOutcome, type TriggerScript } from './scripts.ts';
import { TEAM_ID } from './teams.ts';
import { ACCOUNT_ID, ACCOUNTS_BROWSERS, EFFORTS, isPermissionMode, isWorkerCli, type AccountsBrowser, type Effort, type PermissionMode, type WorkerCli } from './protocol.ts';

export const TRIGGER_KINDS = ['cron', 'webhook'] as const;
export type TriggerKind = (typeof TRIGGER_KINDS)[number];

/**
 * What becomes of the sessions an automaton's run or a pipeline's agent starts with create_session: `close`, put to
 * rest once a turn of theirs ends with nothing left for the user (their place freed, a message wakes them); `hide`, the
 * same and kept out of the list and the room unless they ask something; `keep`, left as any session.
 */
export const SPAWNED_POLICIES = ['close', 'hide', 'keep'] as const;
export type SpawnedPolicy = (typeof SPAWNED_POLICIES)[number];
export const DEFAULT_SPAWNED: SpawnedPolicy = 'close';
export const UNSET_SPAWNED: SpawnedPolicy = 'keep';
export const RUN_PLACES = ['new', 'worktree', 'same'] as const;
export type RunPlace = (typeof RUN_PLACES)[number];
export const spawnedPolicyOf = (value: unknown): SpawnedPolicy | null => SPAWNED_POLICIES.find((known) => known === value) ?? null;

/** What the user (or an agent, through the MCP server) says of a trigger. */
export interface TriggerInput {
  name: string;
  /** the project's folder, inside the allowed roots (checked by the server with server/common/src/files/guard/paths.rs) */
  cwd: string;
  /** the first message of each run */
  prompt: string;
  kind: TriggerKind;
  /** five fields in local time, for a `cron` trigger ('' for a webhook) */
  cron: string;
  enabled: boolean;
  /** a role of Claude Code (.claude/agents/<role>.md of the project or of ~/.claude), run with --agent ('' : none) */
  role: string;
  /** '' : the model of the settings */
  model: string;
  /** how hard its runs think, given as --effort; '' : the settings' effort, else the model's own */
  effort: Effort | '';
  /** never bypassPermissions nor dontAsk (they are not PermissionModes) */
  permissionMode: PermissionMode;
  /** Remote Control turned on for each run (validate from the phone) */
  remote: boolean;
  /**
   * the browser of the user's accounts its runs use ('': the setting's, Preferences.accountsBrowser). Set from the page
   * or the external program, never by a session: a run on the user's Chrome would skip the yes switch_browser asks for.
   */
  browser: AccountsBrowser | '';
  /** the Claude account its runs use (AccountInfo.id, 'main' for the main one); '': the default account */
  account: string;
  /**
   * what its runs do without asking, on top of their mode: Claude Code permission rules ("Edit", "Bash(git push *)"),
   * given with --allowedTools. Set from the page or the external program, never by a session (it would widen its own rights).
   */
  allowedTools: string[];
  /**
   * the other triggers its runs may start with run_trigger, by id (a coordinator's workers, a worker's coordinator): a run
   * starts no trigger otherwise, and never creates, changes or deletes one. Set from the page or the external program,
   * never by a session (it would let a run start what the user did not chain).
   */
  mayStart: string[];
  /**
   * Whether a webhook call may pick, for its run, the model, effort and account of some agents of its pipeline (a `members`
   * list in the JSON body). Set from the page or the external program, never by a session: a call could otherwise move a
   * run onto another account or a costlier model. Off by default; a trigger saved before: off.
   */
  launchChoices: boolean;
  team: string;
  /** a webhook trigger's runs that work at once, 1 to MAX_HOOK_RUNS; absent: DEFAULT_HOOK_RUNS. A cron trigger has one. */
  atOnce?: number;
  /** where each run works: a session of its own in the folder (absent), one in a worktree of its own, or always the same session */
  runIn?: Exclude<RunPlace, 'new'>;
  /** the bots (shared/messengers.ts) told what its runs wait for, the files they send, and with `notifyDone` when they finish */
  messengers: string[];
  notifyDone: boolean;
  /** a run is stopped once it has spent this much, in dollars at list prices (0: no cap) */
  maxCost: number;
  /** a run is stopped after this many minutes (0: no cap) */
  maxMinutes: number;
  catchUp: boolean;
  /** turns itself off once a run of it starts (a one-off task at a set time); a trigger saved before: false */
  once: boolean;
  /** what becomes of the sessions its runs start with create_session (a trigger saved before: close) */
  spawned: SpawnedPolicy;
  /**
   * what its runs start without, to start lighter. It only turns things off, so it needs no folder trust and a session
   * may set it through the MCP server, unlike allowedTools and browser.
   */
  restrict: TriggerRestrict;
  /**
   * the agent its runs work on instead of Claude Code (shared/providers.ts), over ACP; absent: Claude. On an agent, the
   * role's file is read as text, and effort, restrict, remote and the user's Chrome do not apply.
   */
  provider?: WorkerCli;
  /**
   * a command Snowkite runs when it fires (shared/scripts.ts): a condition of the run, or with `only` the whole run.
   * Written by the user from the computer, never by a session, a bot or another program.
   */
  script?: TriggerScript;
}

/**
 * What a trigger's runs start without, merged into their --settings (server/coding/src/claude/process/ restrictionSettings):
 * every key turns something off, none turns anything on.
 */
export interface TriggerRestrict {
  /** plugins turned off, as "name@marketplace"; ALL_PLUGINS for every plugin the user's Claude Code settings turn on */
  plugins: string[];
  /** MCP servers turned off, by name (never one Snowkite gives its sessions itself: isOwnServer) */
  mcpServers: string[];
  /** CLAUDE.md files not loaded when a run starts: absolute paths or globs, as claudeMdExcludes takes them */
  claudeMd: string[];
  /** skills turned off, by name (skillOverrides "off"): personal, project, bundled and claude.ai ones; a plugin's go with its plugin */
  skills: string[];
  /** Claude Code built-in tools its runs start without, by exact name (--disallowedTools); left out when there is none */
  tools?: string[];
  /** auto memory off */
  autoMemoryOff: boolean;
}

/** A trigger as kept: its input, its id, and for a webhook its token (the page shows it in the URL; the MCP server never). */
export interface Trigger extends TriggerInput {
  id: string;
  token: string;
  createdAt: number;
}

export const RUN_SOURCES = ['cron', 'webhook', 'manual', 'agent', 'test', 'catchUp'] as const;
export type TriggerRunSource = (typeof RUN_SOURCES)[number];

/**
 * Whether a firing started a session, waits its turn (a webhook trigger's runs all busy), was cancelled while waiting,
 * was skipped (a cron trigger's previous run still works, or the queue is full), or failed (the reason in `error`).
 * `seat`: it waits for a place among the live sessions, all taken (server/flows/src/automation/triggers/seats.rs). `script`: its script runs.
 */
export const RUN_OUTCOMES = ['started', 'queued', 'seat', 'script', 'cancelled', 'skipped', 'failed', 'missed'] as const;
export type TriggerRunOutcome = (typeof RUN_OUTCOMES)[number];

export const RUN_ENDS = ['succeeded', 'errored', 'limited', 'capped', 'unfinished'] as const;
export type RunEnd = (typeof RUN_ENDS)[number];
export const isBadEnd = (end: RunEnd) => end !== 'succeeded';

/** One firing of a trigger. `at`: when it was asked for. `sessionId`: the session it started, when it did. */
export interface TriggerRun {
  id: string;
  triggerId: string;
  at: number;
  source: TriggerRunSource;
  outcome: TriggerRunOutcome;
  sessionId?: string;
  error?: string;
  end?: RunEnd;
  told?: boolean;
  /** while it waits for a place (`seat`): how many live sessions there may be, all taken */
  places?: number;
  /** what the run of a script-only trigger gave */
  script?: ScriptOutcome;
  /** how many firings in a row this one stands for, each with nothing to do */
  times?: number;
}

/**
 * Who changed or deleted a trigger: a session or a bot's agent (by name), the external program, the user in the page,
 * or the page putting an older version back (`restore`).
 */
export type TriggerAuthor = { kind: 'session' | 'messenger'; name: string } | { kind: 'external' | 'page' | 'restore' };

/** A trigger as it was before a change made outside the page (or a restore), newest first in its history. */
export interface TriggerVersion { at: number; by: TriggerAuthor; input: TriggerInput }

/** A trigger deleted lately, restorable; the page never gets its token (the server keeps it, so its webhook address stays). */
export interface DeletedTrigger { at: number; by: TriggerAuthor; trigger: Omit<Trigger, 'token'> }

/** The versions kept by trigger, and the deleted triggers kept, all together. */
export const KEPT_VERSIONS = 10;
export const KEPT_DELETED = 10;

/** The fields a trigger may leave out (absent: the default), compared like the others. */
const OPTIONAL_FIELDS: (keyof TriggerInput)[] = ['provider', 'script', 'atOnce', 'runIn'];

/** The fields of two versions that differ, `enabled` aside (turning a trigger on or off is no new version). */
export function changedFields(before: TriggerInput, after: TriggerInput): (keyof TriggerInput)[] {
  return [...(Object.keys(DEFAULT_TRIGGER) as (keyof TriggerInput)[]), ...OPTIONAL_FIELDS].filter((key) => key !== 'enabled' && JSON.stringify(before[key]) !== JSON.stringify(after[key]));
}

const AUTHOR_KINDS = ['session', 'messenger', 'external', 'page', 'restore'] as const;

/** An author from the file; null when it does not fit. */
export function parseAuthor(raw: unknown): TriggerAuthor | null {
  if (!isRecord(raw)) return null;
  const kind = AUTHOR_KINDS.find((known) => known === raw.kind);
  if (!kind) return null;
  if (kind !== 'session' && kind !== 'messenger') return { kind };
  return typeof raw.name === 'string' ? { kind, name: raw.name.slice(0, MAX_TRIGGER_NAME) } : null;
}

/** What a session started by a trigger keeps of it (SessionInfo.trigger): its robot's colour and its link back. */
export interface TriggerTag { id: string; name: string; role?: string }

/** What the page is told: the triggers, the last firings (newest first), and the open-space MCP access for other programs. */
export interface TriggersState {
  triggers: Trigger[];
  runs: TriggerRun[];
  /** the bots of the chat apps (their tokens never leave the server) */
  messengers: Messenger[];
  /** the names of each trigger's keys, by trigger id (their values never leave the server) */
  keys: Record<string, string[]>;
  /** the saved keys linked to each trigger, by trigger id */
  links: Record<string, KeyLink[]>;
  /** the project of each trigger, whose saved keys it may be linked to, by trigger id; empty without a vault */
  projects: Record<string, string>;
  /** the address webhooks are posted to, without the trigger's id and token: http://127.0.0.1:<port>/hooks */
  hookBase: string;
  /** the port that only answers webhooks, for a tunnel to point at (null when it could not be opened) */
  hooksPort: number | null;
  /** the MCP address another program of this computer uses, with its key; null while that access is off */
  externalMcp: string | null;
  /** the versions each trigger had before a change made outside the page, by trigger id, newest first */
  history: Record<string, TriggerVersion[]>;
  /** the triggers deleted lately, newest first */
  deleted: DeletedTrigger[];
}

export const NO_TRIGGERS: TriggersState = { triggers: [], runs: [], messengers: [], keys: {}, links: {}, projects: {}, hookBase: '', hooksPort: null, externalMcp: null, history: {}, deleted: [] };

export const MAX_TRIGGERS = 200;
export const MAX_TRIGGER_NAME = 60;
export const MAX_TRIGGER_PROMPT = 20_000;
/** The firings kept, all triggers together. */
export const KEPT_RUNS = 100;
/** The runs of a webhook trigger that work at once (one call, one session) unless it says otherwise; the calls beyond wait their turn. */
export const DEFAULT_HOOK_RUNS = 3;
export const MAX_HOOK_RUNS = 20;
/** The calls a webhook trigger keeps waiting; one more is skipped. */
export const MAX_QUEUED = 20;
/** The largest webhook body taken; a bigger one is refused (413). */
export const MAX_HOOK_BODY = 64 * 1024;

export const TRIGGER_ID = /^[a-z0-9]{8,32}$/;
/** A role's name as Claude Code names its file: letters, digits, "-", "_", "." (nothing that leaves the folder). */
export const ROLE_NAME = /^[\w][\w.-]{0,63}$/;
/** A Claude Code permission rule: a tool, and what it applies to between brackets. */
export const ALLOW_RULE = /^[A-Za-z][\w-]{0,99}(\([^()\n]{1,200}\))?$/;
export const MAX_ALLOW_RULES = 40;
/** The highest caps a trigger takes: a run's dollars and minutes. */
export const MAX_RUN_COST = 1000;
export const MAX_RUN_MINUTES = 24 * 60;

/** Ready-made sets of rules the page offers; the rules stay editable one by one. */
export const ALLOW_PRESETS = {
  read: ['Read', 'Grep', 'Glob'],
  edit: ['Edit', 'Write'],
  test: ['Bash(npm test *)', 'Bash(npm run *)'],
  commit: ['Bash(git add *)', 'Bash(git commit *)'],
  push: ['Bash(git push *)'],
  pullRequest: ['Bash(gh pr create *)'],
} as const satisfies Record<string, readonly string[]>;
export type AllowPreset = keyof typeof ALLOW_PRESETS;

/** The rules from a list or from text (one per line or separated by commas), without repeats; null when one does not fit. */
export function parseAllowRules(raw: unknown): string[] | null {
  const items = Array.isArray(raw) ? raw : typeof raw === 'string' ? raw.split(/\n|,(?![^(]*\))/) : null;
  if (!items) return null;
  const rules = [...new Set(items.map((item) => (typeof item === 'string' ? item.trim() : '')).filter(Boolean))];
  return rules.length <= MAX_ALLOW_RULES && rules.every((rule) => ALLOW_RULE.test(rule)) ? rules : null;
}

/** A model of Claude Code: an alias, a full id, or a local model's "name:tag" (an Ollama or LM Studio account). */
const MODEL_NAME = /^[A-Za-z0-9][A-Za-z0-9._:[\]-]{0,79}$/;
/** A model of another agent: its own ids, such as "provider/model" or "name:tag". */
const AGENT_MODEL_NAME = /^[A-Za-z0-9][A-Za-z0-9._:/@[\]-]{0,79}$/;

export const NO_RESTRICT: TriggerRestrict = { plugins: [], mcpServers: [], claudeMd: [], skills: [], autoMemoryOff: false };
/** In TriggerRestrict.plugins: every plugin turned on in the user's ~/.claude/settings.json, read when a run starts. */
export const ALL_PLUGINS = '*';
/** The most names a restriction list takes. */
export const MAX_RESTRICTED = 50;
const PLUGIN_NAME = /^\w[\w.-]{0,99}@\w[\w.-]{0,99}$/;
/** An MCP server's name: "jira", "plugin:ecc:chrome-devtools", "claude.ai Gmail". */
const SERVER_NAME = /^[\w.:@-](?:[\w .:@-]{0,98}[\w.:@-])?$/;
/** A CLAUDE.md to leave out: an absolute path or glob, or a glob of any folder ("**\/CLAUDE.md"), on one line. */
const CLAUDE_MD = /^(?:\/|[A-Za-z]:[\\/]|\*\*\/)\P{Cc}{1,499}$/u;
/** A skill's name as Claude Code lists it: "deploy", or with its namespace, "anthropic-skills:pdf". */
const SKILL_NAME = /^\w[\w.-]{0,99}(?::\w[\w.-]{0,99})?$/;

/** A built-in tool's name ("Workflow"): no rule ("Bash(rm *)"), glob, list nor MCP tool. */
const TOOL_NAME = /^[A-Z][A-Za-z0-9]{0,99}$/;

/** The MCP servers Snowkite gives its sessions itself (its own, their browsers, their testers'): a run needs them. */
export const isOwnServer = (name: string) => [MCP_SERVER_NAME, PLAYWRIGHT_SERVER, SHARED_SERVER, CHROME_SERVER].includes(name) || /^tester-(browser|shared)-\d+$/.test(name);

/** Whether a restriction turns anything off. */
export const isRestricted = (restrict: TriggerRestrict) => restrict.plugins.length + restrict.mcpServers.length + restrict.claudeMd.length + restrict.skills.length + (restrict.tools?.length ?? 0) > 0 || restrict.autoMemoryOff;

/**
 * A trigger's restrictions from outside, over `base` for a key left out; the error's key when one does not fit: an
 * unknown key, a wrong type, a name empty, malformed or too long, too many names, a server of Snowkite's own.
 */
export function parseRestrict(raw: unknown, base: TriggerRestrict = NO_RESTRICT): TriggerRestrict | 'restrict' | 'ownServer' {
  if (!isRecord(raw) || Object.keys(raw).some((key) => key !== 'tools' && !Object.hasOwn(NO_RESTRICT, key))) return 'restrict';
  const list = (key: 'plugins' | 'mcpServers' | 'claudeMd' | 'skills' | 'tools', fits: (name: string) => boolean): string[] | null => {
    const given = raw[key];
    if (given === undefined) return base[key] ?? [];
    if (!Array.isArray(given) || given.length > MAX_RESTRICTED || !given.every((name) => typeof name === 'string' && fits(name))) return null;
    return [...new Set(given as string[])];
  };
  const plugins = list('plugins', (name) => name === ALL_PLUGINS || PLUGIN_NAME.test(name));
  const mcpServers = list('mcpServers', (name) => SERVER_NAME.test(name));
  const claudeMd = list('claudeMd', (name) => CLAUDE_MD.test(name));
  const skills = list('skills', (name) => SKILL_NAME.test(name));
  const tools = list('tools', (name) => TOOL_NAME.test(name));
  const autoMemoryOff = raw.autoMemoryOff === undefined ? base.autoMemoryOff : raw.autoMemoryOff;
  if (!plugins || !mcpServers || !claudeMd || !skills || !tools || typeof autoMemoryOff !== 'boolean') return 'restrict';
  if (mcpServers.some(isOwnServer)) return 'ownServer';
  return { plugins, mcpServers, claudeMd, skills, autoMemoryOff, ...(tools.length ? { tools } : {}) };
}

export const DEFAULT_TRIGGER: TriggerInput = {
  name: '', cwd: '', prompt: '', kind: 'cron', cron: '0 8 * * 1-5', enabled: true, role: '', model: '', effort: '', permissionMode: 'auto', remote: true, browser: '', account: '', allowedTools: [], mayStart: [], launchChoices: false, team: '', messengers: [], notifyDone: true, maxCost: 0, maxMinutes: 0, catchUp: false, once: false, spawned: DEFAULT_SPAWNED, restrict: NO_RESTRICT,
};

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

/** Trigger ids from outside, without repeats (whether each names a trigger is the server's to check); null when one does not fit. */
function parseTriggerIds(raw: unknown): string[] | null {
  if (!Array.isArray(raw) || raw.length > MAX_TRIGGERS || !raw.every((id) => typeof id === 'string' && TRIGGER_ID.test(id))) return null;
  return [...new Set(raw as string[])];
}

/**
 * A trigger's input from outside (the page, the MCP server, the file), over `base` for what is left out: null with the
 * reason's key when something does not fit. The folder is checked against the roots by the server, not here.
 */
export function parseTriggerInput(raw: unknown, base: TriggerInput = DEFAULT_TRIGGER): { input: TriggerInput } | { error: TriggerError } {
  if (!isRecord(raw)) return { error: 'invalid' };
  const text = (key: string, fallback: string, max: number) => (typeof raw[key] === 'string' ? (raw[key] as string).trim().slice(0, max) : fallback);
  const flag = (key: string, fallback: boolean) => (typeof raw[key] === 'boolean' ? (raw[key] as boolean) : fallback);
  // a cap given as text ("2.5") is taken too; anything else, or below zero, leaves it as it was
  const cap = (key: string, fallback: number, max: number, step: number) => {
    const value = typeof raw[key] === 'string' && (raw[key] as string).trim() !== '' ? Number(raw[key]) : raw[key];
    return typeof value === 'number' && Number.isFinite(value) && value >= 0 ? Math.min(Math.round(value / step) * step, max) : fallback ?? 0;
  };
  const kind = TRIGGER_KINDS.find((known) => known === raw.kind) ?? base.kind;
  const permissionMode = raw.permissionMode === undefined ? base.permissionMode : raw.permissionMode;
  if (!isPermissionMode(permissionMode)) return { error: 'mode' };
  const allowedTools = raw.allowedTools === undefined ? base.allowedTools : parseAllowRules(raw.allowedTools);
  if (!allowedTools) return { error: 'rules' };
  // a trigger saved before mayStart starts none
  const mayStart = raw.mayStart === undefined ? base.mayStart ?? [] : parseTriggerIds(raw.mayStart);
  if (!mayStart) return { error: 'mayStart' };
  const team = raw.team === undefined ? base.team ?? '' : typeof raw.team === 'string' ? raw.team : null;
  if (team === null || (team !== '' && !TEAM_ID.test(team))) return { error: 'team' };
  const messengers = raw.messengers === undefined ? base.messengers : parseMessengerIds(raw.messengers);
  if (!messengers) return { error: 'invalid' };
  // a trigger saved before efforts runs at the settings' one
  const effort = raw.effort === undefined ? base.effort ?? '' : raw.effort;
  if (effort !== '' && !(EFFORTS as readonly unknown[]).includes(effort)) return { error: 'effort' };
  // a trigger saved before restrictions has none
  const restrict = raw.restrict === undefined ? base.restrict ?? NO_RESTRICT : parseRestrict(raw.restrict, base.restrict ?? NO_RESTRICT);
  if (typeof restrict === 'string') return { error: restrict };
  const provider = raw.provider === undefined ? base.provider : providerOf(raw.provider);
  if (provider === null) return { error: 'invalid' };
  const script = scriptOf(raw.script, base.script);
  if (script === null) return { error: 'script' };
  const atOnce = atOnceOf(raw.atOnce, base.atOnce);
  const place = RUN_PLACES.find((known) => known === raw.runIn) ?? base.runIn ?? 'new';
  const input: TriggerInput = {
    name: text('name', base.name, MAX_TRIGGER_NAME),
    cwd: text('cwd', base.cwd, 1000),
    prompt: typeof raw.prompt === 'string' ? raw.prompt.slice(0, MAX_TRIGGER_PROMPT) : base.prompt,
    kind,
    cron: kind === 'webhook' ? '' : text('cron', base.cron || DEFAULT_TRIGGER.cron, 100).replace(/\s+/g, ' '),
    enabled: flag('enabled', base.enabled),
    role: text('role', base.role, 64),
    model: text('model', base.model, 80),
    effort: effort as Effort | '',
    permissionMode,
    remote: flag('remote', base.remote),
    browser: ACCOUNTS_BROWSERS.find((known) => known === raw.browser) ?? (raw.browser === '' ? '' : base.browser ?? ''),
    account: typeof raw.account === 'string' && (raw.account === 'main' || ACCOUNT_ID.test(raw.account)) ? raw.account : base.account ?? '',
    allowedTools,
    mayStart,
    launchChoices: flag('launchChoices', base.launchChoices ?? false),
    team,
    messengers,
    notifyDone: flag('notifyDone', base.notifyDone),
    maxCost: cap('maxCost', base.maxCost, MAX_RUN_COST, 0.01),
    maxMinutes: cap('maxMinutes', base.maxMinutes, MAX_RUN_MINUTES, 1),
    catchUp: flag('catchUp', base.catchUp ?? false),
    once: flag('once', base.once ?? false),
    spawned: spawnedPolicyOf(raw.spawned) ?? base.spawned ?? DEFAULT_SPAWNED,
    restrict,
    ...(provider ? { provider } : {}),
    ...(script ? { script } : {}),
    ...(atOnce ? { atOnce } : {}),
    ...(place !== 'new' ? { runIn: place } : {}),
  };
  if (!input.name) return { error: 'name' };
  if (!input.cwd && !input.team) return { error: 'folder' };
  // a script run alone starts no agent: it needs no first message, and a pipeline would be one
  if (input.script?.only && input.team) return { error: 'script' };
  if (!input.prompt.trim() && !input.script?.only) return { error: 'prompt' };
  if (input.kind === 'cron' && !isCron(input.cron)) return { error: 'cron' };
  if (input.role && !ROLE_NAME.test(input.role)) return { error: 'role' };
  if (input.model && !(input.provider ? AGENT_MODEL_NAME : MODEL_NAME).test(input.model)) return { error: 'model' };
  return { input };
}

/** A webhook trigger's runs at once from outside, a number or text holding one, kept within bounds; else `kept`. */
function atOnceOf(raw: unknown, kept: number | undefined): number | undefined {
  const value = typeof raw === 'string' && raw.trim() !== '' ? Number(raw) : raw;
  return typeof value === 'number' && Number.isFinite(value) ? Math.min(Math.max(Math.round(value), 1), MAX_HOOK_RUNS) : kept;
}

/** A trigger's script from outside: left out, `kept`; null removes it; null back when it does not fit. */
function scriptOf(raw: unknown, kept: TriggerScript | undefined): TriggerScript | undefined | null {
  if (raw === undefined) return kept;
  return raw === null ? undefined : parseTriggerScript(raw);
}

/**
 * The agent a run works on from outside: '' or "claude" for Claude Code (undefined), an agent of shared/providers.ts, or
 * null when it names none.
 */
export function providerOf(raw: unknown): WorkerCli | undefined | null {
  if (raw === undefined || raw === null || raw === '' || raw === 'claude') return undefined;
  return isWorkerCli(raw) ? raw : null;
}

/**
 * What the start of one run may change of its trigger, for that run only (run_trigger): its model, its effort and the
 * agent it works on ("claude" for Claude Code). The trigger stays as it is, so a coordinator picks each worker run's
 * model without changing the trigger, which a run never does.
 */
export interface RunTune { model?: string; effort?: Effort; provider?: WorkerCli | 'claude' }

/**
 * A run's model, effort and agent from outside, the trigger's for one left out or empty; the error's key when one does
 * not fit. With no agent named, the trigger's may be one: its model is checked as an agent's.
 */
export function parseRunTune(raw: { model?: unknown; effort?: unknown; provider?: unknown }): RunTune | 'model' | 'effort' | 'invalid' {
  const model = raw.model === undefined ? '' : typeof raw.model === 'string' ? raw.model.trim() : null;
  const provider = raw.provider === undefined || raw.provider === '' ? undefined : raw.provider === 'claude' ? 'claude' : providerOf(raw.provider);
  if (provider === null) return 'invalid';
  if (model === null || (model && !(provider === 'claude' ? MODEL_NAME : AGENT_MODEL_NAME).test(model))) return 'model';
  const effort = raw.effort ?? '';
  if (effort !== '' && !(EFFORTS as readonly unknown[]).includes(effort)) return 'effort';
  return { ...(model ? { model } : {}), ...(effort ? { effort: effort as Effort } : {}), ...(provider ? { provider } : {}) };
}

/** A trigger with a run's own choices over it: "claude" puts the run back on Claude Code. */
export function tunedTrigger<T extends TriggerInput>(trigger: T, tune: RunTune): T {
  const { provider, ...rest } = tune;
  const tuned = { ...trigger, ...rest };
  if (provider === 'claude') { const { provider: _dropped, ...onClaude } = tuned; return onClaude as T; }
  return provider ? { ...tuned, provider } : tuned;
}

export type TriggerError = 'invalid' | 'name' | 'folder' | 'prompt' | 'cron' | 'role' | 'model' | 'effort' | 'mode' | 'rules' | 'mayStart' | 'team' | 'restrict' | 'ownServer' | 'script' | 'unknown' | 'tooMany';

/** The input part of a trigger (to edit it). */
export const inputOf = ({ id: _id, token: _token, createdAt: _createdAt, ...input }: Trigger): TriggerInput => input;

/**
 * The public address of the webhooks (Preferences.hooksAddress) as typed: '' (none), or an http(s) address without
 * query, fragment or trailing slash; null when it is not one.
 */
export function hooksAddressOf(value: string): string | null {
  const typed = value.trim();
  if (!typed) return '';
  if (typed.length > 300 || !/^https?:\/\//i.test(typed)) return null;
  try {
    const url = new URL(typed);
    return url.search || url.hash || url.username || url.password ? null : `${url.origin}${url.pathname.replace(/\/+$/, '')}`;
  } catch { return null; }
}

/** The webhook address of a trigger. */
export const hookUrl = (base: string, trigger: Pick<Trigger, 'id' | 'token'>) => `${base}/${trigger.id}/${trigger.token}`;

/** The last firing of each trigger, by trigger id. */
export function lastRuns(runs: readonly TriggerRun[]): Map<string, TriggerRun> {
  const last = new Map<string, TriggerRun>();
  for (const run of runs) if (!last.has(run.triggerId) || last.get(run.triggerId)!.at < run.at) last.set(run.triggerId, run);
  return last;
}

/** The name of Snowkite's own MCP server in a configuration: its tools are mcp__open-space__<tool> (server/src/mcp/). */
export const MCP_SERVER_NAME = 'open-space';
/** The open-space tool a session switches its browser with: Claude Code always asks the user before it runs (claude-process.ts). */
export const SWITCH_BROWSER = 'switch_browser';
export const SWITCH_BROWSER_TOOL = `mcp__${MCP_SERVER_NAME}__${SWITCH_BROWSER}`;
/** The open-space tool a session adds a site to the shared browser's kept ones with (Preferences.keptSites): asked like switch_browser. */
export const KEEP_SIGNED_IN = 'keep_signed_in';
export const KEEP_SIGNED_IN_TOOL = `mcp__${MCP_SERVER_NAME}__${KEEP_SIGNED_IN}`;
export const WITH_APPROVAL = 'with_approval';
export const WITH_APPROVAL_TOOL = `mcp__${MCP_SERVER_NAME}__${WITH_APPROVAL}`;
/** The open-space tool a session asks for the Mac's apps with: the yes only counts when given in Snowkite, at the Mac (server/index.ts). */
export const USE_MAC_APPS = 'use_mac_apps';
export const USE_MAC_APPS_TOOL = `mcp__${MCP_SERVER_NAME}__${USE_MAC_APPS}`;
/** The open-space tool a session has the user sign in to a tool of the Tools page with. */
export const CONNECT_TOOL = 'connect_tool';
export const CONNECT_TOOL_TOOL = `mcp__${MCP_SERVER_NAME}__${CONNECT_TOOL}`;
export const APPROVED_TOOLS = ['run_trigger', 'launch_pipeline', 'create_trigger'] as const;
/** The open-space tools Claude Code always asks the user about, whatever the mode or the rules that allow them. */
export const ALWAYS_ASKED_TOOLS: readonly string[] = [SWITCH_BROWSER_TOOL, KEEP_SIGNED_IN_TOOL, WITH_APPROVAL_TOOL, USE_MAC_APPS_TOOL, CONNECT_TOOL_TOOL];
