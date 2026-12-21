// Focus mode's list, in groups (SessionList.tsx): by state, as in the Status panel (who works, what waits for the user,
// who left something to finish, who is done, who rests), or by project with the states in that order inside each.
// The triggers' runs stay apart, last.
import { folderName } from '../lib/format.ts';
import { attentionOf, NO_STATUSES, stateGroups, type RunStatuses } from './status.ts';
import { pendingEntries } from './pending.ts';
import { isPutOff } from './pending-later.ts';
import { projectOf } from './projects.ts';
import { ATTENTION_RANK, attentionKind, byLatest, isWorking, type SeenSequences } from './queue.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { NO_SECTIONS, placementOf, type ListSections } from '../../shared/list-sections.ts';

export const LIST_GROUPINGS = ['state', 'project', 'sections'] as const;
export type ListGrouping = (typeof LIST_GROUPINGS)[number];

export type StateGroup = 'working' | 'waiting' | 'finish' | 'ready' | 'resting' | 'automata';

/** A group of the list: a state, or a project (`label`, its `folder`); `waiting`: how many wait for the user. */
export interface ListGroup { key: string; state?: StateGroup; label?: string; folder?: string; section?: string | null; sessions: SessionInfo[]; waiting: number }

/** The session just opened from the waiting group, kept there until another is opened, at the place it had. */
export interface Kept { id: string; index: number }

const latestFirst = (list: readonly SessionInfo[]) => [...list].sort(byLatest);

/** `later`: the leftovers the user put off (pending-later.ts), whose sessions go with the done ones. */
export function listGroups(
  all: readonly SessionInfo[], seen: SeenSequences, grouping: ListGrouping, kept: Kept | null = null, later: Readonly<Record<string, string>> = {},
  sections: ListSections = NO_SECTIONS, runs: RunStatuses = NO_STATUSES, filed: ReadonlySet<string> = new Set(), byTag = false,
): ListGroup[] {
  const shown = new Set([...teamFronts(all, seen, filed).values()].map((session) => session.id));
  all = all.filter((session) => !session.team || shown.has(session.id));
  const statusOf = (session: SessionInfo) => (session.team && !session.trigger ? runs.get(session.team.runId) : undefined);
  const inRun = all.filter((session) => statusOf(session) !== undefined);
  const alone = all.filter((session) => statusOf(session) === undefined);
  const kindOf = (session: SessionInfo) => { const status = statusOf(session); return status === undefined ? attentionKind(session, seen) : attentionOf(status); };
  const [stateQueue, stateWorking, stateIdle] = stateGroups(alone, seen, 'active');
  const queue = [...stateQueue, ...inRun.filter((session) => kindOf(session) !== null)];
  const working = [...stateWorking, ...inRun.filter((session) => statusOf(session) !== null && kindOf(session) === null)];
  const quiet = inRun.filter((session) => statusOf(session) === null);
  const idle = [...stateIdle, ...quiet.filter((session) => !session.resting)];
  const resting = [...stateGroups(alone, seen, 'resting')[0]!, ...quiet.filter((session) => session.resting)];
  const automata = latestFirst(stateGroups(all, seen, 'automata').flat());
  const finishing = new Set(pendingEntries(idle).filter((entry) => !isPutOff(later, entry.session)).map((entry) => entry.session.id));
  // unlike the queue (the longest waiting first), the list shows the latest first, blocked sessions still on top
  const rank = (session: SessionInfo) => ATTENTION_RANK[kindOf(session) ?? 'finished'];
  const waitingNow = [...queue].sort((a, b) => rank(a) - rank(b) || byLatest(a, b));
  let waiting = waitingNow;
  let finish = latestFirst(idle.filter((session) => finishing.has(session.id)));
  let ready = latestFirst(idle.filter((session) => !finishing.has(session.id)));
  // opened, it stops waiting: it would jump to another group under the pointer
  const moved = kept && !queue.some((session) => session.id === kept.id) ? idle.find((session) => session.id === kept.id) : undefined;
  if (moved && kept) {
    finish = finish.filter((session) => session !== moved);
    ready = ready.filter((session) => session !== moved);
    waiting = [...waitingNow.slice(0, kept.index), moved, ...waitingNow.slice(kept.index)];
  }
  const count = (list: readonly SessionInfo[]) => list.filter((session) => kindOf(session) !== null).length;
  const states: [StateGroup, SessionInfo[]][] = [['working', latestFirst(working)], ['waiting', waiting], ['finish', finish], ['ready', ready], ['resting', latestFirst(resting)]];
  const tail: ListGroup[] = automata.length ? [{ key: 'automata', state: 'automata', sessions: automata, waiting: count(automata) }] : [];
  if (grouping === 'state') {
    return [...states.filter(([, list]) => list.length > 0).map(([state, list]) => ({ key: state, state, sessions: list, waiting: count(list) })), ...tail];
  }
  if (grouping === 'sections') {
    const known = new Set(sections.sections.map((section) => section.id));
    const unsorted: ListGroup = { key: 'section:', section: null, sessions: [], waiting: 0 };
    const own: ListGroup[] = sections.sections.map((section) => ({ key: `section:${section.id}`, section: section.id, label: section.name, sessions: [], waiting: 0 }));
    const byId = new Map(own.map((group) => [group.section, group]));
    for (const [, list] of states) {
      for (const session of list) {
        const placed = placementOf(sections, session, byTag);
        const group = (placed && known.has(placed) ? byId.get(placed) : undefined) ?? unsorted;
        group.sessions.push(session);
        if (kindOf(session) !== null) group.waiting += 1;
      }
    }
    const first = (session: SessionInfo) => (kindOf(session) !== null || session.id === moved?.id ? 0 : working.includes(session) ? 1 : resting.includes(session) ? 3 : 2);
    for (const group of [unsorted, ...own]) group.sessions.sort((a, b) => first(a) - first(b) || byLatest(a, b));
    return [...(unsorted.sessions.length ? [unsorted] : []), ...own, ...tail];
  }
  const byKey = new Map<string, ListGroup>();
  for (const [, list] of states) {
    for (const session of list) {
      const folder = projectOf(session);
      const key = `project:${folder}`;
      const group = byKey.get(key) ?? { key, label: folderName(folder), folder, sessions: [], waiting: 0 };
      group.sessions.push(session);
      if (kindOf(session) !== null) group.waiting += 1;
      byKey.set(key, group);
    }
  }
  // what waits for the user first, then by name
  const groups = [...byKey.values()].sort((a, b) => Number(b.waiting > 0) - Number(a.waiting > 0) || (a.label ?? '').localeCompare(b.label ?? ''));
  return [...groups, ...tail];
}

export function teamFronts(all: readonly SessionInfo[], seen: SeenSequences, filed: ReadonlySet<string> = new Set()): Map<string, SessionInfo> {
  const byRun = new Map<string, SessionInfo[]>();
  for (const session of all) {
    if (!session.team || (session.state === 'closed' && !filed.has(session.team.runId))) continue;
    byRun.set(session.team.runId, [...(byRun.get(session.team.runId) ?? []), session]);
  }
  const weight = (session: SessionInfo) => (session.state === 'closed' ? 3 : attentionKind(session, seen) !== null ? 0 : isWorking(session) ? 1 : 2);
  const lead = (session: SessionInfo) => (session.team?.member === 'lead' ? 0 : 1);
  return new Map([...byRun].map(([runId, sessions]) => [runId, [...sessions].sort((a, b) => weight(a) - weight(b) || lead(a) - lead(b) || b.stateSince - a.stateSince)[0]]));
}
