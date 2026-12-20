import type { SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import { attentionKind, attentionQueue, isPaused, isWorking, type AttentionKind, type SeenSequences } from './queue.ts';
import { outsideEndedRuns } from './teams.ts';

export type Status = AttentionKind | 'working' | 'compacting' | 'paused' | null;

export type SessionPlace = 'active' | 'resting' | 'automata';

export function sessionStatus(session: SessionInfo, seen: SeenSequences): Status {
  const kind = attentionKind(session, seen);
  if (kind) return kind;
  if (session.compacting) return 'compacting';
  if (isPaused(session)) return 'paused';
  return isWorking(session) ? 'working' : null;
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
