// The teams: a lead and agents prepared ahead, started together on one task. Each one is an ordinary Snowkite
// session; an agent starts at launch, or once the agents it waits for are done (and the user's go, when it asks for
// it). The lead hears when each agent starts and finishes, and answers the user (server/flows/src/automation/teams/).
import { findMentions } from './mentions.ts';
import type { TagsByHand } from './tags.ts';
import type { Language } from './i18n.ts';
import { isWorkerCli, type Provider } from './providers.ts';
import { parseScript, sameScript, type Script, type ScriptOutcome } from './scripts.ts';
import { ACCOUNT_ID, EFFORTS, isPermissionMode, type Effort, type GeneratedPicture, type PermissionMode, type ResultInfo, type SentFile, type UploadedFile } from './protocol.ts';
import { isRestricted, parseAllowRules, parseRestrict, ROLE_NAME, spawnedPolicyOf, type SpawnedPolicy, type TriggerRestrict } from './triggers.ts';

export const MAX_TEAMS = 30;
export const MAX_MEMBERS = 12;
/** The most agents one member adds to its run, and how many when nothing is said. */
export const MAX_RECRUITS = 8;
export const DEFAULT_RECRUITS = 4;
export const MAX_RECRUIT_KOS = 3;
export const MAX_TEAM_NAME = 60;
export const MAX_TEAM_PROMPT = 8000;
export const MAX_TEAM_TASK = 20_000;
export const KEPT_TEAM_RUNS = 20;
export const TEAM_ID = /^[a-z0-9]{8,32}$/;
export const MEMBER_ID = /^[a-z0-9]{1,16}$/;
export const LEAD = 'lead';
export const COMMAND = /^[\w-]+(?::[\w-]+)?$/;
export const MODEL_NAME = /^[A-Za-z0-9][A-Za-z0-9._[\]-]{0,79}$/;
/** The model of a member on another agent: the agent's own ids, such as "provider/model". */
const AGENT_MODEL_NAME = /^[A-Za-z0-9][A-Za-z0-9._:/@[\]-]{0,79}$/;

export const KO_POLICIES = ['halt', 'lead', 'continue'] as const;
export type KoPolicy = (typeof KO_POLICIES)[number];
export const DEFAULT_KO: KoPolicy = 'halt';
export const MAX_VERDICT = 300;

export const WAIT_KINDS = ['you', 'pullRequest', 'delay', 'lead'] as const;
export type WaitKind = (typeof WAIT_KINDS)[number];
export const PULL_REQUEST_EVENTS = ['opened', 'checksPassed', 'approved', 'merged'] as const;
export type PullRequestEvent = (typeof PULL_REQUEST_EVENTS)[number];
export const MAX_WAIT_MINUTES = 7 * 24 * 60;
export const FINISHES = ['turn', 'verdict'] as const;
export type Finish = (typeof FINISHES)[number];
export const LATE_ACTIONS = ['notify', 'halt'] as const;
export type LateAction = (typeof LATE_ACTIONS)[number];

export type TeamWait =
  | { kind: 'you'; label?: string }
  | { kind: 'lead'; label?: string }
  | { kind: 'delay'; minutes: number; label?: string }
  | { kind: 'pullRequest'; event: PullRequestEvent; from: string; all?: boolean; repo?: string; label?: string };

export interface TeamLimit {
  minutes: number;
  action: LateAction;
}

/** What lets a member add agents to the crew of its run, once it has split the work (pipeline_recruit). */
export interface TeamRecruit {
  max: number;
  /** the models it chooses from; none: their agent's own */
  models: string[];
  /** the library's agent each of them is */
  agent?: string;
}

export interface TeamSpot {
  x: number;
  y: number;
}

export interface TeamLead {
  /** what it starts without, as a member's */
  restrict?: TriggerRestrict;
  name: string;
  prompt: string;
  model: string;
  effort: Effort | '';
  /** the account it runs on, over the run's: only a launch's choice sets it (LaunchChoice), kept in the run's copy of the crew */
  account?: string;
  spot?: TeamSpot;
  uprightSpot?: TeamSpot;
  /** the agent it works on, as a member's */
  provider?: Provider;
}

