// The triggers (shared/triggers.ts): kept in OFFICE_DIR/triggers.json (0600, written atomically), fired by the clock
// (cron, checked every 20 s, once per minute that matches), by a webhook (POST /hooks/<id>/<token>, server/http.ts), by
// the page ("Lancer maintenant") or by an agent through the open-space MCP server. A firing starts an ordinary session
// through the same path as the page (index.ts startSession: crew name, trust rules, Remote Control), marked with the
// trigger. A webhook trigger runs up to its `atOnce` sessions at once (DEFAULT_HOOK_RUNS when it says none), one per
// call; the calls beyond wait in a queue, kept in memory, and start as runs end or the number is raised (starting, at
// work, or waiting for a permission counts as working); a lower number stops nobody. A
// cron trigger runs one at a time: a clock or agent firing while a run of it works is skipped, the next minute will
// come; the user's own (`manual`: "Lancer maintenant", /run on Telegram) always starts, beside the run still at work,
// which then holds the clock until both are done. A pipeline's run works while somebody in the pipeline run it launched
// does, or waits for its time (an open run where nothing goes on holds nothing), and that run is ended past the trigger's caps. A minute missed while Open Space was stopped is not caught up, nor is a
// call still queued when it stopped.
// A trigger with a script (shared/scripts.ts) runs it first: the run is answered at once, as 'script', and counts as at
// work. A condition then starts the session or pipeline on 0, skips the run on NOTHING_TO_DO and fails it otherwise; a
// script run alone starts no agent, its result is the run's.
import { randomBytes } from 'node:crypto';
import { readFile, rename, writeFile } from 'node:fs/promises';
import { cronMatches, minuteOf, nextCronRun, parseCron, repeatedRun, skippedRunDue, wallMinuteOf } from '../shared/cron.ts';
import type { SessionInfo } from '../shared/protocol.ts';
import { conditionOf, MAX_SCRIPT_OUTPUT, type ScriptOutcome, type TriggerScript } from '../shared/scripts.ts';
import type { LaunchChoice } from '../shared/teams.ts';
import {
  changedFields, DEFAULT_TRIGGER, inputOf, KEPT_DELETED, KEPT_VERSIONS, parseAuthor, UNSET_SPAWNED,
  isBadEnd, KEPT_RUNS, MAX_HOOK_BODY, MAX_QUEUED, MAX_TRIGGERS, DEFAULT_HOOK_RUNS, parseTriggerInput, RUN_ENDS, RUN_OUTCOMES, RUN_SOURCES, TRIGGER_ID, tunedTrigger,
  type DeletedTrigger, type RunEnd, type RunTune, type Trigger, type TriggerAuthor, type TriggerError, type TriggerInput, type TriggerRun, type TriggerRunSource, type TriggerVersion,
} from '../shared/triggers.ts';
import { st } from './i18n/index.ts';
import { asArray, asNumber, asString, isJson } from './json.ts';
import { ScriptRefused, type RunScript, type ScriptResult } from './scripts.ts';
import { secretsMatch } from './security.ts';

const CHECK_MS = 20_000;
const ASLEEP_MS = 3 * CHECK_MS;
const CLOCK_SAVE_MS = 5 * 60_000;
const MISSED_LOOKUPS = 5000;
/** how often the queues look for a run that ended */
const DRAIN_MS = 2_000;
const BUSY: ReadonlySet<SessionInfo['state']> = new Set(['starting', 'work', 'perm']);
/** Runs of one trigger that may wait for the user's answer to their question without holding it. */
const ANSWER_WAITS = 1;
/** The end of a script's output a failed run's reason keeps: with its first line, within what a reload keeps of it. */
const ERROR_OUTPUT = 200;
/** A run that is not over yet. */
const PENDING: ReadonlySet<TriggerRun['outcome']> = new Set(['queued', 'seat', 'script']);

export const newTriggerId = () => randomBytes(8).toString('hex');
const newRunId = newTriggerId;
export const newToken = () => randomBytes(32).toString('base64url');

/**
 * The first message of a run: the trigger's prompt, then what a webhook sent, as data in a block of its own whose
 * fence carries a random word (the sender cannot close it early), never as instructions.
 */
export function runPrompt(prompt: string, payload: string | null, fence = randomBytes(6).toString('hex')): string {
  if (payload === null) return prompt;
  let body = payload.slice(0, MAX_HOOK_BODY);
  try { body = JSON.stringify(JSON.parse(body), null, 2); } catch { /* sent as text */ }
  return prompt + dataBlock(`webhook-data-${fence}`, st.prompt.webhookData, body);
}

const dataBlock = (tag: string, about: (tag: string) => string, body: string) => `\n\n${about(tag)}\n<${tag}>\n${body}\n</${tag}>`;

/** A run's first message with what its condition wrote, as data too; nothing added when it wrote nothing. */
const withOutput = (prompt: string, output: string) => (output.trim() ? prompt + dataBlock(`script-output-${randomBytes(6).toString('hex')}`, st.prompt.scriptOutput, output) : prompt);

