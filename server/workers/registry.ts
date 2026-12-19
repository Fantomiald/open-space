import { randomUUID } from 'node:crypto';
import { SUBAGENT_NAMES } from '../../shared/activity.ts';
import { isWorkerCli, type OfficeEvent, PROVIDER_NAMES, providerName, type WorkerCli, type WorkerInfo, type WorkerKind } from '../../shared/protocol.ts';
import { st } from '../i18n/index.ts';
import { isGitRef } from './git.ts';
import { changedControlFiles, controlFiles, folderFingerprint, isControlFile } from './guard.ts';
import type { WorkerDriver, WorkerEvent, WorkerRun, WorkerRunOptions, WorkerScope } from './types.ts';

export const MAX_WORKERS = 3;
export const REPORT_MAX = 8_000;

const FILES_SHOWN = 30;
let customName = '';
/** The name the user gave the custom agent, for every label below. */
export const setCustomName = (name: string) => { customName = name; };
/** What each agent is called in the words of the server: the custom one by its owner's name. */
export const CLI_LABEL: Record<WorkerCli | 'claude', string> = { ...PROVIDER_NAMES, get custom() { return providerName('custom', { customName }); } };

/** The session a worker reports to, as the registry sees it. `names` lists the sub-agent names already in use there. */
export interface WorkerHost {
  info(): { cwd: string; untrusted?: boolean; workers?: WorkerInfo[]; names?: string[] } | undefined;
  record(ev: OfficeEvent): void;
  setWorkers(list: WorkerInfo[]): void;
  send(text: string): void;
}

export interface WorkersDeps {
  host(sessionId: string): WorkerHost | undefined;
  drivers(): Partial<Record<WorkerCli, WorkerDriver>>;
  model(cli: WorkerCli): string;
  fingerprint?: (cwd: string) => Promise<string>;
  controlFiles?: (cwd: string) => Promise<Map<string, string>>;
  now?: () => number;
  newId?: () => string;
  pickName?: (taken: string[]) => string;
  /** a worker run of that agent is over: its usage moved */
  onFinished?: (cli: WorkerCli) => void;
}

export interface DelegateRequest { worker: WorkerCli; kind: WorkerKind; task: string; model?: string; scope: WorkerScope }

interface Entry { sessionId: string; info: WorkerInfo; run?: WorkerRun; stopped: boolean; reported?: boolean }

const MODEL_NAME = /^[A-Za-z0-9][\w.:/-]{0,99}$/;

/** A model name a CLI can take after its model flag: never read as an option of its own. */
export const isModelName = (value: string) => MODEL_NAME.test(value);

