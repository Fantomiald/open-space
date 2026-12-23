import type { SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import { attentionKind, attentionQueue, concernsUser, isPaused, isWorking, type AttentionItem, type AttentionKind, type SeenSequences } from './queue.ts';
import { outsideEndedRuns, runNeedsUser, runProgress, runSessions, type RunReason } from './teams.ts';

export type Status = AttentionKind | 'working' | 'compacting' | 'paused' | null;

export type SessionPlace = 'active' | 'resting' | 'automata';

export function sessionStatus(session: SessionInfo, seen: SeenSequences): Status {
  const kind = attentionKind(session, seen);
  if (kind) return kind;
  if (session.compacting) return 'compacting';
  if (isPaused(session)) return 'paused';
  return isWorking(session) ? 'working' : null;
}

const RUN_STATUS: Record<RunReason, Status> = {
  permission: 'permission', question: 'question', go: 'question', blocked: 'question', interrupted: 'question', answer: 'question',
  ko: 'error', failed: 'error', halted: 'paused', waiting: 'paused', working: 'working', finished: 'finished', resting: null,
};
export const runStatus = (reason: RunReason): Status => RUN_STATUS[reason];

export type RunStatuses = ReadonlyMap<string, Status>;
export const NO_STATUSES: RunStatuses = new Map();

export const runStatuses = (runs: readonly TeamRun[], sessions: Readonly<Record<string, SessionInfo>>, seen: SeenSequences): RunStatuses =>
  new Map(runs.filter((run) => !run.ended).map((run) => [run.id, runStatus(runProgress(run, sessions, seen).reason)]));

const TOLD_TOGETHER = ['permission', 'question', 'error', 'finished', 'working', 'compacting'] as const;

/** What several sessions say together: what waits for the user first, then who works. */
export const mostTelling = (statuses: readonly Status[]): (typeof TOLD_TOGETHER)[number] | null => TOLD_TOGETHER.find((status) => statuses.includes(status)) ?? null;

export const attentionOf = (status: Status): AttentionKind | null => (status === 'working' || status === 'compacting' || status === 'paused' ? null : status);

export function userQueue(all: readonly SessionInfo[], runs: readonly TeamRun[], seen: SeenSequences): AttentionItem[] {
  const shown = outsideEndedRuns(all, runs);
  const sessions = Object.fromEntries(all.map((session) => [session.id, session]));
  const live = runs.filter((run) => !run.ended && runSessions(run, sessions).length > 0);
  const known = new Set(live.map((run) => run.id));
  const alone = attentionQueue(shown.filter((session) => !session.team || !known.has(session.team.runId)), seen).filter(concernsUser);
  const together = live.flatMap((run): AttentionItem[] => {
    const progress = runProgress(run, sessions, seen);
    const kind = attentionOf(runStatus(progress.reason));
    if (!kind || !(runNeedsUser(progress) || progress.reason === 'finished' || progress.reason === 'failed')) return [];
    return [{ session: runSessions(run, sessions)[0]!, kind }];
  });
  return [...alone, ...together];
}

const STOPPED: ReadonlySet<SessionInfo['state']> = new Set(['closed', 'done', 'error']);

export function stateGroups(all: readonly SessionInfo[], seen: SeenSequences, place: SessionPlace = 'active'): SessionInfo[][] {
  const resting = (session: SessionInfo) => session.resting === true || (STOPPED.has(session.state) && attentionKind(session, seen) === null);
  const own = all.filter((session) => (place === 'automata') === !!session.trigger);
  if (place === 'resting') return [own.filter(resting).sort((a, b) => a.createdAt - b.createdAt)];
  const sessions = own.filter((session) => !resting(session));
  const queue = attentionQueue(sessions, seen).map(({ session }) => session);
  const queued = new Set(queue.map((session) => session.id));
  const rest = sessions.filter((session) => !queued.has(session.id)).sort((a, b) => a.createdAt - b.createdAt);
  return [
    queue,
    rest.filter(isWorking),
    rest.filter((session) => session.state === 'wait' && !isWorking(session)),
  ];
}

export function restingSessions(all: readonly SessionInfo[], runs: readonly Pick<TeamRun, 'id' | 'ended'>[], seen: SeenSequences, kept?: ReadonlySet<string>): SessionInfo[] {
  return stateGroups(outsideEndedRuns(all.filter((session) => !session.trigger), runs, kept), seen, 'resting')[0] ?? [];
}
