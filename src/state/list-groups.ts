// The session list (SessionList.tsx): the sessions whose changes wait for the user's reading ("To review") on top, the
// riskiest first, then the sessions in no section, then the user's own sections in their order, the triggers' runs last. In each: the pinned ones, then the order the user picked (ListSort), by state at first: what
// waits for the user, who works, then the others.
import { foldTag, type SavedTag } from '../../shared/tags.ts';
import { attentionOf, NO_STATUSES, stateGroups, type RunStatuses } from './status.ts';
import { ATTENTION_RANK, attentionKind, byLatest, displayName, isWorking, type AttentionKind, type SeenSequences } from './queue.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { isPinned, NO_SECTIONS, placementOf, type ListSections } from '../../shared/list-sections.ts';
import { RISKS, type ReviewMark } from '../../shared/pre-review.ts';

export const NEEDS = ['ask', 'error', 'finished'] as const;
export type Need = (typeof NEEDS)[number];

const NEED_OF: Record<AttentionKind, Need> = { permission: 'ask', question: 'ask', error: 'error', finished: 'finished' };
const WORKING_RANK = 3;
const IDLE_RANK = 4;

export const mostUrgent = (needs: Iterable<Need | null>): Need | null => {
  const found = new Set(needs);
  return NEEDS.find((need) => found.has(need)) ?? null;
};

const runStatusOf = (session: SessionInfo, runs: RunStatuses) => (session.team && !session.trigger ? runs.get(session.team.runId) : undefined);

function kindOf(session: SessionInfo, seen: SeenSequences, runs: RunStatuses): AttentionKind | null {
  const status = runStatusOf(session, runs);
  return status === undefined ? attentionKind(session, seen) : attentionOf(status);
}

/** `runs`: a pipeline run speaks for its own status, not for the agent in front of it. */
export function needOf(session: SessionInfo, seen: SeenSequences, runs: RunStatuses = NO_STATUSES): Need | null {
  const kind = kindOf(session, seen, runs);
  return kind && NEED_OF[kind];
}

export function listRank(session: SessionInfo, seen: SeenSequences, runs: RunStatuses = NO_STATUSES): number {
  const kind = kindOf(session, seen, runs);
  if (kind) return ATTENTION_RANK[kind];
  const status = runStatusOf(session, runs);
  return (status === undefined ? isWorking(session) : status !== null) ? WORKING_RANK : IDLE_RANK;
}

export interface ListGroup { key: string; kind: 'review' | 'unsorted' | 'section' | 'automata'; section?: string; label?: string; sessions: SessionInfo[]; waiting: number; need: Need | null }

/** The session just opened, kept at the rank it had until another is opened: it would jump away under the pointer. */
export interface Kept { id: string; rank: number }

export const LIST_SORTS = ['state', 'tag', 'name', 'created'] as const;
export type ListSort = (typeof LIST_SORTS)[number];

export interface RunFace { name: string; tags: readonly string[] }

/**
 * The session opened from "To review": its diff showing beside it clears its mark on the server, yet it stays there, with
 * the mark it had, while it is the one in front.
 */
export interface KeptReview { id: string; mark: ReviewMark }

export interface ListOptions { sections?: ListSections; kept?: Kept | null; runs?: RunStatuses; byTag?: boolean; sort?: ListSort; faces?: ReadonlyMap<string, RunFace>; savedTags?: readonly SavedTag[]; keptReview?: KeptReview | null }

/** What a session holds for the user to read: its own mark, or the one it had when it was opened from "To review". */
export const reviewMarkOf = (session: SessionInfo, kept: KeptReview | null = null): ReviewMark | undefined => session.review ?? (kept?.id === session.id ? kept.mark : undefined);

/** No risk said (no pre-review, or one still running) comes after the low ones. */
const riskRank = (mark: ReviewMark | undefined) => (mark?.risk ? RISKS.length - 1 - RISKS.indexOf(mark.risk) : RISKS.length);

/**
 * The sessions waiting for the user with changes not looked at yet: not at work, not asking anything, not resting nor
 * hidden, on their own (a pipeline's agents and the triggers' runs keep their place). The riskiest first, then the latest.
 */
export function toReview(all: readonly SessionInfo[], kept: KeptReview | null = null): SessionInfo[] {
  return all
    .filter((session) => reviewMarkOf(session, kept) && !session.team && !session.trigger && !session.resting && !session.hidden && session.state === 'wait' && !session.permissions.length && !isWorking(session))
    .sort((a, b) => riskRank(reviewMarkOf(a, kept)) - riskRank(reviewMarkOf(b, kept)) || byLatest(a, b));
}

const compareText = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' });

