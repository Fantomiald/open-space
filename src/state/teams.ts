import type { SessionInfo } from '../../shared/protocol.ts';
import { asksUser, canSkip, DEFAULT_TEAM, isDownstream, koPending, LEAD, MEMBER_ENDS, membersWithout, newMemberId, type TeamInput, type TeamMember, type TeamPost, type TeamRecruit, type TeamRun, type TeamRunMember, type TeamSpot, type TeamWait } from '../../shared/teams.ts';
import { DEFAULT_SCRIPT_MINUTES, type ScriptOutcome } from '../../shared/scripts.ts';
import { plainText } from '../lib/format.ts';
import { pageCopy, type PublishedPage } from './feed.ts';
import { attentionKind, isWorking, type SeenSequences } from './queue.ts';
import { fenceAfter } from '../../shared/cut-markdown.ts';
import { findMentions } from '../../shared/mentions.ts';

export type RunState = 'working' | 'asking' | 'waiting' | 'failed' | 'resting' | 'halted';

export type RunReason = 'permission' | 'question' | 'go' | 'blocked' | 'interrupted' | 'answer' | 'ko' | 'halted' | 'working' | 'failed' | 'waiting' | 'finished' | 'resting';
export interface RunProgress { reason: RunReason; members: string[] }

const NEEDS_USER: ReadonlySet<RunReason> = new Set(['permission', 'question', 'go', 'blocked', 'interrupted', 'answer', 'ko']);
export const runNeedsUser = ({ reason }: RunProgress) => NEEDS_USER.has(reason);

export const failedMember = (run: Pick<TeamRun, 'members'>): TeamRunMember | undefined => run.members.find((member) => member.step === 'failed');

/** A script step at work: it has no session to read, its step says it. */
export const scriptRuns = (member: TeamRunMember): boolean => member.step === 'started' && !!member.script;

/** How the last run of a script step ended; none while it runs, or when it was cut or could not start. */
export function scriptEnd(member: TeamRunMember | undefined): ScriptOutcome | undefined {
  const outcome = member && member.step !== 'started' ? member.script : undefined;
  // a run is recorded from its start with no code and no time: an outcome has one of the two
  return outcome && (outcome.code !== null || outcome.ms > 0) ? outcome : undefined;
}

/** How the run a script's post tells of ended: only its last run is kept, so an earlier post is its words alone. */
export function postOutcome(run: TeamRun, post: TeamPost): ScriptOutcome | undefined {
  if (run.feed?.findLast((each) => each.kind === 'say' && each.from === post.from) !== post) return undefined;
  const outcome = scriptEnd(run.members.find((each) => each.memberId === post.from));
  return outcome && outcome.output.trim() === post.text ? outcome : undefined;
}

export const handedIn = (run: TeamRun, memberId: string): string | undefined =>
  run.feed?.findLast((post) => post.from === memberId && (post.kind === 'say' || post.kind === 'message') && post.text && !post.files?.length && !post.result)?.text;

export const roomPages = (posts: readonly TeamPost[]): PublishedPage[] => posts.flatMap((post) => (post.page ? [{ url: post.page.url, title: post.page.title, copy: pageCopy(post.page) }] : [])).reverse();

export const liveRunOf = (teamId: string, runs: readonly TeamRun[]): TeamRun | null =>
  runs.find((run) => run.teamId === teamId && !run.ended) ?? null;

export function liveCounts(teamId: string, runs: readonly TeamRun[], sessions: Readonly<Record<string, SessionInfo>>, seen: SeenSequences): Record<'live' | 'asking' | 'failed', number> {
  const states = runs.filter((run) => run.teamId === teamId && !run.ended).map((run) => runState(run, sessions, seen));
  return { live: states.length, asking: states.filter((state) => state === 'asking').length, failed: states.filter((state) => state === 'failed').length };
}

export const runSessions = (run: TeamRun, sessions: Readonly<Record<string, SessionInfo>>): SessionInfo[] =>
  [run.leadSessionId, ...run.members.map((member) => member.sessionId)].flatMap((id) => (id && sessions[id] ? [sessions[id]] : []));