export interface TeamMember {
  id: string;
  name: string;
  agent?: string;
  job: string;
  command: string;
  prompt: string;
  model: string;
  effort: Effort | '';
  after: string[];
  afterAny?: boolean;
  wait?: TeamWait;
  afterKo?: string[];
  onKo?: KoPolicy;
  finish?: Finish;
  limit?: TeamLimit;
  spot?: TeamSpot;
  uprightSpot?: TeamSpot;
  /** a Claude Code role (.claude/agents/<role>.md), run with --agent, as a trigger's */
  role?: string;
  /** its own project folder, for a member on another provider or repository; absent: the team's */
  cwd?: string;
  /** makes it a script step: a command Snowkite runs itself, with no session (shared/scripts.ts) */
  script?: Script;
  /** permission rules it uses without asking, as a trigger's allowedTools: set from the page or the external program, never by a session */
  allowedTools?: string[];
  /** what it starts without, as a trigger's */
  restrict?: TriggerRestrict;
  account?: string;
  permissionMode?: PermissionMode;
  fastMode?: boolean;
  ultracode?: boolean;
  /** the agent it works on, 'claude' or another (shared/providers.ts); absent: the user's default agent, see crewAgent */
  provider?: Provider;
  recruit?: TeamRecruit;
  /** the member that added it, in a run's crew only */
  recruitedBy?: string;
}

export interface TeamInput {
  name: string;
  note: string;
  cwd: string;
  permissionMode: PermissionMode;
  lead: TeamLead;
  members: TeamMember[];
  start?: TeamSpot;
  uprightStart?: TeamSpot;
  /** the Claude account its runs use by default (AccountInfo.id, 'main' for the main one); absent: the default account */
  account?: string;
  spawned?: SpawnedPolicy;
}

export interface Team extends TeamInput {
  id: string;
  createdAt: number;
}

export const MEMBER_STEPS = ['waiting', 'ready', 'started', 'blocked', 'done', 'failed', 'interrupted'] as const;
export type MemberStep = (typeof MEMBER_STEPS)[number];

export interface TeamRunMember {
  memberId: string;
  name?: string;
  step: MemberStep;
  sessionId?: string;
  approved?: boolean;
  error?: string;
  /** how many times it was sent back to work (MAX_SEND_BACKS) */
  sentBack?: number;
  /** who sent it back (LEAD or a member id): their work comes back to them once it is done again */
  returnTo?: string;
  /** whose redone work it will look at again, once the scripts between them have passed on it (member ids) */
  takesBack?: string[];
  /** what blocks it: the pending lines its last turn left (set_pending) */
  blocked?: string[];
  /** the same lines as when its turn before ended: the user already saw them */
  blockedAgain?: boolean;
  verdict?: 'ok' | 'ko';
  reason?: string;
  readyAt?: number;
  startedAt?: number;
  late?: boolean;
  nudged?: boolean;
  /** a script step's last run; there from its start, so it also tells the step apart once its crew is gone */
  script?: ScriptOutcome;
  /** the user goes on without it: its part is not done */
  skipped?: boolean;
  /** the recruits its KO names */
  redo?: string[];
  /** how many times its KO sent recruits back (MAX_RECRUIT_KOS) */
  kos?: number;
}

export const POST_KINDS = ['user', 'say', 'message', 'unlock', 'waits', 'go', 'done', 'failed', 'interrupted', 'resumed', 'reopened', 'sentBack', 'returned', 'declined', 'blocked', 'cut', 'halted', 'continued', 'ko', 'event', 'late', 'seat', 'recruited', 'skipped'] as const;
export type PostKind = (typeof POST_KINDS)[number];

export interface PostPage { title: string; url: string; stored: string | null; bundle: string | null }

export interface TeamPost {
  id: number;
  at: number;
  kind: PostKind;
  /** LEAD or a member id; none for the user */
  from?: string;
  text?: string;
  /** the members an unlock started, the one waiting, or those a message was for */
  members?: string[];
  files?: SentFile[];
  /** the result card a member showed (the show_result tool), with `files` */
  result?: ResultInfo;
  generated?: GeneratedPicture;
  page?: PostPage;
  images?: string[];
  uploads?: UploadedFile[];
  cut?: true;
}

export const KEPT_POSTS = 300;
export const KEPT_ENDED_POSTS = 100;
export const MAX_POST = MAX_TEAM_TASK;
export const MAX_CHATTER = 30;
/** How many times one member can be sent back to work in a run, apart from the room's chatter: a loop between two stops there. */
export const MAX_SEND_BACKS = 10;

/**
 * A launch's own model, effort and account for the lead or a member (by first name), over the team's: the run's copy changes,
 * never the team. `account` is an AccountInfo.id ('main' for the main one) and wins over the run's and the member's own.
 */
export interface LaunchChoice { name: string; model?: string; effort?: Effort | ''; account?: string }

