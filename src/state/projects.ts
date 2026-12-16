import { folderName } from '../lib/format.ts';
import { stateGroups } from '../room/cast.ts';
import { attentionKind, type SeenSequences } from './queue.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import { outsideEndedRuns } from './teams.ts';

/** A folder sessions work in, as the header's filter shows it: its name, how many sessions, whether one waits for the user. */
export interface Project { folder: string; name: string; count: number; waiting: boolean }

/** The folder a session works for: the one asked for in the main checkout when it runs on a branch of its own, made by Open Space or not. */
export const projectOf = (session: SessionInfo) => session.worktree?.home ?? session.checkout ?? session.cwd;

/** Whether a session belongs to the project picked in the header ('' = all of them). */
export const inProject = (session: SessionInfo, project: string) => !project || projectOf(session) === project;

/** The projects of the sessions in a room, by name; two folders with the same name show their parent too ("web/app", "mobile/app"). */
export function projectsOf(all: readonly SessionInfo[], seen: SeenSequences, runs: readonly Pick<TeamRun, 'id' | 'ended'>[] = []): Project[] {
  const sessions = outsideEndedRuns(all, runs);
  const byFolder = new Map<string, Project>();
  // a trigger's finished run is in no room: counted, it would make the pills disagree with the rooms
  const placed = (['office', 'lounge', 'automata'] as const).flatMap((room) => stateGroups(sessions, seen, room).flat());
  for (const session of placed) {
    const folder = projectOf(session);
    const project = byFolder.get(folder) ?? { folder, name: folderName(folder), count: 0, waiting: false };
    project.count += 1;
    project.waiting ||= attentionKind(session, seen) !== null;
    byFolder.set(folder, project);
  }
  const projects = [...byFolder.values()];
  const shared = new Set(projects.filter((project) => projects.some((other) => other !== project && other.name === project.name)).map(({ name }) => name));
  for (const project of projects) {
    if (shared.has(project.name)) project.name = project.folder.split(/[\\/]/).filter(Boolean).slice(-2).join('/');
  }
  return projects.sort((a, b) => a.name.localeCompare(b.name));
}

/** The digit of ⌥1…⌥9 that opens a new session in a project: its place among the header's projects, the first nine. */
export function projectDigit(projects: readonly Project[], folder: string): number | null {
  const index = projects.findIndex((project) => project.folder === folder);
  return index >= 0 && index < 9 ? index + 1 : null;
}

/** The project picked, while sessions of two projects or more are there; otherwise none: the filter is not shown. */
export const activeProject = (projects: readonly Project[], picked: string) => (projects.length > 1 && projects.some((project) => project.folder === picked) ? picked : '');