export function runState(run: TeamRun | null, sessions: Readonly<Record<string, SessionInfo>>, seen: SeenSequences): RunState {
  if (!run || run.ended) return 'resting';
  if (run.halted) return 'halted';
  const progress = runProgress(run, sessions, seen);
  if (runNeedsUser(progress)) return 'asking';
  if (progress.reason === 'working' || progress.reason === 'waiting' || progress.reason === 'failed') return progress.reason;
  return 'resting';
}

const watchesPullRequest = (session: SessionInfo) => (session.pullRequests ?? []).some((link) => link.watched && link.state !== 'merged' && link.state !== 'closed');

export function runProgress(run: TeamRun, sessions: Readonly<Record<string, SessionInfo>>, seen: SeenSequences): RunProgress {
  const own = runSessions(run, sessions);
  const idOf = (session: SessionInfo) => run.members.find((member) => member.sessionId === session.id)?.memberId ?? LEAD;
  const at = (reason: RunReason, members: readonly TeamRunMember[] = []): RunProgress => ({ reason, members: members.map((member) => member.memberId) });
  for (const reason of ['permission', 'question'] as const) {
    const asking = own.filter((session) => attentionKind(session, seen) === reason);
    if (asking.length) return { reason, members: asking.map(idOf) };
  }
  const ko = run.crew ? koPending(run.crew, run.members) : [];
  if (run.halted) return ko.length ? { reason: 'ko', members: ko } : at('halted');
  const ready = run.members.filter((member) => asksUser(run, member));
  if (ready.length) return at('go', ready);
  for (const step of ['blocked', 'interrupted'] as const) {
    // a recruit that failed holds what follows until the user says what to do, as one that was cut
    const stuck = run.members.filter((member) => member.step === step || (step === 'interrupted' && member.step === 'failed' && canSkip(run.crew?.members ?? [], member)));
    if (stuck.length) return at(step, stuck);
  }
  const lead = run.leadSessionId ? sessions[run.leadSessionId] : undefined;
  if (!lead || !isWorking(lead)) {
    if (ko.length) return { reason: 'ko', members: ko };
    const silent = run.members.filter((member) => {
      const session = member.sessionId ? sessions[member.sessionId] : undefined;
      return member.step === 'started' && member.nudged && !!session && session.state === 'wait' && !isWorking(session) && !watchesPullRequest(session);
    });
    if (silent.length) return at('answer', silent);
  }
  if (own.some(isWorking) || run.members.some(scriptRuns)) return at('working');
  const failed = run.members.filter((member) => member.step === 'failed');
  if (failed.length) return at('failed', failed);
  if (run.members.some((member) => !MEMBER_ENDS.includes(member.step))) return at('waiting', run.members.filter((member) => member.step === 'ready' || member.step === 'started'));
  return at(lead && attentionKind(lead, seen) === 'finished' ? 'finished' : 'resting');
}

export function newMember(team: TeamInput, name: string): TeamMember {
  return { id: newMemberId(team.members.map((member) => member.id)), name, job: '', command: '', prompt: '', model: '', effort: '', after: [], finish: 'verdict' };
}

