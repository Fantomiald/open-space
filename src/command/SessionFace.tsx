import { type ReactNode, useCallback } from 'react';
import type { LibraryAgent } from '../../shared/agents.ts';
import type { Look } from '../../shared/look.ts';
import type { CrewMember, SessionInfo } from '../../shared/protocol.ts';
import { DEFAULT_LOOK } from '../design/people-palette.ts';
import { sessionStatus, type Status } from '../room/cast.ts';
import { chibiHead, lookOfStranger } from '../room/chibi.ts';
import { agentCopy, teamLookKey } from '../../shared/teams.ts';
import { STATUS_GLYPHS, WORKING_DOTS } from '../room/status-glyphs.ts';
import { agentLook, strangerMonster, variedLook } from '../state/agents.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, FailedIcon, QuestionIcon, ReadyIcon, StartingIcon } from './Icons.tsx';

export const strangerKey = (session: Pick<SessionInfo, 'id' | 'name' | 'team'>) => (session.team ? teamLookKey(session.team.teamId, session.name) : session.id);

function lookByName(crew: readonly CrewMember[], name: string, stranger: string): Look {
  const member = crew.find((candidate) => !candidate.self && candidate.name === name);
  return member ? member.look ?? DEFAULT_LOOK : lookOfStranger(stranger);
}

export function lookOfSession(session: Pick<SessionInfo, 'id' | 'name' | 'team' | 'agent'>, crew: readonly CrewMember[], agents: readonly LibraryAgent[]): Look {
  const look = agentLook(agents, session.agent ?? session.team?.agent);
  if (look) return variedLook(look, session.team?.copy);
  return session.team ? strangerMonster(strangerKey(session)) : lookByName(crew, session.name, strangerKey(session));
}

export interface TeamFace { name: string; agent?: string; look?: Look }
const NO_FACES: readonly TeamFace[] = [];

export function useTeamFace(teamId: string, members: readonly TeamFace[] = NO_FACES) {
  const agents = useSessions((s) => s.agents);
  return useCallback((name: string, agent?: string) => {
    const look = agentLook(agents, agent) ?? (agent ? members.find((member) => member.name === name)?.look : undefined);
    return chibiHead(look ? variedLook(look, agentCopy(members, name)) : strangerMonster(teamLookKey(teamId, name)));
  }, [agents, teamId, members]);
}

const STATUS_ICONS: Partial<Record<Exclude<Status, null>, () => ReactNode>> = { working: StartingIcon, compacting: StartingIcon, permission: AlertIcon, question: QuestionIcon, finished: ReadyIcon, error: FailedIcon };

/** The sign on a face, the pixels of the round icon on a name tag in the room (its dots bob the same way). */
function Sign({ status }: { status: Exclude<Status, null> }) {
  const pixels = status === 'working' ? WORKING_DOTS.map((x) => [x, 2] as const) : STATUS_GLYPHS[status];
  return (
    <svg className="cp-face__sign" viewBox="-2 -2 9 9" aria-hidden="true">
      {pixels.map(([x, y]) => <rect key={`${x},${y}`} x={x} y={y} width={1} height={1} />)}
    </svg>
  );
}

/** A session's face (the look of the crew member it is named after, as in the room) with its state as a sign on it. */
export function SessionFace({ session, resting = false, signed = true }: { session: SessionInfo; resting?: boolean; signed?: boolean }) {
  const crew = useSessions((s) => s.crew);
  const agents = useSessions((s) => s.agents);
  const seen = useSessions((s) => s.seen);
  const status = signed ? sessionStatus(session, seen) : null;
  return (
    <span className="cp-face" data-status={status ?? 'idle'} data-resting={resting}>
      <img src={chibiHead(lookOfSession(session, crew, agents))} alt="" width={36} height={36} />
      {status && <Sign status={status} />}
      {status && STATUS_ICONS[status] && <span className="cp-face__icon">{STATUS_ICONS[status]!()}</span>}
    </span>
  );
}

export function SessionHead({ session }: { session: SessionInfo }) {
  const crew = useSessions((s) => s.crew);
  const agents = useSessions((s) => s.agents);
  return <img className="cp-detail__face" src={chibiHead(lookOfSession(session, crew, agents))} alt="" width={22} height={22} />;
}

export function TeamFace({ sessions, status }: { sessions: readonly SessionInfo[]; status: Status }) {
  const crew = useSessions((s) => s.crew);
  const agents = useSessions((s) => s.agents);
  const head = (session: SessionInfo) => chibiHead(lookOfSession(session, crew, agents));
  return (
    <span className="cp-face cp-face--team" data-status={status ?? 'idle'} data-count={Math.min(sessions.length, 3)}>
      {sessions.slice(0, 3).map((session) => <img key={session.id} src={head(session)} alt="" width={24} height={24} />)}
      {status && <Sign status={status} />}
      {status && STATUS_ICONS[status] && <span className="cp-face__icon">{STATUS_ICONS[status]!()}</span>}
    </span>
  );
}

export function NameFace({ name, stranger }: { name: string; stranger: string }) {
  const crew = useSessions((s) => s.crew);
  return <img className="cp-name-face" src={chibiHead(lookByName(crew, name, stranger))} alt="" width={24} height={24} />;
}

export function CrewFaces() {
  const crew = useSessions((s) => s.crew);
  const shown = crew.filter((member) => !member.self).slice(0, 3);
  if (!shown.length) return null;
  return <span className="cp-crew-faces" aria-hidden="true">{shown.map((member) => <img key={member.name} src={chibiHead(member.look ?? DEFAULT_LOOK)} alt="" width={44} height={44} />)}</span>;
}
