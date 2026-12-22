// The pre-review (shared/pre-review.ts): when the user asks, or, if they chose so, once a pull request is linked or at the
// end of a turn that changed files, another agent reads the diff, read only, and says how risky it looks: Claude through a `claude -p` of
// its own (server/claude-review.ts), the other agents through the same drivers as the delegated reviews (server/workers).
// It never writes to the session nor wakes it: the result goes on the session (SessionInfo.preReview, review), on the
// pull request it read (PullRequestLink.preReview) and in its thread. Each turn's end also keeps what the user has not
// looked at yet (SessionInfo.review), for the "To review" part of the sessions list.
import { randomUUID } from 'node:crypto';
import path from 'node:path';
import type { FileChange, PullRequestLink, SessionChanges, WorkerCli } from '../shared/protocol.ts';
import { redactor } from '../shared/redact.ts';
import { isWorkerCli, type Provider } from '../shared/providers.ts';
import {
  diffHashes, maxRisk, movedFiles, parsePreReviewAnswer, pickReviewer, type PreReview, type PreReviewCause, type PreReviewRefusal, preReviewStarts, type PreReviewSettings,
  type PullRequestPreReview, type ReviewMark,
} from '../shared/pre-review.ts';
import { st } from './i18n/index.ts';
import { maskPatch, secretPath } from './review-mask.ts';
import { isModelName } from './workers/registry.ts';
import type { WorkerEvent, WorkerRun, WorkerRunOptions } from './workers/types.ts';

/** The diff a pre-review reads at most, in characters: past it, the rest is cut and said so. */
export const PRE_REVIEW_DIFF_MAX = 120_000;
/** The least a pre-review reads, whatever its cap. */
export const PRE_REVIEW_DIFF_MIN = 12_000;
/** What a Claude review costs before its diff, in dollars: its own prompt, the files it opens, its answer. */
const CLAUDE_REVIEW_BASE_USD = 0.12;
/** Characters of diff a dollar buys on Opus: $5 per million tokens written to the cache, about 3 characters a token. */
const DIFF_CHARS_PER_USD = 600_000;

/**
 * How much of the diff a reviewer reads, in characters: for Claude, what its cap can pay for, so that it ends before
 * being stopped with nothing said; the other agents, whose price is not known, read up to PRE_REVIEW_DIFF_MAX.
 */
export function diffLimit(reviewer: Provider, capUsd: number): number {
  if (reviewer !== 'claude') return PRE_REVIEW_DIFF_MAX;
  return Math.min(PRE_REVIEW_DIFF_MAX, Math.max(PRE_REVIEW_DIFF_MIN, Math.round((capUsd - CLAUDE_REVIEW_BASE_USD) * DIFF_CHARS_PER_USD)));
}

/** A session as the pre-review sees it. */
export interface PreReviewHost {
  /** a pull request linked to it */
  pullRequest(url: string): PullRequestLink | undefined;
  info(): { cwd: string; turns: number; provider?: WorkerCli; account?: string; untrusted?: boolean; automated?: boolean; review?: ReviewMark; preReview?: PreReview } | undefined;
  changes(): Promise<SessionChanges>;
  /** writes the ended review in the thread */
  announce(review: PreReview): void;
  /** undefined: back to none, the only one it had was stopped */
  setPreReview(review: PreReview | undefined): void;
  setReview(mark: ReviewMark | undefined): void;
}

/** What runs a review: an agent's WorkerDriver, or Claude's (server/claude-review.ts), which runs on the session's account. */
export interface ReviewDriver { run(options: WorkerRunOptions & { account?: string }): WorkerRun }

export interface PreReviewDeps {
  host(sessionId: string): PreReviewHost | undefined;
  settings(): PreReviewSettings;
  /** who is ready to review: Claude when its CLI was found, the agents found, signed in and switched on */
  drivers(): Partial<Record<Provider, ReviewDriver>>;
  model(cli: WorkerCli): string;
  /** a linked pull request's diff against its base (Forges.pullRequestDiff); null when it cannot be had */
  pullRequestDiff?(cwd: string, link: PullRequestLink): Promise<string | null>;
  /** writes a pull request's pre-review on its link (PullRequests.setPreReview) */
  markPullRequest?(sessionId: string, url: string, mark: PullRequestPreReview | undefined): void;
  /** the masks each line of a diff goes through before it leaves, with the keys Atrium holds now; absent: those of the logs alone */
  mask?(): (text: string) => string;
  now?: () => number;
  newId?: () => string;
  log?: (message: string, error?: unknown) => void;
}

/**
 * The diff of the files a review reads, each file under its path in the folder, through maskPatch with the masks of the
 * logs (shared/redact.ts: keys, tokens, home folders); the files whose name says they hold keys are left out, named.
 */
