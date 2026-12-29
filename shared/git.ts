// What the Git panel shows and does: the repositories a session works in (server/git.ts), a pull request in detail
// (server/pull-request.ts) and its pilot (server/pilot.ts). The rules that sort a pull request's points are here, pure,
// for the server's automatic mode and the page alike.
import type { ChecksState, PullRequestState } from './protocol.ts';

export type GitFileStatus = 'modified' | 'added' | 'deleted' | 'conflict';

/**
 * A changed file, `path` from its repository's root, "/" between names. `mine`: the session wrote it (all of them in
 * its own worktree); `by`: the other session that did, when known.
 */
export interface GitFile { path: string; status: GitFileStatus; added: number; removed: number; patch: string; binary?: true; truncated?: true; mine: boolean; by?: string }
export interface GitCommit { sha: string; subject: string; author: string; at: number; pushed: boolean }
export type GitOperation = 'merge' | 'rebase' | 'cherry-pick' | 'revert';

export interface GitRepo {
  root: string;
  name: string;
  /** null on a detached HEAD */
  branch: string | null;
  /** the branch it leaves from and goes back to ("main"); null when none is known */
  base: string | null;
  onBase: boolean;
  /** commits of the base this branch has not, as last fetched */
  behind: number;
  /** commits not on the remote yet */
  unpushed: number;
  /** its branch exists on the remote */
  published: boolean;
  /** OWNER/REPO and its host, from the origin remote */
  remote?: { host: string; repo: string; path?: string; forge?: 'gitlab' };
  operation?: GitOperation;
  /** not committed */
  files: GitFile[];
  /** files left out past the limit */
  more: number;
  /** the branch's own, the latest first */
  commits: GitCommit[];
  /** how the branch's review before its pull request ended; absent: none yet */
  reviewed?: ReviewEnd;
  /** the autopilot at work on it until its pull request is open (server/autopilot.ts); its pilot goes on then */
  flight?: GitFlight;
  /** what the autopilot may do on it, on or off */
  options?: PilotOptions;
}

export type ReviewEnd = 'clean' | 'fixed' | 'skipped';
export type FlightStep = 'commit' | 'repair' | 'review' | 'fix' | 'open';
export interface GitFlight { options: PilotOptions; step?: FlightStep; attempts: number; costUsd: number; stopped?: PilotStop; problem?: string }

export interface GitState {
  repos: GitRepo[];
  /** files written outside any repository */
  outside: string[];
  /** what a review of the changes says to look at, and whether one is under way */
  points: ReviewPoint[];
  reviewing: boolean;
  /** the session is on what that review found */
  fixing?: true;
}

/** Which changes a list of files shows: what is not committed, the whole branch, one commit, or what came since a commit (a fix). */
export type GitRange = { kind: 'branch' } | { kind: 'commit'; sha: string } | { kind: 'since'; sha: string };

export type GitAction =
  | { kind: 'commit'; root: string; message: string; files: string[]; push: boolean; /** made first, for work started on the base */ branch?: string }
  | { kind: 'push'; root: string }
  /** takes the base's commits in, or those someone else pushed on the branch itself (`own`) */
  | { kind: 'update'; root: string; own?: true }
  | { kind: 'discard'; root: string; path: string }
  | { kind: 'restore'; root: string; undo: string }
  | { kind: 'suggest'; root: string; files: string[]; for: 'commit' | 'pullRequest' }
  | { kind: 'open'; root: string; title: string; body: string; draft: boolean }
  /** handed to the session: the base's conflicts, what a hook refused, a review of what is not committed (by another agent, `by`) */
  | { kind: 'settle'; root: string; files: string[]; own?: true }
  | { kind: 'repair'; root: string; output: string }
  | { kind: 'review'; by?: string }
  /** the points of that review handed to the session, or left as they are; without points, the review is passed */
  | { kind: 'fixPoints'; root: string }
  | { kind: 'passReview'; root: string }
  /** the autopilot of a repository without a pull request yet */
  | { kind: 'fly'; root: string; on: boolean }
  | { kind: 'flyOption'; root: string; option: PilotOption; on: boolean }
  /** a point of that review was looked at */
  | { kind: 'seen'; point: string };

/** How an action ended; `refused`: a hook or git said no, with its last lines; `conflict`: the files both sides changed. */
export type GitOutcome =
  | { ok: true; undo?: string; text?: string; title?: string; url?: string }
  | { ok: false; why: string; refused?: 'commit' | 'push'; conflict?: string[] };

// ── a pull request ──

export type CheckState = 'success' | 'failure' | 'pending' | 'skipped';
export interface PrCheck { name: string; state: CheckState; url?: string; /** its GitHub Actions job, to run again */ job?: string; run?: string; /** the same check fails on the base's last commit */ redOnBase?: true }
export interface PrComment { id: number; author: string; bot?: true; body: string; at: number }
/** What someone wrote: on a line, or in a review's own words (`path` empty). `trusted`: they may write to the repository, or are a known review bot. */
export interface PrThread { id: string; path: string; line: number | null; side: 'old' | 'new'; resolved: boolean; outdated?: true; trusted: boolean; url?: string; comments: PrComment[] }
export type PrReviewState = 'approved' | 'changes_requested' | 'commented' | 'pending';
export interface PrReviewer { login: string; state: PrReviewState }
export const MERGE_METHODS = ['squash', 'merge', 'rebase'] as const;
export type MergeMethod = (typeof MERGE_METHODS)[number];

