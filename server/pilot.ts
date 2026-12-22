// The pull request pilot: what Atrium does on its own with a watched GitHub pull request after each read
// (server/forges.ts). A check that failed on the head commit (once all of them finished), a review asking for changes,
// a conflict with the base, each until the session was woken for it: the session gets a message of the pilot's (the
// failed job's log, the review's threads, the steps of the merge of the base) and commits a fix. It pushes it and answers
// the review only once the user agreed, unless the settings or the repository's rule let it (pilotPublishes): how one
// answers changes with the repository. That go is asked for in the message, it is not a lock. Each wake costs one
// attempt; past the attempts or the budget of the pull request, the pilot stops and tells the user. Green, approved and
// allowed to: it asks GitHub to merge once allowed (`gh pr merge --auto`), then rests the session and tidies its
// worktree once merged. Only through gh, only on a repository whose rule is not "never", never a push of its own: the
// session pushes, without force.
// What comes from GitHub (logs, reviews, comments) can be written by anyone who can comment on the pull request or
// push to a fork: only the reviews and comments of the repository's owner, its collaborators and the members of its
// organisation who may write to it are forwarded (none: the user is told, the session is not woken), and every text
// from GitHub goes in a block delimited by a tag with a random nonce, announced as data and never as instructions.
// The merge waits for an approval that counts: GitHub's own decision, else one of those people's, other than the pull
// request's author, on the head commit.
import { randomBytes } from 'node:crypto';
import type { OfficeEvent, PullRequestLink } from '../shared/protocol.ts';
import { pilotLimits, pilotPublishes, pilotRule, pilotStop, type PilotPreferences, type PilotState } from '../shared/pilot.ts';
import { st } from './i18n/index.ts';
import { asArray, asJson, asNumber, asString, isJson, type Json } from './json.ts';
import type { CliResult, Runner } from './forges.ts';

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
/** The organisation's members whose permission on the repository is read, at most. */
const MAX_MEMBERS = 10;

/** What became of a session whose pull request is merged: left to rest, still at work, or its worktree is of another branch. */
export type Finish = 'done' | 'busy' | 'elsewhere';