/** Why a script failed: its time limit or its exit code, then the end of what it wrote. */
function scriptError(script: TriggerScript, { code, output, timedOut }: ScriptOutcome): string {
  const end = output.trimEnd().slice(-ERROR_OUTPUT);
  return timedOut ? [st.triggers.scriptTimedOut(script.minutes), end].filter(Boolean).join('\n') : st.triggers.scriptFailed(code, end);
}

/** Why a run did not start, in the user's words for what a script was refused. */
function reasonOf(error: unknown): string {
  if (error instanceof ScriptRefused) return error.reason === 'key' ? st.scripts.missingKey(error.key ?? '') : st.scripts.folder;
  return (error instanceof Error ? error.message : String(error)).slice(0, 300);
}

/** A run's first message, once its session has a name: that name first, as the identity only gives the trigger's. */
export const runFirstMessage = (name: string, text: string) => `${st.prompt.runName(name)}\n\n${text}`;

/** Whether a session of a previous run is still busy (`state`: its state, or null when it is gone). */
export const stillBusy = (state: SessionInfo['state'] | null) => state !== null && BUSY.has(state);

export const clockOf = (at: number) => {
  const date = new Date(at);
  const two = (value: number) => String(value).padStart(2, '0');
  return `${two(date.getDate())}/${two(date.getMonth() + 1)} ${two(date.getHours())}:${two(date.getMinutes())}`;
};

export function lastMissed(expression: string, from: number, to: number): number | null {
  const cron = parseCron(expression);
  if (!cron) return null;
  const before = minuteOf(to) * 60_000;
  let found: number | null = null;
  let at = nextCronRun(cron, from);
  for (let count = 0; at !== null && at < before && count < MISSED_LOOKUPS; count++) {
    found = at;
    at = nextCronRun(cron, at);
  }
  return found;
}

const STORED_BASE: TriggerInput = { ...DEFAULT_TRIGGER, spawned: UNSET_SPAWNED };

function parseStoredTrigger(entry: unknown): Trigger | null {
  if (!isJson(entry) || !TRIGGER_ID.test(asString(entry.id))) return null;
  const parsed = parseTriggerInput(entry, STORED_BASE);
  const token = asString(entry.token);
  return 'input' in parsed ? { ...parsed.input, id: asString(entry.id), token: token.length >= 32 ? token : newToken(), createdAt: asNumber(entry.createdAt) } : null;
}

/** The versions kept of each trigger (a file from before has none); those of a trigger neither kept nor deleted are dropped. */
function parseHistory(raw: unknown, known: ReadonlySet<string>): Map<string, TriggerVersion[]> {
  const history = new Map<string, TriggerVersion[]>();
  if (!isJson(raw)) return history;
  for (const [id, entries] of Object.entries(raw)) {
    if (!known.has(id)) continue;
    const versions = asArray(entries).flatMap((entry): TriggerVersion[] => {
      if (!isJson(entry)) return [];
      const by = parseAuthor(entry.by);
      const parsed = parseTriggerInput(entry.input, STORED_BASE);
      return by && 'input' in parsed ? [{ at: asNumber(entry.at), by, input: parsed.input }] : [];
    }).slice(0, KEPT_VERSIONS);
    if (versions.length) history.set(id, versions);
  }
  return history;
}

type KeptDeleted = Omit<DeletedTrigger, 'trigger'> & { trigger: Trigger };

function parseDeleted(raw: unknown, kept: ReadonlySet<string>): KeptDeleted[] {
  return asArray(raw).flatMap((entry): KeptDeleted[] => {
    if (!isJson(entry)) return [];
    const by = parseAuthor(entry.by);
    const trigger = parseStoredTrigger(entry.trigger);
    return by && trigger && !kept.has(trigger.id) ? [{ at: asNumber(entry.at), by, trigger }] : [];
  }).slice(0, KEPT_DELETED);
}

function parseOutcome(raw: unknown): ScriptOutcome | undefined {
  if (!isJson(raw)) return undefined;
  return { code: typeof raw.code === 'number' ? raw.code : null, ms: asNumber(raw.ms), output: asString(raw.output).slice(-MAX_SCRIPT_OUTPUT), ...(raw.timedOut === true ? { timedOut: true } : {}) };
}