export interface PrDetail {
  url: string;
  number: number;
  host: string;
  repo: string;
  title: string;
  body: string;
  state: PullRequestState;
  author: string;
  /** the signed-in account, under whose name everything leaves */
  viewer: string;
  mine: boolean;
  canWrite: boolean;
  base: string;
  head: string;
  headSha: string;
  conflicts: boolean;
  /** its branch has commits on GitHub that the folder here has not */
  moved?: true;
  /** GitHub is still working out whether it merges */
  computing: boolean;
  /** GitHub holds the merge back (a review or a check it requires) */
  held: boolean;
  /** a review is required and not given */
  needsReview: boolean;
  checks: PrCheck[];
  threads: PrThread[];
  reviewers: PrReviewer[];
  methods: MergeMethod[];
  added: number;
  removed: number;
  files: number;
  /** the session's folder that holds its branch: where a fix is made; null when none does */
  root: string | null;
  readAt: number;
}

// ── the pilot ──

export type PilotMode = 'manual' | 'auto';
export const PILOT_OPTIONS = ['review', 'checks', 'comments', 'conflicts', 'merge'] as const;
export type PilotOption = (typeof PILOT_OPTIONS)[number];
export type PilotOptions = Record<PilotOption, boolean>;
export const DEFAULT_PILOT_OPTIONS: PilotOptions = { review: true, checks: true, comments: true, conflicts: true, merge: false };
/** Where the automatic mode stops for one pull request and tells the user. */
export const PILOT_ATTEMPTS = 3;
export const PILOT_BUDGET_USD = 2;

export type Verdict = 'fix' | 'ask' | 'leave';
/** What the session thinks of a point: `heard`, how many comments its thread had then (one more, and it is read again). */
export interface PrVerdict { verdict: Verdict; title?: string; reason?: string; reply?: string; options?: string[]; heard: number }
/** What a review of someone's pull request, or of the session's own changes, points at. */
export interface ReviewPoint { id: string; path: string; line: number | null; text: string; root?: string }

export type FixStatus = 'working' | 'ready' | 'pushing';
export interface PrFix { status: FixStatus; items: string[]; /** the commit it started from */ from: string; at: number; replies: Record<string, string>; /** its commits, once ready */ commits?: string[]; files?: number; auto?: true }
export type PilotStop = 'attempts' | 'budget' | 'moved' | 'empty' | 'failed';

export interface PrPilot {
  mode: PilotMode;
  options: PilotOptions;
  attempts: number;
  costUsd: number;
  stopped?: PilotStop;
  /** what went wrong last, in words */
  problem?: string;
  verdicts: Record<string, PrVerdict>;
  choices: Record<string, string>;
  busy?: 'triage' | 'review';
  fix?: PrFix;
  points?: ReviewPoint[];
  /** the heads this pilot pushed or started from: another one is someone else's push */
  heads: string[];
  method?: MergeMethod;
  /** the head the user was told is ready to merge */
  toldReady?: string;
}
export const newPilot = (): PrPilot => ({ mode: 'manual', options: { ...DEFAULT_PILOT_OPTIONS }, attempts: 0, costUsd: 0, verdicts: {}, choices: {}, heads: [] });

export type PrAction =
  | { kind: 'mode'; mode: PilotMode }
  | { kind: 'option'; option: PilotOption; on: boolean }
  | { kind: 'triage' }
  | { kind: 'fix'; items: string[] }
  | { kind: 'choose'; item: string; choice: string }
  | { kind: 'cancelFix' }
  | { kind: 'push'; replies: Record<string, string> }
  | { kind: 'reply'; thread: string; text: string; resolve: boolean }
  | { kind: 'rerun'; check: string }
  | { kind: 'method'; method: MergeMethod }
  /** `title` and `body`: the words of the commit it makes, GitHub's own without them */
  | { kind: 'merge'; method: MergeMethod; headSha: string; title?: string; body?: string }
  | { kind: 'ready' }
  | { kind: 'reopen' }
  | { kind: 'askReview'; login: string }
  | { kind: 'review' }
  | { kind: 'submitReview'; event: 'COMMENT' | 'REQUEST_CHANGES' | 'APPROVE'; body: string; points: { path: string; line: number | null; text: string }[]; headSha: string };

// ── what waits, sorted ──

export type PointKind = 'conflict' | 'check' | 'thread';
export interface PrPoint {
  id: string;
  kind: PointKind;
  thread?: PrThread;
  check?: PrCheck;
  verdict?: PrVerdict;
  choice?: string;
}
export interface PrBoard { ask: PrPoint[]; blocks: PrPoint[]; elsewhere: PrPoint[]; fix: PrPoint[]; unsorted: PrPoint[]; leave: PrPoint[]; done: PrPoint[] }

