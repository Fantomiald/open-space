// The pull request pilot: what a session thinks of each comment, the fix it makes, and when that fix leaves. The
// session only writes and commits; Atrium pushes, answers and settles the threads, after the user's click (manual) or
// by itself (automatic). While a manual fix is open, a push from the session's own shell asks the user first
// (`hold`: an ask rule of Claude Code, which wins over its automatic mode).
// What comes from GitHub (logs, comments) can be written by strangers: it goes to the session in a block closed by a
// tag nobody can guess, announced as data; the automatic mode takes on only what the repository's people and known
// review bots wrote, and stops after PILOT_ATTEMPTS fixes or PILOT_BUDGET_USD, or once someone else pushes.
import { randomBytes } from 'node:crypto';
import { readFile, rename, writeFile } from 'node:fs/promises';
import {
  autoItems, boardOf, checkId, checksState, CONFLICT, DEFAULT_PILOT_OPTIONS, fixable, MERGE_METHODS, newPilot, PILOT_ATTEMPTS, PILOT_BUDGET_USD, PILOT_OPTIONS, stageOf,
  type GitFile, type GitOutcome, type MergeMethod, type PilotOptions, type PrAction, type PrDetail, type PrFix, type PrPilot, type PrPoint, type PrVerdict, type ReviewPoint, type Verdict,
} from '../shared/git.ts';
import type { PullRequestLink } from '../shared/protocol.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson } from './json.ts';
import type { GithubPullRequests } from './pull-request.ts';
import type { TurnEnd } from './session.ts';

const LOGS = 3;
const THREADS = 40;
const COMMENT = 2_000;
const REPLY = 2_000;
const POINTS = 40;
const KEPT = 200;

/** Where a pull request's branch is checked out for a session. */
export interface Place { root: string }

/** The git of a fix, so that the pilot is tested without a repository (server/git.ts). */
export interface PilotGit {
  head(root: string): Promise<string>;
  holds(root: string, sha: string): Promise<boolean>;
  commits(root: string, since: string): Promise<string[]>;
  leftovers(sessionId: string, root: string): Promise<GitFile[]>;
  commit(root: string, message: string, files: string[]): Promise<GitOutcome>;
  push(root: string, branch: string): Promise<GitOutcome>;
  drop(root: string, to: string): Promise<GitOutcome>;
}

export interface PilotDeps {
  file: string;
  github: Pick<GithubPullRequests, 'detail' | 'log' | 'reply' | 'rerun' | 'review' | 'merge' | 'ready' | 'reopen' | 'askReview'>;
  git: PilotGit;
  link(sessionId: string, url: string): PullRequestLink | undefined;
  place(sessionId: string, link: PullRequestLink): Promise<Place | null>;
  /** starts a turn of the session on a prompt, shown in its thread as `shown`; throws when it cannot take one now */
  ask(sessionId: string, prompt: string, shown: string): void;
  busy(sessionId: string): boolean;
  spent(sessionId: string): number;
  /** whether the session's own pushes ask the user first */
  hold(sessionId: string, on: boolean): void;
  /** the page shows it again */
  changed(sessionId: string, url: string): void;
  notify(sessionId: string, text: string): void;
  /** the link's own state is read again, after something was done to the pull request */
  refresh(sessionId: string, url: string): void;
  log(message: string, error?: unknown): void;
  /** the way of merging chosen in the settings; '' for the repository's own */
  method?: () => MergeMethod | '';
  now?: () => number;
}

const without = <T>(all: Record<string, T>, id: string): Record<string, T> => Object.fromEntries(Object.entries(all).filter(([key]) => key !== id));
const keyOf = (sessionId: string, url: string) => `${sessionId} ${url}`;
export const dataTag = () => `github-data-${randomBytes(8).toString('hex')}`;
/** Words from GitHub in their block, whatever looks like a block's tag taken out of them. */
export const dataBlock = (tag: string, text: string) => `<${tag}>\n${text.replace(/<\s*\/?\s*github-data[^>]*>/gi, '')}\n</${tag}>`;

