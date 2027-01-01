import { isDownstream, koStarts, type Team, type TeamInput, type TeamRun, type TeamRunMember } from '../../shared/teams.ts';
import type { LibraryAgent } from '../../shared/agents.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { lastSentence } from './teams.ts';

/** `go`: it waits for the user's own go; `ask`: for something else of them, an answer in its conversation */
export const LIVE_STATES = ['wait', 'work', 'ok', 'ko', 'go', 'ask'] as const;
export type LiveState = (typeof LIVE_STATES)[number];

export interface LiveAgent {
  id: string;
  name: string;
  /** under its name: what it does */
  role?: string;
  /** what its mark is drawn from, beside its name */
  about?: readonly (string | undefined)[];
  script?: boolean;
  state?: LiveState;
  /** what it is doing, in a few words */
  says?: string;
}

export interface LivePlan {
  /** the agents of one step work at the same time */
  steps: readonly (readonly LiveAgent[])[];
  /** who starts after whom; absent: each step after all of the one before */
  links?: readonly (readonly [from: string, to: string])[];
  /** who sends the work back when it is refused, and to whom */
  ko?: readonly { from: string; to: readonly string[] }[];
}

export type LiveSize = 'page' | 'tour' | 'mini';
export type LinkState = 'rest' | 'run' | 'done';
type Point = readonly [x: number, y: number];

export interface LiveMeasure { width: number; height: number; across: number; step: number; sideways: boolean }
export const LIVE_SIZES: Record<LiveSize, LiveMeasure> = {
  page: { width: 232, height: 74, across: 30, step: 42, sideways: false },
  tour: { width: 206, height: 76, across: 22, step: 44, sideways: false },
  mini: { width: 30, height: 30, across: 8, step: 24, sideways: true },
};
/** sideways, a step holds no more one over the other: the next ones are beside them */
const MOST_ABREAST = 3;
/** how far beside the cards a KO goes back, and how far from each other two of them are */
const BACK = 40;
const BACK_STEP = 16;
/** the room of the words on a KO link, past it */
const BACK_WORDS = 24;

export interface LiveLink { from: string; to: string; state: LinkState; points: readonly [Point, Point, Point, Point] }
export interface LiveBack { from: string; lit: boolean; side: number; start: Point; end: Point }
export interface LiveDrawing { width: number; height: number; spots: ReadonlyMap<string, Point>; links: LiveLink[]; backs: LiveBack[] }

export function linkState(from: LiveState | undefined, to: LiveState | undefined): LinkState {
  if (from !== 'ok') return 'rest';
  if (to === 'work' || to === 'go' || to === 'ask') return 'run';
  return to === 'ok' || to === 'ko' ? 'done' : 'rest';
}

/** Where each agent is, and the lines between them. */
export function drawLive(plan: LivePlan, size: LiveSize): LiveDrawing {
  const { width, height, across, step, sideways } = LIVE_SIZES[size];
  const [along, over] = sideways ? [width, height] : [height, width];
  const spread = (count: number) => count * over + (count - 1) * across;
  const ranks = plan.steps.map((agents) => (sideways ? Math.max(1, Math.ceil(agents.length / MOST_ABREAST)) : 1));
  const abreast = plan.steps.map((agents, row) => Math.ceil(agents.length / ranks[row]));
  const full = Math.max(...abreast.map(spread), 0);
  const deep = ranks.map((count) => count * along + (count - 1) * across);
  const starts = deep.map((_, row) => deep.slice(0, row).reduce((sum, each) => sum + each + step, 0));
  const spots = new Map<string, Point>();
  const rows = new Map<string, number>();
  for (const [row, agents] of plan.steps.entries()) for (const [place, agent] of agents.entries()) {
    const most = abreast[row], rank = Math.floor(place / most);
    const far = starts[row] + rank * (along + across), beside = (full - spread(Math.min(most, agents.length - rank * most))) / 2 + (place % most) * (over + across);
    spots.set(agent.id, sideways ? [far, beside] : [beside, far]);
    rows.set(agent.id, row);
  }
  const agents = new Map(plan.steps.flat().map((agent) => [agent.id, agent]));
  const pairs = plan.links ?? plan.steps.slice(1).flatMap((next, row) => plan.steps[row].flatMap((from) => next.map((to) => [from.id, to.id] as const)));
  const links = pairs.flatMap(([from, to]): LiveLink[] => {
    const one = spots.get(from), two = spots.get(to);
    if (!one || !two) return [];
    const start: Point = sideways ? [one[0] + width, one[1] + height / 2] : [one[0] + width / 2, one[1] + height];
    const end: Point = sideways ? [two[0], two[1] + height / 2] : [two[0] + width / 2, two[1]];
    const bend = (sideways ? end[0] - start[0] : end[1] - start[1]) * 0.55;
    const points = sideways ? [start, [start[0] + bend, start[1]], [end[0] - bend, end[1]], end] as const : [start, [start[0], start[1] + bend], [end[0], end[1] - bend], end] as const;
    return [{ from, to, points, state: linkState(agents.get(from)?.state, agents.get(to)?.state) }];
  });
  const backs: LiveBack[] = [];
  if (!sideways) for (const { from, to } of plan.ko ?? []) {
    const judge = spots.get(from);
    const targets = to.filter((id) => spots.has(id)).sort((a, b) => spots.get(b)![0] - spots.get(a)![0]);
    if (!judge || !targets.length) continue;
    const target = spots.get(targets[0])!;
    const [first, last] = [rows.get(targets[0])!, rows.get(from)!].sort((a, b) => a - b);
    const edge = Math.max(...plan.steps.slice(first, last + 1).flat().map((agent) => spots.get(agent.id)![0] + width));
    backs.push({ from, lit: agents.get(from)?.state === 'ko', side: edge + BACK + backs.length * BACK_STEP, start: [judge[0] + width, judge[1] + height / 2], end: [target[0] + width, target[1] + height / 2] });
  }
  const long = plan.steps.length ? starts[starts.length - 1] + deep[deep.length - 1] : 0;
  const [drawnWidth, drawnHeight] = sideways ? [long, full] : [full, long];
  return { width: Math.max(drawnWidth, ...backs.map((back) => back.side + BACK_WORDS)), height: drawnHeight, spots, links, backs };
}

