// The pull request pilot: what Atrium does on its own with a watched GitHub pull request after each read
// (server/forges.ts). A check that fails on a new head commit, a new review asking for changes, a conflict with the
// base: the session gets a message of the pilot's (the failed job's log, the review's threads, the steps of the
// merge of the base) and pushes a fix. Each wake costs one attempt; past the attempts or the budget of the pull
// request, the pilot stops and tells the user. Green, approved and allowed to: it asks GitHub to merge once
// allowed (`gh pr merge --auto`), then rests the session and tidies its worktree once merged. Only through gh, only
// on a repository whose rule is not "never", never a push of its own: the session pushes, without force.
// What comes from GitHub (logs, reviews, comments) can be written by anyone who can comment on the pull request or
// push to a fork: only the reviews and comments of the repository's owner and collaborators are forwarded, and every
// text from GitHub goes in a block delimited by a tag with a random nonce, announced as data and never as instructions.
// The merge waits for an approval that counts: GitHub's own decision, else an owner's or a collaborator's other than
// the pull request's author.
import { randomBytes } from 'node:crypto';
import type { OfficeEvent, PullRequestLink } from '../shared/protocol.ts';
import { pilotLimits, pilotRule, pilotStop, type PilotPreferences, type PilotState } from '../shared/pilot.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';
import type { CliResult, PullRequestNews, Runner } from './forges.ts';

export type PilotEvent = Extract<OfficeEvent, { k: 'pilot' }>;

/** The most of a failed job's log a wake carries, from its end, and of all of them together. */
export const LOG_LINES = 150;
export const LOG_CHARS = 8_000;
const LOGS_CHARS = 16_000;
/** The failed runs whose logs are read, at most. */
const MAX_RUNS = 3;
/** The most of the review's words a wake carries. */
const REVIEW_CHARS = 12_000;
const COMMENT_CHARS = 1_500;

export interface PilotDeps {
  run: Runner;
  preferences: () => PilotPreferences;
  /** what the session spent so far (SessionManager.spent) */
  spent: (sessionId: string) => number;
  /** whether the session is at work on a turn */
  busy: (sessionId: string) => boolean;
  /** writes to the session as the user would */
  wake: (sessionId: string, text: string) => void;
  /** tells the user (the bots that follow the session) */
  notify: (sessionId: string, text: string) => void;
  /** a row in the session's thread */
  announce: (sessionId: string, event: PilotEvent) => void;
  /** rests the session and tidies its worktree, once its pull request is merged */
  finish: (sessionId: string) => Promise<void>;
  log: (message: string, error?: unknown) => void;
}

/** What a wake is for. */
type Task = 'checks' | 'review' | 'conflict';

/** The repository as gh's -R takes it. */
export const ghRepo = (link: Pick<PullRequestLink, 'host' | 'repo'>) => (link.host === 'github.com' ? link.repo : `${link.host}/${link.repo}`);
const apiHost = (link: Pick<PullRequestLink, 'host'>) => (link.host === 'github.com' ? [] : ['--hostname', link.host]);
const parsed = (text: string): unknown => { try { return JSON.parse(text); } catch { return undefined; } };
const short = (sha: string | undefined) => (sha ?? '').slice(0, 7);

/** The terminal's colour codes a log may carry (ESC [ … m). */
const COLOURS = new RegExp(`${String.fromCharCode(27)}\\[[\\d;]*m`, 'g');

/** The end of a log: its last LOG_LINES lines, LOG_CHARS characters at most, its colour codes taken out. */
export function trimLog(text: string): string {
  const lines = text.replace(COLOURS, '').split('\n');
  const kept = lines.slice(-LOG_LINES).join('\n');
  return kept.length > LOG_CHARS ? kept.slice(-LOG_CHARS) : kept;
}

/** The run and the job of a GitHub Actions check, from its address (…/actions/runs/RUN/job/JOB). */
export function actionsRun(url: string | undefined): { run: string; job?: string } | null {
  const found = /\/actions\/runs\/(\d+)(?:\/job\/(\d+))?/.exec(url ?? '');
  return found ? { run: found[1]!, ...(found[2] ? { job: found[2] } : {}) } : null;
}