const VERDICTS: ReadonlySet<string> = new Set<Verdict>(['fix', 'ask', 'leave']);
const short = (value: unknown, max: number) => asString(value).trim().slice(0, max);

/** What a session says of the points it was given (the pull_request_points tool); an id it was not given is left out. */
export function readVerdicts(raw: unknown, detail: PrDetail): Record<string, PrVerdict> {
  const heard = new Map(detail.threads.map((thread) => [thread.id, thread.comments.length]));
  for (const check of detail.checks) heard.set(checkId(check.name), 0);
  heard.set(CONFLICT, 0);
  return Object.fromEntries(asArray(raw).filter(isJson).slice(0, KEPT).flatMap((each): [string, PrVerdict][] => {
    const id = asString(each.id), verdict = asString(each.verdict);
    if (!heard.has(id) || !VERDICTS.has(verdict)) return [];
    const options = asArray(each.options).map((option) => short(option, 60)).filter(Boolean).slice(0, 4);
    const [title, reason, reply] = [short(each.title, 140), short(each.reason, 400), short(each.reply, REPLY)];
    // a choice with nothing to choose from is a question the user answers in the conversation
    return [[id, { verdict: verdict as Verdict, ...(title ? { title } : {}), ...(reason ? { reason } : {}), ...(reply ? { reply } : {}), ...(verdict === 'ask' && options.length > 1 ? { options } : {}), heard: heard.get(id)! }]];
  }));
}