export const linkPath = ([start, one, two, end]: LiveLink['points']) => `M${start}C${one} ${two} ${end}`;

const ROUND = 14;
export function backPath({ side, start, end }: LiveBack): string {
  const round = Math.min(ROUND, Math.abs(start[1] - end[1]) / 2);
  return `M${start}H${side - round}Q${side} ${start[1]} ${side} ${start[1] - round}V${end[1] + round}Q${side} ${end[1]} ${side - round} ${end[1]}H${end[0] + 5}`;
}

function startsAfter(members: TeamInput['members'], member: TeamInput['members'][number]): string[] {
  if (member.recruitedBy) return [member.recruitedBy];
  const recruits = (id: string) => members.filter((other) => other.recruitedBy === id).map((other) => other.id);
  return [...member.after.flatMap((id) => { const own = recruits(id); return own.length ? own : [id]; }), ...koStarts(members, member)];
}

/** The steps of a pipeline: each agent under the last of those it waits for. */
export function stepsOf(members: TeamInput['members']): TeamInput['members'][] {
  const byId = new Map(members.map((member) => [member.id, member]));
  const known = new Map<string, number>();
  const depth = (id: string, trail: ReadonlySet<string>): number => {
    const found = known.get(id);
    if (found !== undefined) return found;
    if (trail.has(id)) return 0;
    const before = startsAfter(members, byId.get(id)!).filter((other) => byId.has(other)).map((other) => depth(other, new Set([...trail, id])));
    const own = before.length ? 1 + Math.max(...before) : 0;
    known.set(id, own);
    return own;
  };
  const steps: TeamInput['members'][] = [];
  for (const member of members) {
    const at = depth(member.id, new Set());
    steps[at] = [...(steps[at] ?? []), member];
  }
  return steps.filter(Boolean);
}

const START = 'lead';

function stateOf(live: TeamRunMember | undefined, asks: boolean, asking: boolean, halted: boolean): LiveState {
  if (!live || (halted && live.step === 'started')) return 'wait';
  if (live.step === 'done') return live.verdict === 'ko' ? 'ko' : 'ok';
  if (live.step === 'started') return asking ? 'ask' : 'work';
  if (live.step === 'failed' || live.step === 'interrupted') return 'ko';
  return asks ? 'go' : live.step === 'blocked' ? 'ask' : 'wait';
}

/** A pipeline as a drawing, and where its run stands when it has one. */
export function planOf(team: Pick<TeamInput, 'lead' | 'members'>, agents: readonly LibraryAgent[], live?: { run: TeamRun; sessions: Readonly<Record<string, SessionInfo>>; asks: (member: TeamRunMember) => boolean }): LivePlan {
  const { members } = team;
  const begun = live?.run.members.some((member) => member.step !== 'waiting');
  const leading = live?.run.leadSessionId ? live.sessions[live.run.leadSessionId] : undefined;
  const told = lastSentence(leading?.lastWords ?? leading?.lastMessage ?? '');
  const lead: LiveAgent = { id: START, name: team.lead.name || t.teams.lead, role: t.teams.flow.lead, about: ['lead'], ...(live ? { state: begun || live.run.ended ? 'ok' as const : 'work' as const, ...(told ? { says: told } : {}) } : {}) };
  const drawn = (member: TeamInput['members'][number]): LiveAgent => {
    const role = agents.find((each) => each.id === member.agent)?.role || member.job;
    const found = live?.run.members.find((each) => each.memberId === member.id);
    const session = found?.sessionId ? live?.sessions[found.sessionId] : undefined;
    const asking = session?.state === 'perm';
    const state = stateOf(found, !!found && !!live?.asks(found) && !live.run.ended, asking, !!live?.run.halted || !!live?.run.ended);
    const asked = state === 'go' ? member.wait?.label || t.teams.live.publish : state === 'ask' ? t.teams.live.asks : undefined;
    const says = asked ?? (found?.verdict === 'ko' && found.step === 'done' ? found.reason : lastSentence(session?.lastWords ?? session?.lastMessage ?? ''));
    return { id: member.id, name: member.name, about: [member.job, role, member.command], ...(role ? { role } : {}), ...(member.script ? { script: true } : {}), ...(live ? { state, ...(says ? { says } : {}) } : {}) };
  };
  const ko = members.flatMap((member) => {
    const to = members.filter((other) => other.afterKo?.includes(member.id) && isDownstream(members, other.id, member.id)).map((other) => other.id);
    return to.length ? [{ from: member.id, to }] : [];
  });
  return {
    steps: [[lead], ...stepsOf(members).map((step) => step.map(drawn))],
    links: members.flatMap((member) => { const before = startsAfter(members, member); return (before.length ? before : [START]).map((other) => [other, member.id] as const); }),
    ...(ko.length ? { ko } : {}),
  };
}

export const latestRun = (team: Pick<Team, 'id'>, runs: readonly TeamRun[]) => runs.filter((run) => run.teamId === team.id).reduce<TeamRun | null>((last, run) => (last && last.at >= run.at ? last : run), null);
