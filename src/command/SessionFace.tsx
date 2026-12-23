import { type ReactNode, useCallback } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { sessionStatus, type Status } from '../state/status.ts';
import { useSessions } from '../state/sessions.ts';
import { AgentMark, type MarkSize } from './AgentMark.tsx';
import { FailedIcon, PauseIcon, QuestionIcon, ReadyIcon, StartingIcon, PermissionIcon } from './Icons.tsx';
import { Fibre } from './Fibre.tsx';

export interface TeamFace { name: string; agent?: string; job?: string; command?: string; script?: unknown }
const NO_FACES: readonly TeamFace[] = [];

export function useTeamFace(_teamId: string, members: readonly TeamFace[] = NO_FACES) {
  const agents = useSessions((s) => s.agents);
  return useCallback((name: string, agent?: string, size: MarkSize = 'md') => {
    const member = members.find((each) => each.name === name);
    const role = agents.find((each) => each.id === (agent ?? member?.agent))?.role;
    return <AgentMark name={name} about={[member?.job, role, member?.command]} size={size} script={member?.script !== undefined} />;
  }, [agents, members]);
}

const STATUS_ICONS: Partial<Record<Exclude<Status, null>, () => ReactNode>> = { working: StartingIcon, compacting: StartingIcon, paused: PauseIcon, permission: PermissionIcon, question: QuestionIcon, finished: ReadyIcon, error: FailedIcon };

/** A session's state as an icon alone, in its colour (a tab, a menu). */
export function StatusMark({ status, label }: { status: Status; /** said by a screen reader */ label: string }) {
  const icon = status ? STATUS_ICONS[status] : undefined;
  return icon ? <span className="cp-status-mark" data-status={status} role="img" aria-label={label}>{icon()}</span> : null;
}

export function StatusPin({ status, resting = false, label, tile = false }: { status: Status; resting?: boolean; label?: string; tile?: boolean }) {
  const icon = tile && status ? STATUS_ICONS[status] : undefined;
  return (
    <span className="cp-pin" data-status={status ?? 'idle'} data-resting={resting} data-tile={tile || undefined} title={label}>
      {icon ? <span key={status ?? 'idle'} className="cp-pin__icon">{icon()}</span> : <span key={status ?? 'idle'} className="cp-pin__dot" />}
      {tile && (status === 'working' || status === 'compacting') && <Fibre />}
    </span>
  );
}

export function SessionPin({ session, resting = false, label, tile = false }: { session: SessionInfo; resting?: boolean; label?: string; tile?: boolean }) {
  const seen = useSessions((s) => s.seen);
  return <StatusPin status={resting ? null : sessionStatus(session, seen)} resting={resting} label={label} tile={tile} />;
}
