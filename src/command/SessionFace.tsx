import { type ReactNode, useCallback } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { sessionStatus, type Status } from '../state/status.ts';
import { useSessions } from '../state/sessions.ts';
import { AgentMark, type MarkSize } from './AgentMark.tsx';
import { Fibre } from './Fibre.tsx';
import { FailedIcon, PauseIcon, PermissionIcon, QuestionIcon, ReadyIcon, StartingIcon } from './Icons.tsx';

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

/** How a state is shown everywhere: a dot in its colour, a circle that turns at work, a small grey dot when nothing is going on. */
const StateDot = ({ status }: { status: Status }) => <i key={status ?? 'idle'} className="cp-state" data-status={status ?? 'idle'} aria-hidden="true" />;

/** A session's state in the room of a small icon (a tab, a menu). */
export function StatusMark({ status, label }: { status: Status; /** said by a screen reader */ label: string }) {
  return <span className="cp-status-mark" role="img" aria-label={label}><StateDot status={status} /></span>;
}

export function StatusPin({ status, resting = false, label }: { status: Status; resting?: boolean; label?: string }) {
  return <span className="cp-pin" data-status={status ?? 'idle'} data-resting={resting} title={label}><StateDot status={status} /></span>;
}

const TILE_ICONS: Record<Exclude<Status, null>, () => ReactNode> = { working: StartingIcon, compacting: StartingIcon, paused: PauseIcon, permission: PermissionIcon, question: QuestionIcon, finished: ReadyIcon, error: FailedIcon };

/** A session's state at the start of its row in the list: a tile in its colour with its icon, light running around it at work. */
export function StatusTile({ status, label }: { status: Status; label: string }) {
  const Icon = status && TILE_ICONS[status];
  return <span className="cp-state-tile" data-status={status ?? 'idle'} title={label}>{Icon ? <Icon /> : <i aria-hidden="true" />}{(status === 'working' || status === 'compacting') && <Fibre />}</span>;
}

export function SessionPin({ session, resting = false, label }: { session: SessionInfo; resting?: boolean; label?: string }) {
  const seen = useSessions((s) => s.seen);
  return <StatusPin status={resting ? null : sessionStatus(session, seen)} resting={resting} label={label} />;
}
