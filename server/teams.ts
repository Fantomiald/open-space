// The teams (shared/teams.ts): kept in OFFICE_DIR/teams.json (0600, written atomically) with their last runs. A launch
// starts the lead's session, then each agent whose conditions are met; when an agent's turn ends, it is done: the lead
// is told what it said, and the agents waiting for it start, given its last words. An agent that waits for the user's go
// is ready once the others it waits for are done, and starts when the user (or the lead) says so.
import { shortResult, storedResult } from './result-card.ts';
import { randomBytes } from 'node:crypto';
import { readFile, rename, writeFile } from 'node:fs/promises';
import { isLanguage, type Language } from '../shared/i18n.ts';
import { cutMarkdown } from '../shared/cut-markdown.ts';
import { MAX_SCRIPT_OUTPUT, type ScriptOutcome } from '../shared/scripts.ts';
import { parseTagsByHand, renamedTags, renamedTagsByHand, storedTags, tagsByHand } from '../shared/tags.ts';
import { ACCOUNT_ID, isPermissionMode, type GeneratedPicture, type ImageUpload, type PermissionMode, type PullRequestLink, type ResultInfo, type SentFile, type SessionInfo, type UploadedFile, type WorkerCli } from '../shared/protocol.ts';
import {
  agentCopy, canRelaunch, canSendBack, effortOf, heldByKo, isDownstream, isRecord, koPolicyOf, KEPT_ENDED_POSTS, KEPT_POSTS, KEPT_TEAM_RUNS, LEAD, MAX_CHATTER, MAX_POST, MAX_TEAMS, MAX_VERDICT, MEMBER_ENDS, MEMBER_STEPS, MODEL_NAME, nextSteps,
  membersWithout, parseTeamInput, POST_KINDS, repoMatches, scriptsToPass, startsAtLaunch, STUCK_STEPS, TEAM_ID, taggedNames, unknownTags, waitsForUser,
  type KoPolicy, type LaunchChoice, type PostPage, type Team, type TeamError, type TeamInput, type TeamMember, type TeamPost, type TeamRun, type TeamRunAgent, type TeamRunCrew, type TeamRunMember, type TeamsState, type TeamWait,
} from '../shared/teams.ts';
import { spawnedPolicyOf, type TriggerRestrict } from '../shared/triggers.ts';
import { en } from './i18n/en.ts';
import { fr } from './i18n/fr.ts';
import { st } from './i18n/index.ts';
import { asArray, asNumber, asString, isJson } from './json.ts';
import { generatedOf } from './normalizer.ts';
import { UPLOAD_ID } from './uploads.ts';
import { ScriptRefused, type RunScript, type ScriptResult } from './scripts.ts';
import type { TurnEnd } from './session.ts';

const newId = () => randomBytes(8).toString('hex');
const SWEEP_MS = 5_000;
/** how long an automaton's finished run stays quiet before it closes by itself: the lead's last turn comes first */
const AUTO_CLOSE_MS = 60_000;
const LAST_WORDS = 4000;
const lastWordsOf = (text: string) => cutMarkdown(defused(text), LAST_WORDS);
const RETRY_MS = 3_000;

export type TeamPlan = TeamRunCrew & { id: string; name: string };

export type Attached = { images?: ImageUpload[]; files?: string[] };

export interface StartAsked {
  team: TeamPlan;
  run: TeamRun;
  /** LEAD, or the member's id */
  member: string;
  name: string;
  model: string;
  effort: TeamMember['effort'];
  prompt: string;
  attached?: Attached;
  agent?: string;
  copy?: number;
  /** the folder it runs in: the member's own, else the team's */
  cwd: string;
  role?: string;
  allowedTools?: string[];
  account?: string;
  restrict?: TriggerRestrict;
  permissionMode?: PermissionMode;
  fastMode?: boolean;
  ultracode?: boolean;
  /** the agent it works on instead of Claude Code (TeamMember.provider) */
  provider?: WorkerCli;
}

const MAX_POST_FILES = 50;
const MAX_HANDED = MAX_POST + 1000;
const STORED_FILE = /^[0-9a-f]{64}\.[a-z0-9]{1,8}$/;

function sentFileOf(raw: unknown): SentFile[] {
  if (!isJson(raw) || typeof raw.title !== 'string' || typeof raw.size !== 'number' || typeof raw.image !== 'boolean') return [];
  const stored = typeof raw.stored === 'string' && STORED_FILE.test(raw.stored) ? raw.stored : null;
  return [{ title: raw.title.slice(0, 200), stored, image: raw.image, size: raw.size, ...(raw.page === true ? { page: true as const } : {}), ...(raw.video === true ? { video: true as const } : {}) }];
}

function uploadOf(raw: unknown): UploadedFile[] {
  if (!isJson(raw) || typeof raw.id !== 'string' || !UPLOAD_ID.test(raw.id) || typeof raw.name !== 'string' || typeof raw.size !== 'number') return [];
  return [{ id: raw.id, name: raw.name, size: raw.size }];
}

function pageOf(raw: unknown): PostPage | undefined {
  if (!isJson(raw) || !asString(raw.url).startsWith('https://')) return undefined;
  const kept = (name: unknown) => (typeof name === 'string' && STORED_FILE.test(name) ? name : null);
  return { title: asString(raw.title).slice(0, 200), url: asString(raw.url), stored: kept(raw.stored), bundle: kept(raw.bundle) };
}

function withinLimits<Post extends Pick<TeamPost, 'text' | 'files' | 'cut'>>(post: Post): Post {
  const text = post.text && cutMarkdown(post.text, MAX_POST);
  const files = post.files?.slice(0, MAX_POST_FILES);
  const cut = post.cut || text !== post.text || files?.length !== post.files?.length;
  return { ...post, ...(text ? { text } : {}), ...(files ? { files } : {}), ...(cut ? { cut: true as const } : {}) };
}

const postsTo = (run: TeamRun, member: string): TeamPost[] => (run.feed ?? []).filter((post) => (post.kind === 'message' || post.kind === 'say' || post.kind === 'user' || post.kind === 'sentBack' || (post.kind === 'go' && post.text)) && post.members?.includes(member));

export interface TeamsOptions {
  file: string;
  /** `onWait`: called when the session waits for a place among the live ones (server/seats.ts), before it starts or gives up */
  start: (asked: StartAsked, onWait: (places: number) => void) => Promise<SessionInfo>;
  send: (sessionId: string, text: string, attached?: Attached) => void;
  keepAttached?: (attached: Attached) => Pick<TeamPost, 'images' | 'uploads'>;
  keptImage?: (name: string) => ImageUpload | null;
  sessionState: (sessionId: string) => SessionInfo['state'] | null;
  /** runs a script step (server/scripts.ts) */
  runScript?: RunScript;
  lastWords: (sessionId: string) => string;
  pending?: (sessionId: string) => string[];
  pullRequests?: (sessionId: string) => PullRequestLink[];
  watchPullRequests?: (sessionId: string, repo?: string) => void;
  interrupt?: (sessionId: string) => void;
  /** the user stopped the run, or let it go on: what waits to wake this session leaves the line, or takes its turn again (server/wakes.ts) */
  unline?: (sessionId: string) => void;
  reline?: (sessionId: string) => void;
  allowedFolder: (cwd: string) => string | null;
  user: () => string;
  news?: () => boolean;
  onChange: () => void;
  onReady?: (run: TeamRun, memberId: string, name: string, last: { from: string; text: string } | null) => void;
  onKo?: (run: TeamRun, name: string, reason: string, halted: boolean) => void;
  onLate?: (run: TeamRun, name: string, minutes: number, halted: boolean) => void;
  agent?: (id: string) => TeamRunAgent | undefined;
  release?: (sessionId: string) => void;
  /** puts the sessions of a run that closed by itself to rest, as "Close" does */
  rest?: (sessionIds: string[]) => void;
  dropped?: (sessionId: string, forgotten: boolean) => void;
  paused?: (sessionId: string) => boolean;
  capacity?: () => number;
  log: (message: string, error?: unknown) => void;
  now?: () => number;
}

export type TeamWords = typeof fr.teams;
const dictionaryOf = (language: Language) => (language === 'en' ? en : fr);
const wordsOf = (language: Language): TeamWords => dictionaryOf(language).teams;
const currentLanguage = (): Language => (st === en ? 'en' : 'fr');