function parseStored(raw: unknown): { triggers: Trigger[]; runs: TriggerRun[]; checkedAt: number; history: Map<string, TriggerVersion[]>; deleted: KeptDeleted[] } {
  if (!isJson(raw)) return { triggers: [], runs: [], checkedAt: 0, history: new Map(), deleted: [] };
  const triggers = asArray(raw.triggers).flatMap((entry) => parseStoredTrigger(entry) ?? []).slice(0, MAX_TRIGGERS);
  const ids = new Set(triggers.map((trigger) => trigger.id));
  const deleted = parseDeleted(raw.deleted, ids);
  const history = parseHistory(raw.history, new Set([...ids, ...deleted.map((entry) => entry.trigger.id)]));
  const runs = asArray(raw.runs).flatMap((entry): TriggerRun[] => {
    if (!isJson(entry) || !TRIGGER_ID.test(asString(entry.triggerId))) return [];
    const source = RUN_SOURCES.find((known) => known === entry.source);
    const outcome = RUN_OUTCOMES.find((known) => known === entry.outcome);
    if (!source || !outcome) return [];
    const sessionId = asString(entry.sessionId);
    const id = asString(entry.id);
    // the queue lived in memory, and a script ran under Atrium: a call still waiting or running when it stopped is lost
    const lost = outcome === 'queued' || outcome === 'seat' || outcome === 'script';
    const gone = outcome === 'script' ? st.triggers.scriptStopped : st.triggers.lostInQueue;
    const error = lost ? gone : asString(entry.error).slice(0, 300);
    const end = RUN_ENDS.find((known) => known === entry.end);
    const script = parseOutcome(entry.script);
    const times = asNumber(entry.times);
    return [{
      id: TRIGGER_ID.test(id) ? id : newRunId(), triggerId: asString(entry.triggerId), at: asNumber(entry.at), source, outcome: lost ? 'failed' : outcome,
      ...(/^[\w-]{1,100}$/.test(sessionId) ? { sessionId } : {}), ...(error ? { error } : {}), ...(end ? { end } : {}), ...(entry.told === true ? { told: true } : {}),
      ...(script ? { script } : {}), ...(times > 0 ? { times } : {}),
    }];
  }).slice(0, KEPT_RUNS);
  return { triggers, runs, checkedAt: asNumber(raw.checkedAt), history, deleted };
}

/**
 * Why a run that waited for a place must not start: its trigger gone, the automatons paused, or what it may do changed
 * since it fired (it would run with rights the user took back), read on the trigger as it is now with the run's own
 * choices over it (`tune`: a run_trigger's agent is the run's, not a change). A test run keeps its own mode and no rules.
 */
export function runRefusal(current: Trigger | undefined, fired: Trigger, tune: RunTune, paused: boolean): string | null {
  if (!current) return st.triggers.unknown;
  if (paused) return st.triggers.paused;
  const now = tunedTrigger(current, tune);
  const test = fired.permissionMode === 'plan' && fired.allowedTools.length === 0;
  const same = (keys: readonly (keyof Trigger)[]) => keys.every((key) => JSON.stringify(now[key]) === JSON.stringify(fired[key]));
  return same(['cwd', 'team', 'account', 'browser', 'remote', 'restrict', 'provider', 'script']) && (test || same(['permissionMode', 'allowedTools'])) ? null : st.triggers.changedWhileWaiting;
}

export interface TriggersOptions {
  file: string;
  /**
   * starts the run's session the way the page does (index.ts); throws when it cannot (folder not trusted, outside the
   * roots, no place among the live sessions within the wait limit). `onWait`: called when it waits for such a place.
   */
  start: (trigger: Trigger, prompt: string, onWait: (places: number) => void, tune: RunTune, choices: readonly LaunchChoice[]) => Promise<SessionInfo>;
  /** the state of a session, null when it is gone */
  sessionState: (sessionId: string) => SessionInfo['state'] | null;
  /** runs a trigger's script (server/scripts.ts) */
  runScript?: RunScript;
  /** the session waits only for the user's answer to a question of its own (AskUserQuestion): no permission prompt, no key */
  waitsOnAnswer?: (sessionId: string) => boolean;
  /** the real folder when it is inside the allowed roots, else null */
  allowedFolder: (cwd: string) => string | null;
  hasTeam?: (id: string) => boolean;
  paused?: () => boolean;
  sessionEnds?: () => Map<string, { end?: RunEnd; state: SessionInfo['state'] }>;
  /** the pipeline run a trigger's run launched, by its lead's session: still open or not, at work or not (Teams.isWorking), and what its sessions spent so far; null when it is gone */
  pipelineRun?: (leadSessionId: string) => { open: boolean; working: boolean; spent: number } | null;
  /** ends the pipeline run a trigger's run launched (one of the trigger's caps is past), its sessions put to rest */
  stopPipelineRun?: (leadSessionId: string) => void;
  onRunEnd?: (trigger: Trigger, run: TriggerRun) => void;
  /** a script failed and no agent started, after one that did not fail: told once, until one works again */
  onScriptFailed?: (trigger: Trigger, run: TriggerRun) => void;
  onMissed?: (trigger: Trigger, at: number, caughtUp: boolean) => void;
  /** the clock found a pipeline's trigger still held by a run under way: told once, not at each skip in a row */
  onHeld?: (trigger: Trigger) => void;
  /** the triggers or their runs changed */
  onChange: () => void;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
}

export class Triggers {
  private triggers: Trigger[] = [];
  private runs: TriggerRun[] = [];
  /** the versions each trigger had before a change made outside the page, newest first */
  private history = new Map<string, TriggerVersion[]>();
  /** the triggers deleted lately, newest first, with their token */
  private deleted: KeptDeleted[] = [];
  private readonly options: TriggersOptions;
  private readonly now: () => number;
  /** the minute each cron trigger last fired in, and that minute on the local clock */
  private readonly firedIn = new Map<string, { minute: number; wall: number }>();
  /** sessions being started, by trigger */
  private readonly firing = new Map<string, number>();
  /** the scripts at work, by their run: what stops each */
  private readonly scripts = new Map<TriggerRun, AbortController>();
  /** the webhook calls waiting their turn, by trigger, oldest first */
  private readonly queues = new Map<string, { run: TriggerRun; payload: string | null; tune: RunTune; choices: readonly LaunchChoice[] }[]>();
  private timer: NodeJS.Timeout | undefined;
  private drainTimer: NodeJS.Timeout | undefined;
  private writes: Promise<unknown> = Promise.resolve();
  private checkedAt = 0;
  private clockSavedAt = 0;