export function reviewDiff(files: readonly FileChange[], cwd: string, mask: (text: string) => string = redactor()): string {
  const named = files.filter((file) => file.patch).map((file) => ({ file, name: path.relative(cwd, file.path).split(path.sep).join('/') }));
  const secret = named.filter(({ name }) => secretPath(name));
  const diff = named.filter((each) => !secret.includes(each)).map(({ file, name }) => {
    const from = file.status === 'added' ? '/dev/null' : `a/${name}`;
    const to = file.status === 'deleted' ? '/dev/null' : `b/${name}`;
    const patch = maskPatch(name, file.patch, mask);
    return `diff --git a/${name} b/${name}\n--- ${from}\n+++ ${to}\n${patch}${patch.endsWith('\n') ? '' : '\n'}`;
  }).join('');
  return secret.length ? `${diff}${st.preReview.secretFiles(secret.map(({ name }) => name))}` : diff;
}

/** A path as git prints it in a diff's header: in quotes, its bytes past ASCII and its special characters escaped, when it has some. */
function headerPath(printed: string): string {
  const quoted = /^"(.*)"$/.exec(printed.trim())?.[1];
  if (quoted === undefined) return printed.trim();
  const bytes = quoted.split(/(\\[0-7]{3}|\\.)/).map((part) => (/^\\[0-7]{3}$/.test(part) ? Buffer.from([Number.parseInt(part.slice(1), 8)]) : Buffer.from(/^\\["\\]$/.test(part) ? part.slice(1) : part)));
  return Buffer.concat(bytes).toString('utf8');
}

/** The files a section of a unified diff is about, its new path first: two when it renames one. */
function sectionPaths(section: string): string[] {
  const header = section.split(/^@@ /m)[0];
  const sides = [/^\+\+\+ ("?b\/.+)$/m, /^--- ("?a\/.+)$/m].flatMap((side) => side.exec(header)?.[1] ?? []).map((printed) => headerPath(printed).slice(2));
  const renames = [/^(?:rename|copy) to (.+)$/m, /^(?:rename|copy) from (.+)$/m].flatMap((side) => side.exec(header)?.[1] ?? []).map(headerPath);
  const named = /^diff --git "?a\/.+? ("?b\/.+)$/m.exec(header)?.[1];
  const found = [...sides, ...renames];
  return [...new Set(found.length ? found : named ? [headerPath(named).slice(2)] : [])];
}

/**
 * A unified diff as git writes it, through the same masks as reviewDiff, without the files whose name says they hold
 * keys, before or after a rename (named at the end), with its counts.
 */
export function maskedDiff(text: string, mask: (text: string) => string = redactor()): { diff: string; added: number; removed: number; files: number } {
  const sections = text.split(/^(?=diff --git )/m).filter((section) => section.startsWith('diff --git '));
  const secret = sections.filter((section) => sectionPaths(section).some(secretPath));
  const kept = sections.filter((section) => !secret.includes(section));
  const lines = sections.flatMap((section) => section.split('\n'));
  const diff = kept.map((section) => maskPatch(sectionPaths(section)[0] ?? '', section, mask)).join('');
  return {
    diff: secret.length ? `${diff}${diff.endsWith('\n') || !diff ? '' : '\n'}${st.preReview.secretFiles(secret.map((section) => sectionPaths(section)[0] ?? ''))}` : diff,
    added: lines.filter((line) => line.startsWith('+') && !line.startsWith('+++')).length,
    removed: lines.filter((line) => line.startsWith('-') && !line.startsWith('---')).length,
    files: sections.length,
  };
}

/** The prompt of a pre-review, its diff cut at `limit` characters; `pullRequest`: the number of the one it reads. */
export function preReviewPrompt(diff: string, limit = PRE_REVIEW_DIFF_MAX, pullRequest?: number): string {
  const shown = diff.length > limit ? `${diff.slice(0, limit)}\n${st.preReview.diffCut(limit, diff.length)}` : diff;
  return st.preReview.prompt(shown, pullRequest);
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

/** A review that runs, and what the session and the pull request showed before it: what they show again once it is stopped. */
interface Running { id: string; stop(): void; before?: PreReview; pullRequest?: { url: string; key: string; before?: PullRequestPreReview } }

export class PreReviews {
  private readonly deps: PreReviewDeps;
  private readonly running = new Map<string, Running>();
  /** each session's files by the hash of their diff at its last turn's end: what the next one changed */
  private readonly lastTurn = new Map<string, Record<string, string>>();
  /** the pull requests reviewed, or being reviewed, at a head commit (`url#head`): once each */
  private readonly pullRequestHeads = new Set<string>();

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

  /**
   * The user asked for a pre-review now, of the session's changes or of a pull request linked to it (`url`), even one
   * read already: null once it started, else why not.
   */
  async request(sessionId: string, url?: string): Promise<string | null> {
    const host = this.deps.host(sessionId);
    if (!host?.info()) return st.preReview.refuse.gone;
    if (url !== undefined) {
      const link = host.pullRequest(url);
      const refused = link ? await this.pullRequestLinked(sessionId, link, 'demand') : 'nothingNew';
      return refused ? st.preReview.refuse[refused] : null;
    }
    const why = this.start(sessionId, 'demand', host, await host.changes());
    return why ? st.preReview.refuse[why] : null;
  }

  /**
   * A pull request was linked to the session: when the settings say so, its diff against its base is reviewed, once per
   * head commit (a failed review is tried again at the next link). `demand`: the user asked, whatever was read before.
   * Null once it started, else why not.
   */
  async pullRequestLinked(sessionId: string, link: PullRequestLink, cause: 'pullRequest' | 'demand' = 'pullRequest'): Promise<PreReviewRefusal | null> {
    const host = this.deps.host(sessionId);
    const info = host?.info();
    if (!host || !info || !this.deps.pullRequestDiff) return 'off';
    if (link.state === 'merged' || link.state === 'closed') return 'nothingNew';
    const head = link.headSha ?? '';
    const key = `${link.url}#${head}`;
    if (cause === 'pullRequest' && (this.pullRequestHeads.has(key) || (link.preReview?.head === head && link.preReview.status !== 'failed'))) return 'nothingNew';
    const settings = this.deps.settings();
    const reviewer = this.reviewer(info, settings);
    const early = preReviewStarts({ when: settings.when, cause, changedFiles: 1, running: this.running.has(sessionId), reviewer, untrusted: !!info.untrusted, automated: !!info.automated });
    if (!early.start) return early.why;
    this.pullRequestHeads.add(key);
    const raw = await this.deps.pullRequestDiff(info.cwd, link).catch((error: unknown) => { this.deps.log?.('cannot read the diff of a pull request', error); return null; });
    const masked = maskedDiff(raw ?? '', this.deps.mask?.());
    const now = host.info();
    const verdict = now && preReviewStarts({ when: settings.when, cause, changedFiles: masked.files, running: this.running.has(sessionId), reviewer, untrusted: !!now.untrusted, automated: !!now.automated });
    if (!now || !verdict?.start || !reviewer) {
      this.pullRequestHeads.delete(key);
      return verdict && !verdict.start ? verdict.why : 'off';
    }
    const limit = diffLimit(reviewer, settings.capUsd);
    const review: PreReview = {
      ...this.fresh(reviewer, now.turns), added: masked.added, removed: masked.removed, files: masked.files, ...(masked.diff.length > limit ? { cut: true as const } : {}),
      ...(now.preReview?.covered ? { covered: now.preReview.covered } : {}), pullRequest: { url: link.url, number: link.number, head },
    };
    const launched = this.launch(sessionId, host, now, reviewer, review, preReviewPrompt(masked.diff, limit, link.number), settings.capUsd, { url: link.url, key, ...(link.preReview ? { before: link.preReview } : {}) });
    if (!launched) this.pullRequestHeads.delete(key);
    return launched ? null : 'noReviewer';
  }

  /**
   * The user stops the review that runs: nothing is said in the thread, the session and the pull request show what they
   * did before it, and the same changes can be asked again. What it had spent is spent.
   */
  cancel(sessionId: string): void {
    const run = this.running.get(sessionId);
    if (!run) return;
    this.running.delete(sessionId);
    run.stop();
    this.deps.host(sessionId)?.setPreReview(run.before);
    if (!run.pullRequest) return;
    this.pullRequestHeads.delete(run.pullRequest.key);
    this.deps.markPullRequest?.(sessionId, run.pullRequest.url, run.pullRequest.before);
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

  private reviewer(info: NonNullable<ReturnType<PreReviewHost['info']>>, settings: PreReviewSettings): Provider | null {
    const drivers = this.deps.drivers();
    const author: Provider = info.provider ?? 'claude';
    return pickReviewer(settings.reviewer, author, (Object.keys(drivers) as Provider[]).filter((cli) => drivers[cli]));
  }

  private fresh(reviewer: Provider, turn: number): PreReview {
    return { id: (this.deps.newId ?? (() => `r${randomUUID().slice(0, 8)}`))(), by: reviewer, at: this.now(), turn, status: 'running', points: [], added: 0, removed: 0, files: 0 };
  }

  private start(sessionId: string, cause: PreReviewCause, host: PreReviewHost, changes: SessionChanges): PreReviewRefusal | null {
    const info = host.info();
    if (!info) return 'off';
    const settings = this.deps.settings();
    const covered = diffHashes(changes.files);
    const moved = new Set(movedFiles(covered, cause === 'demand' && info.preReview?.status === 'capped' ? undefined : info.preReview?.covered));
    const reviewer = this.reviewer(info, settings);
    const verdict = preReviewStarts({ when: settings.when, cause, changedFiles: moved.size, running: this.running.has(sessionId), reviewer, untrusted: !!info.untrusted, automated: !!info.automated });
    if (!verdict.start || !reviewer) return verdict.start ? 'noReviewer' : verdict.why;
    const files = changes.files.filter((file) => moved.has(file.path));
    const diff = reviewDiff(files, info.cwd, this.deps.mask?.());
    const limit = diffLimit(reviewer, settings.capUsd);
    const review: PreReview = {
      ...this.fresh(reviewer, info.turns), ...(diff.length > limit ? { cut: true as const } : {}), added: files.reduce((sum, file) => sum + file.added, 0), removed: files.reduce((sum, file) => sum + file.removed, 0), files: files.length, covered,
    };
    return this.launch(sessionId, host, info, reviewer, review, preReviewPrompt(diff, limit), settings.capUsd) ? null : 'noReviewer';
  }

  private launch(sessionId: string, host: PreReviewHost, info: NonNullable<ReturnType<PreReviewHost['info']>>, reviewer: Provider, review: PreReview, prompt: string, capUsd: number, pullRequest?: Running['pullRequest']): boolean {
    const driver = this.deps.drivers()[reviewer];
    if (!driver) return false;
    const model = isWorkerCli(reviewer) ? this.deps.model(reviewer) : '';
    const run = driver.run({
      cwd: info.cwd, kind: 'review', task: '', scope: { uncommitted: true }, prompt, maxCostUsd: capUsd, ...(isModelName(model) ? { model } : {}), ...(info.account ? { account: info.account } : {}),
    });
    this.running.set(sessionId, { id: review.id, stop: () => run.stop(), ...(info.preReview ? { before: info.preReview } : {}), ...(pullRequest ? { pullRequest } : {}) });
    host.setPreReview(review);
    if (review.pullRequest) this.deps.markPullRequest?.(sessionId, review.pullRequest.url, pullRequestMark(review));
    const previous = info.preReview?.covered;
    this.follow(sessionId, review, run.events, previous).catch((error: unknown) => {
      this.deps.log?.('pre-review failed', error);
      this.finish(sessionId, { ...review, status: 'failed', note: error instanceof Error ? error.message : String(error) }, previous);
    });
    return true;
  }

  private async follow(sessionId: string, review: PreReview, events: AsyncIterable<WorkerEvent>, previous: Record<string, string> | undefined) {
    let end: Extract<WorkerEvent, { t: 'end' }> = { t: 'end', ok: false, text: '', error: st.workers.failed, files: [], denied: 0 };
    for await (const event of events) if (event.t === 'end') end = event;
    this.finish(sessionId, endedReview(review, end), previous);
  }

  /**
   * A failed review read nothing: the next one reads from where the last good one stopped, and a pull request's is tried
   * again at its next link. A pull request's review raises the risk of what is left to read, or makes it.
   */
  private finish(sessionId: string, ended: PreReview, previous: Record<string, string> | undefined) {
    if (this.running.get(sessionId)?.id !== ended.id) return;
    this.running.delete(sessionId);
    const { covered: _covered, ...rest } = ended;
    const review: PreReview = ended.status === 'failed' ? { ...rest, ...(previous ? { covered: previous } : {}) } : ended;
    if (review.pullRequest) {
      if (review.status === 'failed') this.pullRequestHeads.delete(`${review.pullRequest.url}#${review.pullRequest.head}`);
      this.deps.markPullRequest?.(sessionId, review.pullRequest.url, pullRequestMark(review));
    }
    const host = this.deps.host(sessionId);
    const info = host?.info();
    if (!host || !info) return;
    host.setPreReview(review);
    host.announce(review);
    const risk = maxRisk(info.review?.risk, review.risk);
    if (info.review && risk !== info.review.risk) host.setReview({ ...info.review, ...(risk ? { risk } : {}) });
    else if (!info.review && review.pullRequest && review.risk) host.setReview({ added: review.added, removed: review.removed, files: review.files, turns: 1, since: this.now(), risk: review.risk });
  }
}

/** What a pull request's link keeps of its pre-review. */
export function pullRequestMark(review: PreReview): PullRequestPreReview {
  return { id: review.id, head: review.pullRequest?.head ?? '', status: review.status, points: review.points.length, ...(review.risk ? { risk: review.risk } : {}) };
}