export interface TeamRunAgent {
  name?: string;
  role: string;
  prompt: string;
  skills: string[];
  model: string;
  effort: Effort | '';
}

export interface TeamRunCrew {
  cwd: string;
  permissionMode: PermissionMode;
  language: Language;
  lead: TeamLead;
  members: TeamMember[];
  agents: Record<string, TeamRunAgent>;
}

export interface TeamRun {
  id: string;
  teamId: string;
  teamName: string;
  leadName?: string;
  at: number;
  task: string;
  leadSessionId?: string;
  account?: string;
  spawned?: SpawnedPolicy;
  members: TeamRunMember[];
  error?: string;
  ended?: boolean;
  reopened?: boolean;
  /** started by an automaton, with nobody following it: it closes by itself once every agent is done (server/flows/src/automation/teams/) */
  auto?: boolean;
  /** stopped by the user: nothing starts or unlocks until they continue it */
  halted?: boolean;
  /** LEAD and the members whose turn the stop cut: they are told to go on when it continues */
  cut?: string[];
  crew?: TeamRunCrew;
  feed?: TeamPost[];
  /** the agents written to since their last turn: their next words go to the feed */
  replyDue?: string[];
  spoke?: string[];
  /** Members that posted a progress update (news) in their current turn: a turn that ends only to wait does not repeat it. */
  updated?: string[];
  askedBy?: Record<string, string>;
  chatter?: number;
  tags?: string[];
  manual?: { tags?: true; section?: true } & TagsByHand;
}

export interface TeamTag {
  runId: string;
  teamId: string;
  name: string;
  member: string;
  agent?: string;
  copy?: number;
}

export interface TeamsState {
  teams: Team[];
  runs: TeamRun[];
}

export const NO_TEAMS: TeamsState = { teams: [], runs: [] };

export type TeamError = 'invalid' | 'name' | 'folder' | 'lead' | 'member' | 'after' | 'cycle' | 'model' | 'effort' | 'mode' | 'command' | 'tooMany' | 'unknown' | 'role' | 'rules' | 'restrict' | 'account' | 'script';

export const DEFAULT_LEAD: TeamLead = { name: '', prompt: '', model: '', effort: '' };
export const DEFAULT_TEAM: TeamInput = { name: '', note: '', cwd: '', permissionMode: 'auto', spawned: 'close', lead: DEFAULT_LEAD, members: [] };

export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
export const textOf = (value: unknown, max: number) => (typeof value === 'string' ? value.trim().slice(0, max) : '');
export const effortOf = (value: unknown): Effort | '' | null => (value === undefined || value === '' ? '' : (EFFORTS as readonly unknown[]).includes(value) ? value as Effort : null);

export const koPolicyOf = (value: unknown): KoPolicy => (KO_POLICIES as readonly unknown[]).includes(value) ? value as KoPolicy : DEFAULT_KO;

const spotOf = (value: unknown): TeamSpot | undefined => {
  if (!isRecord(value) || typeof value.x !== 'number' || typeof value.y !== 'number' || !Number.isFinite(value.x) || !Number.isFinite(value.y)) return undefined;
  const clamp = (each: number) => Math.round(Math.max(-20_000, Math.min(20_000, each)));
  return { x: clamp(value.x), y: clamp(value.y) };
};

const ids = (value: unknown) => (Array.isArray(value) ? [...new Set(value.filter((each): each is string => typeof each === 'string'))] : []);
const minutesOf = (value: unknown) => (typeof value === 'number' && Number.isFinite(value) ? Math.max(1, Math.min(MAX_WAIT_MINUTES, Math.round(value))) : 0);

export function waitOf(entry: Record<string, unknown>): TeamWait | undefined {
  const raw = isRecord(entry.wait) ? entry.wait : entry.afterYou === true ? { kind: 'you', label: entry.pause } : null;
  if (!raw) return undefined;
  const label = textOf(raw.label, 60);
  const named = label ? { label } : {};
  if (raw.kind === 'you' || raw.kind === 'lead') return { kind: raw.kind, ...named };
  if (raw.kind === 'delay') { const minutes = minutesOf(raw.minutes); return minutes ? { kind: 'delay', minutes, ...named } : undefined; }
  if (raw.kind === 'pullRequest') {
    const event = (PULL_REQUEST_EVENTS as readonly unknown[]).includes(raw.event) ? raw.event as PullRequestEvent : 'merged';
    const from = textOf(raw.from, 16);
    const repo = textOf(raw.repo, 200);
    return { kind: 'pullRequest', event, from, ...(raw.all === true ? { all: true } : {}), ...(repo ? { repo } : {}), ...named };
  }
  return undefined;
}