  constructor(options: TriggersOptions) {
    this.options = options;
    this.now = options.now ?? Date.now;
  }

  async load() {
    try { ({ triggers: this.triggers, runs: this.runs, checkedAt: this.checkedAt, history: this.history, deleted: this.deleted } = parseStored(JSON.parse(await readFile(this.options.file, 'utf8')))); } catch { /* none yet */ }
  }

  start() {
    this.timer = setInterval(() => this.tick(), CHECK_MS);
    this.timer.unref();
    this.drainTimer = setInterval(() => this.drain(), DRAIN_MS);
    this.drainTimer.unref();
  }

  stop() {
    clearInterval(this.timer);
    clearInterval(this.drainTimer);
    for (const stopper of this.scripts.values()) stopper.abort();
  }

  list(): Trigger[] { return this.triggers.map((trigger) => ({ ...trigger })); }
  recentRuns(): TriggerRun[] { return this.runs.map((run) => ({ ...run })); }
  get(id: string): Trigger | undefined { return this.triggers.find((trigger) => trigger.id === id); }
  versions(): Record<string, TriggerVersion[]> { return Object.fromEntries([...this.history].map(([id, versions]) => [id, versions.map((version) => ({ ...version }))])); }
  /** the triggers deleted lately, without their token */
  removed(): DeletedTrigger[] { return this.deleted.map(({ trigger: { token: _token, ...trigger }, ...entry }) => ({ ...entry, trigger })); }

  /**
   * Adds a trigger (`id` undefined) or changes one; its folder must lie in the allowed roots. Of the triggers its runs may
   * start, only the other ones that exist are kept. A change made by `by` (anyone but the user in the page) keeps the
   * version it replaces in the trigger's history, unless it only turns the trigger on or off.
   */
  async save(id: string | undefined, input: TriggerInput, by?: TriggerAuthor): Promise<{ trigger: Trigger } | { error: TriggerError }> {
    const checked = this.checked(id, input);
    if ('error' in checked) return checked;
    let trigger: Trigger;
    if (id === undefined) {
      if (this.triggers.length >= MAX_TRIGGERS) return { error: 'tooMany' };
      trigger = { ...checked.input, id: newTriggerId(), token: newToken(), createdAt: this.now() };
      this.triggers.push(trigger);
    } else {
      const index = this.triggers.findIndex((candidate) => candidate.id === id);
      if (index < 0) return { error: 'unknown' };
      const before = this.triggers[index];
      // a field left out goes back to its default: without an agent, the trigger runs on Claude again, without a script runs none, and without a number its webhook runs DEFAULT_HOOK_RUNS at once
      const kept: Trigger = { ...before };
      delete kept.provider;
      delete kept.script;
      delete kept.atOnce;
      trigger = { ...kept, ...checked.input };
      this.triggers[index] = trigger;
      if (by && changedFields(inputOf(before), inputOf(trigger)).length) this.keepVersion(id, { at: this.now(), by, input: inputOf(before) });
    }
    await this.store();
    return { trigger: { ...trigger } };
  }

  /** Puts back a version from a trigger's history, or a deleted trigger (with its id and webhook token), checked as when saved. */
  async restore(id: string, at: number): Promise<{ trigger: Trigger } | { error: TriggerError }> {
    if (this.get(id)) {
      const version = this.history.get(id)?.find((each) => each.at === at);
      if (!version) return { error: 'unknown' };
      const restored = await this.save(id, version.input, { kind: 'restore' });
      if ('trigger' in restored) {
        this.history.set(id, (this.history.get(id) ?? []).filter((each) => each !== version));
        await this.store();
      }
      return restored;
    }
    const entry = this.deleted.find((each) => each.trigger.id === id && each.at === at);
    if (!entry) return { error: 'unknown' };
    if (this.triggers.length >= MAX_TRIGGERS) return { error: 'tooMany' };
    const checked = this.checked(id, inputOf(entry.trigger));
    if ('error' in checked) return checked;
    const trigger: Trigger = { ...entry.trigger, ...checked.input };
    this.triggers.push(trigger);
    this.deleted = this.deleted.filter((each) => each !== entry);
    await this.store();
    return { trigger: { ...trigger } };
  }