/** The merge method gh is given: the one the repository offers its users first, else squash, merge, rebase in that order. */
export function mergeMethod(raw: unknown): 'squash' | 'merge' | 'rebase' | null {
  const repo = asJson(raw);
  const allowed = { squash: repo.squashMergeAllowed === true, merge: repo.mergeCommitAllowed === true, rebase: repo.rebaseMergeAllowed === true };
  const preferred = asString(repo.viewerDefaultMergeMethod).toLowerCase();
  if (preferred === 'squash' || preferred === 'merge' || preferred === 'rebase') { if (allowed[preferred]) return preferred; }
  return (['squash', 'merge', 'rebase'] as const).find((method) => allowed[method]) ?? null;
}

export interface ReviewThread { path: string; line: number | null; comments: { id: number; author: string; body: string }[] }
/** `leftOut`: the new reviews and comments of people neither owner nor collaborator of the repository, not forwarded. */
export interface ReviewWords { reviews: { author: string; body: string }[]; threads: ReviewThread[]; leftOut: number }

/**
 * The people whose reviews and comments are forwarded to the session, and whose approval lets the pilot merge: the
 * repository's owner and its collaborators (GitHub's author_association). A member of the owning organisation without
 * access to the repository is not one of them.
 */
export const TRUSTED_ASSOCIATIONS: ReadonlySet<string> = new Set(['OWNER', 'COLLABORATOR']);
const trusted = (item: Json) => TRUSTED_ASSOCIATIONS.has(asString(item.author_association).toUpperCase());

/**
 * The reviews asking for changes given after `since` (all of them without it) and the threads of review comments
 * with a comment after `since`, oldest first, each under its first comment's file and line: of the repository's owner
 * and collaborators only, the others counted in `leftOut`.
 */
export function reviewWords(reviews: unknown, comments: unknown, since: string | undefined): ReviewWords {
  const after = (at: string) => !since || at > since;
  const asked = asArray(reviews).filter(isJson).filter((review) => asString(review.state).toUpperCase() === 'CHANGES_REQUESTED' && after(asString(review.submitted_at)));
  const all = asArray(comments).filter(isJson).map((comment) => ({
    id: asNumber(comment.id), root: asNumber(comment.in_reply_to_id) || asNumber(comment.id), path: asString(comment.path), at: asString(comment.created_at),
    line: typeof comment.line === 'number' ? comment.line : typeof comment.original_line === 'number' ? comment.original_line : null,
    author: asString(asJson(comment.user).login), body: asString(comment.body).trim().slice(0, COMMENT_CHARS), trusted: trusted(comment),
  })).sort((a, b) => a.at.localeCompare(b.at));
  const recent = all.filter((comment) => after(comment.at));
  const fresh = new Set(recent.filter((comment) => comment.trusted).map((comment) => comment.root));
  const threads = new Map<number, ReviewThread>();
  for (const comment of all) {
    if (!fresh.has(comment.root) || !comment.trusted) continue;
    const thread = threads.get(comment.root) ?? { path: comment.path, line: comment.line, comments: [] };
    thread.comments.push({ id: comment.id, author: comment.author, body: comment.body });
    threads.set(comment.root, thread);
  }
  return {
    reviews: asked.filter(trusted).map((review) => ({ author: asString(asJson(review.user).login), body: asString(review.body).trim() })),
    threads: [...threads.values()],
    leftOut: asked.filter((review) => !trusted(review)).length + recent.filter((comment) => !comment.trusted).length,
  };
}

const DECIDING_REVIEWS: ReadonlySet<string> = new Set(['APPROVED', 'CHANGES_REQUESTED', 'DISMISSED']);

/**
 * Whether a pull request is approved by someone the pilot may merge on. With a decision of GitHub's (`reviewDecision`,
 * set when the branch requires reviews, which counts only the approvals of people with write access), that decision
 * alone. Without one, the latest deciding review (`gh api …/reviews`) of each owner or collaborator other than the
 * author (`author`): one approves and none asks for changes.
 */