const isObject =(value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

function parseScope(value: unknown): WorkerScope | { error: string } {
  if (value === undefined) return { uncommitted: true };
  if (!isObject(value)) return { error: st.workers.refuse.scope };
  if (value.uncommitted === true) return { uncommitted: true };
  const ref = typeof value.base === 'string' ? value.base : typeof value.commit === 'string' ? value.commit : undefined;
  if (ref === undefined) return { error: st.workers.refuse.scope };
  if (!isGitRef(ref)) return { error: st.workers.refuse.ref(ref) };
  return typeof value.base === 'string' ? { base: ref } : { commit: ref };
}

/** Checks the arguments of the `delegate` tool; the scope defaults to the work not committed yet. */
export function parseDelegate(args: Record<string, unknown>): DelegateRequest | { error: string } {
  const { worker, kind, task, model } = args;
  if (!isWorkerCli(worker)) return { error: st.workers.refuse.worker };
  if (kind !== 'review' && kind !== 'task') return { error: st.workers.refuse.kind };
  if (typeof task !== 'string' || !task.trim()) return { error: st.workers.refuse.task };
  if (model !== undefined && (typeof model !== 'string' || !isModelName(model.trim()))) return { error: st.workers.refuse.model };
  const scope = parseScope(args.scope);
  if ('error' in scope) return scope;
  return { worker, kind, task: task.trim(), ...(typeof model === 'string' ? { model: model.trim() } : {}), scope };
}

/** The message a worker's session receives when it is done. */
export function workerReport(input: { name: string; cli: WorkerCli; kind: WorkerKind; ok: boolean; text: string; error?: string; files: string[]; denied: number; moved: boolean; control?: string[]; cost?: { amount: number; currency: string } }): string {
  const body = input.text.trim();
  const sections = [
    st.workers.reportTitle(input.name, CLI_LABEL[input.cli], st.workers.kind[input.kind]),
    input.control?.length ? st.workers.controlFiles(input.control) : '',
    input.moved ? st.workers.moved : '',
    input.ok ? '' : st.workers.reportFailed(input.error || st.workers.failed),
    body ? (body.length > REPORT_MAX ? `${body.slice(0, REPORT_MAX)}\n${st.workers.reportCut(REPORT_MAX)}` : body) : input.ok ? st.workers.noReport : '',
    input.files.length ? st.workers.changedFiles(input.files.slice(0, FILES_SHOWN), Math.max(0, input.files.length - FILES_SHOWN)) : '',
    input.denied ? st.workers.denied(input.denied) : '',
    input.cost ? st.workers.cost(input.cost.amount, input.cost.currency) : '',
  ];
  return sections.filter(Boolean).join('\n\n');
}

/** Workers hired in a saved thread that never left: their process died with the server. */
export function orphanWorkerIds(events: OfficeEvent[]): string[] {
  const left = new Set(events.flatMap((event) => (event.k === 'leave' ? [event.who] : [])));
  return events.flatMap((event) => (event.k === 'hire' && event.worker && !left.has(event.id) ? [event.id] : []));
}

function startRun(driver: WorkerDriver, options: WorkerRunOptions): WorkerRun {
  try {
    return driver.run(options);
  } catch (error) {
    const end: WorkerEvent = { t: 'end', ok: false, text: '', error: error instanceof Error ? error.message : String(error), files: [], denied: 0 };
    const events = async function* () {
      yield end;
    };
    return { events: events(), stop() {} };
  }
}

const defaultPickName =(taken: string[]) =>
  SUBAGENT_NAMES.find((name) => !taken.includes(name)) ?? SUBAGENT_NAMES[Math.floor(Math.random() * SUBAGENT_NAMES.length)];

/** The Codex and Gemini workers the sessions delegated to, at most `MAX_WORKERS` per session and one writing task at a time. */
export class Workers {
  private readonly deps: WorkersDeps;
  private readonly entries = new Map<string, Entry>();

  constructor(deps: WorkersDeps) {
    this.deps = deps;
  }

  available(): WorkerCli[] {
    return (Object.keys(this.deps.drivers()) as WorkerCli[]).filter((cli) => this.deps.drivers()[cli]);
  }

  delegate(sessionId: string, request: DelegateRequest): { id: string; name: string } | { error: string } {
    const host = this.deps.host(sessionId);
    const info = host?.info();
    if (!host || !info) return { error: st.workers.refuse.gone };
    if (info.untrusted) return { error: st.workers.refuse.untrusted };
    const driver = this.deps.drivers()[request.worker];
    if (!driver) return { error: st.workers.refuse.unavailable(CLI_LABEL[request.worker]) };
    const mine = this.sessionEntries(sessionId);
    if (mine.length >= MAX_WORKERS) return { error: st.workers.refuse.tooMany(MAX_WORKERS) };
    if (request.kind === 'task' && mine.some((entry) => entry.info.kind === 'task')) return { error: st.workers.refuse.oneTask };

    const taken = [...(info.names ?? []), ...(info.workers ?? []).map((worker) => worker.name), ...mine.map((entry) => entry.info.name)];
    const id = (this.deps.newId ?? (() => `w${randomUUID().slice(0, 8)}`))();
    const name = (this.deps.pickName ?? defaultPickName)(taken);
    const entry: Entry = { sessionId, info: { id, name, worker: request.worker, kind: request.kind, since: this.now() }, stopped: false };
    this.entries.set(id, entry);
    this.publish(sessionId);
    this.recordTo(sessionId, { k: 'hire', id, type: request.kind, name, task: request.task, prompt: request.task, worker: request.worker });
    this.drive(entry, driver, info.cwd, request).catch((error: unknown) => this.fail(entry, error));
    return { id, name };
  }

  list(sessionId: string): WorkerInfo[] {
    return this.sessionEntries(sessionId).map((entry) => entry.info);
  }

  stop(sessionId: string, id: string): boolean {
    const entry = this.entries.get(id);
    if (!entry || entry.sessionId !== sessionId) return false;
    this.halt(entry);
    return true;
  }

  stopSession(sessionId: string): void {
    for (const entry of this.sessionEntries(sessionId)) this.halt(entry);
  }

  stopAll(): void {
    for (const entry of this.entries.values()) this.halt(entry);
  }

  private now() {
    return (this.deps.now ?? Date.now)();
  }

  private sessionEntries(sessionId: string) {
    return [...this.entries.values()].filter((entry) => entry.sessionId === sessionId);
  }

  private halt(entry: Entry) {
    entry.stopped = true;
    entry.run?.stop();
  }

  private async fingerprint(cwd: string) {
    return (this.deps.fingerprint ?? folderFingerprint)(cwd).catch(() => '');
  }

  private async controlFiles(cwd: string) {
    return (this.deps.controlFiles ?? controlFiles)(cwd).catch(() => new Map<string, string>());
  }

  private async drive(entry: Entry, driver: WorkerDriver, cwd: string, request: DelegateRequest) {
    const review = request.kind === 'review';
    const before = review ? await this.fingerprint(cwd) : '';
    const controlBefore = await this.controlFiles(cwd);
    if (entry.stopped) return this.finish(entry);
    const settingsModel = this.deps.model(request.worker);
    const model = request.model || (isModelName(settingsModel) ? settingsModel : undefined);
    entry.run = startRun(driver, { cwd, kind: request.kind, task: request.task, scope: request.scope, ...(model ? { model } : {}) });

    let tools = 0;
    let end: Extract<WorkerEvent, { t: 'end' }> = { t: 'end', ok: false, text: '', error: st.workers.failed, files: [], denied: 0 };
    const who = entry.info.id;
    for await (const event of entry.run.events) {
      if (event.t === 'act') {
        tools++;
        this.recordTo(entry.sessionId, { k: 'act', who, id: `${who}:${event.id}`, tool: event.tool, detail: event.detail });
      } else if (event.t === 'act_done') {
        this.recordTo(entry.sessionId, { k: 'act_done', who, id: `${who}:${event.id}`, ok: event.ok, ...(event.output ? { output: event.output } : {}) });
      } else if (event.t === 'say') {
        this.recordTo(entry.sessionId, { k: 'say', who, text: event.text });
      } else {
        end = event;
      }
    }

    const after = review && before !== '' ? await this.fingerprint(cwd) : before;
    const control = [...new Set([...changedControlFiles(controlBefore, await this.controlFiles(cwd)), ...end.files.filter(isControlFile)])].sort();
    const ok = end.ok && !entry.stopped;
    if (!entry.stopped) this.report(entry, workerReport({ name: entry.info.name, cli: entry.info.worker, kind: entry.info.kind, ok: end.ok, text: end.text, error: end.error, files: end.files, denied: end.denied, moved: after !== before, control, ...(end.cost ? { cost: end.cost } : {}) }));
    this.finish(entry, { ok, tokens: 0, tools });
  }

  private fail(entry: Entry, error: unknown) {
    entry.run?.stop();
    if (!entry.stopped && !entry.reported && this.entries.has(entry.info.id)) {
      const message = error instanceof Error ? error.message : String(error);
      this.report(entry, workerReport({ name: entry.info.name, cli: entry.info.worker, kind: entry.info.kind, ok: false, text: '', error: message || st.workers.failed, files: [], denied: 0, moved: false }));
    }
    this.finish(entry);
  }

  private report(entry: Entry, text: string) {
    entry.reported = true;
    this.recordTo(entry.sessionId, { k: 'report', who: entry.info.id, text });
    this.sendTo(entry.sessionId, text);
  }

  private finish(entry: Entry, result = { ok: false, tokens: 0, tools: 0 }) {
    if (!this.entries.delete(entry.info.id)) return;
    this.deps.onFinished?.(entry.info.worker);
    this.publish(entry.sessionId);
    this.recordTo(entry.sessionId, { k: 'leave', who: entry.info.id, ...result, ms: this.now() - entry.info.since });
  }

  private publish(sessionId: string) {
    try {
      this.deps.host(sessionId)?.setWorkers(this.list(sessionId));
    } catch {}
  }

  private recordTo(sessionId: string, event: OfficeEvent) {
    try {
      this.deps.host(sessionId)?.record(event);
    } catch {}
  }

  private sendTo(sessionId: string, text: string) {
    try {
      this.deps.host(sessionId)?.send(text);
    } catch {}
  }
}
