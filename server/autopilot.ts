import { readFile, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { branchFrom, DEFAULT_PILOT_OPTIONS, PILOT_ATTEMPTS, PILOT_BUDGET_USD, PILOT_OPTIONS, type FlightStep, type GitAction, type GitFlight, type GitOutcome, type GitRepo, type GitState, type PilotOption, type PilotOptions, type PilotStop } from '../shared/git.ts';
import type { PullRequestLink, SessionInfo } from '../shared/protocol.ts';
import { st } from './i18n/index.ts';
import { asJson, asNumber, asString, isJson } from './json.ts';
import type { TurnEnd } from './session.ts';

const OUTPUT = 4_000;
const STOPS: readonly PilotStop[] = ['attempts', 'budget', 'moved', 'empty', 'failed'];

/** `held`: a turn the user cut short; nothing leaves until another one ends well. */
interface Flight extends GitFlight { held?: true; spentAt?: number }

export interface AutopilotDeps {
  file: string;
  state(sessionId: string): Promise<GitState>;
  act(sessionId: string, action: GitAction): Promise<GitOutcome>;
  session(sessionId: string): SessionInfo | undefined;
  busy(sessionId: string): boolean;
  spent(sessionId: string): number;
  /** the agent that reviews for a session, another one than its own when there is one */
  reviewer(session: SessionInfo): string | undefined;
  reviews(): boolean;
  pilots: {
    isAuto(sessionId: string, url: string): boolean;
    of(sessionId: string, url: string): { fix?: unknown; stopped?: unknown };
    engage(sessionId: string, url: string, options: PilotOptions): Promise<void>;
    halt(sessionId: string, url: string, problem: string): void;
  };
  notify(sessionId: string, text: string): void;
  stale(sessionId: string): void;
  log(message: string, error?: unknown): void;
}

const keyOf = (sessionId: string, root: string) => `${sessionId} ${root}`;
const linkOf = (session: SessionInfo, repo: GitRepo): PullRequestLink | undefined => session.pullRequests?.findLast((link) => (link.state === 'open' || link.state === 'draft') && link.head === repo.branch
  && link.host === repo.remote?.host && link.repo.toLowerCase() === repo.remote.repo.toLowerCase());
const ownFiles = (repo: GitRepo) => repo.files.filter((file) => file.mine && file.status !== 'conflict').map((file) => file.path);

function readFlight(raw: unknown): Flight | null {
  if (!isJson(raw)) return null;
  const options = asJson(raw.options), stopped = STOPS.find((each) => each === raw.stopped);
  return {
    options: Object.fromEntries(PILOT_OPTIONS.map((option) => [option, typeof options[option] === 'boolean' ? options[option] : DEFAULT_PILOT_OPTIONS[option]])) as PilotOptions,
    attempts: asNumber(raw.attempts), costUsd: asNumber(raw.costUsd), ...(stopped ? { stopped } : {}), ...(asString(raw.problem) ? { problem: asString(raw.problem) } : {}), ...(raw.held === true ? { held: true as const } : {}),
  };
}

/** The autopilot before a pull request exists: commits what the session wrote, has it reviewed, pushes and opens it, then hands it to its pilot (server/pilot.ts). */
export class Autopilot {
  private readonly deps: AutopilotDeps;
  private readonly flights = new Map<string, Flight>();
  private readonly options = new Map<string, PilotOptions>();
  private readonly running = new Set<string>();
  private saving: Promise<void> = Promise.resolve();

  constructor(deps: AutopilotDeps) { this.deps = deps; }

  async load(sessions: ReadonlySet<string>) {
    const raw = await readFile(this.deps.file, 'utf8').then((text): unknown => JSON.parse(text), () => null);
    for (const [key, value] of Object.entries(asJson(raw))) {
      const flight = readFlight(value);
      if (flight && sessions.has(key.split(' ')[0]!)) this.flights.set(key, flight);
    }
  }

  private save() {
    this.saving = this.saving.then(async () => {
      const temporary = `${this.deps.file}.tmp`;
      await writeFile(temporary, `${JSON.stringify(Object.fromEntries(this.flights), null, 1)}\n`, { mode: 0o600 });
      await rename(temporary, this.deps.file);
    }).catch((error: unknown) => this.deps.log('cannot keep the autopilots', error));
  }
  saved(): Promise<void> { return this.saving; }

  of(sessionId: string, root: string): GitFlight | undefined {
    const flight = this.flights.get(keyOf(sessionId, root));
    if (!flight) return undefined;
    const { held: _held, spentAt: _spentAt, ...shown } = flight;
    return shown;
  }
  optionsOf(sessionId: string, root: string): PilotOptions {
    return this.flights.get(keyOf(sessionId, root))?.options ?? this.options.get(keyOf(sessionId, root)) ?? { ...DEFAULT_PILOT_OPTIONS, review: this.deps.reviews() };
  }

  private set(sessionId: string, root: string, change: Partial<Flight>, ...gone: (keyof Flight)[]) {
    const key = keyOf(sessionId, root), before = this.flights.get(key);
    if (!before) return;
    const next = { ...before, ...change };
    for (const field of gone) delete next[field];
    this.flights.set(key, next);
    this.save();
    this.deps.stale(sessionId);
  }
  private end(sessionId: string, root: string) {
    if (!this.flights.delete(keyOf(sessionId, root))) return;
    this.save();
    this.deps.stale(sessionId);
  }

  fly(sessionId: string, root: string, on: boolean) {
    if (!on) { this.end(sessionId, root); return; }
    this.flights.set(keyOf(sessionId, root), { options: this.optionsOf(sessionId, root), attempts: 0, costUsd: 0 });
    this.save();
    this.deps.stale(sessionId);
    void this.drive(sessionId, root);
  }
  choose(sessionId: string, root: string, option: PilotOption, on: boolean) {
    const options = { ...this.optionsOf(sessionId, root), [option]: on };
    this.options.set(keyOf(sessionId, root), options);
    this.set(sessionId, root, { options });
  }

  forget(sessionId: string) {
    for (const key of [...this.flights.keys()]) if (key.startsWith(`${sessionId} `)) this.flights.delete(key);
    for (const key of [...this.options.keys()]) if (key.startsWith(`${sessionId} `)) this.options.delete(key);
    this.save();
  }

  private rootsOf(sessionId: string) { return [...this.flights.keys()].filter((key) => key.startsWith(`${sessionId} `)).map((key) => key.slice(sessionId.length + 1)); }

  async turnEnded(sessionId: string, how: TurnEnd) {
    for (const root of this.rootsOf(sessionId)) {
      const flight = this.flights.get(keyOf(sessionId, root))!;
      const costUsd = flight.costUsd + (flight.spentAt === undefined ? 0 : Math.max(0, this.deps.spent(sessionId) - flight.spentAt));
      this.set(sessionId, root, { costUsd, ...(how === 'done' ? {} : { held: true as const }) }, 'spentAt', ...(how === 'done' ? ['held' as const] : []));
      await this.drive(sessionId, root);
    }
    if (how === 'done') await this.sweep(sessionId);
  }

  /** Every minute: what a restart or a session at work left waiting goes on. */
  async poll() {
    for (const key of [...this.flights.keys()]) {
      const space = key.indexOf(' ');
      await this.drive(key.slice(0, space), key.slice(space + 1));
    }
  }

  async drive(sessionId: string, root: string): Promise<void> {
    const key = keyOf(sessionId, root);
    if (this.running.has(key)) return;
    this.running.add(key);
    try {
      while (await this.step(sessionId, root));
    } catch (error) {
      this.stop(sessionId, root, 'failed', error instanceof Error ? error.message : String(error));
    } finally {
      this.running.delete(key);
    }
  }

  private stop(sessionId: string, root: string, why: PilotStop, problem?: string): false {
    if (!this.flights.has(keyOf(sessionId, root))) return false;
    this.set(sessionId, root, { stopped: why, ...(problem ? { problem } : {}) }, 'step');
    this.deps.notify(sessionId, st.git.toldFlight(path.basename(root), problem ?? st.git.stops[why]));
    return false;
  }

  /** Hands something to the session, unless the tries or the money are spent; the end of its turn goes on. */
  private async hand(sessionId: string, root: string, step: FlightStep, action: GitAction): Promise<false> {
    const flight = this.flights.get(keyOf(sessionId, root))!;
    if (step !== 'review' && flight.attempts >= PILOT_ATTEMPTS) return this.stop(sessionId, root, 'attempts');
    if (flight.costUsd >= PILOT_BUDGET_USD) return this.stop(sessionId, root, 'budget');
    this.set(sessionId, root, { step, attempts: flight.attempts + (step === 'review' ? 0 : 1), spentAt: this.deps.spent(sessionId) });
    const outcome = await this.deps.act(sessionId, action);
    return outcome.ok ? false : this.stop(sessionId, root, 'failed', outcome.why);
  }

  /** Does the next thing; true when there may be another one to do at once. */
  private async step(sessionId: string, root: string): Promise<boolean> {
    const flight = () => this.flights.get(keyOf(sessionId, root)), session = this.deps.session(sessionId);
    const waits = () => { const now = flight(); return !now || !!now.stopped || !!now.held || this.deps.busy(sessionId) || !!this.deps.session(sessionId)?.workers?.length; };
    if (!session || waits()) return false;
    const state = await this.deps.state(sessionId), repo = state.repos.find((each) => each.root === root);
    if (!repo || waits() || state.reviewing || state.fixing) return false;
    if (repo.files.some((file) => file.status === 'conflict')) return this.stop(sessionId, root, 'failed', st.git.stillConflicts(repo.files.filter((file) => file.status === 'conflict').length));
    const files = ownFiles(repo);
    if (files.length || repo.operation) {
      if (!repo.branch) return this.stop(sessionId, root, 'failed', st.git.detached);
      this.set(sessionId, root, { step: 'commit' });
      const outcome = await this.commit(sessionId, session, repo, files, waits);
      if (!outcome) return false;
      if (outcome.ok) return true;
      if (outcome.refused === 'commit') return this.hand(sessionId, root, 'repair', { kind: 'repair', root, output: outcome.why.slice(-OUTPUT) });
      return this.stop(sessionId, root, 'failed', outcome.why);
    }
    if (repo.onBase || !repo.branch || !repo.commits.length) { if (flight()?.step) this.set(sessionId, root, {}, 'step'); return false; }
    if (repo.unpushed) {
      const pushed = await this.deps.act(sessionId, { kind: 'push', root });
      return pushed.ok || this.stop(sessionId, root, 'failed', pushed.why);
    }
    const link = linkOf(session, repo);
    if (link) { await this.land(sessionId, root, link.url); return false; }
    if (flight()!.options.review && !repo.reviewed) {
      if (state.points.length) return this.hand(sessionId, root, 'fix', { kind: 'fixPoints', root });
      if (flight()!.step === 'review') return this.stop(sessionId, root, 'empty');
      const by = this.deps.reviewer(session);
      return this.hand(sessionId, root, 'review', { kind: 'review', ...(by ? { by } : {}) });
    }
    this.set(sessionId, root, { step: 'open' });
    const words = await this.deps.act(sessionId, { kind: 'suggest', root, files: [], for: 'pullRequest' });
    if (!flight()) return false;
    const title = (words.ok && words.title) || repo.commits.at(-1)!.subject, opened = await this.deps.act(sessionId, { kind: 'open', root, title: title.slice(0, 256), body: (words.ok && words.text) || '', draft: false });
    if (!opened.ok || !opened.url) return this.stop(sessionId, root, 'failed', opened.ok ? undefined : opened.why);
    await this.land(sessionId, root, opened.url);
    return false;
  }

  private async land(sessionId: string, root: string, url: string) {
    const options = this.optionsOf(sessionId, root), wanted = this.flights.has(keyOf(sessionId, root));
    this.end(sessionId, root);
    if (wanted) await this.deps.pilots.engage(sessionId, url, options);
  }

  /** Commits and pushes with a message of its own; null when it was called off meanwhile. */
  private async commit(sessionId: string, session: SessionInfo, repo: GitRepo, files: string[], calledOff: () => boolean): Promise<GitOutcome | null> {
    const { root } = repo;
    const said = files.length ? await this.deps.act(sessionId, { kind: 'suggest', root, files, for: 'commit' }) : null;
    if (calledOff()) return null;
    const message = (said?.ok && said.text) || session.title || files.map((file) => path.posix.basename(file)).slice(0, 3).join(', ') || st.git.merged(repo.base ?? '');
    const send = (branch?: string) => this.deps.act(sessionId, { kind: 'commit', root, message, files, push: true, ...(branch ? { branch } : {}) });
    if (!repo.onBase) return send();
    const branch = branchFrom(message), first = await send(branch);
    return first.ok || first.refused ? first : send(`${branch}-${Date.now().toString(36).slice(-4)}`);
  }

  /** On a pull request its pilot drives, what the session wrote since goes to it too. */
  async sweep(sessionId: string) {
    const session = this.deps.session(sessionId);
    const auto = (session?.pullRequests ?? []).filter((link) => this.deps.pilots.isAuto(sessionId, link.url));
    if (!session || !auto.length) return;
    const free = (url: string) => { const pilot = this.deps.pilots.of(sessionId, url); return this.deps.pilots.isAuto(sessionId, url) && !pilot.fix && !pilot.stopped && !this.deps.busy(sessionId); };
    for (const repo of (await this.deps.state(sessionId)).repos) {
      const link = linkOf(session, repo), files = ownFiles(repo), key = keyOf(sessionId, repo.root);
      if (!link || !auto.includes(link) || repo.onBase || !free(link.url) || this.running.has(key) || (!files.length && !repo.unpushed) || repo.files.some((file) => file.status === 'conflict')) continue;
      this.running.add(key);
      try {
        const outcome = files.length ? await this.commit(sessionId, session, repo, files, () => !free(link.url)) : await this.deps.act(sessionId, { kind: 'push', root: repo.root });
        if (outcome && !outcome.ok) this.deps.pilots.halt(sessionId, link.url, outcome.why.slice(0, 600));
        if (outcome?.ok) this.deps.stale(sessionId);
      } finally {
        this.running.delete(key);
      }
    }
  }
}
