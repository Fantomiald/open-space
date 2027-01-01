// What the page shows of the sessions on a branch of their own (worktrees): when the launcher isolates a new
// one, the card at the end of an isolated session's thread, what switching it off asks, and the cleaning panel's rows.
// Pure functions, tested without a DOM (src/state/worktrees.test.ts).
import type { BranchRow, BranchStatus, FolderRepo, IsolateMode, QueueStage, SessionInfo } from '../../shared/protocol.ts';
import { isInside, worktreeNames } from '../../shared/worktrees.ts';
import { isWorking } from './queue.ts';

/** The sessions that work in a repository's main checkout (resting ones too: their folder is the same), the latest first. */
export function occupants(sessions: readonly SessionInfo[], repo: Pick<FolderRepo, 'root'>, except?: string): SessionInfo[] {
  return sessions
    .filter((session) => session.id !== except && !session.worktree && isInside(session.cwd, repo.root))
    .sort((a, b) => b.stateSince - a.stateSince);
}

export const startsIsolated = (mode: IsolateMode, repo: FolderRepo | null | undefined, taken: number) =>
  !!repo?.branch && (mode === 'always' || (mode === 'busy' && taken > 0));

/** The branch a new session would get, as the server will name it (before a suffix if it is taken). */
export const branchPreview = (name: string, about: string) => worktreeNames(name, about).branch;

/** What an isolated session's branch has to show: news (commits or changes), or nothing. */
export const hasNews = (status: BranchStatus | undefined) => !!status && (status.ahead > 0 || status.dirty > 0);

/** What "Later" remembers of a branch: the card comes back once the branch changes. */
export const branchSignature = (status: BranchStatus) => `${status.head}:${status.ahead}:${status.dirty}:${status.files}`;

/**
 * The card at the end of an isolated session's thread: ready to merge (it waits, its branch has news, not put off
 * with "Later"), its place in the queue (while it works too), or a merge that failed (with Try again); none while it
 * works or merges.
 */
export type BranchCard = { kind: 'ready'; status: BranchStatus } | { kind: 'queued' } | { kind: 'failed' } | null;

export function branchCard(session: SessionInfo, snoozed: string | undefined): BranchCard {
  const worktree = session.worktree;
  if (!worktree) return null;
  if (worktree.merge?.step === 'failed') return { kind: 'failed' };
  if (worktree.merge?.step === 'queued') return { kind: 'queued' };
  if (worktree.merge || session.state !== 'wait' || isWorking(session) || session.queued?.length) return null;
  const { status } = worktree;
  if (!status || !hasNews(status) || snoozed === branchSignature(status)) return null;
  return { kind: 'ready', status };
}

/** Busy for the queue: it works, asks something, has a message waiting, or its branch is still being set up. */
const isBusy = (session: SessionInfo) => session.state === 'perm' || isWorking(session) || !!session.queued?.length || !!session.worktree?.settingUp;

/** What the queue shows of a session, null out of it; `working`: its turn cannot come before its own work ends. */
export function queueStage(session: SessionInfo): QueueStage | 'working' | null {
  const merge = session.worktree?.merge;
  if (merge?.step !== 'queued') return null;
  return merge.stage === 'waiting' && isBusy(session) ? 'working' : merge.stage;
}

/** Whether "Merge when ready" has something to take, now or once the session has finished. */
export const canQueue = (session: SessionInfo) => {
  const worktree = session.worktree;
  return !!worktree && (!worktree.merge || worktree.merge.step === 'failed') && (isBusy(session) || !worktree.status || hasNews(worktree.status));
};

/** The queue a session is in, or would join: the queued sessions of its computer, repository and base, the first one first. */
export function queueOf(sessions: readonly SessionInfo[], { machine, worktree }: SessionInfo): { session: SessionInfo; place: number }[] {
  const since = ({ worktree: each }: SessionInfo) => (each?.merge?.step === 'queued' ? each.merge.at : 0);
  return sessions
    .filter((each) => queueStage(each) && each.machine === machine && each.worktree?.mainRoot === worktree?.mainRoot && each.worktree?.base === worktree?.base)
    .sort((a, b) => since(a) - since(b) || (a.id < b.id ? -1 : 1))
    .map((session, index) => ({ session, place: index + 1 }));
}

/** Switching off an isolated session asks what becomes of its branch when it has work on it (or when that is not known yet); a folder that was there before it stays. */
export const asksBeforeSwitchingOff = (session: SessionInfo) => !!session.worktree && !session.worktree.own && (!session.worktree.status || hasNews(session.worktree.status) || !!session.worktree.status.localFiles?.length);

export const shownFiles = (files: readonly string[]) => `${files.slice(0, 5).join(', ')}${files.length > 5 ? '…' : ''}`;

/** Where a session's folder is for the user: the main checkout's folder for one in a worktree (made by Snowkite or not), not the worktree. */
export const shownFolder = (session: SessionInfo) => session.worktree?.home ?? session.checkout ?? session.cwd;

/** How a session on a branch of the cleaning panel is doing: at work, waiting at its desk, resting, or switched off (none). */
export type RowSession = 'working' | 'ready' | 'resting' | 'off';

export interface BranchLine {
  row: BranchRow;
  session: SessionInfo | null;
  state: RowSession;
  /** who it is for: the session's name, or the one Snowkite noted */
  name: string | null;
  /** a session at work, or a program still using the worktree (Claude Code in a terminal), keeps it: it cannot be checked */
  locked: boolean;
}

/**
 * The rows of the cleaning panel, with the session on each (by its worktree, or the conversation noted on the branch).
 * `machine`: whose repository it is; another computer can have the same paths and branches.
 */
export function branchLines(rows: readonly BranchRow[], sessions: readonly SessionInfo[], machine?: string): BranchLine[] {
  const there = sessions.filter((session) => session.machine === machine);
  return rows.map((row) => {
    const session = there.find((candidate) => {
      const worktree = candidate.worktree;
      if (worktree) return (row.folder !== null && worktree.root === row.folder) || (!!row.branch && worktree.branch === row.branch);
      return false;
    }) ?? null;
    const state: RowSession = !session ? 'off' : isWorking(session) || session.state === 'perm' ? 'working' : session.resting ? 'resting' : 'ready';
    return { row, session, state, name: session?.name ?? row.name ?? null, locked: state === 'working' || !!row.inUse };
  }).sort((a, b) => b.row.at - a.row.at);
}

/** Checked when the panel opens: the merged branches no session is working on. */
export const checkedByDefault = (lines: readonly BranchLine[]) => new Set(lines.filter((line) => line.row.merged && !line.locked).map(keyOf));

export const keyOf = (line: BranchLine) => `${line.row.branch}\u0000${line.row.folder ?? ''}`;

export function loss(lines: readonly BranchLine[], checked: ReadonlySet<string>): { commits: number; files: number; unknown: boolean } {
  const chosen = lines.filter((line) => checked.has(keyOf(line)));
  return {
    commits: chosen.reduce((sum, line) => sum + line.row.ahead, 0),
    files: chosen.reduce((sum, line) => sum + line.row.dirty + (line.row.localFiles?.length ?? 0), 0),
    unknown: chosen.some((line) => line.row.unread),
  };
}