  /** What a trigger says once its folder is resolved in the roots and its pipeline and the triggers it starts exist. */
  private checked(id: string | undefined, input: TriggerInput): { input: TriggerInput } | { error: TriggerError } {
    if (input.team && !this.options.hasTeam?.(input.team)) return { error: 'team' };
    const cwd = input.team ? '' : this.options.allowedFolder(input.cwd);
    if (cwd === null || (!cwd && !input.team)) return { error: 'folder' };
    const others = new Set(this.triggers.filter((trigger) => trigger.id !== id).map((trigger) => trigger.id));
    const checked = { ...input, cwd, mayStart: input.mayStart.filter((each) => others.has(each)) };
    if (!input.script) return { input: checked };
    // its own folder, else the trigger's (left empty, so that it follows it); a pipeline's trigger has none to give
    const wanted = input.script.cwd || cwd;
    const folder = wanted ? this.options.allowedFolder(wanted) : null;
    if (!folder) return { error: 'folder' };
    return { input: { ...checked, script: { ...input.script, cwd: input.script.cwd ? folder : '' } } };
  }

  private keepVersion(id: string, version: TriggerVersion) {
    this.history.set(id, [version, ...(this.history.get(id) ?? [])].slice(0, KEPT_VERSIONS));
  }

  async pauseLaunchesOf(teamId: string) {
    let changed = false;
    this.triggers = this.triggers.map((trigger) => {
      if (trigger.team !== teamId || !trigger.enabled) return trigger;
      changed = true;
      return { ...trigger, enabled: false };
    });
    if (changed) await this.store();
  }

  /** Deletes a trigger, kept among the deleted ones (restorable) along with its history; the oldest of them go for good. */
  async remove(id: string, by: TriggerAuthor = { kind: 'page' }) {
    const gone = this.get(id);
    if (!gone) return false;
    this.triggers = this.triggers.filter((trigger) => trigger !== gone);
    this.deleted = [{ at: this.now(), by, trigger: gone }, ...this.deleted.filter((entry) => entry.trigger.id !== id)].slice(0, KEPT_DELETED);
    const kept = new Set([...this.triggers, ...this.deleted.map((entry) => entry.trigger)].map((trigger) => trigger.id));
    for (const known of this.history.keys()) if (!kept.has(known)) this.history.delete(known);
    // no run may start it any more
    this.triggers = this.triggers.map((trigger) => (trigger.mayStart.includes(id) ? { ...trigger, mayStart: trigger.mayStart.filter((each) => each !== id) } : trigger));
    this.runs = this.runs.filter((run) => run.triggerId !== id);
    this.queues.delete(id);
    for (const [run, stopper] of this.scripts) if (run.triggerId === id) stopper.abort();
    await this.store();
    return true;
  }

  /** Stops a run's script, or takes a waiting call out of its queue. */
  async cancel(runId: string) {
    for (const [run, stopper] of this.scripts) {
      if (run.id !== runId) continue;
      stopper.abort();
      this.scripts.delete(run);
      run.outcome = 'cancelled';
      await this.store();
      return true;
    }
    for (const queue of this.queues.values()) {
      const index = queue.findIndex((entry) => entry.run.id === runId);
      if (index < 0) continue;
      queue.splice(index, 1)[0].run.outcome = 'cancelled';
      await this.store();
      return true;
    }
    return false;
  }

  /** The trigger a webhook names, when its token matches (constant time) and it is a webhook trigger turned on. */
  hook(id: string, token: string): Trigger | null {
    const trigger = this.get(id);
    return trigger && trigger.kind === 'webhook' && trigger.enabled && secretsMatch(trigger.token, token) ? trigger : null;
  }

  /**
   * Every cron trigger turned on whose expression matches this minute, once, as crontab does across a change of time: a
   * local minute the clock repeats runs once (a job set for every hour runs in it again), and one it skips runs at once.
   */
  tick() {
    const now = this.now();
    const minute = minuteOf(now);
    const wall = wallMinuteOf(now);
    const last = this.checkedAt;
    this.checkedAt = now;
    const asleep = !!last && now - last > ASLEEP_MS;
    if (asleep) void this.catchUp(last, now);
    else if (now - this.clockSavedAt > CLOCK_SAVE_MS) void this.store(false);
    for (const trigger of this.triggers) {
      const fired = this.firedIn.get(trigger.id);
      if (trigger.kind !== 'cron' || !trigger.enabled || fired?.minute === minute) continue;
      const cron = parseCron(trigger.cron);
      if (!cron || (fired && repeatedRun(cron, fired, { minute, wall }))) continue;
      if (!cronMatches(cron, now) && !(last && !asleep && skippedRunDue(cron, last, now))) continue;
      this.firedIn.set(trigger.id, { minute, wall });
      void this.fire(trigger.id, 'cron');
    }
  }

