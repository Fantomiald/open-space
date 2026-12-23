import { folderName } from '../lib/format.ts';
import { placeOf } from './machines.ts';
import { stateGroups } from './status.ts';
import { attentionKind, type SeenSequences } from './queue.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import { outsideEndedRuns } from './teams.ts';

/**
 * A folder sessions work in, as the header's filter shows it: its name, how many sessions, whether one waits for the user.
 * `folder` tells it apart (placeOf: the same path on a machine is another project), `path` is where it is on its computer.
 */
export interface Project { folder: string; path: string; machine?: string; name: string; count: number; waiting: boolean }

const pathOf = (session: SessionInfo) => session.worktree?.home ?? session.checkout ?? session.cwd;

/** The folder a session works for: the one asked for in the main checkout when it runs on a branch of its own, made by Open Space or not. */
export const projectOf = (session: SessionInfo) => placeOf(session.machine, pathOf(session));

/** Whether a session belongs to the project picked in the header ('' = all of them). */
export const inProject = (session: SessionInfo, project: string) => !project || projectOf(session) === project;

/**
 * The projects of the sessions in a room, by name; two folders with the same name show their parent too ("web/app",
 * "mobile/app"). One on a machine says which, by its name in `machines`.
 */
export function projectsOf(all: readonly SessionInfo[], seen: SeenSequences, runs: readonly Pick<TeamRun, 'id' | 'ended'>[] = [], machines: Readonly<Record<string, { name: string }>> = {}): Project[] {
  const on = ({ machine }: { machine?: string }) => (machine ? ` · ${machines[machine]?.name ?? machine}` : '');
  const sessions = outsideEndedRuns(all, runs);
  const byFolder = new Map<string, Project>();
  // a trigger's finished run is in no room: counted, it would make the pills disagree with the rooms
  const placed = (['active', 'resting', 'automata'] as const).flatMap((room) => stateGroups(sessions, seen, room).flat());
  for (const session of placed) {
    const folder = projectOf(session);
    const project = byFolder.get(folder) ?? { folder, path: pathOf(session), ...(session.machine ? { machine: session.machine } : {}), name: folderName(pathOf(session)) + on(session), count: 0, waiting: false };
    project.count += 1;
    project.waiting ||= attentionKind(session, seen) !== null;
    byFolder.set(folder, project);
  }
  const projects = [...byFolder.values()];
  const shared = new Set(projects.filter((project) => projects.some((other) => other !== project && other.name === project.name)).map(({ name }) => name));
  for (const project of projects) {
    if (shared.has(project.name)) project.name = project.path.split(/[\\/]/).filter(Boolean).slice(-2).join('/') + on(project);
  }
  return projects.sort((a, b) => a.name.localeCompare(b.name));
}

/** The project picked, while sessions of two projects or more are there; otherwise none: the filter is not shown. */
export const activeProject = (projects: readonly Project[], picked: string) => (projects.length > 1 && projects.some((project) => project.folder === picked) ? picked : '');
