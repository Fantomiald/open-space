// The recap (the Atrium logo's view): what waits for the user across every session, what each session did in a period,
// the open pull requests and the automatons' runs. Pure functions, tested without a DOM.
import type { PermissionPrompt, PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import { LEAD, type Team, type TeamRun } from '../../shared/teams.ts';
import type { Trigger, TriggerRun } from '../../shared/triggers.ts';
import { t } from '../i18n/index.ts';
import { folderName } from '../lib/format.ts';
import { attentionKind, displayName, isWorking, type AttentionItem, type AttentionKind, type SeenSequences } from './queue.ts';
import { userQueue } from './status.ts';
import { runProgress, runSessions } from './teams.ts';
import { runStatus, type RunStatus } from './triggers.ts';

export const RECAP_PERIODS = ['today', 'yesterday', 'week'] as const;
export type RecapPeriod = (typeof RECAP_PERIODS)[number];

export interface RecapRange { from: number; to: number }

/** The local days a period covers: today, yesterday, or the last seven days with today. */
export function periodRange(period: RecapPeriod, now: number): RecapRange {
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  const today = start.getTime();
  if (period === 'today') return { from: today, to: Number.POSITIVE_INFINITY };
  const back = new Date(today);
  back.setDate(back.getDate() - (period === 'yesterday' ? 1 : 6));
  return { from: back.getTime(), to: period === 'yesterday' ? today : Number.POSITIVE_INFINITY };
}

export type RecapWaitKind = AttentionKind | 'pending';

/**
 * One thing a session waits for from the user: what the "your turn" queue holds (a permission or a question to answer, an
 * error or a finished turn not seen yet, a pipeline that needs them), or what it left pending.
 * `quick`: a permission the recap may answer itself, as it shows all of it (`answerableInRecap`).
 */
export interface RecapWait { id: string; session: SessionInfo; kind: RecapWaitKind; text: string; at: number; prompt?: PermissionPrompt; quick?: true }

/** What a session did in the period: its agent's last words, and whether it still works, waits for an answer or stopped on an error. */
export interface RecapEntry { session: SessionInfo; text: string; at: number; working: boolean; waiting: boolean; failed: boolean }

/** The sessions of one project: the first tag of each, else the name of its folder. */
export interface RecapGroup { name: string; entries: RecapEntry[] }

export interface RecapPullRequest { pullRequest: PullRequestLink; session: SessionInfo }

export interface RecapRun { run: TriggerRun; name: string; status: RunStatus; bad: boolean }

export interface Recap {
  waiting: RecapWait[];
  groups: RecapGroup[];
  pullRequests: RecapPullRequest[];
  runs: RecapRun[];
  /** `sessions`: those active in the period; `done`: of them, those neither working, waiting for an answer nor stopped on an error */
  counts: { sessions: number; done: number; working: number };
}

const BAD_RUNS: ReadonlySet<RunStatus> = new Set<RunStatus>(['failed', 'missed', 'errored', 'limited', 'capped', 'unfinished']);
const WAIT_RANK: Record<RecapWaitKind, number> = { permission: 0, question: 0, error: 1, pending: 2, finished: 3 };
const CHECKS_RANK: Record<PullRequestLink['checks'], number> = { failure: 0, pending: 1, none: 2, success: 3 };
const MAX_TEXT = 220;

/**
 * Whether a permission can be answered from the recap: only when its one line shows all it asks (no line break, nothing
 * cut, no diff to read) and it is a plain yes or no (no question, keys or key card). Anything else opens the session.
 */
export function answerableInRecap(prompt: PermissionPrompt): boolean {
  const detail = prompt.detail;
  return !prompt.questions && !prompt.secrets && !prompt.keys && !prompt.diff && detail.trim() === detail && detail.length > 0 && detail.length <= MAX_TEXT && !/\s{2,}|[\n\r\t]/.test(detail);
}

const oneLine = (text: string) => {
  const line = text.replace(/\s+/g, ' ').trim();
  return line.length > MAX_TEXT ? `${line.slice(0, MAX_TEXT - 1)}…` : line;
};

/** When a session last did something: since it works, else its last change of state. */
const lastActive = (session: SessionInfo) => (isWorking(session) ? session.busySince ?? session.stateSince : session.stateSince);

const ANSWERS: ReadonlySet<AttentionKind> = new Set<AttentionKind>(['permission', 'question']);

/** What a session of the queue waits for. */
function waitOf({ session, kind }: AttentionItem): RecapWait {
  const prompt = ANSWERS.has(kind) ? session.permissions[0] : undefined;
  if (!prompt) return { id: `${session.id}:${kind}`, session, kind, text: oneLine((kind === 'error' && session.error) || session.lastWords || session.lastMessage), at: session.stateSince };
  const quick = kind === 'permission' && answerableInRecap(prompt);
  return { id: `${session.id}:${prompt.requestId}`, session, kind, text: oneLine(prompt.questions?.[0]?.question ?? prompt.detail), at: session.stateSince, prompt, ...(quick ? { quick: true as const } : {}) };
}

/** An agent's name in a run (LEAD or a member id): from the pipeline the run froze or the saved one, else kept with the run. */
function agentNameIn(run: TeamRun, team: Team | undefined, id: string): string {
  const plan = run.crew ?? team;
  if (id === LEAD) return plan?.lead.name || run.leadName || t.teams.list.lead;
  return plan?.members.find((each) => each.id === id)?.name || run.members.find((each) => each.memberId === id)?.name || id;
}

/** What a pipeline of the queue waits for: each of its agents that asks something, else where the run stands. */
function runWaits(item: AttentionItem, run: TeamRun, team: Team | undefined, sessions: Readonly<Record<string, SessionInfo>>, seen: SeenSequences): RecapWait[] {
  const asking = runSessions(run, sessions).flatMap((session): AttentionItem[] => {
    const kind = attentionKind(session, seen);
    return kind && ANSWERS.has(kind) ? [{ session, kind }] : [];
  });
  if (asking.length) return asking.map(waitOf);
  const progress = runProgress(run, sessions, seen);
  const names = progress.members.map((id) => agentNameIn(run, team, id)).join(', ');
  return [{ id: `${run.id}:${progress.reason}`, session: item.session, kind: item.kind, text: oneLine(t.teams.list.progress[progress.reason](names)), at: item.session.stateSince }];
}

/** What waits for the user: the app's own queue, and what each session left pending. Answers first, the oldest first. */
function waitsOf(sessions: readonly SessionInfo[], teams: RecapTeams, seen: SeenSequences): RecapWait[] {
  const byId = Object.fromEntries(sessions.map((session) => [session.id, session]));
  const queued = userQueue(sessions, teams.runs, seen).flatMap((item) => {
    const run = teams.runs.find((each) => !each.ended && each.id === item.session.team?.runId);
    return run ? runWaits(item, run, teams.teams.find((each) => each.id === run.teamId), byId, seen) : [waitOf(item)];
  });
  const pending = sessions.flatMap((session) => (session.pending ?? []).map((item): RecapWait => ({ id: `${session.id}:${item.id}`, session, kind: 'pending', text: oneLine(item.text), at: item.since })));
  return [...queued, ...pending].sort((a, b) => WAIT_RANK[a.kind] - WAIT_RANK[b.kind] || a.at - b.at);
}

export interface RecapTeams { runs: readonly TeamRun[]; teams: readonly Team[] }

/** The recap of these sessions and runs over a period, as of `now`. */
export function recapOf(input: { sessions: readonly SessionInfo[]; triggers: readonly Pick<Trigger, 'id' | 'name'>[]; runs: readonly TriggerRun[]; period: RecapPeriod; now: number; teams: RecapTeams; seen: SeenSequences }): Recap {
  const { sessions, triggers, runs, period, now, teams, seen } = input;
  const range = periodRange(period, now);
  const inRange = (at: number) => at >= range.from && at < range.to;

  const waiting = waitsOf(sessions, teams, seen);

  const entries = sessions
    .filter((session) => (period !== 'yesterday' && isWorking(session)) || inRange(lastActive(session)))
    .map((session): RecapEntry => ({ session, text: oneLine(session.lastWords || session.lastMessage), at: lastActive(session), working: isWorking(session), waiting: session.permissions.length > 0, failed: session.state === 'error' || session.turnFailed === true }));
  const byGroup = new Map<string, RecapEntry[]>();
  for (const entry of entries) {
    const name = entry.session.tags?.[0] ?? folderName(entry.session.project ?? entry.session.cwd);
    byGroup.set(name, [...(byGroup.get(name) ?? []), entry]);
  }
  const groups = [...byGroup].map(([name, list]) => ({ name, entries: list.sort((a, b) => b.at - a.at) }))
    .sort((a, b) => b.entries[0]!.at - a.entries[0]!.at);

  const listed = new Set<string>();
  const pullRequests = sessions.flatMap((session) => (session.pullRequests ?? [])
    .filter((pullRequest) => (pullRequest.state === 'open' || pullRequest.state === 'draft') && !listed.has(pullRequest.url) && listed.add(pullRequest.url))
    .map((pullRequest) => ({ pullRequest, session })))
    .sort((a, b) => CHECKS_RANK[a.pullRequest.checks] - CHECKS_RANK[b.pullRequest.checks] || b.pullRequest.number - a.pullRequest.number);

  const bySession = new Map(sessions.map((session) => [session.id, session]));
  const names = new Map(triggers.map((trigger) => [trigger.id, trigger.name]));
  const recapRuns = runs.filter((run) => inRange(run.at)).sort((a, b) => b.at - a.at).map((run) => {
    const status = runStatus(run, run.sessionId ? bySession.get(run.sessionId) : undefined);
    return { run, name: names.get(run.triggerId) ?? '', status, bad: BAD_RUNS.has(status) };
  });

  const working = entries.filter((entry) => entry.working).length;
  const done = entries.filter((entry) => !entry.working && !entry.waiting && !entry.failed).length;
  return { waiting, groups, pullRequests, runs: recapRuns, counts: { sessions: entries.length, done, working } };
}

/** The words of the Markdown recap. */
export interface RecapMarkdownWords {
  title: string;
  waiting: string;
  done: string;
  pullRequests: string;
  runs: string;
  working: string;
  kinds: Record<RecapWaitKind, string>;
  status: (status: RunStatus) => string;
}

/** The recap as Markdown, to paste in a note or a message: one line per thing, the empty parts left out. */
export function recapMarkdown(recap: Recap, words: RecapMarkdownWords): string {
  const parts: string[] = [`# ${words.title}`];
  if (recap.waiting.length) parts.push(`## ${words.waiting}`, recap.waiting.map((wait) => `- **${displayName(wait.session)}** (${words.kinds[wait.kind]}): ${wait.text}`).join('\n'));
  if (recap.groups.length) {
    parts.push(`## ${words.done}`);
    for (const group of recap.groups) parts.push(`### ${group.name}`, group.entries.map((entry) => `- **${displayName(entry.session)}**${entry.working ? ` (${words.working})` : ''}${entry.text ? `: ${entry.text}` : ''}`).join('\n'));
  }
  if (recap.pullRequests.length) parts.push(`## ${words.pullRequests}`, recap.pullRequests.map(({ pullRequest }) => `- [#${pullRequest.number} ${pullRequest.title}](${pullRequest.url})`).join('\n'));
  if (recap.runs.length) parts.push(`## ${words.runs}`, recap.runs.map((run) => `- ${run.name || run.run.triggerId}: ${words.status(run.status)}${run.run.error ? ` (${run.run.error})` : ''}`).join('\n'));
  return `${parts.join('\n\n')}\n`;
}