  /**
   * Starts a run, or queues it when a webhook trigger already works at its limit (a cron trigger's is skipped instead,
   * unless the user asked for it). `payload`: what a webhook sent. `tune`: the model and effort of this run only, over the
   * trigger's (run_trigger). `choices`: the model, effort and account a webhook call picked for some agents of the trigger's
   * pipeline, already checked (a trigger that allows them). A test run is in plan mode: the session says what it would do and changes nothing.
   */
  async fire(id: string, source: TriggerRunSource, payload: string | null = null, tune: RunTune = {}, choices: readonly LaunchChoice[] = []): Promise<TriggerRun> {
    const run: TriggerRun = { id: newRunId(), triggerId: id, at: this.now(), source, outcome: 'queued' };
    const trigger = this.get(id);
    if (!trigger) return { ...run, outcome: 'failed', error: st.triggers.unknown };
    if (this.options.paused?.()) return this.record({ ...run, outcome: 'skipped', error: st.triggers.paused });
    if (source === 'agent' && !trigger.enabled) return { ...run, outcome: 'failed', error: st.triggers.disabled };
    const queue = this.queues.get(id) ?? [];
    if (!queue.length && this.room(trigger) > 0) return this.launch(trigger, run, payload, tune, choices);
    if (trigger.kind !== 'webhook') {
      // the user's own run of a cron trigger is never turned away: it starts beside the one still at work, and counts
      // like it in room(), so the clock waits for both
      if (source === 'manual') return this.launch(trigger, run, payload, tune, choices);
      if (trigger.team && source !== 'agent' && !this.heldAlready(id)) this.options.onHeld?.(trigger);
      return this.record({ ...run, outcome: 'skipped', error: st.triggers.stillBusy });
    }
    if (queue.length >= MAX_QUEUED) return this.record({ ...run, outcome: 'skipped', error: st.triggers.queueFull });
    queue.push({ run, payload, tune, choices });
    this.queues.set(id, queue);
    return this.record(run);
  }

  /** Whether the trigger's latest run was already skipped for a run still at work. */
  private heldAlready(id: string): boolean {
    const latest = this.runs.find((run) => run.triggerId === id);
    return latest?.outcome === 'skipped' && latest.error === st.triggers.stillBusy;
  }

  /** Starts the waiting calls that now have room, oldest first; a paused trigger keeps its own waiting. */
  drain() {
    void this.watchEnds();
    if (this.options.paused?.()) return;
    for (const [id, queue] of this.queues) {
      const trigger = this.get(id);
      if (!trigger) { this.queues.delete(id); continue; }
      while (this.get(id)?.enabled && queue.length && this.room(trigger) > 0) {
        const { run, payload, tune, choices } = queue.shift()!;
        void this.launch(trigger, run, payload, tune, choices);
      }
      if (!queue.length) this.queues.delete(id);
    }
  }

  async catchUp(from: number, to: number) {
    const paused = this.options.paused?.() ?? false;
    for (const trigger of this.triggers) {
      if (trigger.kind !== 'cron' || !trigger.enabled) continue;
      const at = lastMissed(trigger.cron, from, to);
      if (at === null || this.runs.some((run) => run.triggerId === trigger.id && run.at >= at)) continue;
      await this.record({ id: newRunId(), triggerId: trigger.id, at, source: 'cron', outcome: 'missed', error: st.triggers.missed(clockOf(at)) });
      const caughtUp = trigger.catchUp && !paused;
      this.options.onMissed?.(trigger, at, caughtUp);
      if (caughtUp) await this.fire(trigger.id, 'catchUp');
    }
  }

  async watchEnds() {
    const ends = this.options.sessionEnds?.();
    if (!ends) return;
    let changed = this.capPipelineRuns();
    for (const run of this.runs) {
      const session = run.outcome === 'started' && run.sessionId ? ends.get(run.sessionId) : undefined;
      if (!session) continue;
      if (session.end && session.end !== run.end) { run.end = session.end; changed = true; }
      if (!run.end || run.told || run.source === 'test' || !isBadEnd(run.end) || stillBusy(session.state)) continue;
      if (run.end === 'unfinished' && session.state !== 'closed' && session.state !== 'error') continue;
      run.told = true;
      changed = true;
      const trigger = this.get(run.triggerId);
      if (trigger) this.options.onRunEnd?.(trigger, run);
    }
    if (changed) await this.store();
  }

  /**
   * A pipeline run a trigger launched is stopped past the trigger's caps: its time since the run fired, the cost of all
   * its sessions together. The run ends "capped", and the user is told.
   */
  private capPipelineRuns(): boolean {
    let changed = false;
    for (const run of this.runs) {
      const trigger = run.outcome === 'started' && run.sessionId && !run.end ? this.get(run.triggerId) : undefined;
      if (!trigger?.team || (!trigger.maxMinutes && !trigger.maxCost)) continue;
      const pipeline = this.options.pipelineRun?.(run.sessionId!);
      if (!pipeline?.open) continue;
      const late = trigger.maxMinutes > 0 && this.now() - run.at >= trigger.maxMinutes * 60_000;
      const spent = trigger.maxCost > 0 && pipeline.spent >= trigger.maxCost;
      if (!late && !spent) continue;
      this.options.stopPipelineRun?.(run.sessionId!);
      Object.assign(run, { end: 'capped', told: true });
      changed = true;
      this.options.onRunEnd?.(trigger, run);
    }
    return changed;
  }

  /** Whether the run still works: its session busy, or for a pipeline, somebody in the pipeline run it launched. */
  private working(trigger: Trigger, run: TriggerRun): boolean {
    if (run.triggerId !== trigger.id || run.outcome !== 'started' || !run.sessionId) return false;
    return trigger.team ? this.options.pipelineRun?.(run.sessionId)?.working ?? false : stillBusy(this.options.sessionState(run.sessionId));
  }

