import type { SessionInfo } from '../../shared/protocol.ts';
import { DEFAULT_TEAM, LEAD, newMemberId, type TeamInput, type TeamMember, type TeamRun, type TeamSpot } from '../../shared/teams.ts';
import { attentionKind, isWorking, type SeenSequences } from './queue.ts';

export type RunState = 'working' | 'asking' | 'resting' | 'halted';

export const liveRunOf = (teamId: string, runs: readonly TeamRun[]): TeamRun | null =>
  runs.find((run) => run.teamId === teamId && !run.ended) ?? null;

export const runSessions = (run: TeamRun, sessions: Readonly<Record<string, SessionInfo>>): SessionInfo[] =>
  [run.leadSessionId, ...run.members.map((member) => member.sessionId)].flatMap((id) => (id && sessions[id] ? [sessions[id]] : []));

export function runState(run: TeamRun | null, sessions: Readonly<Record<string, SessionInfo>>, seen: SeenSequences): RunState {
  if (!run || run.ended) return 'resting';
  if (run.halted) return 'halted';
  const own = runSessions(run, sessions);
  if (run.members.some((member) => member.step === 'ready' || member.step === 'interrupted' || member.step === 'blocked') || own.some((session) => attentionKind(session, seen) === 'permission' || attentionKind(session, seen) === 'question')) return 'asking';
  return own.some(isWorking) ? 'working' : 'resting';
}

export function newMember(team: TeamInput, name: string): TeamMember {
  return { id: newMemberId(team.members.map((member) => member.id)), name, job: '', command: '', prompt: '', model: '', effort: '', after: [], afterYou: false };
}

export function freeName(team: Pick<TeamInput, 'lead' | 'members'>, wanted: string): string {
  const used = new Set([team.lead.name, ...team.members.map((member) => member.name)].map((name) => name.toLowerCase()));
  if (!used.has(wanted.toLowerCase())) return wanted;
  let count = 2;
  while (used.has(`${wanted} ${count}`.toLowerCase())) count++;
  return `${wanted} ${count}`;
}

export function withAgent(team: TeamInput, agent: { id: string; name: string }): { team: TeamInput; id: string } {
  const member = { ...newMember(team, freeName(team, agent.name)), agent: agent.id };
  return { team: { ...team, members: [...team.members, member] }, id: member.id };
}

export const newTeamInput = (cwd: string, model: string, permissionMode: TeamInput['permissionMode']): TeamInput =>
  ({ ...DEFAULT_TEAM, cwd, permissionMode, lead: { ...DEFAULT_TEAM.lead, model } });

export function withoutMember(team: TeamInput, id: string): TeamInput {
  return { ...team, members: team.members.filter((member) => member.id !== id).map((member) => ({ ...member, after: member.after.filter((other) => other !== id) })) };
}

export function toggleAfter(team: TeamInput, id: string, other: string): TeamInput {
  return {
    ...team,
    members: team.members.map((member) => (member.id !== id ? member : {
      ...member, after: member.after.includes(other) ? member.after.filter((each) => each !== other) : [...member.after, other],
    })),
  };
}

export function teamRunOf(session: SessionInfo, runs: readonly TeamRun[]): TeamRun | null {
  return session.team ? runs.find((run) => run.id === session.team!.runId) ?? null : null;
}

export function waitsOn(team: Pick<TeamInput, 'members'>, id: string, other: string): boolean {
  const byId = new Map(team.members.map((member) => [member.id, member]));
  const seen = new Set<string>();
  const visit = (current: string): boolean => {
    if (current === other) return true;
    if (seen.has(current)) return false;
    seen.add(current);
    return (byId.get(current)?.after ?? []).some(visit);
  };
  return visit(id);
}

export const FLOW_START = 'start';
export const FLOW_ADD = 'add';
const COLUMN = 340;
const ROW = 110;

export function flowSpots(team: Pick<TeamInput, 'lead' | 'members' | 'start'>): Map<string, TeamSpot> {
  const byId = new Map(team.members.map((member) => [member.id, member]));
  const depth = new Map<string, number>();
  const depthOf = (id: string, trail: Set<string>): number => {
    const known = depth.get(id);
    if (known !== undefined) return known;
    if (trail.has(id)) return 1;
    trail.add(id);
    const after = (byId.get(id)?.after ?? []).filter((other) => byId.has(other));
    const value = after.length ? 1 + Math.max(...after.map((other) => depthOf(other, trail))) : 1;
    depth.set(id, value);
    return value;
  };
  const rows = new Map<number, number>();
  const spots = new Map<string, TeamSpot>();
  for (const member of team.members) {
    const column = depthOf(member.id, new Set());
    const row = rows.get(column) ?? 0;
    rows.set(column, row + 1);
    spots.set(member.id, member.spot ?? { x: column * COLUMN, y: row * ROW });
  }
  const placed = [...spots.values()];
  const top = placed.length ? Math.min(...placed.map((spot) => spot.y)) : 0;
  const bottom = placed.length ? Math.max(...placed.map((spot) => spot.y)) : 0;
  const left = placed.length ? Math.min(...placed.map((spot) => spot.x)) : COLUMN;
  spots.set(FLOW_START, team.start ?? { x: left - COLUMN, y: Math.round((top + bottom) / 2) + 16 });
  spots.set(LEAD, team.lead.spot ?? { x: left - COLUMN, y: top - ROW * 1.4 });
  spots.set(FLOW_ADD, { x: left, y: top });
  return spots;
}

export function linkAfter(team: TeamInput, from: string, to: string): TeamInput | null {
  if (from === to || !team.members.some((member) => member.id === to)) return null;
  if (from === FLOW_START) return { ...team, members: team.members.map((member) => (member.id === to ? { ...member, after: [] } : member)) };
  if (!team.members.some((member) => member.id === from) || waitsOn(team, from, to)) return null;
  const target = team.members.find((member) => member.id === to)!;
  return target.after.includes(from) ? null : toggleAfter(team, to, from);
}

export function placeMember(team: TeamInput, id: string, spot: TeamSpot): TeamInput {
  const spots = flowSpots(team);
  const pinned: TeamInput = {
    ...team,
    start: team.start ?? spots.get(FLOW_START)!,
    lead: { ...team.lead, spot: team.lead.spot ?? spots.get(LEAD)! },
    members: team.members.map((member) => ({ ...member, spot: member.spot ?? spots.get(member.id)! })),
  };
  if (id === FLOW_START) return { ...pinned, start: spot };
  if (id === LEAD) return { ...pinned, lead: { ...pinned.lead, spot } };
  return { ...pinned, members: pinned.members.map((member) => (member.id === id ? { ...member, spot } : member)) };
}

export function outsideEndedRuns<T extends Pick<SessionInfo, 'team' | 'state'>>(sessions: readonly T[], runs: readonly Pick<TeamRun, 'id' | 'ended'>[]): T[] {
  const ended = new Set(runs.filter((run) => run.ended).map((run) => run.id));
  const known = new Set(runs.map((run) => run.id));
  return sessions.filter((session) => !session.team || (known.has(session.team.runId) ? !ended.has(session.team.runId) : session.state !== 'closed'));
}