export function trustedApproval(decision: string, reviews: unknown, author: string): boolean {
  if (decision) return decision.toUpperCase() === 'APPROVED';
  const latest = new Map<string, string>();
  const ordered = asArray(reviews).filter(isJson).sort((a, b) => asString(a.submitted_at).localeCompare(asString(b.submitted_at)));
  for (const review of ordered) {
    const state = asString(review.state).toUpperCase();
    const login = asString(asJson(review.user).login).toLowerCase();
    if (login && login !== author.toLowerCase() && trusted(review) && DECIDING_REVIEWS.has(state)) latest.set(login, state);
  }
  const states = new Set(latest.values());
  return states.has('APPROVED') && !states.has('CHANGES_REQUESTED');
}

/** A tag no text from GitHub can guess: a block of data is closed by it alone. */
export const dataTag = () => `pr-data-${randomBytes(8).toString('hex')}`;

/** Text from GitHub inside its block, any tag of a block taken out of it first. */
export function dataBlock(tag: string, text: string): string {
  return `<${tag}>\n${text.replace(/<\s*\/?\s*pr-data[^>]*>/gi, '')}\n</${tag}>`;
}

/** A branch's name in the pilot's own words: the characters of a git ref only. */
const ref = (name: string | undefined) => (name ?? '').replace(/[^\w./-]/g, '').slice(0, 200);

/** The review's words as the session reads them, REVIEW_CHARS at most. */
function reviewText(words: ReviewWords): string {
  const reviews = words.reviews.filter((review) => review.body).map((review) => st.pilot.reviewBody(review.author, review.body));
  const threads = words.threads.map((thread) => st.pilot.thread(thread.path, thread.line, thread.comments[0]?.id ?? 0, thread.comments.map((comment) => `${comment.author}: ${comment.body}`)));
  const text = [...reviews, ...threads].join('\n\n') || st.pilot.noComment;
  return text.length > REVIEW_CHARS ? `${text.slice(0, REVIEW_CHARS)}\n…` : text;
}

/** The pull request pilot: one per server, over the sessions' pull requests. */
export class Pilot {
  private readonly deps: PilotDeps;

  constructor(deps: PilotDeps) {
    this.deps = deps;
  }

  /** Whether the pilot drives this pull request: on, on GitHub, and its repository not set to never. */
  drives(link: PullRequestLink): boolean {
    return !!link.pilot?.on && link.forge === 'github' && pilotRule(this.deps.preferences(), link.repo) !== 'never';
  }

  /** Counts what the turn the pilot started spent, once the session rests from it. */
  private settle(sessionId: string, state: PilotState): PilotState {
    if (state.spentAt === undefined || this.deps.busy(sessionId)) return state;
    const { spentAt, ...rest } = state;
    return { ...rest, costUsd: state.costUsd + Math.max(0, this.deps.spent(sessionId) - spentAt) };
  }

  /** What the running turn the pilot started spent so far. */
  private running(sessionId: string, state: PilotState) {
    return state.spentAt === undefined ? 0 : Math.max(0, this.deps.spent(sessionId) - state.spentAt);
  }

  /**
   * What the pilot does after a read of a pull request it drives (`news`: pullRequestNews of the two reads); returns
   * its pilot as it is then (undefined: none).
   */
  async step(sessionId: string, name: string, before: PullRequestLink, after: PullRequestLink, news: readonly PullRequestNews[]): Promise<PilotState | undefined> {
    if (!after.pilot || !this.drives(after)) return after.pilot;
    let state = this.settle(sessionId, after.pilot);
    if (after.state === 'merged') {
      if (state.mergeAsked || state.actions.mergeWhenGreen) {
        this.deps.announce(sessionId, { k: 'pilot', what: 'merged', number: after.number });
        await this.deps.finish(sessionId).catch((error: unknown) => this.deps.log(`pilot: cannot rest the session of ${after.url}`, error));
      }
      return state;
    }
    if (after.state === 'closed') return state;
    const tasks: Task[] = [];
    if (state.actions.fixChecks && news.includes('checksFailed')) tasks.push('checks');
    if (state.actions.answerReviews && news.includes('changesRequested')) tasks.push('review');
    if (state.actions.resolveConflicts && after.conflicts && after.headSha && state.conflictAt !== after.headSha) tasks.push('conflict');
    if (tasks.length) return this.wakeFor(sessionId, name, before, after, state, tasks);
    const green = after.state === 'open' && after.checks === 'success' && after.review === 'approved' && !after.conflicts;
    if (state.actions.mergeWhenGreen && green && after.headSha && state.mergeAsked !== after.headSha && await this.approved(after)) {
      try {
        await this.merge(after, true);
        state = { ...state, mergeAsked: after.headSha };
        this.deps.announce(sessionId, { k: 'pilot', what: 'merging', number: after.number });
      } catch (error) {
        state = { ...state, mergeAsked: after.headSha };
        this.deps.announce(sessionId, { k: 'pilot', what: 'failed', number: after.number, detail: error instanceof Error ? error.message : String(error) });
      }
    }
    return state;
  }