const limitOf = (value: unknown): TeamLimit | undefined => {
  if (!isRecord(value)) return undefined;
  const minutes = minutesOf(value.minutes);
  return minutes ? { minutes, action: (LATE_ACTIONS as readonly unknown[]).includes(value.action) ? value.action as LateAction : 'notify' } : undefined;
};

export function repoMatches(repo: string, wanted = ''): boolean {
  const names = wanted.toLowerCase().split(/[\s,]+/).filter(Boolean);
  const own = repo.toLowerCase();
  return !names.length || names.some((name) => own === name || own.endsWith(`/${name}`));
}

export const waitsForUser = (member: Pick<TeamMember, 'wait'>) => member.wait?.kind === 'you';

export function asksUser(run: Pick<TeamRun, 'crew'>, member: Pick<TeamRunMember, 'memberId' | 'step'>, team?: Pick<Team, 'members'>): boolean {
  if (member.step !== 'ready') return false;
  const wait = (run.crew ?? team)?.members.find((each) => each.id === member.memberId)?.wait;
  return !wait || wait.kind === 'you';
}

export const newMemberId = (taken: readonly string[]) => {
  for (let count = 1; ; count++) if (!taken.includes(`m${count}`)) return `m${count}`;
};

const recruitOf = (value: unknown): TeamRecruit | undefined => {
  if (!isRecord(value)) return undefined;
  const max = typeof value.max === 'number' && Number.isFinite(value.max) ? Math.max(1, Math.min(MAX_RECRUITS, Math.round(value.max))) : DEFAULT_RECRUITS;
  const models = ids(value.models).map((model) => textOf(model, 80)).filter(Boolean);
  const agent = textOf(value.agent, 40);
  return { max, models, ...(agent ? { agent } : {}) };
};

/** How many agents a pipeline may come to hold: its members, and those they may add. */
export const placesTaken = (members: readonly Pick<TeamMember, 'recruit'>[]) => members.reduce((places, member) => places + 1 + (member.recruit?.max ?? 0), 0);