const SPOOFED = /^(\s*)\[((?:Équipe|Equipe|Team|Pipeline|Message de|Message from)\b[^\]\n]*)\]/gimu;
const SPOOFED_OPEN = /^(\s*)\[(?=(?:Équipe|Equipe|Team|Pipeline|Message de|Message from)\b)/gimu;
export const defused = (text: string) => text.replace(SPOOFED, '$1$2:').replace(SPOOFED_OPEN, '$1');

const plain = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
export const unsigned = (text: string, name: string) => {
  const colon = text.indexOf(':');
  return colon > 0 && plain(text.slice(0, colon).trim()) === plain(name) ? text.slice(colon + 1).trim() : text;
};

const withoutLeadingTag = (text: string, name: string) => {
  const tag = `@${name}`;
  return plain(text.slice(0, tag.length)) === plain(tag) && !/[\p{L}\p{N}_-]/u.test(text.charAt(tag.length)) ? text.slice(tag.length).replace(/^[\s,:]+/, '') : text;
};

const blockedOf = (raw: unknown) => asArray(raw).filter((each): each is string => typeof each === 'string' && each.trim() !== '').slice(0, 10).map((each) => each.slice(0, 300));
const working = (state: SessionInfo['state'] | null) => state === 'work' || state === 'perm' || state === 'starting';

const clearVerdict = (member: TeamRunMember) => { delete member.verdict; delete member.reason; };

/** The members that are sessions: a script step has no @name, takes no place among the live ones and no launch choice. */
const agentsOf = (members: readonly TeamMember[]) => members.filter((member) => !member.script);
const runKey = (run: TeamRun, member: TeamRunMember) => `${run.id}:${member.memberId}`;

/** How a turn or a script ended, for what comes next (Teams.endStep). `said`: its last words, or the script's output. */
interface Ending { said: string; answered: boolean; spoke: boolean; replying: boolean }

function storedOutcome(raw: unknown): ScriptOutcome | undefined {
  if (!isJson(raw)) return undefined;
  return { code: typeof raw.code === 'number' ? raw.code : null, ms: asNumber(raw.ms), output: asString(raw.output).slice(-MAX_SCRIPT_OUTPUT), ...(raw.timedOut === true ? { timedOut: true as const } : {}) };
}

const alive = (state: SessionInfo['state'] | null) => state !== null && state !== 'closed' && state !== 'error';

function parseCrew(raw: unknown): TeamRunCrew | undefined {
  if (!isJson(raw) || !isPermissionMode(raw.permissionMode) || !isLanguage(raw.language)) return undefined;
  const parsed = parseTeamInput({ name: 'run', cwd: asString(raw.cwd), permissionMode: raw.permissionMode, lead: raw.lead, members: raw.members });
  if ('error' in parsed) return undefined;
  const agents: Record<string, TeamRunAgent> = {};
  for (const [id, entry] of Object.entries(isJson(raw.agents) ? raw.agents : {})) {
    if (!isRecord(entry)) continue;
    agents[id] = {
      role: asString(entry.role), prompt: asString(entry.prompt), model: asString(entry.model), effort: effortOf(entry.effort) ?? '',
      skills: asArray(entry.skills).filter((each): each is string => typeof each === 'string'),
    };
  }
  return { cwd: parsed.input.cwd, permissionMode: parsed.input.permissionMode, language: raw.language, lead: parsed.input.lead, members: parsed.input.members, agents };
}

function pruned(runs: readonly TeamRun[]): TeamRun[] {
  const counts = new Map<string, number>();
  return runs.filter((run) => {
    if (!run.ended) return true;
    const count = (counts.get(run.teamId) ?? 0) + 1;
    counts.set(run.teamId, count);
    return count <= KEPT_TEAM_RUNS;
  });
}

/** The run's copies of the lead and members, with a launch's own model and effort; an error for a name not in the team or a value that does not fit. */
function withChoices(team: Team, choices: readonly LaunchChoice[]): Pick<TeamRunCrew, 'lead' | 'members'> | { error: string } {
  const lead = structuredClone(team.lead);
  const members = structuredClone(team.members);
  const agents = agentsOf(members);
  for (const choice of choices) {
    const wanted = choice.name.trim().toLowerCase();
    const own = lead.name.toLowerCase() === wanted ? lead : agents.find((member) => member.name.toLowerCase() === wanted);
    if (!own) return { error: st.teams.mcp.noTeammate([lead.name, ...agents.map((member) => member.name)]) };
    const effort = effortOf(choice.effort);
    if ((choice.model && !MODEL_NAME.test(choice.model)) || effort === null) return { error: st.teams.errors[choice.model && !MODEL_NAME.test(choice.model) ? 'model' : 'effort'] };
    if (choice.account !== undefined && choice.account !== 'main' && !ACCOUNT_ID.test(choice.account)) return { error: st.teams.errors.account };
    if (choice.model) own.model = choice.model;
    if (effort) own.effort = effort;
    if (choice.account) own.account = choice.account;
  }
  return { lead, members };
}

function parseStored(raw: unknown): TeamsState {
  if (!isJson(raw)) return { teams: [], runs: [] };
  const teams = asArray(raw.teams).flatMap((entry): Team[] => {
    if (!isJson(entry) || !TEAM_ID.test(asString(entry.id))) return [];
    const parsed = parseTeamInput(entry);
    return 'input' in parsed ? [{ ...parsed.input, id: asString(entry.id), createdAt: asNumber(entry.createdAt) }] : [];
  }).slice(0, MAX_TEAMS);
  const runs = asArray(raw.runs).flatMap((entry): TeamRun[] => {
    if (!isJson(entry) || !TEAM_ID.test(asString(entry.id)) || !TEAM_ID.test(asString(entry.teamId))) return [];
    const members = asArray(entry.members).flatMap((member): TeamRunMember[] => {
      if (!isJson(member)) return [];
      const step = MEMBER_STEPS.find((known) => known === member.step);
      if (!step) return [];
      const sessionId = asString(member.sessionId);
      const script = storedOutcome(member.script);
      const takesBack = asArray(member.takesBack).filter((each): each is string => typeof each === 'string' && !!each);
      return [{
        memberId: asString(member.memberId), step, ...(sessionId ? { sessionId } : {}), ...(asString(member.name) ? { name: asString(member.name).slice(0, 40) } : {}),
        ...(member.approved === true ? { approved: true } : {}), ...(asString(member.error) ? { error: asString(member.error).slice(0, 300) } : {}),
        ...(asNumber(member.sentBack) ? { sentBack: Math.max(0, Math.floor(asNumber(member.sentBack)!)) } : {}), ...(asString(member.returnTo) ? { returnTo: asString(member.returnTo) } : {}),
        ...(takesBack.length ? { takesBack } : {}),
        ...(blockedOf(member.blocked).length ? { blocked: blockedOf(member.blocked) } : {}), ...(member.blockedAgain === true ? { blockedAgain: true } : {}),
        ...(member.verdict === 'ok' || member.verdict === 'ko' ? { verdict: member.verdict } : {}), ...(asString(member.reason) ? { reason: asString(member.reason).slice(0, MAX_VERDICT) } : {}),
        ...(asNumber(member.readyAt) ? { readyAt: asNumber(member.readyAt) } : {}), ...(asNumber(member.startedAt) ? { startedAt: asNumber(member.startedAt) } : {}), ...(member.late === true ? { late: true } : {}), ...(member.nudged === true ? { nudged: true } : {}),
        ...(script ? { script } : {}),
      }];
    });
    const lead = asString(entry.leadSessionId);
    const ended = entry.ended === true;
    const feed = asArray(entry.feed).flatMap((post): TeamPost[] => {
      if (!isJson(post)) return [];
      const kind = POST_KINDS.find((known) => known === post.kind);
      if (!kind) return [];
      const members = asArray(post.members).filter((each): each is string => typeof each === 'string');
      const files = asArray(post.files).flatMap(sentFileOf);
      const result = storedResult(post.result), generated = generatedOf(post.generated), page = pageOf(post.page);
      const images = asArray(post.images).filter((name): name is string => typeof name === 'string' && STORED_FILE.test(name));
      const uploads = asArray(post.uploads).flatMap(uploadOf);
      return [withinLimits({
        id: asNumber(post.id), at: asNumber(post.at), kind, ...(asString(post.from) ? { from: asString(post.from) } : {}),
        ...(asString(post.text) ? { text: asString(post.text) } : {}), ...(members.length ? { members } : {}), ...(files.length ? { files } : {}), ...(result ? { result } : {}),
        ...(generated ? { generated } : {}), ...(page ? { page } : {}), ...(images.length ? { images } : {}), ...(uploads.length ? { uploads } : {}), ...(post.cut === true ? { cut: true as const } : {}),
      })];
    }).slice(ended ? -KEPT_ENDED_POSTS : -KEPT_POSTS);
    const crew = parseCrew(entry.crew);
    const manual = isJson(entry.manual) ? { ...(entry.manual.tags === true ? { tags: true as const } : {}), ...(entry.manual.section === true ? { section: true as const } : {}), ...parseTagsByHand(entry.manual) } : undefined;
    return [{
      ...(manual && Object.keys(manual).length ? { manual } : {}),
      id: asString(entry.id), teamId: asString(entry.teamId), teamName: asString(entry.teamName).slice(0, 60), ...(asString(entry.leadName) ? { leadName: asString(entry.leadName).slice(0, 40) } : {}), at: asNumber(entry.at), task: asString(entry.task),
      members, ...(feed.length ? { feed } : {}), ...(asArray(entry.replyDue).length ? { replyDue: asArray(entry.replyDue).filter((each): each is string => typeof each === 'string') } : {}), ...(asArray(entry.spoke).length ? { spoke: asArray(entry.spoke).filter((each): each is string => typeof each === 'string') } : {}), ...(asArray(entry.updated).length ? { updated: asArray(entry.updated).filter((each): each is string => typeof each === 'string') } : {}), ...(lead ? { leadSessionId: lead } : {}), ...(typeof entry.account === 'string' ? { account: entry.account } : {}), ...(spawnedPolicyOf(entry.spawned) ? { spawned: spawnedPolicyOf(entry.spawned)! } : {}), ...(asString(entry.error) ? { error: asString(entry.error).slice(0, 300) } : {}), ...(ended ? { ended: true } : {}), ...(entry.reopened === true ? { reopened: true } : {}), ...(entry.auto === true && !ended ? { auto: true } : {}), ...(entry.halted === true && !ended ? { halted: true } : {}), ...(asArray(entry.cut).length && !ended ? { cut: asArray(entry.cut).filter((each): each is string => typeof each === 'string') } : {}), ...(crew ? { crew } : {}), ...(asNumber(entry.chatter) ? { chatter: Math.max(0, Math.floor(asNumber(entry.chatter)!)) } : {}), ...(storedTags({ tags: entry.tags }).length ? { tags: storedTags({ tags: entry.tags }) } : {}),
    }];
  });
  return { teams, runs: pruned(runs) };
}

export class Teams {
  private teams: Team[] = [];
  private runs: TeamRun[] = [];
  private readonly options: TeamsOptions;
  private readonly now: () => number;
  private writes: Promise<unknown> = Promise.resolve();
  private timer: NodeJS.Timeout | undefined;
  private readonly starting = new Set<string>();
  /** the running scripts, by run and member: aborting one stops what it started, and its result then counts for nothing */
  private readonly running = new Map<string, AbortController>();

  constructor(options: TeamsOptions) {
    this.options = options;
    this.now = options.now ?? Date.now;
  }

  async load() {
    try { ({ teams: this.teams, runs: this.runs } = parseStored(JSON.parse(await readFile(this.options.file, 'utf8')))); } catch { return; }
    if (this.interruptGone()) await this.store();
  }

  private interruptGone(run?: TeamRun): boolean {
    let changed = false;
    for (const each of run ? [run] : this.runs) {
      if (each.ended) continue;
      // a script step is there only as long as its script runs
      const lost = (member: TeamRunMember) => (member.sessionId ? !alive(this.options.sessionState(member.sessionId)) : !!member.script && !this.running.has(runKey(each, member)));
      const gone = each.members.filter((member) => member.step === 'started' && lost(member));
      for (const member of gone) member.step = 'interrupted';
      if (gone.length) { this.post(each, { kind: 'interrupted', members: gone.map((member) => member.memberId) }); changed = true; }
    }
    return changed;
  }

  start() {
    this.timer = setInterval(() => this.sweep(), SWEEP_MS);
    this.timer.unref();
  }

  stop() { clearInterval(this.timer); }

  state(): TeamsState {
    return {
      teams: this.teams.map((team) => ({ ...team })),
      runs: this.runs.map(({ replyDue: _replyDue, spoke: _spoke, updated: _updated, askedBy: _askedBy, ...run }) => ({
        ...run, members: run.members.map((member) => ({ ...member })), ...(run.feed ? { feed: run.ended ? run.feed.slice(-KEPT_ENDED_POSTS) : [...run.feed] } : {}),
      })),
    };
  }

  list(): Team[] { return this.state().teams; }

  allRuns(): readonly TeamRun[] { return this.runs; }
  get(id: string): Team | undefined { return this.teams.find((team) => team.id === id); }
  run(id: string): TeamRun | undefined { return this.runs.find((run) => run.id === id); }
  liveRuns(teamId: string): TeamRun[] { return this.runs.filter((run) => run.teamId === teamId && !run.ended); }

  async save(id: string | undefined, raw: TeamInput | unknown): Promise<{ team: Team } | { error: TeamError }> {
    const parsed = parseTeamInput(raw);
    if ('error' in parsed) return parsed;
    const cwd = this.options.allowedFolder(parsed.input.cwd);
    if (!cwd) return { error: 'folder' };
    // a member's own folder is checked like the team's; the team's own is not repeated
    const members: TeamMember[] = [];
    for (const { cwd: given, ...member } of parsed.input.members) {
      const own = given ? this.options.allowedFolder(given) : cwd;
      if (!own) return { error: 'folder' };
      members.push(own === cwd ? member : { ...member, cwd: own });
    }
    const input = { ...parsed.input, cwd, members };
    let team: Team;
    if (id === undefined) {
      if (this.teams.length >= MAX_TEAMS) return { error: 'tooMany' };
      team = { ...input, id: newId(), createdAt: this.now() };
      this.teams.push(team);
    } else {
      const index = this.teams.findIndex((candidate) => candidate.id === id);
      if (index < 0) return { error: 'unknown' };
      team = { ...this.teams[index], ...input };
      this.teams[index] = team;
      const changed = this.liveRuns(team.id).filter((live) => this.dropRemoved(live, team));
      for (const live of changed) await this.advance(live);
      if (changed.length) return { team: { ...team } };
    }
    await this.store();
    return { team: { ...team } };
  }

  private dropRemoved(run: TeamRun, team: Team): boolean {
    if (!run.crew) return false;
    const gone = new Set(run.members.filter((member) => (member.step === 'waiting' || member.step === 'ready') && !team.members.some((each) => each.id === member.memberId)).map((member) => member.memberId));
    if (!gone.size) return false;
    run.members = run.members.filter((member) => !gone.has(member.memberId));
    run.crew.members = membersWithout(run.crew.members, gone);
    return true;
  }

  async remove(id: string): Promise<string[]> {
    if (!this.get(id)) return [];
    const resting = this.liveRuns(id).flatMap((live) => this.close(live));
    this.teams = this.teams.filter((team) => team.id !== id);
    await this.store();
    return resting;
  }

  /** Why a launch's choices do not fit this team (a name not in it, a value that does not fit), null when they do: checked before anything starts. */
  checkChoices(teamId: string, choices: readonly LaunchChoice[]): string | null {
    const team = this.get(teamId);
    if (!team) return st.teams.unknown;
    const chosen = withChoices(team, choices);
    return 'error' in chosen ? chosen.error : null;
  }

  /**
   * Launches a team on a task; `choices`: this run's own model, effort and account for some of them (the governor's pick, a webhook's), by first
   * name; `auto`: an automaton launches it, so it closes by itself once done. When its lead has to wait for a place among
   * the live sessions, it gives the run back at once and the lead starts later, unless `onWait` is given: then it is told
   * and the launch waits for the lead (a trigger's run, shown as waiting).
   */
  async launch(teamId: string, task: string, account?: string, choices: readonly LaunchChoice[] = [], auto = false, onWait?: (places: number) => void): Promise<TeamRun | { error: string }> {
    const team = this.get(teamId);
    if (!team) return { error: st.teams.unknown };
    const capacity = this.options.capacity?.();
    const together = agentsOf(team.members).filter((member) => startsAtLaunch(member, team.members)).length + 1;
    if (capacity !== undefined && together > capacity) return { error: st.teams.tooBig(together, capacity) };
    const chosen = withChoices(team, choices);
    if ('error' in chosen) return chosen;
    const crew: TeamRunCrew = {
      cwd: team.cwd, permissionMode: team.permissionMode, language: currentLanguage(), lead: chosen.lead, members: chosen.members, agents: this.resolveAgents(team.members),
    };
    const runAccount = account ?? team.account ?? '';
    const run: TeamRun = {
      id: newId(), teamId, teamName: team.name, leadName: team.lead.name, at: this.now(), task: task.trim(), crew, ...(auto ? { auto: true } : {}), ...(runAccount ? { account: runAccount === 'main' ? '' : runAccount } : {}), ...(team.spawned ? { spawned: team.spawned } : {}),
      members: team.members.map((member) => ({ memberId: member.id, name: member.name, step: 'waiting' })),
    };
    this.runs = [run, ...this.runs];
    if (run.task) this.post(run, { kind: 'user', text: run.task });
    const plan = this.planOf(run)!;
    await this.untilWaiting(run, LEAD, onWait, (waits) => this.startLead(plan, run, waits));
    return run;
  }

  private async startLead(plan: TeamPlan, run: TeamRun, onWait: (places: number) => void) {
    try {
      const lead = await this.options.start({ team: plan, run, member: LEAD, name: plan.lead.name, model: plan.lead.model, effort: plan.lead.effort, prompt: this.leadPrompt(plan, run), cwd: plan.cwd, ...(plan.lead.account ? { account: plan.lead.account } : {}) }, onWait);
      run.leadSessionId = lead.id;
      if (this.drop(run, lead.id)) return;
      for (const post of postsTo(run, LEAD).filter((each) => each.kind === 'user')) this.deliver(run, LEAD, post.text ?? '', true, this.attachedTo([post]).attached);
      if (run.halted) {
        run.cut = [...new Set([...(run.cut ?? []), LEAD])];
        this.cutTurn(lead.id);
        await this.store();
        return;
      }
    } catch (error) {
      run.error = (error instanceof Error ? error.message : String(error)).slice(0, 300);
      run.ended = true;
      this.options.log(`team ${plan.name}`, error);
      await this.store();
      return;
    }
    await this.advance(run);
  }

  /**
   * Runs the start of `who` (LEAD or a member id) and waits for it, or only until its session waits for a place among the
   * live ones, said in the room: the rest goes on by itself, so that a launch or the next agents are not held for hours.
   * With `told`, it is told of the wait and the whole start is waited for.
   */
  private untilWaiting(run: TeamRun, who: string, told: ((places: number) => void) | undefined, start: (onWait: (places: number) => void) => Promise<void>): Promise<void> {
    return new Promise((resolve) => {
      const onWait = (places: number) => {
        this.post(run, { kind: 'seat', from: who, text: String(places) });
        void this.store();
        if (told) told(places);
        else resolve();
      };
      start(onWait).catch((error: unknown) => this.options.log('teams: cannot start', error)).finally(resolve);
    });
  }

  /** A message for this session waits for a place among the live ones (server/wakes.ts): the room says it. */
  waitsForSeat(sessionId: string, places: number) {
    const found = this.runOf(sessionId);
    if (!found || found.run.ended) return;
    this.post(found.run, { kind: 'seat', from: found.member, text: String(places) });
    void this.store();
  }

  /** Atrium stops with messages of these sessions still waiting for a place: they are not kept, so their agents show as interrupted, to relaunch. */
  async cutOff(sessionIds: readonly string[]) {
    for (const sessionId of sessionIds) {
      const found = this.runOf(sessionId);
      const member = found?.run.members.find((each) => each.memberId === found.member);
      if (!found || found.run.ended || member?.step !== 'started') continue;
      member.step = 'interrupted';
      this.post(found.run, { kind: 'interrupted', members: [member.memberId] });
    }
    await this.store();
  }

  private resolveAgents(members: readonly TeamMember[]): Record<string, TeamRunAgent> {
    const agents: Record<string, TeamRunAgent> = {};
    for (const member of members) {
      const found = member.agent ? this.options.agent?.(member.agent) : undefined;
      if (!member.agent || !found || agents[member.agent]) continue;
      agents[member.agent] = { role: found.role, prompt: found.prompt, skills: [...found.skills], model: found.model, effort: found.effort };
    }
    return agents;
  }

  private planOf(run: TeamRun): TeamPlan | null {
    if (run.crew) return { id: run.teamId, name: run.teamName, ...run.crew };
    const team = this.get(run.teamId);
    if (!team) return null;
    return { id: team.id, name: team.name, cwd: team.cwd, permissionMode: team.permissionMode, language: currentLanguage(), lead: team.lead, members: team.members, agents: this.resolveAgents(team.members) };
  }

  private languageOf(run: TeamRun): Language { return run.crew?.language ?? currentLanguage(); }

  private words(run: TeamRun): TeamWords { return wordsOf(this.languageOf(run)); }

  /** The user's go for a member that waits for it; `words`: what they said with it (a reply on Telegram), kept in the room and given to the member. */
  async approve(runId: string, memberId: string, words = ''): Promise<boolean> {
    const run = this.run(runId);
    const member = run?.members.find((each) => each.memberId === memberId);
    if (!run || run.ended || run.halted || !member || (member.step !== 'waiting' && member.step !== 'ready')) return false;
    member.approved = true;
    const said = defused(words.trim());
    this.post(run, { kind: 'go', members: [memberId], ...(said ? { text: said } : {}) });
    await this.advance(run);
    return true;
  }

  /** The user's no for a member that waits for their go: it keeps waiting, and the lead hears it with their words. */
  async decline(runId: string, memberId: string, words = ''): Promise<boolean> {
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    const member = run?.members.find((each) => each.memberId === memberId);
    if (!run || !plan || run.ended || !member || member.step !== 'ready') return false;
    const said = defused(words.trim());
    this.post(run, { kind: 'declined', members: [memberId], ...(said ? { text: said } : {}) });
    this.tellLead(run, this.words(run).declined(this.nameOf(plan, memberId), this.options.user(), said), true);
    await this.store();
    return true;
  }

  /**
   * Sends a done (or failed) member back to work with a note, the room's chatter cap left aside: its session goes on
   * with the note (or starts again when it is gone), and once done again its work goes back to `from` (LEAD or a
   * member; none: the user), a member then starting again on it. At most MAX_SEND_BACKS times per member and run.
   */
  async sendBack(runId: string, memberId: string, note: string, from?: string): Promise<{ ok: true } | { error: 'unknown' | 'ended' | 'self' | 'notDone' | 'tooMany' }> {
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    const member = run?.members.find((each) => each.memberId === memberId);
    if (!run || !plan || !member) return { error: 'unknown' };
    if (run.ended) return { error: 'ended' };
    if (from === memberId) return { error: 'self' };
    // as through MCP: an agent or the lead that sends a script back would run it at will, past the user's go
    if (from && plan.members.find((each) => each.id === memberId)?.script) return { error: 'unknown' };
    if (!MEMBER_ENDS.includes(member.step)) return { error: 'notDone' };
    if (!canSendBack(member)) return { error: 'tooMany' };
    await this.rework(plan, run, member, note, from);
    return { ok: true };
  }

  /** sendBack once it is allowed, as also a KO does for those the pipeline links to it. */
  private async rework(plan: TeamPlan, run: TeamRun, member: TeamRunMember, note: string, from?: string) {
    const text = defused(note.trim());
    member.sentBack = (member.sentBack ?? 0) + 1;
    if (from) member.returnTo = from; else delete member.returnTo;
    delete member.error;
    this.post(run, { kind: 'sentBack', members: [member.memberId], ...(from ? { from } : {}), ...(text ? { text } : {}) });
    // before anything is awaited: a script after it, running or cut, works on what is about to change
    this.rewindAfter(plan, run, member.memberId);
    await this.wake(plan, run, member, this.sentBackText(plan, run, text, from));
    await this.advance(run);
  }

  /** A script's run that no longer counts stops: the step waits to run again, after the user's go when it is behind one. */
  private rewind(run: TeamRun, member: TeamRunMember, own: TeamMember) {
    this.stopScript(run, member);
    clearVerdict(member);
    member.step = 'waiting';
    if (waitsForUser(own)) delete member.approved;
  }

  /**
   * The scripts after a step that redoes its work run again once it is redone, not on the work as it was: when it is sent
   * back, and when it is done (`done`), for those started meanwhile and those that had ended on the old work. `except`: the
   * one that takes the work back, started again by that.
   */
  private rewindAfter(plan: TeamPlan, run: TeamRun, redone: string, { except, done = false }: { except?: string; done?: boolean } = {}) {
    for (const member of run.members) {
      const own = plan.members.find((each) => each.id === member.memberId);
      const stale = member.memberId !== except && (member.step === 'started' || member.step === 'interrupted' || (done && member.step === 'done'));
      if (own?.script && stale && isDownstream(plan.members, redone, own.id)) this.rewind(run, member, own);
    }
  }

  /** What the one sent back reads; from a script that ended KO, its reason comes with its output. */
  private sentBackText(plan: TeamPlan, run: TeamRun, note: string, from?: string): string {
    const words = this.words(run);
    const name = from ? this.nameOf(plan, from) : this.options.user();
    const news = this.options.news?.() ?? true;
    const output = run.members.find((each) => each.memberId === from && each.verdict === 'ko')?.script?.output.trim();
    if (!output) return words.sentBack(name, note, news);
    return `${words.sentBack(name, '', news)}\n\n${words.koOutput(name, note)}\n${this.fenced(run, output)}`;
  }

  /** A script's output as an agent gets it: data from a program, under a tag it cannot guess, as a webhook's (runPrompt). */
  private fenced(run: TeamRun, output: string): string {
    const tag = `script-output-${randomBytes(6).toString('hex')}`;
    return `${dictionaryOf(this.languageOf(run)).prompt.scriptOutput(tag)}\n<${tag}>\n${output}\n</${tag}>`;
  }

  /** A script step before an agent: how it ended, and what it wrote. */
  private scriptSaid(run: TeamRun, name: string, done: TeamRunMember): string {
    const { code, ms, output } = done.script!;
    const said = output.trim();
    const ended = `${name} (${done.reason ?? this.words(run).scriptReason(code, Math.round(ms / 1000))}):`;
    return said ? `${ended}\n${this.fenced(run, said)}` : ended;
  }

  /** Starts a done member's turn again with a message: in its session when Open Space still has it, else in a new one (memberPrompt reads the room). */
  private async wake(plan: TeamPlan, run: TeamRun, member: TeamRunMember, text: string) {
    clearVerdict(member);
    delete member.takesBack;
    const own = plan.members.find((each) => each.id === member.memberId);
    // behind the user's go, each run of a script asks for it again: advance then says it waits
    if (own?.script && waitsForUser(own)) {
      this.rewind(run, member, own);
      return;
    }
    if (member.sessionId && this.options.sessionState(member.sessionId) !== null) {
      member.step = 'started';
      member.startedAt = this.now();
      delete member.late;
      delete member.nudged;
      if (run.spoke?.includes(member.memberId)) run.spoke = run.spoke.filter((each) => each !== member.memberId);
      this.hand(member.sessionId, text);
      return;
    }
    await this.startMember(plan, run, member);
  }

  async startNow(runId: string, memberId: string): Promise<boolean> {
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    const member = run?.members.find((each) => each.memberId === memberId);
    if (!run || !plan || run.ended || run.halted || !member || (member.step !== 'waiting' && member.step !== 'ready')) return false;
    // the lead's signal, which a script step takes only when that is what it waits for
    const own = plan.members.find((each) => each.id === memberId);
    if (own?.script && !(own.wait?.kind === 'lead' && member.step === 'ready')) return false;
    await this.startMember(plan, run, member);
    await this.store();
    return true;
  }

  async relaunch(runId: string, memberId: string): Promise<boolean> {
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    const member = run?.members.find((each) => each.memberId === memberId);
    if (!run || !plan || run.ended || run.halted || !member || !canRelaunch(member)) return false;
    clearVerdict(member);
    if (!member.sessionId || this.options.sessionState(member.sessionId) === null) {
      delete member.error;
      this.post(run, { kind: 'resumed', members: [memberId] });
      await this.startMember(plan, run, member);
      await this.store();
      return true;
    }
    member.step = 'started';
    delete member.error;
    delete member.blocked;
    this.post(run, { kind: 'resumed', members: [memberId] });
    this.hand(member.sessionId!, this.words(run).resume);
    await this.store();
    return true;
  }

  async end(runId: string): Promise<string[]> {
    const run = this.run(runId);
    if (!run) return [];
    const resting = this.close(run);
    await this.store();
    return resting;
  }

  async setAccount(runId: string, account: string): Promise<string[]> {
    const run = this.run(runId);
    if (!run || run.ended) return [];
    run.account = account;
    await this.store();
    const own = new Set((run.crew?.members ?? []).filter((member) => member.account).map((member) => member.id));
    return [run.leadSessionId, ...run.members.filter((member) => !own.has(member.memberId)).map((member) => member.sessionId)].filter((id): id is string => !!id);
  }

  async halt(runId: string): Promise<boolean> {
    const run = this.run(runId);
    if (!run || run.ended || run.halted) return false;
    run.halted = true;
    const cut = [
      ...(run.leadSessionId && working(this.options.sessionState(run.leadSessionId)) ? [{ id: LEAD, sessionId: run.leadSessionId }] : []),
      ...run.members.flatMap((member) => (member.sessionId && member.step === 'started' && working(this.options.sessionState(member.sessionId)) ? [{ id: member.memberId, sessionId: member.sessionId }] : [])),
    ];
    const scripts = this.stopScripts(run);
    run.cut = [...cut.map((each) => each.id), ...scripts];
    if (run.feed?.at(-1)?.kind === 'continued') run.feed.pop();
    this.post(run, { kind: 'halted' });
    for (const each of cut) this.cutTurn(each.sessionId);
    // one done its part, that a message was about to wake, stays asleep too
    for (const id of this.sessionsOf(run)) this.options.unline?.(id);
    await this.store();
    return true;
  }

  async continue(runId: string): Promise<boolean> {
    const run = this.run(runId);
    if (!run || run.ended || !run.halted) return false;
    const words = this.words(run);
    const cut = run.cut ?? [];
    delete run.halted;
    delete run.cut;
    for (const id of this.sessionsOf(run)) this.options.reline?.(id);
    run.chatter = 0;
    if (run.feed?.at(-1)?.kind === 'halted') run.feed.pop();
    else this.post(run, { kind: 'continued' });
    const plan = this.planOf(run);
    for (const member of run.members) {
      if (!cut.includes(member.memberId) || member.step !== 'interrupted') continue;
      // a script that was cut runs again from its start, after the user's go when it is behind one
      if (member.script) {
        if (plan) await this.wake(plan, run, member, words.goOn);
      } else if (member.sessionId && alive(this.options.sessionState(member.sessionId))) {
        member.step = 'started';
        this.hand(member.sessionId, words.goOn);
      }
    }
    this.tellLead(run, words.continued(this.options.user()));
    for (const held of plan ? this.koHolding(plan, run) : []) this.tellLead(run, words.memberKo(this.nameOf(plan!, held.memberId), held.reason ?? '', this.options.user()), true);
    await this.advance(run);
    return true;
  }

  private koHolding(plan: TeamPlan, run: TeamRun): TeamRunMember[] {
    const held = new Set(run.members.flatMap((member) => heldByKo(plan, run.members, member.memberId)));
    return run.members.filter((member) => held.has(member.memberId));
  }

  /**
   * An agent's verdict on its part. A KO comes before the part is done: once done, those after it may have started, and
   * the KO would route nothing (`done`); an OK after a KO frees those it held.
   */
  async verdict(sessionId: string, ok: boolean, reason: string): Promise<{ ok: true } | { error: 'notInTeam' | 'ended' | 'lead' | 'done' }> {
    const found = this.runOf(sessionId);
    if (!found) return { error: 'notInTeam' };
    if (found.run.ended) return { error: 'ended' };
    const member = found.run.members.find((each) => each.memberId === found.member);
    if (!member) return { error: 'lead' };
    if (!ok && member.step === 'done' && member.verdict !== 'ko') return { error: 'done' };
    const cleared = ok && member.step === 'done' && member.verdict === 'ko';
    member.verdict = ok ? 'ok' : 'ko';
    const text = defused(reason.trim()).slice(0, MAX_VERDICT);
    if (text) member.reason = text; else delete member.reason;
    if (cleared) {
      this.post(found.run, { kind: 'done', members: [member.memberId] });
      await this.advance(found.run);
      return { ok: true };
    }
    await this.store();
    return { ok: true };
  }

  private cutTurn(sessionId: string) {
    try { this.options.interrupt?.(sessionId); } catch (error) { this.options.log('teams: cannot interrupt', error); }
  }

  async rename(runId: string, name: string) {
    const run = this.run(runId);
    if (!run) return;
    run.teamName = name.slice(0, 60);
    await this.store();
  }

  /** What a member sent the user (its SendUserFile, or a result card): shown in the room too, under its name, sent to nobody. */
  async filesSent(sessionId: string, caption: string, files: SentFile[], result?: ResultInfo, generated?: GeneratedPicture) {
    const found = this.runOf(sessionId);
    if (!found || found.run.ended || !(files.length || result)) return;
    this.post(found.run, { kind: 'message', from: found.member, ...(caption.trim() ? { text: defused(caption.trim()) } : {}), files, ...(result ? { result: shortResult(result) } : {}), ...(generated ? { generated } : {}) });
    await this.store();
  }

  async pagePublished(sessionId: string, page: PostPage) {
    const found = this.runOf(sessionId);
    if (!found || found.run.ended) return;
    this.post(found.run, { kind: 'message', from: found.member, page });
    const shown = found.run.feed!.at(-1);
    found.run.feed = found.run.feed!.filter((post) => post === shown || post.page?.url !== page.url);
    await this.store();
  }

  async setTags(runId: string, tags: string[], byHand = false) {
    const run = this.run(runId);
    if (!run) return;
    const before = run.tags ?? [];
    const kept = storedTags({ tags });
    if (kept.length) run.tags = kept; else delete run.tags;
    if (byHand) run.manual = { ...run.manual, tags: true, ...tagsByHand(run.manual, before, kept) };
    await this.store();
  }

  async sectionByHand(runId: string) {
    const run = this.run(runId);
    if (!run || run.manual?.section) return;
    run.manual = { ...run.manual, section: true };
    await this.store();
  }

  async renameTag(from: string, to: string) {
    let changed = false;
    for (const run of this.runs) {
      const tags = run.tags && renamedTags(run.tags, from, to);
      if (tags) { run.tags = tags; changed = true; }
      const held = run.manual && renamedTagsByHand(run.manual, from, to);
      if (held) { run.manual = { ...run.manual, ...held }; changed = true; }
    }
    if (changed) await this.store();
  }

  async forget(runId: string): Promise<string[]> {
    const run = this.run(runId);
    if (!run) return [];
    const ids = this.close(run);
    this.runs = this.runs.filter((each) => each !== run);
    await this.store();
    return ids;
  }

  namesOf(runId: string): string[] {
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    return plan ? [plan.lead.name, ...agentsOf(plan.members).map((member) => member.name)] : [];
  }

  lostTags(runId: string, text: string): string[] {
    const user = this.options.user();
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    return unknownTags(text, [...(plan ? this.mentionIds(plan).keys() : []), ...(user ? [user] : [])]);
  }

  sessionsOfRun(runId: string): string[] {
    const run = this.run(runId);
    return run && !run.ended ? this.sessionsOf(run) : [];
  }

  /**
   * Whether something goes on in a run by itself: its lead or an agent at work, starting, or paused by the usage limit, or
   * an agent waiting for its time (a delay, a pull request, a go). Not one left open on a failed, blocked or interrupted
   * agent, a KO, or halted: only the user moves it on.
   */
  isWorking(runId: string): boolean {
    const run = this.run(runId);
    if (!run || run.ended || run.halted) return false;
    if (run.members.some((member) => member.step === 'ready') || [...this.starting].some((key) => key.startsWith(`${run.id}:`))) return true;
    return this.sessionsOf(run).some((id) => working(this.options.sessionState(id)) || (this.options.paused?.(id) ?? false));
  }

  private sessionsOf(run: TeamRun): string[] {
    return [run.leadSessionId, ...run.members.map((member) => member.sessionId)].filter((id): id is string => !!id);
  }

  private close(run: TeamRun): string[] {
    run.ended = true;
    delete run.reopened;
    delete run.auto;
    delete run.halted;
    delete run.cut;
    this.stopScripts(run);
    if (run.feed) run.feed = run.feed.slice(-KEPT_ENDED_POSTS);
    return this.sessionsOf(run);
  }

  private stopScript(run: TeamRun, member: TeamRunMember): boolean {
    const key = runKey(run, member);
    const stop = this.running.get(key);
    if (!stop) return false;
    this.running.delete(key);
    stop.abort();
    return true;
  }

  /** Stops the run's scripts, which are then interrupted; gives their member ids. */
  private stopScripts(run: TeamRun): string[] {
    const stopped = run.members.filter((member) => this.stopScript(run, member));
    for (const member of stopped) member.step = 'interrupted';
    return stopped.map((member) => member.memberId);
  }

  /** The step waits to be relaunched: its session, or its script, could not start. */
  private stepFailed(run: TeamRun, member: TeamRunMember, name: string, message: string, error: unknown) {
    member.step = 'failed';
    member.error = message.slice(0, 300);
    this.post(run, { kind: 'failed', from: member.memberId, text: member.error });
    this.options.log(`team ${run.teamName}: ${name}`, error);
    this.tellLead(run, this.words(run).memberFailed(name, member.error));
  }

  /** Runs a script step without holding the caller: the pipeline goes on when it ends. */
  private startScript(plan: TeamPlan, run: TeamRun, member: TeamRunMember, own: TeamMember) {
    member.script = { code: null, ms: 0, output: '' };
    delete member.error;
    // stopped while its caller went on: nothing runs, and continue starts it, as a session that is cut
    if (run.ended || run.halted) {
      member.step = 'interrupted';
      if (run.halted) run.cut = [...new Set([...(run.cut ?? []), member.memberId])];
      return;
    }
    const stop = new AbortController();
    this.stopScript(run, member);
    this.running.set(runKey(run, member), stop);
    this.runStep(plan, run, member, own, stop).catch((error: unknown) => this.options.log('teams: script step', error));
  }

  private async runStep(plan: TeamPlan, run: TeamRun, member: TeamRunMember, own: TeamMember, stop: AbortController) {
    const key = runKey(run, member);
    // stopped or started again meanwhile: what this run of it gives changes nothing
    const late = () => this.running.get(key) !== stop;
    let result: ScriptResult;
    try {
      result = await this.options.runScript!({ ...own.script!, cwd: own.cwd || plan.cwd, input: this.scriptInput(plan, run, own), signal: stop.signal, owner: { kind: 'run', id: run.id } });
    } catch (error) {
      if (late()) return;
      this.running.delete(key);
      this.stepFailed(run, member, own.name, this.scriptError(run, error), error);
      await this.store();
      return;
    }
    // stopped by no one here: Atrium is quitting, and load says it was interrupted
    if (late() || result.stopped) return;
    this.running.delete(key);
    await this.scriptEnded(this.planOf(run) ?? plan, run, member, own, result);
  }

  /** The one line a script step reads on its standard input: the run's task and the last words of the steps before it. */
  private scriptInput(plan: TeamPlan, run: TeamRun, own: TeamMember): string {
    const before = own.after.flatMap((id) => {
      const done = run.members.find((each) => each.memberId === id);
      if (done?.script) return done.verdict ? [{ name: this.nameOf(plan, id), output: done.script.output }] : [];
      return done?.sessionId ? [{ name: this.nameOf(plan, id), output: lastWordsOf(this.options.lastWords(done.sessionId)) }] : [];
    });
    return `${JSON.stringify({ task: run.task, before })}\n`;
  }

  private scriptError(run: TeamRun, error: unknown): string {
    if (!(error instanceof ScriptRefused)) return error instanceof Error ? error.message : String(error);
    const words = dictionaryOf(this.languageOf(run)).scripts;
    return error.key ? words.missingKey(error.key) : words.folder;
  }

  /** Exit code 0 is OK; any other, or no time left, is KO. */
  private async scriptEnded(plan: TeamPlan, run: TeamRun, member: TeamRunMember, own: TeamMember, { stdout: _stdout, ...outcome }: ScriptResult) {
    const words = this.words(run);
    const ko = !!outcome.timedOut || outcome.code !== 0;
    const output = defused(outcome.output);
    member.script = { ...outcome, output };
    member.verdict = ko ? 'ko' : 'ok';
    if (ko) member.reason = outcome.timedOut ? words.scriptTimedOut(own.script!.minutes) : words.scriptReason(outcome.code, Math.round(outcome.ms / 1000));
    await this.endStep(plan, run, member, { said: output.trim(), answered: false, spoke: false, replying: false });
  }

  async reopen(runId: string): Promise<{ ok: true } | { error: string }> {
    const run = this.run(runId);
    if (!run?.ended || !this.planOf(run)) return { error: st.teams.cannotReopen };
    run.ended = false;
    run.reopened = true;
    run.chatter = 0;
    delete run.error;
    this.post(run, { kind: 'reopened' });
    this.interruptGone(run);
    await this.advance(run);
    return { ok: true };
  }

  runOf(sessionId: string): { run: TeamRun; member: string } | null {
    for (const run of this.runs) {
      if (run.leadSessionId === sessionId) return { run, member: LEAD };
      const found = run.members.find((member) => member.sessionId === sessionId);
      if (found) return { run, member: found.memberId };
    }
    return null;
  }

  /** An agent changed what it leaves pending (set_pending): a blocked one with nothing left is at work again, without waiting for its turn to end. */
  async pendingChanged(sessionId: string) {
    const found = this.runOf(sessionId);
    const member = found?.run.members.find((each) => each.memberId === found.member);
    if (!found || found.run.ended || member?.step !== 'blocked' || blockedOf(this.options.pending?.(sessionId)).length) return;
    member.step = 'started';
    delete member.blocked;
    await this.store();
  }

  async turnEnded(sessionId: string, how: TurnEnd) {
    const found = this.runOf(sessionId);
    if (!found || found.run.ended) return;
    if (how !== 'done' && this.options.paused?.(sessionId)) return;
    const { run } = found;
    const plan = this.planOf(run);
    const words = this.words(run);
    const said = defused(this.options.lastWords(sessionId));
    const replying = run.replyDue?.includes(found.member) ?? false;
    if (replying) run.replyDue = run.replyDue!.filter((each) => each !== found.member);
    const spoke = run.spoke?.includes(found.member) ?? false;
    if (spoke) run.spoke = run.spoke!.filter((each) => each !== found.member);
    const updated = run.updated?.includes(found.member) ?? false;
    if (updated) run.updated = run.updated!.filter((each) => each !== found.member);
    const answered = how === 'done' && !!said && replying && !spoke;
    const repeats = updated && this.onlyWaits(run, found.member, sessionId) && !/[?@]/.test(said);
    const asker = run.askedBy?.[found.member];
    const member = run.members.find((each) => each.memberId === found.member);
    const open = !!member && (member.step === 'started' || STUCK_STEPS.includes(member.step));
    if (answered && !repeats) {
      // a part still open passes its tags on once it ends (endStep), when it is known who gets the work anyway
      const asked = plan && member && !open ? this.askedInReply(run, plan, said, [found.member, ...(asker ? [asker] : [])]) : [];
      this.post(run, { kind: 'say', from: found.member, text: said, ...(asked.length ? { members: asked } : {}) });
      for (const id of asked) this.deliver(run, id, words.message(this.nameOf(plan!, found.member), said), true);
    }
    if (asker) {
      const { [found.member]: _answered, ...others } = run.askedBy!;
      run.askedBy = others;
      if (answered && plan) this.deliver(run, asker, words.message(this.nameOf(plan, found.member), said), false);
    }
    if (found.member === LEAD || !member) { await this.store(); return; }
    const name = plan ? this.nameOf(plan, member.memberId) : member.name ?? member.memberId;
    if (open && how === 'exited') {
      if (member.step === 'started') {
        member.step = 'interrupted';
        this.post(run, { kind: 'interrupted', members: [member.memberId] });
        this.tellLead(run, words.memberInterrupted(name, this.options.user()));
      }
      await this.store();
      return;
    }
    if (!open || how === 'exited') {
      this.rest(run, member);
      await this.store();
      return;
    }
    if (how === 'interrupted') {
      member.step = 'interrupted';
      delete member.blocked;
      if (!run.halted) this.post(run, { kind: 'cut', members: [member.memberId] });
      await this.store();
      return;
    }
    if (how === 'failed') {
      member.step = 'failed';
      delete member.blocked;
      this.post(run, { kind: 'failed', from: member.memberId, text: said });
      this.tellLead(run, words.memberFailed(name, said), true);
      await this.store();
      return;
    }
    const pending = blockedOf(this.options.pending?.(sessionId));
    if (pending.length) {
      const again = member.blocked?.join('\n') === pending.join('\n');
      member.step = 'blocked';
      member.blocked = pending;
      member.blockedAgain = again || undefined;
      if (!again) {
        this.post(run, { kind: 'blocked', from: member.memberId, text: pending.join('\n') });
        this.tellLead(run, words.memberBlocked(name, pending, this.options.user()));
      }
      await this.store();
      return;
    }
    const own = plan?.members.find((each) => each.id === member.memberId);
    if (own?.finish === 'verdict' && !member.verdict) {
      member.step = 'started';
      delete member.blocked;
      delete member.error;
      if (said && !answered && !spoke && !repeats) this.post(run, { kind: 'say', from: member.memberId, text: said });
      if (!member.nudged) this.tellLead(run, words.memberNoVerdict(name, said));
      member.nudged = true;
      await this.store();
      return;
    }
    await this.endStep(plan, run, member, { said, answered, spoke, replying });
  }

  /** A step is done: an agent's turn ended its part, or a script ended. A script's output is shown, never read for @names. */
  private async endStep(plan: TeamPlan | null, run: TeamRun, member: TeamRunMember, ending: Ending) {
    const { said, spoke } = ending;
    const own = plan?.members.find((each) => each.id === member.memberId);
    const name = plan ? this.nameOf(plan, member.memberId) : member.name ?? member.memberId;
    const script = !!own?.script;
    // what the others are told it said: a script's output is data to them
    const told = script && said ? this.fenced(run, said) : said;
    const targets = this.koTargets(plan, run, member);
    const recheck = this.toRecheck(plan, run, member);
    const report = this.reports(run, member, ending, script);
    const already = [...recheck.map((each) => each.memberId), ...targets.map((each) => each.id)];
    if (report) this.postReport(run, member, said, script ? null : plan, already);
    else if (ending.answered && plan) {
      const skipped = [member.memberId, LEAD, ...already, ...(member.returnTo ? [member.returnTo] : [])];
      for (const id of this.askedInReply(run, plan, said, skipped)) this.deliver(run, id, this.words(run).message(name, said), true);
    }
    this.postEnd(run, member, ending, report);
    if (await this.tellEnd(run, member, { name, told, spoke, script, targets, policy: koPolicyOf(own?.onKo) })) return;
    // what an agent said to one of them by its name is its note; a script's output is not read for one
    if (plan) await this.passOn(plan, run, member, { name, told, recheck, targets, note: report && !script ? said : '' });
    else this.rest(run, member);
    this.sayAllDone(run);
    await this.store();
  }

  /** The agents the pipeline starts, or sends back to, because this step ended KO. */
  private koTargets(plan: TeamPlan | null, run: TeamRun, member: TeamRunMember): TeamMember[] {
    if (!plan || member.verdict !== 'ko') return [];
    return plan.members.filter((each) => each.afterKo?.includes(member.memberId) && this.canTakeKo(run, each.id));
  }

  /** The steps done after one that redid its work on its own account: they look at it again. */
  private toRecheck(plan: TeamPlan | null, run: TeamRun, member: TeamRunMember): TeamRunMember[] {
    if (!plan || member.verdict === 'ko' || !member.sentBack || run.members.some((each) => each.memberId === member.returnTo)) return [];
    // a script among them runs again by itself (rewindAfter)
    return run.members.filter((each) => {
      const own = plan.members.find((one) => one.id === each.memberId);
      return each.step === 'done' && !own?.script && !!own?.after.includes(member.memberId);
    });
  }

  /** Tells the lead how the step ended; true when its KO stops the pipeline, and nothing else follows. */
  private async tellEnd(run: TeamRun, member: TeamRunMember, { name, told, spoke, script, targets, policy }: { name: string; told: string; spoke: boolean; script: boolean; targets: TeamMember[]; policy: KoPolicy }): Promise<boolean> {
    const words = this.words(run);
    if (member.verdict !== 'ko') {
      this.tellLead(run, spoke ? words.memberDoneSaid(name) : words.memberDone(name, told));
      return false;
    }
    const reason = member.reason ?? '';
    if (targets.length) { this.tellLead(run, words.memberKoRouted(name, reason, targets.map((each) => each.name))); return false; }
    if (policy === 'halt') {
      this.rest(run, member);
      await this.halt(run.id);
      this.options.onKo?.(run, name, reason, true);
      return true;
    }
    // a script's output, as data: the lead has no session of it to read
    const output = script && told ? `\n${told}` : '';
    if (policy !== 'lead') { this.tellLead(run, `${words.memberKoGoesOn(name, reason)}${output}`); return false; }
    this.tellLead(run, `${words.memberKo(name, reason, this.options.user())}${output}`, true);
    this.options.onKo?.(run, name, reason, false);
    return false;
  }

  /**
   * Whether what was said at the end goes in the room. A script's output always does; an agent's words do not when they
   * already are there, or when its note, sending work back, said it.
   */
  private reports(run: TeamRun, member: TeamRunMember, { said, answered, spoke }: Ending, script: boolean): boolean {
    if (!said || script) return !!said;
    if (answered || run.members.some((each) => each.returnTo === member.memberId)) return false;
    const last = run.feed?.findLast((post) => post.kind === 'say' || post.kind === 'message' || post.kind === 'user');
    return !(spoke && last?.kind === 'message' && last.from === member.memberId);
  }

  /** `tags`: the plan its @names are read with, none for a script; `already`: those who get it anyway. */
  private postReport(run: TeamRun, member: TeamRunMember, said: string, tags: TeamPlan | null, already: string[]) {
    const skipped = new Set([member.memberId, LEAD, ...already]);
    const asked = tags ? this.tagged(tags, said).filter((id) => !skipped.has(id)) : [];
    this.post(run, { kind: 'say', from: member.memberId, text: said, ...(asked.length ? { members: asked } : {}) });
    for (const id of asked) this.deliver(run, id, this.words(run).message(this.nameOf(tags!, member.memberId), said), true);
  }

  /** Those an answer tags with @Name, `skipped` aside. It counts as the room's chatter: two agents could thank each other forever. */
  private askedInReply(run: TeamRun, plan: TeamPlan, said: string, skipped: string[]): string[] {
    const asked = this.tagged(plan, said).filter((id) => !skipped.includes(id));
    if (!asked.length || run.halted) return [];
    run.chatter = (run.chatter ?? 0) + 1;
    if (run.chatter === MAX_CHATTER) this.tellLead(run, this.words(run).paused(MAX_CHATTER, this.options.user()), true);
    return run.chatter > MAX_CHATTER ? [] : asked;
  }

  private postEnd(run: TeamRun, member: TeamRunMember, { spoke, replying }: Ending, report: boolean) {
    const reworking = run.members.some((each) => each.returnTo === member.memberId);
    if (member.verdict === 'ko') this.post(run, { kind: 'ko', from: member.memberId, ...(member.reason ? { text: member.reason } : {}) });
    else if (!report && !reworking && !spoke && !replying) this.post(run, { kind: 'done', members: [member.memberId] });
    member.step = 'done';
    delete member.blocked;
    delete member.error;
  }

  /** What follows a finished step: those who look at it again, those its KO starts, the next ones, and who sent it back. */
  private async passOn(plan: TeamPlan, run: TeamRun, member: TeamRunMember, { name, told, recheck, targets, note }: { name: string; told: string; recheck: TeamRunMember[]; targets: TeamMember[]; note: string }) {
    if (member.sentBack) this.rewindAfter(plan, run, member.memberId, { except: member.returnTo, done: member.verdict !== 'ko' });
    // a script that sent the work back but waits to run anyway starts with the others: giving it back would start it twice
    const sender = run.members.find((each) => each.memberId === member.returnTo);
    if (sender && (sender.step === 'waiting' || sender.step === 'ready') && plan.members.find((each) => each.id === sender.memberId)?.script) delete member.returnTo;
    for (const each of recheck) {
      if (!this.holdBack(plan, run, each, member.memberId)) await this.wake(plan, run, each, this.words(run).returned(name, told));
    }
    for (const target of targets) {
      const live = run.members.find((each) => each.memberId === target.id);
      const whole = note && this.tagged(plan, note).includes(target.id) ? withoutLeadingTag(note, target.name) : '';
      if (!run.ended && live && canSendBack(live)) await this.rework(plan, run, live, whole || member.reason || note, member.memberId);
    }
    await this.advance(run);
    this.rest(run, member);
    await this.giveBack(plan, run, member, name, told);
  }

  private sayAllDone(run: TeamRun) {
    if (!run.members.every((each) => MEMBER_ENDS.includes(each.step))) return;
    this.post(run, { kind: 'done' });
    if (this.leadHasToDecide(run)) this.tellLead(run, this.words(run).allDone(this.options.user()));
  }

  /** An agent that finishes on its verdict ends its turn without one, nothing blocking it: it waits for a pull request or a task. */
  private onlyWaits(run: TeamRun, memberId: string, sessionId: string): boolean {
    const member = run.members.find((each) => each.memberId === memberId);
    const own = this.planOf(run)?.members.find((each) => each.id === memberId);
    return member?.step === 'started' && own?.finish === 'verdict' && !member.verdict && !blockedOf(this.options.pending?.(sessionId)).length;
  }

  /** A member sent back by another is done again: the sender, when it is a member, takes the work back (the lead already heard it). */
  private async giveBack(plan: TeamPlan, run: TeamRun, member: TeamRunMember, name: string, said: string) {
    const to = member.returnTo;
    delete member.returnTo;
    const sender = to && to !== LEAD ? run.members.find((each) => each.memberId === to) : undefined;
    if (!sender) return;
    const text = this.words(run).returned(name, said);
    this.post(run, { kind: 'returned', from: member.memberId, members: [sender.memberId] });
    const script = !!plan.members.find((each) => each.id === sender.memberId)?.script;
    // a script runs once all it sent back are done, not on the first of them
    if (script && run.members.some((each) => each.returnTo === sender.memberId)) return;
    if (this.holdBack(plan, run, sender, member.memberId)) { await this.store(); return; }
    // a script cannot be told: one already running starts again, on the work as it now is
    if (sender.step === 'started' && !script) { this.deliver(run, sender.memberId, text, false); return; }
    if (sender.step !== 'started' && !MEMBER_ENDS.includes(sender.step)) return;
    await this.wake(plan, run, sender, text);
    if (sender.step === 'waiting') await this.advance(run);
  }

  /** Whether a member has to wait for the scripts between it and a redone work, which it then takes back once they passed (takeBack). */
  private holdBack(plan: TeamPlan, run: TeamRun, member: TeamRunMember, redone: string): boolean {
    const all = [...new Set([...(member.takesBack ?? []), redone])];
    if (!scriptsToPass(plan, run.members, member.memberId, all).length) return false;
    member.takesBack = all;
    return true;
  }

  /** Gives the redone work to those that waited for the scripts before them, with what these scripts say of it. */
  private async takeBack(plan: TeamPlan, run: TeamRun) {
    for (const member of run.members) {
      const redone = member.takesBack;
      const own = plan.members.find((each) => each.id === member.memberId);
      if (!redone || !own || (member.step !== 'started' && !MEMBER_ENDS.includes(member.step))) continue;
      // more of what it sent back is still being redone: a script runs once, on all of it
      if (own.script && run.members.some((each) => each.returnTo === member.memberId)) continue;
      if (scriptsToPass(plan, run.members, member.memberId, redone).length) continue;
      delete member.takesBack;
      const works = redone.flatMap((id) => {
        const done = run.members.find((each) => each.memberId === id);
        return done ? [this.words(run).returned(this.nameOf(plan, id), done.sessionId ? lastWordsOf(this.options.lastWords(done.sessionId)) : '')] : [];
      });
      const checks = plan.members.flatMap((step) => {
        const ran = run.members.find((each) => each.memberId === step.id);
        const between = isDownstream(plan.members, step.id, own.id) && redone.some((id) => isDownstream(plan.members, id, step.id));
        return step.script && ran?.verdict && between ? [this.scriptSaid(run, step.name, ran)] : [];
      });
      const text = [...works, ...checks].join('\n\n');
      if (member.step === 'started' && !own.script) this.deliver(run, member.memberId, text, false);
      else await this.wake(plan, run, member, text);
    }
  }

  private rest(run: TeamRun, member: TeamRunMember) {
    if (member.step !== 'done' || !member.sessionId || run.replyDue?.includes(member.memberId)) return;
    try { this.options.release?.(member.sessionId); } catch (error) { this.options.log('teams: cannot release', error); }
  }

  private leadHasToDecide(run: TeamRun): boolean {
    const last = run.feed?.findLast((post) => post.kind === 'say' || post.kind === 'message' || post.kind === 'user');
    if (last && last.kind !== 'user' && last.from === LEAD) return false;
    return run.members.some((member) => member.step === 'failed' || member.verdict === 'ko');
  }

  /**
   * A team session speaks in the team's room (pipeline_say), as in a chat: those it tags with @Name get it (an agent not
   * started yet, when it starts); with no tag, an agent's words go to the lead.
   */
  async say(fromSession: string, text: string, news = false): Promise<{ ok: true; to: string[]; paused?: true; halted?: true } | { error: 'notInTeam' | 'ended' }> {
    const found = this.runOf(fromSession);
    const plan = found && this.planOf(found.run);
    if (!found || !plan) return { error: 'notInTeam' };
    if (found.run.ended) return { error: 'ended' };
    if (news && found.member !== LEAD && !this.tagged(plan, text).length) {
      this.post(found.run, { kind: 'message', from: found.member, text: defused(unsigned(text.trim(), this.nameOf(plan, found.member))) });
      found.run.updated = [...new Set([...(found.run.updated ?? []), found.member])];
      await this.store();
      return { ok: true, to: [], ...(found.run.halted ? { halted: true as const } : {}) };
    }
    if (found.run.halted) {
      this.post(found.run, { kind: 'message', from: found.member, text: defused(unsigned(text.trim(), this.nameOf(plan, found.member))) });
      await this.store();
      return { ok: true, to: [], halted: true };
    }
    const words = defused(unsigned(text.trim(), this.nameOf(plan, found.member)));
    const chatter = (found.run.chatter ?? 0) + 1;
    found.run.chatter = chatter;
    if (chatter > MAX_CHATTER) {
      this.post(found.run, { kind: 'message', from: found.member, text: words });
      await this.store();
      return { ok: true, to: [], paused: true };
    }
    const tagged = this.tagged(plan, words).filter((id) => id !== found.member);
    const to = tagged.length ? tagged : found.member === LEAD ? [] : [LEAD];
    const from = this.nameOf(plan, found.member);
    this.post(found.run, { kind: 'message', from: found.member, text: words, ...(to.length ? { members: to } : {}) });
    found.run.spoke = [...new Set([...(found.run.spoke ?? []), found.member])];
    for (const id of to) {
      const step = found.run.members.find((each) => each.memberId === id)?.step;
      const finished = !!step && MEMBER_ENDS.includes(step);
      if (finished) found.run.askedBy = { ...found.run.askedBy, [id]: found.member };
      this.deliver(found.run, id, this.words(found.run).message(from, words), finished);
    }
    if (chatter === MAX_CHATTER) this.tellLead(found.run, this.words(found.run).paused(MAX_CHATTER, this.options.user()), true);
    await this.store();
    return { ok: true, to: to.map((id) => this.nameOf(plan, id)) };
  }

  /** The user writes in the team's room: to those tagged with @Name, else to the lead, who dispatches. */
  async userSays(runId: string, text: string, attached: Attached = {}): Promise<boolean> {
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    if (!run || !plan || run.ended || (!text.trim() && !attached.images?.length && !attached.files?.length)) return false;
    const tagged = this.tagged(plan, text);
    const to = tagged.length ? tagged : [LEAD];
    run.chatter = 0;
    delete run.auto; // the user follows it now: they close it
    this.post(run, { kind: 'user', ...(text.trim() ? { text } : {}), members: to, ...this.keep(attached) });
    for (const id of to) this.deliver(run, id, text, true, attached);
    await this.store();
    return true;
  }

  private keep(attached: Attached) {
    try { return this.options.keepAttached?.(attached) ?? {}; } catch (error) { this.options.log('teams: cannot keep what the user attached', error); return {}; }
  }

  private attachedTo(posts: readonly TeamPost[]): { attached?: Attached } {
    const images = [...new Set(posts.flatMap((post) => post.images ?? []))].flatMap((name) => this.options.keptImage?.(name) ?? []);
    const files = [...new Set(posts.flatMap((post) => post.uploads?.map((upload) => upload.id) ?? []))];
    return images.length || files.length ? { attached: { ...(images.length ? { images } : {}), ...(files.length ? { files } : {}) } } : {};
  }

  /** Hands a message to a team session; an agent's next turn then answers it in the feed. One not started gets it when it starts (memberPrompt). */
  private deliver(run: TeamRun, id: string, text: string, answer: boolean, attached?: Attached) {
    const sessionId = id === LEAD ? run.leadSessionId : run.members.find((each) => each.memberId === id)?.sessionId;
    if (!sessionId) return;
    const member = run.members.find((each) => each.memberId === id);
    if (member?.step === 'blocked') member.step = 'started';
    if (answer) run.replyDue = [...new Set([...(run.replyDue ?? []), id])];
    if (run.spoke?.includes(id)) run.spoke = run.spoke.filter((each) => each !== id);
    this.hand(sessionId, text, attached);
  }

  private hand(sessionId: string, text: string, attached?: Attached, tries = 3) {
    try { this.options.send(sessionId, cutMarkdown(text, MAX_HANDED), attached); } catch (error) {
      if (tries <= 1) { this.options.log('teams: cannot deliver', error); return; }
      setTimeout(() => this.hand(sessionId, text, attached, tries - 1), RETRY_MS).unref();
    }
  }

  /** The team's members tagged in a text with @Name (any case), the lead as LEAD. */
  private tagged(plan: TeamPlan, text: string): string[] {
    const ids = this.mentionIds(plan);
    return [...new Set(taggedNames(text, [...ids.keys()]).flatMap((name) => { const id = ids.get(name.toLowerCase()); return id ? [id] : []; }))];
  }

  private mentionIds(plan: TeamPlan): Map<string, string> {
    const agents = agentsOf(plan.members);
    const ids = new Map([[plan.lead.name.toLowerCase(), LEAD], ...agents.map((member) => [member.name.toLowerCase(), member.id] as const)]);
    const jobs = agents.map((member) => this.jobOf(plan, member).trim().toLowerCase());
    agents.forEach((member, index) => {
      const job = jobs[index]!;
      if (job && /^[\p{L}][\p{L}\p{N}_-]*$/u.test(job) && !ids.has(job) && jobs.indexOf(job) === jobs.lastIndexOf(job)) ids.set(job, member.id);
    });
    return ids;
  }

  private nameOf(plan: TeamPlan, id: string) { return id === LEAD ? plan.lead.name : plan.members.find((each) => each.id === id)?.name ?? id; }

  private post(run: TeamRun, post: Omit<TeamPost, 'id' | 'at'>) {
    const feed = run.feed ?? [];
    feed.push({ ...withinLimits(post), id: (feed.at(-1)?.id ?? 0) + 1, at: this.now() });
    run.feed = feed.slice(-KEPT_POSTS);
  }

  /** What a team session is told of its team: who is who and where each stands. */
  status(runId: string) {
    const run = this.run(runId);
    const plan = run && this.planOf(run);
    if (!run || !plan) return null;
    return {
      team: plan.name, task: run.task, ...(run.halted ? { stoppedByUser: true } : {}),
      lead: { name: plan.lead.name, sessionId: run.leadSessionId ?? null },
      agents: run.members.map((member) => {
        const own = plan.members.find((each) => each.id === member.memberId);
        const held = heldByKo(plan, run.members, member.memberId).map((id) => this.nameOf(plan, id));
        return {
          name: own?.name ?? member.memberId, job: own ? this.jobOf(plan, own) : '', ...(own?.script ? { script: true as const, ...(typeof member.script?.code === 'number' ? { code: member.script.code } : {}) } : {}), step: member.step, waitsFor: own?.after.map((id) => this.nameOf(plan, id)) ?? [], waitsForUser: own ? waitsForUser(own) : false, ...(own?.wait ? { wait: this.waitText(plan, own.wait, this.words(run)) } : {}), ...(own?.afterKo?.length ? { startsOnKoOf: own.afterKo.map((id) => this.nameOf(plan, id)) } : {}), ...(own?.finish === 'verdict' ? { finishesOnVerdict: true } : {}), onKo: koPolicyOf(own?.onKo), sessionId: member.sessionId ?? null,
          ...(member.step === 'blocked' && member.blocked ? { blockedBy: member.blocked } : {}), ...(member.verdict ? { verdict: member.verdict, ...(member.reason ? { reason: member.reason } : {}) } : {}), ...(held.length ? { heldByKo: held } : {}),
        };
      }),
    };
  }

  private tellLead(run: TeamRun, text: string, answer = false) {
    if (run.halted || !run.leadSessionId || this.options.sessionState(run.leadSessionId) === null) return;
    if (answer) run.replyDue = [...new Set([...(run.replyDue ?? []), LEAD])];
    this.hand(run.leadSessionId, text);
  }

  private async advance(run: TeamRun) {
    const plan = this.planOf(run);
    if (!plan || run.ended || run.halted) { await this.store(); return; }
    await this.takeBack(plan, run);
    const { start, ready, unready } = nextSteps(plan, run.members);
    for (const id of unready) run.members.find((each) => each.memberId === id)!.step = 'waiting';
    for (const id of ready) {
      const member = run.members.find((each) => each.memberId === id)!;
      const own = plan.members.find((each) => each.id === id);
      member.step = 'ready';
      member.readyAt = this.now();
      const name = this.nameOf(plan, id);
      const wait = own?.wait;
      this.post(run, { kind: 'waits', members: [id], ...(wait && wait.kind !== 'you' ? { text: this.waitText(plan, wait, this.words(run)) } : {}) });
      if (!wait || wait.kind === 'you') {
        // the lead may start an agent on the user's word, never a script
        this.tellLead(run, own?.script && wait ? this.words(run).waitsFor(name, this.waitText(plan, wait, this.words(run))) : this.words(run).waitsForUser(name, this.options.user()));
        const last = run.feed?.findLast((post) => post.kind === 'say' && post.from && post.from !== LEAD && post.text);
        this.options.onReady?.(run, id, name, last ? { from: this.nameOf(plan, last.from!), text: last.text! } : null);
        continue;
      }
      this.tellLead(run, this.words(run).waitsFor(name, this.waitText(plan, wait, this.words(run))), wait.kind === 'lead');
      if (wait.kind === 'pullRequest') this.watchFor(run, wait);
    }
    if (this.metWaits(plan, run).length) { await this.advance(run); return; }
    const unlocked = start.filter((id) => { const own = plan.members.find((each) => each.id === id); return !!own && own.after.length > 0 && !run.members.find((each) => each.memberId === id)?.approved; });
    if (unlocked.length) this.post(run, { kind: 'unlock', members: unlocked });
    for (const id of start) {
      const member = run.members.find((each) => each.memberId === id)!;
      if (member.step === 'waiting' || member.step === 'ready') await this.startMember(plan, run, member);
    }
    await this.store();
  }

  /** Starts an agent; one that had to wait for a place started after its caller went on, so its start is saved here. */
  private startMember(plan: TeamPlan, run: TeamRun, member: TeamRunMember) {
    let waited = false;
    return this.untilWaiting(run, member.memberId, undefined, async (onWait) => {
      await this.launchMember(plan, run, member, (places) => { waited = true; onWait(places); });
      if (waited) await this.store();
    });
  }

  private async launchMember(plan: TeamPlan, run: TeamRun, member: TeamRunMember, onWait: (places: number) => void) {
    const key = runKey(run, member);
    const own = plan.members.find((each) => each.id === member.memberId);
    if (!own || this.starting.has(key)) return;
    member.step = 'started';
    member.startedAt = this.now();
    delete member.late;
    delete member.nudged;
    delete member.readyAt;
    delete member.takesBack;
    clearVerdict(member);
    if (own.script) { this.startScript(plan, run, member, own); return; }
    this.starting.add(key);
    try {
      const agent = own.agent ? plan.agents[own.agent] : undefined;
      const session = await this.options.start({
        team: plan, run, member: own.id, name: own.name, model: own.model || agent?.model || '', effort: own.effort || agent?.effort || '', prompt: this.memberPrompt(plan, run, own), ...this.attachedTo(postsTo(run, own.id)),
        ...(agent && own.agent ? { agent: own.agent } : {}), ...(agentCopy(plan.members, own.name) ? { copy: agentCopy(plan.members, own.name) } : {}),
        cwd: own.cwd || plan.cwd, ...(own.role ? { role: own.role } : {}), ...(own.allowedTools?.length ? { allowedTools: own.allowedTools } : {}), ...(own.restrict ? { restrict: own.restrict } : {}), ...(own.account ? { account: own.account } : {}),
        ...(own.permissionMode ? { permissionMode: own.permissionMode } : {}), ...(own.fastMode ? { fastMode: true } : {}), ...(own.ultracode ? { ultracode: true } : {}),
        ...(own.provider ? { provider: own.provider } : {}),
      }, onWait);
      member.sessionId = session.id;
      if (!this.drop(run, session.id) && run.halted) { run.cut = [...new Set([...(run.cut ?? []), own.id])]; this.cutTurn(session.id); }
    } catch (error) {
      this.stepFailed(run, member, own.name, error instanceof Error ? error.message : String(error), error);
    } finally {
      this.starting.delete(key);
    }
  }

  private drop(run: TeamRun, sessionId: string): boolean {
    if (!run.ended) return false;
    try { this.options.dropped?.(sessionId, !this.runs.includes(run)); } catch (error) { this.options.log('teams: cannot drop', error); }
    return true;
  }

  private jobOf(plan: TeamPlan, member: TeamMember) { return (member.agent && plan.agents[member.agent]?.role) || member.job; }

  async relinkAgents(ids: ReadonlyMap<string, string>) {
    let changed = false;
    for (const team of this.teams) for (const member of team.members) {
      const id = member.agent && ids.get(member.agent);
      if (!id) continue;
      member.agent = id;
      changed = true;
    }
    if (changed) await this.store();
  }

  async renameAgents(renamed: ReadonlyMap<string, { from: string; to: string }>) {
    let changed = false;
    for (const team of this.teams) for (const member of team.members) {
      const name = member.agent && renamed.get(member.agent);
      if (!name || member.name.replace(/ \d+$/, '') !== name.from) continue;
      const taken = new Set([team.lead.name, ...team.members.filter((other) => other !== member).map((other) => other.name)].map((each) => each.toLowerCase()));
      let next = name.to;
      for (let count = 2; taken.has(next.toLowerCase()); count++) next = `${name.to} ${count}`;
      member.name = next.slice(0, 40);
      changed = true;
    }
    if (changed) await this.store();
  }

  private roster(plan: TeamPlan, words: TeamWords) {
    const user = this.options.user();
    return plan.members.map((member) => {
      const you = waitsForUser(member) ? [user || words.theUser] : [];
      const after = member.after.map((id) => this.nameOf(plan, id));
      const when = member.afterAny && member.after.length > 1
        ? words.startsAfterOne(after, you)
        : member.after.length || you.length ? words.startsAfter([...after, ...you]) : member.afterKo?.length ? '' : words.startsAtLaunch;
      const parts = [
        member.script ? words.rosterScript : '',
        when,
        member.wait && member.wait.kind !== 'you' ? words.waitsThen(this.waitText(plan, member.wait, words)) : '',
        member.afterKo?.length ? words.startsOnKo(member.afterKo.map((id) => this.nameOf(plan, id))) : '',
        member.finish === 'verdict' ? words.finishesOnVerdict : '',
        member.limit ? words.limitOf(member.limit.minutes, member.limit.action === 'halt') : '',
        plan.members.some((each) => each.afterKo?.includes(member.id)) ? words.koGoesTo(plan.members.filter((each) => each.afterKo?.includes(member.id)).map((each) => each.name)) : words.onKo[koPolicyOf(member.onKo)],
      ].filter(Boolean);
      const job = this.jobOf(plan, member);
      return `- ${member.name}${job ? ` (${job})` : ''}${member.command ? `, /${member.command}` : ''}: ${parts.join('; ')}`;
    }).join('\n');
  }

  private leadPrompt(plan: TeamPlan, run: TeamRun) {
    const words = this.words(run);
    const names = agentsOf(plan.members).map((each) => each.name);
    return words.leadPrompt({ mate: names[0] ?? plan.lead.name, names, team: plan.name, lead: plan.lead.name, user: this.options.user(), brief: plan.lead.prompt, roster: this.roster(plan, words), task: run.task });
  }

  private memberPrompt(plan: TeamPlan, run: TeamRun, member: TeamMember) {
    const words = this.words(run);
    const mine = postsTo(run, member.id);
    const inbox = mine.map((post) => {
      if (post.kind === 'user') return post.text ?? '';
      if (post.kind === 'go') return words.goWith(this.options.user(), post.text ?? '');
      if (post.kind === 'sentBack') return words.sentBack(post.from ? this.nameOf(plan, post.from) : this.options.user(), post.text ?? '', this.options.news?.() ?? true);
      return words.message(this.nameOf(plan, post.from ?? ''), post.text ?? '');
    });
    const before = member.after.flatMap((id) => {
      const done = run.members.find((each) => each.memberId === id);
      if (!done?.sessionId || mine.some((post) => post.from === id)) return [];
      return [`${this.nameOf(plan, id)}: ${lastWordsOf(this.options.lastWords(done.sessionId))}`];
    });
    // the script steps it waited for, and those whose KO started it
    const scripts = plan.members.flatMap((step) => {
      const done = run.members.find((each) => each.memberId === step.id);
      const waitedFor = member.after.includes(step.id) || (done?.verdict === 'ko' && !!member.afterKo?.includes(step.id));
      return step.script && done?.verdict && waitedFor ? [this.scriptSaid(run, step.name, done)] : [];
    });
    const agent = member.agent ? plan.agents[member.agent] : undefined;
    const ways = agent ? { prompt: agent.prompt, skills: agent.skills } : null;
    const others = agentsOf(plan.members).filter((each) => each.id !== member.id).map((each) => each.name);
    const text = words.memberPrompt({ mate: others[0] ?? plan.lead.name, names: [plan.lead.name, ...others], team: plan.name, name: member.name, job: this.jobOf(plan, member), lead: plan.lead.name, user: this.options.user(), brief: member.prompt, roster: this.roster(plan, words), task: run.task, before: [...before, ...scripts, ...inbox], ways, news: this.options.news?.() ?? true, gate: plan.members.filter((each) => waitsForUser(each) && each.after.includes(member.id)).map((each) => each.name), verdict: member.finish === 'verdict' });
    return member.command ? `/${member.command} ${text}` : text;
  }

  private canTakeKo(run: TeamRun, id: string): boolean {
    const member = run.members.find((each) => each.memberId === id);
    if (!member) return false;
    return member.step === 'waiting' || member.step === 'ready' || canSendBack(member);
  }

  private waitText(plan: TeamPlan, wait: TeamWait, words: TeamWords): string {
    if (wait.kind === 'you') return words.waitYou(this.options.user() || words.theUser);
    if (wait.kind === 'lead') return words.waitLead(plan.lead.name);
    if (wait.kind === 'delay') return words.waitDelay(wait.minutes);
    return words.waitPullRequest((wait.all ? words.pullRequestEventsAll : words.pullRequestEvents)[wait.event], this.nameOf(plan, wait.from), wait.repo ?? '', !!wait.all);
  }

  private pullRequestsFor(run: TeamRun, wait: Extract<TeamWait, { kind: 'pullRequest' }>): PullRequestLink[] {
    const sessionId = run.members.find((each) => each.memberId === wait.from)?.sessionId;
    if (!sessionId) return [];
    return (this.options.pullRequests?.(sessionId) ?? []).filter((link) => link.state !== 'closed' && repoMatches(link.repo, wait.repo));
  }

  private watchFor(run: TeamRun, wait: Extract<TeamWait, { kind: 'pullRequest' }>) {
    const sessionId = run.members.find((each) => each.memberId === wait.from)?.sessionId;
    if (!sessionId || wait.event === 'opened') return;
    try { this.options.watchPullRequests?.(sessionId, wait.repo); } catch (error) { this.options.log('teams: cannot watch the pull requests', error); }
  }

  private metWaits(plan: TeamPlan, run: TeamRun): string[] {
    const met: string[] = [];
    for (const member of run.members) {
      if (member.step !== 'ready' || member.approved) continue;
      const wait = plan.members.find((each) => each.id === member.memberId)?.wait;
      if (!wait) continue;
      if (wait.kind === 'delay' && this.now() - (member.readyAt ?? this.now()) >= wait.minutes * 60_000) met.push(member.memberId);
      if (wait.kind === 'pullRequest') {
        const links = this.pullRequestsFor(run, wait);
        if (links.length && (wait.all ? links.every((link) => pullRequestMet(link, wait.event)) : links.some((link) => pullRequestMet(link, wait.event)))) met.push(member.memberId);
      }
    }
    for (const id of met) {
      const member = run.members.find((each) => each.memberId === id)!;
      const wait = plan.members.find((each) => each.id === id)!.wait!;
      member.approved = true;
      const links = wait.kind === 'pullRequest' ? this.pullRequestsFor(run, wait).filter((link) => pullRequestMet(link, wait.event)) : [];
      this.post(run, { kind: 'event', members: [id], text: [this.waitText(plan, wait, this.words(run)), ...links.map((link) => `${link.repo}#${link.number} ${link.title} ${link.url}`)].join('\n') });
    }
    return met;
  }

  private late(plan: TeamPlan, run: TeamRun): boolean {
    let found = false;
    for (const member of run.members) {
      const limit = plan.members.find((each) => each.id === member.memberId)?.limit;
      if (!limit || member.late || member.step !== 'started' || !member.startedAt || this.now() - member.startedAt < limit.minutes * 60_000) continue;
      member.late = true;
      found = true;
      const name = this.nameOf(plan, member.memberId);
      this.post(run, { kind: 'late', from: member.memberId, text: String(limit.minutes) });
      if (limit.action !== 'halt') this.tellLead(run, this.words(run).memberLate(name, limit.minutes, this.options.user()), true);
      this.options.onLate?.(run, name, limit.minutes, limit.action === 'halt');
      if (limit.action === 'halt') void this.halt(run.id);
    }
    return found;
  }

  /**
   * An automaton's run with nothing left to do: every agent done, or still waiting on a branch that was not taken (an
   * agent after a KO when all went well: with nobody at work, nothing can start it), nobody at work, nothing asked of
   * the user, and quiet for a minute. A failed or blocked agent keeps it open, as does a user who wrote in its room (userSays).
   */
  private finishedAlone(run: TeamRun): boolean {
    const settled = run.members.every((member) => member.step === 'done' || member.step === 'waiting') && run.members.some((member) => member.step === 'done');
    if (!run.auto || run.halted || !settled || run.replyDue?.length) return false;
    const plan = this.planOf(run);
    if (run.members.some((member) => member.verdict === 'ko' && koPolicyOf(plan?.members.find((each) => each.id === member.memberId)?.onKo) !== 'continue')) return false;
    if (this.now() - (run.feed?.at(-1)?.at ?? run.at) < AUTO_CLOSE_MS) return false;
    return this.sessionsOf(run).every((id) => {
      const state = this.options.sessionState(id);
      return !working(state) && state !== 'error' && !(this.options.pending?.(id).length);
    });
  }

  /** A run whose sessions are all gone or closed is over, and an automaton's that has nothing left to do. */
  private sweep() {
    let changed = false;
    for (const run of this.runs) {
      if (!run.ended && !run.halted) {
        const plan = this.planOf(run);
        for (const member of run.members) {
          const wait = member.step === 'ready' ? plan?.members.find((each) => each.id === member.memberId)?.wait : undefined;
          if (wait?.kind === 'pullRequest') this.watchFor(run, wait);
        }
        if (plan && this.metWaits(plan, run).length) { void this.advance(run); continue; }
        if (plan && this.late(plan, run)) changed = true;
      }
      if (run.ended || run.reopened) continue;
      if (this.finishedAlone(run)) {
        const resting = this.close(run);
        try { this.options.rest?.(resting); } catch (error) { this.options.log('teams: cannot rest', error); }
        changed = true;
        continue;
      }
      const ids = [run.leadSessionId, ...run.members.map((member) => member.sessionId)].filter((id): id is string => !!id);
      if (!ids.length || [...this.starting, ...this.running.keys()].some((key) => key.startsWith(`${run.id}:`)) || run.members.some((member) => member.step === 'interrupted' || member.step === 'blocked')) continue;
      const waiting = run.members.some((member) => member.step === 'waiting' || member.step === 'ready');
      const gone = ids.every((id) => { const state = this.options.sessionState(id); return state === null || state === 'closed'; });
      if (gone && !(waiting && this.options.sessionState(run.leadSessionId ?? '') !== null)) { this.close(run); changed = true; }
    }
    if (changed) void this.store();
  }

  private store(): Promise<void> {
    this.runs = pruned(this.runs);
    this.options.onChange();
    const write = this.writes.then(async () => {
      const temporary = `${this.options.file}.${process.pid}.tmp`;
      await writeFile(temporary, JSON.stringify({ teams: this.teams, runs: this.runs }, null, 2), { mode: 0o600 });
      await rename(temporary, this.options.file);
    });
    this.writes = write.catch((error: unknown) => this.options.log('cannot save the teams', error));
    return write;
  }
}

function pullRequestMet(link: PullRequestLink, event: Extract<TeamWait, { kind: 'pullRequest' }>['event']): boolean {
  if (event === 'opened') return true;
  if (link.state === 'merged') return true;
  if (event === 'checksPassed') return link.checks === 'success';
  if (event === 'approved') return link.review === 'approved';
  return false;
}