export const CONFLICT = 'conflict';
export const checkId = (name: string) => `check:${name}`;

/** The checks taken together, those already red on the base left out of the failures. */
export function checksState(checks: readonly PrCheck[]): ChecksState {
  const counted = checks.filter((check) => check.state !== 'skipped');
  if (!counted.length) return checks.length ? 'success' : 'none';
  if (counted.some((check) => check.state === 'failure')) return 'failure';
  return counted.some((check) => check.state === 'pending') ? 'pending' : 'success';
}

/** Whether the pull request's author has the last word in a thread: it waits for the other side, not for them. */
const answered = (thread: PrThread, author: string) => thread.comments.length > 1 && thread.comments.at(-1)?.author === author;

/** Every point of a pull request in its group: what the user decides, what blocks the merge, what to fix, what to leave, what is settled. */
export function boardOf(detail: PrDetail, pilot: PrPilot): PrBoard {
  const board: PrBoard = { ask: [], blocks: [], elsewhere: [], fix: [], unsorted: [], leave: [], done: [] };
  if (detail.conflicts) {
    const verdict = pilot.verdicts[CONFLICT], choice = pilot.choices[CONFLICT];
    (verdict?.verdict === 'ask' && !choice ? board.ask : board.blocks).push({ id: CONFLICT, kind: 'conflict', ...(verdict ? { verdict } : {}), ...(choice ? { choice } : {}) });
  }
  for (const check of detail.checks) {
    if (check.state !== 'failure') continue;
    const id = checkId(check.name);
    (check.redOnBase ? board.elsewhere : board.blocks).push({ id, kind: 'check', check, ...(pilot.verdicts[id] ? { verdict: pilot.verdicts[id] } : {}) });
  }
  for (const thread of detail.threads) {
    const known = pilot.verdicts[thread.id];
    const verdict = known && known.heard >= thread.comments.length ? known : undefined;
    const choice = verdict ? pilot.choices[thread.id] : undefined;
    const point: PrPoint = { id: thread.id, kind: 'thread', thread, ...(verdict ? { verdict } : {}), ...(choice ? { choice } : {}) };
    if (thread.resolved || answered(thread, detail.author)) board.done.push(point);
    else if (!verdict) board.unsorted.push(point);
    else if (verdict.verdict === 'ask' && !choice) board.ask.push(point);
    else if (verdict.verdict === 'leave') board.leave.push(point);
    else board.fix.push(point);
  }
  return board;
}

/** What a fix may take on: the conflict, the checks that fail because of this pull request, the comments to deal with. */
export const fixable = (board: PrBoard): PrPoint[] => [...board.blocks, ...board.fix, ...board.unsorted];

/** Ticked from the start: all of it but what a stranger to the repository wrote. */
export const tickedFirst = (points: readonly PrPoint[]): string[] => points.filter((point) => point.thread?.trusted !== false).map((point) => point.id);

export type PrStage = 'merged' | 'closed' | 'pushing' | 'fixing' | 'ready' | 'decide' | 'broken' | 'comments' | 'draft' | 'checking' | 'waiting' | 'mergeable';

/** The one thing a pull request is at now, the most pressing first. */
export function stageOf(detail: PrDetail, pilot: PrPilot, board: PrBoard = boardOf(detail, pilot)): PrStage {
  if (detail.state === 'merged' || detail.state === 'closed') return detail.state;
  if (pilot.fix) return pilot.fix.status === 'working' ? 'fixing' : pilot.fix.status;
  if (board.ask.length) return 'decide';
  if (board.blocks.length) return 'broken';
  if (board.fix.length || board.unsorted.length) return 'comments';
  if (detail.state === 'draft') return 'draft';
  if (detail.computing || checksState(detail.checks) === 'pending') return 'checking';
  if (detail.needsReview || detail.held || detail.reviewers.some((reviewer) => reviewer.state === 'changes_requested')) return 'waiting';
  return 'mergeable';
}

/** What the automatic mode takes on now, from what its options allow; only what the repository's people and known review bots wrote. */
export function autoItems(board: PrBoard, options: PilotOptions, checks: readonly PrCheck[]): string[] {
  const running = checks.some((check) => check.state === 'pending');
  return fixable(board).filter((point) => {
    if (point.kind === 'conflict') return options.conflicts;
    // a fix waits for all the checks: one push for everything they say
    if (point.kind === 'check') return options.checks && !running;
    return options.comments && point.thread?.trusted === true;
  }).map((point) => point.id);
}

/** A branch's name from what a commit says: "Export des factures" gives "export-des-factures". */
export function branchFrom(message: string): string {
  const plain = (message.split('\n')[0] ?? '').normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  const ticket = /^[A-Za-z][A-Za-z0-9]+-\d+/.exec(plain)?.[0] ?? '';
  const rest = plain.slice(ticket.length).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').split('-').slice(0, 6).join('-');
  return [ticket, rest].filter(Boolean).join('-').slice(0, 60).replace(/-+$/, '') || 'work';
}