  /** How many more runs of this trigger may start now. */
  private room(trigger: Trigger) {
    const busy = this.runs.filter((run) => this.working(trigger, run));
    // a run that only waits for the user's answer lets the next one start (it may work again beside it once answered);
    // one such run at a time, so unanswered questions never pile up runs
    const answering = busy.filter((run) => this.options.waitsOnAnswer?.(run.sessionId!) ?? false).length;
    const working = busy.length - Math.min(answering, ANSWER_WAITS);
    return (trigger.kind === 'webhook' ? trigger.atOnce ?? DEFAULT_HOOK_RUNS : 1) - working - (this.firing.get(trigger.id) ?? 0);
  }

  /**
   * Starts the session of a run (counted at once, so the room is right before it is up); a queued run is updated in place.
   * A trigger's script runs first: the run is answered at once, and what follows the script goes on by itself.
   */
  private async launch(saved: Trigger, run: TriggerRun, payload: string | null, tune: RunTune = {}, choices: readonly LaunchChoice[] = []): Promise<TriggerRun> {
    const tuned = tunedTrigger(saved, tune);
    // a test changes nothing: plan mode, and none of the rules that let it act without asking
    const test = run.source === 'test';
    const trigger = test ? { ...tuned, permissionMode: 'plan' as const, allowedTools: [] } : tuned;
    this.firing.set(trigger.id, (this.firing.get(trigger.id) ?? 0) + 1);
    // a test runs no script: a condition is left out, and a script run alone has nothing else to try
    if (trigger.script && !test) {
      run.outcome = 'script';
      // nothing is dropped yet: the run may well find nothing and take the place of the last one that did
      if (!this.runs.includes(run)) this.runs = [run, ...this.runs];
      void this.follow(trigger, trigger.script, saved.enabled, run, payload, tune, choices).catch((error: unknown) => this.options.log(`trigger ${trigger.name}`, error));
      await this.store();
      return run;
    }
    if (!test) this.turnOffIfOnce(trigger.id);
    try {
      await this.open(trigger, run, runPrompt(trigger.prompt, payload), tune, choices);
    } finally {
      this.release(trigger.id);
    }
    if (this.runs.includes(run)) await this.store();
    else await this.record(run);
    return run;
  }

  private release(id: string) {
    this.firing.set(id, (this.firing.get(id) ?? 1) - 1);
  }

  /** The session or pipeline of a run; why it did not start is kept on the run. */
  private async open(trigger: Trigger, run: TriggerRun, prompt: string, tune: RunTune, choices: readonly LaunchChoice[]) {
    try {
      if (run.source === 'test' && trigger.team) throw new Error(st.triggers.noTest);
      if (run.source === 'test' && trigger.script?.only) throw new Error(st.triggers.scriptNoTest);
      const session = await this.options.start(trigger, prompt, (places) => this.waitsForSeat(run, places), tune, choices);
      Object.assign(run, { outcome: 'started', sessionId: session.id });
    } catch (error) {
      this.options.log(`trigger ${trigger.name}`, error);
      Object.assign(run, { outcome: 'failed', error: reasonOf(error) });
    } finally {
      delete run.places;
    }
  }

  /** Runs a run's script, then what it says: the result of a script run alone, or the start of a condition that says go. */
  private async follow(trigger: Trigger, script: TriggerScript, wasEnabled: boolean, run: TriggerRun, payload: string | null, tune: RunTune, choices: readonly LaunchChoice[]) {
    const stopper = new AbortController();
    this.scripts.set(run, stopper);
    try {
      if (script.only) this.turnOffIfOnce(trigger.id);
      const { command, minutes, keys } = script;
      const result = await this.options.runScript!({ command, minutes, keys, cwd: script.cwd || trigger.cwd, input: payload ?? '', signal: stopper.signal, owner: { kind: 'trigger', id: trigger.id } });
      this.scripts.delete(run);
      // cancelled, deleted or stopped with Atrium: whoever did it says so
      if (stopper.signal.aborted) return;
      if (result.stopped) run.outcome = 'cancelled';
      else if (script.only) this.conclude(trigger, script, run, result);
      else await this.decide(trigger, script, wasEnabled, run, payload, result, tune, choices);
    } catch (error) {
      if (stopper.signal.aborted) return;
      this.options.log(`trigger ${trigger.name}`, error);
      this.scriptFailed(trigger, run, reasonOf(error));
    } finally {
      this.scripts.delete(run);
      this.release(trigger.id);
      this.runs = this.keptRuns(this.runs);
      await this.store();
    }
  }

  /**
   * What a condition's script says. On go, the trigger is looked at again: it may have been deleted, paused, turned off or
   * changed while the script ran.
   */
  private async decide(trigger: Trigger, script: TriggerScript, wasEnabled: boolean, run: TriggerRun, payload: string | null, result: ScriptResult, tune: RunTune, choices: readonly LaunchChoice[]) {
    const says = conditionOf(result);
    if (says === 'nothing') {
      this.foundNothing(run);
      return;
    }
    if (says === 'error') {
      this.scriptFailed(trigger, run, scriptError(script, result));
      return;
    }
    const current = this.get(trigger.id);
    const refusal = runRefusal(current, trigger, tune, this.options.paused?.() ?? false) ?? (wasEnabled && !current?.enabled ? st.triggers.disabled : null);
    if (refusal) {
      Object.assign(run, { outcome: 'failed', error: refusal });
      return;
    }
    this.turnOffIfOnce(trigger.id);
    const prompt = runPrompt(trigger.prompt, payload);
    await this.open(trigger, run, script.give ? withOutput(prompt, result.stdout) : prompt, tune, choices);
  }