export function listGroups(all: readonly SessionInfo[], seen: SeenSequences, { sections = NO_SECTIONS, kept = null, runs = NO_STATUSES, byTag = false, sort = 'state', faces = new Map(), savedTags = [], keptReview = null }: ListOptions = {}): ListGroup[] {
  const fronts = new Set([...teamFronts(all, seen).values()].map((session) => session.id));
  const reviewed = toReview(all, keptReview);
  const pulled = new Set(reviewed.map((session) => session.id));
  const shown = all.filter((session) => (!session.team || fronts.has(session.id)) && !pulled.has(session.id));
  const rank = (session: SessionInfo) => {
    const own = listRank(session, seen, runs);
    return own === IDLE_RANK && session.id === kept?.id ? kept.rank : own;
  };
  const faceOf = (session: SessionInfo) => (session.team ? faces.get(session.team.runId) : undefined);
  const nameOf = (session: SessionInfo) => (session.team ? faceOf(session)?.name || session.team.name : displayName(session));
  const tagOf = (session: SessionInfo, section: string | undefined) => (faceOf(session)?.tags ?? session.tags ?? []).find((tag) => foldTag(tag) !== foldTag(section ?? ''));
  const tagRanks = new Map(savedTags.map((tag, index) => [foldTag(tag.name), index]));
  const tagRank = (tag: string | undefined) => (tag === undefined ? savedTags.length + 1 : tagRanks.get(foldTag(tag)) ?? savedTags.length);
  const compareTag = (a: string | undefined, b: string | undefined) => tagRank(a) - tagRank(b) || compareText(a ?? '', b ?? '');
  const byState = (a: SessionInfo, b: SessionInfo) => rank(a) - rank(b) || byLatest(a, b);
  const orders: Record<ListSort, (section?: string) => (a: SessionInfo, b: SessionInfo) => number> = {
    state: () => byState,
    tag: (section) => (a, b) => compareTag(tagOf(a, section), tagOf(b, section)) || byState(a, b),
    name: () => (a, b) => compareText(nameOf(a), nameOf(b)) || byLatest(a, b),
    created: () => (a, b) => b.createdAt - a.createdAt,
  };
  const group = (base: Pick<ListGroup, 'key' | 'kind' | 'section' | 'label'>, list: readonly SessionInfo[]): ListGroup => {
    const order = orders[sort](base.label);
    const sessions = [...list].sort((a, b) => Number(isPinned(sections, b)) - Number(isPinned(sections, a)) || order(a, b));
    const needs = sessions.map((session) => needOf(session, seen, runs));
    return { ...base, sessions, waiting: needs.filter(Boolean).length, need: mostUrgent(needs) };
  };
  const known = new Set(sections.sections.map((section) => section.id));
  const placed = new Map<string | null, SessionInfo[]>();
  const inRun = shown.filter((session) => runStatusOf(session, runs) !== undefined);
  const alone = shown.filter((session) => runStatusOf(session, runs) === undefined);
  for (const session of [...stateGroups(alone, seen, 'active').flat(), ...inRun.filter((each) => runStatusOf(each, runs) || !each.resting)]) {
    const wanted = placementOf(sections, session.team ? { ...session, tags: faceOf(session)?.tags ?? session.tags } : session, byTag);
    const section = wanted && known.has(wanted) ? wanted : null;
    placed.set(section, [...(placed.get(section) ?? []), session]);
  }
  const unsorted = placed.get(null) ?? [];
  const automata = stateGroups(shown, seen, 'automata').flat();
  const reviewNeeds = reviewed.map((session) => needOf(session, seen, runs));
  return [
    ...(reviewed.length ? [{ key: 'review', kind: 'review' as const, sessions: reviewed, waiting: reviewNeeds.filter(Boolean).length, need: mostUrgent(reviewNeeds) }] : []),
    ...(unsorted.length ? [group({ key: 'section:', kind: 'unsorted' }, unsorted)] : []),
    ...sections.sections.map((section) => group({ key: `section:${section.id}`, kind: 'section', section: section.id, label: section.name }, placed.get(section.id) ?? [])),
    ...(automata.length ? [group({ key: 'automata', kind: 'automata' }, automata)] : []),
  ];
}

export function teamFronts(all: readonly SessionInfo[], seen: SeenSequences): Map<string, SessionInfo> {
  const byRun = new Map<string, SessionInfo[]>();
  for (const session of all) {
    if (!session.team || session.state === 'closed') continue;
    byRun.set(session.team.runId, [...(byRun.get(session.team.runId) ?? []), session]);
  }
  const weight = (session: SessionInfo) => (attentionKind(session, seen) !== null ? 0 : isWorking(session) ? 1 : 2);
  const lead = (session: SessionInfo) => (session.team?.member === 'lead' ? 0 : 1);
  return new Map([...byRun].map(([runId, sessions]) => [runId, [...sessions].sort((a, b) => weight(a) - weight(b) || lead(a) - lead(b) || b.stateSince - a.stateSince)[0]]));
}
