import { randomUUID } from 'node:crypto';
import path from 'node:path';
import { type ImageFailure, type ImageUpload, isWorkerCli, type OfficeEvent, PROVIDER_NAMES, providerName, type WorkerCli, type WorkerInfo, type WorkerKind } from '../../shared/protocol.ts';
import { st } from '../i18n/index.ts';
import { isGitRef } from './git.ts';
import { imageAgents } from './agents.ts';
import { changedControlFiles, controlFiles, folderFingerprint, isControlFile } from './guard.ts';
import { pictureSize } from './pictures.ts';
import { saysQuota } from './acp-session.ts';
import type { WorkerDriver, WorkerEvent, WorkerRun, WorkerRunOptions, WorkerScope } from './types.ts';

export const MAX_WORKERS = 3;
export const REPORT_MAX = 8_000;
/** how much of an image's description the thread keeps with it (its alt text) */
const PROMPT_KEPT = 2_000;

const REASON_KEPT = 600;

const FILES_SHOWN = 30;
let customName = '';
/** The name the user gave the custom agent, for every label below. */
export const setCustomName = (name: string) => { customName = name; };
/** What each agent is called in the words of the server: the custom one by its owner's name. */
export const CLI_LABEL: Record<WorkerCli | 'claude', string> = { ...PROVIDER_NAMES, get custom() { return providerName('custom', { customName }, st.workers.customAgent); } };

/** The session a worker reports to, as the registry sees it. `names` lists the sub-agent names already in use there. */
export interface WorkerHost {
  info(): { cwd: string; untrusted?: boolean; workers?: WorkerInfo[]; names?: string[] } | undefined;
  record(ev: OfficeEvent): void;
  setWorkers(list: WorkerInfo[]): void;
  /** `quiet`: the thread already shows what it says (an image run's picture): Claude reads it, the thread does not show it */
  send(text: string, quiet?: boolean): void;
}