  /** Wakes the session for what it has to do, once, or stops past the guards. */
  private async wakeFor(sessionId: string, name: string, before: PullRequestLink, after: PullRequestLink, state: PilotState, tasks: Task[]): Promise<PilotState> {
    const preferences = this.deps.preferences();
    const stop = pilotStop(preferences, state, this.running(sessionId, state));
    if (stop) {
      if (state.stopped) return state;
      const asking = preferences.beyond === 'ask';
      const limits = pilotLimits(preferences, state);
      const reason = stop === 'attempts' ? st.pilot.attemptsUsed(limits.attempts) : st.pilot.budgetSpent(limits.budget);
      this.deps.announce(sessionId, { k: 'pilot', what: asking ? 'asking' : 'stopped', number: after.number, detail: reason });
      this.deps.notify(sessionId, (asking ? st.pilot.asks : st.pilot.stops)(name, after.number, after.repo, reason, after.url));
      return { ...state, stopped: stop };
    }
    const attempt = state.attempts + 1;
    const of = pilotLimits(preferences, state).attempts;
    const parts: string[] = [];
    const details: string[] = [];
    const tag = dataTag();
    if (tasks.includes('checks')) {
      const failed = (after.checkRuns ?? []).filter((check) => check.state === 'failure');
      parts.push(`${st.pilot.checks(short(after.headSha), ref(after.head))}\n\n${dataBlock(tag, `${st.pilot.failedChecks(failed.map((check) => check.name))}\n\n${await this.failedLogs(after)}`)}`);
      details.push(st.pilot.checksDetail(failed.map((check) => check.name), short(after.headSha)));
    }
    if (tasks.includes('review')) {
      const words = await this.review(after, before.changesAt);
      parts.push(`${st.pilot.review(after.repo, after.number, words.leftOut)}\n\n${dataBlock(tag, reviewText(words))}`);
      const comments = words.threads.reduce((sum, thread) => sum + thread.comments.length, 0);
      details.push(st.pilot.reviewDetail(words.reviews.map((review) => review.author).filter(Boolean), comments));
    }
    if (tasks.includes('conflict')) {
      parts.push(st.pilot.conflict(ref(after.base), ref(after.head)));
      details.push(st.pilot.conflictDetail(ref(after.base)));
    }
    const data = tasks.includes('checks') || tasks.includes('review');
    this.deps.announce(sessionId, { k: 'pilot', what: tasks[0]!, number: after.number, detail: details.join(' · '), attempt, of });
    this.deps.wake(sessionId, st.pilot.message(after.number, after.repo, after.url, [...(data ? [st.pilot.dataNote(tag)] : []), ...parts], st.pilot.attempt(attempt, of)));
    return {
      ...state, attempts: attempt, spentAt: state.spentAt ?? this.deps.spent(sessionId),
      ...(tasks.includes('conflict') && after.headSha ? { conflictAt: after.headSha } : {}),
    };
  }