export function parseTeamInput(raw: unknown): { input: TeamInput } | { error: TeamError } {
  if (!isRecord(raw)) return { error: 'invalid' };
  const leadRaw = isRecord(raw.lead) ? raw.lead : {};
  const leadEffort = effortOf(leadRaw.effort);
  if (leadEffort === null) return { error: 'effort' };
  const lead: TeamLead = { name: textOf(leadRaw.name, 40), prompt: typeof leadRaw.prompt === 'string' ? leadRaw.prompt.slice(0, MAX_TEAM_PROMPT) : '', model: textOf(leadRaw.model, 80), effort: leadEffort };
  const leadAccount = textOf(leadRaw.account, 24);
  if (leadAccount && (leadAccount === 'main' || ACCOUNT_ID.test(leadAccount))) lead.account = leadAccount;
  const leadRestrict = restrictionOf(leadRaw.restrict);
  if (leadRestrict === 'restrict') return { error: 'restrict' };
  if (leadRestrict) lead.restrict = leadRestrict;
  const leadProvider = crewProviderOf(leadRaw.provider);
  if (leadProvider === null) return { error: 'invalid' };
  if (leadProvider) lead.provider = leadProvider;
  const leadSpot = spotOf(leadRaw.spot);
  if (leadSpot) lead.spot = leadSpot;
  const leadUpright = spotOf(leadRaw.uprightSpot);
  if (leadUpright) lead.uprightSpot = leadUpright;
  const permissionMode = raw.permissionMode === undefined ? DEFAULT_TEAM.permissionMode : raw.permissionMode;
  if (!isPermissionMode(permissionMode)) return { error: 'mode' };
  const list = Array.isArray(raw.members) ? raw.members : [];
  if (list.length > MAX_MEMBERS) return { error: 'tooMany' };
  const members: TeamMember[] = [];
  for (const entry of list) {
    if (!isRecord(entry)) return { error: 'member' };
    const given = textOf(entry.id, 16);
    const id = MEMBER_ID.test(given) && !members.some((member) => member.id === given) ? given : newMemberId(members.map((member) => member.id));
    const parsed = entry.script === undefined || entry.script === null ? agentOf(entry, id) : scriptStepOf(entry, id);
    if ('error' in parsed) return parsed;
    const { member } = parsed;
    const spot = spotOf(entry.spot);
    if (spot) member.spot = spot;
    const upright = spotOf(entry.uprightSpot);
    if (upright) member.uprightSpot = upright;
    if (!member.name) return { error: 'member' };
    if ([member.model, ...(member.recruit?.models ?? [])].some((model) => model && !modelRule(member.provider).test(model))) return { error: 'model' };
    members.push(member);
  }
  if (placesTaken(members) > MAX_MEMBERS) return { error: 'tooMany' };
  const names = new Set<string>();
  for (const name of [lead.name, ...members.map((member) => member.name)].map((each) => each.toLowerCase())) {
    if (name && names.has(name)) return { error: 'member' };
    names.add(name);
  }
  const known = new Set(members.map((member) => member.id));
  if (members.some((member) => [...member.after, ...(member.afterKo ?? [])].some((other) => other === member.id || !known.has(other)))) return { error: 'after' };
  const scripts = new Set(members.flatMap((member) => (member.script ? [member.id] : [])));
  for (const member of members) if (member.wait?.kind === 'pullRequest' && !isDownstream(members, member.wait.from, member.id)) member.wait = { ...member.wait, from: member.after.find((other) => !scripts.has(other)) ?? '' };
  // a script links no pull request: waiting for one of its would never end
  if (members.some((member) => member.wait?.kind === 'pullRequest' && (!member.wait.from || scripts.has(member.wait.from)))) return { error: 'after' };
  if (hasCycle(members)) return { error: 'cycle' };
  const input: TeamInput = { name: textOf(raw.name, MAX_TEAM_NAME), note: textOf(raw.note, 120), cwd: textOf(raw.cwd, 1000), permissionMode, lead, members };
  const start = spotOf(raw.start);
  if (start) input.start = start;
  const uprightStart = spotOf(raw.uprightStart);
  if (uprightStart) input.uprightStart = uprightStart;
  const account = textOf(raw.account, 24);
  if (account && (account === 'main' || ACCOUNT_ID.test(account))) input.account = account;
  const spawned = spawnedPolicyOf(raw.spawned);
  if (spawned) input.spawned = spawned;
  if (!input.name) return { error: 'name' };
  if (!input.cwd) return { error: 'folder' };
  if (!lead.name) return { error: 'lead' };
  if (lead.model && !modelRule(lead.provider).test(lead.model)) return { error: 'model' };
  return { input };
}

type ParsedMember = { member: TeamMember } | { error: TeamError };

/** What a member of either kind says of its place in the flow. */
function placeOf(entry: Record<string, unknown>) {
  const wait = waitOf(entry);
  const afterKo = ids(entry.afterKo);
  const onKo = koPolicyOf(entry.onKo);
  return {
    after: ids(entry.after),
    ...(wait ? { wait } : {}),
    ...(afterKo.length ? { afterKo } : {}),
    ...(entry.afterAny === true ? { afterAny: true } : {}),
    ...(onKo === DEFAULT_KO ? {} : { onKo }),
  };
}

