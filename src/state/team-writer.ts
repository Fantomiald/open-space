import { type Agent, parseAgentFields } from '../../shared/agents.ts';
import type { LoggedEvent, SessionInfo } from '../../shared/protocol.ts';
import type { Dashboard } from '../../shared/dashboards.ts';
import type { Trigger } from '../../shared/triggers.ts';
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
  /** the dashboard it made, or changed */
  made?: string;
}

/** The automation an agent is asked to make, among what the agents write: by pipeline else, '' for a new one. */
export const NEW_AUTOMATION = ':automation';

/** The agent of the library an agent is asked to write up: it saves nothing, its answer is read and reviewed first. */
export const NEW_AGENT = ':agent';

/** The dashboard an agent is asked to make, and before its id (`dashboardKey`) the one it is asked to change. */
export const NEW_DASHBOARD = ':dashboard';
export const dashboardKey = (id: string) => `${NEW_DASHBOARD}:${id}`;
export const isDashboardKey = (key: string) => key.startsWith(NEW_DASHBOARD);

type TeamWriters = Readonly<Record<string, TeamWriter>>;

export const newTeamWriter = (request: string, teams: readonly { id: string }[]): TeamWriter => ({ sessionId: null, request, knownTeams: teams.map((team) => team.id), changed: false, step: 'writing' });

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

/** The dashboards told again: the one an agent is asked to change did. */
export const markDashboards = (writers: TeamWriters, before: readonly Dashboard[], after: readonly Dashboard[]): TeamWriters =>
  markChanged(writers, after.filter((each) => JSON.stringify(before.find(({ id }) => id === each.id)) !== JSON.stringify(each)).map(({ id }) => dashboardKey(id)));

export const writtenDashboard = (key: string, writer: TeamWriter, dashboards: readonly Dashboard[]): Dashboard | undefined =>
  dashboards.find(({ id }) => (key === NEW_DASHBOARD ? !writer.knownTeams.includes(id) : writer.changed && dashboardKey(id) === key));

/** What an answer that ends with an agent says of it; null when it does not. Its model is the user's to choose. */
export function writtenAgent(answer: string): Omit<Agent, 'id'> | null {
  const end = answer.lastIndexOf('}');
  for (let start = answer.indexOf('{'); start >= 0 && start < end; start = answer.indexOf('{', start + 1)) {
    try {
      const fields = parseAgentFields(JSON.parse(answer.slice(start, end + 1)));
      if (fields?.prompt.trim()) return { ...fields, model: '', effort: '' };
    } catch {}
  }
  return null;
}

/** The last thing a session said itself. */
export const lastSaid = (events: readonly LoggedEvent[]): string => {
  const said = events.findLast(({ ev }) => ev.k === 'say' && ev.who === 'chef')?.ev;
  return said?.k === 'say' ? said.text : '';
};

export const writtenAutomation = (writer: TeamWriter, triggers: readonly Trigger[]): Trigger | undefined => triggers.find((trigger) => !writer.knownTeams.includes(trigger.id));

export function writtenTeam(teamId: string, writer: TeamWriter, teams: readonly Team[]): Team | undefined {
  if (!teamId) return teams.find((team) => !writer.knownTeams.includes(team.id));
  return writer.changed ? teams.find((team) => team.id === teamId) : undefined;
}