  /** The end of a script run alone: its result is the run's, and a failed one is told like a session's. */
  private conclude(trigger: Trigger, script: TriggerScript, run: TriggerRun, result: ScriptResult) {
    const { code, ms, output, timedOut } = result;
    run.script = { code, ms, output, ...(timedOut ? { timedOut } : {}) };
    const says = conditionOf(result);
    if (says === 'nothing') {
      this.foundNothing(run);
      return;
    }
    Object.assign(run, { outcome: 'started', end: says === 'go' ? 'succeeded' : 'errored' });
    if (says === 'go') return;
    Object.assign(run, { error: scriptError(script, result), told: true });
    this.options.onRunEnd?.(this.get(trigger.id) ?? trigger, run);
  }

  /**
   * A run that found nothing to do. When the trigger's last one found nothing either, it takes its place: a clock that
   * looks every minute never pushes the other triggers' runs out of those kept.
   */
  /**
   * The user is told of the first failure only, not at each firing: `told` stays on those in a row. Runs that say nothing
   * of the script (stopped, skipped before it ran, a test) do not break the row.
   */
  private scriptFailed(trigger: Trigger, run: TriggerRun, error: string) {
    const last = this.runs.find((each) => each !== run && each.triggerId === run.triggerId && each.source !== 'test'
      && !PENDING.has(each.outcome) && each.outcome !== 'cancelled' && !(each.outcome === 'skipped' && !each.times));
    Object.assign(run, { outcome: 'failed', error, told: true });
    if (last?.outcome !== 'failed' || !last.told) this.options.onScriptFailed?.(this.get(trigger.id) ?? trigger, run);
  }

  private foundNothing(run: TriggerRun) {
    const last = this.runs.find((each) => each !== run && each.triggerId === run.triggerId && !PENDING.has(each.outcome));
    if (last?.times) this.runs = this.runs.filter((each) => each !== last);
    Object.assign(run, { outcome: 'skipped', error: st.triggers.scriptNothing, times: (last?.times ?? 0) + 1 });
  }

  /** A one-off trigger turns itself off as its run starts (saved with the run): it never comes back on its own. */
  private turnOffIfOnce(id: string) {
    const index = this.triggers.findIndex((trigger) => trigger.id === id);
    const trigger = this.triggers[index];
    if (trigger?.once && trigger.enabled) this.triggers[index] = { ...trigger, enabled: false };
  }

  /** A run whose session waits for a place among the live ones: shown as such until it starts or gives up. */
  private waitsForSeat(run: TriggerRun, places: number) {
    Object.assign(run, { outcome: 'seat', places });
    void (this.runs.includes(run) ? this.store() : this.record(run));
  }

  /**
   * Adds a run, the newest first; past KEPT_RUNS the oldest go, except a run still under way, which room() and
   * watchEnds() look at until its session ends. A skip just like the trigger's previous run (same source, same reason)
   * takes its place: a long run does not fill the list with them.
   */
  private async record(run: TriggerRun): Promise<TriggerRun> {
    const previous = this.runs.find((each) => each.triggerId === run.triggerId);
    const repeated = run.outcome === 'skipped' && previous?.outcome === 'skipped' && previous.source === run.source && previous.error === run.error;
    const runs = [run, ...this.runs.filter((each) => !(repeated && each === previous))];
    this.runs = this.keptRuns(runs);
    await this.store();
    return run;
  }

  private keptRuns(runs: readonly TriggerRun[]): TriggerRun[] {
    return runs.filter((each, index) => index < KEPT_RUNS || this.underWay(each));
  }

  /** A run waiting for its turn or a place, whose script runs, or whose session is still open and its end not told yet. */
  private underWay(run: TriggerRun): boolean {
    if (PENDING.has(run.outcome)) return true;
    if (run.outcome !== 'started' || !run.sessionId || run.told) return false;
    const state = this.options.sessionState(run.sessionId);
    return (state !== null && state !== 'closed') || (this.options.pipelineRun?.(run.sessionId)?.open ?? false);
  }

  private store(changed = true): Promise<void> {
    if (changed) this.options.onChange();
    this.clockSavedAt = this.now();
    const write = this.writes.then(async () => {
      const temporary = `${this.options.file}.${process.pid}.tmp`;
      await writeFile(temporary, JSON.stringify({ triggers: this.triggers, runs: this.runs, checkedAt: this.checkedAt, history: Object.fromEntries(this.history), deleted: this.deleted }, null, 2), { mode: 0o600 });
      await rename(temporary, this.options.file);
    });
    this.writes = write.catch((error: unknown) => this.options.log('cannot save the triggers', error));
    return write;
  }
}