function agentOf(entry: Record<string, unknown>, id: string): ParsedMember {
  const effort = effortOf(entry.effort);
  if (effort === null) return { error: 'effort' };
  const command = textOf(entry.command, 100).replace(/^\//, '');
  if (command && !COMMAND.test(command)) return { error: 'command' };
  const run = runSettingsOf(entry);
  if ('error' in run) return run;
  const limit = limitOf(entry.limit);
  const agent = textOf(entry.agent, 40);
  const recruit = recruitOf(entry.recruit);
  return { member: {
    id, name: textOf(entry.name, 40), job: textOf(entry.job, 60), command,
    prompt: typeof entry.prompt === 'string' ? entry.prompt.slice(0, MAX_TEAM_PROMPT) : '',
    model: textOf(entry.model, 80), effort,
    ...placeOf(entry),
    ...(entry.finish === 'verdict' ? { finish: 'verdict' as const } : {}),
    ...(limit ? { limit } : {}),
    ...(agent ? { agent } : {}),
    ...(recruit ? { recruit } : {}),
    ...run.settings,
  } };
}

/** A script step has no session: nothing of what a session takes is kept, its script and its folder are. */
function scriptStepOf(entry: Record<string, unknown>, id: string): ParsedMember {
  const script = parseScript(entry.script);
  if (!script) return { error: 'script' };
  const cwd = textOf(entry.cwd, 1000);
  return { member: { id, name: textOf(entry.name, 40), job: textOf(entry.job, 60), command: '', prompt: '', model: '', effort: '', ...placeOf(entry), ...(cwd ? { cwd } : {}), script } };
}

/**
 * Whether every script of `next` is the one the saved pipeline holds for that member: what a save from anywhere but the
 * page or a device with full access must be, since only the user writes a command.
 */
export function keepsScripts(saved: Pick<TeamInput, 'members'> | undefined, next: Pick<TeamInput, 'members'>): boolean {
  const scripts = new Map(saved?.members.map((member) => [member.id, member.script]));
  return next.members.every((member) => sameScript(member.script, scripts.get(member.id)));
}

/** What a session of the pipeline starts without, undefined when nothing; 'restrict' when it does not fit. */
function restrictionOf(raw: unknown): TriggerRestrict | 'restrict' | undefined {
  if (raw === undefined) return undefined;
  const restrict = parseRestrict(raw);
  if (typeof restrict === 'string') return 'restrict';
  return isRestricted(restrict) ? restrict : undefined;
}

/** The agent a lead or a member names: undefined for the user's default one, null when there is none of that name. */
function crewProviderOf(raw: unknown): Provider | undefined | null {
  if (raw === undefined || raw === null || raw === '') return undefined;
  return raw === 'claude' || isWorkerCli(raw) ? raw : null;
}

/** The names a model may have there: an agent's own ids, else Claude's. */
const modelRule = (provider: Provider | undefined) => (provider && provider !== 'claude' ? AGENT_MODEL_NAME : MODEL_NAME);

type Chosen = Partial<TeamMember> & { model: string };

/** Whether these choices are Claude's: it is named, or nothing else is and a model, an account or options of its own are. */
export const isOfClaude = ({ provider, model, account, restrict, ultracode }: Chosen): boolean =>
  (provider ? provider === 'claude' : !!(model || account || restrict || ultracode));

/** The agent a lead or a member works on: the one it names, Claude when its choices are Claude's and it is here, else the default. */
export const crewAgent = (chosen: Chosen, usual: Provider, claudeFound: boolean): Provider =>
  chosen.provider ?? (claudeFound && isOfClaude(chosen) ? 'claude' : usual);

/** A member's own run settings, as a trigger's; each left out when empty. */
function runSettingsOf(entry: Record<string, unknown>): { settings: Pick<TeamMember, 'role' | 'cwd' | 'allowedTools' | 'restrict' | 'account' | 'permissionMode' | 'fastMode' | 'ultracode' | 'provider'> } | { error: TeamError } {
  const role = textOf(entry.role, 64);
  if (role && !ROLE_NAME.test(role)) return { error: 'role' };
  const allowedTools = entry.allowedTools === undefined ? [] : parseAllowRules(entry.allowedTools);
  if (!allowedTools) return { error: 'rules' };
  const restrict = restrictionOf(entry.restrict);
  if (restrict === 'restrict') return { error: 'restrict' };
  const cwd = textOf(entry.cwd, 1000);
  const account = textOf(entry.account, 24);
  const own = account && (account === 'main' || ACCOUNT_ID.test(account)) ? { account } : {};
  const mode = entry.permissionMode;
  if (mode !== undefined && mode !== '' && !isPermissionMode(mode)) return { error: 'mode' };
  const tuned = { ...(isPermissionMode(mode) ? { permissionMode: mode } : {}), ...(entry.fastMode === true ? { fastMode: true } : {}), ...(entry.ultracode === true ? { ultracode: true } : {}) };
  const provider = crewProviderOf(entry.provider);
  if (provider === null) return { error: 'invalid' };
  return { settings: { ...(role ? { role } : {}), ...(cwd ? { cwd } : {}), ...(allowedTools.length ? { allowedTools } : {}), ...(restrict ? { restrict } : {}), ...own, ...tuned, ...(provider ? { provider } : {}) } };
}

function hasCycle(members: readonly TeamMember[]): boolean {
  const byId = new Map(members.map((member) => [member.id, member]));
  const state = new Map<string, 'visiting' | 'done'>();
  const visit = (id: string): boolean => {
    if (state.get(id) === 'done') return false;
    if (state.get(id) === 'visiting') return true;
    state.set(id, 'visiting');
    const looped = (byId.get(id)?.after ?? []).some(visit);
    state.set(id, 'done');
    return looped;
  };
  return members.some((member) => visit(member.id));
}

export const inputOfTeam = ({ id: _id, createdAt: _createdAt, ...input }: Team): TeamInput => input;

export function isDownstream(members: readonly Pick<TeamMember, 'id' | 'after'>[], id: string, other: string, seen = new Set<string>()): boolean {
  if (seen.has(other)) return false;
  seen.add(other);
  const own = members.find((member) => member.id === other);
  return !!own && own.after.some((each) => each === id || isDownstream(members, id, each, seen));
}

export const koStarts = (members: readonly Pick<TeamMember, 'id' | 'after'>[], member: Pick<TeamMember, 'id' | 'afterKo'>) => (member.afterKo ?? []).filter((other) => !isDownstream(members, member.id, other));

export function membersWithout(members: readonly TeamMember[], gone: ReadonlySet<string>): TeamMember[] {
  const scripts = new Set(members.flatMap((member) => (member.script ? [member.id] : [])));
  return members.filter((member) => !gone.has(member.id)).map((member) => {
    const { afterKo, wait, ...rest } = member;
    const after = member.after.filter((other) => !gone.has(other));
    const ko = afterKo?.filter((other) => !gone.has(other)) ?? [];
    const kept = wait?.kind === 'pullRequest' && gone.has(wait.from) ? waitFrom(wait, after.find((other) => !scripts.has(other))) : wait;
    return { ...rest, after, ...(ko.length ? { afterKo: ko } : {}), ...(kept ? { wait: kept } : {}) };
  });
}

/** A pull request wait moved to another agent's, or the user's go when there is none to look at. */
const waitFrom = (wait: Extract<TeamWait, { kind: 'pullRequest' }>, from: string | undefined): TeamWait => (from ? { ...wait, from } : { kind: 'you', ...(wait.label ? { label: wait.label } : {}) });

export const startsAtLaunch = (member: TeamMember, members: readonly TeamMember[] = [member]) => member.after.length === 0 && !member.wait && !koStarts(members, member).length;

export function nextSteps(team: Pick<Team, 'members'>, members: readonly TeamRunMember[]): { start: string[]; ready: string[]; unready: string[] } {
  const approved = new Set(members.filter((member) => member.approved).map((member) => member.memberId));
  const stepOf = new Map(members.map((member) => [member.memberId, member.step]));
  const start: string[] = [];
  const ready: string[] = [];
  const unready: string[] = [];
  const reworked = new Set(members.flatMap((member) => [...(member.returnTo ? [member.returnTo] : []), ...(member.takesBack ? [member.memberId] : [])]));
  const redoing = new Set(members.filter((member) => member.sentBack && (member.step === 'started' || member.step === 'blocked')).map((member) => member.memberId));
  const behind = (id: string, seen = new Set<string>()): boolean => {
    if (seen.has(id)) return false;
    seen.add(id);
    return (team.members.find((member) => member.id === id)?.after ?? []).some((other) => redoing.has(other) || behind(other, seen));
  };
  const passed = new Set(team.members.filter((member) => stepOf.get(member.id) === 'done' && !koBlocks(member, members) && !reworked.has(member.id) && !behind(member.id)).map((member) => member.id));
  for (const member of team.members) {
    const step = stepOf.get(member.id);
    if (step !== 'waiting' && step !== 'ready') continue;
    // the recruits of one member are done together, even for a member that takes the first of several
    const finished = (other: string) => {
      const inviter = team.members.find((each) => each.id === other)?.recruitedBy;
      return passed.has(other) && (!inviter || team.members.every((each) => each.recruitedBy !== inviter || passed.has(each.id)));
    };
    const failed = (other: string) => stepOf.get(other) === 'done' && members.some((each) => each.memberId === other && each.verdict === 'ko');
    const starters = koStarts(team.members, member);
    const onKo = starters.some(failed);
    const onOk = starters.length && !member.after.length ? false : member.afterAny ? member.after.length > 0 && member.after.some(finished) : member.after.every(finished);
    if (!onOk && !onKo) { if (step === 'ready') unready.push(member.id); continue; }
    if (member.wait && !approved.has(member.id)) { if (step === 'waiting') ready.push(member.id); continue; }
    start.push(member.id);
  }
  return { start, ready, unready };
}

const koBlocks = (member: TeamMember, members: readonly TeamRunMember[]) =>
  koPolicyOf(member.onKo) !== 'continue' && members.some((each) => each.memberId === member.id && each.verdict === 'ko');

export function heldByKo(team: Pick<Team, 'members'>, members: readonly TeamRunMember[], id: string): string[] {
  const own = team.members.find((member) => member.id === id);
  const live = members.find((member) => member.memberId === id);
  if (!own || !live || (live.step !== 'waiting' && live.step !== 'ready' && !live.takesBack)) return [];
  return own.after.filter((other) => {
    const waited = team.members.find((member) => member.id === other);
    return !!waited && members.some((each) => each.memberId === other && each.step === 'done') && koBlocks(waited, members);
  });
}

/**
 * The scripts a member waits for before it takes redone work back: those after that work and before the member that have
 * not passed on it. One that takes the first of several (afterAny) is not held by a script that failed.
 */
export function scriptsToPass(team: Pick<Team, 'members'>, members: readonly TeamRunMember[], id: string, redone: readonly string[]): string[] {
  const afterAny = !!team.members.find((member) => member.id === id)?.afterAny;
  return team.members.filter((member) => {
    const live = members.find((each) => each.memberId === member.id);
    if (!member.script || !live || !isDownstream(team.members, member.id, id) || !redone.some((other) => isDownstream(team.members, other, member.id))) return false;
    if (live.step === 'failed') return !afterAny;
    return live.step !== 'done' || (koBlocks(member, members) && !afterAny);
  }).map((member) => member.id);
}

const TAKES_KO: readonly MemberStep[] = ['started', 'blocked', 'interrupted'];
export function koTakers(team: Pick<Team, 'members'>, members: readonly TeamRunMember[], id: string): string[] {
  // redone already, and on its way back through the scripts between them
  const redone = members.find((each) => each.memberId === id)?.takesBack;
  if (redone) return redone;
  return members
    .filter((each) => each.memberId !== id && TAKES_KO.includes(each.step) && (each.returnTo === id || !!team.members.find((own) => own.id === each.memberId)?.afterKo?.includes(id)))
    .map((each) => each.memberId);
}

export function koPending(team: Pick<Team, 'members'>, members: readonly TeamRunMember[]): string[] {
  // one whose KO sends nobody back any more waits for the user, whether it holds a step or not
  const holding = new Set([...members.flatMap((member) => heldByKo(team, members, member.memberId)), ...members.filter(wornOut).map((member) => member.memberId)]);
  return [...holding].filter((id) => !koTakers(team, members, id).length);
}

export const runIsLive = (run: TeamRun) => !run.ended;

export const MEMBER_ENDS: readonly MemberStep[] = ['done', 'failed'];
export const canSendBack = (member: TeamRunMember) => MEMBER_ENDS.includes(member.step) && (member.sentBack ?? 0) < MAX_SEND_BACKS;
export const canRelaunch = (member: TeamRunMember) => member.step === 'interrupted' || member.step === 'failed';
export const STUCK_STEPS: readonly MemberStep[] = ['blocked', 'interrupted', 'failed'];
/** Whether the user may go on without this member: one added during the run, that stopped before its part was done. */
export const canSkip = (members: readonly Pick<TeamMember, 'id' | 'recruitedBy'>[], live: Pick<TeamRunMember, 'memberId' | 'step'>) =>
  STUCK_STEPS.includes(live.step) && members.some((member) => member.id === live.memberId && !!member.recruitedBy);
/** Its KO sent recruits back as many times as it can: the user decides. */
export const wornOut = (live: Pick<TeamRunMember, 'kos' | 'verdict'>) => live.verdict === 'ko' && (live.kos ?? 0) >= MAX_RECRUIT_KOS;

export function agentCopy(members: readonly Pick<TeamMember, 'name' | 'agent'>[], name: string): number {
  const own = members.find((member) => member.name === name);
  if (!own?.agent) return 0;
  return members.filter((member) => member.agent === own.agent).indexOf(own);
}

export function taggedNames(text: string, names: readonly string[]): string[] {
  return [...new Set(findMentions(text, names).map((mention) => names.find((name) => name.toLowerCase() === mention.name.toLowerCase()) ?? mention.name))];
}

const TAG = /(?<![\p{L}\p{N}._-])@([\p{L}][\p{L}\p{N}_-]*)(?![\p{L}\p{N}_/\\-]|\.[\p{L}\p{N}_-])/gu;
export function unknownTags(text: string, names: readonly string[]): string[] {
  const known = findMentions(text, names).map((mention) => mention.start);
  return [...new Set([...text.matchAll(TAG)].filter((match) => !known.includes(match.index)).map((match) => match[0]))];
}

export function lastTeamRuns(runs: readonly TeamRun[]): Map<string, TeamRun> {
  const last = new Map<string, TeamRun>();
  for (const run of runs) if (!last.has(run.teamId) || last.get(run.teamId)!.at < run.at) last.set(run.teamId, run);
  return last;
}

