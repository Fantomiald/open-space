import type { SessionInfo } from '../../shared/protocol.ts';
import { inputOfTeam, type Team, type TeamInput } from '../../shared/teams.ts';
import { isWorking } from './queue.ts';

export interface Writer {
  sessionId: string | null;
  request: string;
  step: 'writing' | 'done' | 'unchanged' | 'failed';
}

export interface TeamWriter extends Writer {
  knownTeams: readonly string[];
  changed: boolean;
}

type TeamWriters = Readonly<Record<string, TeamWriter>>;

export const newTeamWriter = (request: string, teams: readonly Team[]): TeamWriter => ({ sessionId: null, request, knownTeams: teams.map((team) => team.id), changed: false, step: 'writing' });

export const isWriting = (writer: Writer | null | undefined) => writer?.step === 'writing';

const sorted = (value: unknown): unknown => {
  if (Array.isArray(value)) return value.map(sorted);
  if (value === null || typeof value !== 'object') return value;
  return Object.fromEntries(Object.entries(value).filter(([, each]) => each !== undefined).sort(([a], [b]) => (a < b ? -1 : 1)).map(([key, each]) => [key, sorted(each)]));
};

export const teamKey = (team: TeamInput) => JSON.stringify(sorted(team));

export function changedElsewhere(before: readonly Team[], after: readonly Team[], sent: Map<string, string[]>): string[] {
  return after.flatMap((team) => {
    const previous = before.find((each) => each.id === team.id);
    const key = teamKey(inputOfTeam(team));
    if (!previous || teamKey(inputOfTeam(previous)) === key) return [];
    const mine = sent.get(team.id) ?? [];
    const echoed = mine.indexOf(key);
    if (echoed < 0) return [team.id];
    sent.set(team.id, mine.slice(echoed + 1));
    return [];
  });
}

export const markChanged = (writers: TeamWriters, teamIds: readonly string[]): TeamWriters =>
  Object.fromEntries(Object.entries(writers).map(([id, writer]) => [id, isWriting(writer) && teamIds.includes(id) ? { ...writer, changed: true } : writer]));

export const withoutPending = (writers: TeamWriters): TeamWriters =>
  Object.fromEntries(Object.entries(writers).filter(([, writer]) => writer.sessionId !== null || !isWriting(writer)));

export const withoutSession = (writers: TeamWriters, sessionId: string): TeamWriters =>
  Object.fromEntries(Object.entries(writers).filter(([, writer]) => writer.sessionId !== sessionId));

export function writtenBy(writers: TeamWriters, previous: SessionInfo | undefined, session: SessionInfo): string | null {
  const writing = Object.entries(writers).filter(([, writer]) => isWriting(writer));
  const known = writing.find(([, writer]) => writer.sessionId === session.id);
  if (known) return known[0];
  const own = !previous && session.hidden && !session.trigger && !session.team && !session.spawnedBy;
  return own ? writing.find(([, writer]) => writer.sessionId === null)?.[0] ?? null : null;
}

export function writerEnd(previous: SessionInfo | undefined, session: SessionInfo): 'done' | 'failed' | null {
  if (session.state === 'error' || session.turnFailed) return 'failed';
  if (session.state === 'closed' || session.state === 'done') return 'done';
  const wasBusy = !!previous && previous.state !== 'starting' && (previous.state === 'perm' || isWorking(previous));
  return wasBusy && session.state === 'wait' && !isWorking(session) ? 'done' : null;
}

export function writtenTeam(teamId: string, writer: TeamWriter, teams: readonly Team[]): Team | undefined {
  if (!teamId) return teams.find((team) => !writer.knownTeams.includes(team.id));
  return writer.changed ? teams.find((team) => team.id === teamId) : undefined;
}