/** What a review points at (the review_points tool). */
export const readPoints = (raw: unknown): ReviewPoint[] => asArray(raw).filter(isJson).slice(0, POINTS).flatMap((each, index): ReviewPoint[] => {
  const text = short(each.text, 1_000), line = asNumber(each.line);
  return text ? [{ id: `p${index + 1}`, path: short(each.path, 500).replace(/^\.\//, ''), line: Number.isInteger(line) && line > 0 ? line : null, text }] : [];
});

function readPilot(raw: unknown): PrPilot | null {
  if (!isJson(raw)) return null;
  const options = asJson(raw.options), method = MERGE_METHODS.find((each) => each === raw.method);
  const strings = (value: unknown) => Object.fromEntries(Object.entries(asJson(value)).filter((entry): entry is [string, string] => typeof entry[1] === 'string'));
  const fix = asJson(raw.fix), from = asString(fix.from);
  return {
    ...newPilot(), mode: raw.mode === 'auto' ? 'auto' : 'manual',
    options: Object.fromEntries(PILOT_OPTIONS.map((option) => [option, typeof options[option] === 'boolean' ? options[option] : DEFAULT_PILOT_OPTIONS[option]])) as PrPilot['options'],
    attempts: asNumber(raw.attempts), costUsd: asNumber(raw.costUsd), choices: strings(raw.choices), heads: asArray(raw.heads).map((each) => asString(each)).filter(Boolean),
    ...(['attempts', 'budget', 'moved', 'empty', 'failed'].includes(asString(raw.stopped)) ? { stopped: raw.stopped as PrPilot['stopped'] } : {}),
    ...(asString(raw.problem) ? { problem: asString(raw.problem) } : {}), ...(method ? { method } : {}), ...(asString(raw.toldReady) ? { toldReady: asString(raw.toldReady) } : {}),
    verdicts: Object.fromEntries(Object.entries(asJson(raw.verdicts)).filter((entry) => isJson(entry[1]) && VERDICTS.has(asString(entry[1].verdict)))) as unknown as PrPilot['verdicts'],
    ...(Array.isArray(raw.points) ? { points: readPoints(raw.points) } : {}),
    // a fix whose turn was cut by a restart is there to look at: its commits are on the branch
    ...(from ? { fix: { status: 'ready' as const, items: asArray(fix.items).map((each) => asString(each)), from, at: asNumber(fix.at), replies: strings(fix.replies), commits: asArray(fix.commits).map((each) => asString(each)) } } : {}),
  };
}

export class Pilots {
  private readonly deps: PilotDeps;
  private readonly pilots = new Map<string, PrPilot>();
  private readonly details = new Map<string, PrDetail>();
  /** what the session had spent when its fix began */
  private readonly spentAt = new Map<string, number>();
  private readonly acting = new Set<string>();
  private readonly seenReady = new Map<string, string>();
  private saving: Promise<void> = Promise.resolve();

  constructor(deps: PilotDeps) { this.deps = deps; }

  async load(sessions: ReadonlySet<string>) {
    const raw = await readFile(this.deps.file, 'utf8').then((text): unknown => JSON.parse(text), () => null);
    for (const [key, value] of Object.entries(asJson(raw))) {
      const pilot = readPilot(value);
      if (pilot && sessions.has(key.split(' ')[0]!)) this.pilots.set(key, pilot);
    }
  }

  private save() {
    this.saving = this.saving.then(async () => {
      const temporary = `${this.deps.file}.tmp`;
      await writeFile(temporary, `${JSON.stringify(Object.fromEntries(this.pilots), null, 1)}\n`, { mode: 0o600 });
      await rename(temporary, this.deps.file);
    }).catch((error: unknown) => this.deps.log('cannot keep the pull request pilots', error));
  }

  /** Resolves once what is known is on the disk. */
  saved(): Promise<void> { return this.saving; }

  of(sessionId: string, url: string): PrPilot { return this.pilots.get(keyOf(sessionId, url)) ?? newPilot(); }
  isAuto(sessionId: string, url: string) { return this.pilots.get(keyOf(sessionId, url))?.mode === 'auto'; }
  /** Whether a fix or a sort of this session is under way: its pushes are Atrium's then. */
  private open(sessionId: string) { return [...this.pilots].some(([key, pilot]) => key.startsWith(`${sessionId} `) && !!pilot.fix && pilot.mode === 'manual'); }

  private set(sessionId: string, url: string, change: Partial<PrPilot>, ...gone: (keyof PrPilot)[]): PrPilot {
    const next = { ...this.of(sessionId, url), ...change };
    for (const field of gone) delete next[field];
    this.pilots.set(keyOf(sessionId, url), next);
    this.save();
    this.deps.hold(sessionId, this.open(sessionId));
    this.deps.changed(sessionId, url);
    return next;
  }

  /** The automatic mode goes on where the autopilot opened the pull request (server/autopilot.ts), with the same options. */
  async engage(sessionId: string, url: string, options: PilotOptions) {
    this.set(sessionId, url, { options });
    await this.act(sessionId, url, { kind: 'mode', mode: 'auto' });
  }
  halt(sessionId: string, url: string, problem: string) { this.stop(sessionId, url, 'failed', problem); }

  forget(sessionId: string) {
    for (const key of [...this.pilots.keys()]) if (key.startsWith(`${sessionId} `)) { this.pilots.delete(key); this.details.delete(key); }
    this.save();
  }

  private link(sessionId: string, url: string): PullRequestLink {
    const link = this.deps.link(sessionId, url);
    if (!link) throw new Error(st.forges.notLinked);
    if (link.forge !== 'github') throw new Error(st.git.githubOnly);
    return link;
  }

  /** The pull request read from GitHub now. */
  async read(sessionId: string, url: string): Promise<PrDetail> {
    const link = this.link(sessionId, url);
    const place = await this.deps.place(sessionId, link);
    const found = await this.deps.github.detail(link, place?.root ?? null);
    const detail: PrDetail = place && found.state !== 'merged' && found.state !== 'closed' && !await this.deps.git.holds(place.root, found.headSha) ? { ...found, moved: true } : found;
    this.details.set(keyOf(sessionId, url), detail);
    const { verdicts, choices } = this.of(sessionId, url);
    if (!detail.conflicts && !detail.computing && verdicts[CONFLICT]) this.set(sessionId, url, { verdicts: without(verdicts, CONFLICT), choices: without(choices, CONFLICT) });
    return detail;
  }
  known(sessionId: string, url: string) { return this.details.get(keyOf(sessionId, url)); }

  /** What the user did in the panel; throws why it could not be. */
  async act(sessionId: string, url: string, action: PrAction): Promise<void> {
    const key = keyOf(sessionId, url);
    if (action.kind === 'mode') {
      const detail = this.known(sessionId, url) ?? await this.read(sessionId, url);
      if (action.mode === 'auto' && !detail.root) throw new Error(st.git.notHere(detail.head));
      this.set(sessionId, url, { mode: action.mode, attempts: 0, costUsd: 0, heads: [detail.headSha] }, 'stopped', 'problem');
      if (action.mode === 'auto') await this.drive(sessionId, url);
      return;
    }
    if (action.kind === 'option') { this.set(sessionId, url, { options: { ...this.of(sessionId, url).options, [action.option]: action.on } }); return; }
    if (action.kind === 'method') { this.set(sessionId, url, { method: action.method }); return; }
    if (this.acting.has(key)) throw new Error(st.git.alreadyActing);
    this.acting.add(key);
    try {
      const detail = await this.read(sessionId, url);
      const link = this.link(sessionId, url);
      switch (action.kind) {
        case 'triage': this.triage(sessionId, detail); break;
        case 'review': this.reviewOther(sessionId, detail); break;
        case 'fix': await this.fix(sessionId, detail, action.items, false); break;
        case 'choose': {
          const pilot = this.of(sessionId, url);
          this.set(sessionId, url, { choices: { ...pilot.choices, [action.item]: action.choice } });
          if (pilot.mode === 'auto' && !pilot.fix && !this.deps.busy(sessionId)) await this.fix(sessionId, detail, [action.item], true);
          break;
        }
        case 'cancelFix': await this.cancelFix(sessionId, detail); break;
        case 'push': await this.push(sessionId, detail, action.replies); break;
        case 'reply': {
          const thread = detail.threads.find((each) => each.id === action.thread);
          if (!thread) throw new Error(st.git.threadGone);
          await this.deps.github.reply(link, thread, action.text, action.resolve);
          break;
        }
        case 'rerun': {
          const check = detail.checks.find((each) => each.name === action.check);
          if (!check) throw new Error(st.git.cannotRerun);
          await this.deps.github.rerun(link, check);
          break;
        }
        case 'merge': await this.deps.github.merge(link, action.method, action.headSha, action); break;
        case 'reopen': await this.deps.github.reopen(link); break;
        case 'ready': await this.deps.github.ready(link); break;
        case 'askReview': await this.deps.github.askReview(link, action.login); break;
        case 'submitReview':
          await this.deps.github.review(link, action.event, action.body, action.points, action.headSha);
          this.set(sessionId, url, {}, 'points');
          break;
      }
    } finally {
      this.acting.delete(key);
    }
    this.deps.refresh(sessionId, url);
  }

  private ask(sessionId: string, prompt: string, shown: string) {
    if (this.deps.busy(sessionId)) throw new Error(st.git.sessionBusy);
    this.deps.ask(sessionId, prompt, shown);
  }

  private threadText(points: readonly PrPoint[]): string {
    return points.flatMap(({ thread }) => (thread ? [st.git.thread(thread.id, thread.path, thread.line, thread.comments.map((comment) => `${comment.author}: ${comment.body.slice(0, COMMENT)}`))] : [])).slice(0, THREADS).join('\n\n');
  }

  private triage(sessionId: string, detail: PrDetail) {
    const waiting = boardOf(detail, this.of(sessionId, detail.url)).unsorted;
    if (!waiting.length) return;
    const tag = dataTag();
    this.ask(sessionId, st.git.triage(detail.number, detail.repo, detail.url, tag, dataBlock(tag, this.threadText(waiting))), st.git.triageShown(detail.number, waiting.length));
    this.set(sessionId, detail.url, { busy: 'triage' }, 'problem');
  }

  private reviewOther(sessionId: string, detail: PrDetail) {
    this.ask(sessionId, st.git.reviewOther(detail.number, detail.repo, detail.url), st.git.reviewShown(detail.number, detail.author));
    this.set(sessionId, detail.url, { busy: 'review' }, 'points', 'problem');
  }

  /** Has the session fix these points and commit, without pushing. */
  private async fix(sessionId: string, detail: PrDetail, asked: readonly string[], auto: boolean) {
    const { url } = detail, pilot = this.of(sessionId, url), link = this.link(sessionId, url);
    if (pilot.fix) throw new Error(st.git.fixOpen);
    if (!detail.root) throw new Error(st.git.notHere(detail.head));
    const board = boardOf(detail, pilot);
    const chosen = [...fixable(board), ...board.elsewhere, ...board.ask, ...board.leave].filter((point) => asked.includes(point.id));
    if (!chosen.length) throw new Error(st.git.nothingToFix);
    const from = await this.deps.git.head(detail.root);
    if (!from) throw new Error(st.git.failed);
    const tag = dataTag(), checks = chosen.flatMap((point) => (point.check ? [point.check] : []));
    const logs = await Promise.all(checks.slice(0, LOGS).map(async (check) => st.git.log(checkId(check.name), await this.deps.github.log(link, check))));
    const others = checks.slice(LOGS).map((check) => st.git.log(checkId(check.name), check.url ? st.git.logElsewhere(check.url) : ''));
    const threads = chosen.filter((point) => point.thread);
    const decided = chosen.flatMap((point) => (point.choice ? [st.git.decided(point.id, point.choice)] : []));
    const parts = [
      chosen.some((point) => point.kind === 'conflict') ? st.git.fixConflict(detail.base) : '',
      checks.length ? `${st.git.fixChecks}\n\n${dataBlock(tag, [...logs, ...others].join('\n\n'))}` : '',
      threads.length ? `${st.git.fixThreads(auto)}\n\n${dataBlock(tag, this.threadText(threads))}` : '',
      decided.length ? `${st.git.decisions}\n${decided.join('\n')}` : '',
    ].filter(Boolean);
    this.ask(sessionId, st.git.fix(detail.number, detail.repo, url, detail.head, tag, parts.join('\n\n')), st.git.fixShown(detail.number, chosen.length, auto));
    this.spentAt.set(keyOf(sessionId, url), this.deps.spent(sessionId));
    this.set(sessionId, url, { fix: { status: 'working', items: chosen.map((point) => point.id), from, at: this.now(), replies: {}, ...(auto ? { auto: true as const } : {}) }, ...(auto ? { attempts: pilot.attempts + 1 } : {}) }, 'stopped', 'problem');
  }

  private now() { return (this.deps.now ?? Date.now)(); }

  /** What the session says of the points, while it sorts or fixes them (the pull_request_points tool); how many it kept. */
  report(sessionId: string, url: string, raw: unknown): number {
    const detail = this.known(sessionId, url);
    if (!detail) throw new Error(st.forges.notLinked);
    const verdicts = readVerdicts(raw, detail), pilot = this.of(sessionId, url);
    const replies = Object.fromEntries(Object.entries(verdicts).flatMap(([id, { reply }]) => (reply && id !== CONFLICT && !id.startsWith('check:') ? [[id, reply]] : [])));
    this.set(sessionId, url, { verdicts: { ...pilot.verdicts, ...verdicts }, ...(pilot.fix ? { fix: { ...pilot.fix, replies: { ...pilot.fix.replies, ...replies } } } : {}) });
    return Object.keys(verdicts).length;
  }
  reportReview(sessionId: string, url: string, raw: unknown): number {
    const points = readPoints(raw);
    this.link(sessionId, url);
    this.set(sessionId, url, { points }, 'busy');
    return points.length;
  }

  /** A turn of the session ended: a sort is over, a fix is there to look at (manual) or leaves (automatic). */
  async turnEnded(sessionId: string, how: TurnEnd) {
    for (const [key, pilot] of [...this.pilots]) {
      if (!key.startsWith(`${sessionId} `)) continue;
      const url = key.slice(sessionId.length + 1);
      if (pilot.busy) this.set(sessionId, url, {}, 'busy');
      if (pilot.fix?.status === 'working') await this.fixEnded(sessionId, url, pilot.fix, how).catch((error: unknown) => this.stop(sessionId, url, 'failed', error instanceof Error ? error.message : String(error)));
    }
  }

  private async fixEnded(sessionId: string, url: string, fix: PrFix, how: TurnEnd) {
    const detail = this.known(sessionId, url) ?? await this.read(sessionId, url);
    const pilot = this.of(sessionId, url), key = keyOf(sessionId, url);
    const costUsd = pilot.costUsd + Math.max(0, this.deps.spent(sessionId) - (this.spentAt.get(key) ?? this.deps.spent(sessionId)));
    this.spentAt.delete(key);
    const [commits, left] = detail.root ? await Promise.all([this.deps.git.commits(detail.root, fix.from), this.deps.git.leftovers(sessionId, detail.root)]) : [[], []];
    // what the session said nothing of but was asked to do counts as done
    const verdicts = { ...pilot.verdicts };
    for (const id of fix.items) verdicts[id] ??= { verdict: 'fix', heard: detail.threads.find((thread) => thread.id === id)?.comments.length ?? 0 };
    const replies = Object.fromEntries(Object.entries(pilot.fix?.replies ?? {}).filter(([id]) => verdicts[id]?.verdict !== 'ask'));
    if (!commits.length && !left.length && !Object.keys(replies).length) {
      this.set(sessionId, url, { costUsd, verdicts }, 'fix');
      if (Object.keys(verdicts).some((id) => fix.items.includes(id) && verdicts[id]!.verdict === 'ask')) { this.tell(sessionId, st.git.toldChoice(detail.number, detail.repo)); return; }
      this.stop(sessionId, url, how === 'done' ? 'empty' : 'failed');
      return;
    }
    const ready: PrFix = { ...fix, ...pilot.fix, status: 'ready', commits, files: left.length, replies };
    this.set(sessionId, url, { costUsd, verdicts, fix: ready });
    if (!fix.auto || pilot.mode !== 'auto' || how !== 'done') { this.tell(sessionId, st.git.toldReady(detail.number, detail.repo)); return; }
    await this.push(sessionId, await this.read(sessionId, url), replies);
    this.deps.refresh(sessionId, url);
  }

  private tell(sessionId: string, text: string) { this.deps.notify(sessionId, text); }

  private stop(sessionId: string, url: string, why: NonNullable<PrPilot['stopped']>, problem?: string) {
    const pilot = this.of(sessionId, url);
    if (pilot.stopped === why && !problem) return;
    this.set(sessionId, url, { stopped: why, ...(problem ? { problem } : {}), ...(pilot.fix ? { fix: { ...pilot.fix, status: 'ready' } } : {}) });
    if (pilot.mode === 'auto') this.tell(sessionId, st.git.toldStopped(this.link(sessionId, url).number, st.git.stops[why]));
  }

  /** Commits what the session left, pushes, then answers and settles the threads the fix dealt with. */
  private async push(sessionId: string, detail: PrDetail, given: Record<string, string>) {
    const { url, root } = detail, pilot = this.of(sessionId, url), { fix } = pilot;
    if (!fix || !root) throw new Error(st.git.noFix);
    if (this.deps.busy(sessionId)) throw new Error(st.git.sessionBusy);
    this.set(sessionId, url, { fix: { ...fix, status: 'pushing', replies: given } }, 'problem');
    const link = this.link(sessionId, url);
    try {
      const left = await this.deps.git.leftovers(sessionId, root);
      if (left.length) must(await this.deps.git.commit(root, st.git.fixCommit(detail.number), left.map((file) => file.path)));
      if (await this.deps.git.head(root) !== detail.headSha) must(await this.deps.git.push(root, detail.head));
    } catch (error) {
      this.set(sessionId, url, { fix: { ...fix, status: 'ready', replies: given } });
      throw error;
    }
    const head = await this.deps.git.head(root);
    const failures: string[] = [];
    for (const thread of detail.threads) {
      const verdict = pilot.verdicts[thread.id]?.verdict, taken = fix.items.includes(thread.id), text = given[thread.id] ?? '';
      if (thread.resolved || verdict === 'ask' || (!taken && !text)) continue;
      const settles = taken && verdict !== 'leave';
      if (!text && !settles) continue;
      try { await this.deps.github.reply(link, thread, text, settles); } catch (error) { failures.push(error instanceof Error ? error.message : String(error)); }
    }
    this.set(sessionId, url, { heads: [...pilot.heads, head].slice(-KEPT), verdicts: without(pilot.verdicts, CONFLICT), choices: Object.fromEntries(Object.entries(pilot.choices).filter(([id]) => !fix.items.includes(id))) }, 'fix', 'stopped');
    if (failures.length) this.set(sessionId, url, { problem: st.git.notAnswered(failures.length, failures[0]!) });
  }

  private async cancelFix(sessionId: string, detail: PrDetail) {
    const { fix } = this.of(sessionId, detail.url);
    if (!fix || !detail.root) throw new Error(st.git.noFix);
    if (this.deps.busy(sessionId)) throw new Error(st.git.sessionBusy);
    if (await this.deps.git.head(detail.root) !== fix.from) must(await this.deps.git.drop(detail.root, fix.from));
    this.set(sessionId, detail.url, {}, 'fix');
  }

  /** The automatic mode, after a read: takes on what waits, merges if allowed, or stops and says so. */
  async drive(sessionId: string, url: string): Promise<void> {
    if (!this.isAuto(sessionId, url) || this.acting.has(keyOf(sessionId, url))) return;
    const detail = await this.read(sessionId, url);
    this.deps.changed(sessionId, url);
    const pilot = this.of(sessionId, url);
    if (pilot.stopped || pilot.fix || pilot.busy || this.deps.busy(sessionId) || detail.state === 'merged' || detail.state === 'closed') return;
    if (!detail.root) return this.stop(sessionId, url, 'failed', st.git.notHere(detail.head));
    if (!pilot.heads.includes(detail.headSha) && detail.moved) return this.stop(sessionId, url, 'moved');
    const board = boardOf(detail, pilot), items = autoItems(board, pilot.options, detail.checks);
    if (items.length) {
      if (pilot.attempts >= PILOT_ATTEMPTS) return this.stop(sessionId, url, 'attempts');
      if (pilot.costUsd >= PILOT_BUDGET_USD) return this.stop(sessionId, url, 'budget');
      return this.fix(sessionId, detail, items, true);
    }
    if (stageOf(detail, pilot, board) !== 'mergeable') return;
    const preferred = this.deps.method?.() ?? '', method = [pilot.method, preferred].find((each) => !!each && detail.methods.includes(each)) || detail.methods[0];
    if (!pilot.options.merge) {
      // just pushed, its checks may not be there yet: told at the next look
      if (pilot.toldReady === detail.headSha || this.seenReady.get(keyOf(sessionId, url)) !== detail.headSha) { this.seenReady.set(keyOf(sessionId, url), detail.headSha); return; }
      this.set(sessionId, url, { toldReady: detail.headSha });
      this.tell(sessionId, st.git.toldMergeable(detail.number, detail.repo));
      return;
    }
    if (method && detail.canWrite && checksState(detail.checks) === 'success') {
      await this.deps.github.merge(this.link(sessionId, url), method, detail.headSha);
      this.tell(sessionId, st.git.toldMerged(detail.number, detail.repo));
      this.deps.refresh(sessionId, url);
    }
  }
}

function must(outcome: GitOutcome) { if (!outcome.ok) throw new Error(outcome.why); }