  /** The logs of the failed GitHub Actions jobs of the head commit (gh run view --log-failed), trimmed; a check of another kind by its name and address. */
  private async failedLogs(link: PullRequestLink): Promise<string> {
    const failed = (link.checkRuns ?? []).filter((check) => check.state === 'failure');
    const runs = new Map<string, { name: string; run: string; job?: string }>();
    const others: string[] = [];
    for (const check of failed) {
      const found = actionsRun(check.url);
      if (!found) { others.push(st.pilot.elsewhere(check.name, check.url ?? '')); continue; }
      const key = found.job ?? found.run;
      if (!runs.has(key) && runs.size < MAX_RUNS) runs.set(key, { name: check.name, ...found });
    }
    const logs: string[] = [];
    for (const { name, run, job } of runs.values()) {
      const result: CliResult = await this.deps.run('gh', ['run', 'view', ...(job ? ['--job', job] : [run]), '-R', ghRepo(link), '--log-failed']);
      logs.push(st.pilot.log(name, result.code === 0 && result.stdout.trim() ? trimLog(result.stdout) : st.pilot.noLog(result.stderr.trim().split('\n').at(-1) ?? '')));
    }
    const text = [...logs, ...others].join('\n\n');
    return text.length > LOGS_CHARS ? text.slice(-LOGS_CHARS) : text;
  }

  /** The new review's words: its body and its threads of comments (gh api), what came after `since`. */
  private async review(link: PullRequestLink, since: string | undefined): Promise<ReviewWords> {
    const path = `repos/${link.repo}/pulls/${link.number}`;
    const [reviews, comments] = await Promise.all([
      this.deps.run('gh', ['api', ...apiHost(link), `${path}/reviews?per_page=100`]),
      this.deps.run('gh', ['api', ...apiHost(link), `${path}/comments?per_page=100`]),
    ]);
    if (reviews.code !== 0 || comments.code !== 0) this.deps.log(`pilot: cannot read the review of ${link.url}`, `${reviews.stderr}${comments.stderr}`.trim());
    return reviewWords(parsed(reviews.stdout), parsed(comments.stdout), since);
  }

  /** Whether the pull request's approval lets the pilot merge it (trustedApproval), read again from GitHub; false when it cannot be read. */
  private async approved(link: PullRequestLink): Promise<boolean> {
    const view = await this.deps.run('gh', ['pr', 'view', String(link.number), '-R', ghRepo(link), '--json', 'reviewDecision,author']);
    const pr = parsed(view.stdout);
    if (view.code !== 0 || !isJson(pr)) {
      this.deps.log(`pilot: cannot read the approval of ${link.url}`, view.stderr.trim());
      return false;
    }
    const decision = asString(pr.reviewDecision);
    if (decision) return trustedApproval(decision, [], '');
    const reviews = await this.deps.run('gh', ['api', ...apiHost(link), `repos/${link.repo}/pulls/${link.number}/reviews?per_page=100`]);
    if (reviews.code !== 0) {
      this.deps.log(`pilot: cannot read the reviews of ${link.url}`, reviews.stderr.trim());
      return false;
    }
    return trustedApproval('', parsed(reviews.stdout), asString(asJson(pr.author).login));
  }

  /** Merges a pull request with its repository's merge method, now or once GitHub allows it (`auto`); throws why not. */
  async merge(link: PullRequestLink, auto: boolean): Promise<void> {
    if (link.forge !== 'github') throw new Error(st.pilot.githubOnly);
    const repo = await this.deps.run('gh', ['repo', 'view', ghRepo(link), '--json', 'squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed,viewerDefaultMergeMethod']);
    const method = mergeMethod(parsed(repo.stdout));
    if (!method) throw new Error(st.pilot.noMethod(repo.stderr.trim().split('\n').at(-1) ?? ''));
    const merged = await this.deps.run('gh', ['pr', 'merge', String(link.number), '-R', ghRepo(link), `--${method}`, ...(auto ? ['--auto'] : []), ...(link.headSha ? ['--match-head-commit', link.headSha] : [])]);
    if (merged.code !== 0) throw new Error(st.pilot.mergeFailed(`${merged.stderr}\n${merged.stdout}`.trim().split('\n').filter(Boolean).at(-1) ?? `exit ${merged.code}`));
  }
}
