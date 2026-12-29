import { boardOf, checksState, stageOf, type GitRepo, type GitState, type PrDetail, type PrPoint } from '../../shared/git.ts';
import type { LoggedEvent, PullRequestLink } from '../../shared/protocol.ts';
import type { GitPlace, PrEntry, Tone } from './git.ts';

export const GIT_STEPS = ['changes', 'review', 'pull', 'feedback', 'merge'] as const;
export type GitStep = (typeof GIT_STEPS)[number];

export type GitStatus =
  | { kind: 'nothing' | 'merging' | 'review' | 'reviewing' | 'fixingReview' | 'pull' | 'reading' | 'fixReady' | 'pushing' | 'draft' | 'merged' | 'closed' | 'moved' | 'committing' | 'repairing' | 'opening' }
  | { kind: 'files' | 'unpushed' | 'conflicts' | 'found' | 'fixing' | 'decide' | 'comments' | 'red'; count: number }
  | { kind: 'conflict' | 'elsewhere'; base: string }
  | { kind: 'asks'; who: string }
  | { kind: 'checking'; done: number; total: number }
  | { kind: 'waiting'; names: string[]; asked: string[] }
  | { kind: 'ready'; approved: string[] }
  | { kind: 'stopped'; why: 'attempts' | 'budget' | 'moved' | 'empty' | 'failed'; problem?: string };

export interface GitFlow {
  step: GitStep;
  steps: readonly GitStep[];
  status: GitStatus;
  tone: Tone;
  busy: boolean;
  auto: boolean;
  /** the autopilot is on it: nothing is asked of the user */
  driving: boolean;
  over: boolean;
}

/** The pull request a branch is on now: one that ended says nothing of the work done since. */
export function liveLink({ repo, link }: Pick<GitPlace, 'repo' | 'link'>): PullRequestLink | undefined {
  if (!link || link.state === 'open' || link.state === 'draft') return link;
  return repo && (repo.unpushed > 0 || repo.files.some((file) => file.mine)) ? undefined : link;
}

const own = (repo: GitRepo) => repo.files.filter((file) => file.mine && file.status !== 'conflict').length;

function local(repo: GitRepo): Pick<GitFlow, 'step' | 'status' | 'tone'> | null {
  const conflicts = repo.files.filter((file) => file.status === 'conflict').length, files = own(repo);
  if (conflicts) return { step: 'changes', status: { kind: 'conflicts', count: conflicts }, tone: 'warn' };
  if (repo.operation === 'merge' && !files) return { step: 'changes', status: { kind: 'merging' }, tone: 'warn' };
  if (files) return { step: 'changes', status: { kind: 'files', count: files }, tone: 'idle' };
  return repo.unpushed ? { step: 'changes', status: { kind: 'unpushed', count: repo.unpushed }, tone: 'idle' } : null;
}

const authorOf = (point: PrPoint) => point.thread?.comments[0]?.author;

function remote(detail: PrDetail, entry: PrEntry): Pick<GitFlow, 'step' | 'status' | 'tone'> & { busy?: boolean; calm?: boolean } {
  const { pilot } = entry, board = boardOf(detail, pilot), stage = stageOf(detail, pilot, board), step = 'feedback';
  if (stage === 'merged') return { step: 'merge', status: { kind: 'merged' }, tone: 'done' };
  if (stage === 'closed') return { step, status: { kind: 'closed' }, tone: 'idle' };
  if (detail.moved) return { step, status: { kind: 'moved' }, tone: 'warn' };
  if (pilot.mode === 'auto' && pilot.stopped && !pilot.fix) return { step, status: { kind: 'stopped', why: pilot.stopped, ...(pilot.problem ? { problem: pilot.problem } : {}) }, tone: 'warn' };
  switch (stage) {
    case 'fixing': return { step, status: { kind: 'fixing', count: pilot.fix?.items.length ?? 1 }, tone: 'work', busy: true };
    case 'pushing': return { step, status: { kind: 'pushing' }, tone: 'work', busy: true };
    case 'ready': return pilot.mode === 'auto' && pilot.fix?.auto ? { step, status: { kind: 'pushing' }, tone: 'work', busy: true } : { step, status: { kind: 'fixReady' }, tone: 'warn' };
    case 'decide': {
      const who = board.ask.length === 1 ? authorOf(board.ask[0]!) : undefined;
      return { step, status: who ? { kind: 'asks', who } : { kind: 'decide', count: board.ask.length }, tone: 'warn' };
    }
    case 'broken': {
      const red = board.blocks.filter((point) => point.check).length;
      return red ? { step, status: { kind: 'red', count: red }, tone: 'bad' } : { step, status: { kind: 'conflict', base: detail.base }, tone: 'warn' };
    }
    case 'comments': return { step, status: { kind: 'comments', count: board.fix.length + board.unsorted.length }, tone: 'warn' };
    case 'draft': return { step, status: { kind: 'draft' }, tone: 'idle', calm: true };
    case 'checking': {
      const counted = detail.checks.filter((check) => check.state !== 'skipped');
      return { step, status: { kind: 'checking', done: counted.filter((check) => check.state !== 'pending').length, total: counted.length }, tone: 'work', busy: true, calm: true };
    }
    case 'waiting': {
      if (checksState(detail.checks) === 'failure' && !detail.needsReview) return { step, status: { kind: 'elsewhere', base: detail.base }, tone: 'warn', calm: true };
      const names = (state: string) => detail.reviewers.filter((reviewer) => reviewer.state === state).map((reviewer) => reviewer.login);
      return { step, status: { kind: 'waiting', names: names('pending'), asked: names('changes_requested') }, tone: 'idle', calm: true };
    }
    default: return { step: 'merge', status: { kind: 'ready', approved: detail.reviewers.filter((reviewer) => reviewer.state === 'approved').map((reviewer) => reviewer.login) }, tone: 'good', calm: true };
  }
}