export interface WorkersDeps {
  host(sessionId: string): WorkerHost | undefined;
  drivers(): Partial<Record<WorkerCli, WorkerDriver>>;
  model(cli: WorkerCli): string;
  fingerprint?: (cwd: string) => Promise<string>;
  controlFiles?: (cwd: string) => Promise<Map<string, string>>;
  now?: () => number;
  newId?: () => string;
  /** a worker run of that agent is over: its usage moved */
  onFinished?: (cli: WorkerCli) => void;
  /** keeps a picture a worker generated: its name under /attachments/ (the thread shows it) and its path on disk (the report gives it) */
  saveImage?: (image: ImageUpload) => { name: string; path: string; size: number };
  /** the agents an image run tries, first one first, of the available ones (shared/providers.ts imageOrder); by default the agents that draw in their usual order */
  imageOrder?: (available: readonly WorkerCli[]) => WorkerCli[];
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
export function workerReport(input: { name: string; cli: WorkerCli; kind: WorkerKind; ok: boolean; text: string; error?: string; files: string[]; denied: number; moved: boolean; control?: string[]; cost?: { amount: number; currency: string }; images?: string[] }): string {
  const body = input.text.trim();
  const sections = [
    st.workers.reportTitle(input.name, st.workers.kind[input.kind]),
    input.control?.length ? st.workers.controlFiles(input.control) : '',
    input.moved ? st.workers.moved : '',
    input.ok ? '' : st.workers.reportFailed(input.error || st.workers.failed),
    body ? (body.length > REPORT_MAX ? `${body.slice(0, REPORT_MAX)}\n${st.workers.reportCut(REPORT_MAX)}` : body) : input.ok ? st.workers.noReport : '',
    input.images?.length ? st.workers.images(input.images) : '',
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

export function imageFailure(by: WorkerCli, end: Extract<WorkerEvent, { t: 'end' }>): ImageFailure {
  const said = end.text.trim();
  const error = end.error?.trim();
  const reason = (end.ok ? said || st.workers.noImage : error || said || st.workers.failed).slice(0, REASON_KEPT);
  return { by, cause: end.cause ?? (saysQuota(reason) ? 'limit' : end.ok ? 'noImage' : 'error'), reason };
}

function freeName(label: string, taken: string[]) {
  let name = label;
  for (let copy = 2; taken.includes(name); copy++) name = `${label} ${copy}`;
  return name;
}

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

  /** The available agents that draw, in the order an image run tries them. */
  imageWorkers(): WorkerCli[] {
    const available = imageAgents(this.available());
    return (this.deps.imageOrder?.(available) ?? available).filter((cli) => available.includes(cli));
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
    const name = freeName(CLI_LABEL[request.worker], taken);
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
    const images: string[] = [];
    const relays: string[] = [];
    const tried: WorkerCli[] = [request.worker];
    let tools = 0;
    let current = { driver, worker: request.worker };
    let end = await this.runOnce(entry, current.driver, cwd, { ...request, worker: current.worker }, images, () => tools++);
    for (let next = this.nextImageAgent(request, images, tried); next && !entry.stopped; next = this.nextImageAgent(request, images, tried)) {
      const failure = imageFailure(current.worker, end);
      const said = end.text.trim().slice(0, REASON_KEPT);
      const why = said && said !== failure.reason ? `${failure.reason} ${said}` : failure.reason;
      relays.push(st.workers.imageRelay(CLI_LABEL[current.worker], why, CLI_LABEL[next.worker]));
      tried.push(next.worker);
      this.deps.onFinished?.(current.worker);
      current = next;
      const taken = [...this.sessionEntries(entry.sessionId).filter((each) => each !== entry).map((each) => each.info.name), ...(this.deps.host(entry.sessionId)?.info()?.names ?? [])];
      entry.info = { ...entry.info, worker: next.worker, name: freeName(CLI_LABEL[next.worker], taken) };
      this.recordTo(entry.sessionId, { k: 'say', who: entry.info.id, text: relays.at(-1)!, renamed: entry.info.name, relay: { to: next.worker, failure } });
      this.publish(entry.sessionId);
      end = await this.runOnce(entry, current.driver, cwd, { ...request, worker: current.worker, model: undefined }, images, () => tools++);
    }

    const after = review && before !== '' ? await this.fingerprint(cwd) : before;
    const control = [...new Set([...changedControlFiles(controlBefore, await this.controlFiles(cwd)), ...end.files.filter(isControlFile)])].sort();
    const pictureMissing = request.kind === 'image' && end.ok && !images.length;
    const ok = end.ok && !pictureMissing && !entry.stopped;
    const text = [...relays, end.text].filter(Boolean).join('\n\n');
    if (!entry.stopped) this.report(entry, workerReport({ name: entry.info.name, cli: entry.info.worker, kind: entry.info.kind, ok: end.ok && !pictureMissing, text, error: pictureMissing ? st.workers.noImage : end.error, files: end.files, denied: end.denied, moved: after !== before, control, images, ...(end.cost ? { cost: end.cost } : {}) }));
    const failure = request.kind === 'image' && !ok && !entry.stopped ? imageFailure(current.worker, end) : undefined;
    this.finish(entry, { ok, tokens: 0, tools, ...(failure ? { failure } : {}) });
  }

  /** One run of one agent, written into the thread; each picture it made is kept and shown at once. */
  private async runOnce(entry: Entry, driver: WorkerDriver, cwd: string, request: DelegateRequest, images: string[], onTool: () => void): Promise<Extract<WorkerEvent, { t: 'end' }>> {
    const settingsModel = this.deps.model(request.worker);
    const model = request.model || (isModelName(settingsModel) ? settingsModel : undefined);
    entry.run = startRun(driver, { cwd, kind: request.kind, task: request.task, scope: request.scope, ...(model ? { model } : {}) });
    let end: Extract<WorkerEvent, { t: 'end' }> = { t: 'end', ok: false, text: '', error: st.workers.failed, files: [], denied: 0 };
    const who = entry.info.id;
    for await (const event of entry.run.events) {
      if (event.t === 'act') {
        onTool();
        this.recordTo(entry.sessionId, { k: 'act', who, id: `${who}:${event.id}`, tool: event.tool, detail: event.detail });
      } else if (event.t === 'act_done') {
        this.recordTo(entry.sessionId, { k: 'act_done', who, id: `${who}:${event.id}`, ok: event.ok, ...(event.output ? { output: event.output } : {}) });
      } else if (event.t === 'say') {
        this.recordTo(entry.sessionId, { k: 'say', who, text: event.text });
      } else if (event.t === 'picture') {
        const saved = this.savePicture(event.picture);
        if (saved) {
          images.push(saved.path);
          this.recordTo(entry.sessionId, {
            k: 'files', who: 'chef', caption: st.workers.imageCaption(CLI_LABEL[request.worker]),
            generated: { run: who, by: request.worker, prompt: request.task.slice(0, PROMPT_KEPT), ...pictureSize(Buffer.from(event.picture.data, 'base64')) },
            files: [{ title: path.basename(saved.path), stored: saved.name, image: true, size: saved.size }],
          });
        }
      } else {
        end = event;
      }
    }
    return end;
  }

  /** The agent that draws next when an image run made no picture: the next of imageWorkers not tried yet. */
  private nextImageAgent(request: DelegateRequest, images: readonly string[], tried: readonly WorkerCli[]): { driver: WorkerDriver; worker: WorkerCli } | null {
    if (request.kind !== 'image' || images.length) return null;
    const worker = this.imageWorkers().find((cli) => !tried.includes(cli));
    const driver = worker ? this.deps.drivers()[worker] : undefined;
    return worker && driver ? { driver, worker } : null;
  }

  private savePicture(picture: ImageUpload) {
    try {
      return this.deps.saveImage?.(picture) ?? null;
    } catch {
      return null;
    }
  }

  private fail(entry: Entry, error: unknown) {
    entry.run?.stop();
    if (!entry.stopped && !entry.reported && this.entries.has(entry.info.id)) {
      const message = error instanceof Error ? error.message : String(error);
      this.report(entry, workerReport({ name: entry.info.name, cli: entry.info.worker, kind: entry.info.kind, ok: false, text: '', error: message || st.workers.failed, files: [], denied: 0, moved: false }));
    }
    this.finish(entry, { ok: false, tokens: 0, tools: 0, ...(entry.info.kind === 'image' && !entry.stopped ? { failure: imageFailure(entry.info.worker, { t: 'end', ok: false, text: '', error: error instanceof Error ? error.message : String(error), files: [], denied: 0 }) } : {}) });
  }

  private report(entry: Entry, text: string) {
    entry.reported = true;
    this.recordTo(entry.sessionId, { k: 'report', who: entry.info.id, text });
    this.sendTo(entry.sessionId, text, entry.info.kind === 'image');
  }

  private finish(entry: Entry, result: { ok: boolean; tokens: number; tools: number; failure?: ImageFailure } = { ok: false, tokens: 0, tools: 0 }) {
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

  private sendTo(sessionId: string, text: string, quiet = false) {
    try {
      this.deps.host(sessionId)?.send(text, quiet);
    } catch {}
  }
}