export function newScriptStep(team: TeamInput, name: string): TeamMember {
  const id = newMemberId(team.members.map((member) => member.id));
  return { id, name, job: '', command: '', prompt: '', model: '', effort: '', after: [], script: { command: '', minutes: DEFAULT_SCRIPT_MINUTES, keys: [] } };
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

export const newTeamInput = (cwd: string, permissionMode: TeamInput['permissionMode']): TeamInput =>
  ({ ...DEFAULT_TEAM, cwd, permissionMode });

export function withoutMember(team: TeamInput, id: string): TeamInput {
  return { ...team, members: membersWithout(team.members, new Set([id])) };
}

/** After the id of a member, the card that stands for the agents it may add. */
export const RECRUITS = '+';
export const inviterOf = (id: string) => (id.endsWith(RECRUITS) ? id.slice(0, -RECRUITS.length) : null);

/**
 * The pipeline as it is drawn: a card where a member may add agents, between it and those that follow. In a run, only until
 * it has added them or is done without any, and no card keeps the place it was given before they came.
 */
export function withRecruitPlaces<T extends Pick<TeamInput, 'lead' | 'members' | 'start'>>(team: T, run?: Pick<TeamRun, 'members'> | null): T {
  const open = team.members.filter((member) => member.recruit && (!run || (!team.members.some((each) => each.recruitedBy === member.id) && run.members.some((live) => live.memberId === member.id && live.step !== 'done')))).map((member) => member.id);
  const free = !!run && team.members.some((member) => member.recruit);
  if (!open.length && !free) return team;
  const members = team.members.flatMap((member): TeamMember[] => {
    const drawn = { ...member, ...(free ? { spot: undefined } : {}), after: member.after.map((other) => (open.includes(other) ? `${other}${RECRUITS}` : other)) };
    return open.includes(member.id) ? [drawn, { id: `${member.id}${RECRUITS}`, name: '', job: '', command: '', prompt: '', model: '', effort: '', after: [member.id] }] : [drawn];
  });
  return { ...team, members, ...(free ? { start: undefined, lead: { ...team.lead, spot: undefined } } : {}) };
}

/** The agents a group holds: those its inviter added, when there are several. */
export const recruitsIn = (members: readonly TeamMember[], id: string) => {
  const inviter = inviterOf(id);
  return inviter ? members.filter((member) => member.recruitedBy === inviter) : [];
};
export const isGrouped = (members: readonly TeamMember[], member: TeamMember) => !!member.recruitedBy && members.some((each) => inviterOf(each.id) === member.recruitedBy);

/** A run in a column: the agents one member added are at work together, so one group stands for them in the links. */
export function withRecruitGroups<T extends Pick<TeamInput, 'members'>>(team: T): T {
  const several = team.members.filter((member) => team.members.filter((each) => each.recruitedBy === member.id).length > 1).map((member) => member.id);
  if (!several.length) return team;
  const members = team.members.flatMap((member): TeamMember[] => {
    if (member.recruitedBy && several.includes(member.recruitedBy)) return [{ ...member, afterKo: undefined }];
    const after = [...new Set(member.after.map((other) => {
      const inviter = team.members.find((each) => each.id === other)?.recruitedBy;
      return inviter && several.includes(inviter) ? `${inviter}${RECRUITS}` : other;
    }))];
    const drawn = { ...member, after };
    return several.includes(member.id) ? [drawn, { id: `${member.id}${RECRUITS}`, name: '', job: '', command: '', prompt: '', model: '', effort: '', after: [member.id] }] : [drawn];
  });
  return { ...team, members };
}

/** The spots of a run in a column, its rows spread, and the size of each group round the cards it holds. */
export function runUprightSpots(team: Pick<TeamInput, 'members'>, heights: ReadonlyMap<string, number>): { spots: Map<string, TeamSpot>; groups: Map<string, { width: number; height: number }> } {
  const flat = uprightSpots(team);
  const held = team.members.map((member) => ({ id: member.id, recruits: recruitsIn(team.members, member.id) })).filter(({ recruits }) => recruits.length > 0);
  const places = held.map(({ id }) => [id, flat.get(id)!] as const);
  for (const [id] of places) flat.delete(id);
  const spots = spreadRows(flat, heights);
  const groups = new Map<string, { width: number; height: number }>();
  held.forEach(({ id, recruits }, at) => {
    const top = Math.min(...recruits.map((member) => spots.get(member.id)!.y)) - GROUP.head;
    const bottom = Math.max(...recruits.map((member) => spots.get(member.id)!.y + (heights.get(member.id) ?? UPRIGHT_SIZE.height))) + GROUP.pad;
    spots.set(id, { x: places[at][1].x, y: top });
    groups.set(id, { width: GROUP.width, height: bottom - top });
  });
  return { spots, groups };
}

/** Lets a member add agents, or no longer: what the user placed under it makes room for their card, or takes it back. */
export function withRecruit(team: TeamInput, id: string, recruit: TeamRecruit | undefined): TeamInput {
  const own = team.members.find((member) => member.id === id);
  if (!own) return team;
  const down = (Number(!!recruit) - Number(!!own.recruit)) * (EDIT_SIZE.height + EDIT_SIZE.row);
  return { ...team, members: team.members.map((member) => {
    if (member.id === id) return { ...member, recruit };
    if (!down || !member.uprightSpot || !isDownstream(team.members, id, member.id)) return member;
    return { ...member, uprightSpot: { x: member.uprightSpot.x, y: member.uprightSpot.y + down } };
  }) };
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
const COLUMN = 380;
const ROW = 110;
export const START_DROP = 16;

function depthsOf(members: readonly TeamMember[]): (id: string) => number {
  const byId = new Map(members.map((member) => [member.id, member]));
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
  return (id) => depthOf(id, new Set());
}

function pulledRight(members: readonly TeamMember[], depthOf: (id: string) => number): (id: string) => number {
  const pulled = new Map<string, number>();
  for (const member of members) {
    const next = members.filter((other) => other.after.includes(member.id)).map((other) => depthOf(other.id));
    pulled.set(member.id, member.after.length === 0 && next.length ? Math.max(depthOf(member.id), Math.min(...next) - 1) : depthOf(member.id));
  }
  return (id) => pulled.get(id) ?? depthOf(id);
}

export const NODE_SIZE = { width: 240, height: 96, lead: 64, start: 40 };
const UPRIGHT_SIZE = { height: 66, lead: 52 };
export const EDIT_SIZE = { height: 60, lead: NODE_SIZE.lead, row: 64 };
const UPRIGHT_GAP = { x: 20, lead: 16, start: 40, row: 72 };
/** The block that holds the agents added during a run, two by two: one link in, one out. */
const GROUP = { width: NODE_SIZE.width * 2 + 20 + 24, pad: 12, head: 36 };

export function uprightSpots(team: Pick<TeamInput, 'members'>, size: { height: number; lead: number; row?: number } = UPRIGHT_SIZE): Map<string, TeamSpot> {
  const depthOf = pulledRight(team.members, depthsOf(team.members));
  const rows = new Map<number, string[]>();
  for (const member of team.members) {
    if (isGrouped(team.members, member)) continue;
    const depth = depthOf(member.id);
    rows.set(depth, [...(rows.get(depth) ?? []), member.id]);
  }
  const half = NODE_SIZE.width / 2;
  const start = size.lead + UPRIGHT_GAP.lead;
  const top = Math.min(...team.members.map((member) => depthOf(member.id)));
  const gated = team.members.some((member) => depthOf(member.id) === top && member.wait);
  const first = start + NODE_SIZE.start + (gated ? size.row ?? UPRIGHT_GAP.row : UPRIGHT_GAP.start);
  const spots = new Map<string, TeamSpot>([[LEAD, { x: -half, y: 0 }], [FLOW_START, { x: -half, y: start }]]);
  const widthOf = (id: string) => (recruitsIn(team.members, id).length ? GROUP.width : NODE_SIZE.width);
  let y = first;
  for (const depth of [...rows.keys()].sort((a, b) => a - b)) {
    const ids = rows.get(depth)!;
    const groups = ids.filter((id) => widthOf(id) === GROUP.width);
    const top = y + (groups.length ? GROUP.head : 0);
    let x = -(ids.reduce((sum, id) => sum + widthOf(id), 0) + (ids.length - 1) * UPRIGHT_GAP.x) / 2;
    let lines = 1;
    for (const id of ids) {
      spots.set(id, { x: Math.round(x), y: groups.includes(id) ? y : top });
      const held = recruitsIn(team.members, id);
      held.forEach((member, place) => {
        const alone = place === held.length - 1 && place % 2 === 0;
        const across = NODE_SIZE.width + UPRIGHT_GAP.x;
        spots.set(member.id, { x: Math.round(x + GROUP.pad + (alone ? across / 2 : (place % 2) * across)), y: top + Math.floor(place / 2) * (size.height + UPRIGHT_GAP.x) });
      });
      lines = Math.max(lines, Math.ceil(held.length / 2));
      x += widthOf(id) + UPRIGHT_GAP.x;
    }
    y = top + lines * size.height + (lines - 1) * UPRIGHT_GAP.x + (groups.length ? GROUP.pad : 0) + (size.row ?? UPRIGHT_GAP.row);
  }
  for (const [depth, ids] of rows) {
    const next = team.members.filter((member) => depthOf(member.id) === depth + 1 && ids.length === 1 && member.after.includes(ids[0]));
    if (next.length === 1 && (rows.get(depth + 1)?.length ?? 0) > 1) spots.set(ids[0], { ...spots.get(ids[0])!, x: spots.get(next[0].id)!.x + (widthOf(next[0].id) - widthOf(ids[0])) / 2 });
  }
  return spots;
}

export function spreadRows(spots: ReadonlyMap<string, TeamSpot>, heights: ReadonlyMap<string, number>, size: { height: number; lead: number } = UPRIGHT_SIZE): Map<string, TeamSpot> {
  const planned = (id: string) => (id === LEAD ? size.lead : id === FLOW_START ? NODE_SIZE.start : size.height);
  const rows = [...new Set([...spots.values()].map((spot) => spot.y))].sort((a, b) => a - b);
  const idsAt = (y: number) => [...spots.entries()].filter(([, spot]) => spot.y === y).map(([id]) => id);
  const moved = new Map<number, number>();
  rows.forEach((y, index) => {
    if (index === 0) { moved.set(y, y); return; }
    const above = rows[index - 1];
    const ids = idsAt(above);
    const gap = y - above - Math.max(...ids.map(planned));
    const tallest = Math.max(...ids.map((id) => heights.get(id) ?? planned(id)));
    moved.set(y, moved.get(above)! + Math.max(y - above, tallest + gap));
  });
  return new Map([...spots.entries()].map(([id, spot]) => [id, { ...spot, y: moved.get(spot.y)! }]));
}

export interface Bounds { left: number; top: number; width: number; height: number }

export function spotsBounds(spots: ReadonlyMap<string, TeamSpot>): Bounds {
  const placed = [...spots.entries()].filter(([id]) => id !== FLOW_ADD).map(([, spot]) => spot);
  const left = Math.min(...placed.map((spot) => spot.x)), top = Math.min(...placed.map((spot) => spot.y));
  const right = Math.max(...placed.map((spot) => spot.x + NODE_SIZE.width)), bottom = Math.max(...placed.map((spot) => spot.y + NODE_SIZE.height));
  return { left, top, width: right - left, height: bottom - top };
}

export const RUN_ZOOM = { least: 0.85, most: 1 };
const RUN_PADDING = { x: 32, top: 64, bottom: 64 };

export const fitZoom = (bounds: Bounds, size: { width: number; height: number }) =>
  Math.min((size.width - RUN_PADDING.x * 2) / bounds.width, (size.height - RUN_PADDING.top - RUN_PADDING.bottom) / bounds.height);

export function runViewport(bounds: Bounds, size: { width: number; height: number }): { x: number; y: number; zoom: number } {
  const across = (size.width - RUN_PADDING.x * 2) / bounds.width;
  const down = (size.height - RUN_PADDING.top - RUN_PADDING.bottom) / bounds.height;
  const zoom = Math.min(RUN_ZOOM.most, Math.max(RUN_ZOOM.least, Math.min(across, down)));
  const tall = bounds.height * zoom > size.height - RUN_PADDING.top - RUN_PADDING.bottom;
  return {
    zoom,
    x: Math.round((size.width - bounds.width * zoom) / 2 - bounds.left * zoom),
    y: Math.round((tall ? RUN_PADDING.top : (size.height - bounds.height * zoom) / 2) - bounds.top * zoom),
  };
}

export const EDIT_ZOOM = { least: 0.7, most: 1 };

export function editViewport(bounds: Bounds, size: { width: number; height: number }): { x: number; y: number; zoom: number } {
  const across = (size.width - RUN_PADDING.x * 2) / bounds.width;
  const down = (size.height - RUN_PADDING.top - RUN_PADDING.bottom) / bounds.height;
  const zoom = Math.max(EDIT_ZOOM.least, Math.min(EDIT_ZOOM.most, across, down));
  const tall = bounds.height * zoom > size.height - RUN_PADDING.top - RUN_PADDING.bottom;
  return {
    zoom,
    x: Math.round((size.width - bounds.width * zoom) / 2 - bounds.left * zoom),
    y: Math.round((tall ? RUN_PADDING.top : (size.height - bounds.height * zoom) / 2) - bounds.top * zoom),
  };
}

export function flowSpots(team: Pick<TeamInput, 'lead' | 'members' | 'start'>): Map<string, TeamSpot> {
  const depthOf = pulledRight(team.members, depthsOf(team.members));
  const taken = new Map<number, Set<number>>();
  const rowOf = new Map<string, number>();
  const spots = new Map<string, TeamSpot>();
  const ordered = [...team.members].sort((a, b) => depthOf(a.id) - depthOf(b.id) || Number(b.after.length > 0) - Number(a.after.length > 0));
  for (const member of ordered) {
    const column = depthOf(member.id);
    const used = taken.get(column) ?? new Set<number>();
    const before = member.after.flatMap((other) => (rowOf.has(other) ? [rowOf.get(other)!] : [])).sort((a, b) => a - b);
    const wanted = before.length ? before[Math.floor((before.length - 1) / 2)] : 0;
    let row = wanted;
    for (let distance = 1; used.has(row); distance++) row = !used.has(wanted + distance) || wanted - distance < 0 || used.has(wanted - distance) ? wanted + distance : wanted - distance;
    used.add(row);
    taken.set(column, used);
    rowOf.set(member.id, row);
    spots.set(member.id, member.spot ?? { x: column * COLUMN, y: row * ROW });
  }
  for (const member of team.members) {
    if (member.spot || member.after.length) continue;
    const fed = team.members.filter((each) => each.after.includes(member.id)).map((each) => spots.get(each.id)!.y);
    if (fed.length < 2) continue;
    const own = spots.get(member.id)!;
    const y = (Math.min(...fed) + Math.max(...fed)) / 2;
    const clear = team.members.every((each) => each.id === member.id || spots.get(each.id)!.x !== own.x || Math.abs(spots.get(each.id)!.y - y) >= ROW);
    if (clear) spots.set(member.id, { x: own.x, y });
  }
  const placed = [...spots.values()];
  const top = placed.length ? Math.min(...placed.map((spot) => spot.y)) : 0;
  const bottom = placed.length ? Math.max(...placed.map((spot) => spot.y)) : 0;
  const left = placed.length ? Math.min(...placed.map((spot) => spot.x)) : COLUMN;
  spots.set(FLOW_START, team.start ?? { x: left - COLUMN, y: Math.round((top + bottom) / 2) + START_DROP });
  spots.set(LEAD, team.lead.spot ?? { x: left - COLUMN, y: top - ROW * 1.4 });
  spots.set(FLOW_ADD, { x: left, y: top });
  return spots;
}

export type LinkRefusal = 'self' | 'place' | 'linked' | 'next' | 'swap' | 'loop' | 'ko';

/** Why an OK link, or a KO link, cannot be made from one step to another: null when it can. */
export function linkRefusal(team: TeamInput, from: string, to: string, ko: boolean): LinkRefusal | null {
  if (from === to) return 'self';
  const source = team.members.find((member) => member.id === from);
  const target = team.members.find((member) => member.id === to);
  // only Launch may start an OK link without being a step
  if (!target || (!source && (ko || from !== FLOW_START))) return 'place';
  if (!source) return null;
  if (ko) {
    if (target.afterKo?.includes(from)) return 'linked';
    if (target.after.includes(from)) return 'next';
    return source.afterKo?.includes(to) ? 'swap' : null;
  }
  if (target.after.includes(from)) return 'linked';
  if (target.afterKo?.includes(from)) return 'ko';
  return waitsOn(team, from, to) ? 'loop' : null;
}

export function linkAfter(team: TeamInput, from: string, to: string): TeamInput | null {
  if (linkRefusal(team, from, to, false)) return null;
  if (from === FLOW_START) return { ...team, members: team.members.map((member) => (member.id === to ? { ...member, after: [] } : member)) };
  return toggleAfter(team, to, from);
}

export const PAUSE_PREFIX = 'pause:';

export function addAfter(team: TeamInput, from: string, member: TeamMember): TeamInput {
  const next = { ...member, after: from === FLOW_START ? [] : [from] };
  if (!team.members.some((each) => each.spot)) return { ...team, members: [...team.members, next] };
  const spots = flowSpots(team);
  const source = spots.get(from) ?? { x: 0, y: 0 };
  const taken = team.members.map((each) => spots.get(each.id)!);
  let spot = { x: source.x + COLUMN, y: source.y };
  while (taken.some((each) => Math.abs(each.x - spot.x) < NODE_SIZE.width && Math.abs(each.y - spot.y) < ROW)) spot = { x: spot.x, y: spot.y + ROW };
  return { ...team, members: [...team.members, { ...next, spot }] };
}

export function insertBetween(team: TeamInput, from: string, to: string, member: TeamMember): TeamInput {
  if (!team.members.some((each) => each.id === to)) return team;
  const next = { ...member, after: from === FLOW_START ? [] : [from] };
  const members = team.members.map((each) => (each.id !== to ? each : { ...each, after: from === FLOW_START ? [next.id] : each.after.map((other) => (other === from ? next.id : other)) }));
  if (!team.members.some((each) => each.spot)) return { ...team, members: [...members, next] };
  const spots = flowSpots(team);
  const at = spots.get(to)!;
  const moved = members.map((each) => {
    const spot = spots.get(each.id)!;
    return { ...each, spot: spot.x >= at.x ? { x: spot.x + COLUMN, y: spot.y } : spot };
  });
  return { ...team, start: team.start ?? spots.get(FLOW_START)!, lead: { ...team.lead, spot: team.lead.spot ?? spots.get(LEAD)! }, members: [...moved, { ...next, spot: at }] };
}

/** The pipeline with this step beside another: it starts when that one does, and what waited for it waits for both. */
export function addBeside(team: TeamInput, beside: string, member: TeamMember): TeamInput {
  const own = team.members.find((each) => each.id === beside);
  if (!own) return team;
  const next: TeamMember = { ...member, after: [...own.after], ...(own.afterAny ? { afterAny: true } : {}) };
  const members = team.members.map((each) => (each.after.includes(beside) ? { ...each, after: [...each.after, next.id] } : each));
  if (!team.members.some((each) => each.spot)) return { ...team, members: [...members, next] };
  const spots = flowSpots(team);
  const source = spots.get(beside)!;
  const taken = team.members.map((each) => spots.get(each.id)!);
  let spot = { x: source.x, y: source.y + ROW };
  while (taken.some((each) => Math.abs(each.x - spot.x) < NODE_SIZE.width && Math.abs(each.y - spot.y) < ROW)) spot = { x: spot.x, y: spot.y + ROW };
  return { ...team, members: [...members, { ...next, spot }] };
}

export function withWait(team: TeamInput, id: string, wait: TeamWait | undefined): TeamInput {
  return { ...team, members: team.members.map((each) => (each.id !== id ? each : wait ? { ...each, wait } : (({ wait: _wait, ...rest }) => rest)(each))) };
}

export function newWait(team: TeamInput, id: string, kind: TeamWait['kind']): TeamWait {
  if (kind === 'delay') return { kind, minutes: 60 };
  if (kind !== 'pullRequest') return { kind };
  // a script links no pull request
  const agents = team.members.filter((each) => !each.script);
  const before = team.members.find((each) => each.id === id)?.after.find((other) => agents.some((each) => each.id === other));
  return { kind, event: 'merged', from: before ?? agents.find((each) => each.id !== id && isDownstream(team.members, each.id, id))?.id ?? '' };
}

export function linkKo(team: TeamInput, from: string, to: string): TeamInput | null {
  if (linkRefusal(team, from, to, true)) return null;
  return { ...team, members: team.members.map((member) => {
    if (member.id === to) return { ...member, afterKo: [...(member.afterKo ?? []), from] };
    if (member.id !== from) return member;
    const { onKo: _onKo, ...rest } = member;
    return rest;
  }) };
}

export function unlinkKo(team: TeamInput, from: string, to: string): TeamInput {
  return { ...team, members: team.members.map((member) => {
    if (member.id !== to) return member;
    const { afterKo, ...rest } = member;
    const kept = afterKo?.filter((each) => each !== from) ?? [];
    return kept.length ? { ...rest, afterKo: kept } : rest;
  }) };
}

/** The KO of a step given to another one, in one change. */
export function moveKo(team: TeamInput, from: string, old: string | undefined, to: string): TeamInput | null {
  return linkKo(old ? unlinkKo(team, from, old) : team, from, to);
}

export function placeUpright(team: TeamInput, id: string, spot: TeamSpot): TeamInput {
  if (id === FLOW_START) return { ...team, uprightStart: spot };
  if (id === LEAD) return { ...team, lead: { ...team.lead, uprightSpot: spot } };
  return { ...team, members: team.members.map((member) => (member.id === id ? { ...member, uprightSpot: spot } : member)) };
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

/**
 * A session hidden by its automaton or pipeline (SpawnedPolicy `hide`) is shown only while it asks something or has
 * failed: then the user has to see it.
 */
export const notHidden = (session: Pick<SessionInfo, 'hidden' | 'state'>) => !session.hidden || session.state === 'perm' || session.state === 'error';

/** The sessions the list, the status panel and the "for you" count show: not those of a closed pipeline run, nor the hidden ones. */
export function outsideEndedRuns<T extends Pick<SessionInfo, 'team' | 'state' | 'hidden'>>(sessions: readonly T[], runs: readonly Pick<TeamRun, 'id' | 'ended'>[], kept: ReadonlySet<string> = new Set()): T[] {
  const ended = new Set(runs.filter((run) => run.ended && !kept.has(run.id)).map((run) => run.id));
  const known = new Set(runs.map((run) => run.id));
  return sessions.filter((session) => notHidden(session) && (!session.team || (known.has(session.team.runId) ? !ended.has(session.team.runId) : session.state !== 'closed')));
}

export function koTakenBy(posts: readonly TeamPost[], index: number): string[] {
  const ko = posts[index];
  if (ko?.kind !== 'ko') return [];
  const after = posts.slice(index + 1);
  const next = after.findIndex((post) => post.kind === 'ko' && post.from === ko.from);
  const own = next < 0 ? after : after.slice(0, next);
  return [...new Set(own.filter((post) => post.kind === 'sentBack' && post.from === ko.from).flatMap((post) => post.members ?? []))];
}

const STARTS: readonly TeamPost['kind'][] = ['unlock', 'go', 'event', 'sentBack', 'resumed'];

export function memberSpan(run: TeamRun, member: TeamRunMember, session?: Pick<SessionInfo, 'state' | 'stateSince'>): { from?: number; to?: number } {
  if (member.step === 'waiting' || member.step === 'ready') return {};
  if (member.script) {
    const started = member.startedAt ?? run.at;
    return member.step === 'started' ? { from: started } : { from: started, to: started + member.script.ms };
  }
  const posts = run.feed ?? [];
  const from = posts.findLast((post) => STARTS.includes(post.kind) && post.members?.includes(member.memberId))?.at ?? run.at;
  if (member.step === 'started') return { from };
  const ended = posts.findLast((post) => post.at >= from && ((post.kind === 'ko' && post.from === member.memberId) || (post.kind === 'done' && post.members?.includes(member.memberId))))?.at;
  const quiet = session && !['work', 'starting', 'perm'].includes(session.state) ? session.stateSince : undefined;
  return { from, to: ended ?? quiet };
}

export function lastSentence(text: string, most = 140): string {
  const flat = plainText(text).replace(/\s+/g, ' ').trim();
  if (!flat) return '';
  const sentences = flat.split(/(?<=[.!?])\s+/).filter((each) => each.length > 1);
  const last = sentences.at(-1) ?? flat;
  return last.length > most ? `${last.slice(0, most - 1).trimEnd()}…` : last;
}

export function addressedParts(text: string, names: readonly string[]): string[] {
  const parts: string[][] = [[]];
  let fence = '';
  let afterBlank = false;
  for (const line of text.split('\n')) {
    const addressed = !fence && afterBlank && line.startsWith('@') && findMentions(line, names)[0]?.start === 0;
    if (addressed) parts.push([]);
    parts.at(-1)!.push(line);
    fence = fenceAfter(fence, line);
    afterBlank = line.trim() === '';
  }
  return parts.map((lines) => lines.join('\n').trim()).filter(Boolean);
}