const FLYING = { commit: 'committing', repair: 'repairing', open: 'opening' } as const;

/** Where the work of a place stands, from its files to its merge: the step under way and what is said of it. */
export function flowOf(state: GitState, place: GitPlace, entry: PrEntry | undefined): GitFlow {
  const { repo } = place, link = liveLink(place), detail = link && entry?.detail;
  const github = repo ? !!repo.remote : link?.forge === 'github';
  const elsewhere = link ? link.forge !== 'github' : !!repo?.remote?.forge;
  const steps = github ? elsewhere ? GIT_STEPS.slice(0, 3) : GIT_STEPS : GIT_STEPS.slice(0, 2);
  const flow = (found: Pick<GitFlow, 'step' | 'status' | 'tone'> & { busy?: boolean }, auto: boolean, hands = false): GitFlow =>
    ({ step: found.step, status: found.status, tone: found.tone, busy: !!found.busy, steps, auto, driving: auto && !hands, over: found.status.kind === 'merged' });
  const files = repo ? local(repo) : null;
  if (link) {
    if (link.forge !== 'github') return flow(files ?? { step: 'pull', status: { kind: 'pull' }, tone: 'idle' }, false);
    if (!detail || !entry) return flow({ step: 'feedback', status: { kind: 'reading' }, tone: 'idle' }, false);
    const found = remote(detail, entry), auto = entry.pilot.mode === 'auto' && found.status.kind !== 'merged' && found.status.kind !== 'closed';
    if (files && (found.calm || files.status.kind === 'conflicts')) return flow(files, auto, files.status.kind === 'conflicts');
    const hands = ['stopped', 'moved', 'decide', 'asks', 'draft'].includes(found.status.kind) || (found.status.kind === 'ready' && !entry.pilot.options.merge);
    return flow(found, auto, hands);
  }
  const flight = repo?.flight, auto = !!flight;
  if (flight?.stopped) {
    const at = files?.step ?? (repo && !repo.onBase && repo.commits.length ? repo.reviewed ? 'pull' : 'review' : 'changes');
    return flow({ step: at, status: { kind: 'stopped', why: flight.stopped, ...(flight.problem ? { problem: flight.problem } : {}) }, tone: 'warn' }, true, true);
  }
  if (state.reviewing) return flow({ step: 'review', status: { kind: 'reviewing' }, tone: 'work', busy: true }, auto);
  if (state.fixing) return flow({ step: 'review', status: { kind: 'fixingReview' }, tone: 'work', busy: true }, auto);
  if (flight?.step === 'commit' || flight?.step === 'repair' || flight?.step === 'open') return flow({ step: flight.step === 'open' ? 'pull' : 'changes', status: { kind: FLYING[flight.step] }, tone: 'work', busy: true }, true);
  if (state.points.length && !files) return flow({ step: 'review', status: { kind: 'found', count: state.points.length }, tone: 'warn' }, auto);
  if (files) return flow(files, auto, files.status.kind === 'conflicts');
  if (!repo || repo.onBase || !repo.commits.length) return flow({ step: 'changes', status: { kind: 'nothing' }, tone: 'idle' }, auto);
  return repo.reviewed ? flow({ step: 'pull', status: { kind: 'pull' }, tone: 'idle' }, auto) : flow({ step: 'review', status: { kind: 'review' }, tone: 'idle' }, auto);
}

/** The last things the session's agent did in the turn under way, the latest last. */
export function lastActions(events: readonly LoggedEvent[], max = 3): { id: string; tool: string; detail: string }[] {
  const found: { id: string; tool: string; detail: string }[] = [];
  for (let index = events.length - 1; index >= 0 && found.length < max; index--) {
    const { ev } = events[index]!;
    if (ev.k === 'end') break;
    if (ev.k === 'act' && ev.who === 'chef' && ev.detail) found.unshift({ id: ev.id, tool: ev.tool, detail: ev.detail });
  }
  return found;
}
