// The pre-review (shared/pre-review.ts): at the end of a turn that changed files, or when the user asks, another agent
// than the session's reads its diff since the last review, read only, through the same drivers as the delegated
// reviews (server/workers), and says how risky it looks. It never writes to the session nor wakes it: the result goes
// on the session (SessionInfo.preReview, review) and in its thread. Each turn's end also keeps what the user has not
// looked at yet (SessionInfo.review), for the "To review" part of the sessions list.
import { randomUUID } from 'node:crypto';
import path from 'node:path';
import type { FileChange, SessionChanges, WorkerCli } from '../shared/protocol.ts';
import type { Provider } from '../shared/providers.ts';
import {
  diffHashes, maxRisk, movedFiles, parsePreReviewAnswer, pickReviewer, type PreReview, type PreReviewCause, type PreReviewRefusal, preReviewStarts, type PreReviewSettings, type ReviewMark,
} from '../shared/pre-review.ts';
import { st } from './i18n/index.ts';
import { isModelName } from './workers/registry.ts';
import type { WorkerDriver, WorkerEvent } from './workers/types.ts';

/** The diff a pre-review reads at most, in characters: past it, the rest is cut and said so. */
export const PRE_REVIEW_DIFF_MAX = 120_000;

/** A session as the pre-review sees it. */
export interface PreReviewHost {
  info(): { cwd: string; turns: number; provider?: WorkerCli; untrusted?: boolean; automated?: boolean; review?: ReviewMark; preReview?: PreReview } | undefined;
  changes(): Promise<SessionChanges>;
  /** writes the ended review in the thread */
  announce(review: PreReview): void;
  setPreReview(review: PreReview): void;
  setReview(mark: ReviewMark | undefined): void;
}

export interface PreReviewDeps {
  host(sessionId: string): PreReviewHost | undefined;
  settings(): PreReviewSettings;
  /** the agents ready to review: found, signed in and switched on */
  drivers(): Partial<Record<WorkerCli, WorkerDriver>>;
  model(cli: WorkerCli): string;
  now?: () => number;
  newId?: () => string;
  log?: (message: string, error?: unknown) => void;
}

/** The diff of the files a review reads, each file under its path in the folder. */
export function reviewDiff(files: readonly FileChange[], cwd: string): string {
  return files.filter((file) => file.patch).map((file) => {
    const name = path.relative(cwd, file.path).split(path.sep).join('/');
    const from = file.status === 'added' ? '/dev/null' : `a/${name}`;
    const to = file.status === 'deleted' ? '/dev/null' : `b/${name}`;
    return `diff --git a/${name} b/${name}\n--- ${from}\n+++ ${to}\n${file.patch}${file.patch.endsWith('\n') ? '' : '\n'}`;
  }).join('');
}

/** The prompt of a pre-review, its diff cut at PRE_REVIEW_DIFF_MAX. */
export function preReviewPrompt(diff: string): string {
  const shown = diff.length > PRE_REVIEW_DIFF_MAX ? `${diff.slice(0, PRE_REVIEW_DIFF_MAX)}\n${st.preReview.diffCut(PRE_REVIEW_DIFF_MAX, diff.length)}` : diff;
  return st.preReview.prompt(shown);
}

/** The review as its run ended: what the agent answered, read; stopped at the cap, what it said by then. */
export function endedReview(running: PreReview, end: Extract<WorkerEvent, { t: 'end' }>): PreReview {
  const answer = parsePreReviewAnswer(end.text);
  const costUsd = end.cost && end.cost.currency.toUpperCase() === 'USD' ? end.cost.amount : undefined;
  const spent = costUsd !== undefined ? { costUsd } : {};
  if (end.capped) return { ...running, status: 'capped', points: answer?.points ?? [], ...(answer ? { risk: answer.risk } : { note: st.preReview.nothingSaid }), ...spent };
  if (end.ok && answer) return { ...running, status: 'done', risk: answer.risk, points: answer.points, ...spent };
  return { ...running, status: 'failed', points: [], note: end.ok ? st.preReview.unreadable : end.error || st.workers.failed, ...spent };
}

/** What the session still holds for the user once a turn changed `moved` files: its whole diff now, one more turn. */
export function nextMark(mark: ReviewMark | undefined, changes: Pick<SessionChanges, 'added' | 'removed' | 'files'>, moved: number, now: number): ReviewMark | undefined {
  if (!changes.files.length) return undefined;
  if (!moved) return mark && { ...mark, added: changes.added, removed: changes.removed, files: changes.files.length };
  return { added: changes.added, removed: changes.removed, files: changes.files.length, turns: (mark?.turns ?? 0) + 1, since: mark?.since ?? now, ...(mark?.risk ? { risk: mark.risk } : {}) };
}

export class PreReviews {
  private readonly deps: PreReviewDeps;
  private readonly running = new Map<string, { stop(): void }>();
  /** each session's files by the hash of their diff at its last turn's end: what the next one changed */
  private readonly lastTurn = new Map<string, Record<string, string>>();