export interface PilotDeps {
  run: Runner;
  preferences: () => PilotPreferences;
  /** what the session spent so far (SessionManager.spent) */
  spent: (sessionId: string) => number;
  /** whether the session is at work on a turn */
  busy: (sessionId: string) => boolean;
  /** the remote of the session's folder that is the pull request's repository; null when none is */
  remote: (sessionId: string, link: PullRequestLink) => Promise<string | null>;
  /** writes to the session as the user would; throws when the message was not taken */
  wake: (sessionId: string, text: string) => void;
  /** tells the user (the bots that follow the session) */
  notify: (sessionId: string, text: string) => void;
  /** a row in the session's thread */
  announce: (sessionId: string, event: PilotEvent) => void;
  /** rests the session and tidies its worktree, once its pull request is merged */
  finish: (sessionId: string, link: PullRequestLink) => Promise<Finish>;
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
/** `leftOut`: how many new reviews and comments of people the pilot does not forward, `leftOutBy`: who wrote them. */
export interface ReviewWords { reviews: { author: string; body: string }[]; threads: ReviewThread[]; leftOut: number; leftOutBy: string[] }

/**
 * The people whose reviews and comments are forwarded to the session, and whose approval lets the pilot merge: the
 * repository's owner and its collaborators (GitHub's author_association). A member of the owning organisation is
 * MEMBER whatever their access: one of them only when their permission on the repository lets them write (`writers`).
 */
export const TRUSTED_ASSOCIATIONS: ReadonlySet<string> = new Set(['OWNER', 'COLLABORATOR']);
const associationOf = (item: Json) => asString(item.author_association).toUpperCase();
const loginOf = (item: Json) => asString(asJson(item.user).login).toLowerCase();
const trusted = (item: Json, writers: ReadonlySet<string>) => TRUSTED_ASSOCIATIONS.has(associationOf(item)) || (associationOf(item) === 'MEMBER' && writers.has(loginOf(item)));
const NOBODY: ReadonlySet<string> = new Set();

/** The members of the owning organisation among the authors of these reviews and comments, whose permission is to be read. */
export function membersOf(...lists: readonly unknown[]): string[] {
  const members = lists.flatMap(asArray).filter(isJson).filter((item) => associationOf(item) === 'MEMBER').map(loginOf).filter((login) => /^[a-z\d][\w-]*$/.test(login));
  return [...new Set(members)].slice(-MAX_MEMBERS);
}

/** Whether what `gh api …/collaborators/LOGIN/permission` says lets them write to the repository. */
export function mayWrite(raw: unknown): boolean {
  const answer = asJson(raw);
  return [answer.permission, answer.role_name].some((level) => level === 'write' || level === 'maintain' || level === 'admin');
}

/**
 * The reviews asking for changes given after `since` (all of them without it) and the threads of review comments
 * with a comment after `since`, oldest first, each under its first comment's file and line: of the repository's owner
 * and collaborators and of the `writers` only, the others counted in `leftOut`.
 */
export function reviewWords(reviews: unknown, comments: unknown, since: string | undefined, writers: ReadonlySet<string> = NOBODY): ReviewWords {
  const after = (at: string) => !since || at > since;
  const asked = asArray(reviews).filter(isJson).filter((review) => asString(review.state).toUpperCase() === 'CHANGES_REQUESTED' && after(asString(review.submitted_at)));
  const all = asArray(comments).filter(isJson).map((comment) => ({
    id: asNumber(comment.id), root: asNumber(comment.in_reply_to_id) || asNumber(comment.id), path: asString(comment.path), at: asString(comment.created_at),
    line: typeof comment.line === 'number' ? comment.line : typeof comment.original_line === 'number' ? comment.original_line : null,
    author: asString(asJson(comment.user).login), body: asString(comment.body).trim().slice(0, COMMENT_CHARS), trusted: trusted(comment, writers),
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
  const strangers = [...asked.filter((review) => !trusted(review, writers)).map((review) => asString(asJson(review.user).login)), ...recent.filter((comment) => !comment.trusted).map((comment) => comment.author)];
  return {
    reviews: asked.filter((review) => trusted(review, writers)).map((review) => ({ author: asString(asJson(review.user).login), body: asString(review.body).trim() })),
    threads: [...threads.values()],
    leftOut: strangers.length, leftOutBy: [...new Set(strangers.filter(Boolean))].slice(0, 3),
  };
}

const DECIDING_REVIEWS: ReadonlySet<string> = new Set(['APPROVED', 'CHANGES_REQUESTED', 'DISMISSED']);

/**
 * Whether a pull request is approved by someone the pilot may merge on. With a decision of GitHub's (`reviewDecision`,
 * set when the branch requires reviews, which counts only the approvals of people with write access), that decision
 * alone. Without one, the latest deciding review (`gh api …/reviews`) of each owner, collaborator or writer other than
 * the author (`author`): one approves the head commit (`headSha`: what was pushed since an approval was never read) and
 * none asks for changes.
 */
export function trustedApproval(decision: string, reviews: unknown, author: string, headSha: string, writers: ReadonlySet<string> = NOBODY): boolean {
  if (decision) return decision.toUpperCase() === 'APPROVED';
  const latest = new Map<string, Json>();
  const ordered = asArray(reviews).filter(isJson).sort((a, b) => asString(a.submitted_at).localeCompare(asString(b.submitted_at)));
  for (const review of ordered) {
    const state = asString(review.state).toUpperCase();
    const login = loginOf(review);
    if (login && login !== author.toLowerCase() && trusted(review, writers) && DECIDING_REVIEWS.has(state)) latest.set(login, review);
  }
  const deciding = [...latest.values()].map((review) => ({ state: asString(review.state).toUpperCase(), commit: asString(review.commit_id) }));
  return deciding.some(({ state, commit }) => state === 'APPROVED' && !!commit && commit === headSha) && !deciding.some(({ state }) => state === 'CHANGES_REQUESTED');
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

/** Whether the session has failed checks to be woken for: all of the head commit's finished, and it was not woken for them yet. */
const checksDue = (link: PullRequestLink, state: PilotState) => link.checks === 'failure' && !link.checksRunning && !!link.headSha && state.checksAt !== link.headSha;

/** The review asking for changes to deal with, by its time ('' when GitHub gives none); null: none, or dealt with already. */
function reviewDue(link: PullRequestLink, state: PilotState): string | null {
  if (link.review !== 'changes_requested') return null;
  const at = link.changesAt ?? '';
  return state.reviewAt === undefined || at > state.reviewAt ? at : null;
}

/** The state once the head commit's checks were run again: failing once more, they wake the session again. */
function rearmed(state: PilotState, link: PullRequestLink): PilotState {
  if (state.checksAt === undefined || link.checks === 'failure') return state;
  const { checksAt: _checksAt, ...rest } = state;
  return rest;
}

/** The pull request pilot: one per server, over the sessions' pull requests. */
export class Pilot {
  private readonly deps: PilotDeps;
  /** the pull requests whose last wake was refused: the next tries add no row to the thread */
  private readonly refused = new Set<string>();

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
   * What the pilot does after a read of a pull request it drives, from what it is then and what it was already dealt
   * with for, never from what just changed: a stop lifted, a pilot turned on late, a wake refused leave nothing behind.
   * Returns its pilot as it is then (undefined: none).
   */
  async step(sessionId: string, name: string, after: PullRequestLink): Promise<PilotState | undefined> {
    if (!after.pilot || !this.drives(after)) return after.pilot;
    let state = rearmed(this.settle(sessionId, after.pilot), after);
    if (after.state === 'merged') {
      if (state.mergeAsked || state.actions.mergeWhenGreen) {
        const end = await this.finish(sessionId, after);
        this.deps.announce(sessionId, { k: 'pilot', what: 'merged', number: after.number, ...(end === 'elsewhere' ? { detail: st.pilot.mergedElsewhere } : {}) });
        if (end === 'busy') return { ...state, finishing: true };
      }
      return state;
    }
    if (after.state === 'closed') return state;
    const tasks: Task[] = [];
    if (state.actions.fixChecks && checksDue(after, state)) tasks.push('checks');
    if (state.actions.answerReviews && reviewDue(after, state) !== null) tasks.push('review');
    if (state.actions.resolveConflicts && after.conflicts && after.headSha && state.conflictAt !== after.headSha) tasks.push('conflict');
    if (tasks.length) return this.wakeFor(sessionId, name, after, state, tasks);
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

  private finish(sessionId: string, link: PullRequestLink): Promise<Finish> {
    return this.deps.finish(sessionId, link).catch((error: unknown): Finish => { this.deps.log(`pilot: cannot rest the session of ${link.url}`, error); return 'done'; });
  }

  /** Tidies after a merge that was seen while the session was at work, once it no longer is; false: not yet. */
  async finishLater(sessionId: string, link: PullRequestLink): Promise<boolean> {
    return !this.deps.busy(sessionId) && await this.finish(sessionId, link) !== 'busy';
  }

  /**
   * Wakes the session for what it has to do, once, or stops past the guards. What it was woken for is marked only once
   * the message was taken: a refused one is tried again at the next read. A review nobody it may forward wrote wakes
   * nobody and costs no attempt: the user is told, once.
   */
  private async wakeFor(sessionId: string, name: string, after: PullRequestLink, state: PilotState, asked: Task[]): Promise<PilotState> {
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
    const reviewAt = reviewDue(after, state) ?? '';
    const words = asked.includes('review') ? await this.review(after, state.reviewAt || undefined) : null;
    const leftOut = !!words && words.leftOut > 0 && !words.reviews.length && !words.threads.length;
    const known = leftOut ? { ...state, reviewAt } : state;
    if (words && leftOut) this.tellLeftOut(sessionId, name, after, words);
    const tasks = leftOut ? asked.filter((task) => task !== 'review') : asked;
    if (!tasks.length) return known;
    const attempt = state.attempts + 1;
    const of = pilotLimits(preferences, state).attempts;
    const parts: string[] = [];
    const details: string[] = [];
    const tag = dataTag();
    const target = st.pilot.target(ref(after.headRepo ?? (after.crossRepository ? '' : after.repo)), ref(after.head));
    if (tasks.includes('checks')) {
      const failed = (after.checkRuns ?? []).filter((check) => check.state === 'failure');
      parts.push(`${st.pilot.checks(short(after.headSha))}\n\n${dataBlock(tag, `${st.pilot.failedChecks(failed.map((check) => check.name))}\n\n${await this.failedLogs(after)}`)}`);
      details.push(st.pilot.checksDetail(failed.map((check) => check.name), short(after.headSha)));
    }
    if (words && tasks.includes('review')) {
      parts.push(`${st.pilot.review(words.leftOut)}\n\n${dataBlock(tag, reviewText(words))}`);
      const comments = words.threads.reduce((sum, thread) => sum + thread.comments.length, 0);
      details.push(st.pilot.reviewDetail(words.reviews.map((review) => review.author).filter(Boolean), comments));
    }
    if (tasks.includes('conflict')) {
      const remote = ref(await this.deps.remote(sessionId, after) ?? undefined);
      const from = remote || `https://${after.host}/${after.repo}.git`;
      parts.push(st.pilot.conflict(ref(after.base), from, remote ? `${remote}/${ref(after.base) || '<base>'}` : 'FETCH_HEAD'));
      details.push(st.pilot.conflictDetail(ref(after.base)));
    }
    const end = (pilotPublishes(preferences, after.repo) ? st.pilot.publish : st.pilot.askFirst)(target, words && tasks.includes('review') ? st.pilot.reply(after.repo, after.number) : '');
    const data = tasks.includes('checks') || tasks.includes('review');
    const key = `${sessionId} ${after.url}`;
    if (!this.refused.has(key)) this.deps.announce(sessionId, { k: 'pilot', what: tasks[0]!, number: after.number, detail: details.join(' · '), attempt, of });
    try {
      this.deps.wake(sessionId, st.pilot.message(after.number, after.repo, after.url, [...(data ? [st.pilot.dataNote(tag)] : []), ...parts, end], st.pilot.attempt(attempt, of)));
      this.refused.delete(key);
    } catch (error) {
      this.refused.add(key);
      this.deps.log(`pilot: cannot wake the session for ${after.url}`, error);
      return known;
    }
    const { stopped: _stopped, ...rest } = known;
    return {
      ...rest, attempts: attempt, spentAt: state.spentAt ?? this.deps.spent(sessionId),
      ...(tasks.includes('checks') && after.headSha ? { checksAt: after.headSha } : {}),
      ...(tasks.includes('review') ? { reviewAt } : {}),
      ...(tasks.includes('conflict') && after.headSha ? { conflictAt: after.headSha } : {}),
    };
  }

  /** Tells the user, in the thread and through the bots, that a review was not given to the session. */
  private tellLeftOut(sessionId: string, name: string, link: PullRequestLink, words: ReviewWords) {
    this.deps.announce(sessionId, { k: 'pilot', what: 'leftOut', number: link.number, detail: st.pilot.leftOutDetail(words.leftOutBy, words.leftOut) });
    this.deps.notify(sessionId, st.pilot.leftOutTold(name, link.number, link.repo, link.url));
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
    const [given, said] = [parsed(reviews.stdout), parsed(comments.stdout)];
    return reviewWords(given, said, since, await this.writers(link, given, said));
  }

  /** The organisation's members among the authors of these reviews and comments who may write to the repository; one whose permission cannot be read may not. */
  private async writers(link: PullRequestLink, ...lists: readonly unknown[]): Promise<ReadonlySet<string>> {
    const checked = await Promise.all(membersOf(...lists).map(async (login) => {
      const answer = await this.deps.run('gh', ['api', ...apiHost(link), `repos/${link.repo}/collaborators/${login}/permission`]);
      return answer.code === 0 && mayWrite(parsed(answer.stdout)) ? login : '';
    }));
    return new Set(checked.filter(Boolean));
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
    if (decision) return trustedApproval(decision, [], '', '');
    const reviews = await this.deps.run('gh', ['api', ...apiHost(link), `repos/${link.repo}/pulls/${link.number}/reviews?per_page=100`]);
    if (reviews.code !== 0) {
      this.deps.log(`pilot: cannot read the reviews of ${link.url}`, reviews.stderr.trim());
      return false;
    }
    const given = parsed(reviews.stdout);
    return trustedApproval('', given, asString(asJson(pr.author).login), link.headSha ?? '', await this.writers(link, given));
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