  constructor(deps: PreReviewDeps) {
    this.deps = deps;
  }

  /** A turn ended: what the user has not seen is counted again, and a pre-review starts when the settings say so. */
  async turnEnded(sessionId: string): Promise<void> {
    const host = this.deps.host(sessionId);
    const info = host?.info();
    if (!host || !info) return;
    const changes = await host.changes();
    const hashes = diffHashes(changes.files);
    const before = this.lastTurn.get(sessionId) ?? info.preReview?.covered;
    this.lastTurn.set(sessionId, hashes);
    const mark = nextMark(info.review, changes, movedFiles(hashes, before).length, this.now());
    if (JSON.stringify(mark) !== JSON.stringify(info.review)) host.setReview(mark);
    this.start(sessionId, 'turnEnd', host, changes);
  }

  /** The user asked for a pre-review now: null once it started, else why not. */
  async request(sessionId: string): Promise<string | null> {
    const host = this.deps.host(sessionId);
    if (!host?.info()) return st.preReview.refuse.gone;
    const why = this.start(sessionId, 'demand', host, await host.changes());
    return why ? st.preReview.refuse[why] : null;
  }

  /** The user opened the diff or wrote to the session: nothing left to review for now. */
  seen(sessionId: string): void {
    const host = this.deps.host(sessionId);
    if (host?.info()?.review) host.setReview(undefined);
  }

  stop(sessionId: string): void {
    this.running.get(sessionId)?.stop();
    this.running.delete(sessionId);
    this.lastTurn.delete(sessionId);
  }

  stopAll(): void {
    for (const id of [...this.running.keys()]) this.stop(id);
  }

  private now() {
    return (this.deps.now ?? Date.now)();
  }

  private start(sessionId: string, cause: PreReviewCause, host: PreReviewHost, changes: SessionChanges): PreReviewRefusal | null {
    const info = host.info();
    if (!info) return 'off';
    const settings = this.deps.settings();
    const covered = diffHashes(changes.files);
    const moved = new Set(movedFiles(covered, info.preReview?.covered));
    const drivers = this.deps.drivers();
    const author: Provider = info.provider ?? 'claude';
    const reviewer = pickReviewer(settings.reviewer, author, Object.keys(drivers).filter((cli) => drivers[cli as WorkerCli]) as WorkerCli[]);
    const verdict = preReviewStarts({ when: settings.when, cause, changedFiles: moved.size, running: this.running.has(sessionId), reviewer, untrusted: !!info.untrusted, automated: !!info.automated });
    if (!verdict.start || !reviewer) return verdict.start ? 'noReviewer' : verdict.why;
    const driver = drivers[reviewer];
    if (!driver) return 'noReviewer';
    const files = changes.files.filter((file) => moved.has(file.path));
    const review: PreReview = {
      id: (this.deps.newId ?? (() => `r${randomUUID().slice(0, 8)}`))(), by: reviewer, at: this.now(), turn: info.turns, status: 'running', points: [],
      added: files.reduce((sum, file) => sum + file.added, 0), removed: files.reduce((sum, file) => sum + file.removed, 0), files: files.length, covered,
    };
    const model = this.deps.model(reviewer);
    const run = driver.run({ cwd: info.cwd, kind: 'review', task: '', scope: { uncommitted: true }, prompt: preReviewPrompt(reviewDiff(files, info.cwd)), maxCostUsd: settings.capUsd, ...(isModelName(model) ? { model } : {}) });
    this.running.set(sessionId, run);
    host.setPreReview(review);
    const previous = info.preReview?.covered;
    this.follow(sessionId, review, run.events, previous).catch((error: unknown) => {
      this.deps.log?.('pre-review failed', error);
      this.finish(sessionId, { ...review, status: 'failed', note: error instanceof Error ? error.message : String(error) }, previous);
    });
    return null;
  }

  private async follow(sessionId: string, review: PreReview, events: AsyncIterable<WorkerEvent>, previous: Record<string, string> | undefined) {
    let end: Extract<WorkerEvent, { t: 'end' }> = { t: 'end', ok: false, text: '', error: st.workers.failed, files: [], denied: 0 };
    for await (const event of events) if (event.t === 'end') end = event;
    this.finish(sessionId, endedReview(review, end), previous);
  }

  /** A failed review read nothing: the next one reads from where the last good one stopped. */
  private finish(sessionId: string, ended: PreReview, previous: Record<string, string> | undefined) {
    if (!this.running.delete(sessionId)) return;
    const { covered: _covered, ...rest } = ended;
    const review: PreReview = ended.status === 'failed' ? { ...rest, ...(previous ? { covered: previous } : {}) } : ended;
    const host = this.deps.host(sessionId);
    const info = host?.info();
    if (!host || !info) return;
    host.setPreReview(review);
    host.announce(review);
    const risk = maxRisk(info.review?.risk, review.risk);
    if (info.review && risk !== info.review.risk) host.setReview({ ...info.review, ...(risk ? { risk } : {}) });
  }
}
